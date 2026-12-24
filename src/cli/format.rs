//! Pure deterministic formatters for `text`, `markdown`, and hand-written RFC 8259 `json`.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use phonengine::{
    BatchReconstruction, BatchVerification, CorrespondenceEntry, CorrespondenceTable,
    DerivationStep, MultiAlignment, PairwiseAlignment, Segment, StageTrace, Word,
};

use super::args::OutputFormat;

/// Formatted row for the `run` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRow {
    /// Formatted input word.
    pub input: String,
    /// Formatted final output word.
    pub output: String,
    /// Ordered rule IDs that modified the word.
    pub rules_fired: Vec<String>,
}

/// Formatted single non-vacuous step inside a `trace` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StepRow {
    /// Rule identifier.
    pub rule_id: String,
    /// Human-readable rule name.
    pub rule_name: String,
    /// Formatted word immediately before the rule applied.
    pub before: String,
    /// Formatted word immediately after the rule applied.
    pub after: String,
}

/// Formatted per-stage trace inside a staged `trace` output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageTraceRow {
    /// Stage identifier.
    pub stage_id: String,
    /// Human-readable stage name.
    pub stage_name: String,
    /// Formatted word entering this stage.
    pub input: String,
    /// Formatted word leaving this stage.
    pub output: String,
    /// Non-vacuous rule steps executed within this stage.
    pub steps: Vec<StepRow>,
}

/// Formatted row for a flat `trace` execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatTraceRow {
    /// Formatted initial input word.
    pub input: String,
    /// Formatted final output word.
    pub output: String,
    /// Non-vacuous rule steps in execution order.
    pub steps: Vec<StepRow>,
}

/// Formatted row for a staged `trace` execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedTraceRow {
    /// Formatted initial input word.
    pub input: String,
    /// Formatted final output word.
    pub output: String,
    /// Root-to-target stage traces in chronological order.
    pub stages: Vec<StageTraceRow>,
}

/// Complete `trace` payload, distinguishing flat and staged programs by type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceOutput {
    /// Flat rule program trace.
    Flat(Vec<FlatTraceRow>),
    /// Root-to-target dialect-tree trace.
    Staged {
        /// Requested target stage identifier.
        target_stage: String,
        /// Per-word staged traces.
        rows: Vec<StagedTraceRow>,
    },
}

/// Formatted row for the `compare` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompareRow {
    /// Formatted initial input word.
    pub input: String,
    /// Outcome words aligned with the selected `stages` order.
    pub outcomes: Vec<String>,
}

/// Formats a [`Word`] using either `--spaced` or compact notation.
#[must_use]
pub fn format_word(word: &Word, spaced: bool) -> String {
    if spaced {
        word.to_spaced()
    } else {
        word.to_compact()
    }
}

/// Converts raw [`DerivationStep`] slices into formatted [`StepRow`]s.
#[must_use]
pub fn build_step_rows(steps: &[DerivationStep], spaced: bool) -> Vec<StepRow> {
    steps
        .iter()
        .map(|step| StepRow {
            rule_id: step.rule_id().to_owned(),
            rule_name: step.rule_name().to_owned(),
            before: format_word(step.word_before(), spaced),
            after: format_word(step.word_after(), spaced),
        })
        .collect()
}

/// Converts chronological [`StageTrace`] slices into formatted [`StageTraceRow`]s.
#[must_use]
pub fn build_stage_rows(stages: &[StageTrace], spaced: bool) -> Vec<StageTraceRow> {
    stages
        .iter()
        .map(|stage| StageTraceRow {
            stage_id: stage.stage_id().to_owned(),
            stage_name: stage.stage_name().to_owned(),
            input: format_word(stage.trace().initial(), spaced),
            output: format_word(stage.final_word(), spaced),
            steps: build_step_rows(stage.trace().steps(), spaced),
        })
        .collect()
}

/// Formats `run` results in the requested [`OutputFormat`].
#[must_use]
pub fn format_run(stage: Option<&str>, rows: &[RunRow], format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format_run_text(rows),
        OutputFormat::Markdown => format_run_markdown(rows),
        OutputFormat::Json => format_run_json(stage, rows),
    }
}

/// Formats `trace` results in the requested [`OutputFormat`].
#[must_use]
pub fn format_trace(output: &TraceOutput, format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format_trace_text(output),
        OutputFormat::Markdown => format_trace_markdown(output),
        OutputFormat::Json => format_trace_json(output),
    }
}

/// Formats `compare` results in the requested [`OutputFormat`].
#[must_use]
pub fn format_compare(stages: &[String], rows: &[CompareRow], format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format_compare_text(stages, rows),
        OutputFormat::Markdown => format_compare_markdown(stages, rows),
        OutputFormat::Json => format_compare_json(stages, rows),
    }
}

/// Formats `align` results in the requested [`OutputFormat`].
#[must_use]
pub fn format_align(alignments: &[MultiAlignment], format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format_align_text(alignments),
        OutputFormat::Markdown => format_align_markdown(alignments),
        OutputFormat::Json => format_align_json(alignments),
    }
}

/// Formats a [`CorrespondenceTable`] in the requested [`OutputFormat`].
#[must_use]
pub fn format_correspondences(table: &CorrespondenceTable, format: OutputFormat) -> String {
    match format {
        OutputFormat::Text => format_correspondences_text(table),
        OutputFormat::Markdown => format_correspondences_markdown(table),
        OutputFormat::Json => format_correspondences_json(table),
    }
}

/// Formats a [`BatchVerification`] report in the requested [`OutputFormat`].
#[must_use]
pub fn format_verify(
    from_stage: &str,
    ignore_stress: bool,
    batch: &BatchVerification,
    spaced: bool,
    format: OutputFormat,
) -> String {
    match format {
        OutputFormat::Text => format_verify_text(batch, spaced),
        OutputFormat::Markdown => format_verify_markdown(batch, spaced),
        OutputFormat::Json => format_verify_json(from_stage, ignore_stress, batch, spaced),
    }
}

/// Formats a [`BatchReconstruction`] report in the requested [`OutputFormat`].
#[must_use]
pub fn format_reconstruct(
    guided: bool,
    from_stage: Option<&str>,
    ignore_stress: bool,
    batch: &BatchReconstruction,
    spaced: bool,
    format: OutputFormat,
) -> String {
    match format {
        OutputFormat::Text => format_reconstruct_text(guided, batch, spaced),
        OutputFormat::Markdown => format_reconstruct_markdown(guided, batch, spaced),
        OutputFormat::Json => {
            format_reconstruct_json(guided, from_stage, ignore_stress, batch, spaced)
        }
    }
}

fn format_reconstruct_text(guided: bool, batch: &BatchReconstruction, spaced: bool) -> String {
    let mut out = String::new();
    for (idx, res) in batch.results.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if guided {
            let from = res.from_stage.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "{} (mode: guided, from: {from}, alignment cost: {})",
                res.cognate_id,
                res.alignment.cost()
            );
        } else {
            let _ = writeln!(
                out,
                "{} (mode: parsimony, alignment cost: {})",
                res.cognate_id,
                res.alignment.cost()
            );
        }

        if res.candidates.is_empty() {
            out.push_str("  (no valid candidates)\n");
        } else {
            for (c_idx, cand) in res.candidates.iter().enumerate() {
                let rank = c_idx + 1;
                let proto = format_word(&cand.proto, spaced);
                if let Some(ref ver) = cand.verification {
                    let refined_tag = if cand.refined { ", refined" } else { "" };
                    let _ = writeln!(
                        out,
                        "  {rank}. *{proto} (distance: {}, matched: {}/{}, parsimony: {}{refined_tag})",
                        ver.total_distance, ver.matched_count, ver.total_count, cand.parsimony_cost
                    );
                } else {
                    let _ = writeln!(
                        out,
                        "  {rank}. *{proto} (parsimony: {})",
                        cand.parsimony_cost
                    );
                }
            }
        }

        if res.discarded_candidates > 0 {
            let cand_label = if res.discarded_candidates == 1 {
                "candidate"
            } else {
                "candidates"
            };
            let _ = writeln!(
                out,
                "  (discarded {} {cand_label} due to derivation errors)",
                res.discarded_candidates
            );
        }
    }

    if !batch.results.is_empty() {
        out.push('\n');
    }
    if guided {
        let _ = writeln!(
            out,
            "Summary: {}/{} exact matches, total distance: {}",
            batch.exact_matches, batch.total_sets, batch.total_distance
        );
    } else {
        let set_label = if batch.total_sets == 1 {
            "cognate set"
        } else {
            "cognate sets"
        };
        let _ = writeln!(
            out,
            "Summary: {} {set_label} reconstructed, total parsimony cost: {}",
            batch.total_sets, batch.total_distance
        );
    }
    out
}

