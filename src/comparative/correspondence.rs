//! Extraction of regular sound-correspondence tables from aligned cognate sets.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt;

use super::align::MultiAlignment;
use super::error::ComparativeError;

/// Position of an aligned column within a [`MultiAlignment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WordPosition {
    /// First column of a multi-column alignment.
    Initial,
    /// Interior column (neither first nor last).
    Medial,
    /// Last column of a multi-column alignment.
    Final,
    /// Sole column of a 1-column alignment.
    Single,
}

impl fmt::Display for WordPosition {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Initial => "initial",
            Self::Medial => "medial",
            Self::Final => "final",
            Self::Single => "single",
        };
        f.write_str(label)
    }
}

/// Nearest real phonological neighbors of a variety at an aligned column (skipping alignment gaps).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SegmentContext {
    /// Preceding segment symbol in this variety, or `None` at the left word boundary `#`.
    pub left: Option<String>,
    /// Following segment symbol in this variety, or `None` at the right word boundary `#`.
    pub right: Option<String>,
}

/// Configuration for [`extract_correspondences`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CorrespondenceConfig {
    /// Minimum frequency for an entry to be classified as regular (`is_regular == true`).
    /// Must be at least `1` (default: `2`).
    pub min_frequency: usize,
    /// Whether to retain identity correspondences where all varieties share the same non-gap
    /// symbol (default: `true`).
    pub include_identity: bool,
}

impl Default for CorrespondenceConfig {
    fn default() -> Self {
        Self {
            min_frequency: 2,
            include_identity: true,
        }
    }
}

/// One occurrence of a sound correspondence inside a specific aligned cognate set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrespondenceOccurrence {
    /// Identifier of the cognate set containing this column.
    pub cognate_id: String,
    /// Zero-based column index within the cognate set's [`MultiAlignment`].
    pub column_index: usize,
    /// Position of the column within the alignment.
    pub position: WordPosition,
    /// Phonological neighbor contexts in the same order as [`CorrespondenceTable::varieties`].
    pub contexts: Vec<SegmentContext>,
}

/// Aggregated entry for one distinct tuple of reflexes across varieties.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrespondenceEntry {
    /// Intrinsic segment symbols per variety (`None` for gap `∅`), ordered matching
    /// [`CorrespondenceTable::varieties`].
    pub reflexes: Vec<Option<String>>,
    /// Number of aligned columns matching this reflex tuple.
    pub count: usize,
    /// `true` iff every variety has the exact same non-gap symbol.
    pub is_identity: bool,
    /// `true` iff `count >= table.min_frequency()`.
    pub is_regular: bool,
    /// All occurrences in deterministic input order.
    pub occurrences: Vec<CorrespondenceOccurrence>,
}

/// Deterministic sound-correspondence table extracted across aligned cognate sets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrespondenceTable {
    varieties: Vec<String>,
    min_frequency: usize,
    total_cognates: usize,
    total_columns: usize,
    entries: Vec<CorrespondenceEntry>,
}

impl CorrespondenceTable {
    /// Returns the sorted variety identifiers matching every entry's `reflexes` order.
    #[must_use]
    pub fn varieties(&self) -> &[String] {
        &self.varieties
    }

    /// Returns the minimum frequency threshold used to classify regular correspondences.
    #[must_use]
    pub const fn min_frequency(&self) -> usize {
        self.min_frequency
    }

    /// Returns the number of aligned cognate sets aggregated in this table.
    #[must_use]
    pub const fn total_cognates(&self) -> usize {
        self.total_cognates
    }

    /// Returns the total number of aligned columns inspected across all cognate sets.
    #[must_use]
    pub const fn total_columns(&self) -> usize {
        self.total_columns
    }

    /// Returns all entries sorted by descending frequency, then lexicographically by `reflexes`.
    #[must_use]
    pub fn entries(&self) -> &[CorrespondenceEntry] {
        &self.entries
    }

    /// Returns references to entries marked as regular (`count >= min_frequency`).
    #[must_use]
    pub fn regular_entries(&self) -> Vec<&CorrespondenceEntry> {
        self.entries.iter().filter(|e| e.is_regular).collect()
    }

    /// Returns references to entries below the regularity threshold (`count < min_frequency`).
    #[must_use]
    pub fn irregular_entries(&self) -> Vec<&CorrespondenceEntry> {
        self.entries.iter().filter(|e| !e.is_regular).collect()
    }

