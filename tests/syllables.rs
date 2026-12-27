//! External integration tests for Milestone 8: syllable structure, `.` boundary contexts,
//! syllable openness/weight predicates, Classical Latin penultimate stress assignment, Romance
//! open-syllable rewrite acceptance, and comparative/CLI integration.

use std::collections::BTreeMap;
use std::process::Command;

use phonengine::{
    CognateSet, ProtoHypothesis, ReconstructConfig, VerifyConfig, derive_with_syllables,
    parse_program, reconstruct_guided, syllabify, tokenize_word, verify_proto,
};

const LATIN_TO_ROMANCE_DSL: &str = include_str!("../examples/latin_to_romance.phon");

const LATIN_STRESS_DSL: &str = r#"
segment p = [stop, bilabial, -voiced]
segment b = [stop, bilabial, +voiced]
segment t = [stop, alveolar, -voiced]
segment d = [stop, alveolar, +voiced]
segment k = [stop, velar, -voiced]
segment g = [stop, velar, +voiced]
segment f = [fricative, labiodental, -voiced]
segment v = [fricative, labiodental, +voiced]
segment s = [fricative, alveolar, -voiced]
segment m = [nasal, bilabial, +voiced]
segment n = [nasal, alveolar, +voiced]
segment l = [lateral, alveolar, +voiced]
segment r = [rhotic, alveolar, +voiced]
segment a = [vowel, low, central]
segment aː = [vowel, low, central, +long]
segment e = [vowel, mid-high, front]
segment eː = [vowel, mid-high, front, +long]
segment i = [vowel, high, front]
segment iː = [vowel, high, front, +long]
segment o = [vowel, mid-high, back, +rounded]
segment oː = [vowel, mid-high, back, +rounded, +long]
segment u = [vowel, high, back, +rounded]

class C = { p, b, t, d, k, g, f, v, s, m, n, l, r }
class O = { p, b, t, d, k, g, f, v }
class L = { l, r }

syllable {
  onset: C | O L
}

rule stress_reset:
  [+syllabic, +stressed] > [-stressed]

rule stress_monosyllable:
  [+syllabic] > [+stressed] / # C* _ C* #

rule stress_disyllable:
  [+syllabic] > [+stressed] / # C* _ C* . C* [+syllabic] C* #

rule stress_heavy_penult:
  [+syllabic, +heavy] > [+stressed] / _ C* . C* [+syllabic] C* #

rule stress_antepenult:
  [+syllabic] > [+stressed] / _ C* . C* [+syllabic, -heavy] C* . C* [+syllabic] C* #
"#;

#[test]
fn latin_to_romance_open_syllable_rules_use_dot_and_match_all_outcomes()
-> Result<(), Box<dyn std::error::Error>> {
    let program = parse_program(LATIN_TO_ROMANCE_DSL)?;
    let tree = program
        .dialect_tree
        .as_ref()
        .ok_or("expected dialect tree in latin_to_romance.phon")?;

    // Confirm all four open-syllable rules now rely on syllable boundaries.
    for (stage_id, rule_id) in [
        ("italian", "open_e_diph"),
        ("italian", "open_o_diph"),
        ("french", "open_e_diph"),
        ("french", "tonic_free_a_raising"),
    ] {
        let stage = tree
            .node(stage_id)
            .ok_or_else(|| format!("missing stage {stage_id}"))?;
        let rule = stage
            .rules()
            .iter()
            .find(|r| r.id() == rule_id)
            .ok_or_else(|| format!("missing rule {stage_id}::{rule_id}"))?;
        assert!(
            rule.uses_syllables(),
            "expected {stage_id}::{rule_id} to use syllable boundaries"
        );
    }

    // Acceptance check across open/closed syllable contrasts in Italian and French.
    let cases = [
        ("pˈetram", "pjˈɛtra", "pjˈɛrə"),
        ("sˈeptem", "sˈɛtte", "sˈɛt"),
        ("tˈestam", "tˈɛsta", "tˈɛtə"),
        ("fˈestam", "fˈɛsta", "fˈɛtə"),
        ("pˈastam", "pˈasta", "pˈatə"),
        ("pˈatrem", "pˈatre", "pˈer"),
        ("mˈatrem", "mˈatre", "mˈer"),
        ("kˈaptam", "kˈatta", "kˈatə"),
        ("jˈam", "jˈa", "jˈa"),
        ("kˈausam", "kˈaosa", "kˈaosə"),
        ("mˈeum", "mˈɛo", "mˈɛ"),
        ("dˈeum", "dˈɛo", "dˈɛ"),
        ("skˈolam", "skwˈɔla", "ekˈɔlə"),
        ("fˈaːtam", "fˈata", "fˈeə"),
    ];
    for (latin, expected_it, expected_fr) in cases {
        let word = tokenize_word(latin, &program.inventory)?;
        let deriv = tree.derive_tree(&word, &program.inventory)?;
        assert_eq!(
            deriv.word_at("italian").map(|w| w.to_compact()).as_deref(),
            Some(expected_it),
            "Italian mismatch for {latin}"
        );
        assert_eq!(
            deriv.word_at("french").map(|w| w.to_compact()).as_deref(),
            Some(expected_fr),
            "French mismatch for {latin}"
        );
    }
    Ok(())
}