fn format_reconstruct_markdown(guided: bool, batch: &BatchReconstruction, spaced: bool) -> String {
    let mut out = String::new();
    for res in &batch.results {
        if guided {
            let from = res.from_stage.as_deref().unwrap_or("");
            let _ = writeln!(
                out,
                "## {} (mode: guided, from: {from}, alignment cost: {})\n",
                res.cognate_id,
                res.alignment.cost()
            );
        } else {
            let _ = writeln!(
                out,
                "## {} (mode: parsimony, alignment cost: {})\n",
                res.cognate_id,
                res.alignment.cost()
            );
        }

        if res.candidates.is_empty() {
            out.push_str("_No valid candidates._\n\n");
        } else if guided {
            out.push_str(
                "| Rank | Proto | Distance | Matched | Parsimony | Refined |\n| --- | --- | --- | --- | --- | --- |\n",
            );
            for (c_idx, cand) in res.candidates.iter().enumerate() {
                let rank = c_idx + 1;
                let proto = escape_markdown_cell(&format_word(&cand.proto, spaced));
                let refined = if cand.refined { "yes" } else { "no" };
                if let Some(ref ver) = cand.verification {
                    let _ = writeln!(
                        out,
                        "| {rank} | *{proto} | {} | {}/{} | {} | {refined} |",
                        ver.total_distance, ver.matched_count, ver.total_count, cand.parsimony_cost
                    );
                }
            }
            out.push('\n');
        } else {
            out.push_str("| Rank | Proto | Parsimony |\n| --- | --- | --- |\n");
            for (c_idx, cand) in res.candidates.iter().enumerate() {
                let rank = c_idx + 1;
                let proto = escape_markdown_cell(&format_word(&cand.proto, spaced));
                let _ = writeln!(out, "| {rank} | *{proto} | {} |", cand.parsimony_cost);
            }
            out.push('\n');
        }

        if res.discarded_candidates > 0 {
            let cand_label = if res.discarded_candidates == 1 {
                "candidate"
            } else {
                "candidates"
            };
            let _ = writeln!(
                out,
                "_Discarded {} {cand_label} due to derivation errors._\n",
                res.discarded_candidates
            );
        }
    }

    out.push_str("## Summary\n\n| Metric | Value |\n| --- | --- |\n");
    if guided {
        let _ = writeln!(
            out,
            "| Exact matches | {}/{} |",
            batch.exact_matches, batch.total_sets
        );
        let _ = writeln!(out, "| Total distance | {} |", batch.total_distance);
    } else {
        let _ = writeln!(out, "| Cognate sets | {} |", batch.total_sets);
        let _ = writeln!(out, "| Total parsimony cost | {} |", batch.total_distance);
    }
    out
}

fn format_reconstruct_json(
    guided: bool,
    from_stage: Option<&str>,
    ignore_stress: bool,
    batch: &BatchReconstruction,
    spaced: bool,
) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"reconstruct\",\n");
    push_indent(&mut out, 1);
    let mode = if guided { "guided" } else { "parsimony" };
    let _ = writeln!(out, "\"mode\": \"{mode}\",");
    push_indent(&mut out, 1);
    out.push_str("\"from_stage\": ");
    push_json_opt_str(&mut out, from_stage);
    out.push_str(",\n");
    push_indent(&mut out, 1);
    let _ = writeln!(out, "\"ignore_stress\": {ignore_stress},");
    push_indent(&mut out, 1);
    out.push_str("\"summary\": {\n");
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"total_sets\": {},", batch.total_sets);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"exact_matches\": {},", batch.exact_matches);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"total_distance\": {}", batch.total_distance);
    push_indent(&mut out, 1);
    out.push_str("},\n");
    push_indent(&mut out, 1);

    if batch.results.is_empty() {
        out.push_str("\"results\": []\n}\n");
        return out;
    }

    out.push_str("\"results\": [\n");
    for (r_idx, res) in batch.results.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"id\": ");
        push_json_str(&mut out, &res.cognate_id);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"from_stage\": ");
        push_json_opt_str(&mut out, res.from_stage.as_deref());
        out.push_str(",\n");
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"alignment_cost\": {},", res.alignment.cost());
        push_indent(&mut out, 3);
        let _ = writeln!(
            out,
            "\"discarded_candidates\": {},",
            res.discarded_candidates
        );
        push_indent(&mut out, 3);
        if res.candidates.is_empty() {
            out.push_str("\"candidates\": []\n");
        } else {
            out.push_str("\"candidates\": [\n");
            for (c_idx, cand) in res.candidates.iter().enumerate() {
                push_indent(&mut out, 4);
                out.push_str("{\n");
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"rank\": {},", c_idx + 1);
                push_indent(&mut out, 5);
                out.push_str("\"proto\": ");
                push_json_str(&mut out, &format_word(&cand.proto, spaced));
                out.push_str(",\n");
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"parsimony_cost\": {},", cand.parsimony_cost);
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"refined\": {},", cand.refined);
                push_indent(&mut out, 5);
                if let Some(ref ver) = cand.verification {
                    out.push_str("\"verification\": {\n");
                    push_indent(&mut out, 6);
                    let _ = writeln!(out, "\"all_matched\": {},", ver.all_matched());
                    push_indent(&mut out, 6);
                    let _ = writeln!(out, "\"matched_count\": {},", ver.matched_count);
                    push_indent(&mut out, 6);
                    let _ = writeln!(out, "\"total_count\": {},", ver.total_count);
                    push_indent(&mut out, 6);
                    let _ = writeln!(out, "\"total_distance\": {},", ver.total_distance);
                    push_indent(&mut out, 6);
                    if ver.comparisons.is_empty() {
                        out.push_str("\"comparisons\": {}\n");
                    } else {
                        out.push_str("\"comparisons\": {\n");
                        let cmp_len = ver.comparisons.len();
                        for (s_idx, (stage_id, cmp)) in ver.comparisons.iter().enumerate() {
                            push_indent(&mut out, 7);
                            push_json_str(&mut out, stage_id);
                            out.push_str(": {\n");
                            push_indent(&mut out, 8);
                            out.push_str("\"predicted\": ");
                            push_json_str(&mut out, &format_word(&cmp.predicted, spaced));
                            out.push_str(",\n");
                            push_indent(&mut out, 8);
                            out.push_str("\"attested\": ");
                            push_json_str(&mut out, &format_word(&cmp.attested, spaced));
                            out.push_str(",\n");
                            push_indent(&mut out, 8);
                            let _ = writeln!(out, "\"exact_match\": {},", cmp.exact_match);
                            push_indent(&mut out, 8);
                            let _ = writeln!(out, "\"segmental_match\": {},", cmp.segmental_match);
                            push_indent(&mut out, 8);
                            let _ = writeln!(out, "\"distance\": {}", cmp.distance);
                            push_indent(&mut out, 7);
                            out.push('}');
                            if s_idx + 1 < cmp_len {
                                out.push(',');
                            }
                            out.push('\n');
                        }
                        push_indent(&mut out, 6);
                        out.push_str("}\n");
                    }
                    push_indent(&mut out, 5);
                    out.push_str("}\n");
                } else {
                    out.push_str("\"verification\": null\n");
                }
                push_indent(&mut out, 4);
                out.push('}');
                if c_idx + 1 < res.candidates.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 3);
            out.push_str("]\n");
        }
        push_indent(&mut out, 2);
        out.push('}');
        if r_idx + 1 < batch.results.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

const fn is_combining_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x20D0..=0x20FF
            | 0xFE20..=0xFE2F
    )
}

