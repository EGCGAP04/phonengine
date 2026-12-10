//! Deterministic pairwise and progressive multiple cognate alignment.

use std::collections::BTreeMap;

use crate::phonology::{Segment, Word};

use super::distance::{DistanceWeights, segment_distance};
use super::error::ComparativeError;

/// A single column in a [`PairwiseAlignment`].
///
/// At least one of `left` or `right` is always `Some`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedPair {
    /// Aligned segment from the left word, or `None` for a gap (`∅`).
    pub left: Option<Segment>,
    /// Aligned segment from the right word, or `None` for a gap (`∅`).
    pub right: Option<Segment>,
}

/// Optimal global alignment between two [`Word`]s produced by [`align_pair`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairwiseAlignment {
    columns: Vec<AlignedPair>,
    cost: u64,
}

impl PairwiseAlignment {
    /// Returns the aligned columns in left-to-right order.
    #[must_use]
    pub fn columns(&self) -> &[AlignedPair] {
        &self.columns
    }

    /// Returns the total exact integer alignment cost.
    #[must_use]
    pub const fn cost(&self) -> u64 {
        self.cost
    }

    /// Returns the number of aligned columns.
    #[must_use]
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Returns `true` when both aligned words are empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }
}

/// Validated set of cognate forms across two or more varieties/dialects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CognateSet {
    id: String,
    forms: BTreeMap<String, Word>,
}

impl CognateSet {
    /// Validates and constructs a [`CognateSet`].
    ///
    /// # Errors
    ///
    /// - [`ComparativeError::EmptyCognateId`] if `id` is empty or whitespace-only.
    /// - [`ComparativeError::EmptyVarietyId`] if any variety identifier is empty or
    ///   whitespace-only.
    /// - [`ComparativeError::InsufficientVarieties`] if fewer than 2 varieties are supplied.
    pub fn new(
        id: impl Into<String>,
        forms: BTreeMap<String, Word>,
    ) -> Result<Self, ComparativeError> {
        let id = id.into();
        if id.trim().is_empty() {
            return Err(ComparativeError::EmptyCognateId);
        }
        for variety in forms.keys() {
            if variety.trim().is_empty() {
                return Err(ComparativeError::EmptyVarietyId);
            }
        }
        if forms.len() < 2 {
            return Err(ComparativeError::InsufficientVarieties {
                cognate_id: id,
                count: forms.len(),
            });
        }
        Ok(Self { id, forms })
    }

    /// Returns the cognate set's identifier or gloss.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the deterministic map of variety identifier to [`Word`].
    #[must_use]
    pub fn forms(&self) -> &BTreeMap<String, Word> {
        &self.forms
    }
}

/// Progressive multiple alignment of a [`CognateSet`] produced by [`align_cognates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiAlignment {
    cognate_id: String,
    varieties: Vec<String>,
    columns: Vec<Vec<Option<Segment>>>,
    cost: u64,
}

impl MultiAlignment {
    /// Returns the identifier of the aligned cognate set.
    #[must_use]
    pub fn cognate_id(&self) -> &str {
        &self.cognate_id
    }

    /// Returns the sorted list of variety identifiers matching each column's row order.
    #[must_use]
    pub fn varieties(&self) -> &[String] {
        &self.varieties
    }

    /// Returns the aligned columns; each inner `Vec` has length `self.varieties().len()`.
    #[must_use]
    pub fn columns(&self) -> &[Vec<Option<Segment>>] {
        &self.columns
    }

    /// Returns the exact Sum-of-Pairs alignment cost across all unordered variety pairs.
    #[must_use]
    pub const fn cost(&self) -> u64 {
        self.cost
    }

