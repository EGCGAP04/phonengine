//! External integration tests for Milestone 6–7 comparative reconstruction (`src/comparative/`).

use std::collections::BTreeMap;

use phonengine::{
    CognateSet, ComparativeError, CorrespondenceConfig, DistanceWeights, MAX_RULE_VARIABLES,
    ProtoHypothesis, ReconstructConfig, VerifyConfig, WordPosition, align_cognates,
    extract_correspondences, parse_program, reconstruct_batch_guided, reconstruct_batch_parsimony,
    reconstruct_guided, reconstruct_parsimony, tokenize_word, verify_proto, verify_proto_batch,
};

const LATIN_TO_ROMANCE_DSL: &str = include_str!("../examples/latin_to_romance.phon");
const PIE_TO_GREEK_DSL: &str = include_str!("../examples/pie_to_greek.phon");

#[test]
fn romance_cognates_extract_regular_lenition_fronting_and_reduction_correspondences()
-> Result<(), Box<dyn std::error::Error>> {
    let program = parse_program(LATIN_TO_ROMANCE_DSL)?;
    let inv = &program.inventory;
    let weights = DistanceWeights::default();

    let raw_sets = [
        ("life", "vˈiə", "vˈita", "vˈida"),
        ("fate", "fˈeə", "fˈata", "hˈada"),
        ("stone", "pjˈɛrə", "pjˈɛtra", "pjˈedra"),
        ("wall", "mˈyr", "mˈuro", "mˈuro"),
        ("moon", "lˈynə", "lˈuna", "lˈuna"),
    ];

    let mut alignments = Vec::with_capacity(raw_sets.len());
    for (id, fr, it, es) in raw_sets {
        let forms = BTreeMap::from([
            ("french".to_owned(), tokenize_word(fr, inv)?),
            ("italian".to_owned(), tokenize_word(it, inv)?),
            ("spanish".to_owned(), tokenize_word(es, inv)?),
        ]);
        let set = CognateSet::new(id, forms)?;
        alignments.push(align_cognates(&set, &weights));
    }

    let table = extract_correspondences(&alignments, &CorrespondenceConfig::default())?;
    assert_eq!(table.varieties(), &["french", "italian", "spanish"]);
    assert_eq!(table.total_cognates(), 5);

    // 1. Intervocalic dental lenition: French ∅ : Italian t : Spanish d (life, fate, stone).
    let dental = table
        .regular_entries()
        .into_iter()
        .find(|e| e.reflexes == vec![None, Some("t".to_owned()), Some("d".to_owned())])
        .ok_or("expected regular correspondence ∅ : t : d")?;
    assert_eq!(dental.count, 3);
    assert!(!dental.is_identity);
    let dental_ids: Vec<&str> = dental
        .occurrences
        .iter()
        .map(|occ| occ.cognate_id.as_str())
        .collect();
    assert_eq!(dental_ids, vec!["life", "fate", "stone"]);
    assert!(
        dental
            .occurrences
            .iter()
            .all(|occ| occ.position == WordPosition::Medial)
    );

    // 2. French /u/ fronting: French y : Italian u : Spanish u (wall, moon).
    let u_fronting = table
        .regular_entries()
        .into_iter()
        .find(|e| {
            e.reflexes
                == vec![
                    Some("y".to_owned()),
                    Some("u".to_owned()),
                    Some("u".to_owned()),
                ]
        })
        .ok_or("expected regular correspondence y : u : u")?;
    assert_eq!(u_fronting.count, 2);

    // 3. Final -a reduction: French ə : Italian a : Spanish a (life, fate, stone, moon).
    let final_a = table
        .regular_entries()
        .into_iter()
        .find(|e| {
            e.reflexes
                == vec![
                    Some("ə".to_owned()),
                    Some("a".to_owned()),
                    Some("a".to_owned()),
                ]
        })
        .ok_or("expected regular correspondence ə : a : a")?;
    assert_eq!(final_a.count, 4);
    assert!(
        final_a
            .occurrences
            .iter()
            .all(|occ| occ.position == WordPosition::Final)
    );

    Ok(())
}

