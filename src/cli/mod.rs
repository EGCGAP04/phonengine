//! Command-line driver for PhonEngine (`run`, `trace`, `compare`, `align`, `correspondences`,
//! `verify`, `reconstruct`).

pub mod args;
pub mod error;
pub mod format;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;

use clap::Parser;
use phonengine::{
    CognateSet, CorrespondenceConfig, DialectTree, DistanceWeights, Inventory, Program,
    ProtoHypothesis, ReconstructConfig, VerifyConfig, Word, align_cognates, derive_with_syllables,
    extract_correspondences, parse_program, reconstruct_batch_guided, reconstruct_batch_parsimony,
    tokenize_word, verify_proto_batch,
};

use args::{Cli, Command, CommonArgs, ExportArgs};
use error::CliError;
use format::{
    CompareRow, FlatTraceRow, RunRow, StagedTraceRow, TraceOutput, build_stage_rows,
    build_step_rows, format_align, format_compare, format_correspondences, format_reconstruct,
    format_run, format_trace, format_verify, format_word,
};

enum ExecutionTarget<'a> {
    Flat,
    Stage(&'a DialectTree, &'a str),
}

/// Parses arguments, executes the selected command, and maps failures to exit codes.
pub fn run() -> ExitCode {
    let cli = Cli::parse();
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut stdin_lock = stdin.lock();
    let mut stdout_lock = stdout.lock();

    match execute(cli, &mut stdin_lock, &mut stdout_lock) {
        Ok(code) => code,
        Err(err) => {
            let mut stderr = io::stderr().lock();
            let _ = writeln!(stderr, "error: {err}");
            ExitCode::FAILURE
        }
    }
}

/// Executes a parsed [`Cli`] command using explicit `stdin` and `stdout` streams, returning the
/// process exit code on non-error completion (e.g. `ExitCode::FAILURE` for `verify --check` when
/// mismatches are found).
///
/// # Errors
///
/// Returns [`CliError`] on I/O, DSL parsing, empty inventory, word/table parsing, stage
/// validation, comparative validation, or engine evaluation failures.
pub fn execute<R: BufRead, W: Write>(
    cli: Cli,
    stdin: &mut R,
    stdout: &mut W,
) -> Result<ExitCode, CliError> {
    let (rules_path, output_path, stdin_conflict) = match &cli.command {
        Command::Run { common, .. }
        | Command::Trace { common, .. }
        | Command::Compare { common, .. } => (
            common.rules.as_path(),
            common.output.as_deref(),
            is_stdin_path(&common.rules)
                && common.words.is_empty()
                && common.words_file.as_deref().is_none_or(is_stdin_path),
        ),
        Command::Align {
            rules,
            forms,
            cognates,
            export,
        }
        | Command::Reconstruct {
            rules,
            forms,
            cognates,
            export,
            ..
        } => (
            rules.as_path(),
            export.output.as_deref(),
            is_stdin_path(rules)
                && forms.is_empty()
                && cognates.as_deref().is_none_or(is_stdin_path),
        ),
        Command::Correspondences {
            rules,
            cognates,
            export,
            ..
        } => (
            rules.as_path(),
            export.output.as_deref(),
            is_stdin_path(rules) && is_stdin_path(cognates),
        ),
        Command::Verify {
            rules,
            hypotheses,
            export,
            ..
        } => (
            rules.as_path(),
            export.output.as_deref(),
            is_stdin_path(rules) && is_stdin_path(hypotheses),
        ),
    };

    if stdin_conflict {
        return Err(CliError::StdinConflict);
    }

    let (_, rules_src) = read_source(rules_path, stdin)?;
    let program = parse_program(&rules_src)?;
    if program.inventory.is_empty() {
        return Err(CliError::EmptyInventory);
    }

    let (rendered, exit_code) = match &cli.command {
        Command::Run { stage, common } => (
            run_command(&program, stage.as_deref(), common, stdin)?,
            ExitCode::SUCCESS,
        ),
        Command::Trace { stage, common } => (
            trace_command(&program, stage.as_deref(), common, stdin)?,
            ExitCode::SUCCESS,
        ),
        Command::Compare { stages, common } => (
            compare_command(&program, stages.as_deref(), common, stdin)?,
            ExitCode::SUCCESS,
        ),
        Command::Align {
            forms,
            cognates,
            export,
            ..
        } => (
            align_command(&program, forms, cognates.as_deref(), export, stdin)?,
            ExitCode::SUCCESS,
        ),
        Command::Correspondences {
            cognates,
            min_freq,
            no_identity,
            export,
            ..
        } => (
            correspondences_command(&program, cognates, *min_freq, *no_identity, export, stdin)?,
            ExitCode::SUCCESS,
        ),
        Command::Verify {
            hypotheses,
            from_stage,
            ignore_stress,
            check,
            export,
            ..
        } => verify_command(
            &program,
            hypotheses,
            from_stage.as_deref(),
            *ignore_stress,
            *check,
            export,
            stdin,
        )?,
        Command::Reconstruct {
            forms,
            cognates,
            from_stage,
            top,
            no_rules,
            no_refine,
            ignore_stress,
            export,
            ..
        } => (
            reconstruct_command(
                &program,
                forms,
                cognates.as_deref(),
                from_stage.as_deref(),
                *top,
                *no_rules,
                *no_refine,
                *ignore_stress,
                export,
                stdin,
            )?,
            ExitCode::SUCCESS,
        ),
    };

    write_output(output_path, &rendered, stdout)?;
    Ok(exit_code)
}

fn is_stdin_path(path: &Path) -> bool {
    path.as_os_str() == OsStr::new("-")
}

fn resolve_target<'a>(
    program: &'a Program,
    stage: Option<&'a str>,
) -> Result<ExecutionTarget<'a>, CliError> {
    match (&program.dialect_tree, stage) {
        (Some(tree), Some(stage_id)) => {
            if tree.node(stage_id).is_none() {
                return Err(CliError::UnknownStage(stage_id.to_owned()));
            }
            Ok(ExecutionTarget::Stage(tree, stage_id))
        }
        (Some(_), None) => Err(CliError::MissingStage),
        (None, Some(stage_id)) => Err(CliError::UnexpectedStage(stage_id.to_owned())),
        (None, None) => Ok(ExecutionTarget::Flat),
    }
}

