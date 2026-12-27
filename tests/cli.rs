//! End-to-end integration tests for the `phonengine` CLI binary.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

const GOLDEN_MVP_TSV: &str = include_str!("fixtures/golden_mvp.tsv");

const MVP_DSL: &str = r#"
segment a = [vowel, low, central]
segment e = [vowel, mid-high, front]
segment i = [vowel, high, front]
segment o = [vowel, mid-high, back, +rounded]
segment u = [vowel, high, back, +rounded]

segment p = [stop, bilabial, -voiced]
segment b = [stop, bilabial, +voiced]
segment t = [stop, alveolar, -voiced]
segment d = [stop, alveolar, +voiced]
segment k = [stop, velar, -voiced]
segment g = [stop, velar, +voiced]

segment f = [fricative, labiodental, -voiced]
segment v = [fricative, labiodental, +voiced]
segment s = [fricative, alveolar, -voiced]
segment h = [fricative, glottal, -voiced]

segment m = [nasal, bilabial, +voiced]
segment n = [nasal, alveolar, +voiced]
segment l = [lateral, alveolar, +voiced]
segment r = [rhotic, alveolar, +voiced]

class V = { a, e, i, o, u }

rule R1 "Final -m deletion":
  m > ∅ / _ #

rule R2 "Final -u lowering":
  u > o / _ #

rule R3 "Intervocalic stop voicing":
  [-voiced, +stop] > [+voiced] / V _ V

rule R4 "Initial f- aspiration":
  f > h / # _ V
"#;

const HELLENIC_DSL: &str = r#"
segment pʰ = [stop, bilabial, -voiced, +aspirated]
segment p = [stop, bilabial, -voiced]
segment tʰ = [stop, alveolar, -voiced, +aspirated]
segment t = [stop, alveolar, -voiced]
segment s = [fricative, alveolar, -voiced]
segment h = [fricative, glottal, -voiced]
segment r = [rhotic, alveolar, +voiced]
segment aː = [vowel, low, central, +long]
segment eː = [vowel, mid-high, front, +long]
segment i = [vowel, high, front]

class V = { aː, eː, i }

stage pie "Proto-Indo-European" {}

stage proto_greek "Proto-Greek" from pie {
  rule grassmann (left-to-right):
    [+stop, +aspirated] > [-aspirated] / _ [-aspirated]* [+aspirated]

  rule s_debuccalization:
    s > h / # _ V
}

stage attic "Attic Greek" from proto_greek {
  rule a_raising:
    aː > eː

  rule alpha_purum "Attic alpha purum":
    eː > aː / r _
}

stage ionic "Ionic Greek" from proto_greek {
  rule a_raising:
    aː > eː
}
"#;

static NEXT_TEMP_ID: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let id = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "phonengine_cli_test_{}_{}_{}",
            std::process::id(),
            id,
            label
        ));
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }

    fn write_file(&self, name: &str, contents: &str) -> PathBuf {
        let file_path = self.path.join(name);
        fs::write(&file_path, contents).expect("write temp file");
        file_path
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn run_cli(args: &[&str], stdin_data: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_phonengine"));
    cmd.args(args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if stdin_data.is_some() {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }

    let mut child = cmd.spawn().expect("spawn phonengine binary");
    if let Some(input) = stdin_data
        && let Some(mut stdin) = child.stdin.take()
        && let Err(err) = stdin.write_all(input.as_bytes())
    {
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::BrokenPipe,
            "write stdin failed unexpectedly: {err}"
        );
    }
    child.wait_with_output().expect("wait for phonengine")
}

fn stdout_str(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("stdout utf8")
}

fn stderr_str(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).expect("stderr utf8")
}

#[test]
fn run_command_matches_golden_mvp_in_compact_and_spaced_modes() {
    let dir = TempDir::new("golden_run");
    let rules_path = dir.write_file("mvp.phon", MVP_DSL);
    let rules = rules_path.to_str().expect("utf8 path");

    let mut spaced_lines = String::from("# golden inputs\n\n");
    let mut compact_args = Vec::new();
    let mut expected_spaced = Vec::new();
    let mut expected_compact = Vec::new();

    for raw_line in GOLDEN_MVP_TSV.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = raw_line.split('\t').collect();
        assert_eq!(cols.len(), 4);
        spaced_lines.push_str(cols[0]);
        spaced_lines.push('\n');
        compact_args.push(cols[0].replace(' ', ""));
        expected_spaced.push(format!("{} -> {}", cols[0], cols[1]));
        expected_compact.push(format!(
            "{} -> {}",
            cols[0].replace(' ', ""),
            cols[1].replace(' ', "")
        ));
    }

    let words_path = dir.write_file("words_spaced.txt", &spaced_lines);
    let spaced_out = run_cli(
        &[
            "run",
            rules,
            "--spaced",
            "--words",
            words_path.to_str().expect("utf8 path"),
        ],
        None,
    );
    assert!(
        spaced_out.status.success(),
        "stderr: {}",
        stderr_str(&spaced_out)
    );
    assert_eq!(
        stdout_str(&spaced_out),
        format!("{}\n", expected_spaced.join("\n"))
    );

    let mut args = vec!["run", rules];
    for word in &compact_args {
        args.push(word);
    }
    let compact_out = run_cli(&args, None);
    assert!(
        compact_out.status.success(),
        "stderr: {}",
        stderr_str(&compact_out)
    );
    assert_eq!(
        stdout_str(&compact_out),
        format!("{}\n", expected_compact.join("\n"))
    );
}

#[test]
fn run_supports_stdin_rules_stdin_words_markdown_json_and_output_file() {
    let dir = TempDir::new("io_formats");
    let rules_path = dir.write_file("mvp.phon", MVP_DSL);
    let rules = rules_path.to_str().expect("utf8 path");
    let out_file = dir.path().join("result.json");

    // Rules from stdin (`-`) with positional words and Markdown format.
    let md_out = run_cli(
        &["run", "-", "-f", "markdown", "vitam", "fatam"],
        Some(MVP_DSL),
    );
    assert!(md_out.status.success(), "stderr: {}", stderr_str(&md_out));
    assert_eq!(
        stdout_str(&md_out),
        "| Input | Output |\n| --- | --- |\n| vitam | vida |\n| fatam | hada |\n"
    );

    // Words from stdin (`//` and `#` comments ignored) written to `-o <PATH>` as JSON.
    let json_cmd = run_cli(
        &[
            "run",
            rules,
            "-f",
            "json",
            "-o",
            out_file.to_str().expect("utf8 path"),
        ],
        Some("// Latin accusatives\n\n# ignored comment\nvitam\n"),
    );
    assert!(
        json_cmd.status.success(),
        "stderr: {}",
        stderr_str(&json_cmd)
    );
    assert_eq!(stdout_str(&json_cmd), "");
    let written = fs::read_to_string(&out_file).expect("read -o output");
    assert_eq!(
        written,
        concat!(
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
        )
    );
}