    /// Returns the number of aligned columns.
    #[must_use]
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    /// Returns `true` when every aligned word is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    /// Returns the aligned row for `variety`, or `None` if `variety` is not part of this alignment.
    #[must_use]
    pub fn row(&self, variety: &str) -> Option<Vec<Option<&Segment>>> {
        let idx = self.varieties.iter().position(|v| v == variety)?;
        Some(
            self.columns
                .iter()
                .map(|col| col.get(idx).and_then(Option::as_ref))
                .collect(),
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Diag,
    Up,
    Left,
}

/// Computes the deterministic Needleman-Wunsch global alignment between `left` and `right`.
///
/// Ties at equal minimum cost are broken deterministically in order `Diag > Up > Left`
/// (substitution preferred over gap in `right`, preferred over gap in `left`).
#[must_use]
pub fn align_pair(left: &Word, right: &Word, weights: &DistanceWeights) -> PairwiseAlignment {
    let left_segs = left.segments();
    let right_segs = right.segments();
    let n = left_segs.len();
    let m = right_segs.len();
    let gap = u64::from(weights.gap_penalty);

    let mut dp = vec![vec![0_u64; m + 1]; n + 1];
    let mut moves = vec![vec![Move::Diag; m + 1]; n + 1];

    for i in 1..=n {
        dp[i][0] = dp[i - 1][0].saturating_add(gap);
        moves[i][0] = Move::Up;
    }
    for j in 1..=m {
        dp[0][j] = dp[0][j - 1].saturating_add(gap);
        moves[0][j] = Move::Left;
    }

    for i in 1..=n {
        for j in 1..=m {
            let subst = u64::from(segment_distance(
                &left_segs[i - 1],
                &right_segs[j - 1],
                weights,
            ));
            let diag = dp[i - 1][j - 1].saturating_add(subst);
            let up = dp[i - 1][j].saturating_add(gap);
            let left_move = dp[i][j - 1].saturating_add(gap);

            let (best_cost, best_move) = choose_best(diag, up, left_move);
            dp[i][j] = best_cost;
            moves[i][j] = best_move;
        }
    }

    let mut columns = Vec::with_capacity(n + m);
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        match moves[i][j] {
            Move::Diag => {
                columns.push(AlignedPair {
                    left: Some(left_segs[i - 1].clone()),
                    right: Some(right_segs[j - 1].clone()),
                });
                i -= 1;
                j -= 1;
            }
            Move::Up => {
                columns.push(AlignedPair {
                    left: Some(left_segs[i - 1].clone()),
                    right: None,
                });
                i -= 1;
            }
            Move::Left => {
                columns.push(AlignedPair {
                    left: None,
                    right: Some(right_segs[j - 1].clone()),
                });
                j -= 1;
            }
        }
    }
    columns.reverse();

    PairwiseAlignment {
        columns,
        cost: dp[n][m],
    }
}

/// Computes the deterministic progressive multiple alignment of `set` using an exact integer
/// UPGMA guide tree and Sum-of-Pairs profile alignment.
#[must_use]
pub fn align_cognates(set: &CognateSet, weights: &DistanceWeights) -> MultiAlignment {
    let varieties: Vec<String> = set.forms().keys().cloned().collect();
    let words: Vec<&Word> = set.forms().values().collect();
    let k = varieties.len();

    // Initial symmetric pairwise distance matrix.
    let mut dist = vec![vec![0_u64; k]; k];
    for u in 0..k {
        for v in (u + 1)..k {
            let cost = align_pair(words[u], words[v], weights).cost();
            dist[u][v] = cost;
            dist[v][u] = cost;
        }
    }

    // Active clusters sorted strictly by their minimum variety index (`members[0]`).
    let mut clusters: Vec<ProfileCluster> = (0..k)
        .map(|idx| ProfileCluster {
            members: vec![idx],
            columns: words[idx]
                .segments()
                .iter()
                .map(|seg| vec![Some(seg.clone())])
                .collect(),
        })
        .collect();

    while clusters.len() > 1 {
        let (a_idx, b_idx) = select_closest_clusters(&clusters, &dist);
        // Remove the larger index first so `a_idx` stays valid.
        let right = clusters.remove(b_idx);
        let left = clusters.remove(a_idx);
        let merged = merge_profiles(&left, &right, weights);
        clusters.push(merged);
        clusters.sort_by_key(|cluster| cluster.members.first().copied().unwrap_or(usize::MAX));
    }

    let columns = clusters
        .into_iter()
        .next()
        .map_or_else(Vec::new, |cluster| cluster.columns);
    let cost = sum_of_pairs_cost(&columns, weights);

    MultiAlignment {
        cognate_id: set.id().to_owned(),
        varieties,
        columns,
        cost,
    }
}

struct ProfileCluster {
    /// Sorted original indices into `varieties`, matching the row order of each column.
    members: Vec<usize>,
    /// Columns of the profile (`col.len() == members.len()`).
    columns: Vec<Vec<Option<Segment>>>,
}

/// Selects the active cluster pair `(a, b)` with `a < b` minimizing UPGMA mean pairwise distance
/// via exact `u128` cross-multiplication, breaking ties lexicographically by `(min(A), min(B))`.
fn select_closest_clusters(clusters: &[ProfileCluster], dist: &[Vec<u64>]) -> (usize, usize) {
    let mut best_pair = (0, 1);
    let mut best_sum: u128 = 0;
    let mut best_denom: u128 = 0;

    for a in 0..clusters.len() {
        for b in (a + 1)..clusters.len() {
            let mut pair_sum: u128 = 0;
            for &u in &clusters[a].members {
                for &v in &clusters[b].members {
                    pair_sum = pair_sum.saturating_add(u128::from(dist[u][v]));
                }
            }
            let pair_denom = (clusters[a].members.len() as u128)
                .saturating_mul(clusters[b].members.len() as u128);

            if best_denom == 0
                || pair_sum.saturating_mul(best_denom) < best_sum.saturating_mul(pair_denom)
            {
                best_pair = (a, b);
                best_sum = pair_sum;
                best_denom = pair_denom;
            }
        }
    }

    best_pair
}

/// Aligns two profile clusters using exact integer Sum-of-Pairs Needleman-Wunsch with
/// `Diag > Up > Left` tie-breaking, then reorders rows canonically by member index.
fn merge_profiles(
    left: &ProfileCluster,
    right: &ProfileCluster,
    weights: &DistanceWeights,
) -> ProfileCluster {
    let n = left.columns.len();
    let m = right.columns.len();
    let k_left = left.members.len() as u64;
    let k_right = right.members.len() as u64;
    let gap = u64::from(weights.gap_penalty);

    let mut dp = vec![vec![0_u64; m + 1]; n + 1];
    let mut moves = vec![vec![Move::Diag; m + 1]; n + 1];

    for i in 1..=n {
        let up_cost = non_gap_count(&left.columns[i - 1])
            .saturating_mul(k_right)
            .saturating_mul(gap);
        dp[i][0] = dp[i - 1][0].saturating_add(up_cost);
        moves[i][0] = Move::Up;
    }
    for j in 1..=m {
        let left_cost = k_left
            .saturating_mul(non_gap_count(&right.columns[j - 1]))
            .saturating_mul(gap);
        dp[0][j] = dp[0][j - 1].saturating_add(left_cost);
        moves[0][j] = Move::Left;
    }

    for i in 1..=n {
        let up_step = non_gap_count(&left.columns[i - 1])
            .saturating_mul(k_right)
            .saturating_mul(gap);
        for j in 1..=m {
            let diag_step =
                profile_column_cost(&left.columns[i - 1], &right.columns[j - 1], weights);
            let left_step = k_left
                .saturating_mul(non_gap_count(&right.columns[j - 1]))
                .saturating_mul(gap);

            let diag = dp[i - 1][j - 1].saturating_add(diag_step);
            let up = dp[i - 1][j].saturating_add(up_step);
            let left_move = dp[i][j - 1].saturating_add(left_step);

            let (best_cost, best_move) = choose_best(diag, up, left_move);
            dp[i][j] = best_cost;
            moves[i][j] = best_move;
        }
    }

    // Build canonical row permutation sorting `left.members ++ right.members`.
    let mut combined: Vec<(usize, bool, usize)> =
        Vec::with_capacity(left.members.len() + right.members.len());
    for (pos, &member) in left.members.iter().enumerate() {
        combined.push((member, true, pos));
    }
    for (pos, &member) in right.members.iter().enumerate() {
        combined.push((member, false, pos));
    }
    combined.sort_by_key(|&(member, _, _)| member);
    let members: Vec<usize> = combined.iter().map(|&(member, _, _)| member).collect();

    let mut columns = Vec::with_capacity(n + m);
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        let (left_col, right_col) = match moves[i][j] {
            Move::Diag => {
                i -= 1;
                j -= 1;
                (Some(&left.columns[i]), Some(&right.columns[j]))
            }
            Move::Up => {
                i -= 1;
                (Some(&left.columns[i]), None)
            }
            Move::Left => {
                j -= 1;
                (None, Some(&right.columns[j]))
            }
        };

        let mut merged_col = Vec::with_capacity(combined.len());
        for &(_, from_left, pos) in &combined {
            let cell = if from_left {
                left_col.and_then(|col| col[pos].clone())
            } else {
                right_col.and_then(|col| col[pos].clone())
            };
            merged_col.push(cell);
        }
        columns.push(merged_col);
    }
    columns.reverse();