#[test]
fn classical_latin_penultimate_stress_law_works_end_to_end_in_dsl()
-> Result<(), Box<dyn std::error::Error>> {
    let program = parse_program(LATIN_STRESS_DSL)?;
    let cases = [
        ("reːks", "rˈeːks", "reːks"),
        ("amat", "ˈamat", "a.mat"),
        ("viːtam", "vˈiːtam", "viː.tam"),
        ("amiːkus", "amˈiːkus", "a.miː.kus"),
        ("fenestra", "fenˈestra", "fe.nes.tra"),
        ("integrum", "ˈintegrum", "in.te.grum"),
        ("kalidum", "kˈalidum", "ka.li.dum"),
        ("koːnfikit", "kˈoːnfikit", "koːn.fi.kit"),
        // Stress shift: erroneous stress on final vowel gets reset and reassigned.
        ("kalidˈum", "kˈalidum", "ka.li.dˈum"),
    ];

    for (input, expected_stressed, expected_syls) in cases {
        let word = tokenize_word(input, &program.inventory)?;
        let syls = syllabify(&word, &program.syllable_config);
        assert_eq!(
            syls.to_compact(&word),
            expected_syls,
            "syllabification mismatch for {input}"
        );
        let trace = derive_with_syllables(
            &word,
            &program.rules,
            &program.inventory,
            &program.syllable_config,
        )?;
        assert_eq!(
            trace.final_word().to_compact(),
            expected_stressed,
            "Latin stress mismatch for {input}"
        );
    }
    Ok(())
}