    /// Returns references to non-identity entries (where varieties show a sound shift or loss).
    #[must_use]
    pub fn non_identity_entries(&self) -> Vec<&CorrespondenceEntry> {
        self.entries.iter().filter(|e| !e.is_identity).collect()
    }
}

/// Extracts a deterministic [`CorrespondenceTable`] from one or more [`MultiAlignment`]s sharing
/// the same variety set.
///
/// # Errors
///
/// - [`ComparativeError::InvalidMinFrequency`] if `config.min_frequency == 0`.
/// - [`ComparativeError::EmptyAlignmentList`] if `alignments` is empty.
/// - [`ComparativeError::MismatchedVarieties`] if any alignment has a different variety list from
///   the first alignment.
pub fn extract_correspondences(
    alignments: &[MultiAlignment],
    config: &CorrespondenceConfig,
) -> Result<CorrespondenceTable, ComparativeError> {
    if config.min_frequency == 0 {
        return Err(ComparativeError::InvalidMinFrequency);
    }
    let Some(first) = alignments.first() else {
        return Err(ComparativeError::EmptyAlignmentList);
    };

    let varieties = first.varieties().to_vec();
    for alignment in alignments.iter().skip(1) {
        if alignment.varieties() != varieties.as_slice() {
            return Err(ComparativeError::MismatchedVarieties {
                cognate_id: alignment.cognate_id().to_owned(),
                expected: varieties,
                found: alignment.varieties().to_vec(),
            });
        }
    }

    let mut grouped: BTreeMap<Vec<Option<String>>, Vec<CorrespondenceOccurrence>> = BTreeMap::new();
    let mut total_columns = 0_usize;

    for alignment in alignments {
        let cols = alignment.columns();
        let col_count = cols.len();
        total_columns = total_columns.saturating_add(col_count);

        for (col_idx, col) in cols.iter().enumerate() {
            let reflexes: Vec<Option<String>> = col
                .iter()
                .map(|cell| cell.as_ref().map(|seg| seg.symbol.clone()))
                .collect();

            if !config.include_identity && is_identity_reflex(&reflexes) {
                continue;
            }

            let position = column_position(col_idx, col_count);
            let contexts = (0..varieties.len())
                .map(|row_idx| segment_context(cols, col_idx, row_idx))
                .collect();

            grouped
                .entry(reflexes)
                .or_default()
                .push(CorrespondenceOccurrence {
                    cognate_id: alignment.cognate_id().to_owned(),
                    column_index: col_idx,
                    position,
                    contexts,
                });
        }
    }

    let mut entries: Vec<CorrespondenceEntry> = grouped
        .into_iter()
        .map(|(reflexes, occurrences)| {
            let count = occurrences.len();
            let is_identity = is_identity_reflex(&reflexes);
            let is_regular = count >= config.min_frequency;
            CorrespondenceEntry {
                reflexes,
                count,
                is_identity,
                is_regular,
                occurrences,
            }
        })
        .collect();

    entries.sort_by(|a, b| {
        Reverse(a.count)
            .cmp(&Reverse(b.count))
            .then_with(|| a.reflexes.cmp(&b.reflexes))
    });

    Ok(CorrespondenceTable {
        varieties,
        min_frequency: config.min_frequency,
        total_cognates: alignments.len(),
        total_columns,
        entries,
    })
}

fn is_identity_reflex(reflexes: &[Option<String>]) -> bool {
    let Some(Some(first)) = reflexes.first() else {
        return false;
    };
    reflexes
        .iter()
        .all(|item| item.as_deref() == Some(first.as_str()))
}

const fn column_position(index: usize, total: usize) -> WordPosition {
    if total <= 1 {
        WordPosition::Single
    } else if index == 0 {
        WordPosition::Initial
    } else if index + 1 == total {
        WordPosition::Final
    } else {
        WordPosition::Medial
    }
}

