//! Verification of candidate proto-forms against a [`DialectTree`].

use std::collections::BTreeMap;

use crate::engine::DialectTree;
use crate::phonology::{Inventory, Word};

use super::align::{PairwiseAlignment, align_pair};
use super::distance::DistanceWeights;
use super::error::ComparativeError;

/// A candidate proto-form paired with its attested reflexes in one or more target stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoHypothesis {
    id: String,
    proto: Word,
    from_stage: Option<String>,
    attested: BTreeMap<String, Word>,
}

impl ProtoHypothesis {
    /// Validates and constructs a [`ProtoHypothesis`].
    ///
    /// # Errors
    ///
    /// - [`ComparativeError::EmptyHypothesisId`] if `id` is empty or whitespace-only.
    /// - [`ComparativeError::EmptyVarietyId`] if `from_stage` is `Some` and empty/whitespace-only,
    ///   or if any attested stage key is empty/whitespace-only.
    /// - [`ComparativeError::EmptyAttestedSet`] if `attested` is empty.
    pub fn new(
        id: impl Into<String>,
        proto: Word,
        from_stage: Option<String>,
        attested: BTreeMap<String, Word>,
    ) -> Result<Self, ComparativeError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(ComparativeError::EmptyHypothesisId);
        }
        if let Some(ref stage) = from_stage
            && stage.trim().is_empty()
        {
            return Err(ComparativeError::EmptyVarietyId);
        }
        if attested.is_empty() {
            return Err(ComparativeError::EmptyAttestedSet { hypothesis_id: id });
        }
        for stage in attested.keys() {
            if stage.trim().is_empty() {
                return Err(ComparativeError::EmptyVarietyId);
            }
        }
        Ok(Self {
            id,
            proto,
            from_stage,
            attested,
        })
    }

    /// Returns the hypothesis identifier or gloss.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the proposed proto-form.
    #[must_use]
    pub fn proto(&self) -> &Word {
        &self.proto
    }

    /// Returns the optional ancestor stage ID (`None` means the root of the [`DialectTree`]).
    #[must_use]
    pub fn from_stage(&self) -> Option<&str> {
        self.from_stage.as_deref()
    }

    /// Returns the deterministic map of attested stage ID to daughter [`Word`].
    #[must_use]
    pub fn attested(&self) -> &BTreeMap<String, Word> {
        &self.attested
    }
}

/// Configuration for [`verify_proto`] and [`verify_proto_batch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct VerifyConfig {
    /// Phonological distance weights used when aligning predicted vs. attested reflexes.
    pub weights: DistanceWeights,
    /// When `false` (default), `exact_match` requires identical prosodic [`Stress`](crate::phonology::Stress).
    /// When `true`, `exact_match` ignores stress and alignment runs with `weights.stress = 0`.
    pub ignore_stress: bool,
}

/// Comparison between the predicted derivation and the attested form at one target stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReflexComparison {
    /// Target stage identifier.
    pub stage_id: String,
    /// Word predicted by the [`DialectTree`] sound laws.
    pub predicted: Word,
    /// Attested daughter word supplied in the hypothesis.
    pub attested: Word,
    /// Whether `predicted` matches `attested` according to [`VerifyConfig::ignore_stress`].
    pub exact_match: bool,
    /// Whether `predicted` and `attested` have identical segment symbols and bundles ignoring
    /// prosodic stress.
    pub segmental_match: bool,
    /// Optimal global alignment between `predicted` (left) and `attested` (right).
    pub alignment: PairwiseAlignment,
    /// Exact alignment distance (`alignment.cost()`).
    pub distance: u64,
}

/// Verification outcome for a single [`ProtoHypothesis`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtoVerification {
    /// Identifier of the hypothesis.
    pub id: String,
    /// Proposed proto-form.
    pub proto: Word,
    /// Resolved ancestor stage identifier (defaults to `tree.root_id()`).
    pub from_stage: String,
    /// Per-stage comparisons keyed deterministically by stage identifier.
    pub comparisons: BTreeMap<String, ReflexComparison>,
    /// Number of attested stages with `exact_match == true`.
    pub matched_count: usize,
    /// Total number of attested stages evaluated.
    pub total_count: usize,
    /// Sum of `distance` across all evaluated stages.
    pub total_distance: u64,
}

impl ProtoVerification {
    /// Returns `true` iff every attested stage matched exactly.
    #[must_use]
    pub const fn all_matched(&self) -> bool {
        self.matched_count == self.total_count
    }
}

