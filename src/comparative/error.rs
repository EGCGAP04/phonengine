//! Error types for comparative reconstruction operations.

use std::error::Error;
use std::fmt;

use crate::engine::EngineError;

/// Errors returned by comparative alignment, correspondence extraction, and proto-form
/// verification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComparativeError {
    /// A [`CognateSet`](crate::comparative::CognateSet) was constructed with an empty or
    /// whitespace-only identifier.
    EmptyCognateId,
    /// A variety or stage identifier was empty or whitespace-only.
    EmptyVarietyId,
    /// A [`CognateSet`](crate::comparative::CognateSet) had fewer than 2 varieties.
    InsufficientVarieties {
        /// Identifier of the cognate set.
        cognate_id: String,
        /// Number of varieties provided.
        count: usize,
    },
    /// [`extract_correspondences`](crate::comparative::extract_correspondences) was called with an
    /// empty alignment slice.
    EmptyAlignmentList,
    /// [`CorrespondenceConfig::min_frequency`](crate::comparative::CorrespondenceConfig::min_frequency)
    /// was set to `0`.
    InvalidMinFrequency,
    /// Alignments passed to
    /// [`extract_correspondences`](crate::comparative::extract_correspondences) did not share the
    /// same variety set.
    MismatchedVarieties {
        /// Identifier of the cognate set whose varieties differed.
        cognate_id: String,
        /// Expected sorted list of variety identifiers.
        expected: Vec<String>,
        /// Actual sorted list of variety identifiers found.
        found: Vec<String>,
    },
    /// A [`ProtoHypothesis`](crate::comparative::ProtoHypothesis) was constructed with an empty or
    /// whitespace-only identifier.
    EmptyHypothesisId,
    /// A [`ProtoHypothesis`](crate::comparative::ProtoHypothesis) contained no attested daughter
    /// forms.
    EmptyAttestedSet {
        /// Identifier of the hypothesis.
        hypothesis_id: String,
    },
    /// A referenced `from_stage` or attested `stage_id` does not exist in the
    /// [`DialectTree`](crate::engine::DialectTree).
    UnknownStage {
        /// The unknown stage identifier.
        stage_id: String,
    },
    /// An attested stage exists in the [`DialectTree`](crate::engine::DialectTree) but is not in
    /// the subtree rooted at `from_stage`.
    StageNotDescendant {
        /// Ancestor stage identifier from which verification started.
        from_stage: String,
        /// Attested stage identifier outside the `from_stage` subtree.
        target_stage: String,
    },
    /// Evaluating a proto-form against the [`DialectTree`](crate::engine::DialectTree) failed.
    Engine {
        /// Identifier of the hypothesis whose derivation failed.
        hypothesis_id: String,
        /// Underlying engine error.
        source: EngineError,
    },
    /// Reconstruction was invoked with an empty [`Inventory`](crate::phonology::Inventory).
    EmptyInventory,
    /// Reconstruction configuration contained an invalid parameter value.
    InvalidReconstructConfig(String),
}

impl fmt::Display for ComparativeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCognateId => f.write_str("cognate set identifier cannot be empty"),
            Self::EmptyVarietyId => f.write_str("variety identifier cannot be empty"),
            Self::InsufficientVarieties { cognate_id, count } => write!(
                f,
                "cognate set \"{cognate_id}\" requires at least 2 varieties, found {count}"
            ),
            Self::EmptyAlignmentList => {
                f.write_str("cannot extract correspondences from an empty list of alignments")
            }
            Self::InvalidMinFrequency => {
                f.write_str("correspondence minimum frequency must be at least 1")
            }
            Self::MismatchedVarieties {
                cognate_id,
                expected,
                found,
            } => write!(
                f,
                "cognate set \"{cognate_id}\" has varieties [{}], expected [{}]",
                found.join(", "),
                expected.join(", ")
            ),
            Self::EmptyHypothesisId => {
                f.write_str("proto-form hypothesis identifier cannot be empty")
            }
            Self::EmptyAttestedSet { hypothesis_id } => write!(
                f,
                "proto-form hypothesis \"{hypothesis_id}\" must include at least one attested stage"
            ),
            Self::UnknownStage { stage_id } => {
                write!(f, "unknown dialect stage \"{stage_id}\"")
            }
            Self::StageNotDescendant {
                from_stage,
                target_stage,
            } => write!(
                f,
                "stage \"{target_stage}\" is not a descendant of \"{from_stage}\""
            ),
            Self::Engine {
                hypothesis_id,
                source,
            } => write!(f, "hypothesis \"{hypothesis_id}\": {source}"),
            Self::EmptyInventory => {
                f.write_str("cannot reconstruct proto-forms with an empty inventory")
            }
            Self::InvalidReconstructConfig(reason) => {
                write!(f, "invalid reconstruction configuration: {reason}")
            }
        }
    }
}

impl Error for ComparativeError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Engine { source, .. } => Some(source),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparative_error_variants_implement_display_and_error_source() {
        let engine_err = EngineError::UnknownStage("missing".to_owned());
        let cases: Vec<ComparativeError> = vec![
            ComparativeError::EmptyCognateId,
            ComparativeError::EmptyVarietyId,
            ComparativeError::InsufficientVarieties {
                cognate_id: "fire".to_owned(),
                count: 1,
            },
            ComparativeError::EmptyAlignmentList,
            ComparativeError::InvalidMinFrequency,
            ComparativeError::MismatchedVarieties {
                cognate_id: "fire".to_owned(),
                expected: vec!["italian".to_owned(), "spanish".to_owned()],
                found: vec!["french".to_owned(), "spanish".to_owned()],
            },
            ComparativeError::EmptyHypothesisId,
            ComparativeError::EmptyAttestedSet {
                hypothesis_id: "fire".to_owned(),
            },
            ComparativeError::UnknownStage {
                stage_id: "bogus".to_owned(),
            },
            ComparativeError::StageNotDescendant {
                from_stage: "western_romance".to_owned(),
                target_stage: "italian".to_owned(),
            },
            ComparativeError::Engine {
                hypothesis_id: "fire".to_owned(),
                source: engine_err,
            },
            ComparativeError::EmptyInventory,
            ComparativeError::InvalidReconstructConfig("beam_width must be at least 1".to_owned()),
        ];

        for err in &cases {
            assert!(!err.to_string().is_empty());
        }
        assert!(cases[0].source().is_none());
        assert!(cases[10].source().is_some());
        assert!(cases[11].source().is_none());
        assert!(cases[12].source().is_none());
    }
}