#[test]
fn trace_formats_flat_and_staged_derivations() {
    let dir = TempDir::new("trace");
    let flat_path = dir.write_file("mvp.phon", MVP_DSL);
    let tree_path = dir.write_file("greek.phon", HELLENIC_DSL);

    let flat_text = run_cli(
        &[
            "trace",
            flat_path.to_str().expect("utf8 path"),
            "vitam",
            "lala",
        ],
        None,
    );
    assert!(
        flat_text.status.success(),
        "stderr: {}",
        stderr_str(&flat_text)
    );
    assert_eq!(
        stdout_str(&flat_text),
        concat!(
            "vitam -> vida\n",
            "  [R1] Final -m deletion: vitam -> vita\n",
            "  [R3] Intervocalic stop voicing: vita -> vida\n",
            "\n",
            "lala -> lala\n",
            "  (no changes)\n",
        )
    );

    let staged_json = run_cli(
        &[
            "trace",
            tree_path.to_str().expect("utf8 path"),
            "--stage",
            "attic",
            "-f",
            "json",
            "pʰˈaːtʰi",
        ],
        None,
    );
    assert!(
        staged_json.status.success(),
        "stderr: {}",
        stderr_str(&staged_json)
    );
    assert_eq!(
        stdout_str(&staged_json),
        concat!(
            "{\n",
            "  \"command\": \"trace\",\n",
            "  \"stage\": \"attic\",\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"input\": \"pʰˈaːtʰi\",\n",
            "      \"output\": \"pˈeːtʰi\",\n",
            "      \"stages\": [\n",
            "        {\n",
            "          \"stage_id\": \"pie\",\n",
            "          \"stage_name\": \"Proto-Indo-European\",\n",
            "          \"input\": \"pʰˈaːtʰi\",\n",
            "          \"output\": \"pʰˈaːtʰi\",\n",
            "          \"steps\": []\n",
            "        },\n",
            "        {\n",
            "          \"stage_id\": \"proto_greek\",\n",
            "          \"stage_name\": \"Proto-Greek\",\n",
            "          \"input\": \"pʰˈaːtʰi\",\n",
            "          \"output\": \"pˈaːtʰi\",\n",
            "          \"steps\": [\n",
            "            {\n",
            "              \"rule_id\": \"grassmann\",\n",
            "              \"rule_name\": \"grassmann\",\n",
            "              \"before\": \"pʰˈaːtʰi\",\n",
            "              \"after\": \"pˈaːtʰi\"\n",
            "            }\n",
            "          ]\n",
            "        },\n",
            "        {\n",
            "          \"stage_id\": \"attic\",\n",
            "          \"stage_name\": \"Attic Greek\",\n",
            "          \"input\": \"pˈaːtʰi\",\n",
            "          \"output\": \"pˈeːtʰi\",\n",
            "          \"steps\": [\n",
            "            {\n",
            "              \"rule_id\": \"a_raising\",\n",
            "              \"rule_name\": \"a_raising\",\n",
            "              \"before\": \"pˈaːtʰi\",\n",
            "              \"after\": \"pˈeːtʰi\"\n",
            "            }\n",
            "          ]\n",
            "        }\n",
            "      ]\n",
            "    }\n",
            "  ]\n",
            "}\n",
        )
    );
}

#[test]
fn compare_formats_default_leaves_and_custom_stages() {
    let dir = TempDir::new("compare");
    let tree_path = dir.write_file("greek.phon", HELLENIC_DSL);
    let tree = tree_path.to_str().expect("utf8 path");

    let leaves_text = run_cli(&["compare", tree, "srˈaːtʰi", "pʰˈaːtʰi"], None);
    assert!(
        leaves_text.status.success(),
        "stderr: {}",
        stderr_str(&leaves_text)
    );
    assert_eq!(
        stdout_str(&leaves_text),
        concat!(
            "Input     attic     ionic\n",
            "--------  --------  --------\n",
            "srˈaːtʰi  srˈaːtʰi  srˈeːtʰi\n",
            "pʰˈaːtʰi  pˈeːtʰi   pˈeːtʰi\n",
        )
    );

    let custom_md = run_cli(
        &[
            "compare",
            tree,
            "--stages",
            "ionic,proto_greek",
            "-f",
            "markdown",
            "srˈaːtʰi",
        ],
        None,
    );
    assert!(
        custom_md.status.success(),
        "stderr: {}",
        stderr_str(&custom_md)
    );
    assert_eq!(
        stdout_str(&custom_md),
        concat!(
            "| Input | ionic | proto_greek |\n",
            "| --- | --- | --- |\n",
            "| srˈaːtʰi | srˈeːtʰi | srˈaːtʰi |\n",
        )
    );

    let custom_json = run_cli(
        &[
            "compare",
            tree,
            "--stages",
            "ionic,attic",
            "-f",
            "json",
            "srˈaːtʰi",
        ],
        None,
    );
    assert!(
        custom_json.status.success(),
        "stderr: {}",
        stderr_str(&custom_json)
    );
    assert_eq!(
        stdout_str(&custom_json),
        concat!(
            "{\n",
            "  \"command\": \"compare\",\n",
            "  \"stages\": [\"ionic\", \"attic\"],\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"input\": \"srˈaːtʰi\",\n",
            "      \"outcomes\": {\n",
            "        \"ionic\": \"srˈeːtʰi\",\n",
            "        \"attic\": \"srˈaːtʰi\"\n",
            "      }\n",
            "    }\n",
            "  ]\n",
            "}\n",
        )
    );
}