/// Aggregated verification outcome for a batch of [`ProtoHypothesis`] entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchVerification {
    /// Individual hypothesis results in input order.
    pub results: Vec<ProtoVerification>,
    /// Total number of hypotheses evaluated.
    pub total_hypotheses: usize,
    /// Number of hypotheses where [`ProtoVerification::all_matched`] is `true`.
    pub matched_hypotheses: usize,
    /// Total number of attested reflexes evaluated across all hypotheses.
    pub total_reflexes: usize,
    /// Total number of attested reflexes that matched exactly.
    pub matched_reflexes: usize,
    /// Sum of `total_distance` across all hypotheses.
    pub total_distance: u64,
}

impl BatchVerification {
    /// Returns `true` iff every hypothesis in the batch matched completely.
    #[must_use]
    pub const fn all_matched(&self) -> bool {
        self.matched_hypotheses == self.total_hypotheses
    }
}

/// Verifies a single [`ProtoHypothesis`] against `tree` and `inventory`.
///
/// Derivation runs via [`DialectTree::derive_stages`], evaluating only the ancestor paths of the
/// attested stages (applying any root rules when `from_stage` is `None` or equals `tree.root_id()`,
/// and applying rules only on strict descendants for any intermediate `from_stage`). Unattested
/// branches are not evaluated.
///
/// # Errors
///
/// - [`ComparativeError::UnknownStage`] if `from_stage` or any attested stage does not exist in
///   `tree`.
/// - [`ComparativeError::StageNotDescendant`] if an attested stage exists in `tree` but is not in
///   the subtree rooted at `from_stage`.
/// - [`ComparativeError::Engine`] if evaluating sound laws fails on the proto-form along an
///   attested lineage.
pub fn verify_proto(
    tree: &DialectTree,
    inventory: &Inventory,
    hypothesis: &ProtoHypothesis,
    config: &VerifyConfig,
) -> Result<ProtoVerification, ComparativeError> {
    let resolved_from = hypothesis.from_stage().unwrap_or_else(|| tree.root_id());
    if tree.node(resolved_from).is_none() {
        return Err(ComparativeError::UnknownStage {
            stage_id: resolved_from.to_owned(),
        });
    }

    let mut target_stages = Vec::with_capacity(hypothesis.attested().len());
    for target_stage in hypothesis.attested().keys() {
        let Some(ancestry) = tree.ancestry(target_stage) else {
            return Err(ComparativeError::UnknownStage {
                stage_id: target_stage.clone(),
            });
        };
        if !ancestry.contains(&resolved_from) {
            return Err(ComparativeError::StageNotDescendant {
                from_stage: resolved_from.to_owned(),
                target_stage: target_stage.clone(),
            });
        }
        target_stages.push(target_stage.as_str());
    }

    let derivation = tree
        .derive_stages(
            hypothesis.proto(),
            hypothesis.from_stage(),
            &target_stages,
            inventory,
        )
        .map_err(|source| ComparativeError::Engine {
            hypothesis_id: hypothesis.id().to_owned(),
            source,
        })?;

    let effective_weights = if config.ignore_stress {
        DistanceWeights {
            stress: 0,
            ..config.weights
        }
    } else {
        config.weights
    };

    let mut comparisons = BTreeMap::new();
    let mut matched_count = 0_usize;
    let mut total_distance = 0_u64;

    for (stage_id, attested) in hypothesis.attested() {
        let Some(predicted) = derivation.word_at(stage_id) else {
            return Err(ComparativeError::StageNotDescendant {
                from_stage: resolved_from.to_owned(),
                target_stage: stage_id.clone(),
            });
        };

        let segmental_match = words_match_segmentally(predicted, attested);
        let exact_match = if config.ignore_stress {
            segmental_match
        } else {
            predicted == attested
        };
        if exact_match {
            matched_count += 1;
        }

        let alignment = align_pair(predicted, attested, &effective_weights);
        let distance = alignment.cost();
        total_distance = total_distance.saturating_add(distance);

        comparisons.insert(
            stage_id.clone(),
            ReflexComparison {
                stage_id: stage_id.clone(),
                predicted: predicted.clone(),
                attested: attested.clone(),
                exact_match,
                segmental_match,
                alignment,
                distance,
            },
        );
    }

    Ok(ProtoVerification {
        id: hypothesis.id().to_owned(),
        proto: hypothesis.proto().clone(),
        from_stage: resolved_from.to_owned(),
        total_count: comparisons.len(),
        comparisons,
        matched_count,
        total_distance,
    })
}