#[test]
fn custom_syllable_config_and_comparative_verification_and_reconstruction()
-> Result<(), Box<dyn std::error::Error>> {
    // Strict CV language (`onset: C`, `coda_weight: light`) where only long vowels are heavy
    // and `pr` splits as `p.r` (closing the first syllable).
    let dsl = r#"
        segment p = [stop, bilabial, -voiced]
        segment t = [stop, alveolar, -voiced]
        segment r = [rhotic, alveolar, +voiced]
        segment a = [vowel, low, central]
        segment aː = [vowel, low, central, +long]
        segment e = [vowel, mid-high, front]

        class C = { p, t, r }

        syllable {
          onset: C
          coda_weight: light
        }

        stage proto {}

        stage daughter_a from proto {
          // Only open syllables raise `a > e`; under strict `onset: C`, `apra` -> `ap.ra`
          // keeps first `a` closed, while `ata` -> `a.ta` raises both.
          rule raise_open_a:
            a > e / _ .
        }

        stage daughter_b from proto {
          // With `coda_weight: light`, only long `aː` is `+heavy`, not closed short `a`.
          rule stress_heavy:
            [vowel, +heavy] > [+stressed]
        }
    "#;
    let program = parse_program(dsl)?;
    let tree = program
        .dialect_tree
        .as_ref()
        .ok_or("expected dialect tree")?;

    let apra = tokenize_word("apra", &program.inventory)?;
    let hyp = ProtoHypothesis::new(
        "apra",
        apra,
        None,
        BTreeMap::from([
            (
                "daughter_a".to_owned(),
                tokenize_word("apre", &program.inventory)?,
            ),
            (
                "daughter_b".to_owned(),
                tokenize_word("apra", &program.inventory)?,
            ),
        ]),
    )?;
    let ver = verify_proto(tree, &program.inventory, &hyp, &VerifyConfig::default())?;
    assert!(ver.all_matched());

    let long_apra = tokenize_word("aːpra", &program.inventory)?;
    assert_eq!(
        tree.derive_stage(&long_apra, "daughter_b", &program.inventory)?
            .final_word()
            .to_compact(),
        "ˈaːpra"
    );

    // Guided reconstruction also inherits `tree.syllable_config()`.
    let set = CognateSet::new(
        "ata",
        BTreeMap::from([
            (
                "daughter_a".to_owned(),
                tokenize_word("ete", &program.inventory)?,
            ),
            (
                "daughter_b".to_owned(),
                tokenize_word("ata", &program.inventory)?,
            ),
        ]),
    )?;
    let rec = reconstruct_guided(
        &set,
        tree,
        &program.inventory,
        None,
        &ReconstructConfig::default(),
    )?;
    assert!(
        rec.best()
            .and_then(|c| c.verification.as_ref())
            .is_some_and(|v| v.all_matched())
    );
    Ok(())
}