fn display_width(text: &str) -> usize {
    text.chars().filter(|&ch| !is_combining_mark(ch)).count()
}

fn format_segment_opt(segment: Option<&Segment>) -> Option<String> {
    segment.map(|seg| {
        let mut cell = String::new();
        if let Some(marker) = seg.stress.ipa_marker() {
            cell.push(marker);
        }
        cell.push_str(&seg.symbol);
        cell
    })
}

fn format_segment_cell(segment: Option<&Segment>) -> String {
    format_segment_opt(segment).unwrap_or_else(|| "-".to_owned())
}

fn format_align_text(alignments: &[MultiAlignment]) -> String {
    let mut out = String::new();
    for (idx, alignment) in alignments.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "{} (cost: {})",
            alignment.cognate_id(),
            alignment.cost()
        );
        let col_count = alignment.len();
        let mut rows: Vec<Vec<String>> = Vec::with_capacity(alignment.varieties().len());
        for (row_idx, variety) in alignment.varieties().iter().enumerate() {
            let mut cells = Vec::with_capacity(1 + col_count);
            cells.push(variety.clone());
            for col in alignment.columns() {
                cells.push(format_segment_cell(col[row_idx].as_ref()));
            }
            rows.push(cells);
        }

        let mut widths = vec![0_usize; 1 + col_count];
        for row in &rows {
            for (c_idx, cell) in row.iter().enumerate() {
                widths[c_idx] = widths[c_idx].max(display_width(cell));
            }
        }
        for row in &rows {
            let refs: Vec<&str> = row.iter().map(String::as_str).collect();
            append_aligned_row(&mut out, &refs, &widths);
        }
    }
    out
}

fn format_align_markdown(alignments: &[MultiAlignment]) -> String {
    let mut out = String::new();
    for (idx, alignment) in alignments.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "## {} (cost: {})\n",
            alignment.cognate_id(),
            alignment.cost()
        );
        out.push_str("| Variety");
        for col_num in 1..=alignment.len() {
            let _ = write!(out, " | {col_num}");
        }
        out.push_str(" |\n| ---");
        for _ in 0..alignment.len() {
            out.push_str(" | ---");
        }
        out.push_str(" |\n");

        for (row_idx, variety) in alignment.varieties().iter().enumerate() {
            out.push_str("| ");
            out.push_str(&escape_markdown_cell(variety));
            for col in alignment.columns() {
                out.push_str(" | ");
                out.push_str(&escape_markdown_cell(&format_segment_cell(
                    col[row_idx].as_ref(),
                )));
            }
            out.push_str(" |\n");
        }
    }
    out
}

fn format_align_json(alignments: &[MultiAlignment]) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"align\",\n");
    push_indent(&mut out, 1);
    if alignments.is_empty() {
        out.push_str("\"results\": []\n}\n");
        return out;
    }
    out.push_str("\"results\": [\n");
    for (idx, alignment) in alignments.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"id\": ");
        push_json_str(&mut out, alignment.cognate_id());
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"varieties\": ");
        push_json_inline_str_array(&mut out, alignment.varieties());
        out.push_str(",\n");
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"cost\": {},", alignment.cost());
        push_indent(&mut out, 3);
        if alignment.columns().is_empty() {
            out.push_str("\"columns\": []\n");
        } else {
            out.push_str("\"columns\": [\n");
            for (c_idx, col) in alignment.columns().iter().enumerate() {
                push_indent(&mut out, 4);
                out.push_str("{ ");
                for (r_idx, variety) in alignment.varieties().iter().enumerate() {
                    if r_idx > 0 {
                        out.push_str(", ");
                    }
                    push_json_str(&mut out, variety);
                    out.push_str(": ");
                    let rendered = format_segment_opt(col[r_idx].as_ref());
                    push_json_opt_str(&mut out, rendered.as_deref());
                }
                out.push_str(" }");
                if c_idx + 1 < alignment.columns().len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 3);
            out.push_str("]\n");
        }
        push_indent(&mut out, 2);
        out.push('}');
        if idx + 1 < alignments.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn entry_cognate_ids(entry: &CorrespondenceEntry) -> String {
    let unique: BTreeSet<&str> = entry
        .occurrences
        .iter()
        .map(|occ| occ.cognate_id.as_str())
        .collect();
    let list: Vec<&str> = unique.into_iter().collect();
    list.join(", ")
}

fn format_correspondences_text(table: &CorrespondenceTable) -> String {
    let mut headers: Vec<&str> = table.varieties().iter().map(String::as_str).collect();
    headers.push("Count");
    headers.push("Regular");
    headers.push("Cognates");

    let mut rows: Vec<Vec<String>> = Vec::with_capacity(table.entries().len());
    for entry in table.entries() {
        let mut cells = Vec::with_capacity(headers.len());
        for reflex in &entry.reflexes {
            cells.push(reflex.clone().unwrap_or_else(|| "-".to_owned()));
        }
        cells.push(entry.count.to_string());
        cells.push(if entry.is_regular { "yes" } else { "no" }.to_owned());
        cells.push(entry_cognate_ids(entry));
        rows.push(cells);
    }

    let mut widths: Vec<usize> = headers.iter().map(|h| display_width(h).max(3)).collect();
    for row in &rows {
        for (idx, cell) in row.iter().enumerate() {
            widths[idx] = widths[idx].max(display_width(cell));
        }
    }

    let mut out = String::new();
    append_aligned_row(&mut out, &headers, &widths);
    let seps: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    let sep_refs: Vec<&str> = seps.iter().map(String::as_str).collect();
    append_aligned_row(&mut out, &sep_refs, &widths);
    for row in &rows {
        let refs: Vec<&str> = row.iter().map(String::as_str).collect();
        append_aligned_row(&mut out, &refs, &widths);
    }
    out
}

fn format_correspondences_markdown(table: &CorrespondenceTable) -> String {
    let mut out = String::new();
    out.push('|');
    for variety in table.varieties() {
        out.push(' ');
        out.push_str(&escape_markdown_cell(variety));
        out.push_str(" |");
    }
    out.push_str(" Count | Regular | Cognates |\n|");
    for _ in 0..(table.varieties().len() + 3) {
        out.push_str(" --- |");
    }
    out.push('\n');

    for entry in table.entries() {
        out.push('|');
        for reflex in &entry.reflexes {
            out.push(' ');
            out.push_str(&escape_markdown_cell(reflex.as_deref().unwrap_or("-")));
            out.push_str(" |");
        }
        let regular = if entry.is_regular { "yes" } else { "no" };
        let cognates = escape_markdown_cell(&entry_cognate_ids(entry));
        let _ = writeln!(out, " {} | {regular} | {cognates} |", entry.count);
    }
    out
}