#[test]
fn cli_reports_expected_exit_codes_for_clap_and_runtime_errors() {
    let dir = TempDir::new("errors");
    let flat_path = dir.write_file("mvp.phon", MVP_DSL);
    let tree_path = dir.write_file("greek.phon", HELLENIC_DSL);
    let empty_inv_path = dir.write_file("empty_inv.phon", "rule r1:\n  a > o\n");
    let bad_dsl_path = dir.write_file("bad.phon", "segment a = []\n");
    let words_path = dir.write_file("words.txt", "vitam\n");

    let flat = flat_path.to_str().expect("utf8 path");
    let tree = tree_path.to_str().expect("utf8 path");
    let empty_inv = empty_inv_path.to_str().expect("utf8 path");
    let bad_dsl = bad_dsl_path.to_str().expect("utf8 path");
    let words = words_path.to_str().expect("utf8 path");

    // Clap argument errors -> exit code 2
    let conflict = run_cli(&["run", flat, "--words", words, "vitam"], None);
    assert_eq!(conflict.status.code(), Some(2));

    let unknown_flag = run_cli(&["run", flat, "--no-such-flag"], None);
    assert_eq!(unknown_flag.status.code(), Some(2));

    // Runtime errors -> exit code 1 + "error: ..." on stderr
    let missing_rules = dir.path().join("does_not_exist.phon");
    let missing_words = dir.path().join("missing_words.txt");
    let unwritable_out = dir.path().join("no_such_dir").join("out.txt");
    let unmapped_dsl_path = dir.write_file(
        "unmapped.phon",
        "segment f = [fricative, labiodental, -voiced]\nrule r1:\n  f > [+voiced]\n",
    );
    let missing_rules_s = missing_rules.to_str().expect("utf8 path");
    let missing_words_s = missing_words.to_str().expect("utf8 path");
    let unwritable_out_s = unwritable_out.to_str().expect("utf8 path");
    let unmapped_dsl_s = unmapped_dsl_path.to_str().expect("utf8 path");

    let cases: &[(&[&str], Option<&str>, &str)] = &[
        (&["run", empty_inv, "a"], None, "segment"),
        (&["run", bad_dsl, "a"], None, "DSL error"),
        (&["run", tree, "pʰˈaːtʰi"], None, "--stage"),
        (&["run", flat, "--stage", "attic", "vitam"], None, "--stage"),
        (
            &["run", tree, "--stage", "doric", "pʰˈaːtʰi"],
            None,
            "unknown stage",
        ),
        (&["compare", flat, "vitam"], None, "stage"),
        (
            &["compare", tree, "--stages", "attic,attic", "pʰˈaːtʰi"],
            None,
            "more than once",
        ),
        (
            &["compare", tree, "--stages", "doric", "pʰˈaːtʰi"],
            None,
            "unknown stage",
        ),
        (
            &["compare", tree, "--stages", "", "pʰˈaːtʰi"],
            None,
            "unknown stage",
        ),
        (&["run", "-"], Some(MVP_DSL), "stdin"),
        (&["run", flat, "xyz"], None, "tokenize"),
        (&["run", flat, "--spaced", "v x"], None, "spaced"),
        (&["run", unmapped_dsl_s, "f"], None, "derivation failed"),
        (
            &["run", missing_rules_s, "vitam"],
            None,
            "does_not_exist.phon",
        ),
        (
            &["run", flat, "--words", missing_words_s],
            None,
            "missing_words.txt",
        ),
        (
            &["run", flat, "-o", unwritable_out_s, "vitam"],
            None,
            "no_such_dir",
        ),
    ];

    for (args, stdin_data, expected_substr) in cases {
        let out = run_cli(args, *stdin_data);
        assert_eq!(
            out.status.code(),
            Some(1),
            "expected exit code 1 for {args:?}, stderr: {}",
            stderr_str(&out)
        );
        let err = stderr_str(&out);
        assert!(
            err.starts_with("error: ") && err.contains(expected_substr),
            "unexpected stderr for {args:?}: {err}"
        );
    }
}

#[test]
fn run_and_trace_support_staged_text_markdown_json_and_spaced_modes() {
    let dir = TempDir::new("staged_modes");
    let tree_path = dir.write_file("greek.phon", HELLENIC_DSL);
    let tree = tree_path.to_str().expect("utf8 path");

    // `run --stage attic` across text, markdown, and json.
    let run_text = run_cli(&["run", tree, "--stage", "attic", "pʰˈaːtʰi"], None);
    assert!(
        run_text.status.success(),
        "stderr: {}",
        stderr_str(&run_text)
    );
    assert_eq!(stdout_str(&run_text), "pʰˈaːtʰi -> pˈeːtʰi\n");

    let run_md = run_cli(
        &[
            "run",
            tree,
            "--stage",
            "attic",
            "-f",
            "markdown",
            "pʰˈaːtʰi",
        ],
        None,
    );
    assert!(run_md.status.success(), "stderr: {}", stderr_str(&run_md));
    assert_eq!(
        stdout_str(&run_md),
        "| Input | Output |\n| --- | --- |\n| pʰˈaːtʰi | pˈeːtʰi |\n"
    );

    let run_json = run_cli(
        &["run", tree, "--stage", "attic", "-f", "json", "pʰˈaːtʰi"],
        None,
    );
    assert!(
        run_json.status.success(),
        "stderr: {}",
        stderr_str(&run_json)
    );
    assert_eq!(
        stdout_str(&run_json),
        concat!(
            "{\n",
            "  \"command\": \"run\",\n",
            "  \"stage\": \"attic\",\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"input\": \"pʰˈaːtʰi\",\n",
            "      \"output\": \"pˈeːtʰi\",\n",
            "      \"rules_fired\": [\"grassmann\", \"a_raising\"]\n",
            "    }\n",
            "  ]\n",
            "}\n",
        )
    );

    // `trace --stage attic` in text and markdown (including `--spaced`).
    let trace_text = run_cli(
        &["trace", tree, "--stage", "attic", "--spaced", "pʰ ˈaː tʰ i"],
        None,
    );
    assert!(
        trace_text.status.success(),
        "stderr: {}",
        stderr_str(&trace_text)
    );
    assert_eq!(
        stdout_str(&trace_text),
        concat!(
            "pʰ ˈaː tʰ i -> p ˈeː tʰ i (stage: attic)\n",
            "  stage pie (Proto-Indo-European): pʰ ˈaː tʰ i -> pʰ ˈaː tʰ i\n",
            "    (no changes)\n",
            "  stage proto_greek (Proto-Greek): pʰ ˈaː tʰ i -> p ˈaː tʰ i\n",
            "    [grassmann] grassmann: pʰ ˈaː tʰ i -> p ˈaː tʰ i\n",
            "  stage attic (Attic Greek): p ˈaː tʰ i -> p ˈeː tʰ i\n",
            "    [a_raising] a_raising: p ˈaː tʰ i -> p ˈeː tʰ i\n",
        )
    );

    let trace_md = run_cli(
        &[
            "trace",
            tree,
            "--stage",
            "attic",
            "-f",
            "markdown",
            "pʰˈaːtʰi",
        ],
        None,
    );
    assert!(
        trace_md.status.success(),
        "stderr: {}",
        stderr_str(&trace_md)
    );
    assert_eq!(
        stdout_str(&trace_md),
        concat!(
            "## pʰˈaːtʰi -> pˈeːtʰi (stage: attic)\n\n",
            "### pie — Proto-Indo-European (pʰˈaːtʰi -> pʰˈaːtʰi)\n\n",
            "_No changes._\n\n",
            "### proto_greek — Proto-Greek (pʰˈaːtʰi -> pˈaːtʰi)\n\n",
            "| Rule ID | Rule | Before | After |\n",
            "| --- | --- | --- | --- |\n",
            "| grassmann | grassmann | pʰˈaːtʰi | pˈaːtʰi |\n\n",
            "### attic — Attic Greek (pˈaːtʰi -> pˈeːtʰi)\n\n",
            "| Rule ID | Rule | Before | After |\n",
            "| --- | --- | --- | --- |\n",
            "| a_raising | a_raising | pˈaːtʰi | pˈeːtʰi |\n",
        )
    );

    // `compare --spaced` and repeated `--stages`.
    let compare_spaced = run_cli(
        &[
            "compare",
            tree,
            "--spaced",
            "--stages",
            "ionic",
            "--stages",
            "attic",
            "s r ˈaː tʰ i",
        ],
        None,
    );
    assert!(
        compare_spaced.status.success(),
        "stderr: {}",
        stderr_str(&compare_spaced)
    );
    assert_eq!(
        stdout_str(&compare_spaced),
        concat!(
            "Input         ionic         attic\n",
            "------------  ------------  ------------\n",
            "s r ˈaː tʰ i  s r ˈeː tʰ i  s r ˈaː tʰ i\n",
        )
    );
}

