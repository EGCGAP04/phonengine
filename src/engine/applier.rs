//! Pure rule-application engine supporting Simultaneous, LeftToRight, RightToLeft,
//! prosodic stress matching/mutations, alpha feature variables, multi-context environments,
//! optional elements, and non-local `ZeroOrMore` contexts.

use std::collections::BTreeMap;

use crate::phonology::syllable::syllabify_segments;
use crate::phonology::{
    FeatureVarValue, Inventory, LiteralStress, Segment, Stress, Syllable, SyllableConfig,
    VarBindings, Word, WordSyllables,
};

use super::error::{EngineError, RuleError};
use super::rule::{ApplicationMode, ContextElement, Environment, Pattern, ReplacementItem, Rule};
use super::trace::{DerivationStep, DerivationTrace};

/// Maximum cumulative number of [`VarBindings`] DP states evaluated across a single environment
/// match (`match_environments`) when binding alpha variables in contexts.
///
/// Prevents unbounded memory and CPU consumption on untrusted rules with multi-valued enum
/// variables (such as `Place`) across repeated `Optional` / `ZeroOrMore` layers or multiple
/// left-context bindings; exceeding this budget returns
/// [`EngineError::ContextStateLimitExceeded`].
pub const MAX_CONTEXT_STATES: usize = 4_096;

/// Applies a single phonological `rule` to `word` using `inventory` and the default
/// [`SyllableConfig`] without mutating inputs.
///
/// Supports [`ApplicationMode::Simultaneous`], [`ApplicationMode::LeftToRight`], and
/// [`ApplicationMode::RightToLeft`], multiple disjunctive [`Environment`] branches, local,
/// [`ContextElement::SyllableBoundary`] (`.`), [`ContextElement::Optional`], and
/// [`ContextElement::ZeroOrMore`] contexts, prosodic
/// [`StressUpdate`](crate::phonology::StressUpdate)s, syllable openness/weight predicates, and
/// alpha-variable assimilation. A [`ReplacementItem::Mutate`] applies its
/// [`StressUpdate`](crate::phonology::StressUpdate) (defaulting to `Keep`) on top of its source
/// segment's stress, a [`ReplacementItem::LiteralWithStress`] applies its explicit
/// [`LiteralStress`], and a [`ReplacementItem::Literal`] (or `LiteralStress::Inherit`) inherits
/// the matched segment's stress at the same output position unless a `Mutate` copies that
/// `source_index` or a sibling item in the same replacement explicitly assigns stress via
/// [`LiteralStress::Set`] (`Primary` / `Secondary`) or [`LiteralStress::Var`].
///
/// # Errors
///
/// - [`EngineError::UnknownSymbol`] if a [`ReplacementItem::Literal`] or
///   [`ReplacementItem::LiteralWithStress`] symbol is missing from `inventory`.
/// - [`EngineError::UnmappedFeatureBundle`] if a [`ReplacementItem::Mutate`] yields a bundle
///   absent from `inventory`.
/// - [`EngineError::ContextStateLimitExceeded`] if alpha-variable DP context matching exceeds
///   [`MAX_CONTEXT_STATES`].
/// - [`EngineError::InvalidRule`] defensively if rule invariants are violated during evaluation.
///
/// Rule-level errors carry the identifier of `rule`.
pub fn apply_rule(word: &Word, rule: &Rule, inventory: &Inventory) -> Result<Word, EngineError> {
    apply_rule_with_syllables(word, rule, inventory, &SyllableConfig::default())
}

/// Applies a single phonological `rule` to `word` using `inventory` and an explicit
/// [`SyllableConfig`] without mutating inputs.
///
/// When [`Rule::uses_syllables`] is `false`, syllabification is skipped entirely. When `true`,
/// syllables are computed once for [`ApplicationMode::Simultaneous`] and recomputed after every
/// rewrite in [`ApplicationMode::LeftToRight`] and [`ApplicationMode::RightToLeft`].
///
/// # Errors
///
/// Same error conditions as [`apply_rule`].
pub fn apply_rule_with_syllables(
    word: &Word,
    rule: &Rule,
    inventory: &Inventory,
    syllable_config: &SyllableConfig,
) -> Result<Word, EngineError> {
    match rule.mode() {
        ApplicationMode::Simultaneous => apply_simultaneous(word, rule, inventory, syllable_config),
        ApplicationMode::LeftToRight => apply_left_to_right(word, rule, inventory, syllable_config),
        ApplicationMode::RightToLeft => apply_right_to_left(word, rule, inventory, syllable_config),
    }
}

/// Applies an ordered sequence of `rules` to `initial` using the default [`SyllableConfig`],
/// returning an immutable [`DerivationTrace`].
///
/// Vacuous matches where `word_after == word_before` are omitted from [`DerivationTrace::steps`].
///
/// # Errors
///
/// Propagates any [`EngineError`] produced while evaluating a rule.
pub fn derive(
    initial: &Word,
    rules: &[Rule],
    inventory: &Inventory,
) -> Result<DerivationTrace, EngineError> {
    derive_with_syllables(initial, rules, inventory, &SyllableConfig::default())
}

/// Applies an ordered sequence of `rules` to `initial` using an explicit [`SyllableConfig`],
/// returning an immutable [`DerivationTrace`].
///
/// Vacuous matches where `word_after == word_before` are omitted from [`DerivationTrace::steps`].
///
/// # Errors
///
/// Propagates any [`EngineError`] produced while evaluating a rule.
pub fn derive_with_syllables(
    initial: &Word,
    rules: &[Rule],
    inventory: &Inventory,
    syllable_config: &SyllableConfig,
) -> Result<DerivationTrace, EngineError> {
    let mut current = initial.clone();
    let mut steps = Vec::new();

    for rule in rules {
        let next = apply_rule_with_syllables(&current, rule, inventory, syllable_config)?;
        if next != current {
            steps.push(DerivationStep::new(
                rule.id(),
                rule.name(),
                current,
                next.clone(),
            ));
            current = next;
        }
    }

    Ok(DerivationTrace::new(initial.clone(), steps, current))
}

struct EvalContext<'a> {
    rule_id: &'a str,
    snapshot: &'a [Segment],
    syllables: Option<&'a WordSyllables>,
}

impl<'a> EvalContext<'a> {
    const fn new(
        rule_id: &'a str,
        snapshot: &'a [Segment],
        syllables: Option<&'a WordSyllables>,
    ) -> Self {
        Self {
            rule_id,
            snapshot,
            syllables,
        }
    }

    fn syllable_of(&self, seg_idx: usize) -> Option<&Syllable> {
        self.syllables.and_then(|syls| syls.syllable_of(seg_idx))
    }

    fn is_boundary(&self, gap_idx: usize) -> bool {
        self.syllables.is_some_and(|syls| syls.is_boundary(gap_idx))
    }
}

fn apply_simultaneous(
    word: &Word,
    rule: &Rule,
    inventory: &Inventory,
    syllable_config: &SyllableConfig,
) -> Result<Word, EngineError> {
    let snapshot = word.segments();
    let target = rule.target();
    let syllables = rule
        .uses_syllables()
        .then(|| syllabify_segments(snapshot, syllable_config));
    let ctx = EvalContext::new(rule.id(), snapshot, syllables.as_ref());
    let mut output = Vec::with_capacity(snapshot.len());

    if target.is_empty() {
        let initial = VarBindings::new();
        for pos in 0..=snapshot.len() {
            if let Some(bindings) =
                match_environments(&ctx, pos, pos, rule.environments(), &initial)?
            {
                append_replacement(&mut output, rule, &[], &bindings, inventory)?;
            }
            if let Some(seg) = snapshot.get(pos) {
                output.push(seg.clone());
            }
        }
        return Ok(Word::new(output));
    }

    let mut pos = 0;
    while pos < snapshot.len() {
        let end = pos + target.len();
        if end <= snapshot.len()
            && let Some(target_bindings) = match_target(&ctx, pos, target)
            && let Some(bindings) =
                match_environments(&ctx, pos, end, rule.environments(), &target_bindings)?
        {
            let matched = &snapshot[pos..end];
            append_replacement(&mut output, rule, matched, &bindings, inventory)?;
            pos += target.len();
        } else {
            output.push(snapshot[pos].clone());
            pos += 1;
        }
    }

    Ok(Word::new(output))
}

fn apply_left_to_right(
    word: &Word,
    rule: &Rule,
    inventory: &Inventory,
    syllable_config: &SyllableConfig,
) -> Result<Word, EngineError> {
    let mut current = word.segments().to_vec();
    let target = rule.target();
    let uses_syllables = rule.uses_syllables();
    let mut syllables = uses_syllables.then(|| syllabify_segments(&current, syllable_config));

    if target.is_empty() {
        let initial = VarBindings::new();
        let mut pos = 0;
        loop {
            let inserted_len = {
                let ctx = EvalContext::new(rule.id(), &current, syllables.as_ref());
                if let Some(bindings) =
                    match_environments(&ctx, pos, pos, rule.environments(), &initial)?
                {
                    let repl = build_replacement(rule, &[], &bindings, inventory)?;
                    let len = repl.len();
                    current.splice(pos..pos, repl);
                    if uses_syllables && len > 0 {
                        syllables = Some(syllabify_segments(&current, syllable_config));
                    }
                    len
                } else {
                    0
                }
            };
            if pos + inserted_len == current.len() {
                break;
            }
            pos += inserted_len + 1;
        }
        return Ok(Word::new(current));
    }

    let mut pos = 0;
    while pos + target.len() <= current.len() {
        let end = pos + target.len();
        let matched_bindings = {
            let ctx = EvalContext::new(rule.id(), &current, syllables.as_ref());
            if let Some(target_bindings) = match_target(&ctx, pos, target) {
                match_environments(&ctx, pos, end, rule.environments(), &target_bindings)?
            } else {
                None
            }
        };
        if let Some(bindings) = matched_bindings {
            let repl = build_replacement(rule, &current[pos..end], &bindings, inventory)?;
            let repl_len = repl.len();
            current.splice(pos..end, repl);
            if uses_syllables {
                syllables = Some(syllabify_segments(&current, syllable_config));
            }
            pos += repl_len;
        } else {
            pos += 1;
        }
    }

    Ok(Word::new(current))
}

fn apply_right_to_left(
    word: &Word,
    rule: &Rule,
    inventory: &Inventory,
    syllable_config: &SyllableConfig,
) -> Result<Word, EngineError> {
    let mut current = word.segments().to_vec();
    let target = rule.target();
    let uses_syllables = rule.uses_syllables();
    let mut syllables = uses_syllables.then(|| syllabify_segments(&current, syllable_config));

    if target.is_empty() {
        let initial = VarBindings::new();
        let mut pos = current.len();
        loop {
            let matched_bindings = {
                let ctx = EvalContext::new(rule.id(), &current, syllables.as_ref());
                match_environments(&ctx, pos, pos, rule.environments(), &initial)?
            };
            if let Some(bindings) = matched_bindings {
                let repl = build_replacement(rule, &[], &bindings, inventory)?;
                let len = repl.len();
                current.splice(pos..pos, repl);
                if uses_syllables && len > 0 {
                    syllables = Some(syllabify_segments(&current, syllable_config));
                }
            }
            if pos == 0 {
                break;
            }
            pos -= 1;
        }
        return Ok(Word::new(current));
    }

    let mut end = current.len();
    while end >= target.len() {
        let start = end - target.len();
        let matched_bindings = {
            let ctx = EvalContext::new(rule.id(), &current, syllables.as_ref());
            if let Some(target_bindings) = match_target(&ctx, start, target) {
                match_environments(&ctx, start, end, rule.environments(), &target_bindings)?
            } else {
                None
            }
        };
        if let Some(bindings) = matched_bindings {
            let repl = build_replacement(rule, &current[start..end], &bindings, inventory)?;
            current.splice(start..end, repl);
            if uses_syllables {
                syllables = Some(syllabify_segments(&current, syllable_config));
            }
            end = start;
        } else {
            end -= 1;
        }
    }

    Ok(Word::new(current))
}