fn format_correspondences_json(table: &CorrespondenceTable) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"correspondences\",\n");
    push_indent(&mut out, 1);
    out.push_str("\"varieties\": ");
    push_json_inline_str_array(&mut out, table.varieties());
    out.push_str(",\n");
    push_indent(&mut out, 1);
    let _ = writeln!(out, "\"min_frequency\": {},", table.min_frequency());
    push_indent(&mut out, 1);
    let _ = writeln!(out, "\"total_cognates\": {},", table.total_cognates());
    push_indent(&mut out, 1);
    let _ = writeln!(out, "\"total_columns\": {},", table.total_columns());
    push_indent(&mut out, 1);
    if table.entries().is_empty() {
        out.push_str("\"entries\": []\n}\n");
        return out;
    }
    out.push_str("\"entries\": [\n");
    for (e_idx, entry) in table.entries().iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"reflexes\": { ");
        for (r_idx, variety) in table.varieties().iter().enumerate() {
            if r_idx > 0 {
                out.push_str(", ");
            }
            push_json_str(&mut out, variety);
            out.push_str(": ");
            push_json_opt_str(&mut out, entry.reflexes[r_idx].as_deref());
        }
        out.push_str(" },\n");
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"count\": {},", entry.count);
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"is_identity\": {},", entry.is_identity);
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"is_regular\": {},", entry.is_regular);
        push_indent(&mut out, 3);
        if entry.occurrences.is_empty() {
            out.push_str("\"occurrences\": []\n");
        } else {
            out.push_str("\"occurrences\": [\n");
            for (o_idx, occ) in entry.occurrences.iter().enumerate() {
                push_indent(&mut out, 4);
                out.push_str("{\n");
                push_indent(&mut out, 5);
                out.push_str("\"cognate_id\": ");
                push_json_str(&mut out, &occ.cognate_id);
                out.push_str(",\n");
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"column\": {},", occ.column_index);
                push_indent(&mut out, 5);
                out.push_str("\"position\": ");
                push_json_str(&mut out, &occ.position.to_string());
                out.push_str(",\n");
                push_indent(&mut out, 5);
                out.push_str("\"contexts\": {\n");
                for (c_idx, variety) in table.varieties().iter().enumerate() {
                    push_indent(&mut out, 6);
                    push_json_str(&mut out, variety);
                    out.push_str(": { \"left\": ");
                    push_json_opt_str(&mut out, occ.contexts[c_idx].left.as_deref());
                    out.push_str(", \"right\": ");
                    push_json_opt_str(&mut out, occ.contexts[c_idx].right.as_deref());
                    out.push_str(" }");
                    if c_idx + 1 < table.varieties().len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                push_indent(&mut out, 5);
                out.push_str("}\n");
                push_indent(&mut out, 4);
                out.push('}');
                if o_idx + 1 < entry.occurrences.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 3);
            out.push_str("]\n");
        }
        push_indent(&mut out, 2);
        out.push('}');
        if e_idx + 1 < table.entries().len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn append_pairwise_alignment_text(out: &mut String, alignment: &PairwiseAlignment) {
    let mut pred_row = Vec::with_capacity(1 + alignment.len());
    let mut att_row = Vec::with_capacity(1 + alignment.len());
    pred_row.push("predicted".to_owned());
    att_row.push("attested".to_owned());
    for pair in alignment.columns() {
        pred_row.push(format_segment_cell(pair.left.as_ref()));
        att_row.push(format_segment_cell(pair.right.as_ref()));
    }
    let widths: Vec<usize> = pred_row
        .iter()
        .zip(att_row.iter())
        .map(|(a, b)| display_width(a).max(display_width(b)))
        .collect();

    out.push_str("    ");
    let pred_refs: Vec<&str> = pred_row.iter().map(String::as_str).collect();
    append_aligned_row(out, &pred_refs, &widths);
    out.push_str("    ");
    let att_refs: Vec<&str> = att_row.iter().map(String::as_str).collect();
    append_aligned_row(out, &att_refs, &widths);
}

fn format_verify_text(batch: &BatchVerification, spaced: bool) -> String {
    let mut out = String::new();
    for (idx, res) in batch.results.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let status = if res.all_matched() { "OK" } else { "MISMATCH" };
        let _ = writeln!(
            out,
            "[{status}] {}: *{} (from: {}, {}/{}, distance: {})",
            res.id,
            format_word(&res.proto, spaced),
            res.from_stage,
            res.matched_count,
            res.total_count,
            res.total_distance
        );
        for (stage_id, cmp) in &res.comparisons {
            let pred = format_word(&cmp.predicted, spaced);
            let att = format_word(&cmp.attested, spaced);
            if cmp.exact_match {
                let _ = writeln!(out, "  {stage_id}: {pred} == {att} [ok]");
            } else if cmp.segmental_match {
                let _ = writeln!(
                    out,
                    "  {stage_id}: predicted {pred} != attested {att} (stress mismatch, distance: {})",
                    cmp.distance
                );
                append_pairwise_alignment_text(&mut out, &cmp.alignment);
            } else {
                let _ = writeln!(
                    out,
                    "  {stage_id}: predicted {pred} != attested {att} (distance: {})",
                    cmp.distance
                );
                append_pairwise_alignment_text(&mut out, &cmp.alignment);
            }
        }
    }
    if !batch.results.is_empty() {
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "Summary: {}/{} hypotheses matched, {}/{} reflexes matched, total distance: {}",
        batch.matched_hypotheses,
        batch.total_hypotheses,
        batch.matched_reflexes,
        batch.total_reflexes,
        batch.total_distance
    );
    out
}

fn format_verify_markdown(batch: &BatchVerification, spaced: bool) -> String {
    let mut out = String::new();
    for res in &batch.results {
        let _ = writeln!(
            out,
            "## {} — *{} (from: {})\n",
            res.id,
            format_word(&res.proto, spaced),
            res.from_stage
        );
        out.push_str(
            "| Stage | Predicted | Attested | Match | Distance |\n| --- | --- | --- | --- | --- |\n",
        );
        for (stage_id, cmp) in &res.comparisons {
            let pred = escape_markdown_cell(&format_word(&cmp.predicted, spaced));
            let att = escape_markdown_cell(&format_word(&cmp.attested, spaced));
            let matched = if cmp.exact_match {
                "ok"
            } else if cmp.segmental_match {
                "stress mismatch"
            } else {
                "mismatch"
            };
            let _ = writeln!(
                out,
                "| {} | {pred} | {att} | {matched} | {} |",
                escape_markdown_cell(stage_id),
                cmp.distance
            );
        }
        out.push('\n');
    }
    out.push_str("## Summary\n\n| Metric | Value |\n| --- | --- |\n");
    let _ = writeln!(
        out,
        "| Hypotheses matched | {}/{} |",
        batch.matched_hypotheses, batch.total_hypotheses
    );
    let _ = writeln!(
        out,
        "| Reflexes matched | {}/{} |",
        batch.matched_reflexes, batch.total_reflexes
    );
    let _ = writeln!(out, "| Total distance | {} |", batch.total_distance);
    out
}

fn format_verify_json(
    from_stage: &str,
    ignore_stress: bool,
    batch: &BatchVerification,
    spaced: bool,
) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"verify\",\n");
    push_indent(&mut out, 1);
    out.push_str("\"from_stage\": ");
    push_json_str(&mut out, from_stage);
    out.push_str(",\n");
    push_indent(&mut out, 1);
    let _ = writeln!(out, "\"ignore_stress\": {ignore_stress},");
    push_indent(&mut out, 1);
    out.push_str("\"summary\": {\n");
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"total_hypotheses\": {},", batch.total_hypotheses);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"matched_hypotheses\": {},", batch.matched_hypotheses);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"total_reflexes\": {},", batch.total_reflexes);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"matched_reflexes\": {},", batch.matched_reflexes);
    push_indent(&mut out, 2);
    let _ = writeln!(out, "\"total_distance\": {}", batch.total_distance);
    push_indent(&mut out, 1);
    out.push_str("},\n");
    push_indent(&mut out, 1);
    if batch.results.is_empty() {
        out.push_str("\"results\": []\n}\n");
        return out;
    }
    out.push_str("\"results\": [\n");
    for (r_idx, res) in batch.results.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"id\": ");
        push_json_str(&mut out, &res.id);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"proto\": ");
        push_json_str(&mut out, &format_word(&res.proto, spaced));
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"from_stage\": ");
        push_json_str(&mut out, &res.from_stage);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"all_matched\": {},", res.all_matched());
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"matched_count\": {},", res.matched_count);
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"total_count\": {},", res.total_count);
        push_indent(&mut out, 3);
        let _ = writeln!(out, "\"total_distance\": {},", res.total_distance);
        push_indent(&mut out, 3);
        if res.comparisons.is_empty() {
            out.push_str("\"comparisons\": {}\n");
        } else {
            out.push_str("\"comparisons\": {\n");
            let cmp_len = res.comparisons.len();
            for (c_idx, (stage_id, cmp)) in res.comparisons.iter().enumerate() {
                push_indent(&mut out, 4);
                push_json_str(&mut out, stage_id);
                out.push_str(": {\n");
                push_indent(&mut out, 5);
                out.push_str("\"predicted\": ");
                push_json_str(&mut out, &format_word(&cmp.predicted, spaced));
                out.push_str(",\n");
                push_indent(&mut out, 5);
                out.push_str("\"attested\": ");
                push_json_str(&mut out, &format_word(&cmp.attested, spaced));
                out.push_str(",\n");
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"exact_match\": {},", cmp.exact_match);
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"segmental_match\": {},", cmp.segmental_match);
                push_indent(&mut out, 5);
                let _ = writeln!(out, "\"distance\": {},", cmp.distance);
                push_indent(&mut out, 5);
                if cmp.alignment.columns().is_empty() {
                    out.push_str("\"alignment\": []\n");
                } else {
                    out.push_str("\"alignment\": [\n");
                    let cols = cmp.alignment.columns();
                    for (a_idx, pair) in cols.iter().enumerate() {
                        push_indent(&mut out, 6);
                        out.push_str("{ \"predicted\": ");
                        let left = format_segment_opt(pair.left.as_ref());
                        push_json_opt_str(&mut out, left.as_deref());
                        out.push_str(", \"attested\": ");
                        let right = format_segment_opt(pair.right.as_ref());
                        push_json_opt_str(&mut out, right.as_deref());
                        out.push_str(" }");
                        if a_idx + 1 < cols.len() {
                            out.push(',');
                        }
                        out.push('\n');
                    }
                    push_indent(&mut out, 5);
                    out.push_str("]\n");
                }
                push_indent(&mut out, 4);
                out.push('}');
                if c_idx + 1 < cmp_len {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 3);
            out.push_str("}\n");
        }
        push_indent(&mut out, 2);
        out.push('}');
        if r_idx + 1 < batch.results.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn format_run_text(rows: &[RunRow]) -> String {
    let mut out = String::new();
    for row in rows {
        let _ = writeln!(out, "{} -> {}", row.input, row.output);
    }
    out
}