#[test]
fn cli_handles_bom_zero_words_empty_deletion_and_special_escaping() {
    let dir = TempDir::new("edge_cases");

    // 1. UTF-8 BOM in `--words` (before comment and before word) and `stdin`.
    let mvp_path = dir.write_file("mvp.phon", MVP_DSL);
    let mvp = mvp_path.to_str().expect("utf8 path");
    let bom_words = dir.write_file("bom_words.txt", "\u{FEFF}# comment\nvitam\n");
    let bom_words_err = dir.write_file("bom_first.txt", "\u{FEFF}vitam\n");

    let bom_comment_out = run_cli(
        &[
            "run",
            mvp,
            "--words",
            bom_words.to_str().expect("utf8 path"),
        ],
        None,
    );
    assert!(
        bom_comment_out.status.success(),
        "stderr: {}",
        stderr_str(&bom_comment_out)
    );
    assert_eq!(stdout_str(&bom_comment_out), "vitam -> vida\n");

    let bom_first_out = run_cli(
        &[
            "run",
            mvp,
            "--words",
            bom_words_err.to_str().expect("utf8 path"),
        ],
        None,
    );
    assert!(
        bom_first_out.status.success(),
        "stderr: {}",
        stderr_str(&bom_first_out)
    );
    assert_eq!(stdout_str(&bom_first_out), "vitam -> vida\n");

    let bom_stdin_out = run_cli(&["run", mvp], Some("\u{FEFF}// header\nvitam\n"));
    assert!(
        bom_stdin_out.status.success(),
        "stderr: {}",
        stderr_str(&bom_stdin_out)
    );
    assert_eq!(stdout_str(&bom_stdin_out), "vitam -> vida\n");

    // 2. Total deletion to empty word `""` across `run`, `trace`, and `compare`.
    let del_tree_dsl = r#"
segment m = [nasal, bilabial, +voiced]
stage root {}
stage keep from root {}
stage drop from root {
  rule del_m:
    m > ∅ / _ #
}
"#;
    let del_tree_path = dir.write_file("del_tree.phon", del_tree_dsl);
    let del_tree = del_tree_path.to_str().expect("utf8 path");

    let del_run = run_cli(&["run", mvp, "m"], None);
    assert_eq!(stdout_str(&del_run), "m -> \n");

    let del_trace = run_cli(&["trace", mvp, "m"], None);
    assert_eq!(
        stdout_str(&del_trace),
        "m -> \n  [R1] Final -m deletion: m -> \n"
    );

    let del_compare_text = run_cli(&["compare", del_tree, "m"], None);
    assert!(
        del_compare_text.status.success(),
        "stderr: {}",
        stderr_str(&del_compare_text)
    );
    let compare_str = stdout_str(&del_compare_text);
    assert_eq!(
        compare_str,
        "Input  drop  keep\n-----  ----  ----\nm            m\n"
    );
    for line in compare_str.lines() {
        assert!(!line.ends_with(' '), "trailing space in {line:?}");
    }

    let del_compare_last_empty =
        run_cli(&["compare", del_tree, "--stages", "keep,drop", "m"], None);
    assert_eq!(
        stdout_str(&del_compare_last_empty),
        "Input  keep  drop\n-----  ----  ----\nm      m\n"
    );

    // 3. Zero input words -> exit code 0 across all commands and formats.
    let tree_path = dir.write_file("greek.phon", HELLENIC_DSL);
    let tree = tree_path.to_str().expect("utf8 path");
    for (args, expected_stdout) in [
        (&["run", mvp][..], ""),
        (
            &["run", mvp, "-f", "markdown"][..],
            "| Input | Output |\n| --- | --- |\n",
        ),
        (
            &["run", mvp, "-f", "json"][..],
            "{\n  \"command\": \"run\",\n  \"stage\": null,\n  \"results\": []\n}\n",
        ),
        (&["trace", mvp][..], ""),
        (&["trace", mvp, "-f", "markdown"][..], ""),
        (
            &["trace", mvp, "-f", "json"][..],
            "{\n  \"command\": \"trace\",\n  \"stage\": null,\n  \"results\": []\n}\n",
        ),
        (&["compare", tree][..], ""),
        (
            &["compare", tree, "-f", "markdown"][..],
            "| Input | attic | ionic |\n| --- | --- | --- |\n",
        ),
        (
            &["compare", tree, "-f", "json"][..],
            "{\n  \"command\": \"compare\",\n  \"stages\": [\"attic\", \"ionic\"],\n  \"results\": []\n}\n",
        ),
    ] {
        let out = run_cli(args, Some(""));
        assert!(out.status.success(), "args {args:?}: {}", stderr_str(&out));
        assert_eq!(stdout_str(&out), expected_stdout, "args {args:?}");
    }

    // 4. Rule name containing quotes, backslashes, and pipes in Markdown and JSON.
    let special_dsl = r#"
segment a = [vowel, low, central]
segment o = [vowel, mid-high, back, +rounded]
rule R_ESC "a|b \"q\" \\s":
  a > o
"#;
    let special_path = dir.write_file("special.phon", special_dsl);
    let special = special_path.to_str().expect("utf8 path");

    let special_md = run_cli(&["trace", special, "-f", "markdown", "a"], None);
    assert_eq!(
        stdout_str(&special_md),
        concat!(
            "## a -> o\n\n",
            "| Rule ID | Rule | Before | After |\n",
            "| --- | --- | --- | --- |\n",
            "| R_ESC | a\\|b \"q\" \\s | a | o |\n",
        )
    );

    let special_json = run_cli(&["trace", special, "-f", "json", "a"], None);
    assert_eq!(
        stdout_str(&special_json),
        concat!(
            "{\n",
            "  \"command\": \"trace\",\n",
            "  \"stage\": null,\n",
            "  \"results\": [\n",
            "    {\n",
            "      \"input\": \"a\",\n",
            "      \"output\": \"o\",\n",
            "      \"steps\": [\n",
            "        {\n",
            "          \"rule_id\": \"R_ESC\",\n",
            "          \"rule_name\": \"a|b \\\"q\\\" \\\\s\",\n",
            "          \"before\": \"a\",\n",
            "          \"after\": \"o\"\n",
            "        }\n",
            "      ]\n",
            "    }\n",
            "  ]\n",
            "}\n",
        )
    );
}

