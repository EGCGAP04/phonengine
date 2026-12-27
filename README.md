# PhonEngine

Deterministic phonological evolution and comparative reconstruction engine written in Rust. Models how a proto-language evolves step by step through ordered sound laws into descendant dialects.

## Design principles

- **Segment-based representation**: words are modeled as `Vec<Segment>` (separating intrinsic phonological features from prosodic stress), never manipulated as raw text.
- **General N -> M rules**: supports deletion (`1 -> 0`), epenthesis (`0 -> 1`), diphthongization (`1 -> 2`), compensatory lengthening (`2 -> 1`), and metathesis (`2 -> 2`).
- **Noise-free traceability**: every derivation produces an immutable `DerivationTrace` recording only steps where the word actually changed.
- **Strict determinism**: core structures and serialization rely exclusively on `BTreeMap`, `BTreeSet`, and `Vec` (never `HashMap` or `HashSet`).
- **`std`-only core**: `phonology`, `engine`, `dsl`, and `comparative` depend solely on the Rust standard library. External crates are restricted to `clap` in the CLI (`src/cli/`).

See [`SPEC.md`](SPEC.md) for the full technical specification.

## Commands

Requires Rust 1.88 or later (the `rust-version` declared in `Cargo.toml`).

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

### CLI usage

```bash
# Derive words through a target dialect stage
cargo run -- run examples/latin_to_romance.phon --stage spanish pˈetram skˈolam fˈokum
cargo run -- run examples/pie_to_greek.phon --stage attic -f json gʰˈoːraː sˈaːma

# Trace every non-vacuous step (supports --spaced and Markdown export)
cargo run -- trace examples/latin_to_romance.phon --stage french --spaced -f markdown "p ˈe t r a m"

# Compare outcomes across leaf dialects or explicit stages
cargo run -- compare examples/latin_to_romance.phon pˈetram skˈolam sˈeptem
cargo run -- compare examples/pie_to_greek.phon --stages attic,ionic,doric sˈaːma gˈenesos bʰˈeronti

# Align cognate forms and extract regular sound correspondences
cargo run -- align examples/latin_to_romance.phon italian=vˈita spanish=vˈida french=vˈiə
cargo run -- correspondences examples/latin_to_romance.phon tests/fixtures/romance_cognates.tsv --no-identity

# Verify proto-form hypotheses against a dialect tree
cargo run -- verify examples/pie_to_greek.phon tests/fixtures/greek_hypotheses.tsv --check

# Reconstruct candidate proto-forms (guided by dialect tree or tree-agnostic with --no-rules)
cargo run -- reconstruct examples/latin_to_romance.phon --cognates tests/fixtures/romance_cognates.tsv
cargo run -- reconstruct examples/latin_to_romance.phon --from-stage western_romance french=pjˈɛrə spanish=pjˈedra
cargo run -- reconstruct examples/latin_to_romance.phon --no-rules vˈiə vˈita vˈida
```

### Comparative TSV table formats

`align --cognates`, `correspondences`, `verify`, and `reconstruct --cognates` read UTF-8 tab-separated (`.tsv`) tables (or `-` for `stdin`). A leading UTF-8 BOM is stripped, blank lines and `#`/`//` comment lines are ignored, every table must contain a header and at least one data row, and row IDs must be non-empty and unique:

- **Cognates table** (`align --cognates`, `correspondences`, `reconstruct --cognates`): header `id<TAB><var1><TAB><var2>[<TAB><var3>...]`. Every variety cell must be non-empty and not `-` (missing lexical items are rejected rather than treated as phonological elision). In guided `reconstruct` mode (when `<RULES>` defines a dialect tree and `--no-rules` is not set), every variety column in the header must match a stage in the dialect tree under `--from-stage`. In `reconstruct` output, `distance` is the summed verification alignment distance between predicted and attested reflexes, `parsimony` is the summed pairwise feature distance from the candidate proto-form directly to the attested reflexes, and `refined` marks candidates discovered by bounded 1-edit local refinement beyond the initial beam.
  ```tsv
  id	french	italian	spanish
  life	vˈiə	vˈita	vˈida
  fate	fˈeə	fˈata	hˈada
  ```