fn match_target(ctx: &EvalContext<'_>, start: usize, target: &[Pattern]) -> Option<VarBindings> {
    let end = start + target.len();
    if end > ctx.snapshot.len() {
        return None;
    }
    let mut bindings = VarBindings::new();
    for (offset, pat) in target.iter().enumerate() {
        let idx = start + offset;
        if !pat.matches_with_bindings_in_syllable(
            &ctx.snapshot[idx],
            ctx.syllable_of(idx),
            &mut bindings,
        ) {
            return None;
        }
    }
    Some(bindings)
}

fn match_environments(
    ctx: &EvalContext<'_>,
    start: usize,
    end: usize,
    environments: &[Environment],
    initial_bindings: &VarBindings,
) -> Result<Option<VarBindings>, EngineError> {
    if environments.is_empty() {
        return Ok(Some(initial_bindings.clone()));
    }
    let mut used_states = 0_usize;
    for env in environments {
        let left_candidates =
            match_left_context(ctx, start, &env.left, initial_bindings, &mut used_states)?;
        for (nth, left_bindings) in left_candidates.into_iter().enumerate() {
            if nth > 0 {
                charge_dp_states(ctx.rule_id, &mut used_states, env.right.len())?;
            }
            if let Some(final_bindings) =
                match_right_context(ctx, end, &env.right, &left_bindings, &mut used_states)?
            {
                return Ok(Some(final_bindings));
            }
        }
    }
    Ok(None)
}

fn context_has_unbound_vars(context: &[ContextElement], bindings: &VarBindings) -> bool {
    context.iter().any(|elem| {
        let vars = match elem {
            ContextElement::WordBoundary | ContextElement::SyllableBoundary => &[],
            ContextElement::Segment(pat)
            | ContextElement::Optional(pat)
            | ContextElement::ZeroOrMore(pat) => pat.vars(),
        };
        vars.iter().any(|var| !bindings.contains(&var.name))
    })
}

fn match_left_fast(
    ctx: &EvalContext<'_>,
    start: usize,
    left: &[ContextElement],
    bindings: &VarBindings,
) -> bool {
    let n = ctx.snapshot.len();
    let mut reachable = vec![false; n + 1];
    reachable[start] = true;
    let mut boundary_reached = false;

    for elem in left.iter().rev() {
        if boundary_reached {
            return false;
        }
        match elem {
            ContextElement::WordBoundary => {
                if !reachable[0] {
                    return false;
                }
                reachable.fill(false);
                boundary_reached = true;
            }
            ContextElement::SyllableBoundary => {
                let mut any = false;
                for (idx, flag) in reachable.iter_mut().enumerate() {
                    if *flag && !ctx.is_boundary(idx) {
                        *flag = false;
                    }
                    any |= *flag;
                }
                if !any {
                    return false;
                }
            }
            ContextElement::Segment(pat) => {
                let mut next = vec![false; n + 1];
                let mut any = false;
                for idx in 1..=n {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx - 1],
                            ctx.syllable_of(idx - 1),
                            bindings,
                        )
                    {
                        next[idx - 1] = true;
                        any = true;
                    }
                }
                if !any {
                    return false;
                }
                reachable = next;
            }
            ContextElement::Optional(pat) => {
                let mut next = reachable.clone();
                for idx in 1..=n {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx - 1],
                            ctx.syllable_of(idx - 1),
                            bindings,
                        )
                    {
                        next[idx - 1] = true;
                    }
                }
                reachable = next;
            }
            ContextElement::ZeroOrMore(pat) => {
                for idx in (1..=n).rev() {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx - 1],
                            ctx.syllable_of(idx - 1),
                            bindings,
                        )
                    {
                        reachable[idx - 1] = true;
                    }
                }
            }
        }
    }

    boundary_reached || reachable.iter().any(|&flag| flag)
}

fn match_right_fast(
    ctx: &EvalContext<'_>,
    end: usize,
    right: &[ContextElement],
    bindings: &VarBindings,
) -> bool {
    let n = ctx.snapshot.len();
    let mut reachable = vec![false; n + 1];
    reachable[end] = true;
    let mut boundary_reached = false;

    for elem in right {
        if boundary_reached {
            return false;
        }
        match elem {
            ContextElement::WordBoundary => {
                if !reachable[n] {
                    return false;
                }
                reachable.fill(false);
                boundary_reached = true;
            }
            ContextElement::SyllableBoundary => {
                let mut any = false;
                for (idx, flag) in reachable.iter_mut().enumerate() {
                    if *flag && !ctx.is_boundary(idx) {
                        *flag = false;
                    }
                    any |= *flag;
                }
                if !any {
                    return false;
                }
            }
            ContextElement::Segment(pat) => {
                let mut next = vec![false; n + 1];
                let mut any = false;
                for idx in 0..n {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx],
                            ctx.syllable_of(idx),
                            bindings,
                        )
                    {
                        next[idx + 1] = true;
                        any = true;
                    }
                }
                if !any {
                    return false;
                }
                reachable = next;
            }
            ContextElement::Optional(pat) => {
                let mut next = reachable.clone();
                for idx in 0..n {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx],
                            ctx.syllable_of(idx),
                            bindings,
                        )
                    {
                        next[idx + 1] = true;
                    }
                }
                reachable = next;
            }
            ContextElement::ZeroOrMore(pat) => {
                for idx in 0..n {
                    if reachable[idx]
                        && pat.matches_with_fixed_bindings_in_syllable(
                            &ctx.snapshot[idx],
                            ctx.syllable_of(idx),
                            bindings,
                        )
                    {
                        reachable[idx + 1] = true;
                    }
                }
            }
        }
    }

    boundary_reached || reachable.iter().any(|&flag| flag)
}

/// Charges `count` DP states against the cumulative [`MAX_CONTEXT_STATES`] budget for a single
/// `match_environments` call.
fn charge_dp_states(
    rule_id: &str,
    used_states: &mut usize,
    count: usize,
) -> Result<(), EngineError> {
    *used_states = used_states.saturating_add(count);
    if *used_states > MAX_CONTEXT_STATES {
        return Err(EngineError::ContextStateLimitExceeded {
            rule_id: rule_id.to_owned(),
            limit: MAX_CONTEXT_STATES,
        });
    }
    Ok(())
}

/// Inserts `(bindings, key)` into `slot` keeping the lexicographically smallest key.
fn insert_dp_state(
    slot: &mut BTreeMap<VarBindings, Vec<usize>>,
    bindings: VarBindings,
    key: Vec<usize>,
) {
    match slot.get_mut(&bindings) {
        Some(existing_key) => {
            if key < *existing_key {
                *existing_key = key;
            }
        }
        None => {
            slot.insert(bindings, key);
        }
    }
}

fn step_pattern_states(
    ctx: &EvalContext<'_>,
    source: &BTreeMap<VarBindings, Vec<usize>>,
    dest: &mut BTreeMap<VarBindings, Vec<usize>>,
    used_states: &mut usize,
    pat: &Pattern,
    seg_idx: usize,
    focus_dist: usize,
) -> Result<(), EngineError> {
    let seg = &ctx.snapshot[seg_idx];
    let syl = ctx.syllable_of(seg_idx);
    for (bindings, key) in source {
        charge_dp_states(ctx.rule_id, used_states, 1)?;
        let mut trial = bindings.clone();
        if pat.matches_with_bindings_in_syllable(seg, syl, &mut trial) {
            let mut next_key = key.clone();
            if trial.len() > bindings.len() {
                next_key.push(focus_dist);
            }
            insert_dp_state(dest, trial, next_key);
        }
    }
    Ok(())
}

fn match_left_context(
    ctx: &EvalContext<'_>,
    start: usize,
    left: &[ContextElement],
    initial_bindings: &VarBindings,
    used_states: &mut usize,
) -> Result<Vec<VarBindings>, EngineError> {
    if left.is_empty() {
        return Ok(vec![initial_bindings.clone()]);
    }
    if !context_has_unbound_vars(left, initial_bindings) {
        return Ok(if match_left_fast(ctx, start, left, initial_bindings) {
            vec![initial_bindings.clone()]
        } else {
            Vec::new()
        });
    }

    let n = ctx.snapshot.len();
    let mut reachable: Vec<BTreeMap<VarBindings, Vec<usize>>> = vec![BTreeMap::new(); n + 1];
    charge_dp_states(ctx.rule_id, used_states, 1)?;
    reachable[start].insert(initial_bindings.clone(), Vec::new());
    let mut boundary_bindings = BTreeMap::new();
    let mut boundary_reached = false;

    for elem in left.iter().rev() {
        if boundary_reached {
            return Ok(Vec::new());
        }
        match elem {
            ContextElement::WordBoundary => {
                if reachable[0].is_empty() {
                    return Ok(Vec::new());
                }
                boundary_bindings = std::mem::take(&mut reachable[0]);
                for slot in &mut reachable {
                    slot.clear();
                }
                boundary_reached = true;
            }
            ContextElement::SyllableBoundary => {
                let mut any = false;
                for (idx, slot) in reachable.iter_mut().enumerate() {
                    if !ctx.is_boundary(idx) {
                        slot.clear();
                    } else if !slot.is_empty() {
                        any = true;
                    }
                }
                if !any {
                    return Ok(Vec::new());
                }
            }
            ContextElement::Segment(pat) => {
                let mut next: Vec<BTreeMap<VarBindings, Vec<usize>>> = vec![BTreeMap::new(); n + 1];
                let mut any = false;
                for idx in 1..=n {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = start.saturating_sub(idx);
                    step_pattern_states(
                        ctx,
                        &reachable[idx],
                        &mut next[idx - 1],
                        used_states,
                        pat,
                        idx - 1,
                        dist,
                    )?;
                    if !next[idx - 1].is_empty() {
                        any = true;
                    }
                }
                if !any {
                    return Ok(Vec::new());
                }
                reachable = next;
            }
            ContextElement::Optional(pat) => {
                let mut next = reachable.clone();
                charge_dp_states(ctx.rule_id, used_states, reachable[0].len())?;
                for idx in 1..=n {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = start.saturating_sub(idx);
                    step_pattern_states(
                        ctx,
                        &reachable[idx],
                        &mut next[idx - 1],
                        used_states,
                        pat,
                        idx - 1,
                        dist,
                    )?;
                }
                reachable = next;
            }
            ContextElement::ZeroOrMore(pat) => {
                charge_dp_states(ctx.rule_id, used_states, reachable[0].len())?;
                for idx in (1..=n).rev() {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = start.saturating_sub(idx);
                    let current_slot = reachable[idx].clone();
                    step_pattern_states(
                        ctx,
                        &current_slot,
                        &mut reachable[idx - 1],
                        used_states,
                        pat,
                        idx - 1,
                        dist,
                    )?;
                }
            }
        }
    }

    let final_map = if boundary_reached {
        boundary_bindings
    } else {
        let mut merged = BTreeMap::new();
        for slot in reachable {
            for (bindings, key) in slot {
                insert_dp_state(&mut merged, bindings, key);
            }
        }
        merged
    };

    let mut ranked: Vec<(Vec<usize>, VarBindings)> = final_map
        .into_iter()
        .map(|(bindings, key)| (key, bindings))
        .collect();
    ranked.sort();
    Ok(ranked.into_iter().map(|(_, bindings)| bindings).collect())
}