fn format_run_markdown(rows: &[RunRow]) -> String {
    let mut out = String::from("| Input | Output |\n| --- | --- |\n");
    for row in rows {
        let _ = writeln!(
            out,
            "| {} | {} |",
            escape_markdown_cell(&row.input),
            escape_markdown_cell(&row.output)
        );
    }
    out
}

fn format_trace_text(output: &TraceOutput) -> String {
    let mut out = String::new();
    match output {
        TraceOutput::Flat(rows) => {
            for (idx, row) in rows.iter().enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                let _ = writeln!(out, "{} -> {}", row.input, row.output);
                if row.steps.is_empty() {
                    out.push_str("  (no changes)\n");
                } else {
                    for step in &row.steps {
                        let _ = writeln!(
                            out,
                            "  [{}] {}: {} -> {}",
                            step.rule_id, step.rule_name, step.before, step.after
                        );
                    }
                }
            }
        }
        TraceOutput::Staged { target_stage, rows } => {
            for (idx, row) in rows.iter().enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                let _ = writeln!(
                    out,
                    "{} -> {} (stage: {target_stage})",
                    row.input, row.output
                );
                for st in &row.stages {
                    let _ = writeln!(
                        out,
                        "  stage {} ({}): {} -> {}",
                        st.stage_id, st.stage_name, st.input, st.output
                    );
                    if st.steps.is_empty() {
                        out.push_str("    (no changes)\n");
                    } else {
                        for step in &st.steps {
                            let _ = writeln!(
                                out,
                                "    [{}] {}: {} -> {}",
                                step.rule_id, step.rule_name, step.before, step.after
                            );
                        }
                    }
                }
            }
        }
    }
    out
}

fn format_trace_markdown(output: &TraceOutput) -> String {
    let mut out = String::new();
    match output {
        TraceOutput::Flat(rows) => {
            for (idx, row) in rows.iter().enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                let _ = writeln!(out, "## {} -> {}\n", row.input, row.output);
                append_markdown_steps(&mut out, &row.steps);
            }
        }
        TraceOutput::Staged { target_stage, rows } => {
            for (idx, row) in rows.iter().enumerate() {
                if idx > 0 {
                    out.push('\n');
                }
                let _ = writeln!(
                    out,
                    "## {} -> {} (stage: {target_stage})",
                    row.input, row.output
                );
                for st in &row.stages {
                    let _ = writeln!(
                        out,
                        "\n### {} — {} ({} -> {})\n",
                        st.stage_id, st.stage_name, st.input, st.output
                    );
                    append_markdown_steps(&mut out, &st.steps);
                }
            }
        }
    }
    out
}

fn append_markdown_steps(out: &mut String, steps: &[StepRow]) {
    if steps.is_empty() {
        out.push_str("_No changes._\n");
        return;
    }
    out.push_str("| Rule ID | Rule | Before | After |\n| --- | --- | --- | --- |\n");
    for step in steps {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            escape_markdown_cell(&step.rule_id),
            escape_markdown_cell(&step.rule_name),
            escape_markdown_cell(&step.before),
            escape_markdown_cell(&step.after)
        );
    }
}

fn format_compare_text(stages: &[String], rows: &[CompareRow]) -> String {
    if rows.is_empty() {
        return String::new();
    }

    let mut widths = Vec::with_capacity(1 + stages.len());
    widths.push(
        rows.iter()
            .map(|r| display_width(&r.input))
            .max()
            .unwrap_or(0)
            .max(display_width("Input"))
            .max(3),
    );
    for (idx, stage_id) in stages.iter().enumerate() {
        let max_cell = rows
            .iter()
            .filter_map(|r| r.outcomes.get(idx))
            .map(|s| display_width(s))
            .max()
            .unwrap_or(0);
        widths.push(max_cell.max(display_width(stage_id)).max(3));
    }

    let mut out = String::new();
    let mut headers = Vec::with_capacity(1 + stages.len());
    headers.push("Input");
    for stage_id in stages {
        headers.push(stage_id.as_str());
    }
    append_aligned_row(&mut out, &headers, &widths);

    let separators: Vec<String> = widths.iter().map(|w| "-".repeat(*w)).collect();
    let sep_refs: Vec<&str> = separators.iter().map(String::as_str).collect();
    append_aligned_row(&mut out, &sep_refs, &widths);

    for row in rows {
        let mut cells = Vec::with_capacity(1 + stages.len());
        cells.push(row.input.as_str());
        for outcome in &row.outcomes {
            cells.push(outcome.as_str());
        }
        append_aligned_row(&mut out, &cells, &widths);
    }
    out
}

fn append_aligned_row(out: &mut String, cells: &[&str], widths: &[usize]) {
    let mut line = String::new();
    for (idx, (cell, width)) in cells.iter().zip(widths.iter()).enumerate() {
        if idx > 0 {
            line.push_str("  ");
        }
        line.push_str(cell);
        if idx + 1 < cells.len() {
            let visual_len = display_width(cell);
            for _ in visual_len..*width {
                line.push(' ');
            }
        }
    }
    let trimmed = line.trim_end_matches(' ');
    out.push_str(trimmed);
    out.push('\n');
}

fn format_compare_markdown(stages: &[String], rows: &[CompareRow]) -> String {
    let mut out = String::from("| Input");
    for stage_id in stages {
        out.push_str(" | ");
        out.push_str(&escape_markdown_cell(stage_id));
    }
    out.push_str(" |\n| ---");
    for _ in stages {
        out.push_str(" | ---");
    }
    out.push_str(" |\n");

    for row in rows {
        out.push_str("| ");
        out.push_str(&escape_markdown_cell(&row.input));
        for outcome in &row.outcomes {
            out.push_str(" | ");
            out.push_str(&escape_markdown_cell(outcome));
        }
        out.push_str(" |\n");
    }
    out
}