#[test]
fn align_command_supports_positional_cognates_tsv_spaced_and_all_formats() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let romance_rules = manifest_dir.join("examples").join("latin_to_romance.phon");
    let romance_tsv = manifest_dir
        .join("tests")
        .join("fixtures")
        .join("romance_cognates.tsv");
    let rules = romance_rules.to_str().expect("utf8 path");
    let tsv = romance_tsv.to_str().expect("utf8 path");

    // 1. Positional labeled forms in JSON format.
    let pos_json = run_cli(
        &[
            "align",
            rules,
            "-f",
            "json",
            "italian=vˈita",
            "spanish=vˈida",
            "french=vˈiə",
        ],
        None,
    );
    assert!(
        pos_json.status.success(),
        "stderr: {}",
        stderr_str(&pos_json)
    );
    let pos_out = stdout_str(&pos_json);
    assert!(pos_out.contains("\"command\": \"align\""));
    assert!(pos_out.contains("\"varieties\": [\"french\", \"italian\", \"spanish\"]"));
    assert!(pos_out.contains("\"cost\": 30"));
    assert!(pos_out.contains("{ \"french\": null, \"italian\": \"t\", \"spanish\": \"d\" }"));

    // 2. Positional unlabeled forms in `--spaced` Markdown mode.
    let spaced_md = run_cli(
        &[
            "align",
            rules,
            "--spaced",
            "-f",
            "markdown",
            "v ˈi t a",
            "v ˈi d a",
        ],
        None,
    );
    assert!(
        spaced_md.status.success(),
        "stderr: {}",
        stderr_str(&spaced_md)
    );
    let md_out = stdout_str(&spaced_md);
    assert!(md_out.contains("## alignment (cost: 2)"));
    assert!(md_out.contains("| w1 | v | ˈi | t | a |"));
    assert!(md_out.contains("| w2 | v | ˈi | d | a |"));

    // 3. Batch `--cognates` TSV in plain text.
    let tsv_text = run_cli(&["align", rules, "--cognates", tsv], None);
    assert!(
        tsv_text.status.success(),
        "stderr: {}",
        stderr_str(&tsv_text)
    );
    let text_out = stdout_str(&tsv_text);
    assert!(text_out.contains("life (cost: 30)"));
    assert!(text_out.contains("stone (cost:"));
    assert!(text_out.contains("moon (cost:"));

    // 4. Error exit codes: fewer than 2 forms, stdin conflict, and clap conflict.
    let too_few = run_cli(&["align", rules, "vˈita"], None);
    assert_eq!(too_few.status.code(), Some(1));
    assert!(stderr_str(&too_few).starts_with("error: "));

    let stdin_conflict = run_cli(&["align", "-"], Some(""));
    assert_eq!(stdin_conflict.status.code(), Some(1));
    assert!(stderr_str(&stdin_conflict).contains("stdin"));

    let clap_conflict = run_cli(&["align", rules, "--cognates", tsv, "vˈita", "vˈida"], None);
    assert_eq!(clap_conflict.status.code(), Some(2));
}

#[test]
fn correspondences_command_extracts_romance_tables_and_handles_filters() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let romance_rules = manifest_dir.join("examples").join("latin_to_romance.phon");
    let romance_tsv = manifest_dir
        .join("tests")
        .join("fixtures")
        .join("romance_cognates.tsv");
    let rules = romance_rules.to_str().expect("utf8 path");
    let tsv = romance_tsv.to_str().expect("utf8 path");

    // 1. Plain text filtered to non-identity correspondences.
    let corr_text = run_cli(&["correspondences", rules, tsv, "--no-identity"], None);
    assert!(
        corr_text.status.success(),
        "stderr: {}",
        stderr_str(&corr_text)
    );
    let text_out = stdout_str(&corr_text);
    assert!(text_out.contains("french"));
    assert!(text_out.contains("italian"));
    assert!(text_out.contains("spanish"));
    assert!(text_out.contains("fate, life, stone"));
    assert!(text_out.contains("moon, wall"));

    // 2. Markdown export.
    let corr_md = run_cli(
        &[
            "correspondences",
            rules,
            tsv,
            "--no-identity",
            "-f",
            "markdown",
        ],
        None,
    );
    assert!(corr_md.status.success(), "stderr: {}", stderr_str(&corr_md));
    let md_out = stdout_str(&corr_md);
    assert!(md_out.contains("| french | italian | spanish | Count | Regular | Cognates |"));
    assert!(md_out.contains("| - | t | d | 3 | yes | fate, life, stone |"));
    assert!(md_out.contains("| y | u | u | 2 | yes | moon, wall |"));

    // 3. JSON export with `--min-freq 3` marks `y : u : u` irregular and `∅ : t : d` regular.
    let corr_json = run_cli(
        &[
            "correspondences",
            rules,
            tsv,
            "--min-freq",
            "3",
            "--no-identity",
            "-f",
            "json",
        ],
        None,
    );
    assert!(
        corr_json.status.success(),
        "stderr: {}",
        stderr_str(&corr_json)
    );
    let json_out = stdout_str(&corr_json);
    assert!(json_out.contains("\"command\": \"correspondences\""));
    assert!(json_out.contains("\"min_frequency\": 3"));
    assert!(json_out.contains("\"total_cognates\": 5"));
    assert!(json_out.contains("\"french\": null, \"italian\": \"t\", \"spanish\": \"d\""));
    assert!(json_out.contains("\"is_regular\": true"));
    assert!(json_out.contains("\"is_regular\": false"));

    // 4. Error cases: `--min-freq 0` and malformed TSV header.
    let zero_freq = run_cli(&["correspondences", rules, tsv, "--min-freq", "0"], None);
    assert_eq!(zero_freq.status.code(), Some(1));
    assert!(stderr_str(&zero_freq).contains("minimum frequency"));

    let bad_tsv = run_cli(
        &["correspondences", rules, "-"],
        Some("wrong\tfrench\titalian\nx\tvˈiə\tvˈita\n"),
    );
    assert_eq!(bad_tsv.status.code(), Some(1));
    assert!(stderr_str(&bad_tsv).contains("invalid TSV table"));
}