    ProfileCluster { members, columns }
}

const fn choose_best(diag: u64, up: u64, left: u64) -> (u64, Move) {
    if diag <= up && diag <= left {
        (diag, Move::Diag)
    } else if up <= left {
        (up, Move::Up)
    } else {
        (left, Move::Left)
    }
}

fn non_gap_count(column: &[Option<Segment>]) -> u64 {
    column.iter().filter(|cell| cell.is_some()).count() as u64
}

fn cell_pair_cost(a: Option<&Segment>, b: Option<&Segment>, weights: &DistanceWeights) -> u64 {
    match (a, b) {
        (Some(sa), Some(sb)) => u64::from(segment_distance(sa, sb, weights)),
        (Some(_), None) | (None, Some(_)) => u64::from(weights.gap_penalty),
        (None, None) => 0,
    }
}

fn profile_column_cost(
    col_a: &[Option<Segment>],
    col_b: &[Option<Segment>],
    weights: &DistanceWeights,
) -> u64 {
    let mut sum = 0_u64;
    for a in col_a {
        for b in col_b {
            sum = sum.saturating_add(cell_pair_cost(a.as_ref(), b.as_ref(), weights));
        }
    }
    sum
}

fn sum_of_pairs_cost(columns: &[Vec<Option<Segment>>], weights: &DistanceWeights) -> u64 {
    let mut total = 0_u64;
    for col in columns {
        for r1 in 0..col.len() {
            for r2 in (r1 + 1)..col.len() {
                total = total.saturating_add(cell_pair_cost(
                    col[r1].as_ref(),
                    col[r2].as_ref(),
                    weights,
                ));
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phonology::{Backness, FeatureBundle, Height, Inventory, Manner, Place};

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
            "v",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, true),
        )?;
        inv.insert(
            "r",
            FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true),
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
            "ə",
            FeatureBundle::vowel(Height::MidHigh, Backness::Central, false),
        )?;
        Ok(inv)
    }

    #[test]
    fn align_pair_aligns_voiced_stops_and_never_forces_consonant_with_vowel()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let w = DistanceWeights::default();

        let vita = Word::from_spaced("v ˈi t a", &inv)?;
        let vida = Word::from_spaced("v ˈi d a", &inv)?;
        let aligned = align_pair(&vita, &vida, &w);
        assert_eq!(aligned.len(), 4);
        assert_eq!(aligned.cost(), 2);
        assert_eq!(
            aligned.columns()[2]
                .left
                .as_ref()
                .map(|s| s.symbol.as_str()),
            Some("t")
        );
        assert_eq!(
            aligned.columns()[2]
                .right
                .as_ref()
                .map(|s| s.symbol.as_str()),
            Some("d")
        );

        // Consonant vs vowel must prefer gaps rather than substituting `t` with `a`.
        let t_only = Word::from_spaced("t", &inv)?;
        let a_only = Word::from_spaced("a", &inv)?;
        let cv = align_pair(&t_only, &a_only, &w);
        assert_eq!(cv.len(), 2);
        assert_eq!(cv.cost(), 20);
        // Tie-breaking `Up > Left` at `(1, 1)` selects `(Some("t"), None)` as the last column
        // during backtrace, so reversing yields `(None, Some("a"))` followed by `(Some("t"), None)`.
        assert!(cv.columns()[0].left.is_none());
        assert_eq!(
            cv.columns()[0].right.as_ref().map(|s| s.symbol.as_str()),
            Some("a")
        );
        assert_eq!(
            cv.columns()[1].left.as_ref().map(|s| s.symbol.as_str()),
            Some("t")
        );
        assert!(cv.columns()[1].right.is_none());

        // Empty words align with 0 columns and 0 cost.
        let empty = Word::new(vec![]);
        let ee = align_pair(&empty, &empty, &w);
        assert!(ee.is_empty());
        assert_eq!(ee.cost(), 0);
        Ok(())
    }

    #[test]
    fn align_cognates_matches_pairwise_for_two_and_spec_example_for_three()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let w = DistanceWeights::default();

        // Two-variety cognate set must match `align_pair` exactly.
        let vita = Word::from_spaced("v ˈi t a", &inv)?;
        let via = Word::from_spaced("v ˈi ə", &inv)?;
        let pair_direct = align_pair(&via, &vita, &w);
        let pair_set = CognateSet::new(
            "life_pair",
            BTreeMap::from([
                ("french".to_owned(), via.clone()),
                ("italian".to_owned(), vita.clone()),
            ]),
        )?;
        let pair_multi = align_cognates(&pair_set, &w);
        assert_eq!(pair_multi.cost(), pair_direct.cost());
        assert_eq!(pair_multi.len(), pair_direct.len());

        // Three-variety SPEC.md example: french `vˈiə`, italian `vˈita`, spanish `vˈida`.
        let vida = Word::from_spaced("v ˈi d a", &inv)?;
        let tri_set = CognateSet::new(
            "life",
            BTreeMap::from([
                ("italian".to_owned(), vita),
                ("spanish".to_owned(), vida),
                ("french".to_owned(), via),
            ]),
        )?;
        let aligned = align_cognates(&tri_set, &w);
        assert_eq!(aligned.varieties(), &["french", "italian", "spanish"]);
        assert_eq!(aligned.len(), 4);
        assert_eq!(aligned.cost(), 30);
        let fr_row: Vec<Option<&str>> = aligned
            .row("french")
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.map(|seg| seg.symbol.as_str()))
            .collect();
        let it_row: Vec<Option<&str>> = aligned
            .row("italian")
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.map(|seg| seg.symbol.as_str()))
            .collect();
        let es_row: Vec<Option<&str>> = aligned
            .row("spanish")
            .unwrap_or_default()
            .into_iter()
            .map(|s| s.map(|seg| seg.symbol.as_str()))
            .collect();
        assert_eq!(fr_row, vec![Some("v"), Some("i"), None, Some("ə")]);
        assert_eq!(it_row, vec![Some("v"), Some("i"), Some("t"), Some("a")]);
        assert_eq!(es_row, vec![Some("v"), Some("i"), Some("d"), Some("a")]);
        assert!(aligned.row("unknown").is_none());
        Ok(())
    }

    #[test]
    fn cognate_set_validates_id_variety_names_and_minimum_count()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let word = Word::from_spaced("p a", &inv)?;

        assert_eq!(
            CognateSet::new(
                "   ",
                BTreeMap::from([
                    ("a".to_owned(), word.clone()),
                    ("b".to_owned(), word.clone())
                ])
            ),
            Err(ComparativeError::EmptyCognateId)
        );
        assert_eq!(
            CognateSet::new(
                "id",
                BTreeMap::from([
                    ("".to_owned(), word.clone()),
                    ("b".to_owned(), word.clone())
                ])
            ),
            Err(ComparativeError::EmptyVarietyId)
        );
        assert_eq!(
            CognateSet::new("id", BTreeMap::from([("a".to_owned(), word)])),
            Err(ComparativeError::InsufficientVarieties {
                cognate_id: "id".to_owned(),
                count: 1,
            })
        );
        Ok(())
    }

    #[test]
    fn align_cognates_handles_four_variety_cluster_merges_and_empty_words()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let w = DistanceWeights::default();

        // Two close pairs: `{d1, d3}` (`p a t a` / `p a d a`) and `{d2, d4}` (`b e` / `b ə`).
        // UPGMA merges `{d1, d3}` and `{d2, d4}` first, then merges two 2-row profiles
        // (`k_left = 2, k_right = 2`) exercising canonical row reordering and `(None, None)` pairs.
        let quad = CognateSet::new(
            "quad",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("p a t a", &inv)?),
                ("d2".to_owned(), Word::from_spaced("b e", &inv)?),
                ("d3".to_owned(), Word::from_spaced("p a d a", &inv)?),
                ("d4".to_owned(), Word::from_spaced("b ə", &inv)?),
            ]),
        )?;
        let aligned = align_cognates(&quad, &w);
        assert_eq!(aligned.varieties(), &["d1", "d2", "d3", "d4"]);
        assert_eq!(aligned.len(), 4);
        assert!(
            aligned
                .columns()
                .iter()
                .all(|col| col.iter().any(Option::is_some))
        );
        // Reconstructing each row without gaps recovers the exact original words.
        for (variety, expected_word) in quad.forms() {
            let recovered: Vec<Segment> = aligned
                .row(variety)
                .unwrap_or_default()
                .into_iter()
                .flatten()
                .cloned()
                .collect();
            assert_eq!(Word::new(recovered), *expected_word);
        }

        // Empty words: all empty -> 0 columns, 0 cost; mixed empty + non-empty -> exact gap cost.
        let empty = Word::new(vec![]);
        let all_empty = CognateSet::new(
            "all_empty",
            BTreeMap::from([
                ("a".to_owned(), empty.clone()),
                ("b".to_owned(), empty.clone()),
                ("c".to_owned(), empty.clone()),
            ]),
        )?;
        let empty_aligned = align_cognates(&all_empty, &w);
        assert!(empty_aligned.is_empty());
        assert_eq!(empty_aligned.cost(), 0);

        let mixed_empty = CognateSet::new(
            "mixed_empty",
            BTreeMap::from([
                ("a".to_owned(), Word::from_spaced("p a", &inv)?),
                ("b".to_owned(), empty),
                ("c".to_owned(), Word::from_spaced("p a", &inv)?),
            ]),
        )?;
        let mixed_aligned = align_cognates(&mixed_empty, &w);
        assert_eq!(mixed_aligned.len(), 2);
        // Two columns each with `(p, None, p)` and `(a, None, a)` -> 2 * (10 + 10) = 40.
        assert_eq!(mixed_aligned.cost(), 40);
        Ok(())
    }
}