#[test]
fn greek_cognates_separate_attic_ionic_raising_from_conditioned_alpha_purum()
-> Result<(), Box<dyn std::error::Error>> {
    let program = parse_program(PIE_TO_GREEK_DSL)?;
    let inv = &program.inventory;
    let weights = DistanceWeights::default();

    let raw_sets = [
        ("mother", "mˈeːteːr", "mˈaːteːr", "mˈeːteːr"),
        ("sign", "hˈeːma", "hˈaːma", "ˈeːma"),
        ("wall", "tekʰˈeːs", "tekʰˈaːs", "tekʰˈeːs"),
        ("region", "kʰˈoːraː", "kʰˈoːraː", "kʰˈoːreː"),
        ("heart", "kˈardiaː", "kˈardiaː", "kˈardieː"),
    ];

    let mut alignments = Vec::with_capacity(raw_sets.len());
    for (id, att, dor, ion) in raw_sets {
        let forms = BTreeMap::from([
            ("attic".to_owned(), tokenize_word(att, inv)?),
            ("doric".to_owned(), tokenize_word(dor, inv)?),
            ("ionic".to_owned(), tokenize_word(ion, inv)?),
        ]);
        alignments.push(align_cognates(&CognateSet::new(id, forms)?, &weights));
    }

    let table = extract_correspondences(
        &alignments,
        &CorrespondenceConfig {
            min_frequency: 2,
            include_identity: false,
        },
    )?;
    assert_eq!(table.varieties(), &["attic", "doric", "ionic"]);

    // General Attic-Ionic raising: attic eː : doric aː : ionic eː (mother, sign, wall).
    let raising = table
        .regular_entries()
        .into_iter()
        .find(|e| {
            e.reflexes
                == vec![
                    Some("eː".to_owned()),
                    Some("aː".to_owned()),
                    Some("eː".to_owned()),
                ]
        })
        .ok_or("expected regular correspondence eː : aː : eː")?;
    assert_eq!(raising.count, 3);

    // Attic alpha purum: attic aː : doric aː : ionic eː (region, heart), always after `r` or `i`.
    let alpha_purum = table
        .regular_entries()
        .into_iter()
        .find(|e| {
            e.reflexes
                == vec![
                    Some("aː".to_owned()),
                    Some("aː".to_owned()),
                    Some("eː".to_owned()),
                ]
        })
        .ok_or("expected regular correspondence aː : aː : eː")?;
    assert_eq!(alpha_purum.count, 2);
    for occ in &alpha_purum.occurrences {
        // Left neighbor in Attic (row 0) is either `r` or `i`.
        let attic_left = occ.contexts[0].left.as_deref();
        assert!(
            matches!(attic_left, Some("r" | "i")),
            "expected alpha purum conditioning context r/i, got {attic_left:?}"
        );
    }

    Ok(())
}