/// Verifies a slice of [`ProtoHypothesis`] entries against `tree` and `inventory`, aggregating
/// summary totals.
///
/// # Errors
///
/// Propagates the first [`ComparativeError`] returned by [`verify_proto`].
pub fn verify_proto_batch(
    tree: &DialectTree,
    inventory: &Inventory,
    hypotheses: &[ProtoHypothesis],
    config: &VerifyConfig,
) -> Result<BatchVerification, ComparativeError> {
    let mut results = Vec::with_capacity(hypotheses.len());
    let mut matched_hypotheses = 0_usize;
    let mut total_reflexes = 0_usize;
    let mut matched_reflexes = 0_usize;
    let mut total_distance = 0_u64;

    for hypothesis in hypotheses {
        let verification = verify_proto(tree, inventory, hypothesis, config)?;
        if verification.all_matched() {
            matched_hypotheses += 1;
        }
        total_reflexes = total_reflexes.saturating_add(verification.total_count);
        matched_reflexes = matched_reflexes.saturating_add(verification.matched_count);
        total_distance = total_distance.saturating_add(verification.total_distance);
        results.push(verification);
    }

    Ok(BatchVerification {
        total_hypotheses: results.len(),
        results,
        matched_hypotheses,
        total_reflexes,
        matched_reflexes,
        total_distance,
    })
}