fn escape_markdown_cell(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '|' => escaped.push_str("\\|"),
            '\n' | '\r' => escaped.push(' '),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn format_run_json(stage: Option<&str>, rows: &[RunRow]) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"run\",\n");
    push_indent(&mut out, 1);
    out.push_str("\"stage\": ");
    push_json_opt_str(&mut out, stage);
    out.push_str(",\n");
    push_indent(&mut out, 1);
    if rows.is_empty() {
        out.push_str("\"results\": []\n}\n");
        return out;
    }
    out.push_str("\"results\": [\n");
    for (idx, row) in rows.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"input\": ");
        push_json_str(&mut out, &row.input);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"output\": ");
        push_json_str(&mut out, &row.output);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        out.push_str("\"rules_fired\": ");
        push_json_inline_str_array(&mut out, &row.rules_fired);
        out.push('\n');
        push_indent(&mut out, 2);
        out.push('}');
        if idx + 1 < rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn format_trace_json(output: &TraceOutput) -> String {
    let (stage, is_empty) = match output {
        TraceOutput::Flat(rows) => (None, rows.is_empty()),
        TraceOutput::Staged { target_stage, rows } => {
            (Some(target_stage.as_str()), rows.is_empty())
        }
    };

    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"trace\",\n");
    push_indent(&mut out, 1);
    out.push_str("\"stage\": ");
    push_json_opt_str(&mut out, stage);
    out.push_str(",\n");
    push_indent(&mut out, 1);
    if is_empty {
        out.push_str("\"results\": []\n}\n");
        return out;
    }
    out.push_str("\"results\": [\n");
    match output {
        TraceOutput::Flat(rows) => {
            for (idx, row) in rows.iter().enumerate() {
                push_indent(&mut out, 2);
                out.push_str("{\n");
                push_indent(&mut out, 3);
                out.push_str("\"input\": ");
                push_json_str(&mut out, &row.input);
                out.push_str(",\n");
                push_indent(&mut out, 3);
                out.push_str("\"output\": ");
                push_json_str(&mut out, &row.output);
                out.push_str(",\n");
                push_indent(&mut out, 3);
                out.push_str("\"steps\": ");
                push_json_steps(&mut out, &row.steps, 3);
                out.push('\n');
                push_indent(&mut out, 2);
                out.push('}');
                if idx + 1 < rows.len() {
                    out.push(',');
                }
                out.push('\n');
            }
        }
        TraceOutput::Staged { rows, .. } => {
            for (idx, row) in rows.iter().enumerate() {
                push_indent(&mut out, 2);
                out.push_str("{\n");
                push_indent(&mut out, 3);
                out.push_str("\"input\": ");
                push_json_str(&mut out, &row.input);
                out.push_str(",\n");
                push_indent(&mut out, 3);
                out.push_str("\"output\": ");
                push_json_str(&mut out, &row.output);
                out.push_str(",\n");
                push_indent(&mut out, 3);
                out.push_str("\"stages\": ");
                push_json_stages(&mut out, &row.stages, 3);
                out.push('\n');
                push_indent(&mut out, 2);
                out.push('}');
                if idx + 1 < rows.len() {
                    out.push(',');
                }
                out.push('\n');
            }
        }
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn push_json_stages(out: &mut String, stages: &[StageTraceRow], level: usize) {
    if stages.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push_str("[\n");
    for (idx, st) in stages.iter().enumerate() {
        push_indent(out, level + 1);
        out.push_str("{\n");
        push_indent(out, level + 2);
        out.push_str("\"stage_id\": ");
        push_json_str(out, &st.stage_id);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"stage_name\": ");
        push_json_str(out, &st.stage_name);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"input\": ");
        push_json_str(out, &st.input);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"output\": ");
        push_json_str(out, &st.output);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"steps\": ");
        push_json_steps(out, &st.steps, level + 2);
        out.push('\n');
        push_indent(out, level + 1);
        out.push('}');
        if idx + 1 < stages.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(out, level);
    out.push(']');
}

fn push_json_steps(out: &mut String, steps: &[StepRow], level: usize) {
    if steps.is_empty() {
        out.push_str("[]");
        return;
    }
    out.push_str("[\n");
    for (idx, step) in steps.iter().enumerate() {
        push_indent(out, level + 1);
        out.push_str("{\n");
        push_indent(out, level + 2);
        out.push_str("\"rule_id\": ");
        push_json_str(out, &step.rule_id);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"rule_name\": ");
        push_json_str(out, &step.rule_name);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"before\": ");
        push_json_str(out, &step.before);
        out.push_str(",\n");
        push_indent(out, level + 2);
        out.push_str("\"after\": ");
        push_json_str(out, &step.after);
        out.push('\n');
        push_indent(out, level + 1);
        out.push('}');
        if idx + 1 < steps.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(out, level);
    out.push(']');
}

fn format_compare_json(stages: &[String], rows: &[CompareRow]) -> String {
    let mut out = String::from("{\n");
    push_indent(&mut out, 1);
    out.push_str("\"command\": \"compare\",\n");
    push_indent(&mut out, 1);
    out.push_str("\"stages\": ");
    push_json_inline_str_array(&mut out, stages);
    out.push_str(",\n");
    push_indent(&mut out, 1);
    if rows.is_empty() {
        out.push_str("\"results\": []\n}\n");
        return out;
    }
    out.push_str("\"results\": [\n");
    for (idx, row) in rows.iter().enumerate() {
        push_indent(&mut out, 2);
        out.push_str("{\n");
        push_indent(&mut out, 3);
        out.push_str("\"input\": ");
        push_json_str(&mut out, &row.input);
        out.push_str(",\n");
        push_indent(&mut out, 3);
        if stages.is_empty() {
            out.push_str("\"outcomes\": {}\n");
        } else {
            out.push_str("\"outcomes\": {\n");
            for (s_idx, stage_id) in stages.iter().enumerate() {
                push_indent(&mut out, 4);
                push_json_str(&mut out, stage_id);
                out.push_str(": ");
                let outcome = row.outcomes.get(s_idx).map_or("", String::as_str);
                push_json_str(&mut out, outcome);
                if s_idx + 1 < stages.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            push_indent(&mut out, 3);
            out.push_str("}\n");
        }
        push_indent(&mut out, 2);
        out.push('}');
        if idx + 1 < rows.len() {
            out.push(',');
        }
        out.push('\n');
    }
    push_indent(&mut out, 1);
    out.push_str("]\n}\n");
    out
}

fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}

fn push_json_opt_str(out: &mut String, value: Option<&str>) {
    match value {
        Some(text) => push_json_str(out, text),
        None => out.push_str("null"),
    }
}

fn push_json_inline_str_array(out: &mut String, values: &[String]) {
    out.push('[');
    for (idx, value) in values.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        push_json_str(out, value);
    }
    out.push(']');
}

