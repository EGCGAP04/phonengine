//! Chronological dialect trees and multi-branch derivation traces.

use std::collections::{BTreeMap, BTreeSet};

use crate::phonology::{Inventory, SyllableConfig, Word};

use super::applier::derive_with_syllables;
use super::error::{DialectError, EngineError};
use super::rule::Rule;
use super::trace::DerivationTrace;

/// A single chronological or dialectal stage in a [`DialectTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialectNode {
    id: String,
    name: String,
    parent: Option<String>,
    rules: Vec<Rule>,
}

impl DialectNode {
    /// Creates a new [`DialectNode`] with an optional parent stage identifier and ordered rules.
    #[must_use]
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        parent: Option<String>,
        rules: Vec<Rule>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            parent,
            rules,
        }
    }

    /// Returns the stage's unique identifier.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Returns the human-readable stage name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Returns the parent stage identifier, or `None` for the root proto-language.
    #[must_use]
    pub fn parent(&self) -> Option<&str> {
        self.parent.as_deref()
    }

    /// Returns the ordered rules applied at this stage.
    #[must_use]
    pub fn rules(&self) -> &[Rule] {
        &self.rules
    }
}

/// Derivation trace recorded for one stage inside a [`DialectTree`] evaluation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageTrace {
    stage_id: String,
    stage_name: String,
    trace: DerivationTrace,
}

impl StageTrace {
    /// Returns the stage's unique identifier.
    #[must_use]
    pub fn stage_id(&self) -> &str {
        &self.stage_id
    }

    /// Returns the human-readable stage name.
    #[must_use]
    pub fn stage_name(&self) -> &str {
        &self.stage_name
    }

    /// Returns the [`DerivationTrace`] produced by this stage's rules.
    #[must_use]
    pub fn trace(&self) -> &DerivationTrace {
        &self.trace
    }

    /// Returns the output [`Word`] at the end of this stage.
    #[must_use]
    pub fn final_word(&self) -> &Word {
        self.trace.final_word()
    }
}

/// Chronological derivation from root to a single target stage in a [`DialectTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialectTrace {
    initial: Word,
    target_stage: String,
    stages: Vec<StageTrace>,
    final_word: Word,
}

impl DialectTrace {
    /// Returns the initial input word fed into the root stage.
    #[must_use]
    pub fn initial(&self) -> &Word {
        &self.initial
    }

    /// Returns the requested target stage identifier.
    #[must_use]
    pub fn target_stage(&self) -> &str {
        &self.target_stage
    }

    /// Returns the ordered stage traces from root down to [`target_stage`](Self::target_stage).
    #[must_use]
    pub fn stages(&self) -> &[StageTrace] {
        &self.stages
    }

    /// Returns the final word produced at [`target_stage`](Self::target_stage).
    #[must_use]
    pub fn final_word(&self) -> &Word {
        &self.final_word
    }
}

/// Full multi-branch derivation across every stage of a [`DialectTree`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeDerivation {
    root_id: String,
    initial: Word,
    stages: BTreeMap<String, StageTrace>,
    ancestry_paths: BTreeMap<String, Vec<String>>,
    leaves: Vec<String>,
}

impl TreeDerivation {
    /// Returns the root stage identifier.
    #[must_use]
    pub fn root_id(&self) -> &str {
        &self.root_id
    }

    /// Returns the initial input word fed into the root stage.
    #[must_use]
    pub fn initial(&self) -> &Word {
        &self.initial
    }

    /// Returns all stage traces keyed deterministically by stage identifier.
    #[must_use]
    pub fn stages(&self) -> &BTreeMap<String, StageTrace> {
        &self.stages
    }

    /// Returns the final word at `stage_id`, or `None` if `stage_id` does not exist.
    #[must_use]
    pub fn word_at(&self, stage_id: &str) -> Option<&Word> {
        self.stages.get(stage_id).map(StageTrace::final_word)
    }

    /// Returns the ordered slice of [`StageTrace`] references from root to `stage_id`.
    #[must_use]
    pub fn path_to(&self, stage_id: &str) -> Option<Vec<&StageTrace>> {
        let path_ids = self.ancestry_paths.get(stage_id)?;
        let mut path = Vec::with_capacity(path_ids.len());
        for id in path_ids {
            path.push(self.stages.get(id)?);
        }
        Some(path)
    }

    /// Returns the final word of every leaf dialect keyed deterministically by stage identifier.
    #[must_use]
    pub fn leaf_outcomes(&self) -> BTreeMap<&str, &Word> {
        let mut outcomes = BTreeMap::new();
        for leaf_id in &self.leaves {
            if let Some(stage_trace) = self.stages.get(leaf_id) {
                outcomes.insert(leaf_id.as_str(), stage_trace.final_word());
            }
        }
        outcomes
    }
}

/// Validated rooted tree of chronological and dialectal phonological stages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialectTree {
    root_id: String,
    nodes: BTreeMap<String, DialectNode>,
    children: BTreeMap<String, Vec<String>>,
    syllable_config: SyllableConfig,
}