- **Hypotheses table** (`verify`): header `id<TAB>proto<TAB><stage1>[<TAB><stage2>...]`, where every stage column must exist in the dialect tree. `proto` must be non-empty; in stage columns, an empty cell or `-` omits that stage for that row (at least one stage must be attested per row).
  ```tsv
  id	proto	attic	ionic	doric
  region	gʰˈoːraː	kʰˈoːraː	kʰˈoːreː	-
  ```

## Project structure

```text
.
├── .editorconfig
├── .gitattributes
├── .github/
│   ├── ISSUE_TEMPLATE/
│   │   ├── bug.yml
│   │   ├── chore.yml
│   │   ├── config.yml
│   │   ├── docs.yml
│   │   ├── feature.yml
│   │   └── refactor.yml
│   ├── dependabot.yml
│   ├── pull_request_template.md
│   └── workflows/
│       └── ci.yml
├── .gitignore
├── AGENTS.md
├── CHANGELOG.md
├── Cargo.lock
├── Cargo.toml
├── LICENSE
├── README.md
├── SECURITY.md
├── SPEC.md
├── clippy.toml
├── examples/
│   ├── latin_to_romance.phon
│   └── pie_to_greek.phon
├── src/
│   ├── cli/
│   │   ├── args.rs
│   │   ├── error.rs
│   │   ├── format.rs
│   │   └── mod.rs
│   ├── comparative/
│   │   ├── align.rs
│   │   ├── correspondence.rs
│   │   ├── distance.rs
│   │   ├── error.rs
│   │   ├── mod.rs
│   │   ├── reconstruct.rs
│   │   └── verify.rs
│   ├── dsl/
│   │   ├── error.rs
│   │   ├── lexer.rs
│   │   ├── mod.rs
│   │   ├── parser.rs
│   │   └── tokenizer.rs
│   ├── engine/
│   │   ├── applier.rs
│   │   ├── dialect.rs
│   │   ├── error.rs
│   │   ├── mod.rs
│   │   ├── rule.rs
│   │   └── trace.rs
│   ├── lib.rs
│   ├── main.rs
│   └── phonology/
│       ├── features.rs
│       ├── inventory.rs
│       ├── mod.rs
│       ├── pattern.rs
│       ├── segment.rs
│       └── syllable.rs
└── tests/
    ├── cli.rs
    ├── comparative.rs
    ├── dialect_tree.rs
    ├── dsl_mvp.rs
    ├── examples.rs
    ├── fixtures/
    │   ├── golden_mvp.tsv
    │   ├── greek_hypotheses.tsv
    │   └── romance_cognates.tsv
    ├── golden_mvp.rs
    └── syllables.rs
```

## Roadmap

- [x] **M0**: Repository setup (CI, templates, license, and base documentation).
- [x] **M1**: Core phonology (`src/phonology/`) and rule engine (`src/engine/`) with golden MVP tests.
- [x] **M2**: DSL lexer/parser (`src/dsl/`) and maximal-munch tokenizer.
- [x] **M3**: Dialect trees, chronological stages, directional modes, and non-local contexts.
- [x] **M4**: CLI (`src/cli/`) with `clap` and Markdown/JSON export.
- [x] **M5**: Phonological expressiveness (stress-aware rules, alpha feature variables, multi-context/optional environments, and historical grammar examples).
- [x] **M6**: Comparative reconstruction (feature-based cognate alignment, sound correspondence tables, and proto-form verification).
- [x] **M7**: Automated proto-form reconstruction (feature-based proto-segment inference, ranked `*proto` candidates verified against `DialectTree`, and CLI `reconstruct`).
- [x] **M8**: Syllable structure and prosodic phonology (Maximal Onset syllabification, syllable boundary contexts, syllable weight queries, and stress assignment rules).
- [ ] **M9**: Phonological analysis and CLI ergonomics (`syllabify` subcommand, feeding/bleeding rule-interaction analysis, enhanced DSL diagnostics, and prosodic examples).
- [ ] **M10**: Morphological boundaries, lexical strata, and borrowing (morpheme boundaries `+`, lexical exceptions, and loanword strata in `DialectTree`).
- [ ] **M11**: Phylogenetic tree inference and sound-law discovery (dialect tree inference from cognates, sound-law induction from correspondences, and enhanced reconstruction).
- [ ] **M12**: Visual interactive interface (separate workspace crate/frontend keeping the core `std`-only: dialect tree explorer, derivation/syllable visualizer, comparative tables, and live DSL playground).

## License

[MIT](LICENSE)