fn match_right_context(
    ctx: &EvalContext<'_>,
    end: usize,
    right: &[ContextElement],
    initial_bindings: &VarBindings,
    used_states: &mut usize,
) -> Result<Option<VarBindings>, EngineError> {
    if right.is_empty() {
        return Ok(Some(initial_bindings.clone()));
    }
    if !context_has_unbound_vars(right, initial_bindings) {
        return Ok(
            match_right_fast(ctx, end, right, initial_bindings).then(|| initial_bindings.clone())
        );
    }

    let n = ctx.snapshot.len();
    let mut reachable: Vec<BTreeMap<VarBindings, Vec<usize>>> = vec![BTreeMap::new(); n + 1];
    charge_dp_states(ctx.rule_id, used_states, 1)?;
    reachable[end].insert(initial_bindings.clone(), Vec::new());
    let mut boundary_bindings = BTreeMap::new();
    let mut boundary_reached = false;

    for elem in right {
        if boundary_reached {
            return Ok(None);
        }
        match elem {
            ContextElement::WordBoundary => {
                if reachable[n].is_empty() {
                    return Ok(None);
                }
                boundary_bindings = std::mem::take(&mut reachable[n]);
                for slot in &mut reachable {
                    slot.clear();
                }
                boundary_reached = true;
            }
            ContextElement::SyllableBoundary => {
                let mut any = false;
                for (idx, slot) in reachable.iter_mut().enumerate() {
                    if !ctx.is_boundary(idx) {
                        slot.clear();
                    } else if !slot.is_empty() {
                        any = true;
                    }
                }
                if !any {
                    return Ok(None);
                }
            }
            ContextElement::Segment(pat) => {
                let mut next: Vec<BTreeMap<VarBindings, Vec<usize>>> = vec![BTreeMap::new(); n + 1];
                let mut any = false;
                for idx in 0..n {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = idx.saturating_sub(end);
                    step_pattern_states(
                        ctx,
                        &reachable[idx],
                        &mut next[idx + 1],
                        used_states,
                        pat,
                        idx,
                        dist,
                    )?;
                    if !next[idx + 1].is_empty() {
                        any = true;
                    }
                }
                if !any {
                    return Ok(None);
                }
                reachable = next;
            }
            ContextElement::Optional(pat) => {
                let mut next = reachable.clone();
                charge_dp_states(ctx.rule_id, used_states, reachable[n].len())?;
                for idx in 0..n {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = idx.saturating_sub(end);
                    step_pattern_states(
                        ctx,
                        &reachable[idx],
                        &mut next[idx + 1],
                        used_states,
                        pat,
                        idx,
                        dist,
                    )?;
                }
                reachable = next;
            }
            ContextElement::ZeroOrMore(pat) => {
                charge_dp_states(ctx.rule_id, used_states, reachable[n].len())?;
                for idx in 0..n {
                    if reachable[idx].is_empty() {
                        continue;
                    }
                    let dist = idx.saturating_sub(end);
                    let current_slot = reachable[idx].clone();
                    step_pattern_states(
                        ctx,
                        &current_slot,
                        &mut reachable[idx + 1],
                        used_states,
                        pat,
                        idx,
                        dist,
                    )?;
                }
            }
        }
    }

    let final_map = if boundary_reached {
        boundary_bindings
    } else {
        let mut merged = BTreeMap::new();
        for slot in reachable {
            for (bindings, key) in slot {
                insert_dp_state(&mut merged, bindings, key);
            }
        }
        merged
    };

    Ok(final_map
        .into_iter()
        .map(|(bindings, key)| (key, bindings))
        .min()
        .map(|(_, bindings)| bindings))
}

fn build_replacement(
    rule: &Rule,
    matched: &[Segment],
    bindings: &VarBindings,
    inventory: &Inventory,
) -> Result<Vec<Segment>, EngineError> {
    let mut built = Vec::with_capacity(rule.replacement().len());
    append_replacement(&mut built, rule, matched, bindings, inventory)?;
    Ok(built)
}

fn append_replacement(
    output: &mut Vec<Segment>,
    rule: &Rule,
    matched: &[Segment],
    bindings: &VarBindings,
    inventory: &Inventory,
) -> Result<(), EngineError> {
    let replacement = rule.replacement();
    for (position, item) in replacement.iter().enumerate() {
        match item {
            ReplacementItem::Literal(symbol) => {
                let stress = inherited_stress(replacement, matched, position);
                let unknown_symbol = |_| EngineError::UnknownSymbol {
                    rule_id: rule.id().to_owned(),
                    symbol: symbol.clone(),
                };
                output.push(inventory.segment(symbol, stress).map_err(unknown_symbol)?);
            }
            ReplacementItem::LiteralWithStress { symbol, stress } => {
                let resolved_stress = match stress {
                    LiteralStress::Inherit => inherited_stress(replacement, matched, position),
                    LiteralStress::Set(level) => *level,
                    LiteralStress::Var(name) => match bindings.get(name) {
                        Some(FeatureVarValue::Stress(level)) => level,
                        _ => {
                            return Err(EngineError::InvalidRule(RuleError::UnboundVariable {
                                rule_id: rule.id().to_owned(),
                                var: name.clone(),
                            }));
                        }
                    },
                };
                let unknown_symbol = |_| EngineError::UnknownSymbol {
                    rule_id: rule.id().to_owned(),
                    symbol: symbol.clone(),
                };
                output.push(
                    inventory
                        .segment(symbol, resolved_stress)
                        .map_err(unknown_symbol)?,
                );
            }
            ReplacementItem::Mutate {
                source_index,
                mutation,
            } => {
                let source = matched.get(*source_index).ok_or_else(|| {
                    EngineError::InvalidRule(RuleError::InvalidSourceIndex {
                        rule_id: rule.id().to_owned(),
                        source_index: *source_index,
                        target_len: rule.target().len(),
                    })
                })?;
                let mut new_bundle = mutation.features.apply(&source.bundle);
                let mut new_stress = mutation.stress.apply(source.stress);
                for var in &mutation.vars {
                    let resolved = bindings.resolve(var).ok_or_else(|| {
                        EngineError::InvalidRule(RuleError::UnboundVariable {
                            rule_id: rule.id().to_owned(),
                            var: var.name.clone(),
                        })
                    })?;
                    resolved.apply_to(var.field, &mut new_bundle, &mut new_stress);
                }
                let new_symbol = inventory.resolve(&new_bundle).ok_or_else(|| {
                    EngineError::UnmappedFeatureBundle {
                        rule_id: rule.id().to_owned(),
                        bundle: new_bundle,
                    }
                })?;
                output.push(Segment::new(new_symbol, new_bundle, new_stress));
            }
        }
    }
    Ok(())
}

