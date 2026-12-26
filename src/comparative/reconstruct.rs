//! Automated deterministic proto-form reconstruction over [`FeatureBundle`] inventories
//! and [`DialectTree`] sound laws.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeMap, BTreeSet};

use crate::engine::DialectTree;
use crate::phonology::{FeatureBundle, Inventory, Segment, Stress, Word};

use super::align::{CognateSet, MultiAlignment, align_cognates, align_pair};
use super::distance::{DistanceWeights, feature_distance, segment_distance};
use super::error::ComparativeError;
use super::verify::{ProtoHypothesis, ProtoVerification, VerifyConfig, verify_proto};

/// Configuration for automated proto-form reconstruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconstructConfig {
    /// Phonological distance weights used for alignment, parsimony, and verification.
    pub weights: DistanceWeights,
    /// Number of lowest-cost segment candidates retained per alignment column (must be `>= 1`).
    pub top_candidates_per_column: usize,
    /// Maximum number of partial hypotheses kept per step of beam search (must be `>= 1`).
    pub beam_width: usize,
    /// Maximum number of ranked proto-form candidates returned (must be `>= 1`).
    pub max_results: usize,
    /// Whether `None` (absent in proto-form / epenthetic in daughters) is considered as a column
    /// candidate and during guided deletion refinement.
    pub allow_epenthesis: bool,
    /// Whether guided reconstruction runs bounded 1-edit local refinement when no beam candidate
    /// achieves `total_distance == 0 && all_matched()`.
    pub refine: bool,
    /// Maximum number of deterministic local-refinement descent rounds in guided mode.
    pub max_refinement_steps: usize,
    /// Number of nearest inventory neighbors tried per segment position during substitution
    /// refinement (must be `>= 1` when `refine` is `true`).
    pub max_refinement_neighbors: usize,
    /// When `true`, ignores prosodic stress mismatches during guided verification and ranking.
    pub ignore_stress: bool,
}

impl Default for ReconstructConfig {
    fn default() -> Self {
        Self {
            weights: DistanceWeights::default(),
            top_candidates_per_column: 4,
            beam_width: 32,
            max_results: 5,
            allow_epenthesis: true,
            refine: true,
            max_refinement_steps: 3,
            max_refinement_neighbors: 6,
            ignore_stress: false,
        }
    }
}

/// A single candidate proto-segment (or `None` for absence/epenthesis) at one alignment column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnCandidate {
    /// Proposed proto-segment, or `None` if the column is attributed to daughter epenthesis.
    pub segment: Option<Segment>,
    /// Exact integer parsimony cost for this column (flat centroid or Sankoff DP at `from_stage`).
    pub cost: u64,
    /// Number of varieties in the column matching this candidate's symbol (or gap if `None`).
    pub exact_matches: usize,
}

/// Ranked proto-segment candidates inferred for a single column of a [`MultiAlignment`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnReconstruction {
    /// Zero-based index of the column in [`MultiAlignment::columns`].
    pub column_index: usize,
    /// Observed daughter reflexes in the deterministic order of [`MultiAlignment::varieties`].
    pub reflexes: Vec<Option<Segment>>,
    /// Best column candidates ordered from lowest cost to highest.
    pub candidates: Vec<ColumnCandidate>,
}

/// A ranked proto-form candidate returned by reconstruction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReconstructedCandidate {
    /// Proposed proto-form.
    pub proto: Word,
    /// Exact integer parsimony cost: sum of column costs in parsimony mode, or summed pairwise
    /// alignment distance against attested forms (uniform scale across beam and refined candidates)
    /// in guided mode.
    pub parsimony_cost: u64,
    /// Verification outcome against the [`DialectTree`] in guided mode (`None` in parsimony mode).
    pub verification: Option<ProtoVerification>,
    /// `true` if this candidate was discovered by guided local refinement rather than beam search.
    pub refined: bool,
}

/// Automated proto-form reconstruction result for a single [`CognateSet`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoReconstruction {
    /// Cognate set identifier or gloss.
    pub cognate_id: String,
    /// Resolved ancestral stage identifier in guided mode (`None` in parsimony mode).
    pub from_stage: Option<String>,
    /// Progressive multiple alignment of the input cognate set.
    pub alignment: MultiAlignment,
    /// Per-column parsimony candidates.
    pub columns: Vec<ColumnReconstruction>,
    /// Ranked proto-form candidates (up to [`ReconstructConfig::max_results`]).
    pub candidates: Vec<ReconstructedCandidate>,
    /// Number of candidate hypotheses discarded in guided mode because derivation returned an
    /// [`EngineError`](crate::engine::EngineError).
    pub discarded_candidates: usize,
}

impl ProtoReconstruction {
    /// Returns the top-ranked reconstructed candidate, if any.
    #[must_use]
    pub fn best(&self) -> Option<&ReconstructedCandidate> {
        self.candidates.first()
    }
}

/// Aggregated reconstruction results across a batch of [`CognateSet`] entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchReconstruction {
    /// Individual cognate-set reconstructions in input order.
    pub results: Vec<ProtoReconstruction>,
    /// Total number of cognate sets processed.
    pub total_sets: usize,
    /// Number of sets whose best candidate achieved an exact match across all attested stages
    /// (always `0` in parsimony mode).
    pub exact_matches: usize,
    /// Sum of best verification distances in guided mode, or best parsimony costs in parsimony
    /// mode.
    pub total_distance: u64,
}