impl DialectTree {
    /// Validates and constructs a rooted [`DialectTree`] from `nodes` using the default
    /// [`SyllableConfig`].
    ///
    /// # Errors
    ///
    /// - [`DialectError::EmptyTree`] if `nodes` is empty.
    /// - [`DialectError::EmptyStageId`] if any node has an empty or whitespace-only `id`.
    /// - [`DialectError::DuplicateStageId`] if two nodes share an `id`.
    /// - [`DialectError::DuplicateRuleId`] if two rules of the same node share an `id`.
    /// - [`DialectError::UnknownParent`] if any node references a non-existent parent.
    /// - [`DialectError::MissingRoot`] if no node has `parent: None`.
    /// - [`DialectError::MultipleRoots`] if more than one node has `parent: None`.
    /// - [`DialectError::CycleDetected`] if parent links form a cycle unreachable from the root.
    pub fn new(nodes: Vec<DialectNode>) -> Result<Self, DialectError> {
        Self::with_syllable_config(nodes, SyllableConfig::default())
    }

    /// Validates and constructs a rooted [`DialectTree`] from `nodes` with an explicit
    /// [`SyllableConfig`] shared across all stages.
    ///
    /// # Errors
    ///
    /// Same structural validation errors as [`DialectTree::new`].
    pub fn with_syllable_config(
        nodes: Vec<DialectNode>,
        syllable_config: SyllableConfig,
    ) -> Result<Self, DialectError> {
        if nodes.is_empty() {
            return Err(DialectError::EmptyTree);
        }

        let mut by_id = BTreeMap::new();
        for node in nodes {
            if node.id.trim().is_empty() {
                return Err(DialectError::EmptyStageId);
            }
            if by_id.contains_key(&node.id) {
                return Err(DialectError::DuplicateStageId(node.id));
            }
            if let Some(rule_id) = first_duplicate_rule_id(&node.rules) {
                return Err(DialectError::DuplicateRuleId {
                    stage_id: node.id.clone(),
                    rule_id: rule_id.to_owned(),
                });
            }
            by_id.insert(node.id.clone(), node);
        }

        let mut roots = Vec::new();
        let mut children: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (id, node) in &by_id {
            children.entry(id.clone()).or_default();
            match &node.parent {
                None => roots.push(id.clone()),
                Some(parent_id) => {
                    if !by_id.contains_key(parent_id) {
                        return Err(DialectError::UnknownParent {
                            stage_id: id.clone(),
                            parent_id: parent_id.clone(),
                        });
                    }
                    children
                        .entry(parent_id.clone())
                        .or_default()
                        .push(id.clone());
                }
            }
        }

        if roots.is_empty() {
            return Err(DialectError::MissingRoot);
        }
        if roots.len() > 1 {
            return Err(DialectError::MultipleRoots(roots));
        }

        let root_id = roots.swap_remove(0);
        let mut visited = BTreeSet::new();
        let mut stack = vec![root_id.clone()];
        while let Some(current_id) = stack.pop() {
            if !visited.insert(current_id.clone()) {
                continue;
            }
            if let Some(child_ids) = children.get(&current_id) {
                for child_id in child_ids.iter().rev() {
                    stack.push(child_id.clone());
                }
            }
        }

        if visited.len() < by_id.len() {
            let unvisited: BTreeSet<&str> = by_id
                .keys()
                .map(String::as_str)
                .filter(|id| !visited.contains(*id))
                .collect();
            return Err(DialectError::CycleDetected(extract_cycle(
                &by_id, &unvisited,
            )));
        }

        Ok(Self {
            root_id,
            nodes: by_id,
            children,
            syllable_config,
        })
    }

    /// Returns the [`SyllableConfig`] shared by all stages of this tree.
    #[must_use]
    pub const fn syllable_config(&self) -> &SyllableConfig {
        &self.syllable_config
    }

    /// Returns the root stage identifier.
    #[must_use]
    pub fn root_id(&self) -> &str {
        &self.root_id
    }

    /// Looks up a stage node by identifier.
    #[must_use]
    pub fn node(&self, stage_id: &str) -> Option<&DialectNode> {
        self.nodes.get(stage_id)
    }

    /// Returns all stage nodes keyed deterministically by identifier.
    #[must_use]
    pub fn nodes(&self) -> &BTreeMap<String, DialectNode> {
        &self.nodes
    }

    /// Returns the ordered child stage identifiers of `stage_id` (empty slice if leaf or unknown).
    #[must_use]
    pub fn children_of(&self, stage_id: &str) -> &[String] {
        self.children.get(stage_id).map_or(&[], Vec::as_slice)
    }

    /// Returns all leaf stage identifiers in deterministic lexicographic order.
    #[must_use]
    pub fn leaves(&self) -> Vec<&str> {
        self.children
            .iter()
            .filter_map(|(id, kids)| kids.is_empty().then_some(id.as_str()))
            .collect()
    }

