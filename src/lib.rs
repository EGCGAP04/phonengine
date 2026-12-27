//! PhonEngine: deterministic phonological evolution and comparative reconstruction engine.

pub mod comparative;
pub mod dsl;
pub mod engine;
pub mod phonology;

pub use comparative::{
    AlignedPair, BatchReconstruction, BatchVerification, CognateSet, ColumnCandidate,
    ColumnReconstruction, ComparativeError, CorrespondenceConfig, CorrespondenceEntry,
    CorrespondenceOccurrence, CorrespondenceTable, DistanceWeights, MultiAlignment,
    PairwiseAlignment, ProtoHypothesis, ProtoReconstruction, ProtoVerification, ReconstructConfig,
    ReconstructedCandidate, ReflexComparison, SegmentContext, VerifyConfig, WordPosition,
    align_cognates, align_pair, extract_correspondences, feature_distance, manner_distance,
    reconstruct_batch_guided, reconstruct_batch_parsimony, reconstruct_guided,
    reconstruct_parsimony, segment_distance, verify_proto, verify_proto_batch,
};
pub use dsl::{
    DslError, DslErrorKind, Program, Span, TokenizeError, TokenizeErrorKind, parse_program,
    tokenize_word,
};
pub use engine::{
    ApplicationMode, ConstrainedPattern, ContextElement, DerivationStep, DerivationTrace,
    DialectError, DialectNode, DialectTrace, DialectTree, EngineError, Environment,
    MAX_CONTEXT_STATES, MAX_RULE_VARIABLES, NaturalClass, Pattern, PatternBase, ReplacementItem,
    Rule, RuleError, SegmentMutation, StageTrace, TreeDerivation, apply_rule,
    apply_rule_with_syllables, derive, derive_with_syllables,
};
pub use phonology::{
    Backness, FeatureBundle, FeatureDomain, FeatureField, FeatureMutation, FeaturePattern,
    FeatureVar, FeatureVarValue, FieldMatch, FieldUpdate, Height, Inventory, InventoryError,
    LiteralStress, Manner, OnsetSlot, Place, Segment, Stress, StressMatch, StressUpdate, Syllable,
    SyllableConfig, SyllableMatch, SyllableWeight, VarBindings, VarPolarity, Word, WordSyllables,
    sonority_rank, syllabify,
};