fn push_json_str(out: &mut String, value: &str) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_string_escaping_handles_control_chars_quotes_and_ipa() {
        let mut rendered = String::new();
        push_json_str(&mut rendered, "a\"b\\c\n\r\t\u{0008}\u{000C}\u{0001}ʰˈeː");
        assert_eq!(rendered, "\"a\\\"b\\\\c\\n\\r\\t\\b\\f\\u0001ʰˈeː\"");
    }

    #[test]
    fn formats_run_across_text_markdown_and_json() {
        let rows = vec![RunRow {
            input: "vitam".to_owned(),
            output: "vida".to_owned(),
            rules_fired: vec!["R1".to_owned(), "R3".to_owned()],
        }];

        assert_eq!(
            format_run(None, &rows, OutputFormat::Text),
            "vitam -> vida\n"
        );
        assert_eq!(format_run(None, &[], OutputFormat::Text), "");
        assert_eq!(
            format_run(None, &[], OutputFormat::Markdown),
            "| Input | Output |\n| --- | --- |\n"
        );
        assert_eq!(
            format_run(None, &[], OutputFormat::Json),
            "{\n  \"command\": \"run\",\n  \"stage\": null,\n  \"results\": []\n}\n"
        );

        assert_eq!(
            format_run(None, &rows, OutputFormat::Markdown),
            "| Input | Output |\n| --- | --- |\n| vitam | vida |\n"
        );

        let expected_json = concat!(
            "{\n",
            "  \"command\": \"run\",\n",
            "  \"stage\": null,\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"input\": \"vitam\",\n",
            "      \"output\": \"vida\",\n",
            "      \"rules_fired\": [\"R1\", \"R3\"]\n",
            "    }\n",
            "  ]\n",
            "}\n",
        );
        assert_eq!(format_run(None, &rows, OutputFormat::Json), expected_json);
    }

    #[test]
    fn formats_flat_and_staged_traces_across_all_formats() {
        let flat = TraceOutput::Flat(vec![
            FlatTraceRow {
                input: "vitam".to_owned(),
                output: "vida".to_owned(),
                steps: vec![StepRow {
                    rule_id: "R1".to_owned(),
                    rule_name: "Final -m deletion".to_owned(),
                    before: "vitam".to_owned(),
                    after: "vita".to_owned(),
                }],
            },
            FlatTraceRow {
                input: "sala".to_owned(),
                output: "sala".to_owned(),
                steps: Vec::new(),
            },
        ]);

        assert_eq!(
            format_trace(&flat, OutputFormat::Text),
            concat!(
                "vitam -> vida\n",
                "  [R1] Final -m deletion: vitam -> vita\n",
                "\n",
                "sala -> sala\n",
                "  (no changes)\n",
            )
        );
        assert_eq!(
            format_trace(&flat, OutputFormat::Markdown),
            concat!(
                "## vitam -> vida\n\n",
                "| Rule ID | Rule | Before | After |\n",
                "| --- | --- | --- | --- |\n",
                "| R1 | Final -m deletion | vitam | vita |\n",
                "\n",
                "## sala -> sala\n\n",
                "_No changes._\n",
            )
        );

        let staged = TraceOutput::Staged {
            target_stage: "attic".to_owned(),
            rows: vec![StagedTraceRow {
                input: "tʰaːs".to_owned(),
                output: "tʰeːs".to_owned(),
                stages: vec![
                    StageTraceRow {
                        stage_id: "pie".to_owned(),
                        stage_name: "Proto-Indo-European".to_owned(),
                        input: "tʰaːs".to_owned(),
                        output: "tʰaːs".to_owned(),
                        steps: Vec::new(),
                    },
                    StageTraceRow {
                        stage_id: "attic".to_owned(),
                        stage_name: "Attic Greek".to_owned(),
                        input: "tʰaːs".to_owned(),
                        output: "tʰeːs".to_owned(),
                        steps: vec![StepRow {
                            rule_id: "a_raising".to_owned(),
                            rule_name: "a_raising".to_owned(),
                            before: "tʰaːs".to_owned(),
                            after: "tʰeːs".to_owned(),
                        }],
                    },
                ],
            }],
        };

        assert_eq!(
            format_trace(&staged, OutputFormat::Text),
            concat!(
                "tʰaːs -> tʰeːs (stage: attic)\n",
                "  stage pie (Proto-Indo-European): tʰaːs -> tʰaːs\n",
                "    (no changes)\n",
                "  stage attic (Attic Greek): tʰaːs -> tʰeːs\n",
                "    [a_raising] a_raising: tʰaːs -> tʰeːs\n",
            )
        );
        assert_eq!(
            format_trace(&staged, OutputFormat::Markdown),
            concat!(
                "## tʰaːs -> tʰeːs (stage: attic)\n\n",
                "### pie — Proto-Indo-European (tʰaːs -> tʰaːs)\n\n",
                "_No changes._\n\n",
                "### attic — Attic Greek (tʰaːs -> tʰeːs)\n\n",
                "| Rule ID | Rule | Before | After |\n",
                "| --- | --- | --- | --- |\n",
                "| a_raising | a_raising | tʰaːs | tʰeːs |\n",
            )
        );
        assert_eq!(
            format_trace(&staged, OutputFormat::Json),
            concat!(
                "{\n",
                "  \"command\": \"trace\",\n",
                "  \"stage\": \"attic\",\n",
                "  \"results\": [\n",
                "    {\n",
                "      \"input\": \"tʰaːs\",\n",
                "      \"output\": \"tʰeːs\",\n",
                "      \"stages\": [\n",
                "        {\n",
                "          \"stage_id\": \"pie\",\n",
                "          \"stage_name\": \"Proto-Indo-European\",\n",
                "          \"input\": \"tʰaːs\",\n",
                "          \"output\": \"tʰaːs\",\n",
                "          \"steps\": []\n",
                "        },\n",
                "        {\n",
                "          \"stage_id\": \"attic\",\n",
                "          \"stage_name\": \"Attic Greek\",\n",
                "          \"input\": \"tʰaːs\",\n",
                "          \"output\": \"tʰeːs\",\n",
                "          \"steps\": [\n",
                "            {\n",
                "              \"rule_id\": \"a_raising\",\n",
                "              \"rule_name\": \"a_raising\",\n",
                "              \"before\": \"tʰaːs\",\n",
                "              \"after\": \"tʰeːs\"\n",
                "            }\n",
                "          ]\n",
                "        }\n",
                "      ]\n",
                "    }\n",
                "  ]\n",
                "}\n",
            )
        );

        let empty_flat = TraceOutput::Flat(Vec::new());
        assert_eq!(format_trace(&empty_flat, OutputFormat::Text), "");
        assert_eq!(format_trace(&empty_flat, OutputFormat::Markdown), "");
        assert_eq!(
            format_trace(&empty_flat, OutputFormat::Json),
            "{\n  \"command\": \"trace\",\n  \"stage\": null,\n  \"results\": []\n}\n"
        );
    }

    #[test]
    fn formats_compare_trims_trailing_spaces_on_empty_outcomes_and_escapes_pipes() {
        let stages = vec!["attic".to_owned(), "ionic".to_owned()];
        let rows = vec![
            CompareRow {
                input: "maːtʰeːs".to_owned(),
                outcomes: vec!["meːtʰeːs".to_owned(), "meːtʰeːs".to_owned()],
            },
            CompareRow {
                input: "m".to_owned(),
                outcomes: vec!["m".to_owned(), String::new()],
            },
        ];

        assert_eq!(format_compare(&stages, &[], OutputFormat::Text), "");
        assert_eq!(
            format_compare(&stages, &[], OutputFormat::Markdown),
            "| Input | attic | ionic |\n| --- | --- | --- |\n"
        );
        assert_eq!(
            format_compare(&stages, &[], OutputFormat::Json),
            "{\n  \"command\": \"compare\",\n  \"stages\": [\"attic\", \"ionic\"],\n  \"results\": []\n}\n"
        );

        let compare_text = format_compare(&stages, &rows, OutputFormat::Text);
        assert_eq!(
            compare_text,
            concat!(
                "Input     attic     ionic\n",
                "--------  --------  --------\n",
                "maːtʰeːs  meːtʰeːs  meːtʰeːs\n",
                "m         m\n",
            )
        );
        for line in compare_text.lines() {
            assert!(!line.ends_with(' '), "trailing space on line: {line:?}");
        }

        assert_eq!(
            format_compare(&stages, &rows[..1], OutputFormat::Markdown),
            "| Input | attic | ionic |\n| --- | --- | --- |\n| maːtʰeːs | meːtʰeːs | meːtʰeːs |\n"
        );
        assert_eq!(
            format_compare(&stages, &rows[..1], OutputFormat::Json),
            concat!(
                "{\n",
                "  \"command\": \"compare\",\n",
                "  \"stages\": [\"attic\", \"ionic\"],\n",
                "  \"results\": [\n",
                "    {\n",
                "      \"input\": \"maːtʰeːs\",\n",
                "      \"outcomes\": {\n",
                "        \"attic\": \"meːtʰeːs\",\n",
                "        \"ionic\": \"meːtʰeːs\"\n",
                "      }\n",
                "    }\n",
                "  ]\n",
                "}\n",
            )
        );

        assert_eq!(escape_markdown_cell("a|b"), "a\\|b");
    }

    #[test]
    fn formats_align_correspondences_and_verify_across_all_formats()
    -> Result<(), Box<dyn std::error::Error>> {
        use phonengine::{
            ApplicationMode, Backness, CognateSet, CorrespondenceConfig, DialectNode, DialectTree,
            DistanceWeights, FeatureBundle, Height, Inventory, Manner, Pattern, Place,
            ProtoHypothesis, ReplacementItem, Rule, VerifyConfig, align_cognates,
            extract_correspondences, verify_proto_batch,
        };
        use std::collections::BTreeMap;

        let mut inv = Inventory::new();
        inv.insert(
            "v",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, true),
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
            "i",
            FeatureBundle::vowel(Height::High, Backness::Front, false),
        )?;
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "ə",
            FeatureBundle::vowel(Height::MidHigh, Backness::Central, false),
        )?;

        let set = CognateSet::new(
            "life",
            BTreeMap::from([
                ("french".to_owned(), Word::from_spaced("v ˈi ə", &inv)?),
                ("italian".to_owned(), Word::from_spaced("v ˈi t a", &inv)?),
                ("spanish".to_owned(), Word::from_spaced("v ˈi d a", &inv)?),
            ]),
        )?;
        let aligned = align_cognates(&set, &DistanceWeights::default());

        let align_text = format_align(std::slice::from_ref(&aligned), OutputFormat::Text);
        assert!(align_text.starts_with("life (cost: 30)\n"));
        assert!(align_text.contains("french"));
        assert!(align_text.contains('-'));
        let align_md = format_align(std::slice::from_ref(&aligned), OutputFormat::Markdown);
        assert!(align_md.contains("## life (cost: 30)"));
        assert!(align_md.contains("| Variety | 1 | 2 | 3 | 4 |"));
        let align_json = format_align(std::slice::from_ref(&aligned), OutputFormat::Json);
        assert!(align_json.contains("\"command\": \"align\""));
        assert!(align_json.contains("\"cost\": 30"));
        assert!(align_json.contains("\"french\": null, \"italian\": \"t\", \"spanish\": \"d\""));

        let table = extract_correspondences(
            std::slice::from_ref(&aligned),
            &CorrespondenceConfig {
                min_frequency: 1,
                include_identity: false,
            },
        )?;
        let corr_text = format_correspondences(&table, OutputFormat::Text);
        assert!(corr_text.contains("french"));
        assert!(corr_text.contains("Count"));
        assert!(corr_text.contains("yes"));
        let corr_md = format_correspondences(&table, OutputFormat::Markdown);
        assert!(corr_md.contains("| french | italian | spanish | Count | Regular | Cognates |"));
        let corr_json = format_correspondences(&table, OutputFormat::Json);
        assert!(corr_json.contains("\"command\": \"correspondences\""));
        assert!(corr_json.contains("\"position\": \"medial\""));

        let voice = Rule::new(
            "voice",
            "t > d",
            vec![Pattern::Literal("t".to_owned())],
            vec![ReplacementItem::Literal("d".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let tree = DialectTree::new(vec![
            DialectNode::new("root", "Root", None, vec![]),
            DialectNode::new("es", "Spanish", Some("root".to_owned()), vec![voice]),
        ])?;
        let hyp = ProtoHypothesis::new(
            "life",
            Word::from_spaced("v ˈi t a", &inv)?,
            None,
            BTreeMap::from([("es".to_owned(), Word::from_spaced("v ˈi t a", &inv)?)]),
        )?;
        let batch = verify_proto_batch(&tree, &inv, &[hyp], &VerifyConfig::default())?;

        let verify_text = format_verify("root", false, &batch, false, OutputFormat::Text);
        assert!(verify_text.contains("[MISMATCH] life: *vˈita"));
        assert!(verify_text.contains("predicted vˈida != attested vˈita (distance: 2)"));
        assert!(
            verify_text.contains(
                "Summary: 0/1 hypotheses matched, 0/1 reflexes matched, total distance: 2"
            )
        );
        let verify_md = format_verify("root", false, &batch, false, OutputFormat::Markdown);
        assert!(verify_md.contains("## life — *vˈita (from: root)"));
        assert!(verify_md.contains("| es | vˈida | vˈita | mismatch | 2 |"));
        assert!(verify_md.contains("## Summary"));
        let verify_json = format_verify("root", false, &batch, false, OutputFormat::Json);
        assert!(verify_json.contains("\"command\": \"verify\""));
        assert!(verify_json.contains("\"all_matched\": false"));
        assert!(verify_json.contains("\"distance\": 2"));

        // Stress-only mismatch is explicitly labeled in text and markdown.
        let stress_hyp = ProtoHypothesis::new(
            "stress",
            Word::from_spaced("v ˈi d a", &inv)?,
            None,
            BTreeMap::from([("es".to_owned(), Word::from_spaced("v i d ˈa", &inv)?)]),
        )?;
        let stress_batch =
            verify_proto_batch(&tree, &inv, &[stress_hyp], &VerifyConfig::default())?;
        let stress_text = format_verify("root", false, &stress_batch, false, OutputFormat::Text);
        assert!(stress_text.contains("(stress mismatch, distance: 0)"));
        let stress_md = format_verify("root", false, &stress_batch, false, OutputFormat::Markdown);
        assert!(stress_md.contains("| es | vˈida | vidˈa | stress mismatch | 0 |"));

        // Combining diacritics (`n\u{0325}`, `r\u{0325}`) do not skew text table widths.
        assert_eq!(display_width("n\u{0325}a"), 2);
        let comb_rows = vec![
            CompareRow {
                input: "n\u{0325}a".to_owned(),
                outcomes: vec!["a".to_owned()],
            },
            CompareRow {
                input: "ba".to_owned(),
                outcomes: vec!["a".to_owned()],
            },
        ];
        let comb_table = format_compare(&["out".to_owned()], &comb_rows, OutputFormat::Text);
        assert_eq!(
            comb_table,
            "Input  out\n-----  ---\nn\u{0325}a     a\nba     a\n"
        );

        // `format_reconstruct` covers parsimony, guided, and all-discarded modes across all 3 formats.
        let rec_batch = phonengine::reconstruct_batch_parsimony(
            std::slice::from_ref(&set),
            &inv,
            &phonengine::ReconstructConfig::default(),
        )?;
        let rec_text =
            format_reconstruct(false, None, false, &rec_batch, false, OutputFormat::Text);
        assert!(rec_text.contains("life (mode: parsimony, alignment cost: 30)"));
        assert!(rec_text.contains("Summary: 1 cognate set reconstructed"));
        let rec_md = format_reconstruct(
            false,
            None,
            false,
            &rec_batch,
            false,
            OutputFormat::Markdown,
        );
        assert!(rec_md.contains("| Rank | Proto | Parsimony |"));
        let rec_json =
            format_reconstruct(false, None, false, &rec_batch, false, OutputFormat::Json);
        assert!(rec_json.contains("\"command\": \"reconstruct\""));
        assert!(rec_json.contains("\"mode\": \"parsimony\""));
        assert!(rec_json.contains("\"verification\": null"));

        // Guided mode with `candidates.is_empty()` and `discarded_candidates == 1`.
        let always_fail = Rule::new(
            "fail_all",
            "any > z",
            vec![Pattern::Features(phonengine::FeaturePattern::new())],
            vec![ReplacementItem::Literal("z".to_owned())],
            vec![],
            vec![],
            ApplicationMode::Simultaneous,
        )?;
        let fail_tree = DialectTree::new(vec![
            DialectNode::new("root", "Root", None, vec![]),
            DialectNode::new("d1", "D1", Some("root".to_owned()), vec![always_fail]),
            DialectNode::new("d2", "D2", Some("root".to_owned()), vec![]),
        ])?;
        let fail_set = CognateSet::new(
            "broken",
            BTreeMap::from([
                ("d1".to_owned(), Word::from_spaced("v ˈi", &inv)?),
                ("d2".to_owned(), Word::from_spaced("v ˈi", &inv)?),
            ]),
        )?;
        let discarded_batch = phonengine::reconstruct_batch_guided(
            &[fail_set],
            &fail_tree,
            &inv,
            None,
            &phonengine::ReconstructConfig {
                allow_epenthesis: false,
                beam_width: 1,
                top_candidates_per_column: 1,
                ..phonengine::ReconstructConfig::default()
            },
        )?;
        let disc_text = format_reconstruct(
            true,
            Some("root"),
            false,
            &discarded_batch,
            false,
            OutputFormat::Text,
        );
        assert!(disc_text.contains("  (no valid candidates)"));
        assert!(disc_text.contains("  (discarded 1 candidate due to derivation errors)"));
        let disc_md = format_reconstruct(
            true,
            Some("root"),
            false,
            &discarded_batch,
            false,
            OutputFormat::Markdown,
        );
        assert!(disc_md.contains("_No valid candidates._"));
        assert!(disc_md.contains("_Discarded 1 candidate due to derivation errors._"));
        let disc_json = format_reconstruct(
            true,
            Some("root"),
            false,
            &discarded_batch,
            false,
            OutputFormat::Json,
        );
        assert!(disc_json.contains("\"discarded_candidates\": 1"));
        assert!(disc_json.contains("\"candidates\": []"));
        Ok(())
    }
}