    /// Returns the chronological stage ID path from root to `stage_id`, or `None` if unknown.
    #[must_use]
    pub fn ancestry(&self, stage_id: &str) -> Option<Vec<&str>> {
        let mut cursor = self
            .nodes
            .get_key_value(stage_id)
            .map(|(key, _)| key.as_str());
        cursor?;
        let mut reversed = Vec::new();
        while let Some(id) = cursor {
            reversed.push(id);
            cursor = self.nodes.get(id).and_then(DialectNode::parent);
        }
        reversed.reverse();
        Some(reversed)
    }

    /// Derives `initial` along the single chronological lineage from root to `target_stage`.
    ///
    /// # Errors
    ///
    /// - [`EngineError::UnknownStage`] if `target_stage` does not exist in this tree.
    /// - [`EngineError::StageFailed`] wrapping any error emitted while applying a stage's rules.
    pub fn derive_stage(
        &self,
        initial: &Word,
        target_stage: &str,
        inventory: &Inventory,
    ) -> Result<DialectTrace, EngineError> {
        let Some(path) = self.ancestry(target_stage) else {
            return Err(EngineError::UnknownStage(target_stage.to_owned()));
        };

        let mut current = initial.clone();
        let mut stages = Vec::with_capacity(path.len());
        for stage_id in path {
            let Some(node) = self.nodes.get(stage_id) else {
                return Err(EngineError::UnknownStage(stage_id.to_owned()));
            };
            let trace =
                derive_with_syllables(&current, &node.rules, inventory, &self.syllable_config)
                    .map_err(|err| stage_failed(stage_id, err))?;
            current = trace.final_word().clone();
            stages.push(StageTrace {
                stage_id: node.id.clone(),
                stage_name: node.name.clone(),
                trace,
            });
        }

        Ok(DialectTrace {
            initial: initial.clone(),
            target_stage: target_stage.to_owned(),
            stages,
            final_word: current,
        })
    }

    /// Derives `initial` across the entire dialect tree, reusing each shared ancestor's output.
    ///
    /// # Errors
    ///
    /// [`EngineError::StageFailed`] wrapping the first error emitted while applying a stage's rules.
    pub fn derive_tree(
        &self,
        initial: &Word,
        inventory: &Inventory,
    ) -> Result<TreeDerivation, EngineError> {
        self.derive_subset(initial, &self.root_id, true, None, inventory)
    }

    /// Derives `word_at_stage` across the subtree rooted at `start_stage`, treating `word_at_stage`
    /// as the form already produced at `start_stage` and applying rules only on strict descendants.
    ///
    /// # Errors
    ///
    /// - [`EngineError::UnknownStage`] if `start_stage` does not exist in this tree.
    /// - [`EngineError::StageFailed`] wrapping the first error emitted while applying a
    ///   descendant stage's rules.
    pub fn derive_from_stage(
        &self,
        word_at_stage: &Word,
        start_stage: &str,
        inventory: &Inventory,
    ) -> Result<TreeDerivation, EngineError> {
        self.derive_subset(word_at_stage, start_stage, false, None, inventory)
    }

    /// Derives `initial` across only the union of chronological paths from `from_stage` (defaults
    /// to [`root_id`](Self::root_id)) down to each stage in `target_stages`.
    ///
    /// When `from_stage` is `None` or equals [`root_id`](Self::root_id), the root stage's rules
    /// are applied (matching [`derive_tree`](Self::derive_tree)). For any non-root `from_stage`,
    /// `initial` is treated as already produced at `from_stage` and rules run only on strict
    /// descendants (matching [`derive_from_stage`](Self::derive_from_stage)). Unrequested branches
    /// are not evaluated.
    ///
    /// In the returned [`TreeDerivation`], [`TreeDerivation::leaf_outcomes`] reports only global
    /// tree leaves included in the derived subset; use [`TreeDerivation::word_at`] when querying
    /// intermediate stages.
    ///
    /// # Errors
    ///
    /// - [`EngineError::UnknownStage`] if `from_stage` or any target stage does not exist.
    /// - [`EngineError::StageNotDescendant`] if a target stage exists in the tree but is not in
    ///   the subtree rooted at `from_stage`.
    /// - [`EngineError::StageFailed`] wrapping the first error emitted while applying rules on an
    ///   evaluated stage.
    pub fn derive_stages(
        &self,
        initial: &Word,
        from_stage: Option<&str>,
        target_stages: &[&str],
        inventory: &Inventory,
    ) -> Result<TreeDerivation, EngineError> {
        let resolved_from = from_stage.unwrap_or(&self.root_id);
        let Some((resolved_key, _)) = self.nodes.get_key_value(resolved_from) else {
            return Err(EngineError::UnknownStage(resolved_from.to_owned()));
        };
        let resolved_from = resolved_key.as_str();

        let mut allowed = BTreeSet::new();
        allowed.insert(resolved_from);

        for &target in target_stages {
            let Some(ancestry) = self.ancestry(target) else {
                return Err(EngineError::UnknownStage(target.to_owned()));
            };
            let Some(start_pos) = ancestry.iter().position(|&id| id == resolved_from) else {
                return Err(EngineError::StageNotDescendant {
                    from_stage: resolved_from.to_owned(),
                    target_stage: target.to_owned(),
                });
            };
            allowed.extend(ancestry[start_pos..].iter().copied());
        }

        let apply_start_rules = resolved_from == self.root_id;
        self.derive_subset(
            initial,
            resolved_from,
            apply_start_rules,
            Some(&allowed),
            inventory,
        )
    }

