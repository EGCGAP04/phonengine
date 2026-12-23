//! Deterministic comparative reconstruction: phonological distance, cognate alignment,
//! sound-correspondence tables, and proto-form verification against a
//! [`DialectTree`](crate::engine::DialectTree).

pub mod align;
pub mod correspondence;
pub mod distance;
pub mod error;
pub mod reconstruct;
pub mod verify;

pub use align::{
    AlignedPair, CognateSet, MultiAlignment, PairwiseAlignment, align_cognates, align_pair,
};
pub use correspondence::{
    CorrespondenceConfig, CorrespondenceEntry, CorrespondenceOccurrence, CorrespondenceTable,
    SegmentContext, WordPosition, extract_correspondences,
};
pub use distance::{DistanceWeights, feature_distance, manner_distance, segment_distance};
pub use error::ComparativeError;
pub use reconstruct::{
    BatchReconstruction, ColumnCandidate, ColumnReconstruction, ProtoReconstruction,
    ReconstructConfig, ReconstructedCandidate, reconstruct_batch_guided,
    reconstruct_batch_parsimony, reconstruct_guided, reconstruct_parsimony,
};
pub use verify::{
    BatchVerification, ProtoHypothesis, ProtoVerification, ReflexComparison, VerifyConfig,
    verify_proto, verify_proto_batch,
};