fn words_match_segmentally(left: &Word, right: &Word) -> bool {
    let a = left.segments();
    let b = right.segments();
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(sa, sb)| sa.symbol == sb.symbol && sa.bundle == sb.bundle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ApplicationMode, DialectNode, Pattern, ReplacementItem, Rule};
    use crate::phonology::{Backness, FeatureBundle, Height, Manner, Place};

    fn sample_tree_and_inventory() -> Result<(DialectTree, Inventory), Box<dyn std::error::Error>> {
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

        let voice_p = Rule::new(
            "voice_p",
            "p > b",
            vec![Pattern::Literal("p".to_owned())],
            vec![ReplacementItem::Literal("b".to_owned())],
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
        let raise_a = Rule::new(
            "raise_a",
            "a > e",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;

        let tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("west", "West", Some("proto".to_owned()), vec![voice_p]),
            DialectNode::new("west_a", "West A", Some("west".to_owned()), vec![voice_t]),
            DialectNode::new("west_b", "West B", Some("west".to_owned()), vec![raise_a]),
            DialectNode::new("east", "East", Some("proto".to_owned()), vec![]),
        ])?;

        Ok((tree, inv))
    }

    #[test]
    fn verifies_exact_stress_mismatch_ignore_stress_and_intermediate_from_stage()
    -> Result<(), Box<dyn std::error::Error>> {
        let (tree, inv) = sample_tree_and_inventory()?;

        // Exact match from root.
        let ok_hyp = ProtoHypothesis::new(
            "exact",
            Word::from_spaced("p ˈa t a", &inv)?,
            None,
            BTreeMap::from([
                ("west_a".to_owned(), Word::from_spaced("b ˈa d a", &inv)?),
                ("west_b".to_owned(), Word::from_spaced("b ˈe t e", &inv)?),
                ("east".to_owned(), Word::from_spaced("p ˈa t a", &inv)?),
            ]),
        )?;
        let res = verify_proto(&tree, &inv, &ok_hyp, &VerifyConfig::default())?;
        assert!(res.all_matched());
        assert_eq!(res.from_stage, "proto");
        assert_eq!(res.matched_count, 3);
        assert_eq!(res.total_distance, 0);

        // Stress-only mismatch: exact_match=false, segmental_match=true by default; passes with ignore_stress.
        let stress_hyp = ProtoHypothesis::new(
            "stress_diff",
            Word::from_spaced("p ˈa t a", &inv)?,
            None,
            BTreeMap::from([("east".to_owned(), Word::from_spaced("p a t ˈa", &inv)?)]),
        )?;
        let strict = verify_proto(&tree, &inv, &stress_hyp, &VerifyConfig::default())?;
        assert!(!strict.all_matched());
        let east_cmp = strict.comparisons.get("east");
        assert!(east_cmp.is_some_and(|c| !c.exact_match && c.segmental_match && c.distance == 0));

        let lenient = verify_proto(
            &tree,
            &inv,
            &stress_hyp,
            &VerifyConfig {
                ignore_stress: true,
                ..VerifyConfig::default()
            },
        )?;
        assert!(lenient.all_matched());

        // Intermediate `from_stage`: proto-form already in `west` (`p` is NOT re-voiced).
        let mid_hyp = ProtoHypothesis::new(
            "from_west",
            Word::from_spaced("p ˈa t a", &inv)?,
            Some("west".to_owned()),
            BTreeMap::from([
                ("west_a".to_owned(), Word::from_spaced("p ˈa d a", &inv)?),
                ("west_b".to_owned(), Word::from_spaced("p ˈe t e", &inv)?),
            ]),
        )?;
        let mid_res = verify_proto(&tree, &inv, &mid_hyp, &VerifyConfig::default())?;
        assert!(mid_res.all_matched());
        assert_eq!(mid_res.from_stage, "west");

        // Batch verification aggregates counts and distances cleanly.
        let bad_hyp = ProtoHypothesis::new(
            "wrong",
            Word::from_spaced("p ˈa t a", &inv)?,
            None,
            BTreeMap::from([("west_a".to_owned(), Word::from_spaced("p ˈa t a", &inv)?)]),
        )?;
        let batch = verify_proto_batch(&tree, &inv, &[ok_hyp, bad_hyp], &VerifyConfig::default())?;
        assert!(!batch.all_matched());
        assert_eq!(batch.total_hypotheses, 2);
        assert_eq!(batch.matched_hypotheses, 1);
        assert_eq!(batch.total_reflexes, 4);
        assert_eq!(batch.matched_reflexes, 3);
        assert_eq!(batch.total_distance, 4); // `b` vs `p` (2) + `d` vs `t` (2)
        Ok(())
    }

    #[test]
    fn rejects_invalid_hypotheses_unknown_stages_and_non_descendants()
    -> Result<(), Box<dyn std::error::Error>> {
        let (tree, inv) = sample_tree_and_inventory()?;
        let word = Word::from_spaced("p a", &inv)?;

        assert_eq!(
            ProtoHypothesis::new(
                " ",
                word.clone(),
                None,
                BTreeMap::from([("east".to_owned(), word.clone())]),
            ),
            Err(ComparativeError::EmptyHypothesisId)
        );
        assert_eq!(
            ProtoHypothesis::new("h1", word.clone(), None, BTreeMap::new()),
            Err(ComparativeError::EmptyAttestedSet {
                hypothesis_id: "h1".to_owned(),
            })
        );
        assert_eq!(
            ProtoHypothesis::new(
                "h1",
                word.clone(),
                Some("  ".to_owned()),
                BTreeMap::from([("east".to_owned(), word.clone())]),
            ),
            Err(ComparativeError::EmptyVarietyId)
        );

        let unknown_from = ProtoHypothesis::new(
            "h_unknown_from",
            word.clone(),
            Some("missing".to_owned()),
            BTreeMap::from([("east".to_owned(), word.clone())]),
        )?;
        assert_eq!(
            verify_proto(&tree, &inv, &unknown_from, &VerifyConfig::default()),
            Err(ComparativeError::UnknownStage {
                stage_id: "missing".to_owned(),
            })
        );

        let unknown_target = ProtoHypothesis::new(
            "h_unknown_target",
            word.clone(),
            None,
            BTreeMap::from([("missing".to_owned(), word.clone())]),
        )?;
        assert_eq!(
            verify_proto(&tree, &inv, &unknown_target, &VerifyConfig::default()),
            Err(ComparativeError::UnknownStage {
                stage_id: "missing".to_owned(),
            })
        );

        let non_descendant = ProtoHypothesis::new(
            "h_non_desc",
            word.clone(),
            Some("west".to_owned()),
            BTreeMap::from([("east".to_owned(), word)]),
        )?;
        assert_eq!(
            verify_proto(&tree, &inv, &non_descendant, &VerifyConfig::default()),
            Err(ComparativeError::StageNotDescendant {
                from_stage: "west".to_owned(),
                target_stage: "east".to_owned(),
            })
        );

        // Rule evaluation failure inside the dialect tree wraps in `ComparativeError::Engine`.
        let broken_rule = Rule::new(
            "bad_literal",
            "p > z (z missing from inventory)",
            vec![Pattern::Literal("p".to_owned())],
            vec![ReplacementItem::Literal("z".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let broken_tree = DialectTree::new(vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new("healthy", "Healthy", Some("proto".to_owned()), vec![]),
            DialectNode::new(
                "broken",
                "Broken",
                Some("proto".to_owned()),
                vec![broken_rule],
            ),
        ])?;
        // Attesting only `healthy` succeeds without evaluating the broken sibling branch.
        let healthy_hyp = ProtoHypothesis::new(
            "h_healthy_only",
            Word::from_spaced("p a", &inv)?,
            None,
            BTreeMap::from([("healthy".to_owned(), Word::from_spaced("p a", &inv)?)]),
        )?;
        let healthy_res = verify_proto(&broken_tree, &inv, &healthy_hyp, &VerifyConfig::default())?;
        assert!(healthy_res.all_matched());

        let broken_hyp = ProtoHypothesis::new(
            "h_engine_err",
            Word::from_spaced("p a", &inv)?,
            None,
            BTreeMap::from([("broken".to_owned(), Word::from_spaced("p a", &inv)?)]),
        )?;
        let err = verify_proto(&broken_tree, &inv, &broken_hyp, &VerifyConfig::default());
        assert!(matches!(
            err,
            Err(ComparativeError::Engine {
                ref hypothesis_id,
                ..
            }) if hypothesis_id == "h_engine_err"
        ));
        Ok(())
    }
}