fn run_command<R: BufRead>(
    program: &Program,
    stage: Option<&str>,
    common: &CommonArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    let target = resolve_target(program, stage)?;
    let raw_words = load_words(common, stdin)?;
    let words = parse_words(&raw_words, program, common.spaced)?;
    let mut rows = Vec::with_capacity(words.len());

    match target {
        ExecutionTarget::Stage(tree, stage_id) => {
            for (raw, word) in raw_words.iter().zip(words.iter()) {
                let trace = tree
                    .derive_stage(word, stage_id, &program.inventory)
                    .map_err(|source| CliError::Engine {
                        word: raw.clone(),
                        source,
                    })?;
                let mut rules_fired = Vec::new();
                for stage_trace in trace.stages() {
                    for rule_id in stage_trace.trace().fired_rule_ids() {
                        rules_fired.push(rule_id.to_owned());
                    }
                }
                rows.push(RunRow {
                    input: format_word(trace.initial(), common.spaced),
                    output: format_word(trace.final_word(), common.spaced),
                    rules_fired,
                });
            }
        }
        ExecutionTarget::Flat => {
            for (raw, word) in raw_words.iter().zip(words.iter()) {
                let trace = derive_with_syllables(
                    word,
                    &program.rules,
                    &program.inventory,
                    &program.syllable_config,
                )
                .map_err(|source| CliError::Engine {
                    word: raw.clone(),
                    source,
                })?;
                rows.push(RunRow {
                    input: format_word(trace.initial(), common.spaced),
                    output: format_word(trace.final_word(), common.spaced),
                    rules_fired: trace
                        .fired_rule_ids()
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                });
            }
        }
    }

    Ok(format_run(stage, &rows, common.format))
}

fn trace_command<R: BufRead>(
    program: &Program,
    stage: Option<&str>,
    common: &CommonArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    let target = resolve_target(program, stage)?;
    let raw_words = load_words(common, stdin)?;
    let words = parse_words(&raw_words, program, common.spaced)?;

    let output = match target {
        ExecutionTarget::Stage(tree, stage_id) => {
            let mut rows = Vec::with_capacity(words.len());
            for (raw, word) in raw_words.iter().zip(words.iter()) {
                let trace = tree
                    .derive_stage(word, stage_id, &program.inventory)
                    .map_err(|source| CliError::Engine {
                        word: raw.clone(),
                        source,
                    })?;
                rows.push(StagedTraceRow {
                    input: format_word(trace.initial(), common.spaced),
                    output: format_word(trace.final_word(), common.spaced),
                    stages: build_stage_rows(trace.stages(), common.spaced),
                });
            }
            TraceOutput::Staged {
                target_stage: stage_id.to_owned(),
                rows,
            }
        }
        ExecutionTarget::Flat => {
            let mut rows = Vec::with_capacity(words.len());
            for (raw, word) in raw_words.iter().zip(words.iter()) {
                let trace = derive_with_syllables(
                    word,
                    &program.rules,
                    &program.inventory,
                    &program.syllable_config,
                )
                .map_err(|source| CliError::Engine {
                    word: raw.clone(),
                    source,
                })?;
                rows.push(FlatTraceRow {
                    input: format_word(trace.initial(), common.spaced),
                    output: format_word(trace.final_word(), common.spaced),
                    steps: build_step_rows(trace.steps(), common.spaced),
                });
            }
            TraceOutput::Flat(rows)
        }
    };

    Ok(format_trace(&output, common.format))
}

fn compare_command<R: BufRead>(
    program: &Program,
    requested_stages: Option<&[String]>,
    common: &CommonArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    let Some(tree) = program.dialect_tree.as_ref() else {
        return Err(CliError::CompareRequiresDialectTree);
    };
    let selected_stages = resolve_compare_stages(tree, requested_stages)?;

    let raw_words = load_words(common, stdin)?;
    let words = parse_words(&raw_words, program, common.spaced)?;
    let mut rows = Vec::with_capacity(words.len());

    let selected_refs: Vec<&str> = selected_stages.iter().map(String::as_str).collect();
    for (raw, word) in raw_words.iter().zip(words.iter()) {
        let tree_derivation = tree
            .derive_stages(word, None, &selected_refs, &program.inventory)
            .map_err(|source| CliError::Engine {
                word: raw.clone(),
                source,
            })?;
        let mut outcomes = Vec::with_capacity(selected_stages.len());
        for stage_id in &selected_stages {
            let outcome_word = tree_derivation
                .word_at(stage_id)
                .ok_or_else(|| CliError::UnknownStage(stage_id.clone()))?;
            outcomes.push(format_word(outcome_word, common.spaced));
        }
        rows.push(CompareRow {
            input: format_word(tree_derivation.initial(), common.spaced),
            outcomes,
        });
    }

    Ok(format_compare(&selected_stages, &rows, common.format))
}

fn align_command<R: BufRead>(
    program: &Program,
    forms: &[String],
    cognates_path: Option<&Path>,
    export: &ExportArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    let weights = DistanceWeights::default();
    let sets = load_cognate_sets(
        forms,
        cognates_path,
        &program.inventory,
        export.spaced,
        PositionalCommand::Align,
        None,
        stdin,
    )?;

    let alignments: Vec<_> = sets
        .iter()
        .map(|set| align_cognates(set, &weights))
        .collect();
    Ok(format_align(&alignments, export.format))
}

fn correspondences_command<R: BufRead>(
    program: &Program,
    cognates_path: &Path,
    min_freq: usize,
    no_identity: bool,
    export: &ExportArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    let (source_name, contents) = read_source(cognates_path, stdin)?;
    let sets = parse_cognates_tsv(
        &contents,
        &source_name,
        &program.inventory,
        export.spaced,
        None,
    )?;
    let weights = DistanceWeights::default();
    let alignments: Vec<_> = sets
        .iter()
        .map(|set| align_cognates(set, &weights))
        .collect();
    let table = extract_correspondences(
        &alignments,
        &CorrespondenceConfig {
            min_frequency: min_freq,
            include_identity: !no_identity,
        },
    )?;
    Ok(format_correspondences(&table, export.format))
}

fn verify_command<R: BufRead>(
    program: &Program,
    hypotheses_path: &Path,
    from_stage: Option<&str>,
    ignore_stress: bool,
    check: bool,
    export: &ExportArgs,
    stdin: &mut R,
) -> Result<(String, ExitCode), CliError> {
    let Some(tree) = program.dialect_tree.as_ref() else {
        return Err(CliError::VerifyRequiresDialectTree);
    };
    let resolved_from = from_stage.unwrap_or_else(|| tree.root_id());
    if tree.node(resolved_from).is_none() {
        return Err(CliError::UnknownStage(resolved_from.to_owned()));
    }

    let (source_name, contents) = read_source(hypotheses_path, stdin)?;
    let hypotheses = parse_hypotheses_tsv(
        &contents,
        &source_name,
        from_stage,
        tree,
        &program.inventory,
        export.spaced,
    )?;

    let config = VerifyConfig {
        ignore_stress,
        ..VerifyConfig::default()
    };
    let batch = verify_proto_batch(tree, &program.inventory, &hypotheses, &config)?;
    let rendered = format_verify(
        resolved_from,
        ignore_stress,
        &batch,
        export.spaced,
        export.format,
    );
    let code = if check && !batch.all_matched() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    };
    Ok((rendered, code))
}