#[test]
fn verifies_root_intermediate_mismatched_and_stress_tolerant_proto_hypotheses()
-> Result<(), Box<dyn std::error::Error>> {
    let romance = parse_program(LATIN_TO_ROMANCE_DSL)?;
    let romance_tree = romance
        .dialect_tree
        .as_ref()
        .ok_or("expected romance dialect tree")?;
    let r_inv = &romance.inventory;

    // 1. Batch of exact Classical Latin proto-forms.
    let batch_hyps = vec![
        ProtoHypothesis::new(
            "life",
            tokenize_word("vˈiːtam", r_inv)?,
            None,
            BTreeMap::from([
                ("italian".to_owned(), tokenize_word("vˈita", r_inv)?),
                ("spanish".to_owned(), tokenize_word("vˈida", r_inv)?),
                ("french".to_owned(), tokenize_word("vˈiə", r_inv)?),
            ]),
        )?,
        ProtoHypothesis::new(
            "stone",
            tokenize_word("pˈetram", r_inv)?,
            None,
            BTreeMap::from([
                ("italian".to_owned(), tokenize_word("pjˈɛtra", r_inv)?),
                ("spanish".to_owned(), tokenize_word("pjˈedra", r_inv)?),
                ("french".to_owned(), tokenize_word("pjˈɛrə", r_inv)?),
            ]),
        )?,
        ProtoHypothesis::new(
            "fire",
            tokenize_word("fˈokum", r_inv)?,
            None,
            BTreeMap::from([
                ("italian".to_owned(), tokenize_word("fwˈɔko", r_inv)?),
                ("spanish".to_owned(), tokenize_word("fwˈego", r_inv)?),
                ("french".to_owned(), tokenize_word("fˈɔk", r_inv)?),
            ]),
        )?,
    ];
    let batch = verify_proto_batch(romance_tree, r_inv, &batch_hyps, &VerifyConfig::default())?;
    assert!(batch.all_matched());
    assert_eq!(batch.total_hypotheses, 3);
    assert_eq!(batch.matched_hypotheses, 3);
    assert_eq!(batch.total_reflexes, 9);
    assert_eq!(batch.matched_reflexes, 9);
    assert_eq!(batch.total_distance, 0);

    // 2. Intermediate proto-form at `western_romance` (`*pˈɛdra` -> ES `pjˈedra`, FR `pjˈɛrə`).
    let wr_hyp = ProtoHypothesis::new(
        "stone_wr",
        tokenize_word("pˈɛdra", r_inv)?,
        Some("western_romance".to_owned()),
        BTreeMap::from([
            ("spanish".to_owned(), tokenize_word("pjˈedra", r_inv)?),
            ("french".to_owned(), tokenize_word("pjˈɛrə", r_inv)?),
        ]),
    )?;
    let wr_ver = verify_proto(romance_tree, r_inv, &wr_hyp, &VerifyConfig::default())?;
    assert!(wr_ver.all_matched());
    assert_eq!(wr_ver.from_stage, "western_romance");

    // 3. Intermediate proto-form rejected when attested includes a non-descendant (`italian`).
    let bad_subtree = ProtoHypothesis::new(
        "wrong_subtree",
        tokenize_word("pˈɛdra", r_inv)?,
        Some("western_romance".to_owned()),
        BTreeMap::from([("italian".to_owned(), tokenize_word("pjˈɛtra", r_inv)?)]),
    )?;
    assert_eq!(
        verify_proto(romance_tree, r_inv, &bad_subtree, &VerifyConfig::default()),
        Err(ComparativeError::StageNotDescendant {
            from_stage: "western_romance".to_owned(),
            target_stage: "italian".to_owned(),
        })
    );

    // 4. Flawed proto-form `*vˈiːdam` matches Spanish/French but diverges from Italian `vˈita`.
    let flawed = ProtoHypothesis::new(
        "flawed_life",
        tokenize_word("vˈiːdam", r_inv)?,
        None,
        BTreeMap::from([
            ("italian".to_owned(), tokenize_word("vˈita", r_inv)?),
            ("spanish".to_owned(), tokenize_word("vˈida", r_inv)?),
            ("french".to_owned(), tokenize_word("vˈiə", r_inv)?),
        ]),
    )?;
    let flawed_ver = verify_proto(romance_tree, r_inv, &flawed, &VerifyConfig::default())?;
    assert!(!flawed_ver.all_matched());
    assert_eq!(flawed_ver.matched_count, 2);
    assert_eq!(flawed_ver.total_distance, 2);
    let it_cmp = flawed_ver
        .comparisons
        .get("italian")
        .ok_or("missing italian comparison")?;
    assert!(!it_cmp.exact_match);
    assert!(!it_cmp.segmental_match);
    assert_eq!(it_cmp.predicted.to_compact(), "vˈida");
    assert_eq!(it_cmp.attested.to_compact(), "vˈita");
    assert_eq!(it_cmp.distance, 2);
    assert_eq!(it_cmp.alignment.len(), 4);

    // 5. PIE-to-Greek intermediate `proto_greek` verification + `ignore_stress`.
    let greek = parse_program(PIE_TO_GREEK_DSL)?;
    let greek_tree = greek
        .dialect_tree
        .as_ref()
        .ok_or("expected greek dialect tree")?;
    let g_inv = &greek.inventory;

    let pgk_hyp = ProtoHypothesis::new(
        "region_pgk",
        tokenize_word("kʰˈoːraː", g_inv)?,
        Some("proto_greek".to_owned()),
        BTreeMap::from([
            ("attic".to_owned(), tokenize_word("kʰˈoːraː", g_inv)?),
            ("ionic".to_owned(), tokenize_word("kʰˈoːreː", g_inv)?),
            ("doric".to_owned(), tokenize_word("kʰoːrˈaː", g_inv)?),
        ]),
    )?;
    let strict_pgk = verify_proto(greek_tree, g_inv, &pgk_hyp, &VerifyConfig::default())?;
    assert!(!strict_pgk.all_matched());
    assert_eq!(strict_pgk.matched_count, 2);
    assert!(
        strict_pgk
            .comparisons
            .get("doric")
            .is_some_and(|c| !c.exact_match && c.segmental_match)
    );

    let lenient_pgk = verify_proto(
        greek_tree,
        g_inv,
        &pgk_hyp,
        &VerifyConfig {
            ignore_stress: true,
            ..VerifyConfig::default()
        },
    )?;
    assert!(lenient_pgk.all_matched());

    Ok(())
}

