//! Command-line argument definitions using `clap` derive.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Supported output export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// Human-readable plain text.
    Text,
    /// GitHub-flavored Markdown tables and headings.
    Markdown,
    /// Deterministic RFC 8259 JSON.
    Json,
}

/// Top-level CLI parser for `phonengine`.
#[derive(Debug, Parser)]
#[command(
    name = "phonengine",
    version,
    about = "Deterministic phonological evolution and comparative reconstruction engine"
)]
pub struct Cli {
    /// Subcommand to execute.
    #[command(subcommand)]
    pub command: Command,
}

/// Shared options accepted by `run`, `trace`, and `compare`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct CommonArgs {
    /// Path to the DSL rules file (or '-' to read rules from stdin).
    pub rules: PathBuf,

    /// Input words to derive (mutually exclusive with --words).
    #[arg(conflicts_with = "words_file")]
    pub words: Vec<String>,

    /// Read one input word per line from a UTF-8 file (or '-' for stdin).
    #[arg(short = 'w', long = "words", value_name = "PATH")]
    pub words_file: Option<PathBuf>,

    /// Parse inputs and format outputs as space-separated segments.
    #[arg(long)]
    pub spaced: bool,

    /// Output format.
    #[arg(short = 'f', long = "format", value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    /// Write output to a UTF-8 file instead of stdout.
    #[arg(short = 'o', long = "output", value_name = "PATH")]
    pub output: Option<PathBuf>,
}

/// Shared word-parsing and export options for comparative subcommands (`align`,
/// `correspondences`, `verify`, `reconstruct`).
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct ExportArgs {
    /// Parse inputs and format outputs as space-separated segments.
    #[arg(long)]
    pub spaced: bool,

    /// Output format.
    #[arg(short = 'f', long = "format", value_enum, default_value_t = OutputFormat::Text)]
    pub format: OutputFormat,

    /// Write output to a UTF-8 file instead of stdout.
    #[arg(short = 'o', long = "output", value_name = "PATH")]
    pub output: Option<PathBuf>,
}