#[allow(clippy::too_many_arguments)]
fn reconstruct_command<R: BufRead>(
    program: &Program,
    forms: &[String],
    cognates_path: Option<&Path>,
    from_stage: Option<&str>,
    top: usize,
    no_rules: bool,
    no_refine: bool,
    ignore_stress: bool,
    export: &ExportArgs,
    stdin: &mut R,
) -> Result<String, CliError> {
    if top == 0 {
        return Err(CliError::InvalidReconstructInput(
            "`--top` must be at least 1".to_owned(),
        ));
    }

    let guided_tree = if no_rules {
        None
    } else {
        program.dialect_tree.as_ref()
    };

    if guided_tree.is_none() {
        if from_stage.is_some() {
            return Err(CliError::ReconstructGuidedOnlyOption(
                "--from-stage".to_owned(),
            ));
        }
        if no_refine {
            return Err(CliError::ReconstructGuidedOnlyOption(
                "--no-refine".to_owned(),
            ));
        }
        if ignore_stress {
            return Err(CliError::ReconstructGuidedOnlyOption(
                "--ignore-stress".to_owned(),
            ));
        }
    }

    let resolved_from = if let Some(tree) = guided_tree {
        let stage_id = from_stage.unwrap_or_else(|| tree.root_id());
        if tree.node(stage_id).is_none() {
            return Err(CliError::UnknownStage(stage_id.to_owned()));
        }
        Some(stage_id)
    } else {
        None
    };

    let guided_validation = guided_tree.zip(resolved_from);
    let sets = load_cognate_sets(
        forms,
        cognates_path,
        &program.inventory,
        export.spaced,
        PositionalCommand::Reconstruct {
            require_labels: guided_tree.is_some(),
        },
        guided_validation,
        stdin,
    )?;

    let config = ReconstructConfig {
        max_results: top,
        refine: !no_refine,
        ignore_stress,
        ..ReconstructConfig::default()
    };

    if let Some(tree) = guided_tree {
        let batch = reconstruct_batch_guided(&sets, tree, &program.inventory, from_stage, &config)?;
        Ok(format_reconstruct(
            true,
            resolved_from,
            ignore_stress,
            &batch,
            export.spaced,
            export.format,
        ))
    } else {
        let batch = reconstruct_batch_parsimony(&sets, &program.inventory, &config)?;
        Ok(format_reconstruct(
            false,
            None,
            false,
            &batch,
            export.spaced,
            export.format,
        ))
    }
}

#[derive(Clone, Copy)]
enum PositionalCommand {
    Align,
    Reconstruct { require_labels: bool },
}

fn load_cognate_sets<R: BufRead>(
    forms: &[String],
    cognates_path: Option<&Path>,
    inventory: &Inventory,
    spaced: bool,
    mode: PositionalCommand,
    guided_stages: Option<(&DialectTree, &str)>,
    stdin: &mut R,
) -> Result<Vec<CognateSet>, CliError> {
    if !forms.is_empty() {
        return Ok(vec![parse_positional_forms(
            forms, inventory, spaced, mode,
        )?]);
    }
    let (source_name, contents) = match cognates_path {
        Some(path) => read_source(path, stdin)?,
        None => ("stdin".to_owned(), read_stdin_string(stdin)?),
    };
    parse_cognates_tsv(&contents, &source_name, inventory, spaced, guided_stages)
}

fn read_stdin_string<R: BufRead>(stdin: &mut R) -> Result<String, CliError> {
    let mut buf = String::new();
    stdin
        .read_to_string(&mut buf)
        .map_err(|err| CliError::io("stdin", err))?;
    Ok(buf)
}

fn read_source<R: BufRead>(path: &Path, stdin: &mut R) -> Result<(String, String), CliError> {
    if is_stdin_path(path) {
        return Ok(("stdin".to_owned(), read_stdin_string(stdin)?));
    }
    let label = path.display().to_string();
    let contents = fs::read_to_string(path).map_err(|err| CliError::io(label.clone(), err))?;
    Ok((label, contents))
}

fn unlabeled_variety_name(index: usize, total: usize) -> String {
    let width = total.to_string().len();
    format!("w{:0width$}", index + 1)
}

fn parse_positional_forms(
    forms: &[String],
    inventory: &Inventory,
    spaced: bool,
    mode: PositionalCommand,
) -> Result<CognateSet, CliError> {
    let invalid = |msg: String| match mode {
        PositionalCommand::Align => CliError::InvalidAlignInput(msg),
        PositionalCommand::Reconstruct { .. } => CliError::InvalidReconstructInput(msg),
    };

    if forms.len() < 2 {
        return Err(match mode {
            PositionalCommand::Align => CliError::InsufficientAlignForms,
            PositionalCommand::Reconstruct { .. } => CliError::InsufficientReconstructForms,
        });
    }

    let labeled = forms[0].contains('=');
    if let PositionalCommand::Reconstruct {
        require_labels: true,
    } = mode
        && !labeled
    {
        return Err(CliError::InvalidReconstructInput(
            "guided reconstruction requires labeled `STAGE=WORD` forms (or pass `--no-rules` for parsimony mode)".to_owned(),
        ));
    }

    let mut map = BTreeMap::new();
    for (idx, item) in forms.iter().enumerate() {
        if item.contains('=') != labeled {
            return Err(invalid(
                "cannot mix labeled (`VARIETY=WORD`) and unlabeled forms".to_owned(),
            ));
        }

        let (variety, raw_word) = if labeled {
            let Some((left, right)) = item.split_once('=') else {
                return Err(invalid(format!("expected `VARIETY=WORD`, found {item:?}")));
            };
            let var = left.trim();
            if var.is_empty() {
                return Err(invalid(format!(
                    "empty variety name before `=` in {item:?}"
                )));
            }
            (var.to_owned(), right.trim())
        } else {
            (unlabeled_variety_name(idx, forms.len()), item.trim())
        };

        if raw_word.is_empty() || raw_word == "-" {
            return Err(invalid(format!(
                "form for variety {variety:?} cannot be empty or \"-\""
            )));
        }

        let word = parse_word(raw_word, inventory, spaced)?;
        if map.insert(variety.clone(), word).is_some() {
            return Err(CliError::DuplicateVariety(variety));
        }
    }

    let id = match mode {
        PositionalCommand::Align => "alignment",
        PositionalCommand::Reconstruct { .. } => "reconstruction",
    };
    Ok(CognateSet::new(id, map)?)
}