#[test]
fn verify_command_supports_root_intermediate_ignore_stress_and_check_exit_codes() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let greek_rules = manifest_dir.join("examples").join("pie_to_greek.phon");
    let greek_tsv = manifest_dir
        .join("tests")
        .join("fixtures")
        .join("greek_hypotheses.tsv");
    let rules = greek_rules.to_str().expect("utf8 path");
    let tsv = greek_tsv.to_str().expect("utf8 path");

    // 1. All bundled Greek hypotheses pass with `--check` in text, markdown, and json.
    let ok_text = run_cli(&["verify", rules, tsv, "--check"], None);
    assert!(ok_text.status.success(), "stderr: {}", stderr_str(&ok_text));
    let ok_out = stdout_str(&ok_text);
    assert!(ok_out.contains("[OK] mother: *mˈaːteːr (from: pie, 3/3, distance: 0)"));
    assert!(ok_out.contains("[OK] grassmann: *dʰegʰˈaːs (from: pie, 2/2, distance: 0)"));
    assert!(
        ok_out
            .contains("Summary: 5/5 hypotheses matched, 13/13 reflexes matched, total distance: 0")
    );

    let ok_md = run_cli(&["verify", rules, tsv, "-f", "markdown", "--check"], None);
    assert!(ok_md.status.success(), "stderr: {}", stderr_str(&ok_md));
    let md_out = stdout_str(&ok_md);
    assert!(md_out.contains("## region — *gʰˈoːraː (from: pie)"));
    assert!(md_out.contains("| Hypotheses matched | 5/5 |"));

    let ok_json = run_cli(&["verify", rules, tsv, "-f", "json", "--check"], None);
    assert!(ok_json.status.success(), "stderr: {}", stderr_str(&ok_json));
    let json_out = stdout_str(&ok_json);
    assert!(json_out.contains("\"command\": \"verify\""));
    assert!(json_out.contains("\"from_stage\": \"pie\""));
    assert!(json_out.contains("\"matched_hypotheses\": 5"));
    assert!(json_out.contains("\"matched_reflexes\": 13"));

    // 2. Intermediate `--from-stage proto_greek` with stress-only discrepancy on `doric`.
    let pgk_tsv =
        "id\tproto\tattic\tionic\tdoric\nregion\tkʰˈoːraː\tkʰˈoːraː\tkʰˈoːreː\tkʰoːrˈaː\n";

    // Without `--check`, mismatching report exits 0.
    let mismatch_report = run_cli(
        &["verify", rules, "-", "--from-stage", "proto_greek"],
        Some(pgk_tsv),
    );
    assert!(mismatch_report.status.success());
    assert!(stdout_str(&mismatch_report).contains("[MISMATCH] region: *kʰˈoːraː"));

    // With `--check`, writes report and exits 1 with empty stderr.
    let mismatch_check = run_cli(
        &[
            "verify",
            rules,
            "-",
            "--from-stage",
            "proto_greek",
            "--check",
        ],
        Some(pgk_tsv),
    );
    assert_eq!(mismatch_check.status.code(), Some(1));
    assert!(stderr_str(&mismatch_check).is_empty());
    assert!(stdout_str(&mismatch_check).contains("Summary: 0/1 hypotheses matched"));

    // With `--ignore-stress --check`, exits 0!
    let lenient_check = run_cli(
        &[
            "verify",
            rules,
            "-",
            "--from-stage",
            "proto_greek",
            "--ignore-stress",
            "--check",
        ],
        Some(pgk_tsv),
    );
    assert!(
        lenient_check.status.success(),
        "stderr: {}",
        stderr_str(&lenient_check)
    );
    assert!(stdout_str(&lenient_check).contains("[OK] region: *kʰˈoːraː"));

    // 3. Flat rules file rejected with exit code 1 and `error: ...` on stderr.
    let dir = TempDir::new("verify_flat");
    let flat_path = dir.write_file("flat.phon", MVP_DSL);
    let flat_err = run_cli(
        &["verify", flat_path.to_str().expect("utf8 path"), "-"],
        Some("id\tproto\ts1\nx\tvitam\tvida\n"),
    );
    assert_eq!(flat_err.status.code(), Some(1));
    assert!(stderr_str(&flat_err).contains("`verify` requires a rules file with `stage` blocks"));

    // 4. `verify --check -o <PATH>` on a mismatch with CRLF line endings and a trailing empty
    // omitted stage cell writes the full report file and exits 1 with empty stderr.
    let crlf_tsv = "id\tproto\tattic\tdoric\r\nregion\tgʰˈoːraː\tkʰˈoːreː\t\r\n";
    let report_path = dir.path.join("verify_mismatch_report.txt");
    let out_file_check = run_cli(
        &[
            "verify",
            rules,
            "-",
            "--check",
            "-o",
            report_path.to_str().expect("utf8 path"),
        ],
        Some(crlf_tsv),
    );
    assert_eq!(out_file_check.status.code(), Some(1));
    assert!(stdout_str(&out_file_check).is_empty());
    assert!(stderr_str(&out_file_check).is_empty());
    let written_report = fs::read_to_string(&report_path).expect("read written report");
    assert!(written_report.contains("[MISMATCH] region: *gʰˈoːraː (from: pie, 0/1, distance: 6)"));
    assert!(written_report.contains("predicted kʰˈoːraː != attested kʰˈoːreː (distance: 6)"));
}