/// Available `phonengine` CLI subcommands.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum Command {
    /// Derive words to their final form.
    Run {
        /// Target dialect/stage identifier (required when rules define `stage` blocks).
        #[arg(short = 's', long = "stage", value_name = "STAGE_ID")]
        stage: Option<String>,

        /// Common rule, input, and export options.
        #[command(flatten)]
        common: CommonArgs,
    },

    /// Derive words and show every non-vacuous step in the trace.
    Trace {
        /// Target dialect/stage identifier (required when rules define `stage` blocks).
        #[arg(short = 's', long = "stage", value_name = "STAGE_ID")]
        stage: Option<String>,

        /// Common rule, input, and export options.
        #[command(flatten)]
        common: CommonArgs,
    },

    /// Compare word outcomes across stages of a dialect tree.
    Compare {
        /// Comma-separated or repeated stage IDs to compare (defaults to all leaves).
        #[arg(long = "stages", value_name = "STAGE_ID", value_delimiter = ',')]
        stages: Option<Vec<String>>,

        /// Common rule, input, and export options.
        #[command(flatten)]
        common: CommonArgs,
    },

    /// Align cognate forms using phonological feature distance.
    ///
    /// Pass 2+ positional forms (`WORD` or `VARIETY=WORD`, non-empty and not `-`) or a UTF-8 TSV
    /// cognates table via `--cognates` / stdin with header `id\t<var1>\t<var2>...`, at least one
    /// data row, unique non-empty IDs, and non-empty variety cells (blank and `#`/`//` lines are
    /// ignored).
    Align {
        /// Path to the DSL rules file declaring the segment inventory (or '-' for stdin).
        rules: PathBuf,

        /// Positional forms to align (`WORD` or `VARIETY=WORD`; mutually exclusive with --cognates).
        #[arg(conflicts_with = "cognates")]
        forms: Vec<String>,

        /// Path to a UTF-8 TSV table of cognate sets (`id\tvar1\tvar2...`, or '-' for stdin).
        #[arg(short = 'c', long = "cognates", value_name = "PATH")]
        cognates: Option<PathBuf>,

        /// Word-parsing and output export options.
        #[command(flatten)]
        export: ExportArgs,
    },

    /// Extract regular sound-correspondence tables from aligned cognate sets.
    ///
    /// Expects a UTF-8 TSV cognates table with header `id\t<var1>\t<var2>...`, at least one data
    /// row, unique non-empty IDs, and non-empty variety cells (not `-`; blank and `#`/`//` lines
    /// are ignored).
    Correspondences {
        /// Path to the DSL rules file declaring the segment inventory (or '-' for stdin).
        rules: PathBuf,

        /// Path to a UTF-8 TSV table of cognate sets (`id\tvar1\tvar2...`, or '-' for stdin).
        cognates: PathBuf,

        /// Minimum occurrence count required to classify a correspondence as regular.
        #[arg(long = "min-freq", value_name = "N", default_value_t = 2)]
        min_freq: usize,

        /// Exclude identity correspondences where all varieties share the same segment.
        #[arg(long = "no-identity")]
        no_identity: bool,

        /// Word-parsing and output export options.
        #[command(flatten)]
        export: ExportArgs,
    },

    /// Verify candidate proto-forms against a dialect tree.
    ///
    /// Expects a UTF-8 TSV hypotheses table with header `id\tproto\t<stage1>[\t<stage2>...]`,
    /// where every stage column exists in the dialect tree, with at least one data row, unique
    /// non-empty IDs, and non-empty `proto` forms. In attested stage columns, an empty cell or `-`
    /// omits that stage for that row (blank and `#`/`//` lines are ignored).
    Verify {
        /// Path to the DSL rules file defining a dialect tree (or '-' for stdin).
        rules: PathBuf,

        /// Path to a UTF-8 TSV table of proto-form hypotheses (`id\tproto\tstage1...`, or '-' for stdin).
        hypotheses: PathBuf,

        /// Optional ancestor stage ID to start verification from (defaults to tree root).
        #[arg(long = "from-stage", value_name = "STAGE_ID")]
        from_stage: Option<String>,

        /// Ignore prosodic stress when checking exact reflex matches.
        #[arg(long = "ignore-stress")]
        ignore_stress: bool,

        /// Exit with code 1 after writing the report if any hypothesis mismatches.
        #[arg(long)]
        check: bool,

        /// Word-parsing and output export options.
        #[command(flatten)]
        export: ExportArgs,
    },

    /// Reconstruct candidate proto-forms from cognate sets.
    ///
    /// When `<RULES>` defines a dialect tree and `--no-rules` is not set, runs guided
    /// reconstruction using exact integer Sankoff parsimony, beam search, `DialectTree`
    /// verification, and optional local refinement. Otherwise runs tree-agnostic feature-distance
    /// parsimony using the segment inventory.
    ///
    /// Pass 2+ positional forms (`STAGE=WORD` required in guided mode; `WORD` or `VARIETY=WORD` in
    /// parsimony mode) or a UTF-8 TSV cognates table via `--cognates` / stdin.
    Reconstruct {
        /// Path to the DSL rules file (or '-' for stdin).
        rules: PathBuf,

        /// Positional forms (`STAGE=WORD` in guided mode; `WORD` or `VARIETY=WORD` with `--no-rules`).
        #[arg(conflicts_with = "cognates")]
        forms: Vec<String>,

        /// Path to a UTF-8 TSV table of cognate sets (`id\tvar1\tvar2...`, or '-' for stdin).
        #[arg(short = 'c', long = "cognates", value_name = "PATH")]
        cognates: Option<PathBuf>,

        /// Ancestor stage ID to reconstruct in guided mode (defaults to tree root).
        #[arg(long = "from-stage", value_name = "STAGE_ID")]
        from_stage: Option<String>,

        /// Maximum number of ranked proto-form candidates returned per cognate set.
        #[arg(long = "top", value_name = "N", default_value_t = 5)]
        top: usize,

        /// Force tree-agnostic parsimony reconstruction using only the segment inventory.
        #[arg(long = "no-rules")]
        no_rules: bool,

        /// Disable bounded local refinement in guided reconstruction.
        #[arg(long = "no-refine")]
        no_refine: bool,

        /// Ignore prosodic stress mismatches during guided verification and ranking.
        #[arg(long = "ignore-stress")]
        ignore_stress: bool,

        /// Word-parsing and output export options.
        #[command(flatten)]
        export: ExportArgs,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_run_trace_and_compare_arguments() -> Result<(), clap::Error> {
        let run = Cli::try_parse_from([
            "phonengine",
            "run",
            "latin.phon",
            "--spaced",
            "-f",
            "json",
            "-o",
            "out.json",
            "v i t a m",
            "f a t a m",
        ])?;
        assert_eq!(
            run.command,
            Command::Run {
                stage: None,
                common: CommonArgs {
                    rules: PathBuf::from("latin.phon"),
                    words: vec!["v i t a m".to_owned(), "f a t a m".to_owned()],
                    words_file: None,
                    spaced: true,
                    format: OutputFormat::Json,
                    output: Some(PathBuf::from("out.json")),
                },
            }
        );

        let trace = Cli::try_parse_from([
            "phonengine",
            "trace",
            "-",
            "--stage",
            "attic",
            "-w",
            "words.txt",
            "--format",
            "markdown",
        ])?;
        assert_eq!(
            trace.command,
            Command::Trace {
                stage: Some("attic".to_owned()),
                common: CommonArgs {
                    rules: PathBuf::from("-"),
                    words: Vec::new(),
                    words_file: Some(PathBuf::from("words.txt")),
                    spaced: false,
                    format: OutputFormat::Markdown,
                    output: None,
                },
            }
        );

        let compare_default = Cli::try_parse_from(["phonengine", "compare", "greek.phon"])?;
        assert_eq!(
            compare_default.command,
            Command::Compare {
                stages: None,
                common: CommonArgs {
                    rules: PathBuf::from("greek.phon"),
                    words: Vec::new(),
                    words_file: None,
                    spaced: false,
                    format: OutputFormat::Text,
                    output: None,
                },
            }
        );

        let compare = Cli::try_parse_from([
            "phonengine",
            "compare",
            "greek.phon",
            "--stages",
            "attic,ionic",
            "--stages",
            "proto_greek",
            "tʰeːs",
        ])?;
        assert_eq!(
            compare.command,
            Command::Compare {
                stages: Some(vec![
                    "attic".to_owned(),
                    "ionic".to_owned(),
                    "proto_greek".to_owned(),
                ]),
                common: CommonArgs {
                    rules: PathBuf::from("greek.phon"),
                    words: vec!["tʰeːs".to_owned()],
                    words_file: None,
                    spaced: false,
                    format: OutputFormat::Text,
                    output: None,
                },
            }
        );

        let compare_empty_flag =
            Cli::try_parse_from(["phonengine", "compare", "greek.phon", "--stages", ""])?;
        assert_eq!(
            compare_empty_flag.command,
            Command::Compare {
                stages: Some(vec![String::new()]),
                common: CommonArgs {
                    rules: PathBuf::from("greek.phon"),
                    words: Vec::new(),
                    words_file: None,
                    spaced: false,
                    format: OutputFormat::Text,
                    output: None,
                },
            }
        );
        Ok(())
    }

    #[test]
    fn rejects_conflicting_words_and_words_file() {
        let conflict = Cli::try_parse_from([
            "phonengine",
            "run",
            "rules.phon",
            "--words",
            "words.txt",
            "vitam",
        ]);
        assert!(conflict.is_err());

        let unknown_flag = Cli::try_parse_from(["phonengine", "run", "rules.phon", "--bogus"]);
        assert!(unknown_flag.is_err());
    }

    #[test]
    fn parses_comparative_subcommands_and_rejects_align_conflicts() -> Result<(), clap::Error> {
        let align_pos = Cli::try_parse_from([
            "phonengine",
            "align",
            "romance.phon",
            "-f",
            "json",
            "italian=vˈita",
            "spanish=vˈida",
        ])?;
        assert_eq!(
            align_pos.command,
            Command::Align {
                rules: PathBuf::from("romance.phon"),
                forms: vec!["italian=vˈita".to_owned(), "spanish=vˈida".to_owned()],
                cognates: None,
                export: ExportArgs {
                    spaced: false,
                    format: OutputFormat::Json,
                    output: None,
                },
            }
        );

        let align_conflict = Cli::try_parse_from([
            "phonengine",
            "align",
            "romance.phon",
            "--cognates",
            "cog.tsv",
            "vˈita",
            "vˈida",
        ]);
        assert!(align_conflict.is_err());

        let corr = Cli::try_parse_from([
            "phonengine",
            "correspondences",
            "romance.phon",
            "cog.tsv",
            "--min-freq",
            "3",
            "--no-identity",
            "--spaced",
            "-f",
            "markdown",
        ])?;
        assert_eq!(
            corr.command,
            Command::Correspondences {
                rules: PathBuf::from("romance.phon"),
                cognates: PathBuf::from("cog.tsv"),
                min_freq: 3,
                no_identity: true,
                export: ExportArgs {
                    spaced: true,
                    format: OutputFormat::Markdown,
                    output: None,
                },
            }
        );

        let verify = Cli::try_parse_from([
            "phonengine",
            "verify",
            "greek.phon",
            "hyps.tsv",
            "--from-stage",
            "proto_greek",
            "--ignore-stress",
            "--check",
            "-o",
            "report.txt",
        ])?;
        assert_eq!(
            verify.command,
            Command::Verify {
                rules: PathBuf::from("greek.phon"),
                hypotheses: PathBuf::from("hyps.tsv"),
                from_stage: Some("proto_greek".to_owned()),
                ignore_stress: true,
                check: true,
                export: ExportArgs {
                    spaced: false,
                    format: OutputFormat::Text,
                    output: Some(PathBuf::from("report.txt")),
                },
            }
        );

        let reconstruct = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            "romance.phon",
            "--from-stage",
            "western_romance",
            "--top",
            "3",
            "--no-refine",
            "--ignore-stress",
            "-f",
            "json",
            "french=pjˈɛrə",
            "spanish=pjˈedra",
        ])?;
        assert_eq!(
            reconstruct.command,
            Command::Reconstruct {
                rules: PathBuf::from("romance.phon"),
                forms: vec!["french=pjˈɛrə".to_owned(), "spanish=pjˈedra".to_owned()],
                cognates: None,
                from_stage: Some("western_romance".to_owned()),
                top: 3,
                no_rules: false,
                no_refine: true,
                ignore_stress: true,
                export: ExportArgs {
                    spaced: false,
                    format: OutputFormat::Json,
                    output: None,
                },
            }
        );

        let reconstruct_conflict = Cli::try_parse_from([
            "phonengine",
            "reconstruct",
            "romance.phon",
            "--cognates",
            "cog.tsv",
            "french=vˈiə",
            "italian=vˈita",
        ]);
        assert!(reconstruct_conflict.is_err());
        Ok(())
    }
}
