//! Rule engine: rules, contexts, error types, execution, derivation traces, and dialect trees.

pub mod applier;
pub mod dialect;
pub mod error;
pub mod rule;
pub mod trace;

pub use applier::{
    MAX_CONTEXT_STATES, apply_rule, apply_rule_with_syllables, derive, derive_with_syllables,
};
pub use dialect::{DialectNode, DialectTrace, DialectTree, StageTrace, TreeDerivation};
pub use error::{DialectError, EngineError, RuleError};
pub use rule::{
    ApplicationMode, ConstrainedPattern, ContextElement, Environment, MAX_RULE_VARIABLES,
    NaturalClass, Pattern, PatternBase, ReplacementItem, Rule, SegmentMutation,
};
pub use trace::{DerivationStep, DerivationTrace};
