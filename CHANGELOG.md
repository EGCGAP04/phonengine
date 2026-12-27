# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.5.0] - 2026-12-27

Fifth release of PhonEngine covering Milestone 8 (`M8: Syllable structure and prosodic phonology`) and pre-M8 hardening: deterministic on-demand Maximal Onset syllabification, `.` syllable boundary contexts, syllable openness/weight predicates, contextual DSL `syllable { ... }` blocks, standard-rule prosodic stress assignment (Classical Latin penultimate stress law), cumulative alpha-variable DP state/CPU budgeting, and independent MSRV `1.88` CI verification.

### Added

- Milestone 8 specification in `SPEC.md` defining on-demand deterministic Maximal Onset syllabification (`src/phonology/syllable.rs`), `ContextElement::SyllableBoundary` (`.`), `SyllableMatch` openness/weight predicates, `apply_rule_with_syllables` / `derive_with_syllables` / `DialectTree::with_syllable_config`, the contextual DSL `syllable { ... }` block and syllable predicates, geminate consonant representation guidance, `.` identifier reservation, and standard-rule prosodic stress assignment examples.
- `std`-only deterministic on-demand syllabification in `src/phonology/syllable.rs` (`sonority_rank`, `SyllableWeight`, `SyllableMatch`, `OnsetSlot`, `SyllableConfig`, `Syllable`, `WordSyllables`, `syllabify`) and engine integration in `src/engine/` (`ContextElement::SyllableBoundary`, `ConstrainedPattern::syllable`, `Rule::uses_syllables`, `apply_rule_with_syllables`, `derive_with_syllables`, dynamic re-syllabification in directional modes, and `DialectTree::with_syllable_config` / `syllable_config`), re-exported from `src/lib.rs`.
- DSL support for Milestone 8 in `src/dsl/` (`syllable { onset: ...; coda_weight: heavy | light }` top-level block, standalone `.` syllable boundary contexts preserving `.` inside identifiers, `+open`/`-open`/`+closed`/`-closed`/`+heavy`/`-heavy`/`+light`/`-light` and `syllable=open|closed|heavy|light` predicates, `Program::syllable_config`, and `DslErrorKind` diagnostics), flat-program syllable wiring in `src/cli/mod.rs`, and the external integration suite `tests/syllables.rs` (including the full Classical Latin penultimate stress law, Romance open-syllable acceptance checks, and non-default `syllable` CLI coverage across `run`, `trace`, `compare`, `verify`, and `reconstruct`).
- Independent `MSRV check (1.88)` GitHub Actions job (`cargo +1.88.0 check --locked`) in `.github/workflows/ci.yml` without modifying the required `Build and test` job.
- Regression and mutation-killing tests covering French/Italian open/closed syllable, hiatus, and word-final outcomes (`tˈestam`, `fˈestam`, `pˈastam`, `pˈatrem`, `mˈatrem`, `kˈaptam`, `jˈam`, `kˈausam`, `mˈeum`, `dˈeum`) in `tests/examples.rs` and `tests/syllables.rs`, all five previously uncovered Milestone 7 reconstruction/engine behaviors, cumulative DP state/CPU budgeting across branches and left bindings, default/custom onset boundaries, onset/coda `SyllableMatch`, directional re-syllabification (including `0 -> 1` insertions and 0-to-1 syllable transitions), root-stage `DialectTree` custom `SyllableConfig`, all 12 DSL syllable predicate polarities, and contextual `syllable` identifiers.
- Opened GitHub milestones `M9: Phonological analysis and CLI ergonomics`, `M10: Morphological boundaries, lexical strata, and borrowing`, `M11: Phylogenetic tree inference and sound-law discovery`, and `M12: Visual interactive interface`.

### Changed

- **Breaking API / DSL changes (`0.x` minor bump)**:
  - Added enum variant `ContextElement::SyllableBoundary` (breaking for exhaustive `match` expressions outside the crate).
  - Added public struct fields `ConstrainedPattern::syllable: SyllableMatch` and `dsl::Program::syllable_config: SyllableConfig`.
  - Added `DslErrorKind` variants (`SyllableInSegmentDecl`, `SyllableInReplacement`, `DuplicateSyllableConfig`, `EmptySyllableConfig`, `UnknownSyllableDirective`, `DuplicateSyllableDirective`).
  - Reserved standalone `.` for syllable boundaries in the DSL, rejecting `segment .` and `class .` declarations with a positioned `DslErrorKind::UnexpectedToken`.