struct TsvTable<'a> {
    header_line: usize,
    headers: Vec<&'a str>,
    rows: Vec<(usize, Vec<&'a str>)>,
}

fn parse_tsv_rows<'a>(input: &'a str, path: &str) -> Result<TsvTable<'a>, CliError> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    let mut header: Option<(usize, Vec<&'a str>)> = None;
    let mut rows = Vec::new();

    for (idx, raw_line) in input.lines().enumerate() {
        let line_num = idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let cells: Vec<&'a str> = raw_line.split('\t').map(str::trim).collect();
        if let Some((_, ref headers)) = header {
            if cells.len() != headers.len() {
                return Err(CliError::InvalidTable {
                    path: path.to_owned(),
                    line: line_num,
                    message: format!(
                        "expected {} columns to match header, found {}",
                        headers.len(),
                        cells.len()
                    ),
                });
            }
            rows.push((line_num, cells));
        } else {
            let mut seen = BTreeSet::new();
            for &col in &cells {
                if col.is_empty() {
                    return Err(CliError::InvalidTable {
                        path: path.to_owned(),
                        line: line_num,
                        message: "header contains an empty column name".to_owned(),
                    });
                }
                if !seen.insert(col) {
                    return Err(CliError::InvalidTable {
                        path: path.to_owned(),
                        line: line_num,
                        message: format!("duplicate column name {col:?} in header"),
                    });
                }
            }
            header = Some((line_num, cells));
        }
    }

    let Some((header_line, headers)) = header else {
        return Err(CliError::InvalidTable {
            path: path.to_owned(),
            line: 1,
            message: "missing TSV header row".to_owned(),
        });
    };

    if rows.is_empty() {
        return Err(CliError::InvalidTable {
            path: path.to_owned(),
            line: header_line,
            message: "TSV table contains no data rows".to_owned(),
        });
    }

    Ok(TsvTable {
        header_line,
        headers,
        rows,
    })
}

fn parse_cognates_tsv(
    input: &str,
    path: &str,
    inventory: &Inventory,
    spaced: bool,
    guided_stages: Option<(&DialectTree, &str)>,
) -> Result<Vec<CognateSet>, CliError> {
    let table = parse_tsv_rows(input, path)?;
    if table.headers.first().copied() != Some("id") || table.headers.len() < 3 {
        return Err(CliError::InvalidTable {
            path: path.to_owned(),
            line: table.header_line,
            message: "cognates header must start with `id` followed by at least 2 varieties"
                .to_owned(),
        });
    }

    let varieties = &table.headers[1..];
    if let Some((tree, resolved_from)) = guided_stages {
        for &stage_id in varieties {
            let Some(ancestry) = tree.ancestry(stage_id) else {
                return Err(CliError::InvalidTable {
                    path: path.to_owned(),
                    line: table.header_line,
                    message: format!("unknown stage {stage_id:?} in dialect tree"),
                });
            };
            if !ancestry.contains(&resolved_from) {
                return Err(CliError::InvalidTable {
                    path: path.to_owned(),
                    line: table.header_line,
                    message: format!("stage {stage_id:?} is not a descendant of {resolved_from:?}"),
                });
            }
        }
    }
    let mut seen_ids = BTreeSet::new();
    let mut sets = Vec::with_capacity(table.rows.len());
    for (line_num, cells) in table.rows {
        let id = cells[0];
        if id.is_empty() {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: "column \"id\" cannot be empty".to_owned(),
            });
        }
        if !seen_ids.insert(id) {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: format!("duplicate cognate id {id:?}"),
            });
        }

        let mut forms = BTreeMap::new();
        for (&variety, &raw_word) in varieties.iter().zip(cells[1..].iter()) {
            if raw_word.is_empty() || raw_word == "-" {
                return Err(CliError::InvalidTable {
                    path: path.to_owned(),
                    line: line_num,
                    message: format!(
                        "column {variety:?} cannot be empty or \"-\" (missing lexical forms are not allowed in cognate tables)"
                    ),
                });
            }
            let word =
                parse_word(raw_word, inventory, spaced).map_err(|err| CliError::InvalidTable {
                    path: path.to_owned(),
                    line: line_num,
                    message: format!("column {variety:?}: {err}"),
                })?;
            forms.insert(variety.to_owned(), word);
        }
        sets.push(
            CognateSet::new(id, forms).map_err(|err| CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: err.to_string(),
            })?,
        );
    }
    Ok(sets)
}

fn parse_hypotheses_tsv(
    input: &str,
    path: &str,
    from_stage: Option<&str>,
    tree: &DialectTree,
    inventory: &Inventory,
    spaced: bool,
) -> Result<Vec<ProtoHypothesis>, CliError> {
    let table = parse_tsv_rows(input, path)?;
    if table.headers.first().copied() != Some("id")
        || table.headers.get(1).copied() != Some("proto")
        || table.headers.len() < 3
    {
        return Err(CliError::InvalidTable {
            path: path.to_owned(),
            line: table.header_line,
            message:
                "hypotheses header must start with `id` and `proto` followed by at least 1 stage"
                    .to_owned(),
        });
    }

    let stages = &table.headers[2..];
    for &stage_id in stages {
        if tree.node(stage_id).is_none() {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: table.header_line,
                message: format!("unknown stage {stage_id:?} in dialect tree"),
            });
        }
    }

    let mut seen_ids = BTreeSet::new();
    let mut hypotheses = Vec::with_capacity(table.rows.len());
    for (line_num, cells) in table.rows {
        let id = cells[0];
        if id.is_empty() {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: "column \"id\" cannot be empty".to_owned(),
            });
        }
        if !seen_ids.insert(id) {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: format!("duplicate hypothesis id {id:?}"),
            });
        }

        let raw_proto = cells[1];
        if raw_proto.is_empty() || raw_proto == "-" {
            return Err(CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: "column \"proto\" cannot be empty or \"-\"".to_owned(),
            });
        }
        let proto =
            parse_word(raw_proto, inventory, spaced).map_err(|err| CliError::InvalidTable {
                path: path.to_owned(),
                line: line_num,
                message: format!("column \"proto\": {err}"),
            })?;

        let mut attested = BTreeMap::new();
        for (&stage_id, &raw_word) in stages.iter().zip(cells[2..].iter()) {
            if raw_word.is_empty() || raw_word == "-" {
                continue;
            }
            let word =
                parse_word(raw_word, inventory, spaced).map_err(|err| CliError::InvalidTable {
                    path: path.to_owned(),
                    line: line_num,
                    message: format!("column {stage_id:?}: {err}"),
                })?;
            attested.insert(stage_id.to_owned(), word);
        }
        hypotheses.push(
            ProtoHypothesis::new(id, proto, from_stage.map(str::to_owned), attested).map_err(
                |err| CliError::InvalidTable {
                    path: path.to_owned(),
                    line: line_num,
                    message: err.to_string(),
                },
            )?,
        );
    }
    Ok(hypotheses)
}