#[test]
fn comparative_commands_reject_malformed_tables_empty_cells_and_unknown_header_stages() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let romance_rules = manifest_dir.join("examples").join("latin_to_romance.phon");
    let greek_rules = manifest_dir.join("examples").join("pie_to_greek.phon");
    let romance = romance_rules.to_str().expect("utf8 path");
    let greek = greek_rules.to_str().expect("utf8 path");

    // 1. Positional `align` rejects empty form (`french=`) and `-`.
    let align_empty = run_cli(&["align", romance, "french=", "italian=vˈita"], None);
    assert_eq!(align_empty.status.code(), Some(1));
    assert!(stderr_str(&align_empty).contains("cannot be empty or \"-\""));

    // 2. `correspondences` rejects empty variety cell (missing form != phonological elision).
    let missing_cognate_cell = run_cli(
        &["correspondences", romance, "-"],
        Some("id\tfrench\titalian\tspanish\nlife\tvˈiə\tvˈita\tvˈida\nfate\t\tfˈata\thˈada\n"),
    );
    assert_eq!(missing_cognate_cell.status.code(), Some(1));
    let err = stderr_str(&missing_cognate_cell);
    assert!(err.contains("at line 3") && err.contains("column \"french\""));

    // 3. `correspondences` rejects duplicate cognate IDs.
    let dup_cognate = run_cli(
        &["correspondences", romance, "-"],
        Some("id\tfrench\titalian\nlife\tvˈiə\tvˈita\nlife\tvˈiə\tvˈita\n"),
    );
    assert_eq!(dup_cognate.status.code(), Some(1));
    let err = stderr_str(&dup_cognate);
    assert!(err.contains("at line 3") && err.contains("duplicate cognate id \"life\""));

    // 4. `align --cognates` rejects header-only TSV table.
    let empty_align_tsv = run_cli(
        &["align", romance, "--cognates", "-"],
        Some("id\tfrench\titalian\n"),
    );
    assert_eq!(empty_align_tsv.status.code(), Some(1));
    assert!(stderr_str(&empty_align_tsv).contains("no data rows"));

    // 5. `verify --check` rejects header-only TSV table (truncated CI input).
    let empty_verify_tsv = run_cli(
        &["verify", greek, "-", "--check"],
        Some("id\tproto\tattic\tionic\n"),
    );
    assert_eq!(empty_verify_tsv.status.code(), Some(1));
    assert!(stderr_str(&empty_verify_tsv).contains("no data rows"));

    // 6. `verify` rejects a misspelled stage column in the header even when every cell is `-`.
    let typo_header = run_cli(
        &["verify", greek, "-", "--check"],
        Some("id\tproto\tattic\tdorik\nregion\tgʰˈoːraː\tkʰˈoːraː\t-\n"),
    );
    assert_eq!(typo_header.status.code(), Some(1));
    let err = stderr_str(&typo_header);
    assert!(err.contains("at line 1") && err.contains("unknown stage \"dorik\""));

    // 7. `verify` rejects empty `proto`, duplicate `id`, and reports file/line/column on bad tokens.
    let empty_proto = run_cli(
        &["verify", greek, "-"],
        Some("id\tproto\tattic\nregion\t\tkʰˈoːraː\n"),
    );
    assert_eq!(empty_proto.status.code(), Some(1));
    let err = stderr_str(&empty_proto);
    assert!(err.contains("at line 2") && err.contains("column \"proto\""));

    let bad_token = run_cli(
        &["verify", greek, "-"],
        Some("id\tproto\tattic\nregion\tgʰˈoːraː\t???\n"),
    );
    assert_eq!(bad_token.status.code(), Some(1));
    let err = stderr_str(&bad_token);
    assert!(err.contains("at line 2") && err.contains("column \"attic\""));
}