#[test]
fn reconstructs_romance_and_greek_proto_forms_guided_and_parsimony()
-> Result<(), Box<dyn std::error::Error>> {
    assert_eq!(MAX_RULE_VARIABLES, 4);

    // 1. Classical Latin -> Romance guided batch reconstruction on all 5 fixture cognates.
    let romance = parse_program(LATIN_TO_ROMANCE_DSL)?;
    let r_tree = romance
        .dialect_tree
        .as_ref()
        .ok_or("expected romance dialect tree")?;
    let r_inv = &romance.inventory;

    let romance_sets = vec![
        CognateSet::new(
            "life",
            BTreeMap::from([
                ("french".to_owned(), tokenize_word("vˈiə", r_inv)?),
                ("italian".to_owned(), tokenize_word("vˈita", r_inv)?),
                ("spanish".to_owned(), tokenize_word("vˈida", r_inv)?),
            ]),
        )?,
        CognateSet::new(
            "fate",
            BTreeMap::from([
                ("french".to_owned(), tokenize_word("fˈeə", r_inv)?),
                ("italian".to_owned(), tokenize_word("fˈata", r_inv)?),
                ("spanish".to_owned(), tokenize_word("hˈada", r_inv)?),
            ]),
        )?,
        CognateSet::new(
            "stone",
            BTreeMap::from([
                ("french".to_owned(), tokenize_word("pjˈɛrə", r_inv)?),
                ("italian".to_owned(), tokenize_word("pjˈɛtra", r_inv)?),
                ("spanish".to_owned(), tokenize_word("pjˈedra", r_inv)?),
            ]),
        )?,
        CognateSet::new(
            "wall",
            BTreeMap::from([
                ("french".to_owned(), tokenize_word("mˈyr", r_inv)?),
                ("italian".to_owned(), tokenize_word("mˈuro", r_inv)?),
                ("spanish".to_owned(), tokenize_word("mˈuro", r_inv)?),
            ]),
        )?,
        CognateSet::new(
            "moon",
            BTreeMap::from([
                ("french".to_owned(), tokenize_word("lˈynə", r_inv)?),
                ("italian".to_owned(), tokenize_word("lˈuna", r_inv)?),
                ("spanish".to_owned(), tokenize_word("lˈuna", r_inv)?),
            ]),
        )?,
    ];

    let guided = reconstruct_batch_guided(
        &romance_sets,
        r_tree,
        r_inv,
        None,
        &ReconstructConfig::default(),
    )?;
    assert_eq!(guided.total_sets, 5);
    assert_eq!(guided.exact_matches, 5);
    assert_eq!(guided.total_distance, 0);

    // `stone` specifically exercises guided refinement deleting shared diphthongal `j`.
    let stone_best = guided.results[2].best().ok_or("expected stone candidate")?;
    assert!(
        matches!(stone_best.proto.to_compact().as_str(), "pˈɛtra" | "pˈetra"),
        "unexpected reconstructed stone proto-form: {}",
        stone_best.proto.to_compact()
    );
    assert!(stone_best.refined);
    assert!(
        stone_best
            .verification
            .as_ref()
            .is_some_and(|v| v.all_matched() && v.total_distance == 0)
    );

    // Intermediate guided reconstruction at `western_romance` (`spanish` + `french`).
    let wr_stone = CognateSet::new(
        "stone_wr",
        BTreeMap::from([
            ("french".to_owned(), tokenize_word("pjˈɛrə", r_inv)?),
            ("spanish".to_owned(), tokenize_word("pjˈedra", r_inv)?),
        ]),
    )?;
    let wr_rec = reconstruct_guided(
        &wr_stone,
        r_tree,
        r_inv,
        Some("western_romance"),
        &ReconstructConfig::default(),
    )?;
    assert_eq!(wr_rec.from_stage.as_deref(), Some("western_romance"));
    let wr_best = wr_rec.best().ok_or("expected wr candidate")?;
    assert_eq!(wr_best.proto.to_compact(), "pˈɛdra");
    assert!(
        wr_best
            .verification
            .as_ref()
            .is_some_and(|v| v.all_matched())
    );

    // Non-descendant stage rejected cleanly.
    assert_eq!(
        reconstruct_guided(
            &romance_sets[0],
            r_tree,
            r_inv,
            Some("western_romance"),
            &ReconstructConfig::default(),
        ),
        Err(ComparativeError::StageNotDescendant {
            from_stage: "western_romance".to_owned(),
            target_stage: "italian".to_owned(),
        })
    );

    // Tree-agnostic parsimony batch runs deterministically without sound laws.
    let parsimony =
        reconstruct_batch_parsimony(&romance_sets, r_inv, &ReconstructConfig::default())?;
    assert_eq!(parsimony.total_sets, 5);
    assert_eq!(parsimony.exact_matches, 0);
    assert!(parsimony.results.iter().all(|r| r.best().is_some()));

    // 2. PIE -> Ancient Greek guided reconstruction (from `proto_greek` and from `pie`).
    let greek = parse_program(PIE_TO_GREEK_DSL)?;
    let g_tree = greek
        .dialect_tree
        .as_ref()
        .ok_or("expected greek dialect tree")?;
    let g_inv = &greek.inventory;

    let mother_set = CognateSet::new(
        "mother",
        BTreeMap::from([
            ("attic".to_owned(), tokenize_word("mˈeːteːr", g_inv)?),
            ("doric".to_owned(), tokenize_word("mˈaːteːr", g_inv)?),
            ("ionic".to_owned(), tokenize_word("mˈeːteːr", g_inv)?),
        ]),
    )?;
    let mother_rec = reconstruct_guided(
        &mother_set,
        g_tree,
        g_inv,
        Some("proto_greek"),
        &ReconstructConfig::default(),
    )?;
    let mother_best = mother_rec.best().ok_or("expected greek mother candidate")?;
    assert_eq!(mother_best.proto.to_compact(), "mˈaːteːr");
    assert!(
        mother_best
            .verification
            .as_ref()
            .is_some_and(|v| v.all_matched() && v.total_distance == 0)
    );

    // Also test guided reconstruction from the `pie` root (exercises initial `s > h` and
    // Attic-Ionic `aː > eː` + Ionic psilosis `h > ∅`).
    let sign_set = CognateSet::new(
        "sign",
        BTreeMap::from([
            ("attic".to_owned(), tokenize_word("hˈeːma", g_inv)?),
            ("doric".to_owned(), tokenize_word("hˈaːma", g_inv)?),
            ("ionic".to_owned(), tokenize_word("ˈeːma", g_inv)?),
        ]),
    )?;
    let sign_rec = reconstruct_guided(
        &sign_set,
        g_tree,
        g_inv,
        None,
        &ReconstructConfig::default(),
    )?;
    assert_eq!(sign_rec.from_stage.as_deref(), Some("pie"));
    let sign_best = sign_rec.best().ok_or("expected pie sign candidate")?;
    assert!(
        sign_best
            .verification
            .as_ref()
            .is_some_and(|v| v.all_matched() && v.total_distance == 0)
    );

    // Parsimony on `region` (`kʰˈoːraː` / `kʰˈoːraː` / `kʰˈoːreː`) reconstructs `kʰˈoːraː`.
    let region_set = CognateSet::new(
        "region",
        BTreeMap::from([
            ("attic".to_owned(), tokenize_word("kʰˈoːraː", g_inv)?),
            ("doric".to_owned(), tokenize_word("kʰˈoːraː", g_inv)?),
            ("ionic".to_owned(), tokenize_word("kʰˈoːreː", g_inv)?),
        ]),
    )?;
    let region_pars = reconstruct_parsimony(&region_set, g_inv, &ReconstructConfig::default())?;
    assert_eq!(
        region_pars.best().map(|c| c.proto.to_compact()).as_deref(),
        Some("kʰˈoːraː")
    );

    Ok(())
}