/// Returns the stress inherited by a literal at `position` of `replacement`.
///
/// That is the stress of `matched[position]`, unless no such segment exists (epenthesis or a
/// longer replacement), a [`ReplacementItem::Mutate`] of the same replacement copies that source
/// index, or another item in the same replacement assigns stress explicitly via
/// [`LiteralStress::Set`] (`Primary` / `Secondary`) or [`LiteralStress::Var`].
fn inherited_stress(
    replacement: &[ReplacementItem],
    matched: &[Segment],
    position: usize,
) -> Stress {
    let copied_by_mutation = replacement.iter().any(|item| {
        matches!(item, ReplacementItem::Mutate { source_index, .. } if *source_index == position)
    });
    let explicit_stress_assigned = replacement.iter().any(|item| {
        matches!(
            item,
            ReplacementItem::LiteralWithStress {
                stress: LiteralStress::Set(Stress::Primary | Stress::Secondary)
                    | LiteralStress::Var(_),
                ..
            }
        )
    });
    match matched.get(position) {
        Some(source) if !copied_by_mutation && !explicit_stress_assigned => source.stress,
        _ => Stress::Unstressed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phonology::{
        Backness, FeatureBundle, FeatureField, FeatureMutation, FeaturePattern, FeatureVar, Height,
        Manner, Place, StressMatch, StressUpdate,
    };

    fn test_inventory() -> Result<Inventory, crate::phonology::InventoryError> {
        let mut inv = Inventory::new();
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "a:",
            FeatureBundle::vowel(Height::Low, Backness::Central, false).with_long(true),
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
            "o",
            FeatureBundle::vowel(Height::MidHigh, Backness::Back, true),
        )?;
        inv.insert(
            "u",
            FeatureBundle::vowel(Height::High, Backness::Back, true),
        )?;
        inv.insert(
            "j",
            FeatureBundle::consonant(Manner::Approximant, Place::Palatal, true),
        )?;
        inv.insert(
            "p",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false),
        )?;
        inv.insert(
            "ph",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false).with_aspirated(true),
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
            "th",
            FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false).with_aspirated(true),
        )?;
        inv.insert(
            "d",
            FeatureBundle::consonant(Manner::Stop, Place::Alveolar, true),
        )?;
        inv.insert(
            "k",
            FeatureBundle::consonant(Manner::Stop, Place::Velar, false),
        )?;
        inv.insert(
            "kh",
            FeatureBundle::consonant(Manner::Stop, Place::Velar, false).with_aspirated(true),
        )?;
        inv.insert(
            "f",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, false),
        )?;
        inv.insert(
            "s",
            FeatureBundle::consonant(Manner::Fricative, Place::Alveolar, false),
        )?;
        inv.insert(
            "m",
            FeatureBundle::consonant(Manner::Nasal, Place::Bilabial, true),
        )?;
        inv.insert(
            "n",
            FeatureBundle::consonant(Manner::Nasal, Place::Alveolar, true),
        )?;
        inv.insert(
            "r",
            FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true),
        )?;
        Ok(inv)
    }

    #[test]
    fn deletion_1_to_0_removes_final_m() -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let rule = Rule::new(
            "R_DEL",
            "Final m deletion",
            vec![Pattern::Literal("m".to_owned())],
            vec![],
            vec![],
            vec![ContextElement::WordBoundary],
            ApplicationMode::Simultaneous,
        )?;
        let word = Word::from_spaced("a m a m", &inv)?;
        let out = apply_rule(&word, &rule, &inv)?;
        assert_eq!(out.to_spaced(), "a m a");
        Ok(())
    }

    #[test]
    fn epenthesis_0_to_1_supports_initial_medial_and_final_contexts()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let prothesis = Rule::new(
            "R_PROTH",
            "Initial e-prothesis before s+stop",
            vec![],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![ContextElement::WordBoundary],
            vec![
                ContextElement::Segment(Pattern::Literal("s".to_owned())),
                ContextElement::Segment(Pattern::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                )),
            ],
            ApplicationMode::Simultaneous,
        )?;
        let medial = Rule::new(
            "R_MED",
            "Insert b between m and r",
            vec![],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![ContextElement::Segment(Pattern::Literal("m".to_owned()))],
            vec![ContextElement::Segment(Pattern::Literal("r".to_owned()))],
            ApplicationMode::Simultaneous,
        )?;
        let paragoge = Rule::new(
            "R_FIN",
            "Insert a after final r",
            vec![],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![ContextElement::Segment(Pattern::Literal("r".to_owned()))],
            vec![ContextElement::WordBoundary],
            ApplicationMode::Simultaneous,
        )?;

        assert_eq!(
            apply_rule(&Word::from_spaced("s p a t a", &inv)?, &prothesis, &inv)?.to_spaced(),
            "e s p a t a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a m r a", &inv)?, &medial, &inv)?.to_spaced(),
            "a m b r a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("m a r", &inv)?, &paragoge, &inv)?.to_spaced(),
            "m a r a"
        );
        Ok(())
    }

    #[test]
    fn diphthongization_1_to_2_and_compensatory_lengthening_2_to_1()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let diphthongize = Rule::new(
            "R_DIPH",
            "e diphthongization",
            vec![Pattern::Literal("e".to_owned())],
            vec![
                ReplacementItem::Literal("j".to_owned()),
                ReplacementItem::Mutate {
                    source_index: 0,
                    mutation: FeatureMutation::new().into(),
                },
            ],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let stressed_e = Word::new(vec![
            inv.segment("t", Stress::Unstressed)?,
            inv.segment("e", Stress::Primary)?,
            inv.segment("r", Stress::Unstressed)?,
        ]);
        let diph_out = apply_rule(&stressed_e, &diphthongize, &inv)?;
        assert_eq!(diph_out.to_spaced(), "t j ˈe r");
        assert_eq!(diph_out.segments()[1].stress, Stress::Unstressed);
        assert_eq!(diph_out.segments()[2].stress, Stress::Primary);

        let comp_len = Rule::new(
            "R_COMP",
            "Compensatory lengthening before s",
            vec![
                Pattern::Literal("a".to_owned()),
                Pattern::Literal("n".to_owned()),
            ],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: FeatureMutation::new().set_long(true).into(),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Literal("s".to_owned()))],
            ApplicationMode::Simultaneous,
        )?;
        let comp_out = apply_rule(&Word::from_spaced("m a n s a", &inv)?, &comp_len, &inv)?;
        assert_eq!(comp_out.to_spaced(), "m a: s a");
        Ok(())
    }

    #[test]
    fn metathesis_2_to_2_swaps_segments_and_preserves_stress()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let metathesis = Rule::new(
            "R_META",
            "a r -> r a metathesis",
            vec![
                Pattern::Literal("a".to_owned()),
                Pattern::Literal("r".to_owned()),
            ],
            vec![
                ReplacementItem::Mutate {
                    source_index: 1,
                    mutation: FeatureMutation::new().into(),
                },
                ReplacementItem::Mutate {
                    source_index: 0,
                    mutation: FeatureMutation::new().into(),
                },
            ],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let input = Word::new(vec![
            inv.segment("p", Stress::Unstressed)?,
            inv.segment("a", Stress::Primary)?,
            inv.segment("r", Stress::Unstressed)?,
        ]);
        let out = apply_rule(&input, &metathesis, &inv)?;
        assert_eq!(out.to_spaced(), "p r ˈa");
        assert_eq!(out.segments()[1].stress, Stress::Unstressed);
        assert_eq!(out.segments()[2].stress, Stress::Primary);
        Ok(())
    }

    #[test]
    fn simultaneous_snapshot_prevents_cascading_and_overlapping_matches()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let chain = Rule::new(
            "R_SNAP",
            "a -> b before a",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![],
            vec![ContextElement::Segment(Pattern::Literal("a".to_owned()))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a a a", &inv)?, &chain, &inv)?.to_spaced(),
            "b b a"
        );

        let degeminate = Rule::new(
            "R_DEGEM",
            "a a -> b",
            vec![
                Pattern::Literal("a".to_owned()),
                Pattern::Literal("a".to_owned()),
            ],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a a a", &inv)?, &degeminate, &inv)?.to_spaced(),
            "b a"
        );
        Ok(())
    }

    #[test]
    fn non_local_zero_or_more_supports_grassmann_boundaries_and_stacked_closures()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;

        // Grassmann's Law: [+stop, +aspirated] > [-aspirated] / _ [-aspirated]* [+aspirated]
        let grassmann = Rule::new(
            "R_GRASSMANN",
            "Grassmann's Law",
            vec![Pattern::Features(
                FeaturePattern::new()
                    .with_manner(Manner::Stop)
                    .with_aspirated(true),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: FeatureMutation::new().set_aspirated(false).into(),
            }],
            vec![],
            vec![
                ContextElement::ZeroOrMore(Pattern::Features(
                    FeaturePattern::new().with_aspirated(false),
                )),
                ContextElement::Segment(Pattern::Features(
                    FeaturePattern::new().with_aspirated(true),
                )),
            ],
            ApplicationMode::LeftToRight,
        )?;

        assert_eq!(
            apply_rule(&Word::from_spaced("th i kh e", &inv)?, &grassmann, &inv)?.to_spaced(),
            "t i kh e"
        );
        // Three aspirates: LeftToRight deaspirates first and second, keeping the last.
        assert_eq!(
            apply_rule(&Word::from_spaced("ph a th e kh", &inv)?, &grassmann, &inv)?.to_spaced(),
            "p a t e kh"
        );
        // Single aspirate must remain aspirated.
        assert_eq!(
            apply_rule(&Word::from_spaced("th e o s", &inv)?, &grassmann, &inv)?.to_spaced(),
            "th e o s"
        );

        // Non-local left and right contexts combined with WordBoundary and stacked ZeroOrMore.
        let vowels = Pattern::Features(FeaturePattern::new().with_manner(Manner::Vowel));
        let boundary_and_stacked = Rule::new(
            "R_NONLOCAL_BOUND",
            "Delete t after # V* and before V* V* #",
            vec![Pattern::Literal("t".to_owned())],
            vec![],
            vec![
                ContextElement::WordBoundary,
                ContextElement::ZeroOrMore(vowels.clone()),
            ],
            vec![
                ContextElement::ZeroOrMore(vowels.clone()),
                ContextElement::ZeroOrMore(vowels),
                ContextElement::WordBoundary,
            ],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(
                &Word::from_spaced("a e t o u", &inv)?,
                &boundary_and_stacked,
                &inv
            )?
            .to_spaced(),
            "a e o u"
        );
        // Consonant before `#` blocks right context `V* V* #`.
        assert_eq!(
            apply_rule(
                &Word::from_spaced("a e t o s", &inv)?,
                &boundary_and_stacked,
                &inv
            )?
            .to_spaced(),
            "a e t o s"
        );
        Ok(())
    }

    #[test]
    fn directional_modes_feed_bleed_and_terminate_for_n_to_m_and_epenthesis()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;

        // LeftToRight progressive feeding: `a > e / e C* _` across consonants.
        let non_vowels = Pattern::Features(FeaturePattern::new().with_syllabic(false));
        let prog_harmony = Rule::new(
            "R_PROG",
            "Progressive vowel harmony",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![
                ContextElement::Segment(Pattern::Literal("e".to_owned())),
                ContextElement::ZeroOrMore(non_vowels.clone()),
            ],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("e t a k a", &inv)?, &prog_harmony, &inv)?.to_spaced(),
            "e t e k e"
        );

        // RightToLeft regressive feeding: `a > e / _ C* e`.
        let reg_harmony = Rule::new(
            "R_REG",
            "Regressive vowel harmony",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![
                ContextElement::ZeroOrMore(non_vowels),
                ContextElement::Segment(Pattern::Literal("e".to_owned())),
            ],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a t a k e", &inv)?, &reg_harmony, &inv)?.to_spaced(),
            "e t e k e"
        );

        // RightToLeft vs LeftToRight on overlapping `a a > b` over `"a a a"`.
        let degem_ltr = Rule::new(
            "R_LTR",
            "Degeminate LTR",
            vec![
                Pattern::Literal("a".to_owned()),
                Pattern::Literal("a".to_owned()),
            ],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        let degem_rtl = Rule::new(
            "R_RTL",
            "Degeminate RTL",
            vec![
                Pattern::Literal("a".to_owned()),
                Pattern::Literal("a".to_owned()),
            ],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![],
            vec![],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a a a", &inv)?, &degem_ltr, &inv)?.to_spaced(),
            "b a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a a a", &inv)?, &degem_rtl, &inv)?.to_spaced(),
            "a b"
        );

        // LeftToRight 1 -> 2 (`e > e a`) must not re-scan its own emitted `e`.
        let diph_ltr = Rule::new(
            "R_DIPH_LTR",
            "Non-looping 1->2",
            vec![Pattern::Literal("e".to_owned())],
            vec![
                ReplacementItem::Literal("e".to_owned()),
                ReplacementItem::Literal("a".to_owned()),
            ],
            vec![],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("t e t e", &inv)?, &diph_ltr, &inv)?.to_spaced(),
            "t e a t e a"
        );

        // Directional epenthesis (0 -> 1) in both LeftToRight and RightToLeft.
        let epen_ltr = Rule::new(
            "R_EPEN_LTR",
            "Insert e after t",
            vec![],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![ContextElement::Segment(Pattern::Literal("t".to_owned()))],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        let epen_rtl = Rule::new(
            "R_EPEN_RTL",
            "Insert e before t",
            vec![],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![ContextElement::Segment(Pattern::Literal("t".to_owned()))],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("t s t", &inv)?, &epen_ltr, &inv)?.to_spaced(),
            "t e s t e"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("t s t", &inv)?, &epen_rtl, &inv)?.to_spaced(),
            "e t s e t"
        );
        Ok(())
    }

    #[test]
    fn derive_excludes_vacuous_matches_from_trace() -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let vacuous_stop_voicing = Rule::new(
            "R_VAC",
            "Voice any stop between vowels",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Stop),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: FeatureMutation::new().set_voiced(true).into(),
            }],
            vec![ContextElement::Segment(Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))],
            vec![ContextElement::Segment(Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        let delete_final_m = Rule::new(
            "R_DEL_M",
            "Delete final m",
            vec![Pattern::Literal("m".to_owned())],
            vec![],
            vec![],
            vec![ContextElement::WordBoundary],
            ApplicationMode::Simultaneous,
        )?;

        let word_already_voiced = Word::from_spaced("a b a m", &inv)?;
        let trace = derive(
            &word_already_voiced,
            &[vacuous_stop_voicing.clone(), delete_final_m],
            &inv,
        )?;
        assert_eq!(trace.final_word().to_spaced(), "a b a");
        assert_eq!(trace.fired_rule_ids(), vec!["R_DEL_M"]);

        let vacuous_only = derive(
            &Word::from_spaced("a b a", &inv)?,
            &[vacuous_stop_voicing],
            &inv,
        )?;
        assert!(vacuous_only.steps().is_empty());
        assert!(vacuous_only.fired_rule_ids().is_empty());
        assert_eq!(vacuous_only.initial(), vacuous_only.final_word());
        Ok(())
    }

    #[test]
    fn engine_errors_cover_unmapped_bundle_and_unknown_symbol()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;

        let voice_f = Rule::new(
            "R_UNMAPPED",
            "Voice f",
            vec![Pattern::Literal("f".to_owned())],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: FeatureMutation::new().set_voiced(true).into(),
            }],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let unmapped = apply_rule(&Word::from_spaced("f a", &inv)?, &voice_f, &inv);
        assert_eq!(
            unmapped,
            Err(EngineError::UnmappedFeatureBundle {
                rule_id: "R_UNMAPPED".to_owned(),
                bundle: FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, true),
            })
        );

        let unknown_lit = Rule::new(
            "R_UNKNOWN",
            "Rewrite a to z",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("z".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a", &inv)?, &unknown_lit, &inv),
            Err(EngineError::UnknownSymbol {
                rule_id: "R_UNKNOWN".to_owned(),
                symbol: "z".to_owned(),
            })
        );
        Ok(())
    }

    #[test]
    fn literal_replacements_inherit_stress_by_position() -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let lit = |sym: &str| ReplacementItem::Literal(sym.to_owned());
        let pat = |sym: &str| Pattern::Literal(sym.to_owned());
        let copy = |source_index: usize| ReplacementItem::Mutate {
            source_index,
            mutation: FeatureMutation::new().into(),
        };
        let rule = |target: Vec<Pattern>, replacement: Vec<ReplacementItem>| {
            Rule::new(
                "R_STRESS",
                "Stress inheritance",
                target,
                replacement,
                vec![],
                vec![],
                ApplicationMode::Simultaneous,
            )
        };
        let stresses = |word: &Word| -> Vec<(String, Stress)> {
            word.segments()
                .iter()
                .map(|seg| (seg.symbol.clone(), seg.stress))
                .collect()
        };
        let expect = |pairs: &[(&str, Stress)]| -> Vec<(String, Stress)> {
            pairs.iter().map(|(s, st)| ((*s).to_owned(), *st)).collect()
        };
        let (u, p) = (Stress::Unstressed, Stress::Primary);
        let p_stressed_o = Word::new(vec![inv.segment("p", u)?, inv.segment("o", p)?]);
        let t_stressed_e_r = Word::new(vec![
            inv.segment("t", u)?,
            inv.segment("e", p)?,
            inv.segment("r", u)?,
        ]);
        let p_stressed_a_r = Word::new(vec![
            inv.segment("p", u)?,
            inv.segment("a", p)?,
            inv.segment("r", u)?,
        ]);

        // 1 -> 1: `o > u` keeps the stress of `o`.
        let raise = rule(vec![pat("o")], vec![lit("u")])?;
        assert_eq!(
            stresses(&apply_rule(&p_stressed_o, &raise, &inv)?),
            expect(&[("p", u), ("u", p)])
        );

        // 2 -> 2 literal: stress stays on its position, unlike `$2 $1` metathesis.
        let literal_swap = rule(vec![pat("a"), pat("r")], vec![lit("r"), lit("a")])?;
        assert_eq!(
            stresses(&apply_rule(&p_stressed_a_r, &literal_swap, &inv)?),
            expect(&[("p", u), ("r", p), ("a", u)])
        );

        // 1 -> 2: `e > i e` stresses position 0; `e > i $1` keeps it on the copied `e`.
        let diph_literal = rule(vec![pat("e")], vec![lit("i"), lit("e")])?;
        assert_eq!(
            stresses(&apply_rule(&t_stressed_e_r, &diph_literal, &inv)?),
            expect(&[("t", u), ("i", p), ("e", u), ("r", u)])
        );
        let diph_copy = rule(vec![pat("e")], vec![lit("i"), copy(0)])?;
        assert_eq!(
            stresses(&apply_rule(&t_stressed_e_r, &diph_copy, &inv)?),
            expect(&[("t", u), ("i", u), ("e", p), ("r", u)])
        );

        // 2 -> 1: `a r > o` inherits the stress of the first matched segment.
        let merge = rule(vec![pat("a"), pat("r")], vec![lit("o")])?;
        assert_eq!(
            stresses(&apply_rule(&p_stressed_a_r, &merge, &inv)?),
            expect(&[("p", u), ("o", p)])
        );

        // Epenthesis has no matched segment: the inserted literal is unstressed.
        let prothesis = Rule::new(
            "R_PROTH_STRESS",
            "Prothesis before p",
            vec![],
            vec![lit("e")],
            vec![ContextElement::WordBoundary],
            vec![ContextElement::Segment(pat("p"))],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            stresses(&apply_rule(&p_stressed_o, &prothesis, &inv)?),
            expect(&[("e", u), ("p", u), ("o", p)])
        );

        // Directional modes share the same replacement builder.
        let raise_rtl = Rule::new(
            "R_RAISE_RTL",
            "o > u (right-to-left)",
            vec![pat("o")],
            vec![lit("u")],
            vec![],
            vec![],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            stresses(&apply_rule(&p_stressed_o, &raise_rtl, &inv)?),
            expect(&[("p", u), ("u", p)])
        );
        Ok(())
    }

    fn m5_inventory() -> Result<Inventory, crate::phonology::InventoryError> {
        let mut inv = test_inventory()?;
        inv.insert(
            "ŋ",
            FeatureBundle::consonant(Manner::Nasal, Place::Velar, true),
        )?;
        inv.insert(
            "g",
            FeatureBundle::consonant(Manner::Stop, Place::Velar, true),
        )?;
        inv.insert(
            "y",
            FeatureBundle::vowel(Height::High, Backness::Front, true),
        )?;
        inv.insert(
            "ɯ",
            FeatureBundle::vowel(Height::High, Backness::Back, false),
        )?;
        inv.insert(
            "ɨ",
            FeatureBundle::vowel(Height::High, Backness::Central, false),
        )?;
        Ok(inv)
    }

    #[test]
    fn stress_conditioned_rules_syncope_and_literal_stress_copy()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::rule::{ConstrainedPattern, PatternBase, SegmentMutation};

        let inv = m5_inventory()?;

        // Stressed e -> j ˈe (explicit stress assignment on second segment only).
        let stressed_e = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Literal("e".to_owned()))
                .with_stress(StressMatch::Stressed),
        );
        let diph = Rule::new(
            "R_STRESS_DIPH",
            "Diphthongize stressed e",
            vec![stressed_e],
            vec![
                ReplacementItem::LiteralWithStress {
                    symbol: "j".to_owned(),
                    stress: LiteralStress::Set(Stress::Unstressed),
                },
                ReplacementItem::LiteralWithStress {
                    symbol: "e".to_owned(),
                    stress: LiteralStress::Set(Stress::Primary),
                },
            ],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("t ˈe n e", &inv)?, &diph, &inv)?.to_spaced(),
            "t j ˈe n e"
        );
        // Secondary stress also matches StressMatch::Stressed.
        assert_eq!(
            apply_rule(&Word::from_spaced("t ˌe n", &inv)?, &diph, &inv)?.to_spaced(),
            "t j ˈe n"
        );

        // Plain `Literal("j")` followed by `e[+stressed]` does not double-stress `j`.
        let diph_plain_j = Rule::new(
            "R_STRESS_DIPH_PLAIN",
            "Diphthongize stressed e with plain literal j",
            vec![Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Literal("e".to_owned()))
                    .with_stress(StressMatch::Stressed),
            )],
            vec![
                ReplacementItem::Literal("j".to_owned()),
                ReplacementItem::LiteralWithStress {
                    symbol: "e".to_owned(),
                    stress: LiteralStress::Set(Stress::Primary),
                },
            ],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("t ˈe n e", &inv)?, &diph_plain_j, &inv)?.to_spaced(),
            "t j ˈe n e"
        );

        // Exact StressMatch::Is(Secondary) vs StressUpdate::Set(Unstressed) and LiteralStress::Var.
        let unstressed_syncope = Rule::new(
            "R_SYNCOPE",
            "Delete unstressed i between t and r",
            vec![Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Literal("i".to_owned()))
                    .with_stress(StressMatch::Is(Stress::Unstressed)),
            )],
            vec![],
            vec![ContextElement::Segment(Pattern::Literal("t".to_owned()))],
            vec![ContextElement::Segment(Pattern::Literal("r".to_owned()))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(
                &Word::from_spaced("p ˈe t i r", &inv)?,
                &unstressed_syncope,
                &inv
            )?
            .to_spaced(),
            "p ˈe t r"
        );
        assert_eq!(
            apply_rule(
                &Word::from_spaced("p t ˈi r", &inv)?,
                &unstressed_syncope,
                &inv
            )?
            .to_spaced(),
            "p t ˈi r"
        );

        // Mutate StressUpdate::Set(Secondary) and LiteralStress::Var copying stress from right context.
        let de_stress = Rule::new(
            "R_SEC_STRESS",
            "Demote primary stress on vowel before r",
            vec![Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Vowel),
                ))
                .with_stress(StressMatch::Is(Stress::Primary)),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new().with_stress(StressUpdate::Set(Stress::Secondary)),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Literal("r".to_owned()))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p ˈa r t", &inv)?, &de_stress, &inv)?.to_spaced(),
            "p ˌa r t"
        );

        let copy_stress = Rule::new(
            "R_COPY_STRESS",
            "Copy stress from following vowel onto e",
            vec![Pattern::Literal("e".to_owned())],
            vec![ReplacementItem::LiteralWithStress {
                symbol: "a".to_owned(),
                stress: LiteralStress::Var("s".to_owned()),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Vowel),
                ))
                .with_var(FeatureVar::same(FeatureField::Stress, "s")),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("t e ˈi", &inv)?, &copy_stress, &inv)?.to_spaced(),
            "t ˈa ˈi"
        );
        Ok(())
    }

    #[test]
    fn alpha_variables_support_nasal_assimilation_polarity_sharing_and_harmony()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::rule::{ConstrainedPattern, PatternBase, SegmentMutation};

        let inv = m5_inventory()?;

        // `[nasal] > [αplace] / _ [stop, αplace]`
        let nasal_assim = Rule::new(
            "R_NASAL_ASSIM",
            "Homorganic nasal place assimilation",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Place, "α")),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("i n p a", &inv)?, &nasal_assim, &inv)?.to_spaced(),
            "i m p a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a m k a", &inv)?, &nasal_assim, &inv)?.to_spaced(),
            "a ŋ k a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a m t a", &inv)?, &nasal_assim, &inv)?.to_spaced(),
            "a n t a"
        );

        // Negated polarity `-αvoiced`: voicing dissimilation `[stop] > [-αvoiced] / _ [stop, αvoiced]`
        let voice_dissim = Rule::new(
            "R_DISSIM",
            "Stop voicing dissimilation before stop",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Stop),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::opposite(FeatureField::Voiced, "α")),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Voiced, "α")),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a p t a", &inv)?, &voice_dissim, &inv)?.to_spaced(),
            "a b t a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a d k a", &inv)?, &voice_dissim, &inv)?.to_spaced(),
            "a d k a"
        );

        // Multi-variable vowel harmony across consonants: `[high, vowel] > [αbackness, βrounded] / [vowel, αbackness, βrounded] C* _`
        let not_vowel = Pattern::Features(FeaturePattern::new().with_syllabic(false));
        let harmony = Rule::new(
            "R_HARMONY",
            "Progressive high-vowel backness and rounding harmony",
            vec![Pattern::Features(
                FeaturePattern::new()
                    .with_manner(Manner::Vowel)
                    .with_height(crate::phonology::FieldMatch::Is(Height::High)),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Backness, "α"))
                    .with_var(FeatureVar::same(FeatureField::Rounded, "β")),
            }],
            vec![
                ContextElement::Segment(Pattern::Constrained(
                    ConstrainedPattern::new(PatternBase::Features(
                        FeaturePattern::new().with_manner(Manner::Vowel),
                    ))
                    .with_var(FeatureVar::same(FeatureField::Backness, "α"))
                    .with_var(FeatureVar::same(FeatureField::Rounded, "β")),
                )),
                ContextElement::ZeroOrMore(not_vowel),
            ],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("y t u p i", &inv)?, &harmony, &inv)?.to_spaced(),
            "y t y p y"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a t i p y", &inv)?, &harmony, &inv)?.to_spaced(),
            "a t ɨ p ɨ"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("t i p u", &inv)?, &harmony, &inv)?.to_spaced(),
            "t i p i"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("u t i", &inv)?, &harmony, &inv)?.to_spaced(),
            "u t u"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("o t i", &inv)?, &harmony, &inv)?.to_spaced(),
            "o t u"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("ɯ t i", &inv)?, &harmony, &inv)?.to_spaced(),
            "ɯ t ɯ"
        );

        // Cross-boolean sharing: `[+stop, αvoiced] > [αaspirated]` (voiceless stops deaspirate, voiced would aspirate — check `pʰ` -> `p`).
        let cross_bool = Rule::new(
            "R_CROSS_BOOL",
            "Link aspiration to voicing",
            vec![Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Voiced, "α")),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Aspirated, "α")),
            }],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("ph a", &inv)?, &cross_bool, &inv)?.to_spaced(),
            "p a"
        );
        Ok(())
    }

    #[test]
    fn closest_to_focus_tie_breaking_multi_environment_and_optional()
    -> Result<(), Box<dyn std::error::Error>> {
        use super::super::rule::{ConstrainedPattern, PatternBase, SegmentMutation};

        let inv = m5_inventory()?;
        let vowel = Pattern::Features(FeaturePattern::new().with_manner(Manner::Vowel));
        let alpha_vowel = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))
            .with_var(FeatureVar::same(FeatureField::Backness, "α")),
        );

        // Closest-to-focus: `[vowel, αbackness] V* _` over `i u t`:
        // `u` is closer to `t` (dist 0) than `i` (dist 1), so `α` binds to `Back` and `t` -> `k`?
        // Test directly on high vowel `y` after `i u`: `[vowel, αbackness] V* _`.
        let left_closest = Rule::new(
            "R_CLOSEST",
            "Assimilate vowel backness to closest preceding vowel across V*",
            vec![Pattern::Features(
                FeaturePattern::new()
                    .with_manner(Manner::Vowel)
                    .with_height(crate::phonology::FieldMatch::Is(Height::High)),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Backness, "α")),
            }],
            vec![
                ContextElement::Segment(alpha_vowel.clone()),
                ContextElement::ZeroOrMore(vowel.clone()),
            ],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        // Neither `e` (MidHigh) nor `o` (MidHigh) matches `target` (`Height::High`), isolating `y`.
        // Closest preceding vowel to `y` (idx 2) is `o` (Back, dist 0) rather than `e` (Front, dist 1).
        assert_eq!(
            apply_rule(&Word::from_spaced("e o y", &inv)?, &left_closest, &inv)?.to_spaced(),
            "e o u"
        );

        // Cross-context compatibility: `[vowel, αbackness] V* _ [vowel, αbackness]` over `i u t e`.
        // Closest in left is `u` (Back), which disagrees with right `e` (Front), so `{α: Front}`
        // from `i` is selected instead and `t` voices to `d`.
        let cross_ctx = Rule::new(
            "R_CROSS_CTX",
            "Voice t between matching-backness vowels across V*",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: FeatureMutation::new().set_voiced(true).into(),
            }],
            vec![
                ContextElement::Segment(alpha_vowel.clone()),
                ContextElement::ZeroOrMore(vowel),
            ],
            vec![ContextElement::Segment(alpha_vowel.clone())],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("i u t e", &inv)?, &cross_ctx, &inv)?.to_spaced(),
            "i u d e"
        );

        // Multi-environment disjunction priority + Optional `(r)` element.
        let r = Pattern::Literal("r".to_owned());
        let p_lit = Pattern::Literal("p".to_owned());
        let stop = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_manner(Manner::Stop),
            ))
            .with_var(FeatureVar::same(FeatureField::Place, "α")),
        );
        let multi = Rule::with_environments(
            "R_MULTI_ENV",
            "Assimilate nasal across optional r before stop, else word-finally to velar",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![
                Environment::new(
                    vec![],
                    vec![ContextElement::Optional(r), ContextElement::Segment(stop)],
                ),
                Environment::new(
                    vec![ContextElement::Segment(Pattern::Constrained(
                        ConstrainedPattern::new(PatternBase::Features(
                            FeaturePattern::new().with_manner(Manner::Stop),
                        ))
                        .with_var(FeatureVar::same(FeatureField::Place, "α")),
                    ))],
                    vec![ContextElement::WordBoundary],
                ),
            ],
            ApplicationMode::Simultaneous,
        )?;
        // Branch 1 matches with optional `r` present (`n r k` -> `ŋ r k`) and absent (`n p` -> `m p`).
        assert_eq!(
            apply_rule(&Word::from_spaced("a n r k a", &inv)?, &multi, &inv)?.to_spaced(),
            "a ŋ r k a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a n p a", &inv)?, &multi, &inv)?.to_spaced(),
            "a m p a"
        );
        // Branch 2 fires word-finally (`k m #` -> `k ŋ #`).
        assert_eq!(
            apply_rule(&Word::from_spaced("a k m", &inv)?, &multi, &inv)?.to_spaced(),
            "a k ŋ"
        );

        // Optional in RightToLeft mode (`a > e / p (r) _`): works both for `p a` and `p r a`.
        let opt_rtl = Rule::new(
            "R_OPT_RTL",
            "Raise a after p with optional r",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![
                ContextElement::Segment(p_lit),
                ContextElement::Optional(Pattern::Literal("r".to_owned())),
            ],
            vec![],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p a p r a", &inv)?, &opt_rtl, &inv)?.to_spaced(),
            "p e p r e"
        );
        Ok(())
    }

    #[test]
    fn context_state_limit_caps_multivalued_variable_blowup()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::engine::{ConstrainedPattern, PatternBase, SegmentMutation};
        use crate::phonology::{FeatureField, FeatureVar};

        let mut inv = Inventory::new();
        let places = [
            ("p", Place::Bilabial),
            ("f", Place::Labiodental),
            ("θ", Place::Dental),
            ("t", Place::Alveolar),
            ("ʃ", Place::Postalveolar),
            ("c", Place::Palatal),
            ("k", Place::Velar),
            ("q", Place::Uvular),
            ("ħ", Place::Pharyngeal),
            ("ʔ", Place::Glottal),
        ];
        for (sym, place) in places {
            inv.insert(sym, FeatureBundle::consonant(Manner::Stop, place, false))?;
        }
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "e",
            FeatureBundle::vowel(Height::MidHigh, Backness::Front, false),
        )?;

        // 4 distinct `Place` variables interleaved with `ZeroOrMore` is allowed by
        // `MAX_RULE_VARIABLES = 4`, but on a 25-segment word with all 10 places it would explode
        // without `MAX_CONTEXT_STATES`.
        let any_stop = Pattern::Features(FeaturePattern::new().with_manner(Manner::Stop));
        let mut right = Vec::new();
        for name in ["p1", "p2", "p3", "p4"] {
            right.push(ContextElement::ZeroOrMore(any_stop.clone()));
            right.push(ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Place, name)),
            )));
        }
        let rule = Rule::new(
            "R_STATE_BUDGET",
            "Pathological 4-place rule",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            right,
            ApplicationMode::Simultaneous,
        )?;

        let mut tokens = vec!["a"];
        for _ in 0..3 {
            for (sym, _) in places {
                tokens.push(sym);
            }
        }
        let word = Word::from_spaced(&tokens.join(" "), &inv)?;
        let err = apply_rule(&word, &rule, &inv);
        assert_eq!(
            err,
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_STATE_BUDGET".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );

        // Mirror test in `match_left_context` (variables and `ZeroOrMore` on the left side).
        let mut left = Vec::new();
        for name in ["p1", "p2", "p3", "p4"] {
            left.push(ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Place, name)),
            )));
            left.push(ContextElement::ZeroOrMore(any_stop.clone()));
        }
        let left_rule = Rule::new(
            "R_LEFT_STATE_BUDGET",
            "Pathological 4-place left-context rule",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            left,
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let mut left_tokens = Vec::new();
        for _ in 0..3 {
            for (sym, _) in places {
                left_tokens.push(sym);
            }
        }
        left_tokens.push("a");
        let left_word = Word::from_spaced(&left_tokens.join(" "), &inv)?;
        assert_eq!(
            apply_rule(&left_word, &left_rule, &inv),
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_LEFT_STATE_BUDGET".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );

        // `Optional` elements (without `ZeroOrMore`) must also obey `MAX_CONTEXT_STATES`.
        let mut opt_right = Vec::new();
        for name in ["p1", "p2", "p3", "p4"] {
            for _ in 0..5 {
                opt_right.push(ContextElement::Optional(any_stop.clone()));
            }
            opt_right.push(ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Place, name)),
            )));
        }
        let opt_rule = Rule::new(
            "R_OPT_STATE_BUDGET",
            "Pathological 4-place optional-context rule",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            opt_right,
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&word, &opt_rule, &inv),
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_OPT_STATE_BUDGET".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );

        // Cumulative budget across left bindings and repeated right-context layers (2 vars left +
        // 2 vars right + trailing `ZeroOrMore` layers over 40 stops, ending in non-matching `e #`).
        let stop_var = |name: &str| {
            ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_var(FeatureVar::same(FeatureField::Place, name)),
            ))
        };
        let cum_left = vec![
            stop_var("v1"),
            ContextElement::ZeroOrMore(any_stop.clone()),
            stop_var("v2"),
            ContextElement::ZeroOrMore(any_stop.clone()),
        ];
        let mut cum_right = vec![
            ContextElement::ZeroOrMore(any_stop.clone()),
            stop_var("v3"),
            ContextElement::ZeroOrMore(any_stop.clone()),
            stop_var("v4"),
        ];
        for _ in 0..10 {
            cum_right.push(ContextElement::ZeroOrMore(any_stop.clone()));
        }
        cum_right.push(ContextElement::Segment(Pattern::Literal("e".to_owned())));
        cum_right.push(ContextElement::WordBoundary);
        let cum_rule = Rule::new(
            "R_CUMULATIVE_BUDGET",
            "Pathological split left+right 4-place rule",
            vec![any_stop],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new(),
            }],
            cum_left,
            cum_right,
            ApplicationMode::Simultaneous,
        )?;
        let mut stop_tokens = Vec::new();
        for _ in 0..4 {
            for (sym, _) in places {
                stop_tokens.push(sym);
            }
        }
        let stops_word = Word::from_spaced(&stop_tokens.join(" "), &inv)?;
        assert_eq!(
            apply_rule(&stops_word, &cum_rule, &inv),
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_CUMULATIVE_BUDGET".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );
        Ok(())
    }

    #[test]
    fn syllable_boundaries_predicates_dynamic_resyllabification_and_latin_stress()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::engine::{ConstrainedPattern, PatternBase, SegmentMutation};
        use crate::phonology::{
            FeatureField, FeatureVar, StressMatch, StressUpdate, SyllableMatch, SyllableWeight,
        };

        let mut inv = m5_inventory()?;
        inv.insert(
            "l",
            FeatureBundle::consonant(Manner::Lateral, Place::Alveolar, true),
        )?;
        inv.insert(
            "ʔ",
            FeatureBundle::consonant(Manner::Stop, Place::Glottal, false),
        )?;
        inv.insert(
            "iː",
            FeatureBundle::vowel(Height::High, Backness::Front, false).with_long(true),
        )?;
        inv.insert(
            "eː",
            FeatureBundle::vowel(Height::MidHigh, Backness::Front, false).with_long(true),
        )?;

        // 1. Open syllable raising via `_ .` vs closed syllable blocking.
        let open_a_to_e = Rule::new(
            "R_OPEN_A",
            "a > e / _ .",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![ContextElement::SyllableBoundary],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p a t r a", &inv)?, &open_a_to_e, &inv)?.to_spaced(),
            "p e t r e"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("p a s t a", &inv)?, &open_a_to_e, &inv)?.to_spaced(),
            "p a s t e"
        );

        // 2. Syllable-boundary anchored epenthesis: insert glottal stop before onsetless vowel.
        let glottal_onset = Rule::new(
            "R_GLOTTAL",
            "∅ > ʔ / . _ V",
            vec![],
            vec![ReplacementItem::Literal("ʔ".to_owned())],
            vec![ContextElement::SyllableBoundary],
            vec![ContextElement::Segment(Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a e", &inv)?, &glottal_onset, &inv)?.to_spaced(),
            "ʔ a ʔ e"
        );

        // 3. Coda deletion (`s > ∅ / _ .`) and dynamic re-syllabification in directional passes:
        // In `p a s t a` (`pas.ta`), `s` sits before a syllable boundary so it deletes; in `s t a`
        // (`sta`), word-initial `s` is an onset and stays intact.
        let coda_s_drop = Rule::new(
            "R_CODA_S",
            "s > ∅ / _ .",
            vec![Pattern::Literal("s".to_owned())],
            vec![],
            vec![],
            vec![ContextElement::SyllableBoundary],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p a s t a", &inv)?, &coda_s_drop, &inv)?.to_spaced(),
            "p a t a"
        );
        // Word-initial `s` is an onset, not at `_ .`, so `s t a` is unchanged.
        assert_eq!(
            apply_rule(&Word::from_spaced("s t a", &inv)?, &coda_s_drop, &inv)?.to_spaced(),
            "s t a"
        );

        // Dynamic re-syllabification within a single directional pass:
        // Rule `RightToLeft`: `t > ∅ / _ .` on `a t t a` (`at.ta` -> deletes coda `t` -> `a.ta`),
        // and on `a t t t a` (`att.ta`): RightToLeft sees `t` at index 2 (coda boundary `_ .`),
        // deletes it -> `at.ta`, re-syllabifies so index 1 `t` is now at `_ .` and deletes it too!
        // Meanwhile `Simultaneous` only sees index 2 at `_ .` and leaves `a t t a`.
        let rtl_coda_t = Rule::new(
            "R_RTL_CODA_T",
            "t > ∅ / _ . (RTL)",
            vec![Pattern::Literal("t".to_owned())],
            vec![],
            vec![],
            vec![ContextElement::SyllableBoundary],
            ApplicationMode::RightToLeft,
        )?;
        let sim_coda_t = Rule::new(
            "R_SIM_CODA_T",
            "t > ∅ / _ . (SIM)",
            vec![Pattern::Literal("t".to_owned())],
            vec![],
            vec![],
            vec![ContextElement::SyllableBoundary],
            ApplicationMode::Simultaneous,
        )?;
        let attta = Word::from_spaced("a t t t a", &inv)?;
        assert_eq!(
            apply_rule(&attta, &sim_coda_t, &inv)?.to_spaced(),
            "a t t a"
        );
        assert_eq!(apply_rule(&attta, &rtl_coda_t, &inv)?.to_spaced(), "a t a");

        // 4. `.` combined with alpha variables in DP path:
        // Assimilate nasal across syllable boundary `.` to following onset stop place.
        let nasal_syl_assim = Rule::new(
            "R_NASAL_SYL_ALPHA",
            "Nasal assimilates to stop across syllable boundary",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![],
            vec![
                ContextElement::SyllableBoundary,
                ContextElement::Segment(Pattern::Constrained(
                    ConstrainedPattern::new(PatternBase::Features(
                        FeaturePattern::new().with_manner(Manner::Stop),
                    ))
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
                )),
            ],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a n k a", &inv)?, &nasal_syl_assim, &inv)?.to_spaced(),
            "a ŋ k a"
        );

        // 5. Words with no syllabic segments never match `.` or `+open`/`+heavy`.
        let no_vowels = Word::from_spaced("p t", &inv)?;
        let open_any = Rule::new(
            "R_OPEN_ANY",
            "Any segment in open syllable > a",
            vec![Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(FeaturePattern::new()))
                    .with_syllable(SyllableMatch::new().with_open(true)),
            )],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(apply_rule(&no_vowels, &open_any, &inv)?, no_vowels);
        assert_eq!(apply_rule(&no_vowels, &glottal_onset, &inv)?, no_vowels);

        // 6. Classical Latin penultimate stress law expressed with standard `Rule`s.
        let c_pat = Pattern::Features(FeaturePattern::new().with_syllabic(false));
        let syl_pat = Pattern::Features(FeaturePattern::new().with_syllabic(true));
        let stressed_syl = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_syllabic(true),
            ))
            .with_stress(StressMatch::Stressed),
        );
        let heavy_syl = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_syllabic(true),
            ))
            .with_syllable(SyllableMatch::new().with_weight(SyllableWeight::Heavy)),
        );
        let light_syl = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_syllabic(true),
            ))
            .with_syllable(SyllableMatch::new().with_weight(SyllableWeight::Light)),
        );
        let set_primary = vec![ReplacementItem::Mutate {
            source_index: 0,
            mutation: SegmentMutation::new().with_stress(StressUpdate::Set(Stress::Primary)),
        }];
        let latin_stress_rules = vec![
            Rule::new(
                "stress_reset",
                "Clear existing stress",
                vec![stressed_syl],
                vec![ReplacementItem::Mutate {
                    source_index: 0,
                    mutation: SegmentMutation::new()
                        .with_stress(StressUpdate::Set(Stress::Unstressed)),
                }],
                vec![],
                vec![],
                ApplicationMode::Simultaneous,
            )?,
            Rule::new(
                "stress_mono",
                "Monosyllable stress",
                vec![syl_pat.clone()],
                set_primary.clone(),
                vec![
                    ContextElement::WordBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                ],
                vec![
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::WordBoundary,
                ],
                ApplicationMode::Simultaneous,
            )?,
            Rule::new(
                "stress_disyllable",
                "Disyllable penultimate stress",
                vec![syl_pat.clone()],
                set_primary.clone(),
                vec![
                    ContextElement::WordBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                ],
                vec![
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::SyllableBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::Segment(syl_pat.clone()),
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::WordBoundary,
                ],
                ApplicationMode::Simultaneous,
            )?,
            Rule::new(
                "stress_heavy_penult",
                "Heavy penultimate stress",
                vec![heavy_syl],
                set_primary.clone(),
                vec![],
                vec![
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::SyllableBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::Segment(syl_pat.clone()),
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::WordBoundary,
                ],
                ApplicationMode::Simultaneous,
            )?,
            Rule::new(
                "stress_antepenult",
                "Antepenultimate stress when penult is light",
                vec![syl_pat.clone()],
                set_primary,
                vec![],
                vec![
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::SyllableBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::Segment(light_syl),
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::SyllableBoundary,
                    ContextElement::ZeroOrMore(c_pat.clone()),
                    ContextElement::Segment(syl_pat),
                    ContextElement::ZeroOrMore(c_pat),
                    ContextElement::WordBoundary,
                ],
                ApplicationMode::Simultaneous,
            )?,
        ];

        let latin_cases = [
            ("r eː k s", "r ˈeː k s"),
            ("a m a t", "ˈa m a t"),
            ("a m iː k u s", "a m ˈiː k u s"),
            ("f e n e s t r a", "f e n ˈe s t r a"),
            ("i n t e g r u m", "ˈi n t e g r u m"),
            ("k a l i d u m", "k ˈa l i d u m"),
            // Stress shift: erroneous stress on final vowel is reset and reassigned cleanly.
            ("k a l i d ˈu m", "k ˈa l i d u m"),
        ];
        for (input, expected) in latin_cases {
            let word = Word::from_spaced(input, &inv)?;
            let derived = derive(&word, &latin_stress_rules, &inv)?;
            assert_eq!(
                derived.final_word().to_spaced(),
                expected,
                "Latin stress mismatch for {input}"
            );
        }
        Ok(())
    }

    #[test]
    fn syllable_contexts_directional_resyllabification_and_dp_cpu_budget()
    -> Result<(), Box<dyn std::error::Error>> {
        use crate::engine::{ConstrainedPattern, PatternBase, SegmentMutation};
        use crate::phonology::SyllableMatch;

        let mut inv = m5_inventory()?;
        inv.insert(
            "ʔ",
            FeatureBundle::consonant(Manner::Stop, Place::Glottal, false),
        )?;

        // 1. `SyllableMatch` on non-nucleus segments (onset & coda stops) and inside left/right
        // `Segment`, `Optional`, `ZeroOrMore`, and alpha-variable DP contexts.
        let open_stop = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_manner(Manner::Stop),
            ))
            .with_syllable(SyllableMatch::new().with_open(true)),
        );
        let voice_open_stop = Rule::new(
            "R_VOICE_OPEN_STOP",
            "Voice stop in open syllable",
            vec![open_stop],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::from_features(FeatureMutation::new().set_voiced(true)),
            }],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        // `pa.tam`: `p` is in open `pa` -> `b`; `t` is in closed `tam` -> stays `t`.
        assert_eq!(
            apply_rule(
                &Word::from_spaced("p a t a m", &inv)?,
                &voice_open_stop,
                &inv
            )?
            .to_spaced(),
            "b a t a m"
        );

        let open_vowel = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))
            .with_syllable(SyllableMatch::new().with_open(true)),
        );
        let closed_vowel = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(
                FeaturePattern::new().with_manner(Manner::Vowel),
            ))
            .with_syllable(SyllableMatch::new().with_open(false)),
        );
        // Left `Segment` syllable predicate: voice `t` only after open vowel (`a.ta` vs `as.ta`).
        let left_seg_syl = Rule::new(
            "R_L_SEG_SYL",
            "t > d / V[+open] _",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![ContextElement::Segment(open_vowel.clone())],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a t a", &inv)?, &left_seg_syl, &inv)?.to_spaced(),
            "a d a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a s t a", &inv)?, &left_seg_syl, &inv)?.to_spaced(),
            "a s t a"
        );

        // Right `Optional` and `ZeroOrMore` syllable predicates distinguish open vs closed vowel.
        let opt_syl_ctx = Rule::new(
            "R_OPT_SYL",
            "t > d / _ (V[+closed]) #",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![],
            vec![
                ContextElement::Optional(closed_vowel.clone()),
                ContextElement::WordBoundary,
            ],
            ApplicationMode::Simultaneous,
        )?;
        // `a.ta`: final `a` is open, so optional `V[+closed]` cannot match `a` -> `t` unchanged.
        assert_eq!(
            apply_rule(&Word::from_spaced("a t a", &inv)?, &opt_syl_ctx, &inv)?.to_spaced(),
            "a t a"
        );
        // `a.t`: zero matches of optional -> `t` voices to `d`.
        assert_eq!(
            apply_rule(&Word::from_spaced("a t", &inv)?, &opt_syl_ctx, &inv)?.to_spaced(),
            "a d"
        );

        let star_syl_ctx = Rule::new(
            "R_STAR_SYL",
            "t > d / _ V[+open]* #",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![],
            vec![
                ContextElement::ZeroOrMore(open_vowel),
                ContextElement::WordBoundary,
            ],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("a t a", &inv)?, &star_syl_ctx, &inv)?.to_spaced(),
            "a d a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a t a m", &inv)?, &star_syl_ctx, &inv)?.to_spaced(),
            "a t a m"
        );

        // 2. `.` in left fast path and in both left & right alpha-variable DP paths must reject
        // non-boundaries.
        let left_dot_fast = Rule::new(
            "R_LEFT_DOT_FAST",
            "p > b / . _",
            vec![Pattern::Literal("p".to_owned())],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![ContextElement::SyllableBoundary],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        // `pa.pa`: both `p` sit at syllable onset `. _`; `s p a`: `p` is second onset consonant.
        assert_eq!(
            apply_rule(&Word::from_spaced("p a p a", &inv)?, &left_dot_fast, &inv)?.to_spaced(),
            "b a b a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("s p a", &inv)?, &left_dot_fast, &inv)?.to_spaced(),
            "s p a"
        );

        // Left alpha-variable DP with `.`: nasal assimilates to preceding stop ONLY across `.`
        // (i.e. stop is at end of previous syllable, nasal starts next syllable).
        let left_dot_alpha = Rule::new(
            "R_LEFT_DOT_ALPHA",
            "Nasal assimilates to stop across '.' on left",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![
                ContextElement::Segment(Pattern::Constrained(
                    ConstrainedPattern::new(PatternBase::Features(
                        FeaturePattern::new().with_manner(Manner::Stop),
                    ))
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
                )),
                ContextElement::SyllableBoundary,
            ],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        // `ak.na`: `k` precedes `.` before `n` -> `a k ŋ a`.
        // `k n a`: single syllable `kna`, no `.` between `k` and `n` -> stays `k n a`.
        assert_eq!(
            apply_rule(&Word::from_spaced("a k n a", &inv)?, &left_dot_alpha, &inv)?.to_spaced(),
            "a k ŋ a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("k n a", &inv)?, &left_dot_alpha, &inv)?.to_spaced(),
            "k n a"
        );

        // Right alpha-variable DP with `.` must reject when no boundary separates nasal and stop.
        let right_dot_alpha = Rule::new(
            "R_RIGHT_DOT_ALPHA",
            "Nasal assimilates to stop across '.' on right",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![],
            vec![
                ContextElement::SyllableBoundary,
                ContextElement::Segment(Pattern::Constrained(
                    ConstrainedPattern::new(PatternBase::Features(
                        FeaturePattern::new().with_manner(Manner::Stop),
                    ))
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
                )),
            ],
            ApplicationMode::Simultaneous,
        )?;
        // `an.ka`: `.` between `n` and `k` -> `a ŋ k a`; `a n k`: coda `nk`, no `.` -> `a n k`.
        assert_eq!(
            apply_rule(&Word::from_spaced("a n k a", &inv)?, &right_dot_alpha, &inv)?.to_spaced(),
            "a ŋ k a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("a n k", &inv)?, &right_dot_alpha, &inv)?.to_spaced(),
            "a n k"
        );

        // Alpha-variable DP path with `SyllableMatch` predicate on the variable-bearing stop:
        // assimilate nasal only to a stop in a CLOSED syllable (`an.kam` vs `an.ka`).
        let alpha_with_syl_pred = Rule::new(
            "R_ALPHA_SYL_PRED",
            "Nasal assimilates to stop in closed syllable",
            vec![Pattern::Features(
                FeaturePattern::new().with_manner(Manner::Nasal),
            )],
            vec![ReplacementItem::Mutate {
                source_index: 0,
                mutation: SegmentMutation::new()
                    .with_var(FeatureVar::same(FeatureField::Place, "α")),
            }],
            vec![],
            vec![ContextElement::Segment(Pattern::Constrained(
                ConstrainedPattern::new(PatternBase::Features(
                    FeaturePattern::new().with_manner(Manner::Stop),
                ))
                .with_syllable(SyllableMatch::new().with_open(false))
                .with_var(FeatureVar::same(FeatureField::Place, "α")),
            ))],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(
                &Word::from_spaced("a n k a m", &inv)?,
                &alpha_with_syl_pred,
                &inv
            )?
            .to_spaced(),
            "a ŋ k a m"
        );
        assert_eq!(
            apply_rule(
                &Word::from_spaced("a n k a", &inv)?,
                &alpha_with_syl_pred,
                &inv
            )?
            .to_spaced(),
            "a n k a"
        );

        // 3. `# . _` and `_ . #` match words with >= 1 syllable and reject 0-syllable words;
        // `. # _` and `_ # .` fail construction with `MisplacedWordBoundary`.
        let hash_dot_left = Rule::new(
            "R_HASH_DOT_L",
            "p > b / # . _",
            vec![Pattern::Literal("p".to_owned())],
            vec![ReplacementItem::Literal("b".to_owned())],
            vec![
                ContextElement::WordBoundary,
                ContextElement::SyllableBoundary,
            ],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p a", &inv)?, &hash_dot_left, &inv)?.to_spaced(),
            "b a"
        );
        assert_eq!(
            apply_rule(&Word::from_spaced("p t", &inv)?, &hash_dot_left, &inv)?.to_spaced(),
            "p t"
        );
        let dot_hash_right = Rule::new(
            "R_DOT_HASH_R",
            "a > e / _ . #",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![],
            vec![
                ContextElement::SyllableBoundary,
                ContextElement::WordBoundary,
            ],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p a", &inv)?, &dot_hash_right, &inv)?.to_spaced(),
            "p e"
        );
        assert_eq!(
            Rule::new(
                "R_BAD_DOT_HASH",
                ". # _",
                vec![Pattern::Literal("p".to_owned())],
                vec![ReplacementItem::Literal("b".to_owned())],
                vec![
                    ContextElement::SyllableBoundary,
                    ContextElement::WordBoundary,
                ],
                vec![],
                ApplicationMode::Simultaneous,
            ),
            Err(RuleError::MisplacedWordBoundary {
                rule_id: "R_BAD_DOT_HASH".to_owned(),
            })
        );
        assert_eq!(
            Rule::new(
                "R_BAD_HASH_DOT",
                "_ # .",
                vec![Pattern::Literal("a".to_owned())],
                vec![ReplacementItem::Literal("e".to_owned())],
                vec![],
                vec![
                    ContextElement::WordBoundary,
                    ContextElement::SyllableBoundary,
                ],
                ApplicationMode::Simultaneous,
            ),
            Err(RuleError::MisplacedWordBoundary {
                rule_id: "R_BAD_HASH_DOT".to_owned(),
            })
        );

        // 4. Dynamic re-syllabification in LeftToRight (N >= 1 rewrite AND 0 -> 1 insertion,
        // including 0-to-1 syllable creation) and RightToLeft (0 -> 1 insertion).
        // LTR N >= 1: `t > ∅ / _ .` on `a t t a` (`at.ta`) vs `a t a` (`a.ta`) isn't cascading,
        // so use `s > ∅` in closed syllable vs `p > a`:
        // Rule LTR: `[+stop, +closed] > a` on `p a s t a` (`pas.ta`):
        // - at index 0 (`p`, in closed `pas`), rewrites `p` -> `a` -> `a a s t a` (`a.as.ta`).
        // Better: Rule LTR `s > ∅ / _ t` doesn't use syllables; use `a > ∅ / _ .` vs:
        // Rule LTR: `t > ∅` on `p a t a`? Even simpler:
        // Rule LTR: `[+open] > ∅ / . _`? No, test feeding/bleeding on `p a t k a` (`pat.ka`):
        // Rule LTR: `k > ∅ / . _` vs `t > ∅ / _ .`:
        // Consider `p t a`:
        // Rule LTR: `p > a / . _` (in `p t a`, `p` is at `. _`, rewrites to `a` -> `a t a` (`a.ta`),
        // now `t` is at `. _`!) -> use `[stop, -voiced] > a / . _` on `p t a`:
        // - Simultaneous: only `p` is at `. _` in `p t a` -> `a t a`.
        // - LeftToRight: `p` -> `a` -> re-syllabifies `a t a` (`a.ta`), now `t` IS at `. _` -> `a a a`!
        let ltr_onset_vocalize = Rule::new(
            "R_LTR_RESYL",
            "[-voiced, stop] > a / . _ (LTR)",
            vec![Pattern::Features(
                FeaturePattern::new()
                    .with_manner(Manner::Stop)
                    .with_voiced(false),
            )],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![ContextElement::SyllableBoundary],
            vec![],
            ApplicationMode::LeftToRight,
        )?;
        let sim_onset_vocalize = Rule::new(
            "R_SIM_RESYL",
            "[-voiced, stop] > a / . _ (SIM)",
            vec![Pattern::Features(
                FeaturePattern::new()
                    .with_manner(Manner::Stop)
                    .with_voiced(false),
            )],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![ContextElement::SyllableBoundary],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let pta = Word::from_spaced("p t a", &inv)?;
        assert_eq!(
            apply_rule(&pta, &sim_onset_vocalize, &inv)?.to_spaced(),
            "a t a"
        );
        assert_eq!(
            apply_rule(&pta, &ltr_onset_vocalize, &inv)?.to_spaced(),
            "a a a"
        );

        // LTR 0 -> 1 insertion triggering 0-to-1 syllable creation and subsequent `.` match:
        // Rule LTR: `∅ > a / # _ p | . _ t` on `p t` (0 syllables initially!):
        // - gap 0 (`# _ p`): inserts `a` -> `a p t` (now 1 syllable `apt`, boundaries at 0 and 3).
        // - gap 2 (after `p`, before `t`): not a boundary.
        // Better: `∅ > a / # _ | . _ t` on `t`? Even cleaner:
        // On `p k t` with `∅ > a / # _ p | _ .`? Wait: on `p a t` with `∅ > a / p _ t` -> creates `.`!
        // On `p t k` (0 syllables): Rule LTR `∅ > a / # _ p | . _ #`:
        // - gap 0: `# _ p` matches -> inserts `a` -> `a p t k` (now 1 syllable `aptk`, boundary at end!).
        // - gap 4 (end of word): `. _ #` matches ONLY if LTR re-syllabified after inserting `a`!
        let ltr_ins_resyl = Rule::with_environments(
            "R_LTR_INS_RESYL",
            "Insert /a/ at #_p or ._# (LTR)",
            vec![],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![
                Environment::new(
                    vec![ContextElement::WordBoundary],
                    vec![ContextElement::Segment(Pattern::Literal("p".to_owned()))],
                ),
                Environment::new(
                    vec![ContextElement::SyllableBoundary],
                    vec![ContextElement::WordBoundary],
                ),
            ],
            ApplicationMode::LeftToRight,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p t", &inv)?, &ltr_ins_resyl, &inv)?.to_spaced(),
            "a p t a"
        );

        // RTL 0 -> 1 insertion triggering 0-to-1 syllable creation and re-syllabification:
        // On `p t` (0 syllables): Rule RTL `∅ > a / t _ # | # _ .`:
        // - gap 2 (`t _ #`): inserts `a` -> `p t a` (1 syllable `pta`, boundary at 0!).
        // - gap 0 (`# _ .`): matches ONLY if RTL re-syllabified after inserting `a`!
        let rtl_ins_resyl = Rule::with_environments(
            "R_RTL_INS_RESYL",
            "Insert /a/ at t_# or #_. (RTL)",
            vec![],
            vec![ReplacementItem::Literal("a".to_owned())],
            vec![
                Environment::new(
                    vec![ContextElement::Segment(Pattern::Literal("t".to_owned()))],
                    vec![ContextElement::WordBoundary],
                ),
                Environment::new(
                    vec![ContextElement::WordBoundary],
                    vec![ContextElement::SyllableBoundary],
                ),
            ],
            ApplicationMode::RightToLeft,
        )?;
        assert_eq!(
            apply_rule(&Word::from_spaced("p t", &inv)?, &rtl_ins_resyl, &inv)?.to_spaced(),
            "a p t a"
        );

        // 5. Cumulative `MAX_CONTEXT_STATES` budget:
        // (a) Must NOT reset across disjunctive environment branches (`|`).
        // 5 branches each using ~1000 states exceed 4096 cumulatively, though each branch is < 4096.
        let non_long = Pattern::Features(FeaturePattern::new().with_long(false));
        let alpha_place = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(FeaturePattern::new()))
                .with_var(FeatureVar::same(FeatureField::Place, "α")),
        );
        let beta_manner = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(FeaturePattern::new()))
                .with_var(FeatureVar::same(FeatureField::Manner, "β")),
        );
        let gamma_voiced = Pattern::Constrained(
            ConstrainedPattern::new(PatternBase::Features(FeaturePattern::new()))
                .with_var(FeatureVar::same(FeatureField::Voiced, "γ")),
        );
        // Word with diverse consonant triples -> ~30 distinct `(α, β, γ)` left bindings.
        let diverse = Word::from_spaced(
            "p t k b d g f s m n r p d k f t g m s b r n p k b f m t g s r d n a",
            &inv,
        )?;
        let mut long_right_fast = vec![ContextElement::ZeroOrMore(non_long.clone()); 250];
        long_right_fast.push(ContextElement::Segment(Pattern::Literal("ʔ".to_owned())));
        long_right_fast.push(ContextElement::WordBoundary);

        // (b) Multiple left-context bindings + long fast-path right context must hit the CPU cap.
        let fast_right_dos = Rule::new(
            "R_FAST_RIGHT_CPU_CAP",
            "Multiple left bindings + long fast-path right context",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![
                ContextElement::Segment(alpha_place.clone()),
                ContextElement::Segment(beta_manner.clone()),
                ContextElement::Segment(gamma_voiced.clone()),
                ContextElement::ZeroOrMore(non_long.clone()),
            ],
            long_right_fast,
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&diverse, &fast_right_dos, &inv),
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_FAST_RIGHT_CPU_CAP".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );

        // (c) Budget accumulates across disjunctive `|` branches (each branch alone succeeds,
        // 12 failing branches combined exceed `MAX_CONTEXT_STATES`).
        let mut branch_right = vec![ContextElement::ZeroOrMore(non_long.clone()); 20];
        branch_right.push(ContextElement::Segment(Pattern::Literal("ʔ".to_owned())));
        let single_branch_env = Environment::new(
            vec![
                ContextElement::Segment(alpha_place),
                ContextElement::Segment(beta_manner),
                ContextElement::Segment(gamma_voiced),
                ContextElement::ZeroOrMore(non_long),
            ],
            branch_right,
        );
        let one_branch_rule = Rule::with_environments(
            "R_ONE_BRANCH",
            "Single branch under budget",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![single_branch_env.clone()],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(apply_rule(&diverse, &one_branch_rule, &inv)?, diverse);

        let multi_branch_rule = Rule::with_environments(
            "R_MULTI_BRANCH_CAP",
            "Many branches exceed cumulative budget",
            vec![Pattern::Literal("a".to_owned())],
            vec![ReplacementItem::Literal("e".to_owned())],
            vec![single_branch_env; 20],
            ApplicationMode::Simultaneous,
        )?;
        assert_eq!(
            apply_rule(&diverse, &multi_branch_rule, &inv),
            Err(EngineError::ContextStateLimitExceeded {
                rule_id: "R_MULTI_BRANCH_CAP".to_owned(),
                limit: MAX_CONTEXT_STATES,
            })
        );

        Ok(())
    }
}