- Rewrote the four open-syllable rules in `examples/latin_to_romance.phon` (`italian::open_e_diph`, `italian::open_o_diph`, `french::open_e_diph`, `french::tonic_free_a_raising`) using `syllable { onset: C | O L }` and `/ _ . C` (preserving pre-consonantal open-syllable behavior across hiatus and word-final stressed vowels).
- Tightened `MAX_CONTEXT_STATES` in `src/engine/applier.rs` from a per-layer cap to a cumulative DP state budget across each `match_environments` evaluation—also charging `env.right.len()` states for every left-context alpha-variable binding after the first even when the right context takes the fast path—so both CPU and memory remain strictly bounded, and updated `SPEC.md` accordingly.
- Clarified in `SPEC.md` that guided reconstruction is a bounded deterministic heuristic that does not guarantee the global optimum (keeping total daughter loss as an example), that geminate consonants should be represented as two consecutive segments when heterosyllabic closure/weight matters, and that Maximal Onset uses onset templates or the default obstruent+liquid policy (with `sonority_rank` exposed as a helper).
- Updated stale diagnostics and rustdocs across `src/engine/` and `src/dsl/` (`RuleError::UnconstrainedInsertion`, `DslErrorKind::FeaturesOnNonFeaturePattern`, `Pattern::Constrained`, `Program`, `Program::validate_against`, and `parse_context_branch`).
- Bumped crate version to `0.5.0` in `Cargo.toml` / `Cargo.lock` and updated `SPEC.md`, `README.md`, `AGENTS.md`, and `.github/ISSUE_TEMPLATE/*.yml` for Milestone 8 completion and Milestones 9–12.

### Fixed

- Fixed French open/closed syllable ordering and contexts in `examples/latin_to_romance.phon` by moving `tonic_free_a_raising` before `pt_simplification` and `preconsonantal_s_loss` (preventing closed-syllable `/a/` in `kˈaptam` / `rˈapta` / `pˈastam` from raising to `e`).
- Fixed DSL parser diagnostics for `[syllable=-open]` / `[syllable=-α]` (returning `DslErrorKind::InvalidFeatureValue` instead of `UnknownFeature("syllable")`) and for alpha variables inside `syllable { onset: [...] }` (identifying the alpha variable rather than printing the intrinsic feature name).
- Fixed a flaky `BrokenPipe` panic in `tests/cli.rs` (`run_cli`) under parallel load when error-path CLI invocations exit before draining `stdin`.

## [0.4.0] - 2026-12-23

Fourth release of PhonEngine covering Milestone 7 (`M7: Automated proto-form reconstruction`): deterministic tree-agnostic and `DialectTree`-guided automated proto-form reconstruction, ancestor-only partial tree derivation, bounded alpha-variable context matching, the `reconstruct` CLI subcommand, and deferred CLI/comparative improvements.

### Added