    fn derive_subset(
        &self,
        initial: &Word,
        start_stage: &str,
        apply_start_rules: bool,
        allowed: Option<&BTreeSet<&str>>,
        inventory: &Inventory,
    ) -> Result<TreeDerivation, EngineError> {
        let Some(start_node) = self.nodes.get(start_stage) else {
            return Err(EngineError::UnknownStage(start_stage.to_owned()));
        };

        let mut stages = BTreeMap::new();
        let mut ancestry_paths = BTreeMap::new();
        let start_id = start_node.id.clone();

        let start_trace = if apply_start_rules {
            derive_with_syllables(initial, &start_node.rules, inventory, &self.syllable_config)
                .map_err(|err| stage_failed(&start_id, err))?
        } else {
            DerivationTrace::new(initial.clone(), Vec::new(), initial.clone())
        };
        let start_output = start_trace.final_word().clone();
        let start_path = vec![start_id.clone()];

        stages.insert(
            start_id.clone(),
            StageTrace {
                stage_id: start_node.id.clone(),
                stage_name: start_node.name.clone(),
                trace: start_trace,
            },
        );
        ancestry_paths.insert(start_id.clone(), start_path.clone());

        let mut stack = Vec::new();
        if let Some(child_ids) = self.children.get(&start_id) {
            for child_id in child_ids.iter().rev() {
                if allowed.is_none_or(|set| set.contains(child_id.as_str())) {
                    stack.push((child_id.clone(), start_output.clone(), start_path.clone()));
                }
            }
        }

        while let Some((stage_id, stage_input, mut path)) = stack.pop() {
            let Some(node) = self.nodes.get(&stage_id) else {
                return Err(EngineError::UnknownStage(stage_id));
            };
            let trace =
                derive_with_syllables(&stage_input, &node.rules, inventory, &self.syllable_config)
                    .map_err(|err| stage_failed(&stage_id, err))?;
            let stage_output = trace.final_word().clone();
            path.push(stage_id.clone());

            stages.insert(
                stage_id.clone(),
                StageTrace {
                    stage_id: node.id.clone(),
                    stage_name: node.name.clone(),
                    trace,
                },
            );
            ancestry_paths.insert(stage_id.clone(), path.clone());

            if let Some(child_ids) = self.children.get(&stage_id) {
                for child_id in child_ids.iter().rev() {
                    if allowed.is_none_or(|set| set.contains(child_id.as_str())) {
                        stack.push((child_id.clone(), stage_output.clone(), path.clone()));
                    }
                }
            }
        }

        let leaves = stages
            .keys()
            .filter(|id| self.children.get(*id).is_none_or(Vec::is_empty))
            .cloned()
            .collect();

        Ok(TreeDerivation {
            root_id: start_id,
            initial: initial.clone(),
            stages,
            ancestry_paths,
            leaves,
        })
    }
}

/// Wraps an error raised by the rules of `stage_id` in [`EngineError::StageFailed`].
fn stage_failed(stage_id: &str, source: EngineError) -> EngineError {
    EngineError::StageFailed {
        stage_id: stage_id.to_owned(),
        source: Box::new(source),
    }
}

/// Returns the first rule identifier that appears more than once in `rules`, if any.
fn first_duplicate_rule_id(rules: &[Rule]) -> Option<&str> {
    let mut seen = BTreeSet::new();
    rules
        .iter()
        .map(Rule::id)
        .find(|rule_id| !seen.insert(*rule_id))
}