#[test]
fn reconstruct_command_supports_guided_parsimony_intermediate_and_all_formats() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let romance_rules = manifest_dir.join("examples").join("latin_to_romance.phon");
    let romance_tsv = manifest_dir
        .join("tests")
        .join("fixtures")
        .join("romance_cognates.tsv");
    let rules = romance_rules.to_str().expect("utf8 path");
    let tsv = romance_tsv.to_str().expect("utf8 path");

    // 1. Guided batch reconstruction on the 5 bundled Romance cognates (text, markdown, json).
    let guided_text = run_cli(
        &["reconstruct", rules, "--cognates", tsv, "--top", "2"],
        None,
    );
    assert!(
        guided_text.status.success(),
        "stderr: {}",
        stderr_str(&guided_text)
    );
    let text_out = stdout_str(&guided_text);
    assert!(text_out.contains("life (mode: guided, from: classical_latin"));
    assert!(text_out.contains("stone (mode: guided, from: classical_latin"));
    assert!(text_out.contains("Summary: 5/5 exact matches, total distance: 0"));

    let guided_md = run_cli(
        &[
            "reconstruct",
            rules,
            "--cognates",
            tsv,
            "--top",
            "1",
            "-f",
            "markdown",
        ],
        None,
    );
    assert!(
        guided_md.status.success(),
        "stderr: {}",
        stderr_str(&guided_md)
    );
    let md_out = stdout_str(&guided_md);
    assert!(md_out.contains("| Rank | Proto | Distance | Matched | Parsimony | Refined |"));
    assert!(md_out.contains("| Exact matches | 5/5 |"));

    let guided_json = run_cli(
        &[
            "reconstruct",
            rules,
            "--from-stage",
            "western_romance",
            "--top",
            "1",
            "-f",
            "json",
            "french=pjˈɛrə",
            "spanish=pjˈedra",
        ],
        None,
    );
    assert!(
        guided_json.status.success(),
        "stderr: {}",
        stderr_str(&guided_json)
    );
    let json_out = stdout_str(&guided_json);
    assert!(json_out.contains("\"command\": \"reconstruct\""));
    assert!(json_out.contains("\"mode\": \"guided\""));
    assert!(json_out.contains("\"from_stage\": \"western_romance\""));
    assert!(json_out.contains("\"proto\": \"pˈɛdra\""));
    assert!(json_out.contains("\"all_matched\": true"));

    // 2. Parsimony mode (`--no-rules`) with positional unlabeled forms and JSON export.
    let parsimony_json = run_cli(
        &[
            "reconstruct",
            rules,
            "--no-rules",
            "--top",
            "2",
            "-f",
            "json",
            "vˈiə",
            "vˈita",
            "vˈida",
        ],
        None,
    );
    assert!(
        parsimony_json.status.success(),
        "stderr: {}",
        stderr_str(&parsimony_json)
    );
    let p_out = stdout_str(&parsimony_json);
    assert!(p_out.contains("\"mode\": \"parsimony\""));
    assert!(p_out.contains("\"from_stage\": null"));
    assert!(p_out.contains("\"verification\": null"));

    // 3. Stress-only mismatch reason in `verify` text & markdown (#10) and `-w -` (#12).
    let greek_rules = manifest_dir.join("examples").join("pie_to_greek.phon");
    let greek = greek_rules.to_str().expect("utf8 path");
    let stress_tsv = "id\tproto\tdoric\nregion\tkʰˈoːraː\tkʰoːrˈaː\n";

    let stress_text = run_cli(
        &["verify", greek, "-", "--from-stage", "proto_greek"],
        Some(stress_tsv),
    );
    assert!(stress_text.status.success());
    assert!(stdout_str(&stress_text).contains("(stress mismatch, distance: 0)"));

    let stress_md = run_cli(
        &[
            "verify",
            greek,
            "-",
            "--from-stage",
            "proto_greek",
            "-f",
            "markdown",
        ],
        Some(stress_tsv),
    );
    assert!(stress_md.status.success());
    assert!(
        stdout_str(&stress_md).contains("| doric | kʰˈoːraː | kʰoːrˈaː | stress mismatch | 0 |")
    );

    let stdin_dash_words = run_cli(
        &["run", rules, "--stage", "spanish", "-w", "-"],
        Some("vˈiːtam\n"),
    );
    assert!(
        stdin_dash_words.status.success(),
        "stderr: {}",
        stderr_str(&stdin_dash_words)
    );
    assert_eq!(stdout_str(&stdin_dash_words), "vˈiːtam -> vˈida\n");

    // 4. Error exit codes for `reconstruct`.
    let unlabeled_guided = run_cli(&["reconstruct", rules, "vˈiə", "vˈita"], None);
    assert_eq!(unlabeled_guided.status.code(), Some(1));
    assert!(stderr_str(&unlabeled_guided).contains("STAGE=WORD"));

    let bad_top = run_cli(
        &[
            "reconstruct",
            rules,
            "--top",
            "0",
            "french=vˈiə",
            "italian=vˈita",
        ],
        None,
    );
    assert_eq!(bad_top.status.code(), Some(1));
    assert!(stderr_str(&bad_top).contains("--top"));

    let from_with_no_rules = run_cli(
        &[
            "reconstruct",
            rules,
            "--no-rules",
            "--from-stage",
            "vulgar_latin",
            "vˈiə",
            "vˈita",
        ],
        None,
    );
    assert_eq!(from_with_no_rules.status.code(), Some(1));
    assert!(stderr_str(&from_with_no_rules).contains("--from-stage"));

    let no_refine_with_no_rules = run_cli(
        &[
            "reconstruct",
            rules,
            "--no-rules",
            "--no-refine",
            "vˈiə",
            "vˈita",
        ],
        None,
    );
    assert_eq!(no_refine_with_no_rules.status.code(), Some(1));
    assert!(stderr_str(&no_refine_with_no_rules).contains("--no-refine"));

    let ignore_stress_with_no_rules = run_cli(
        &[
            "reconstruct",
            rules,
            "--no-rules",
            "--ignore-stress",
            "vˈiə",
            "vˈita",
        ],
        None,
    );
    assert_eq!(ignore_stress_with_no_rules.status.code(), Some(1));
    assert!(stderr_str(&ignore_stress_with_no_rules).contains("--ignore-stress"));

    let too_few_rec = run_cli(&["reconstruct", rules, "french=vˈiə"], None);
    assert_eq!(too_few_rec.status.code(), Some(1));
    assert!(stderr_str(&too_few_rec).contains("at least 2"));

    let dup_var_rec = run_cli(&["reconstruct", rules, "french=vˈiə", "french=vˈiə"], None);
    assert_eq!(dup_var_rec.status.code(), Some(1));
    assert!(stderr_str(&dup_var_rec).contains("more than once"));

    // 5. Additional CLI coverage: `--spaced`, `--no-refine`, `--ignore-stress`, TSV via stdin,
    // guided TSV header errors, flat auto-parsimony, and partial `compare` skipping a broken branch.
    let spaced_rec = run_cli(
        &[
            "reconstruct",
            rules,
            "--spaced",
            "--top",
            "1",
            "french=v ˈi ə",
            "italian=v ˈi t a",
            "spanish=v ˈi d a",
        ],
        None,
    );
    assert!(
        spaced_rec.status.success(),
        "stderr: {}",
        stderr_str(&spaced_rec)
    );
    assert!(stdout_str(&spaced_rec).contains("1. *v ˈiː t a"));

    // `--no-refine` on `stone` skips local refinement (no candidate marked `refined`).
    let no_refine_stone = run_cli(
        &[
            "reconstruct",
            rules,
            "--no-refine",
            "--top",
            "2",
            "french=pjˈɛrə",
            "italian=pjˈɛtra",
            "spanish=pjˈedra",
        ],
        None,
    );
    assert!(no_refine_stone.status.success());
    assert!(!stdout_str(&no_refine_stone).contains("refined"));

    // `--ignore-stress` via stdin TSV on Greek proto_greek with shifted Doric stress.
    let stdin_rec = run_cli(
        &[
            "reconstruct",
            greek,
            "--from-stage",
            "proto_greek",
            "--ignore-stress",
            "--top",
            "1",
        ],
        Some("id\tattic\tionic\tdoric\nregion\tkʰˈoːraː\tkʰˈoːreː\tkʰoːrˈaː\n"),
    );
    assert!(
        stdin_rec.status.success(),
        "stderr: {}",
        stderr_str(&stdin_rec)
    );
    assert!(stdout_str(&stdin_rec).contains("Summary: 1/1 exact matches, total distance: 0"));

    // Guided TSV header with unknown stage reports file and line 1.
    let bad_header_rec = run_cli(
        &["reconstruct", rules, "--cognates", "-"],
        Some("id\tfrench\titalain\nlife\tvˈiə\tvˈita\n"),
    );
    assert_eq!(bad_header_rec.status.code(), Some(1));
    let err = stderr_str(&bad_header_rec);
    assert!(err.contains("at line 1") && err.contains("unknown stage \"italain\""));

    // Flat rules file automatically runs parsimony reconstruction without `--no-rules`.
    let dir = TempDir::new("rec_flat_and_partial_cmp");
    let flat_path = dir.write_file("flat.phon", MVP_DSL);
    let flat_rec = run_cli(
        &[
            "reconstruct",
            flat_path.to_str().expect("utf8 path"),
            "vita",
            "vit",
        ],
        None,
    );
    assert!(
        flat_rec.status.success(),
        "stderr: {}",
        stderr_str(&flat_rec)
    );
    let flat_out = stdout_str(&flat_rec);
    assert!(flat_out.contains("mode: parsimony"));
    assert!(flat_out.contains("1. *vita"));
    assert!(flat_out.contains("Summary: 1 cognate set reconstructed"));

    // Partial `compare` skips an unrequested broken branch.
    let partial_tree_path = dir.write_file(
        "partial.phon",
        "segment a = [vowel, low, central]\nsegment e = [vowel, mid-high, front]\nstage root {}\nstage good from root {\n  rule r1:\n    a > e\n}\nstage broken from root {\n  rule r_bad:\n    a > [+long]\n}\n",
    );
    let partial_cmp = run_cli(
        &[
            "compare",
            partial_tree_path.to_str().expect("utf8 path"),
            "--stages",
            "good",
            "a",
        ],
        None,
    );
    assert!(
        partial_cmp.status.success(),
        "stderr: {}",
        stderr_str(&partial_cmp)
    );
    assert!(stdout_str(&partial_cmp).contains("a      e"));
}