- Milestone 7 specification in `SPEC.md` defining automated proto-form reconstruction (`src/comparative/reconstruct.rs` with flat-centroid and exact integer Sankoff phylogenetic parsimony, deterministic stress voting, bounded beam candidate generation, `DialectTree`-guided verification and bounded 1-edit local refinement tolerant of per-candidate `EngineError`s, and `ComparativeError` extensions), partial ancestor-only derivation (`DialectTree::derive_stages`, `EngineError::StageNotDescendant`), the `MAX_RULE_VARIABLES` / `MAX_CONTEXT_STATES` bounds (`RuleError::TooManyVariables`, `EngineError::ContextStateLimitExceeded`), the `reconstruct` CLI subcommand (supporting both TSV tables and positional forms with `text`/`markdown`/`json` export), and deferred CLI quality-of-life improvements (#7–#12).
- `MAX_RULE_VARIABLES` (`4`), `RuleError::TooManyVariables`, `MAX_CONTEXT_STATES` (`4_096`), and `EngineError::ContextStateLimitExceeded` in `src/engine/` to strictly cap distinct alpha variables and DP binding states per context layer even on untrusted rules with multi-valued enum variables.
- `DialectTree::derive_stages` and `EngineError::StageNotDescendant` in `src/engine/dialect.rs` unifying internal tree traversal with `derive_tree` and `derive_from_stage`, and updated `verify_proto` to derive only ancestor paths of attested stages.
- `std`-only automated proto-form reconstruction in `src/comparative/reconstruct.rs` (`ReconstructConfig`, `ColumnCandidate`, `ColumnReconstruction`, `ReconstructedCandidate`, `ProtoReconstruction`, `BatchReconstruction`, `reconstruct_parsimony`, `reconstruct_guided`, `reconstruct_batch_parsimony`, `reconstruct_batch_guided`, plus `ComparativeError::EmptyInventory` and `ComparativeError::InvalidReconstructConfig`), re-exported from `src/lib.rs`, with unit tests and integration tests against the Romance and Greek historical grammars in `tests/comparative.rs`.
- CLI `reconstruct` subcommand in `src/cli/` supporting guided `DialectTree` reconstruction and tree-agnostic `--no-rules` parsimony, both TSV tables (`-c`/`--cognates` or `stdin`) and positional forms (`STAGE=WORD` or unlabeled), `--from-stage`, `--top`, `--no-refine`, `--ignore-stress`, `--spaced`, deterministic `text`/`markdown`/`json` export, `CliError` extensions (`ReconstructGuidedOnlyOption`, `InvalidReconstructInput`, `InsufficientReconstructForms`), guided TSV header stage validation, end-to-end tests in `tests/cli.rs`, and updated `README.md` documentation.

### Changed

- Updated `compare` to derive only ancestor paths of the selected stages via `DialectTree::derive_stages` so broken unrequested branches do not abort comparison.
- Zero-padded unlabeled positional variety labels (`w01`..`w10`) in `align` and parsimony `reconstruct` to preserve numeric ordering in `BTreeMap`.
- Surfaced explicit `stress mismatch` status in `verify` `text` and `markdown` outputs when predicted and attested forms match segmentally but differ in prosodic stress (changing the `verify` Markdown `Match` column values from `yes`/`no` to `ok`, `stress mismatch`, and `mismatch`).
- Ignored zero-width combining diacritics when measuring visual column widths in aligned `text` tables (`compare`, `align`, `correspondences`, `verify`).
- Supported `-w -` / `--words -` for reading words from `stdin` (with `CliError::StdinConflict` checks), handled `ErrorKind::BrokenPipe` on `stdout` cleanly with exit code `0`, and deduplicated `stdin`/file source reading helpers in `src/cli/mod.rs`.
- Refined `reconstruct_parsimony` to prefer longer proto-forms on cost ties and never return an empty proto-form when input forms contain segments; prevented guided substitution refinement from transferring stress from syllabic segments onto non-syllabic replacements; unified guided `parsimony_cost` across beam and refined candidates; and surfaced discarded candidate counts in `reconstruct` Markdown output with proper singular/plural wording.
- Bumped crate version to `0.4.0` in `Cargo.toml` / `Cargo.lock` and marked Milestone 7 completed in `SPEC.md`, `README.md`, `AGENTS.md`, and `.github/ISSUE_TEMPLATE/*.yml`.

## [0.3.0] - 2026-12-23

Third release of PhonEngine covering Milestone 6 (`M6: Comparative reconstruction`): exact integer phonological distance over `FeatureBundle`, deterministic pairwise and progressive multiple cognate alignment, regular sound-correspondence tables, proto-form verification against a `DialectTree`, and the `align`, `correspondences`, and `verify` CLI subcommands.

### Added

- Milestone 6 specification in `SPEC.md` defining the `std`-only `src/comparative/` module (exact integer feature distance over `FeatureBundle`, deterministic pairwise Needleman-Wunsch and progressive Sum-of-Pairs multiple cognate alignment, regular sound-correspondence tables, proto-form verification against a `DialectTree` with `derive_from_stage` and optional `ignore_stress`, and `ComparativeError`) plus the CLI subcommands `align`, `correspondences`, and `verify` (with TSV input tables, deterministic `text`/`markdown`/`json` formats, `--check`, and `CliError` extensions).
- `DialectTree::derive_from_stage` in `src/engine/dialect.rs` to derive intermediate proto-forms across strict descendants without re-applying the starting stage's own rules.
- `std`-only comparative reconstruction module (`src/comparative/`, re-exported from `src/lib.rs`) implementing exact integer phonological distance (`DistanceWeights`, `manner_distance`, `feature_distance`, `segment_distance`), deterministic Needleman-Wunsch pairwise alignment (`align_pair`), float-free `u128` UPGMA + exact Sum-of-Pairs progressive multiple alignment (`CognateSet`, `MultiAlignment`, `align_cognates`), regular sound-correspondence table extraction (`CorrespondenceTable`, `extract_correspondences`), proto-form verification against a `DialectTree` (`ProtoHypothesis`, `VerifyConfig`, `verify_proto`, `verify_proto_batch`), `ComparativeError`, unit tests, and external integration tests (`tests/comparative.rs`) against the bundled Romance and Greek historical grammars.
- Comparative CLI subcommands (`align`, `correspondences`, `verify`) in `src/cli/` supporting positional forms and UTF-8 TSV cognates/hypotheses tables, `--min-freq`, `--no-identity`, `--from-stage`, `--ignore-stress`, `--check` exit-code semantics, deterministic `text`/`markdown`/`json` export, extended `CliError` variants, bundled comparative fixtures (`tests/fixtures/romance_cognates.tsv`, `tests/fixtures/greek_hypotheses.tsv`), and end-to-end binary tests in `tests/cli.rs`.
- Opened GitHub milestones `M7: Automated proto-form reconstruction` and `M8: Syllable structure and prosodic phonology`, and added edge-case regression tests from the Milestone 6 audit (4-variety UPGMA cluster merges and empty words, `ComparativeError::Engine` propagation in `verify_proto`, and `verify --check -o <PATH>` with CRLF / omitted trailing stage cells).

### Changed

- Hardened comparative CLI input validation (`align`, `correspondences`, `verify`): rejected empty/`-` lexical forms in cognates tables, empty/`-` `proto` cells and positional `align` forms, duplicate row IDs, header-only TSV tables (preventing false passes on `verify --check`), and unknown stage columns in `verify` headers even when all cells are omitted, reporting file, line, and column diagnostics via `CliError::InvalidTable`.
- Updated `README.md` (CLI usage examples, comparative TSV table formats, Project structure tree, and Roadmap), CLI `--help` descriptions, `tests/fixtures/golden_mvp.tsv` trailing newline, and `SPEC.md` (marking Milestone 6 completed, documenting strict TSV validation and `align` / `derive_from_stage` / distance / DSL example clarifications, and listing planned Milestones 7 and 8).
- Bumped crate version to `0.3.0` in `Cargo.toml` / `Cargo.lock` and updated `AGENTS.md` (including the new `comparative` area label) and `.github/ISSUE_TEMPLATE/*.yml` for Milestone 6 closure and Milestones 7–8.

## [0.2.0] - 2026-11-27

Second release of PhonEngine covering Milestone 5 (`M5: Phonological expressiveness`): prosodic stress constraints and mutations, alpha feature assimilation/dissimilation variables, multi-context/optional environments, and real-world historical grammar examples.

### Added

- Milestone 5 specification in `SPEC.md` defining stress-aware rule patterns and mutations (`StressMatch`, `StressUpdate`, `LiteralStress`), alpha feature assimilation/dissimilation variables (`FeatureDomain`, `FeatureField`, `VarPolarity`, `FeatureVar`, `FeatureVarValue`, `VarBindings`), multi-context `|` environments, optional `(X)` context elements, and planned `examples/` historical grammars.
- Prosodic stress matching/mutations (`StressMatch`, `StressUpdate`, `LiteralStress`) and alpha feature variable types (`FeatureDomain`, `FeatureField`, `VarPolarity`, `FeatureVar`, `FeatureVarValue`, `VarBindings`) in `src/phonology/pattern.rs` and `src/lib.rs`.
- Multi-context disjunctive `Environment`s (`Rule::with_environments`), `ContextElement::Optional`, `Pattern::Constrained` / `ConstrainedPattern` / `PatternBase`, `SegmentMutation`, `ReplacementItem::LiteralWithStress`, extended `RuleError` static validation, and deterministic closest-to-focus variable-binding DP matching in `src/engine/`.
- DSL lexer, parser, and diagnostic support (`TokenKind::Pipe`, `StressInSegmentDecl`, `VariableInSegmentDecl`, `FeaturesOnNonFeaturePattern`, `FeaturesOnLiteralReplacement`) for prosodic stress specs, Greek and `@` alpha variables, postfix `[...]` modifiers, multi-context `|` branches, and optional `(<pattern>)` context elements in `src/dsl/`.
- Historical dialect-tree grammar examples (`examples/latin_to_romance.phon` and `examples/pie_to_greek.phon`) and integration tests (`tests/examples.rs`) covering golden derivations and CLI invocation across all Milestone 5 features.
- Opened GitHub milestone `M6: Comparative reconstruction` and updated `.github/ISSUE_TEMPLATE/*.yml`, `AGENTS.md`, and `README.md` for `M5` completion and `v0.2.0`.

### Changed

- Minor post-`v0.1.0` documentation wording cleanups in `README.md` and `SPEC.md`, plus rustdoc and `SPEC.md` alignment updates on `apply_rule`, `LiteralStress::Inherit`, `RuleError::UnconstrainedInsertion`, and `Program::validate_against`.
- Updated `README.md` CLI usage examples to run against the bundled `examples/*.phon` grammars, updated the Project structure tree, and marked Milestone 5 completed in `README.md` and `SPEC.md`.
- Bumped crate version to `0.2.0` in `Cargo.toml` / `Cargo.lock` and closed Milestone 5 in `AGENTS.md` and `.github/ISSUE_TEMPLATE/*.yml`.

## [0.1.0] - 2026-11-27

First release of PhonEngine: deterministic phonological evolution and comparative reconstruction library and CLI in Rust (Milestones 0–4).

### Added

- **Repository setup and governance**: GitHub Actions CI (`Build and test`: `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`), CodeQL, Dependabot (grouped Cargo and GitHub Actions updates), MSRV `1.88` in `Cargo.toml`, MIT `LICENSE`, `SECURITY.md`, `.editorconfig`, `.gitattributes`, issue forms, and pull request template.
- **Phonological model (`src/phonology/`)**:
  - `Copy`/`Eq`/`Ord` feature enums (`Manner`, `Place`, `Height`, `Backness`, `Stress` with `ipa_marker` / `from_ipa_marker`) and `FeatureBundle`.
  - Explicit feature queries and mutations (`FieldMatch`, `FieldUpdate`, `FeaturePattern`, `FeatureMutation`).
  - `Segment` (keeping `Stress` outside `FeatureBundle`) and `Word` (`from_spaced`, `to_spaced`, `to_compact`, `Display`) with reversible stress-marker formatting.
  - Strictly bijective `Inventory` backed by `BTreeMap` with `InventoryError`.
- **Rule engine and dialect trees (`src/engine/`)**:
  - Validated `Rule` (`RuleError::EmptyId`, `RuleError::UnconstrainedInsertion`, `RuleError::InvalidSourceIndex`, `RuleError::MisplacedWordBoundary`) supporting `Pattern` (literal, feature bundle, `NaturalClass`), general $N \to M$ `ReplacementItem` rewrites with positional stress inheritance, and `ContextElement` (`WordBoundary`, `Segment`, and $O(|word| \cdot |context|)$ `ZeroOrMore`).
  - Pure `apply_rule` and `derive` supporting `ApplicationMode::Simultaneous`, `LeftToRight`, and `RightToLeft`, returning immutable `DerivationTrace`s omitting vacuous steps.
  - Chronological `DialectNode` / `DialectTree` (`DialectError`, `StageTrace`, `DialectTrace`, `TreeDerivation`) with shared-ancestor reuse and `EngineError` carrying failing `rule_id` and `StageFailed` stage context.
- **DSL parser and maximal-munch tokenizer (`src/dsl/`)**:
  - Unicode-aware `lex` (with leading UTF-8 BOM handling) and manual recursive-descent `parse_program` supporting `segment`, `class`, `rule` (with 1-based `$k` references), and `stage` dialect-tree declarations.
  - Automatic symbol validation (`Program::validate_against`) with `Span`-positioned diagnostics (`DslError`, `DslErrorKind` including `ClassUsedBeforeDeclaration`, `FocusInsideIdentifier`, `MixedTopLevelRulesAndStages`, `InvalidDialectTree`).
  - Greedy maximal-munch `tokenize_word` with IPA stress markers (`ˈ`/`ˌ`) attached to the next syllabic segment and positioned `TokenizeError`.
- **CLI and export formats (`src/cli/`, `src/main.rs`)**:
  - `clap`-derived `run`, `trace`, and `compare` subcommands supporting positional words, `--words <PATH>` (stripping leading UTF-8 BOM and skipping blank/`//`/`#` lines), `stdin` rules (`-`) or words, `--spaced`, `--stage`, `--stages`, `-f <text|markdown|json>`, and `-o <PATH>`.
  - Deterministic hand-written RFC 8259 JSON formatter, GFM Markdown tables, and column-aligned plain-text comparison tables (zero `serde` dependencies).
  - `CliError` with path/stream context (`Io`, `Dsl`, `EmptyInventory`, `Tokenize`, `SpacedParse`, `Engine`, `MissingStage`, `UnexpectedStage`, `CompareRequiresDialectTree`, `DuplicateStageSelection`, `UnknownStage`, `StdinConflict`) and exit codes `0`, `1`, and `2`.
- **Test suites**: unit tests across all public modules plus external integration suites in `tests/golden_mvp.rs`, `tests/dsl_mvp.rs`, `tests/dialect_tree.rs`, and `tests/cli.rs`.

[Unreleased]: https://github.com/EGCGAP04/phonengine/compare/v0.5.0...HEAD
[0.5.0]: https://github.com/EGCGAP04/phonengine/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/EGCGAP04/phonengine/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/EGCGAP04/phonengine/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/EGCGAP04/phonengine/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/EGCGAP04/phonengine/releases/tag/v0.1.0