fn segment_context(
    columns: &[Vec<Option<crate::phonology::Segment>>],
    col_idx: usize,
    row_idx: usize,
) -> SegmentContext {
    let left = (0..col_idx)
        .rev()
        .find_map(|idx| columns[idx][row_idx].as_ref().map(|seg| seg.symbol.clone()));
    let right = ((col_idx + 1)..columns.len())
        .find_map(|idx| columns[idx][row_idx].as_ref().map(|seg| seg.symbol.clone()));
    SegmentContext { left, right }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comparative::{CognateSet, DistanceWeights, align_cognates};
    use crate::phonology::{Backness, FeatureBundle, Height, Inventory, Manner, Place, Word};

    fn sample_inventory() -> Result<Inventory, Box<dyn std::error::Error>> {
        let mut inv = Inventory::new();
        inv.insert(
            "p",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false),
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
            "f",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, false),
        )?;
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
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
    fn extracts_regular_correspondences_contexts_and_filters_identity()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let w = DistanceWeights::default();

        let life = CognateSet::new(
            "life",
            BTreeMap::from([
                ("italian".to_owned(), Word::from_spaced("v ˈi t a", &inv)?),
                ("spanish".to_owned(), Word::from_spaced("v ˈi d a", &inv)?),
                ("french".to_owned(), Word::from_spaced("v ˈi ə", &inv)?),
            ]),
        )?;
        let fate = CognateSet::new(
            "fate",
            BTreeMap::from([
                ("italian".to_owned(), Word::from_spaced("f ˈa t a", &inv)?),
                ("spanish".to_owned(), Word::from_spaced("f ˈa d a", &inv)?),
                ("french".to_owned(), Word::from_spaced("f ˈa ə", &inv)?),
            ]),
        )?;
        let alignments = vec![align_cognates(&life, &w), align_cognates(&fate, &w)];

        let table = extract_correspondences(&alignments, &CorrespondenceConfig::default())?;
        assert_eq!(table.varieties(), &["french", "italian", "spanish"]);
        assert_eq!(table.total_cognates(), 2);
        assert_eq!(table.total_columns(), 8);
        assert_eq!(table.min_frequency(), 2);

        // `∅ : t : d` occurs twice in medial position between real neighbors.
        let t_shift = table
            .non_identity_entries()
            .into_iter()
            .find(|e| e.reflexes == vec![None, Some("t".to_owned()), Some("d".to_owned())]);
        assert!(t_shift.is_some());
        if let Some(entry) = t_shift {
            assert_eq!(entry.count, 2);
            assert!(entry.is_regular);
            assert!(!entry.is_identity);
            assert_eq!(entry.occurrences[0].cognate_id, "life");
            assert_eq!(entry.occurrences[0].position, WordPosition::Medial);
            // French row skips the gap to find `i` on the left and `ə` on the right.
            assert_eq!(
                entry.occurrences[0].contexts[0],
                SegmentContext {
                    left: Some("i".to_owned()),
                    right: Some("ə".to_owned()),
                }
            );
        }

        // Excluding identity correspondences leaves only `∅ : t : d` and `ə : a : a`.
        let filtered = extract_correspondences(
            &alignments,
            &CorrespondenceConfig {
                min_frequency: 2,
                include_identity: false,
            },
        )?;
        assert_eq!(filtered.entries().len(), 2);
        assert!(filtered.entries().iter().all(|e| !e.is_identity));
        assert_eq!(filtered.regular_entries().len(), 2);
        assert!(filtered.irregular_entries().is_empty());
        assert_eq!(WordPosition::Initial.to_string(), "initial");
        assert_eq!(WordPosition::Medial.to_string(), "medial");
        assert_eq!(WordPosition::Final.to_string(), "final");
        assert_eq!(WordPosition::Single.to_string(), "single");
        Ok(())
    }

    #[test]
    fn rejects_invalid_min_frequency_empty_list_and_mismatched_varieties()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = sample_inventory()?;
        let w = DistanceWeights::default();
        let pa = Word::from_spaced("p a", &inv)?;

        assert_eq!(
            extract_correspondences(
                &[],
                &CorrespondenceConfig {
                    min_frequency: 0,
                    include_identity: true,
                }
            ),
            Err(ComparativeError::InvalidMinFrequency)
        );
        assert_eq!(
            extract_correspondences(&[], &CorrespondenceConfig::default()),
            Err(ComparativeError::EmptyAlignmentList)
        );

        let a1 = align_cognates(
            &CognateSet::new(
                "one",
                BTreeMap::from([("a".to_owned(), pa.clone()), ("b".to_owned(), pa.clone())]),
            )?,
            &w,
        );
        let a2 = align_cognates(
            &CognateSet::new(
                "two",
                BTreeMap::from([("a".to_owned(), pa.clone()), ("c".to_owned(), pa)]),
            )?,
            &w,
        );
        assert_eq!(
            extract_correspondences(&[a1, a2], &CorrespondenceConfig::default()),
            Err(ComparativeError::MismatchedVarieties {
                cognate_id: "two".to_owned(),
                expected: vec!["a".to_owned(), "b".to_owned()],
                found: vec!["a".to_owned(), "c".to_owned()],
            })
        );
        Ok(())
    }
}