fn resolve_compare_stages(
    tree: &DialectTree,
    requested: Option<&[String]>,
) -> Result<Vec<String>, CliError> {
    let Some(requested) = requested else {
        return Ok(tree.leaves().into_iter().map(str::to_owned).collect());
    };
    if requested.is_empty() {
        return Err(CliError::UnknownStage(String::new()));
    }

    let mut seen = BTreeSet::new();
    let mut selected = Vec::with_capacity(requested.len());
    for stage_id in requested {
        if !seen.insert(stage_id.as_str()) {
            return Err(CliError::DuplicateStageSelection(stage_id.clone()));
        }
        if tree.node(stage_id).is_none() {
            return Err(CliError::UnknownStage(stage_id.clone()));
        }
        selected.push(stage_id.clone());
    }
    Ok(selected)
}

fn load_words<R: BufRead>(common: &CommonArgs, stdin: &mut R) -> Result<Vec<String>, CliError> {
    if !common.words.is_empty() {
        return Ok(common.words.clone());
    }
    let contents = if let Some(path) = &common.words_file {
        read_source(path, stdin)?.1
    } else {
        read_stdin_string(stdin)?
    };
    Ok(parse_word_lines(&contents))
}

fn parse_word_lines(input: &str) -> Vec<String> {
    let input = input.strip_prefix('\u{FEFF}').unwrap_or(input);
    input
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//") && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

fn parse_word(raw: &str, inventory: &Inventory, spaced: bool) -> Result<Word, CliError> {
    if spaced {
        Word::from_spaced(raw, inventory).map_err(|source| CliError::SpacedParse {
            word: raw.to_owned(),
            source,
        })
    } else {
        tokenize_word(raw, inventory).map_err(|source| CliError::Tokenize {
            word: raw.to_owned(),
            source,
        })
    }
}

fn parse_words(
    raw_words: &[String],
    program: &Program,
    spaced: bool,
) -> Result<Vec<Word>, CliError> {
    let mut parsed = Vec::with_capacity(raw_words.len());
    for raw in raw_words {
        parsed.push(parse_word(raw, &program.inventory, spaced)?);
    }
    Ok(parsed)
}

fn write_output<W: Write>(
    output_path: Option<&Path>,
    rendered: &str,
    stdout: &mut W,
) -> Result<(), CliError> {
    if let Some(path) = output_path {
        fs::write(path, rendered.as_bytes())
            .map_err(|err| CliError::io(path.display().to_string(), err))?;
    } else if let Err(err) = stdout.write_all(rendered.as_bytes())
        && err.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(CliError::io("stdout", err));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const FLAT_DSL: &str = r#"
segment a = [vowel, low, central]
segment i = [vowel, high, front]
segment u = [vowel, high, back, +rounded]
segment o = [vowel, mid-high, back, +rounded]
segment m = [nasal, bilabial, +voiced]
segment t = [stop, alveolar, -voiced]
segment d = [stop, alveolar, +voiced]
segment v = [fricative, labiodental, +voiced]

class V = { a, i, u, o }

rule R1 "Final -m deletion":
  m > ∅ / _ #

rule R3 "Intervocalic voicing":
  [-voiced, +stop] > [+voiced] / V _ V
"#;

    const TREE_DSL: &str = r#"
segment aː = [vowel, low, central, +long]
segment eː = [vowel, mid-high, front, +long]
segment r = [rhotic, alveolar, +voiced]
segment tʰ = [stop, alveolar, -voiced, +aspirated]
segment s = [fricative, alveolar, -voiced]

stage pie "Proto-Indo-European" {}

stage proto_greek "Proto-Greek" from pie {}

stage attic "Attic Greek" from proto_greek {
  rule a_raising:
    aː > eː

  rule alpha_purum:
    eː > aː / r _
}

stage ionic "Ionic Greek" from proto_greek {
  rule a_raising:
    aː > eː
}
"#;

    fn write_temp_file(name: &str, contents: &str) -> std::path::PathBuf {
        let mut path = std::env::temp_dir();
        path.push(format!("phonengine_unit_{}_{name}", std::process::id()));
        fs::write(&path, contents).expect("write temp DSL");
        path
    }

    #[test]
    fn parse_word_lines_strips_bom_and_skips_blank_and_comment_lines() {
        let words = parse_word_lines("\u{FEFF}\n  # heading\n  // comment\n  vitam  \n\n  fatam\n");
        assert_eq!(words, vec!["vitam", "fatam"]);

        let bom_comment = parse_word_lines("\u{FEFF}# leading comment\nvitam\n");
        assert_eq!(bom_comment, vec!["vitam"]);

        let bom_word = parse_word_lines("\u{FEFF}vitam\n");
        assert_eq!(bom_word, vec!["vitam"]);
    }

    #[test]
    fn execute_supports_stdin_rules_stdin_words_and_reports_io_paths() {
        let mut stdin = Cursor::new(FLAT_DSL.as_bytes());
        let mut stdout = Vec::new();
        let cli = Cli::try_parse_from(["phonengine", "run", "-", "vitam"]).expect("valid args");
        assert_eq!(
            execute(cli, &mut stdin, &mut stdout).expect("stdin rules with positional words"),
            ExitCode::SUCCESS
        );
        assert_eq!(String::from_utf8(stdout).expect("utf8"), "vitam -> vida\n");

        let rules_path = write_temp_file("stdin_words.phon", FLAT_DSL);
        let mut stdin_words = Cursor::new("\u{FEFF}// comment\nvitam\n\n".as_bytes());
        let mut stdout = Vec::new();
        let cli_compact =
            Cli::try_parse_from(["phonengine", "run", rules_path.to_str().expect("utf8 path")])
                .expect("valid args");
        assert_eq!(
            execute(cli_compact, &mut stdin_words, &mut stdout).expect("words from stdin"),
            ExitCode::SUCCESS
        );
        assert_eq!(String::from_utf8(stdout).expect("utf8"), "vitam -> vida\n");

        let mut empty_stdin = Cursor::new(b"");
        let mut stdout = Vec::new();
        let conflict_cli = Cli::try_parse_from(["phonengine", "run", "-"]).expect("valid args");
        let err = execute(conflict_cli, &mut empty_stdin, &mut stdout).expect_err("stdin conflict");
        assert!(matches!(err, CliError::StdinConflict));

        let missing_cli =
            Cli::try_parse_from(["phonengine", "run", "nonexistent_rules_file.phon", "vitam"])
                .expect("valid args");
        let missing_err =
            execute(missing_cli, &mut Cursor::new(b""), &mut Vec::new()).expect_err("missing file");
        assert!(matches!(
            missing_err,
            CliError::Io { ref path, .. } if path == "nonexistent_rules_file.phon"
        ));

        let _ = fs::remove_file(rules_path);
    }

    #[test]
    fn execute_validates_stage_constraints_and_empty_inventory() {
        let rules_only_path = write_temp_file("empty_inv.phon", "rule r1:\n  a > o\n");
        let mut stdin = Cursor::new(b"");
        let mut stdout = Vec::new();
        let cli = Cli::try_parse_from([
            "phonengine",
            "run",
            rules_only_path.to_str().expect("utf8 path"),
            "a",
        ])
        .expect("valid args");
        let err = execute(cli, &mut stdin, &mut stdout).expect_err("empty inventory");
        assert!(matches!(err, CliError::EmptyInventory));
        let _ = fs::remove_file(rules_only_path);

        let flat_path = write_temp_file("flat_stage_err.phon", FLAT_DSL);
        let mut stdout = Vec::new();
        let unexpected = Cli::try_parse_from([
            "phonengine",
            "run",
            flat_path.to_str().expect("utf8 path"),
            "--stage",
            "attic",
            "vitam",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(unexpected, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::UnexpectedStage(ref s)) if s == "attic"
        ));

        let compare_flat = Cli::try_parse_from([
            "phonengine",
            "compare",
            flat_path.to_str().expect("utf8 path"),
            "vitam",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(compare_flat, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::CompareRequiresDialectTree)
        ));
        let _ = fs::remove_file(flat_path);

        let tree_path = write_temp_file("tree_stage_err.phon", TREE_DSL);
        let missing_stage = Cli::try_parse_from([
            "phonengine",
            "trace",
            tree_path.to_str().expect("utf8 path"),
            "tʰaːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(missing_stage, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::MissingStage)
        ));

        let unknown_stage = Cli::try_parse_from([
            "phonengine",
            "run",
            tree_path.to_str().expect("utf8 path"),
            "--stage",
            "doric",
            "tʰaːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(unknown_stage, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::UnknownStage(ref s)) if s == "doric"
        ));

        let empty_stages_flag = Cli::try_parse_from([
            "phonengine",
            "compare",
            tree_path.to_str().expect("utf8 path"),
            "--stages",
            "",
            "tʰaːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(empty_stages_flag, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::UnknownStage(ref s)) if s.is_empty()
        ));

        let dup_stages = Cli::try_parse_from([
            "phonengine",
            "compare",
            tree_path.to_str().expect("utf8 path"),
            "--stages",
            "attic,attic",
            "tʰaːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(dup_stages, &mut Cursor::new(b""), &mut stdout),
            Err(CliError::DuplicateStageSelection(ref s)) if s == "attic"
        ));

        let valid_empty_words = Cli::try_parse_from([
            "phonengine",
            "compare",
            tree_path.to_str().expect("utf8 path"),
        ])
        .expect("valid args");
        assert_eq!(
            execute(valid_empty_words, &mut Cursor::new(b""), &mut stdout).expect("empty words ok"),
            ExitCode::SUCCESS
        );
        assert!(stdout.is_empty());

        let _ = fs::remove_file(tree_path);
    }

    #[test]
    fn execute_supports_align_correspondences_verify_and_check_exit_codes() {
        let tree_path = write_temp_file("comparative_tree.phon", TREE_DSL);
        let tree_arg = tree_path.to_str().expect("utf8 path");

        // Positional unlabeled align + error validations.
        let mut stdout = Vec::new();
        let align_unlabeled =
            Cli::try_parse_from(["phonengine", "align", tree_arg, "tʰaːs", "tʰeːs"])
                .expect("valid args");
        assert_eq!(
            execute(align_unlabeled, &mut Cursor::new(b""), &mut stdout).expect("align ok"),
            ExitCode::SUCCESS
        );
        let align_out = String::from_utf8(stdout).expect("utf8");
        assert!(align_out.contains("w1") && align_out.contains("w2"));

        let align_one =
            Cli::try_parse_from(["phonengine", "align", tree_arg, "tʰaːs"]).expect("valid args");
        assert!(matches!(
            execute(align_one, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::InsufficientAlignForms)
        ));

        let align_mixed =
            Cli::try_parse_from(["phonengine", "align", tree_arg, "attic=tʰeːs", "tʰaːs"])
                .expect("valid args");
        assert!(matches!(
            execute(align_mixed, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::InvalidAlignInput(_))
        ));

        let align_dup = Cli::try_parse_from([
            "phonengine",
            "align",
            tree_arg,
            "attic=tʰeːs",
            "attic=tʰaːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(align_dup, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::DuplicateVariety(ref v)) if v == "attic"
        ));

        // Correspondences from stdin TSV (with BOM and comments).
        let cog_tsv =
            "\u{FEFF}# Greek cognates\nid\tattic\tionic\none\ttʰeːs\ttʰeːs\ntwo\traːs\treːs\n";
        let mut stdout = Vec::new();
        let corr_cli = Cli::try_parse_from([
            "phonengine",
            "correspondences",
            tree_arg,
            "-",
            "--min-freq",
            "1",
            "--no-identity",
            "-f",
            "json",
        ])
        .expect("valid args");
        assert_eq!(
            execute(corr_cli, &mut Cursor::new(cog_tsv.as_bytes()), &mut stdout)
                .expect("correspondences ok"),
            ExitCode::SUCCESS
        );
        let corr_json = String::from_utf8(stdout).expect("utf8");
        assert!(corr_json.contains("\"attic\": \"aː\", \"ionic\": \"eː\""));

        // Verify: mismatch returns SUCCESS without `--check`, FAILURE with `--check`.
        let hyp_tsv = "id\tproto\tattic\tionic\nok\traːs\traːs\treːs\nbad\ttʰaːs\ttʰaːs\t-\n";
        let mut stdout = Vec::new();
        let verify_default =
            Cli::try_parse_from(["phonengine", "verify", tree_arg, "-"]).expect("valid args");
        assert_eq!(
            execute(
                verify_default,
                &mut Cursor::new(hyp_tsv.as_bytes()),
                &mut stdout
            )
            .expect("verify report ok"),
            ExitCode::SUCCESS
        );
        let verify_out = String::from_utf8(stdout).expect("utf8");
        assert!(verify_out.contains("[OK] ok: *raːs"));
        assert!(verify_out.contains("[MISMATCH] bad: *tʰaːs"));

        let mut stdout = Vec::new();
        let verify_check = Cli::try_parse_from(["phonengine", "verify", tree_arg, "-", "--check"])
            .expect("valid args");
        assert_eq!(
            execute(
                verify_check,
                &mut Cursor::new(hyp_tsv.as_bytes()),
                &mut stdout
            )
            .expect("verify check returns exit code"),
            ExitCode::FAILURE
        );
        assert!(
            String::from_utf8(stdout)
                .expect("utf8")
                .contains("Summary: 1/2")
        );

        // Verify on flat program returns VerifyRequiresDialectTree.
        let flat_path = write_temp_file("verify_flat.phon", FLAT_DSL);
        let verify_flat = Cli::try_parse_from([
            "phonengine",
            "verify",
            flat_path.to_str().expect("utf8 path"),
            "-",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(verify_flat, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::VerifyRequiresDialectTree)
        ));

        let _ = fs::remove_file(flat_path);
        let _ = fs::remove_file(tree_path);
    }

    #[test]
    fn comparative_cli_rejects_empty_forms_duplicate_ids_empty_tables_and_unknown_header_stages() {
        let tree_path = write_temp_file("comparative_strict.phon", TREE_DSL);
        let tree_arg = tree_path.to_str().expect("utf8 path");

        // Positional `align` rejects empty and `-` forms (labeled and unlabeled).
        for bad_args in [
            vec!["phonengine", "align", tree_arg, "attic=", "ionic=tʰeːs"],
            vec!["phonengine", "align", tree_arg, "attic=-", "ionic=tʰeːs"],
            vec!["phonengine", "align", tree_arg, "", "tʰeːs"],
            vec!["phonengine", "align", tree_arg, "--", "-", "tʰeːs"],
        ] {
            let cli = Cli::try_parse_from(bad_args.clone()).expect("valid clap args");
            let err =
                execute(cli, &mut Cursor::new(b""), &mut Vec::new()).expect_err("must reject");
            assert!(
                matches!(err, CliError::InvalidAlignInput(_)),
                "expected InvalidAlignInput for {bad_args:?}, got {err:?}"
            );
        }

        // Cognates TSV validation: header-only, empty cell, `-` cell, empty id, duplicate id,
        // and tokenization error with file/line/column context.
        let bad_cognates: &[(&str, usize, &str)] = &[
            ("id\tattic\tionic\n", 1, "no data rows"),
            ("id\tattic\tionic\none\t\ttʰeːs\n", 2, "column \"attic\""),
            ("id\tattic\tionic\none\t-\ttʰeːs\n", 2, "column \"attic\""),
            ("id\tattic\tionic\n\ttʰeːs\ttʰeːs\n", 2, "column \"id\""),
            (
                "id\tattic\tionic\none\ttʰeːs\ttʰeːs\none\traːs\treːs\n",
                3,
                "duplicate cognate id \"one\"",
            ),
            (
                "id\tattic\tionic\n# comment\none\ttʰeːs\txyz\n",
                3,
                "column \"ionic\": failed to tokenize",
            ),
        ];

        for &(tsv, expected_line, expected_substr) in bad_cognates {
            let cli =
                Cli::try_parse_from(["phonengine", "correspondences", tree_arg, "-"]).expect("cli");
            let err = execute(cli, &mut Cursor::new(tsv.as_bytes()), &mut Vec::new())
                .expect_err("must reject invalid cognates TSV");
            assert!(
                matches!(
                    err,
                    CliError::InvalidTable {
                        ref path,
                        line,
                        ref message
                    } if path == "stdin" && line == expected_line && message.contains(expected_substr)
                ),
                "unexpected error for {tsv:?}: {err:?}"
            );
        }

        // Hypotheses TSV validation: header-only (`--check`), unknown header stage even when
        // all cells are `-`, empty/dash `proto`, empty id, duplicate id, all-omitted row, and
        // tokenization error with line & column context.
        let bad_hypotheses: &[(&str, usize, &str)] = &[
            ("id\tproto\tattic\tionic\n", 1, "no data rows"),
            (
                "id\tproto\tattic\tattic_typo\none\traːs\traːs\t-\n",
                1,
                "unknown stage \"attic_typo\"",
            ),
            ("id\tproto\tattic\none\t\traːs\n", 2, "column \"proto\""),
            ("id\tproto\tattic\none\t-\traːs\n", 2, "column \"proto\""),
            ("id\tproto\tattic\n\traːs\traːs\n", 2, "column \"id\""),
            (
                "id\tproto\tattic\none\traːs\traːs\none\ttʰaːs\ttʰeːs\n",
                3,
                "duplicate hypothesis id \"one\"",
            ),
            (
                "id\tproto\tattic\tionic\none\traːs\t-\t\n",
                2,
                "at least one attested",
            ),
            (
                "id\tproto\tattic\none\txyz\traːs\n",
                2,
                "column \"proto\": failed to tokenize",
            ),
            (
                "id\tproto\tattic\none\traːs\txyz\n",
                2,
                "column \"attic\": failed to tokenize",
            ),
        ];

        for &(tsv, expected_line, expected_substr) in bad_hypotheses {
            let cli = Cli::try_parse_from(["phonengine", "verify", tree_arg, "-", "--check"])
                .expect("cli");
            let err = execute(cli, &mut Cursor::new(tsv.as_bytes()), &mut Vec::new())
                .expect_err("must reject invalid hypotheses TSV");
            assert!(
                matches!(
                    err,
                    CliError::InvalidTable {
                        ref path,
                        line,
                        ref message
                    } if path == "stdin" && line == expected_line && message.contains(expected_substr)
                ),
                "unexpected error for {tsv:?}: {err:?}"
            );
        }

        let _ = fs::remove_file(tree_path);
    }

    #[test]
    fn execute_supports_reconstruct_and_deferred_cli_improvements() {
        struct BrokenPipeWriter;
        impl Write for BrokenPipeWriter {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::new(io::ErrorKind::BrokenPipe, "broken pipe"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let tree_path = write_temp_file("reconstruct_tree.phon", TREE_DSL);
        let tree_arg = tree_path.to_str().expect("utf8 path");
        let flat_path = write_temp_file("reconstruct_flat.phon", FLAT_DSL);
        let flat_arg = flat_path.to_str().expect("utf8 path");

        // 1. Guided positional reconstruct on dialect tree.
        let mut stdout = Vec::new();
        let rec_guided = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--top",
            "2",
            "attic=raːs",
            "ionic=reːs",
        ])
        .expect("valid args");
        assert_eq!(
            execute(rec_guided, &mut Cursor::new(b""), &mut stdout).expect("guided ok"),
            ExitCode::SUCCESS
        );
        let guided_out = String::from_utf8(stdout).expect("utf8");
        assert!(guided_out.contains("reconstruction (mode: guided, from: pie"));
        assert!(guided_out.contains("1. *raːs (distance: 0, matched: 2/2"));

        // 2. Unlabeled positional forms rejected in guided mode, accepted with `--no-rules`.
        let rec_unlabeled_err =
            Cli::try_parse_from(["phonengine", "reconstruct", tree_arg, "raːs", "reːs"])
                .expect("valid args");
        assert!(matches!(
            execute(rec_unlabeled_err, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::InvalidReconstructInput(_))
        ));

        let mut stdout = Vec::new();
        let rec_parsimony = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--no-rules",
            "raːs",
            "reːs",
        ])
        .expect("valid args");
        assert_eq!(
            execute(rec_parsimony, &mut Cursor::new(b""), &mut stdout).expect("parsimony ok"),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(stdout)
                .expect("utf8")
                .contains("mode: parsimony")
        );

        // 3. Guided-only options (`--from-stage`, `--no-refine`, `--ignore-stress`) rejected with
        // `--no-rules` and on flat rules; `--top 0` rejected; guided TSV header validated.
        let from_no_rules = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--no-rules",
            "--from-stage",
            "proto_greek",
            "raːs",
            "reːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(from_no_rules, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::ReconstructGuidedOnlyOption(ref flag)) if flag == "--from-stage"
        ));

        let no_refine_with_no_rules = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--no-rules",
            "--no-refine",
            "raːs",
            "reːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(no_refine_with_no_rules, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::ReconstructGuidedOnlyOption(ref flag)) if flag == "--no-refine"
        ));

        let ignore_stress_flat = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            flat_arg,
            "--ignore-stress",
            "vita",
            "vida",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(ignore_stress_flat, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::ReconstructGuidedOnlyOption(ref flag)) if flag == "--ignore-stress"
        ));

        let from_flat = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            flat_arg,
            "--from-stage",
            "root",
            "vita",
            "vida",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(from_flat, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::ReconstructGuidedOnlyOption(ref flag)) if flag == "--from-stage"
        ));

        // Guided TSV header validates stage names and subtree membership with line numbers.
        let bad_guided_tsv =
            Cli::try_parse_from(["phonengine", "reconstruct", tree_arg, "--cognates", "-"])
                .expect("valid args");
        assert!(matches!(
            execute(
                bad_guided_tsv,
                &mut Cursor::new("id\tattic\tionic_typo\nw\traːs\treːs\n".as_bytes()),
                &mut Vec::new(),
            ),
            Err(CliError::InvalidTable {
                ref path,
                line: 1,
                ref message,
            }) if path == "stdin" && message.contains("unknown stage \"ionic_typo\"")
        ));

        let non_desc_tsv = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--from-stage",
            "attic",
            "--cognates",
            "-",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(
                non_desc_tsv,
                &mut Cursor::new("id\tattic\tionic\nw\traːs\treːs\n".as_bytes()),
                &mut Vec::new(),
            ),
            Err(CliError::InvalidTable {
                ref path,
                line: 1,
                ref message,
            }) if path == "stdin" && message.contains("not a descendant")
        ));

        let top_zero = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            tree_arg,
            "--top",
            "0",
            "attic=raːs",
            "ionic=reːs",
        ])
        .expect("valid args");
        assert!(matches!(
            execute(top_zero, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::InvalidReconstructInput(_))
        ));

        // 4. Zero-padded unlabeled variety IDs when >= 10 positional forms are passed to `align`.
        let mut ten_args = vec!["phonengine", "align", tree_arg];
        ten_args.extend(std::iter::repeat_n("tʰeːs", 10));
        let mut stdout = Vec::new();
        let align_ten = Cli::try_parse_from(ten_args).expect("valid args");
        assert_eq!(
            execute(align_ten, &mut Cursor::new(b""), &mut stdout).expect("align 10 ok"),
            ExitCode::SUCCESS
        );
        let align_ten_out = String::from_utf8(stdout).expect("utf8");
        let lines: Vec<&str> = align_ten_out.lines().collect();
        assert!(lines[1].starts_with("w01 "));
        assert!(lines[2].starts_with("w02 "));
        assert!(lines[10].starts_with("w10 "));

        // 5. `-w -` reads words from stdin and triggers StdinConflict if `<RULES>` is `-`.
        let mut stdout = Vec::new();
        let dash_words =
            Cli::try_parse_from(["phonengine", "run", flat_arg, "-w", "-"]).expect("valid args");
        assert_eq!(
            execute(dash_words, &mut Cursor::new(b"vitam\n"), &mut stdout).expect("-w - ok"),
            ExitCode::SUCCESS
        );
        assert_eq!(String::from_utf8(stdout).expect("utf8"), "vitam -> vida\n");

        let dash_conflict =
            Cli::try_parse_from(["phonengine", "run", "-", "-w", "-"]).expect("valid args");
        assert!(matches!(
            execute(dash_conflict, &mut Cursor::new(b""), &mut Vec::new()),
            Err(CliError::StdinConflict)
        ));

        // 6. `BrokenPipe` on stdout succeeds cleanly without error.
        let pipe_cli =
            Cli::try_parse_from(["phonengine", "run", flat_arg, "vitam"]).expect("valid args");
        assert_eq!(
            execute(pipe_cli, &mut Cursor::new(b""), &mut BrokenPipeWriter)
                .expect("BrokenPipe must return Ok"),
            ExitCode::SUCCESS
        );

        // 7. `compare --stages good` skips an unrequested broken sibling branch.
        let partial_dsl = r#"
segment a = [vowel, low, central]
segment e = [vowel, mid-high, front]
stage root {}
stage good from root {
  rule r1:
    a > e
}
stage broken from root {
  rule r_bad:
    a > [+long]
}
"#;
        let partial_path = write_temp_file("partial_compare.phon", partial_dsl);
        let mut stdout = Vec::new();
        let cmp_good = Cli::try_parse_from([
            "phonengine",
            "compare",
            partial_path.to_str().expect("utf8 path"),
            "--stages",
            "good",
            "a",
        ])
        .expect("valid args");
        assert_eq!(
            execute(cmp_good, &mut Cursor::new(b""), &mut stdout)
                .expect("partial compare should skip broken branch"),
            ExitCode::SUCCESS
        );
        assert!(
            String::from_utf8(stdout)
                .expect("utf8")
                .contains("a      e")
        );

        let _ = fs::remove_file(partial_path);
        let _ = fs::remove_file(flat_path);
        let _ = fs::remove_file(tree_path);
    }
}