fn extract_cycle(by_id: &BTreeMap<String, DialectNode>, unvisited: &BTreeSet<&str>) -> Vec<String> {
    let Some(&start) = unvisited.first() else {
        return Vec::new();
    };

    let mut seen_index: BTreeMap<&str, usize> = BTreeMap::new();
    let mut chain: Vec<String> = Vec::new();
    let mut cursor = Some(start);

    while let Some(id) = cursor {
        if let Some(&idx) = seen_index.get(id) {
            let mut cycle = chain[idx..].to_vec();
            cycle.push(id.to_owned());
            return cycle;
        }
        seen_index.insert(id, chain.len());
        chain.push(id.to_owned());
        cursor = by_id.get(id).and_then(DialectNode::parent);
    }

    chain
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ApplicationMode, ContextElement, Pattern, ReplacementItem, RuleError};
    use crate::phonology::{Backness, FeatureBundle, Height, InventoryError, Manner, Place};

    fn greek_inventory() -> Result<Inventory, InventoryError> {
        let mut inv = Inventory::new();
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "aː",
            FeatureBundle::vowel(Height::Low, Backness::Central, false).with_long(true),
        )?;
        inv.insert(
            "eː",
            FeatureBundle::vowel(Height::MidHigh, Backness::Front, false).with_long(true),
        )?;
        inv.insert(
            "s",
            FeatureBundle::consonant(Manner::Fricative, Place::Alveolar, false),
        )?;
        inv.insert(
            "h",
            FeatureBundle::consonant(Manner::Fricative, Place::Glottal, false),
        )?;
        inv.insert(
            "r",
            FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true),
        )?;
        inv.insert(
            "t",
            FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false),
        )?;
        Ok(inv)
    }

    fn greek_tree() -> Result<DialectTree, Box<dyn std::error::Error>> {
        let pie = DialectNode::new("pie", "Proto-Indo-European", None, vec![]);
        let s_to_h = Rule::new(
            "s_debucc",
            "Initial s > h",
            vec![Pattern::Literal("s".to_owned())],
            vec![ReplacementItem::Literal("h".to_owned())],
            vec![ContextElement::WordBoundary],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let proto_greek = DialectNode::new(
            "proto_greek",
            "Proto-Greek",
            Some("pie".to_owned()),
            vec![s_to_h],
        );

        let attic_raise = Rule::new(
            "a_raising",
            "Long a > e",
            vec![Pattern::Literal("aː".to_owned())],
            vec![ReplacementItem::Literal("eː".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let attic_revert = Rule::new(
            "alpha_purum",
            "eː > aː after r",
            vec![Pattern::Literal("eː".to_owned())],
            vec![ReplacementItem::Literal("aː".to_owned())],
            vec![ContextElement::Segment(Pattern::Literal("r".to_owned()))],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let attic = DialectNode::new(
            "attic",
            "Attic Greek",
            Some("proto_greek".to_owned()),
            vec![attic_raise.clone(), attic_revert],
        );

        let ionic = DialectNode::new(
            "ionic",
            "Ionic Greek",
            Some("proto_greek".to_owned()),
            vec![attic_raise],
        );

        Ok(DialectTree::new(vec![pie, proto_greek, attic, ionic])?)
    }

    #[test]
    fn dialect_tree_derives_single_stage_and_full_branching_tree()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = greek_inventory()?;
        let tree = greek_tree()?;

        assert_eq!(tree.root_id(), "pie");
        assert_eq!(tree.children_of("proto_greek"), &["attic", "ionic"]);
        assert_eq!(tree.leaves(), vec!["attic", "ionic"]);
        assert_eq!(
            tree.ancestry("attic"),
            Some(vec!["pie", "proto_greek", "attic"])
        );

        let word = Word::from_spaced("s r aː t", &inv)?;

        let attic_trace = tree.derive_stage(&word, "attic", &inv)?;
        assert_eq!(attic_trace.target_stage(), "attic");
        assert_eq!(attic_trace.stages().len(), 3);
        assert_eq!(attic_trace.final_word().to_spaced(), "h r aː t");
        // Both raising and reversion happened inside `attic` stage.
        assert_eq!(
            attic_trace.stages()[2].trace().fired_rule_ids(),
            vec!["a_raising", "alpha_purum"]
        );

        let full = tree.derive_tree(&word, &inv)?;
        assert_eq!(full.root_id(), "pie");
        assert_eq!(full.initial(), &word);
        assert_eq!(
            full.word_at("proto_greek").map(Word::to_spaced).as_deref(),
            Some("h r aː t")
        );
        assert_eq!(
            full.word_at("attic").map(Word::to_spaced).as_deref(),
            Some("h r aː t")
        );
        assert_eq!(
            full.word_at("ionic").map(Word::to_spaced).as_deref(),
            Some("h r eː t")
        );

        let leaves: BTreeMap<&str, String> = full
            .leaf_outcomes()
            .into_iter()
            .map(|(k, w)| (k, w.to_spaced()))
            .collect();
        assert_eq!(leaves.get("attic").map(String::as_str), Some("h r aː t"));
        assert_eq!(leaves.get("ionic").map(String::as_str), Some("h r eː t"));

        let ionic_path = full
            .path_to("ionic")
            .ok_or_else(|| EngineError::UnknownStage("ionic".to_owned()))?;
        assert_eq!(
            ionic_path
                .iter()
                .map(|s| s.stage_id())
                .collect::<Vec<&str>>(),
            vec!["pie", "proto_greek", "ionic"]
        );

        assert_eq!(
            tree.derive_stage(&word, "dorian", &inv),
            Err(EngineError::UnknownStage("dorian".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn dialect_tree_validates_structural_invariants() {
        assert_eq!(DialectTree::new(vec![]), Err(DialectError::EmptyTree));

        assert_eq!(
            DialectTree::new(vec![DialectNode::new("  ", "Blank", None, vec![])]),
            Err(DialectError::EmptyStageId)
        );

        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("pie", "PIE", None, vec![]),
                DialectNode::new("pie", "Duplicate", None, vec![]),
            ]),
            Err(DialectError::DuplicateStageId("pie".to_owned()))
        );

        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("pie", "PIE", None, vec![]),
                DialectNode::new("attic", "Attic", Some("missing".to_owned()), vec![]),
            ]),
            Err(DialectError::UnknownParent {
                stage_id: "attic".to_owned(),
                parent_id: "missing".to_owned(),
            })
        );

        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("a", "A", Some("b".to_owned()), vec![]),
                DialectNode::new("b", "B", Some("a".to_owned()), vec![]),
            ]),
            Err(DialectError::MissingRoot)
        );

        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("root1", "Root 1", None, vec![]),
                DialectNode::new("root2", "Root 2", None, vec![]),
            ]),
            Err(DialectError::MultipleRoots(vec![
                "root1".to_owned(),
                "root2".to_owned(),
            ]))
        );

        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("pie", "PIE", None, vec![]),
                DialectNode::new("a", "A", Some("b".to_owned()), vec![]),
                DialectNode::new("b", "B", Some("a".to_owned()), vec![]),
            ]),
            Err(DialectError::CycleDetected(vec![
                "a".to_owned(),
                "b".to_owned(),
                "a".to_owned(),
            ]))
        );
    }

    #[test]
    fn dialect_tree_rejects_duplicate_rule_ids_within_a_stage() -> Result<(), RuleError> {
        let rule = |id: &str| {
            Rule::new(
                id,
                id,
                vec![Pattern::Literal("aː".to_owned())],
                vec![ReplacementItem::Literal("eː".to_owned())],
                vec![],
                vec![],
                ApplicationMode::Simultaneous,
            )
        };
        assert_eq!(
            DialectTree::new(vec![
                DialectNode::new("pie", "PIE", None, vec![]),
                DialectNode::new(
                    "attic",
                    "Attic",
                    Some("pie".to_owned()),
                    vec![rule("a_raising")?, rule("other")?, rule("a_raising")?],
                ),
            ]),
            Err(DialectError::DuplicateRuleId {
                stage_id: "attic".to_owned(),
                rule_id: "a_raising".to_owned(),
            })
        );

        // The same rule id in two different stages is allowed.
        let tree = DialectTree::new(vec![
            DialectNode::new("pie", "PIE", None, vec![rule("a_raising")?]),
            DialectNode::new(
                "attic",
                "Attic",
                Some("pie".to_owned()),
                vec![rule("a_raising")?],
            ),
        ]);
        assert!(tree.is_ok());
        Ok(())
    }

    #[test]
    fn stage_errors_are_wrapped_with_the_failing_stage_id() -> Result<(), Box<dyn std::error::Error>>
    {
        let inv = greek_inventory()?;
        let broken = Rule::new(
            "a_backing",
            "a > o (o is not in the inventory)",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("o".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("pie", "PIE", None, vec![]),
            DialectNode::new("doric", "Doric", Some("pie".to_owned()), vec![broken]),
        ])?;
        let expected = Err(EngineError::StageFailed {
            stage_id: "doric".to_owned(),
            source: Box::new(EngineError::UnknownSymbol {
                rule_id: "a_backing".to_owned(),
                symbol: "o".to_owned(),
            }),
        });
        let word = Word::from_spaced("t a", &inv)?;

        assert_eq!(
            tree.derive_stage(&word, "doric", &inv)
                .map(|t| t.final_word().clone()),
            expected.clone()
        );
        assert_eq!(
            tree.derive_tree(&word, &inv).map(|t| t.initial().clone()),
            expected
        );
        // Stages before the failing one still derive normally.
        assert!(tree.derive_stage(&word, "pie", &inv).is_ok());
        Ok(())
    }

    #[test]
    fn derive_from_stage_skips_start_stage_rules_and_derives_only_subtree()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = greek_inventory()?;
        // Stage `proto_greek` turns `aː > a` (synthetic rule to prove start_stage rules do NOT re-run),
        // `attic` raises `aː > eː`, `ionic` keeps `aː`, and sibling `doric` is outside `proto_greek`.
        let proto_rule = Rule::new(
            "shorten",
            "Shorten",
            vec![Pattern::Literal("aː".to_owned())],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let attic_rule = Rule::new(
            "a_raising",
            "Attic raising",
            vec![Pattern::Literal("aː".to_owned())],
            vec![ReplacementItem::Literal("eː".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("pie", "PIE", None, vec![]),
            DialectNode::new(
                "proto_greek",
                "Proto-Greek",
                Some("pie".to_owned()),
                vec![proto_rule],
            ),
            DialectNode::new(
                "attic",
                "Attic",
                Some("proto_greek".to_owned()),
                vec![attic_rule],
            ),
            DialectNode::new("ionic", "Ionic", Some("proto_greek".to_owned()), vec![]),
            DialectNode::new("doric", "Doric", Some("pie".to_owned()), vec![]),
        ])?;

        let word = Word::from_spaced("t aː", &inv)?;
        let sub = tree.derive_from_stage(&word, "proto_greek", &inv)?;

        assert_eq!(sub.root_id(), "proto_greek");
        assert_eq!(sub.initial(), &word);
        // `proto_greek`'s own rule was NOT re-applied.
        assert_eq!(sub.word_at("proto_greek"), Some(&word));
        assert!(
            sub.stages()
                .get("proto_greek")
                .is_some_and(|st| st.trace().steps().is_empty())
        );
        // Strict descendants ran their rules on `word`.
        assert_eq!(
            sub.word_at("attic").map(Word::to_spaced).as_deref(),
            Some("t eː")
        );
        assert_eq!(
            sub.word_at("ionic").map(Word::to_spaced).as_deref(),
            Some("t aː")
        );
        // Ancestors and siblings outside the subtree are absent.
        assert_eq!(sub.word_at("pie"), None);
        assert_eq!(sub.word_at("doric"), None);
        assert_eq!(
            sub.leaf_outcomes().keys().copied().collect::<Vec<_>>(),
            vec!["attic", "ionic"]
        );
        // Unknown start stage returns UnknownStage.
        assert_eq!(
            tree.derive_from_stage(&word, "missing", &inv),
            Err(EngineError::UnknownStage("missing".to_owned()))
        );
        Ok(())
    }

    #[test]
    fn derive_stages_skips_unrequested_branches_and_validates_descendants()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = greek_inventory()?;
        let broken_rule = Rule::new(
            "bad_sym",
            "a > o (o missing from inventory)",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("o".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let raise_rule = Rule::new(
            "a_raising",
            "aː > eː",
            vec![Pattern::Literal("aː".to_owned())],
            vec![ReplacementItem::Literal("eː".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("pie", "PIE", None, vec![]),
            DialectNode::new("good_parent", "Good", Some("pie".to_owned()), vec![]),
            DialectNode::new(
                "good_leaf",
                "Good Leaf",
                Some("good_parent".to_owned()),
                vec![raise_rule],
            ),
            DialectNode::new(
                "broken_leaf",
                "Broken Leaf",
                Some("pie".to_owned()),
                vec![broken_rule],
            ),
        ])?;

        let word = Word::from_spaced("t a aː", &inv)?;
        // Full tree fails on `broken_leaf`.
        assert!(tree.derive_tree(&word, &inv).is_err());

        // Partial derivation of `good_leaf` succeeds and skips `broken_leaf`.
        let partial = tree.derive_stages(&word, None, &["good_leaf"], &inv)?;
        assert_eq!(
            partial.word_at("good_leaf").map(Word::to_spaced).as_deref(),
            Some("t a eː")
        );
        assert_eq!(partial.word_at("broken_leaf"), None);
        assert_eq!(
            partial.stages().keys().cloned().collect::<Vec<_>>(),
            vec!["good_leaf", "good_parent", "pie"]
        );

        // Empty target list derives only the starting stage.
        let root_only = tree.derive_stages(&word, None, &[], &inv)?;
        assert_eq!(
            root_only.stages().keys().cloned().collect::<Vec<_>>(),
            vec!["pie"]
        );

        // Non-descendant target stage returns StageNotDescendant.
        assert_eq!(
            tree.derive_stages(&word, Some("good_parent"), &["broken_leaf"], &inv),
            Err(EngineError::StageNotDescendant {
                from_stage: "good_parent".to_owned(),
                target_stage: "broken_leaf".to_owned(),
            })
        );

        // Unknown target or start stage returns UnknownStage.
        assert_eq!(
            tree.derive_stages(&word, None, &["missing"], &inv),
            Err(EngineError::UnknownStage("missing".to_owned()))
        );
        assert_eq!(
            tree.derive_stages(&word, Some("missing"), &["good_leaf"], &inv),
            Err(EngineError::UnknownStage("missing".to_owned()))
        );

        // Root rules run when `from_stage` is `None` or `Some(root_id)`, while non-root
        // `from_stage` rules are skipped.
        let root_rule = Rule::new(
            "root_s_to_h",
            "s > h",
            vec![Pattern::Literal("s".to_owned())],
            vec![ReplacementItem::Literal("h".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let mid_rule = Rule::new(
            "mid_a_raise",
            "aː > eː",
            vec![Pattern::Literal("aː".to_owned())],
            vec![ReplacementItem::Literal("eː".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let rooted_tree = DialectTree::new(vec![
            DialectNode::new("pie", "PIE", None, vec![root_rule]),
            DialectNode::new("mid", "Mid", Some("pie".to_owned()), vec![mid_rule]),
            DialectNode::new("leaf", "Leaf", Some("mid".to_owned()), vec![]),
        ])?;
        let sw = Word::from_spaced("s aː", &inv)?;
        assert_eq!(
            rooted_tree
                .derive_stages(&sw, None, &["leaf"], &inv)?
                .word_at("leaf")
                .map(Word::to_spaced)
                .as_deref(),
            Some("h eː")
        );
        assert_eq!(
            rooted_tree
                .derive_stages(&sw, Some("pie"), &["leaf"], &inv)?
                .word_at("leaf")
                .map(Word::to_spaced)
                .as_deref(),
            Some("h eː")
        );
        assert_eq!(
            rooted_tree
                .derive_stages(&sw, Some("mid"), &["leaf"], &inv)?
                .word_at("leaf")
                .map(Word::to_spaced)
                .as_deref(),
            Some("s aː")
        );
        Ok(())
    }

    #[test]
    fn dialect_tree_propagates_custom_syllable_config_across_all_derivation_methods()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::phonology::{FeaturePattern, OnsetSlot};

        let mut inv = Inventory::new();
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "e",
            FeatureBundle::vowel(Height::MidHigh, Backness::Front, false),
        )?;
        inv.insert(
            "p",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false),
        )?;
        inv.insert(
            "r",
            FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true),
        )?;
        // Rule: `a > e` in open syllable (`_ .`).
        // On `a p r a`:
        // - default SyllableConfig (`p r` is stop+liquid onset -> `a.pra`): `a` raises -> `e p r e`.
        // - strict CV SyllableConfig (only single consonant onset -> `ap.ra`): first `a` is closed,
        //   only final `a` raises -> `a p r e`.
        let open_a_raise = Rule::new(
            "open_a_raise",
            "Raise /a/ in open syllable",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![ContextElement::SyllableBoundary],
            ApplicationMode::Simultaneous,
        )?;
        let nodes = vec![
            DialectNode::new("proto", "Proto", None, vec![]),
            DialectNode::new(
                "daughter",
                "Daughter",
                Some("proto".to_owned()),
                vec![open_a_raise],
            ),
        ];

        let default_tree = DialectTree::new(nodes.clone())?;
        let cv_cfg = SyllableConfig::new().with_allowed_onsets(vec![vec![OnsetSlot::Features(
            FeaturePattern::new().with_syllabic(false),
        )]]);
        let cv_tree = DialectTree::with_syllable_config(nodes, cv_cfg.clone())?;
        assert_eq!(cv_tree.syllable_config(), &cv_cfg);

        let word = Word::from_spaced("a p r a", &inv)?;
        assert_eq!(
            default_tree
                .derive_stage(&word, "daughter", &inv)?
                .final_word()
                .to_spaced(),
            "e p r e"
        );
        assert_eq!(
            cv_tree
                .derive_stage(&word, "daughter", &inv)?
                .final_word()
                .to_spaced(),
            "a p r e"
        );
        assert_eq!(
            cv_tree
                .derive_tree(&word, &inv)?
                .word_at("daughter")
                .map(Word::to_spaced)
                .as_deref(),
            Some("a p r e")
        );
        assert_eq!(
            cv_tree
                .derive_from_stage(&word, "proto", &inv)?
                .word_at("daughter")
                .map(Word::to_spaced)
                .as_deref(),
            Some("a p r e")
        );
        assert_eq!(
            cv_tree
                .derive_stages(&word, None, &["daughter"], &inv)?
                .word_at("daughter")
                .map(Word::to_spaced)
                .as_deref(),
            Some("a p r e")
        );

        // Root stage rules must also receive `self.syllable_config`, not `SyllableConfig::default()`.
        let root_rule_nodes = vec![DialectNode::new(
            "root",
            "Root",
            None,
            vec![Rule::new(
                "root_open_a_raise",
                "Raise /a/ in open syllable at root",
                vec![Pattern::Literal("a".to_owned())],
                vec![ReplacementItem::Literal("e".to_owned())],
                vec![],
                vec![ContextElement::SyllableBoundary],
                ApplicationMode::Simultaneous,
            )?],
        )];
        let root_cv_tree = DialectTree::with_syllable_config(root_rule_nodes, cv_cfg)?;
        assert_eq!(
            root_cv_tree
                .derive_tree(&word, &inv)?
                .word_at("root")
                .map(Word::to_spaced)
                .as_deref(),
            Some("a p r e")
        );
        assert_eq!(
            root_cv_tree
                .derive_stage(&word, "root", &inv)?
                .final_word()
                .to_spaced(),
            "a p r e"
        );
        assert_eq!(
            root_cv_tree
                .derive_stages(&word, None, &["root"], &inv)?
                .word_at("root")
                .map(Word::to_spaced)
                .as_deref(),
            Some("a p r e")
        );
        Ok(())
    }
}