/// Reconstructs proto-form candidates for `set` by minimizing exact integer feature distance per
/// alignment column against `inventory` (tree-agnostic flat centroid parsimony).
///
/// # Errors
///
/// - [`ComparativeError::EmptyInventory`] if `inventory` contains no segments.
/// - [`ComparativeError::InvalidReconstructConfig`] if `config` has a zero bound.
pub fn reconstruct_parsimony(
    set: &CognateSet,
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Result<ProtoReconstruction, ComparativeError> {
    validate_inputs(inventory, config)?;
    let alignment = align_cognates(set, &config.weights);
    let columns = reconstruct_columns_flat(&alignment, inventory, config);
    let beam = generate_beam_candidates(&columns, config.beam_width, true);

    let mut candidates: Vec<ReconstructedCandidate> = beam
        .into_iter()
        .filter(|(proto, _)| alignment.is_empty() || !proto.is_empty())
        .map(|(proto, parsimony_cost)| ReconstructedCandidate {
            proto,
            parsimony_cost,
            verification: None,
            refined: false,
        })
        .collect();

    if !alignment.is_empty()
        && candidates.is_empty()
        && let Some(fallback) = fallback_non_empty_parsimony(&alignment, inventory, config)
    {
        candidates.push(fallback);
    }

    candidates.sort_by(cmp_parsimony_candidates);
    candidates.truncate(config.max_results);

    Ok(ProtoReconstruction {
        cognate_id: set.id().to_owned(),
        from_stage: None,
        alignment,
        columns,
        candidates,
        discarded_candidates: 0,
    })
}

/// Reconstructs proto-form candidates for `set` guided by a [`DialectTree`].
///
/// Uses exact integer Sankoff phylogenetic parsimony over the active subtree rooted at
/// `from_stage` (defaults to `tree.root_id()`) to generate per-column candidates, combines them
/// via deterministic beam search, evaluates candidates with [`verify_proto`] (tolerating
/// per-candidate [`EngineError`](crate::engine::EngineError)s), and optionally performs bounded
/// 1-edit local refinement before ranking.
///
/// # Errors
///
/// - [`ComparativeError::EmptyInventory`] if `inventory` contains no segments.
/// - [`ComparativeError::InvalidReconstructConfig`] if `config` has a zero bound.
/// - [`ComparativeError::UnknownStage`] if `from_stage` or any variety in `set` does not exist in
///   `tree`.
/// - [`ComparativeError::StageNotDescendant`] if a variety in `set` exists in `tree` but is not in
///   the subtree rooted at `from_stage`.
pub fn reconstruct_guided(
    set: &CognateSet,
    tree: &DialectTree,
    inventory: &Inventory,
    from_stage: Option<&str>,
    config: &ReconstructConfig,
) -> Result<ProtoReconstruction, ComparativeError> {
    validate_inputs(inventory, config)?;
    let resolved_from = validate_tree_stages(set, tree, from_stage)?;

    let effective_weights = effective_weights(config);
    let alignment = align_cognates(set, &effective_weights);
    let columns = reconstruct_columns_sankoff(&alignment, tree, resolved_from, inventory, config);
    let beam = generate_beam_candidates(&columns, config.beam_width, false);

    let verify_cfg = VerifyConfig {
        weights: config.weights,
        ignore_stress: config.ignore_stress,
    };

    let mut evaluated = BTreeSet::new();
    let mut candidates = Vec::new();
    let mut discarded_candidates = 0_usize;

    for (proto, _sankoff_cost) in beam {
        if !evaluated.insert(proto.clone()) {
            continue;
        }
        match evaluate_candidate(set, tree, inventory, from_stage, &proto, &verify_cfg)? {
            Some(verification) => {
                let parsimony_cost = compute_alignment_parsimony(&proto, set, &effective_weights);
                candidates.push(ReconstructedCandidate {
                    proto,
                    parsimony_cost,
                    verification: Some(verification),
                    refined: false,
                });
            }
            None => discarded_candidates += 1,
        }
    }

    if config.refine && config.max_refinement_steps > 0 {
        run_local_refinement(
            set,
            tree,
            inventory,
            from_stage,
            config,
            &effective_weights,
            &verify_cfg,
            &mut evaluated,
            &mut candidates,
            &mut discarded_candidates,
        )?;
    }

    candidates.sort_by(cmp_guided_candidates);
    candidates.truncate(config.max_results);

    Ok(ProtoReconstruction {
        cognate_id: set.id().to_owned(),
        from_stage: Some(resolved_from.to_owned()),
        alignment,
        columns,
        candidates,
        discarded_candidates,
    })
}

/// Runs [`reconstruct_parsimony`] across a batch of [`CognateSet`] entries.
///
/// # Errors
///
/// Propagates the first [`ComparativeError`] returned by [`reconstruct_parsimony`].
pub fn reconstruct_batch_parsimony(
    sets: &[CognateSet],
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Result<BatchReconstruction, ComparativeError> {
    validate_inputs(inventory, config)?;
    let mut results = Vec::with_capacity(sets.len());
    let mut total_distance = 0_u64;

    for set in sets {
        let rec = reconstruct_parsimony(set, inventory, config)?;
        if let Some(best) = rec.best() {
            total_distance = total_distance.saturating_add(best.parsimony_cost);
        }
        results.push(rec);
    }

    Ok(BatchReconstruction {
        total_sets: results.len(),
        results,
        exact_matches: 0,
        total_distance,
    })
}

/// Runs [`reconstruct_guided`] across a batch of [`CognateSet`] entries.
///
/// # Errors
///
/// Propagates the first [`ComparativeError`] returned by [`reconstruct_guided`].
pub fn reconstruct_batch_guided(
    sets: &[CognateSet],
    tree: &DialectTree,
    inventory: &Inventory,
    from_stage: Option<&str>,
    config: &ReconstructConfig,
) -> Result<BatchReconstruction, ComparativeError> {
    validate_inputs(inventory, config)?;
    if let Some(stage) = from_stage
        && tree.node(stage).is_none()
    {
        return Err(ComparativeError::UnknownStage {
            stage_id: stage.to_owned(),
        });
    }

    let mut results = Vec::with_capacity(sets.len());
    let mut exact_matches = 0_usize;
    let mut total_distance = 0_u64;

    for set in sets {
        let rec = reconstruct_guided(set, tree, inventory, from_stage, config)?;
        if let Some(best) = rec.best()
            && let Some(ref ver) = best.verification
        {
            if ver.all_matched() {
                exact_matches += 1;
            }
            total_distance = total_distance.saturating_add(ver.total_distance);
        }
        results.push(rec);
    }

    Ok(BatchReconstruction {
        total_sets: results.len(),
        results,
        exact_matches,
        total_distance,
    })
}

fn validate_inputs(
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Result<(), ComparativeError> {
    if inventory.is_empty() {
        return Err(ComparativeError::EmptyInventory);
    }
    if config.top_candidates_per_column == 0 {
        return Err(ComparativeError::InvalidReconstructConfig(
            "top_candidates_per_column must be at least 1".to_owned(),
        ));
    }
    if config.beam_width == 0 {
        return Err(ComparativeError::InvalidReconstructConfig(
            "beam_width must be at least 1".to_owned(),
        ));
    }
    if config.max_results == 0 {
        return Err(ComparativeError::InvalidReconstructConfig(
            "max_results must be at least 1".to_owned(),
        ));
    }
    if config.refine && config.max_refinement_neighbors == 0 {
        return Err(ComparativeError::InvalidReconstructConfig(
            "max_refinement_neighbors must be at least 1 when refine is enabled".to_owned(),
        ));
    }
    Ok(())
}

fn validate_tree_stages<'a>(
    set: &CognateSet,
    tree: &'a DialectTree,
    from_stage: Option<&str>,
) -> Result<&'a str, ComparativeError> {
    let resolved_from = from_stage.unwrap_or_else(|| tree.root_id());
    let Some(node) = tree.node(resolved_from) else {
        return Err(ComparativeError::UnknownStage {
            stage_id: resolved_from.to_owned(),
        });
    };
    let resolved_from = node.id();

    for variety in set.forms().keys() {
        let Some(ancestry) = tree.ancestry(variety) else {
            return Err(ComparativeError::UnknownStage {
                stage_id: variety.clone(),
            });
        };
        if !ancestry.contains(&resolved_from) {
            return Err(ComparativeError::StageNotDescendant {
                from_stage: resolved_from.to_owned(),
                target_stage: variety.clone(),
            });
        }
    }

    Ok(resolved_from)
}

const fn effective_weights(config: &ReconstructConfig) -> DistanceWeights {
    if config.ignore_stress {
        DistanceWeights {
            stress: 0,
            ..config.weights
        }
    } else {
        config.weights
    }
}

fn infer_column_stress(reflexes: &[Option<Segment>], bundle: &FeatureBundle) -> Stress {
    if !bundle.syllabic {
        let any_stressed_nonsyllabic = reflexes
            .iter()
            .flatten()
            .any(|seg| !seg.bundle.syllabic && seg.stress != Stress::Unstressed);
        if !any_stressed_nonsyllabic {
            return Stress::Unstressed;
        }
    }

    let mut unstressed = 0_usize;
    let mut secondary = 0_usize;
    let mut primary = 0_usize;
    for seg in reflexes.iter().flatten() {
        match seg.stress {
            Stress::Unstressed => unstressed += 1,
            Stress::Secondary => secondary += 1,
            Stress::Primary => primary += 1,
        }
    }

    // Tie-break order: Unstressed > Secondary > Primary (conservative against duplicate primaries).
    if primary > unstressed && primary > secondary {
        Stress::Primary
    } else if secondary > unstressed && secondary >= primary {
        Stress::Secondary
    } else {
        Stress::Unstressed
    }
}

fn reconstruct_columns_flat(
    alignment: &MultiAlignment,
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Vec<ColumnReconstruction> {
    let gap = u64::from(config.weights.gap_penalty);
    let mut columns = Vec::with_capacity(alignment.len());

    for (column_index, reflexes) in alignment.columns().iter().enumerate() {
        let mut candidates =
            Vec::with_capacity(inventory.len() + usize::from(config.allow_epenthesis));

        for (symbol, bundle) in inventory.iter() {
            let stress = infer_column_stress(reflexes, bundle);
            let seg = Segment::new(symbol, *bundle, stress);
            let mut cost = 0_u64;
            let mut exact_matches = 0_usize;

            for reflex in reflexes {
                match reflex {
                    Some(att) => {
                        cost = cost.saturating_add(u64::from(segment_distance(
                            &seg,
                            att,
                            &config.weights,
                        )));
                        if att.symbol == symbol {
                            exact_matches += 1;
                        }
                    }
                    None => {
                        cost = cost.saturating_add(gap);
                    }
                }
            }

            candidates.push(ColumnCandidate {
                segment: Some(seg),
                cost,
                exact_matches,
            });
        }

        if config.allow_epenthesis {
            let mut cost = 0_u64;
            let mut exact_matches = 0_usize;
            for reflex in reflexes {
                if reflex.is_some() {
                    cost = cost.saturating_add(gap);
                } else {
                    exact_matches += 1;
                }
            }
            candidates.push(ColumnCandidate {
                segment: None,
                cost,
                exact_matches,
            });
        }

        candidates.sort_by(cmp_column_candidates);
        candidates.truncate(config.top_candidates_per_column);

        columns.push(ColumnReconstruction {
            column_index,
            reflexes: reflexes.clone(),
            candidates,
        });
    }

    columns
}

fn reconstruct_columns_sankoff(
    alignment: &MultiAlignment,
    tree: &DialectTree,
    resolved_from: &str,
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Vec<ColumnReconstruction> {
    let inv_segments: Vec<(&str, FeatureBundle)> = inventory
        .iter()
        .map(|(sym, bundle)| (sym, *bundle))
        .collect();
    let n_inv = inv_segments.len();
    let n_states = n_inv + 1; // index `n_inv` represents `None` (gap / deletion).
    let gap = u64::from(config.weights.gap_penalty);

    let sym_to_idx: BTreeMap<&str, usize> = inv_segments
        .iter()
        .enumerate()
        .map(|(idx, (sym, _))| (*sym, idx))
        .collect();

    // Precompute symmetric transition cost matrix C(x, y) over Sigma_all = Inventory U {None}.
    let mut trans = vec![0_u64; n_states * n_states];
    for i in 0..n_states {
        for j in (i + 1)..n_states {
            let cost = if i < n_inv && j < n_inv {
                u64::from(feature_distance(
                    &inv_segments[i].1,
                    &inv_segments[j].1,
                    &config.weights,
                ))
            } else {
                gap
            };
            trans[i * n_states + j] = cost;
            trans[j * n_states + i] = cost;
        }
    }

    // Build active subtree restricted to ancestors of attested varieties from `resolved_from`.
    let mut active_nodes = BTreeSet::new();
    active_nodes.insert(resolved_from);
    for variety in alignment.varieties() {
        if let Some(ancestry) = tree.ancestry(variety)
            && let Some(pos) = ancestry.iter().position(|&id| id == resolved_from)
        {
            active_nodes.extend(ancestry[pos..].iter().copied());
        }
    }

    let mut active_children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &node_id in &active_nodes {
        let kids: Vec<&str> = tree
            .children_of(node_id)
            .iter()
            .map(String::as_str)
            .filter(|kid| active_nodes.contains(kid))
            .collect();
        active_children.insert(node_id, kids);
    }

    // Deterministic iterative postorder traversal rooted at `resolved_from`.
    let mut postorder = Vec::with_capacity(active_nodes.len());
    let mut stack = vec![(resolved_from, false)];
    while let Some((node_id, expanded)) = stack.pop() {
        if expanded {
            postorder.push(node_id);
        } else {
            stack.push((node_id, true));
            if let Some(kids) = active_children.get(node_id) {
                for &kid in kids.iter().rev() {
                    stack.push((kid, false));
                }
            }
        }
    }

    let variety_row: BTreeMap<&str, usize> = alignment
        .varieties()
        .iter()
        .enumerate()
        .map(|(row, name)| (name.as_str(), row))
        .collect();

    let state_to_reflex_cost = |state: usize, reflex: Option<&Segment>| -> u64 {
        match (state < n_inv, reflex) {
            (false, None) => 0,
            (true, None) | (false, Some(_)) => gap,
            (true, Some(seg)) => {
                if let Some(&idx) = sym_to_idx.get(seg.symbol.as_str()) {
                    trans[state * n_states + idx]
                } else {
                    u64::from(feature_distance(
                        &inv_segments[state].1,
                        &seg.bundle,
                        &config.weights,
                    ))
                }
            }
        }
    };

    let mut columns = Vec::with_capacity(alignment.len());
    for (column_index, reflexes) in alignment.columns().iter().enumerate() {
        let mut dp: BTreeMap<&str, Vec<u64>> = BTreeMap::new();

        for &node_id in &postorder {
            let kids = active_children.get(node_id).map_or(&[][..], Vec::as_slice);
            let attested = variety_row.get(node_id).and_then(|&row| reflexes.get(row));

            let mut scores = vec![u64::MAX; n_states];
            if kids.is_empty() {
                if let Some(reflex) = attested {
                    match reflex {
                        None => {
                            scores[n_inv] = 0;
                        }
                        Some(seg) => {
                            if let Some(&idx) = sym_to_idx.get(seg.symbol.as_str()) {
                                scores[idx] = 0;
                            } else {
                                for (x, score) in scores.iter_mut().enumerate() {
                                    *score = state_to_reflex_cost(x, Some(seg));
                                }
                            }
                        }
                    }
                } else {
                    scores.fill(0);
                }
            } else {
                for (x, score) in scores.iter_mut().enumerate() {
                    let mut total = attested.map_or(0_u64, |r| state_to_reflex_cost(x, r.as_ref()));
                    let row_offset = x * n_states;
                    for &kid in kids {
                        if let Some(kid_dp) = dp.get(kid) {
                            let best_kid = (0..n_states).fold(u64::MAX, |acc, y| {
                                acc.min(sat_inf_add(trans[row_offset + y], kid_dp[y]))
                            });
                            total = sat_inf_add(total, best_kid);
                        }
                    }
                    *score = total;
                }
            }

            dp.insert(node_id, scores);
        }

        let root_scores = dp.get(resolved_from);
        let mut candidates = Vec::with_capacity(n_inv + usize::from(config.allow_epenthesis));

        for (idx, (symbol, bundle)) in inv_segments.iter().enumerate() {
            let cost = root_scores
                .and_then(|scores| scores.get(idx))
                .copied()
                .unwrap_or(u64::MAX);
            let exact_matches = reflexes
                .iter()
                .filter(|r| r.as_ref().is_some_and(|seg| seg.symbol == *symbol))
                .count();
            let stress = infer_column_stress(reflexes, bundle);
            candidates.push(ColumnCandidate {
                segment: Some(Segment::new(*symbol, *bundle, stress)),
                cost,
                exact_matches,
            });
        }

        if config.allow_epenthesis {
            let cost = root_scores
                .and_then(|scores| scores.get(n_inv))
                .copied()
                .unwrap_or(u64::MAX);
            let exact_matches = reflexes.iter().filter(|r| r.is_none()).count();
            candidates.push(ColumnCandidate {
                segment: None,
                cost,
                exact_matches,
            });
        }

        candidates.sort_by(cmp_column_candidates);
        candidates.truncate(config.top_candidates_per_column);

        columns.push(ColumnReconstruction {
            column_index,
            reflexes: reflexes.clone(),
            candidates,
        });
    }

    columns
}

const fn sat_inf_add(a: u64, b: u64) -> u64 {
    if a == u64::MAX || b == u64::MAX {
        u64::MAX
    } else {
        a.saturating_add(b)
    }
}

fn fallback_non_empty_parsimony(
    alignment: &MultiAlignment,
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Option<ReconstructedCandidate> {
    let gap = u64::from(config.weights.gap_penalty);
    let none_costs: Vec<u64> = alignment
        .columns()
        .iter()
        .map(|reflexes| {
            reflexes.iter().fold(0_u64, |acc, r| {
                if r.is_some() {
                    acc.saturating_add(gap)
                } else {
                    acc
                }
            })
        })
        .collect();
    let all_none_total = none_costs
        .iter()
        .fold(0_u64, |acc, &c| acc.saturating_add(c));

    let mut best: Option<(u64, usize, Segment)> = None;
    for (col_idx, reflexes) in alignment.columns().iter().enumerate() {
        let base_other_cols = all_none_total.saturating_sub(none_costs[col_idx]);
        for (symbol, bundle) in inventory.iter() {
            let stress = infer_column_stress(reflexes, bundle);
            let seg = Segment::new(symbol, *bundle, stress);
            let mut col_cost = 0_u64;
            let mut exact_matches = 0_usize;
            for reflex in reflexes {
                match reflex {
                    Some(att) => {
                        col_cost = col_cost.saturating_add(u64::from(segment_distance(
                            &seg,
                            att,
                            &config.weights,
                        )));
                        if att.symbol == symbol {
                            exact_matches += 1;
                        }
                    }
                    None => col_cost = col_cost.saturating_add(gap),
                }
            }
            let total_cost = base_other_cols.saturating_add(col_cost);
            let replace = match &best {
                None => true,
                Some((best_cost, best_exact, best_seg)) => {
                    (total_cost, Reverse(exact_matches), seg.symbol.as_str())
                        < (*best_cost, Reverse(*best_exact), best_seg.symbol.as_str())
                }
            };
            if replace {
                best = Some((total_cost, exact_matches, seg));
            }
        }
    }

    best.map(|(parsimony_cost, _, seg)| ReconstructedCandidate {
        proto: Word::new(vec![seg]),
        parsimony_cost,
        verification: None,
        refined: false,
    })
}

fn generate_beam_candidates(
    columns: &[ColumnReconstruction],
    beam_width: usize,
    prefer_longer: bool,
) -> Vec<(Word, u64)> {
    let mut beam: Vec<(Word, u64)> = vec![(Word::new(Vec::new()), 0)];

    for col in columns {
        let mut next: BTreeMap<Word, u64> = BTreeMap::new();
        for (prefix, prefix_cost) in &beam {
            for cand in &col.candidates {
                let mut segs = prefix.segments().to_vec();
                if let Some(ref seg) = cand.segment {
                    segs.push(seg.clone());
                }
                let word = Word::new(segs);
                let total_cost = prefix_cost.saturating_add(cand.cost);
                next.entry(word)
                    .and_modify(|existing| {
                        if total_cost < *existing {
                            *existing = total_cost;
                        }
                    })
                    .or_insert(total_cost);
            }
        }

        let mut ranked: Vec<(Word, u64)> = next.into_iter().collect();
        ranked.sort_by(|(w1, c1), (w2, c2)| {
            let len_ord = if prefer_longer {
                Reverse(w1.len()).cmp(&Reverse(w2.len()))
            } else {
                w1.len().cmp(&w2.len())
            };
            c1.cmp(c2)
                .then(len_ord)
                .then_with(|| w1.to_spaced().cmp(&w2.to_spaced()))
        });
        ranked.truncate(beam_width);
        beam = ranked;
    }

    beam
}

fn evaluate_candidate(
    set: &CognateSet,
    tree: &DialectTree,
    inventory: &Inventory,
    from_stage: Option<&str>,
    proto: &Word,
    verify_cfg: &VerifyConfig,
) -> Result<Option<ProtoVerification>, ComparativeError> {
    let hypothesis = ProtoHypothesis::new(
        set.id(),
        proto.clone(),
        from_stage.map(str::to_owned),
        set.forms().clone(),
    )?;
    match verify_proto(tree, inventory, &hypothesis, verify_cfg) {
        Ok(verification) => Ok(Some(verification)),
        Err(ComparativeError::Engine { .. }) => Ok(None),
        Err(other) => Err(other),
    }
}

#[allow(clippy::too_many_arguments)]
fn run_local_refinement(
    set: &CognateSet,
    tree: &DialectTree,
    inventory: &Inventory,
    from_stage: Option<&str>,
    config: &ReconstructConfig,
    effective_weights: &DistanceWeights,
    verify_cfg: &VerifyConfig,
    evaluated: &mut BTreeSet<Word>,
    candidates: &mut Vec<ReconstructedCandidate>,
    discarded_candidates: &mut usize,
) -> Result<(), ComparativeError> {
    let has_exact_match = |cands: &[ReconstructedCandidate]| {
        cands.iter().any(|c| {
            c.verification
                .as_ref()
                .is_some_and(|v| v.total_distance == 0 && v.all_matched())
        })
    };

    if has_exact_match(candidates) {
        return Ok(());
    }

    // Initial de-epenthesis pass over beam candidates to recover shared daughter insertions /
    // diphthongizations where `None` could not rank within `top_candidates_per_column`.
    if config.allow_epenthesis {
        let beam_protos: Vec<Word> = candidates.iter().map(|c| c.proto.clone()).collect();
        for proto in &beam_protos {
            let segs = proto.segments();
            if segs.len() <= 1 {
                continue;
            }
            for pos in 0..segs.len() {
                let mut shortened = Vec::with_capacity(segs.len() - 1);
                shortened.extend_from_slice(&segs[..pos]);
                shortened.extend_from_slice(&segs[pos + 1..]);
                let neighbor = Word::new(shortened);
                if !evaluated.insert(neighbor.clone()) {
                    continue;
                }
                match evaluate_candidate(set, tree, inventory, from_stage, &neighbor, verify_cfg)? {
                    Some(verification) => {
                        let parsimony_cost =
                            compute_alignment_parsimony(&neighbor, set, effective_weights);
                        candidates.push(ReconstructedCandidate {
                            proto: neighbor,
                            parsimony_cost,
                            verification: Some(verification),
                            refined: true,
                        });
                    }
                    None => *discarded_candidates += 1,
                }
            }
        }
    }

    let mut expanded = BTreeSet::new();

    for _ in 0..config.max_refinement_steps {
        if has_exact_match(candidates) {
            break;
        }

        let mut seeds = Vec::with_capacity(2);
        if let Some(best_guided) = candidates
            .iter()
            .filter(|c| !expanded.contains(&c.proto))
            .min_by(|a, b| cmp_guided_candidates(a, b))
            .cloned()
            && expanded.insert(best_guided.proto.clone())
        {
            seeds.push(best_guided.proto);
        }
        if let Some(best_parsimony) = candidates
            .iter()
            .filter(|c| !expanded.contains(&c.proto))
            .min_by(|a, b| cmp_parsimony_candidates(a, b))
            .cloned()
            && expanded.insert(best_parsimony.proto.clone())
        {
            seeds.push(best_parsimony.proto);
        }
        if seeds.is_empty() {
            break;
        }

        for seed in seeds {
            let neighbors = generate_one_edit_neighbors(&seed, inventory, config);
            for neighbor in neighbors {
                if !evaluated.insert(neighbor.clone()) {
                    continue;
                }
                match evaluate_candidate(set, tree, inventory, from_stage, &neighbor, verify_cfg)? {
                    Some(verification) => {
                        let parsimony_cost =
                            compute_alignment_parsimony(&neighbor, set, effective_weights);
                        candidates.push(ReconstructedCandidate {
                            proto: neighbor,
                            parsimony_cost,
                            verification: Some(verification),
                            refined: true,
                        });
                    }
                    None => *discarded_candidates += 1,
                }
            }
        }
    }
    Ok(())
}

fn generate_one_edit_neighbors(
    proto: &Word,
    inventory: &Inventory,
    config: &ReconstructConfig,
) -> Vec<Word> {
    let segs = proto.segments();
    let mut neighbors = Vec::new();
    let inv_entries: Vec<(&str, FeatureBundle)> = inventory.iter().map(|(s, b)| (s, *b)).collect();

    // 1. Single-position substitutions by nearest distinct inventory segments.
    for (pos, seg) in segs.iter().enumerate() {
        let mut ranked_subs: Vec<(u32, &str, FeatureBundle)> = inv_entries
            .iter()
            .filter(|(sym, _)| *sym != seg.symbol)
            .map(|(sym, bundle)| {
                (
                    feature_distance(&seg.bundle, bundle, &config.weights),
                    *sym,
                    *bundle,
                )
            })
            .collect();
        ranked_subs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        ranked_subs.truncate(config.max_refinement_neighbors);

        for (_, sym, bundle) in ranked_subs {
            let next_stress = if seg.bundle.syllabic && !bundle.syllabic {
                Stress::Unstressed
            } else {
                seg.stress
            };
            let mut next = segs.to_vec();
            next[pos] = Segment::new(sym, bundle, next_stress);
            neighbors.push(Word::new(next));
        }
    }

    // 2. Single-position deletions (handles shared daughter epenthesis / diphthongization).
    if config.allow_epenthesis && segs.len() > 1 {
        for pos in 0..segs.len() {
            let mut next = Vec::with_capacity(segs.len() - 1);
            next.extend_from_slice(&segs[..pos]);
            next.extend_from_slice(&segs[pos + 1..]);
            neighbors.push(Word::new(next));
        }
    }

    // 3. Prosodic stress adjustments on syllabic segments.
    if !config.ignore_stress {
        for (pos, seg) in segs.iter().enumerate() {
            if !seg.bundle.syllabic {
                continue;
            }
            let toggled = match seg.stress {
                Stress::Primary => Stress::Unstressed,
                Stress::Unstressed | Stress::Secondary => Stress::Primary,
            };
            let mut flip = segs.to_vec();
            flip[pos].stress = toggled;
            neighbors.push(Word::new(flip));

            // Also try shifting any existing primary stress exclusively to `pos`.
            if seg.stress != Stress::Primary
                && segs.iter().any(|other| other.stress == Stress::Primary)
            {
                let mut shifted = segs.to_vec();
                for s in &mut shifted {
                    if s.stress == Stress::Primary {
                        s.stress = Stress::Unstressed;
                    }
                }
                shifted[pos].stress = Stress::Primary;
                neighbors.push(Word::new(shifted));
            }
        }
    }

    neighbors
}

fn compute_alignment_parsimony(proto: &Word, set: &CognateSet, weights: &DistanceWeights) -> u64 {
    set.forms().values().fold(0_u64, |acc, form| {
        acc.saturating_add(align_pair(proto, form, weights).cost())
    })
}

fn cmp_column_candidates(a: &ColumnCandidate, b: &ColumnCandidate) -> Ordering {
    a.cost
        .cmp(&b.cost)
        .then_with(|| Reverse(a.exact_matches).cmp(&Reverse(b.exact_matches)))
        .then_with(|| a.segment.is_none().cmp(&b.segment.is_none()))
        .then_with(|| {
            let sa = a.segment.as_ref().map(|s| s.symbol.as_str());
            let sb = b.segment.as_ref().map(|s| s.symbol.as_str());
            sa.cmp(&sb)
        })
}

fn cmp_parsimony_candidates(a: &ReconstructedCandidate, b: &ReconstructedCandidate) -> Ordering {
    a.parsimony_cost
        .cmp(&b.parsimony_cost)
        .then_with(|| Reverse(a.proto.len()).cmp(&Reverse(b.proto.len())))
        .then_with(|| a.proto.to_spaced().cmp(&b.proto.to_spaced()))
}

fn cmp_guided_candidates(a: &ReconstructedCandidate, b: &ReconstructedCandidate) -> Ordering {
    let dist_a = a
        .verification
        .as_ref()
        .map_or(u64::MAX, |v| v.total_distance);
    let dist_b = b
        .verification
        .as_ref()
        .map_or(u64::MAX, |v| v.total_distance);
    let match_a = a.verification.as_ref().map_or(0, |v| v.matched_count);
    let match_b = b.verification.as_ref().map_or(0, |v| v.matched_count);

    dist_a
        .cmp(&dist_b)
        .then_with(|| Reverse(match_a).cmp(&Reverse(match_b)))
        .then_with(|| a.parsimony_cost.cmp(&b.parsimony_cost))
        .then_with(|| a.proto.len().cmp(&b.proto.len()))
        .then_with(|| a.proto.to_spaced().cmp(&b.proto.to_spaced()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{
        ApplicationMode, ContextElement, DialectNode, Pattern, ReplacementItem, Rule,
    };
    use crate::phonology::{Backness, Height, Manner, Place};

    fn sample_inventory() -> Result<Inventory, Box<dyn std::error::Error>> {
        let mut inv = Inventory::new();
        inv.insert(
            "p",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false),
        )?;
        inv.insert(
            "b",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, true),
        )?;
        inv.insert(
            "t",
            FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false),
        )?;
        inv.insert(
            "d",
            FeatureBundle::consonant(Manner::Stop, Place::Alveolar, true),
        )?;
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "e",
            FeatureBundle::vowel(Height::MidHigh, Backness::Front, false),
        )?;
        inv.insert(
            "i",
            FeatureBundle::vowel(Height::High, Backness::Front, false),
        )?;
        inv.insert(
            "j",
            FeatureBundle::consonant(Manner::Approximant, Place::Palatal, true),
        )?;
        inv.insert(
            "h",
            FeatureBundle::consonant(Manner::Fricative, Place::Glottal, false),
        )?;
        Ok(inv)
    }

    #[test]
    fn parsimony_reconstructs_majority_consensus_and_validates_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let set = CognateSet::new(
            "father",
            BTreeMap::from([
                ("a".to_owned(), Word::from_spaced("p ˈa t a", &inv)?),
                ("b".to_owned(), Word::from_spaced("p ˈa d a", &inv)?),
                ("c".to_owned(), Word::from_spaced("p ˈa t a", &inv)?),
            ]),
        )?;

        let rec = reconstruct_parsimony(&set, &inv, &ReconstructConfig::default())?;
        assert_eq!(rec.cognate_id, "father");
        assert_eq!(rec.from_stage, None);
        assert_eq!(rec.discarded_candidates, 0);
        let best = rec.best().ok_or("expected best candidate")?;
        assert_eq!(best.proto.to_spaced(), "p ˈa t a");
        assert_eq!(best.parsimony_cost, 2); // voicing diff on `b`'s `d`
        assert!(best.verification.is_none());
        assert!(!best.refined);

        // Validation errors.
        assert_eq!(
            reconstruct_parsimony(&set, &Inventory::new(), &ReconstructConfig::default()),
            Err(ComparativeError::EmptyInventory)
        );
        assert!(matches!(
            reconstruct_parsimony(
                &set,
                &inv,
                &ReconstructConfig {
                    beam_width: 0,
                    ..ReconstructConfig::default()
                }
            ),
            Err(ComparativeError::InvalidReconstructConfig(_))
        ));
        assert!(matches!(
            reconstruct_parsimony(
                &set,
                &inv,
                &ReconstructConfig {
                    refine: true,
                    max_refinement_neighbors: 0,
                    ..ReconstructConfig::default()
                }
            ),
            Err(ComparativeError::InvalidReconstructConfig(_))
        ));
        Ok(())
    }

    #[test]
    fn sankoff_balances_nested_subgroups_unlike_flat_centroid()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        // Subgroup `sub` has 3 daughters (`d1`, `d2`, `d3`) with `d`, while sister `out` has `t`.
        // Flat centroid prefers `d` (3 vs 1), whereas Sankoff at `proto` treats `sub` and `out`
        // equally (cost 2 for both `t` and `d`, neither over-weighted by subgroup size).
        let tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("sub", "Sub", Some("proto".to_owned()), vec![]),
            DialectNode::new("d1", "D1", Some("sub".to_owned()), vec![]),
            DialectNode::new("d2", "D2", Some("sub".to_owned()), vec![]),
            DialectNode::new("d3", "D3", Some("sub".to_owned()), vec![]),
            DialectNode::new("out", "Out", Some("proto".to_owned()), vec![]),
        ])?;

        let set = CognateSet::new(
            "sub_bias",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("d", &inv)?),
                ("d2".to_owned(), Word::from_spaced("d", &inv)?),
                ("d3".to_owned(), Word::from_spaced("d", &inv)?),
                ("out".to_owned(), Word::from_spaced("t", &inv)?),
            ]),
        )?;

        let alignment = align_cognates(&set, &DistanceWeights::default());
        let flat = reconstruct_columns_flat(&alignment, &inv, &ReconstructConfig::default());
        let sankoff = reconstruct_columns_sankoff(
            &alignment,
            &tree,
            "proto",
            &inv,
            &ReconstructConfig::default(),
        );

        let flat_t = flat[0]
            .candidates
            .iter()
            .find(|c| c.segment.as_ref().is_some_and(|s| s.symbol == "t"))
            .ok_or("missing t in flat")?;
        let flat_d = flat[0]
            .candidates
            .iter()
            .find(|c| c.segment.as_ref().is_some_and(|s| s.symbol == "d"))
            .ok_or("missing d in flat")?;
        assert_eq!(flat_d.cost, 2);
        assert_eq!(flat_t.cost, 6);

        let sk_t = sankoff[0]
            .candidates
            .iter()
            .find(|c| c.segment.as_ref().is_some_and(|s| s.symbol == "t"))
            .ok_or("missing t in sankoff")?;
        let sk_d = sankoff[0]
            .candidates
            .iter()
            .find(|c| c.segment.as_ref().is_some_and(|s| s.symbol == "d"))
            .ok_or("missing d in sankoff")?;
        assert_eq!(sk_d.cost, 2);
        assert_eq!(sk_t.cost, 2);
        Ok(())
    }

    #[test]
    fn guided_reconstruction_recovers_diphthongization_and_tolerates_engine_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        // Both daughters diphthongize `e > j e`, and `d2` also voices `t > d`.
        // Also add a rule in `d1` that errors on `h` (maps `h` to missing symbol `z`) to verify
        // per-candidate EngineError tolerance without aborting reconstruction.
        let diph = Rule::new(
            "diph",
            "e > j $1",
            vec![Pattern::Literal("e".to_owned())],
            vec![
                ReplacementItem::Literal("j".to_owned()),
                ReplacementItem::Mutate {
                    source_index: 0,
                    mutation: crate::engine::SegmentMutation::new(),
                },
            ],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let voice_t = Rule::new(
            "voice_t",
            "t > d",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let h_breaks = Rule::new(
            "h_breaks",
            "h > z (unmapped)",
            vec![Pattern::Literal("h".to_owned())],
            vec![ReplacementItem::Literal("z".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new(
                "d1",
                "D1",
                Some("proto".to_owned()),
                vec![diph.clone(), h_breaks],
            ),
            DialectNode::new("d2", "D2", Some("proto".to_owned()), vec![diph, voice_t]),
        ])?;

        // Daughters share epenthetic `j`, so beam starts with `p j ˈe t a` and refinement deletes `j`
        // to find exact `*p ˈe t a` with total_distance == 0.
        let set = CognateSet::new(
            "shared_diph",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("p j ˈe t a", &inv)?),
                ("d2".to_owned(), Word::from_spaced("p j ˈe d a", &inv)?),
            ]),
        )?;
        let rec = reconstruct_guided(&set, &tree, &inv, None, &ReconstructConfig::default())?;
        let best = rec.best().ok_or("expected reconstructed candidate")?;
        assert_eq!(best.proto.to_spaced(), "p ˈe t a");
        assert!(
            best.verification
                .as_ref()
                .is_some_and(|v| v.all_matched() && v.total_distance == 0)
        );

        // When a candidate containing `h` fails derivation, reconstruction discards it gracefully.
        let h_set = CognateSet::new(
            "has_h",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("h ˈa", &inv)?),
                ("d2".to_owned(), Word::from_spaced("h ˈa", &inv)?),
            ]),
        )?;
        let h_rec = reconstruct_guided(&h_set, &tree, &inv, None, &ReconstructConfig::default())?;
        assert!(h_rec.discarded_candidates > 0);
        assert!(!h_rec.candidates.is_empty());

        // Stress-shift recovery via refinement when one daughter shifted stress.
        let shift_rule = Rule::new(
            "shift_stress",
            "final a takes stress in d2",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::LiteralWithStress {
                symbol: "a".to_owned(),
                stress: crate::phonology::LiteralStress::Set(Stress::Primary),
            }],
            vec![],
            vec![ContextElement::WordBoundary],
            ApplicationMode::Simultaneous,
        )?;
        let stress_tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("d1", "D1", Some("proto".to_owned()), vec![]),
            DialectNode::new("d2", "D2", Some("proto".to_owned()), vec![shift_rule]),
        ])?;
        let stress_set = CognateSet::new(
            "stress_shift",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("p ˈi t a", &inv)?),
                ("d2".to_owned(), Word::from_spaced("p ˈi t ˈa", &inv)?),
            ]),
        )?;
        let s_rec = reconstruct_guided(
            &stress_set,
            &stress_tree,
            &inv,
            None,
            &ReconstructConfig::default(),
        )?;
        let s_best = s_rec.best().ok_or("expected stress candidate")?;
        assert_eq!(s_best.proto.to_spaced(), "p ˈi t a");
        assert!(
            s_best
                .verification
                .as_ref()
                .is_some_and(ProtoVerification::all_matched)
        );
        Ok(())
    }

    #[test]
    fn parsimony_prefers_longer_form_on_ties_and_never_returns_empty_for_non_empty_inputs()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;

        // Tie between preserving `a` (deletion in `b`) vs dropping `a` (epenthesis in `a`):
        // longer form `p ˈi t a` wins over `p ˈi t`.
        let apocope = CognateSet::new(
            "apocope",
            BTreeMap::from([
                ("a".to_owned(), Word::from_spaced("p ˈi t a", &inv)?),
                ("b".to_owned(), Word::from_spaced("p ˈi t", &inv)?),
            ]),
        )?;
        let rec = reconstruct_parsimony(&apocope, &inv, &ReconstructConfig::default())?;
        assert_eq!(
            rec.best().map(|c| c.proto.to_spaced()).as_deref(),
            Some("p ˈi t a")
        );

        // Divergent forms (`a` vs `p`) align as `(-, p)` + `(a, -)`, so `*p a`, `*a`, and `*p`
        // tie at cost 20; parsimony prefers the longer `*p a` and never emits empty `""`.
        let divergent = CognateSet::new(
            "div",
            BTreeMap::from([
                ("a".to_owned(), Word::from_spaced("a", &inv)?),
                ("b".to_owned(), Word::from_spaced("p", &inv)?),
            ]),
        )?;
        let div_rec = reconstruct_parsimony(&divergent, &inv, &ReconstructConfig::default())?;
        assert!(div_rec.candidates.iter().all(|c| !c.proto.is_empty()));
        assert_eq!(
            div_rec.best().map(|c| c.proto.to_spaced()).as_deref(),
            Some("p a")
        );

        // Even with `top_candidates_per_column = 1` where every column has majority gaps,
        // fallback guarantees a non-empty proto-form.
        let sparse = CognateSet::new(
            "sparse",
            BTreeMap::from([
                ("a".to_owned(), Word::from_spaced("a", &inv)?),
                ("b".to_owned(), Word::from_spaced("p", &inv)?),
                ("c".to_owned(), Word::from_spaced("t", &inv)?),
            ]),
        )?;
        let sparse_rec = reconstruct_parsimony(
            &sparse,
            &inv,
            &ReconstructConfig {
                top_candidates_per_column: 1,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(sparse_rec.best().is_some_and(|c| !c.proto.is_empty()));

        // All-empty input forms still legitimately reconstruct an empty proto-form.
        let all_empty = CognateSet::new(
            "empty",
            BTreeMap::from([
                ("a".to_owned(), Word::new(Vec::new())),
                ("b".to_owned(), Word::new(Vec::new())),
            ]),
        )?;
        let empty_rec = reconstruct_parsimony(&all_empty, &inv, &ReconstructConfig::default())?;
        assert_eq!(empty_rec.best().map(|c| c.proto.len()), Some(0));
        Ok(())
    }

    #[test]
    fn guided_edge_cases_cover_no_epenthesis_no_refine_internal_attested_all_discarded_and_stress_guard()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;

        // 1. Substitution refinement must NOT transfer Stress::Primary from vowel `ˈi` to
        // non-syllabic approximant `j`.
        let neighbors = generate_one_edit_neighbors(
            &Word::from_spaced("p ˈi", &inv)?,
            &inv,
            &ReconstructConfig {
                max_refinement_neighbors: inv.len(),
                ..ReconstructConfig::default()
            },
        );
        for neighbor in &neighbors {
            for seg in neighbor.segments() {
                if !seg.bundle.syllabic {
                    assert_eq!(
                        seg.stress,
                        Stress::Unstressed,
                        "non-syllabic segment {:?} unexpectedly carried stress in {}",
                        seg.symbol,
                        neighbor.to_spaced()
                    );
                }
            }
        }

        // 2. `allow_epenthesis = false` excludes `None` from root column candidates while still
        // allowing daughter deletions inside Sankoff DP.
        let voice_t = Rule::new(
            "voice_t",
            "t > d",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let drop_d = Rule::new(
            "drop_d",
            "d > ∅",
            vec![Pattern::Literal("d".to_owned())],
            vec![],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("mid", "Mid", Some("proto".to_owned()), vec![voice_t]),
            DialectNode::new("leaf_a", "Leaf A", Some("mid".to_owned()), vec![drop_d]),
            DialectNode::new("leaf_b", "Leaf B", Some("proto".to_owned()), vec![]),
        ])?;

        let set_del = CognateSet::new(
            "elision",
            BTreeMap::from([
                ("leaf_a".to_owned(), Word::from_spaced("p ˈa", &inv)?),
                ("leaf_b".to_owned(), Word::from_spaced("p ˈa t", &inv)?),
            ]),
        )?;
        let no_ep = reconstruct_guided(
            &set_del,
            &tree,
            &inv,
            None,
            &ReconstructConfig {
                allow_epenthesis: false,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(
            no_ep
                .columns
                .iter()
                .all(|col| col.candidates.iter().all(|c| c.segment.is_some()))
        );
        assert_eq!(
            no_ep.best().map(|c| c.proto.to_spaced()).as_deref(),
            Some("p ˈa t")
        );

        // 3. Non-leaf attested stage (`mid` attested alongside its child `leaf_a`) exercises
        // internal-node `attested_cost` in Sankoff DP.
        let internal_set = CognateSet::new(
            "internal_stage",
            BTreeMap::from([
                ("mid".to_owned(), Word::from_spaced("p ˈa d", &inv)?),
                ("leaf_a".to_owned(), Word::from_spaced("p ˈa", &inv)?),
            ]),
        )?;
        let internal_rec = reconstruct_guided(
            &internal_set,
            &tree,
            &inv,
            None,
            &ReconstructConfig::default(),
        )?;
        assert!(
            internal_rec
                .best()
                .and_then(|c| c.verification.as_ref())
                .is_some_and(ProtoVerification::all_matched)
        );

        // 4. `refine = false` and `max_refinement_steps = 0` produce no refined candidates.
        let no_ref = reconstruct_guided(
            &set_del,
            &tree,
            &inv,
            None,
            &ReconstructConfig {
                refine: false,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(no_ref.candidates.iter().all(|c| !c.refined));

        let zero_steps = reconstruct_guided(
            &set_del,
            &tree,
            &inv,
            None,
            &ReconstructConfig {
                max_refinement_steps: 0,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(zero_steps.candidates.iter().all(|c| !c.refined));

        // 5. All candidates discarded when every derivation fails produces empty candidates and
        // accurate `discarded_candidates` count without erroring.
        let always_fail = Rule::new(
            "always_fail",
            "any segment > z (missing)",
            vec![Pattern::Features(crate::phonology::FeaturePattern::new())],
            vec![ReplacementItem::Literal("z".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let failing_tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("d1", "D1", Some("proto".to_owned()), vec![always_fail]),
            DialectNode::new("d2", "D2", Some("proto".to_owned()), vec![]),
        ])?;
        let fail_set = CognateSet::new(
            "all_discarded",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("p a", &inv)?),
                ("d2".to_owned(), Word::from_spaced("p a", &inv)?),
            ]),
        )?;
        let discarded = reconstruct_guided(
            &fail_set,
            &failing_tree,
            &inv,
            None,
            &ReconstructConfig {
                allow_epenthesis: false,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(discarded.candidates.is_empty());
        assert!(discarded.discarded_candidates > 0);

        // 6. `reconstruct_batch_guided` with empty sets validates `from_stage`, and extreme
        // `u32::MAX` weights saturate cleanly without overflow or panic.
        assert_eq!(
            reconstruct_batch_guided(
                &[],
                &tree,
                &inv,
                Some("missing"),
                &ReconstructConfig::default(),
            ),
            Err(ComparativeError::UnknownStage {
                stage_id: "missing".to_owned(),
            })
        );
        let max_weights = DistanceWeights {
            gap_penalty: u32::MAX,
            vowel_consonant_penalty: u32::MAX,
            place_step: u32::MAX,
            place_missing: u32::MAX,
            height_step: u32::MAX,
            height_missing: u32::MAX,
            backness_step: u32::MAX,
            backness_missing: u32::MAX,
            voiced: u32::MAX,
            aspirated: u32::MAX,
            palatalized: u32::MAX,
            labialized: u32::MAX,
            rounded: u32::MAX,
            syllabic: u32::MAX,
            long: u32::MAX,
            stress: u32::MAX,
        };
        let extreme_cfg = ReconstructConfig {
            weights: max_weights,
            beam_width: 4,
            max_refinement_steps: 1,
            ..ReconstructConfig::default()
        };
        assert!(reconstruct_parsimony(&set_del, &inv, &extreme_cfg).is_ok());
        assert!(reconstruct_guided(&set_del, &tree, &inv, None, &extreme_cfg).is_ok());

        // 7. `ignore_stress: true` in guided mode accepts stress-only differences as exact.
        let stress_diff_set = CognateSet::new(
            "ignore_stress",
            BTreeMap::from([
                ("leaf_b".to_owned(), Word::from_spaced("p ˈa t", &inv)?),
                ("mid".to_owned(), Word::from_spaced("p a d", &inv)?),
            ]),
        )?;
        let lenient = reconstruct_guided(
            &stress_diff_set,
            &tree,
            &inv,
            None,
            &ReconstructConfig {
                ignore_stress: true,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(
            lenient
                .best()
                .and_then(|c| c.verification.as_ref())
                .is_some_and(ProtoVerification::all_matched)
        );
        Ok(())
    }

    #[test]
    fn guided_parsimony_cost_uses_single_alignment_scale_for_beam_candidates()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        // Nested tree where Sankoff cost differs from flat pairwise-alignment sum:
        // `proto -> mid -> { l1, l2 }` and `proto -> l3`.
        // For `l1 = p a`, `l2 = p a`, `l3 = t a`:
        // - Sankoff gives `*t a` cost `3` (`proto(t) -> mid(p)` = 3, `proto(t) -> l3(t)` = 0),
        // - Flat pairwise alignment sum gives `*t a` cost `6` (`3 + 3 + 0`).
        let tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("mid", "Mid", Some("proto".to_owned()), vec![]),
            DialectNode::new("l1", "L1", Some("mid".to_owned()), vec![]),
            DialectNode::new("l2", "L2", Some("mid".to_owned()), vec![]),
            DialectNode::new("l3", "L3", Some("proto".to_owned()), vec![]),
        ])?;
        let set = CognateSet::new(
            "nested_scale",
            BTreeMap::from([
                ("l1".to_owned(), Word::from_spaced("p a", &inv)?),
                ("l2".to_owned(), Word::from_spaced("p a", &inv)?),
                ("l3".to_owned(), Word::from_spaced("t a", &inv)?),
            ]),
        )?;
        let cfg = ReconstructConfig {
            refine: false,
            max_results: 10,
            ..ReconstructConfig::default()
        };
        let rec = reconstruct_guided(&set, &tree, &inv, None, &cfg)?;
        let eff_weights = effective_weights(&cfg);
        assert!(rec.candidates.iter().all(|c| !c.refined));
        for cand in &rec.candidates {
            let expected = compute_alignment_parsimony(&cand.proto, &set, &eff_weights);
            assert_eq!(
                cand.parsimony_cost,
                expected,
                "beam candidate {} must use alignment parsimony scale",
                cand.proto.to_spaced()
            );
        }
        // Specifically verify `*t a` is present and carries alignment cost 6 (not Sankoff cost 3).
        let ta = rec
            .candidates
            .iter()
            .find(|c| c.proto.to_spaced() == "t a")
            .ok_or("expected beam candidate `t a`")?;
        let sankoff_t_cost = rec.columns[0]
            .candidates
            .iter()
            .find(|c| c.segment.as_ref().is_some_and(|s| s.symbol == "t"))
            .map(|c| c.cost)
            .ok_or("expected column candidate `t`")?;
        assert_ne!(
            ta.parsimony_cost, sankoff_t_cost,
            "test must distinguish Sankoff column cost from pairwise alignment parsimony"
        );
        assert_eq!(ta.parsimony_cost, 6);
        Ok(())
    }

    #[test]
    fn parsimony_beam_pruning_prefers_longer_form_on_cost_ties()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        // Column 0: `[a, a]` -> `a` (cost 0).
        // Column 1: `[p, None]` -> `p` (cost 10) ties with `None` (cost 10).
        // With `beam_width: 1`, beam pruning itself decides whether `"a p"` (len 2) or `"a"`
        // (len 1) survives.
        let set = CognateSet::new(
            "beam_longer",
            BTreeMap::from([
                ("w1".to_owned(), Word::from_spaced("a p", &inv)?),
                ("w2".to_owned(), Word::from_spaced("a", &inv)?),
            ]),
        )?;
        let rec = reconstruct_parsimony(
            &set,
            &inv,
            &ReconstructConfig {
                top_candidates_per_column: 2,
                beam_width: 1,
                max_results: 1,
                ..ReconstructConfig::default()
            },
        )?;
        assert_eq!(
            rec.best().map(|c| c.proto.to_spaced()).as_deref(),
            Some("a p")
        );
        Ok(())
    }

    #[test]
    fn parsimony_non_empty_fallback_recovers_segment_when_all_columns_pick_none()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        // With `a`, `p`, and empty word `""`, every alignment column has 1 segment and 2 gaps,
        // so `None` (cost 10) strictly beats any segment (cost 20). With
        // `top_candidates_per_column: 1`, every column selects only `None`, leaving the beam
        // with only `""` and triggering `fallback_non_empty_parsimony`.
        let set = CognateSet::new(
            "all_none_fallback",
            BTreeMap::from([
                ("w1".to_owned(), Word::from_spaced("a", &inv)?),
                ("w2".to_owned(), Word::from_spaced("p", &inv)?),
                ("w3".to_owned(), Word::new(vec![])),
            ]),
        )?;
        let rec = reconstruct_parsimony(
            &set,
            &inv,
            &ReconstructConfig {
                top_candidates_per_column: 1,
                beam_width: 4,
                max_results: 5,
                allow_epenthesis: true,
                ..ReconstructConfig::default()
            },
        )?;
        assert!(!rec.columns.is_empty());
        assert!(
            rec.columns
                .iter()
                .all(|col| col.candidates.len() == 1 && col.candidates[0].segment.is_none())
        );
        let best = rec.best().ok_or("expected non-empty fallback candidate")?;
        assert_eq!(best.proto.to_spaced(), "a");
        assert_eq!(best.parsimony_cost, 30);
        Ok(())
    }
}