#[test]
fn cli_flat_run_and_trace_respect_program_syllable_config() -> Result<(), Box<dyn std::error::Error>>
{
    let bin = env!("CARGO_BIN_EXE_phonengine");
    let mut cmd = Command::new(bin);
    cmd.args(["run", "-", "integrum", "fenestra", "amiːkus", "kalidum"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = cmd.spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(LATIN_STRESS_DSL.as_bytes())?;
    }
    let output = child.wait_with_output()?;
    assert!(
        output.status.success(),
        "CLI failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    assert_eq!(
        stdout,
        "integrum -> ˈintegrum\nfenestra -> fenˈestra\namiːkus -> amˈiːkus\nkalidum -> kˈalidum\n"
    );

    // Verify `trace` also propagates `program.syllable_config` on flat programs.
    let mut trace_cmd = Command::new(bin);
    trace_cmd
        .args(["trace", "-", "integrum"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut trace_child = trace_cmd.spawn()?;
    if let Some(mut stdin) = trace_child.stdin.take() {
        use std::io::Write;
        stdin.write_all(LATIN_STRESS_DSL.as_bytes())?;
    }
    let trace_output = trace_child.wait_with_output()?;
    assert!(
        trace_output.status.success(),
        "CLI trace failed: {}",
        String::from_utf8_lossy(&trace_output.stderr)
    );
    let trace_stdout = String::from_utf8(trace_output.stdout)?;
    assert!(trace_stdout.contains("integrum -> ˈintegrum"));
    assert!(trace_stdout.contains("[stress_antepenult]"));

    // Non-default `syllable { onset: C; coda_weight: light }` distinguishes `program.syllable_config`
    // from `SyllableConfig::default()` in flat `run` and `trace`, and staged `compare`, `verify`,
    // and `reconstruct`:
    // On `patra`: default policy parses `pa.tra` (`a > e / _ .` -> `petre`), whereas `onset: C`
    // parses `pat.ra` -> `patre`.
    let non_default_flat_dsl = r#"
        segment p = [stop, bilabial, -voiced]
        segment t = [stop, alveolar, -voiced]
        segment r = [rhotic, alveolar, +voiced]
        segment a = [vowel, low, central]
        segment e = [vowel, mid-high, front]
        class C = { p, t, r }
        syllable {
          onset: C
          coda_weight: light
        }
        rule open_a:
          a > e / _ .
    "#;
    let run_flat_custom = {
        let mut child = Command::new(bin)
            .args(["run", "-", "patra", "pata"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(non_default_flat_dsl.as_bytes())?;
        }
        child.wait_with_output()?
    };
    assert!(
        run_flat_custom.status.success(),
        "flat run custom failed: {}",
        String::from_utf8_lossy(&run_flat_custom.stderr)
    );
    assert_eq!(
        String::from_utf8(run_flat_custom.stdout)?,
        "patra -> patre\npata -> pete\n"
    );

    let trace_flat_custom = {
        let mut child = Command::new(bin)
            .args(["trace", "-", "patra"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(non_default_flat_dsl.as_bytes())?;
        }
        child.wait_with_output()?
    };
    assert!(
        trace_flat_custom.status.success(),
        "flat trace custom failed: {}",
        String::from_utf8_lossy(&trace_flat_custom.stderr)
    );
    assert!(String::from_utf8(trace_flat_custom.stdout)?.contains("patra -> patre"));

    let non_default_staged_dsl = r#"
        segment p = [stop, bilabial, -voiced]
        segment t = [stop, alveolar, -voiced]
        segment r = [rhotic, alveolar, +voiced]
        segment a = [vowel, low, central]
        segment aː = [vowel, low, central, +long]
        segment e = [vowel, mid-high, front]
        class C = { p, t, r }
        syllable {
          onset: C
          coda_weight: light
        }
        stage proto {}
        stage east from proto {
          rule open_a:
            a > e / _ .
        }
        stage west from proto {
          rule stress_heavy:
            [vowel, +heavy] > [+stressed]
        }
    "#;
    let compare_staged = {
        let mut child = Command::new(bin)
            .args(["compare", "-", "patra", "aːpra"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(non_default_staged_dsl.as_bytes())?;
        }
        child.wait_with_output()?
    };
    assert!(
        compare_staged.status.success(),
        "staged compare custom failed: {}",
        String::from_utf8_lossy(&compare_staged.stderr)
    );
    let compare_stdout = String::from_utf8(compare_staged.stdout)?;
    assert!(compare_stdout.contains("patre"));
    assert!(compare_stdout.contains("patra"));
    assert!(compare_stdout.contains("ˈaːpra"));

    let reconstruct_staged = {
        let mut child = Command::new(bin)
            .args(["reconstruct", "-", "east=patre", "west=patra", "--top", "1"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(non_default_staged_dsl.as_bytes())?;
        }
        child.wait_with_output()?
    };
    assert!(
        reconstruct_staged.status.success(),
        "staged reconstruct custom failed: {}",
        String::from_utf8_lossy(&reconstruct_staged.stderr)
    );
    let rec_stdout = String::from_utf8(reconstruct_staged.stdout)?;
    assert!(rec_stdout.contains("*patra"));
    assert!(rec_stdout.contains("1/1 exact matches, total distance: 0"));

    let pid = std::process::id();
    let tmp_rules = std::env::temp_dir().join(format!("phonengine_m8_verify_custom_{pid}.phon"));
    let tmp_hyps = std::env::temp_dir().join(format!("phonengine_m8_verify_custom_{pid}.tsv"));
    std::fs::write(&tmp_rules, non_default_staged_dsl)?;
    std::fs::write(
        &tmp_hyps,
        "id\tproto\teast\twest\npatra\tpatra\tpatre\tpatra\nlong\taːpra\taːpre\tˈaːpra\n",
    )?;
    let verify_out = Command::new(bin)
        .args(["verify", "--check"])
        .arg(&tmp_rules)
        .arg(&tmp_hyps)
        .output()?;
    let _ = std::fs::remove_file(&tmp_rules);
    let _ = std::fs::remove_file(&tmp_hyps);
    assert!(
        verify_out.status.success(),
        "staged verify custom failed: {}\n{}",
        String::from_utf8_lossy(&verify_out.stdout),
        String::from_utf8_lossy(&verify_out.stderr)
    );
    Ok(())
}
