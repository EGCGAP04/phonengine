//! Deterministic on-demand syllable structure, sonority ranking, Maximal Onset syllabification,
//! and syllable openness/weight predicates.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use super::features::{FeatureBundle, Manner, Place};
use super::pattern::FeaturePattern;
use super::segment::{Segment, Word};

/// Phonological weight classification of a [`Syllable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SyllableWeight {
    /// Light (monomoraic) syllable: short nucleus and no weight-bearing coda.
    Light,
    /// Heavy (bimoraic/polymoraic) syllable: long nucleus or weight-bearing coda.
    Heavy,
}

impl fmt::Display for SyllableWeight {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Light => "light",
            Self::Heavy => "heavy",
        };
        f.write_str(label)
    }
}

/// Predicate constraining the openness and/or weight of the syllable containing a matched segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct SyllableMatch {
    /// `Some(true)` matches open syllables (empty coda); `Some(false)` matches closed syllables.
    pub open: Option<bool>,
    /// Optional syllable weight constraint (`Light` or `Heavy`).
    pub weight: Option<SyllableWeight>,
}

impl SyllableMatch {
    /// Creates an unconstrained [`SyllableMatch`] that matches any segment regardless of syllable.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            open: None,
            weight: None,
        }
    }

    /// Constrains whether the segment's syllable must be open (`true`) or closed (`false`).
    #[must_use]
    pub const fn with_open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Constrains the weight of the segment's syllable.
    #[must_use]
    pub const fn with_weight(mut self, weight: SyllableWeight) -> Self {
        self.weight = Some(weight);
        self
    }

    /// Returns `true` if no syllable openness or weight constraint is active.
    #[must_use]
    pub const fn is_any(&self) -> bool {
        self.open.is_none() && self.weight.is_none()
    }

    /// Evaluates this predicate against the segment's containing [`Syllable`].
    ///
    /// When [`is_any`](Self::is_any) is `true`, always returns `true`. Otherwise requires
    /// `Some(syllable)` satisfying every active constraint.
    #[must_use]
    pub fn matches(&self, syllable: Option<&Syllable>) -> bool {
        if self.is_any() {
            return true;
        }
        let Some(syl) = syllable else {
            return false;
        };
        self.open.is_none_or(|want_open| syl.is_open() == want_open)
            && self
                .weight
                .is_none_or(|want_weight| syl.weight == want_weight)
    }
}

/// Single segment slot matcher inside a legal onset template of [`SyllableConfig`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum OnsetSlot {
    /// Exact match on `segment.symbol`.
    Literal(String),
    /// Intrinsic feature-bundle pattern match.
    Features(FeaturePattern),
    /// Membership in a deterministic set of segment symbols (e.g. expanded from a natural class).
    Class(BTreeSet<String>),
}

impl OnsetSlot {
    /// Returns `true` if `segment` matches this onset slot.
    #[must_use]
    pub fn matches(&self, segment: &Segment) -> bool {
        match self {
            Self::Literal(symbol) => segment.symbol == *symbol,
            Self::Features(pattern) => pattern.matches(&segment.bundle),
            Self::Class(members) => members.contains(&segment.symbol),
        }
    }
}

/// Configuration controlling Maximal Onset syllabification and syllable weight calculation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyllableConfig {
    /// Optional explicit list of legal intervocalic onset templates (each a non-empty sequence of
    /// [`OnsetSlot`]s). When `None`, the default universal policy applies: any single non-syllabic
    /// segment or a two-segment obstruent + liquid cluster.
    pub allowed_onsets: Option<Vec<Vec<OnsetSlot>>>,
    /// Whether a non-empty coda makes a syllable [`SyllableWeight::Heavy`] (default: `true`).
    /// Long nuclei (`bundle.long == true`) are always heavy.
    pub coda_is_heavy: bool,
}

impl Default for SyllableConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl SyllableConfig {
    /// Creates the default [`SyllableConfig`] (`allowed_onsets: None`, `coda_is_heavy: true`).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            allowed_onsets: None,
            coda_is_heavy: true,
        }
    }

    /// Sets explicit legal onset templates checked during Maximal Onset syllabification.
    #[must_use]
    pub fn with_allowed_onsets(mut self, templates: Vec<Vec<OnsetSlot>>) -> Self {
        self.allowed_onsets = Some(templates);
        self
    }

    /// Configures whether a non-empty coda contributes syllable weight.
    #[must_use]
    pub const fn with_coda_is_heavy(mut self, coda_is_heavy: bool) -> Self {
        self.coda_is_heavy = coda_is_heavy;
        self
    }
}

/// A single syllable slice within a [`Word`], indexed into the word's segment array.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Syllable {
    /// Segment index range forming the syllable onset (`onset.end == nucleus`).
    pub onset: Range<usize>,
    /// Segment index of the syllabic nucleus (`bundle.syllabic == true`).
    pub nucleus: usize,
    /// Segment index range forming the syllable coda (`coda.start == nucleus + 1`).
    pub coda: Range<usize>,
    /// Computed phonological weight of this syllable.
    pub weight: SyllableWeight,
}

impl Syllable {
    /// Returns the full segment index range covered by this syllable (`onset.start..coda.end`).
    #[must_use]
    pub const fn span(&self) -> Range<usize> {
        self.onset.start..self.coda.end
    }

    /// Returns `true` if the syllable has no coda.
    #[must_use]
    pub const fn is_open(&self) -> bool {
        self.coda.start == self.coda.end
    }

    /// Returns `true` if the syllable has a non-empty coda.
    #[must_use]
    pub const fn is_closed(&self) -> bool {
        !self.is_open()
    }

    /// Returns `true` if the syllable's weight is [`SyllableWeight::Heavy`].
    #[must_use]
    pub const fn is_heavy(&self) -> bool {
        matches!(self.weight, SyllableWeight::Heavy)
    }

    /// Returns `true` if the syllable's weight is [`SyllableWeight::Light`].
    #[must_use]
    pub const fn is_light(&self) -> bool {
        matches!(self.weight, SyllableWeight::Light)
    }
}

/// Computed syllable structure of a [`Word`], providing $O(1)$ boundary and per-segment queries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSyllables {
    syllables: Vec<Syllable>,
    segment_to_syllable: Vec<Option<usize>>,
    boundaries: Vec<bool>,
}

impl WordSyllables {
    /// Returns the ordered slice of syllables partitioning the word (empty if no syllabic nuclei).
    #[must_use]
    pub fn syllables(&self) -> &[Syllable] {
        &self.syllables
    }

    /// Returns the number of syllables.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.syllables.len()
    }

    /// Returns `true` if the word contains no syllables (no syllabic segments).
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.syllables.is_empty()
    }

    /// Returns the [`Syllable`] containing the segment at `segment_index`, if any.
    #[must_use]
    pub fn syllable_of(&self, segment_index: usize) -> Option<&Syllable> {
        let syl_idx = (*self.segment_to_syllable.get(segment_index)?)?;
        self.syllables.get(syl_idx)
    }

    /// Returns `true` if segment gap `gap_index` (`0..=word.len()`) is a syllable boundary.
    ///
    /// For words with at least one syllable, both word edges (`0` and `word.len()`) and every
    /// inter-syllabic boundary return `true`. For words with no syllables, every gap returns
    /// `false`.
    #[must_use]
    pub fn is_boundary(&self, gap_index: usize) -> bool {
        self.boundaries.get(gap_index).copied().unwrap_or(false)
    }

    /// Returns the boolean slice of syllable boundaries across segment gaps `0..=word.len()`.
    #[must_use]
    pub fn boundaries(&self) -> &[bool] {
        &self.boundaries
    }

    /// Formats `word` in compact notation with `.` separating syllables (e.g. `pˈe.tram`).
    ///
    /// When the word has no syllables, falls back to [`Word::to_compact`].
    #[must_use]
    pub fn to_compact(&self, word: &Word) -> String {
        if self.syllables.is_empty() {
            return word.to_compact();
        }
        let segments = word.segments();
        let mut out = String::new();
        for (i, syl) in self.syllables.iter().enumerate() {
            if i > 0 {
                out.push('.');
            }
            for idx in syl.span() {
                if let Some(seg) = segments.get(idx) {
                    if let Some(marker) = seg.stress.ipa_marker() {
                        out.push(marker);
                    }
                    out.push_str(&seg.symbol);
                }
            }
        }
        out
    }

    /// Formats `word` in spaced notation with ` . ` separating syllables (e.g. `p ˈe . t r a m`).
    ///
    /// When the word has no syllables, falls back to [`Word::to_spaced`].
    #[must_use]
    pub fn to_spaced(&self, word: &Word) -> String {
        if self.syllables.is_empty() {
            return word.to_spaced();
        }
        let segments = word.segments();
        let mut tokens = Vec::with_capacity(segments.len() + self.syllables.len());
        for (i, syl) in self.syllables.iter().enumerate() {
            if i > 0 {
                tokens.push(".".to_owned());
            }
            for idx in syl.span() {
                if let Some(seg) = segments.get(idx) {
                    let mut tok = String::new();
                    if let Some(marker) = seg.stress.ipa_marker() {
                        tok.push(marker);
                    }
                    tok.push_str(&seg.symbol);
                    tokens.push(tok);
                }
            }
        }
        tokens.join(" ")
    }
}

/// Deterministic phonological sonority rank derived from [`FeatureBundle::manner`].
///
/// Scale: `Stop (1) < Affricate (2) < Fricative (3) < Nasal (4) < Lateral (5) = Rhotic (5) <
/// Approximant (6) < Vowel (7)`.
#[must_use]
pub const fn sonority_rank(bundle: &FeatureBundle) -> u8 {
    match bundle.manner {
        Manner::Stop => 1,
        Manner::Affricate => 2,
        Manner::Fricative => 3,
        Manner::Nasal => 4,
        Manner::Lateral | Manner::Rhotic => 5,
        Manner::Approximant => 6,
        Manner::Vowel => 7,
    }
}

/// Syllabifies `word` deterministically on demand using Maximal Onset and `config`.
#[must_use]
pub fn syllabify(word: &Word, config: &SyllableConfig) -> WordSyllables {
    syllabify_segments(word.segments(), config)
}

/// Syllabifies a raw segment slice without allocating an intermediate [`Word`].
#[must_use]
pub(crate) fn syllabify_segments(segments: &[Segment], config: &SyllableConfig) -> WordSyllables {
    let n = segments.len();
    let nuclei: Vec<usize> = segments
        .iter()
        .enumerate()
        .filter_map(|(idx, seg)| seg.bundle.syllabic.then_some(idx))
        .collect();

    if nuclei.is_empty() {
        return WordSyllables {
            syllables: Vec::new(),
            segment_to_syllable: vec![None; n],
            boundaries: vec![false; n + 1],
        };
    }

    let mut splits = Vec::with_capacity(nuclei.len());
    splits.push(0);

    for pair in nuclei.windows(2) {
        let prev_nuc = pair[0];
        let next_nuc = pair[1];
        let cluster_start = prev_nuc + 1;
        let cluster_end = next_nuc;
        let cluster_len = cluster_end - cluster_start;

        let mut onset_start = cluster_end;
        for onset_len in (1..=cluster_len).rev() {
            let candidate_start = cluster_end - onset_len;
            if is_legal_onset(&segments[candidate_start..cluster_end], config) {
                onset_start = candidate_start;
                break;
            }
        }
        splits.push(onset_start);
    }

    let mut syllables = Vec::with_capacity(nuclei.len());
    let mut segment_to_syllable = vec![None; n];
    let mut boundaries = vec![false; n + 1];

    for (syl_idx, &nuc) in nuclei.iter().enumerate() {
        let start = splits[syl_idx];
        let end = splits.get(syl_idx + 1).copied().unwrap_or(n);
        let onset = start..nuc;
        let coda = (nuc + 1)..end;
        let has_coda = coda.start < coda.end;
        let weight = if segments[nuc].bundle.long || (config.coda_is_heavy && has_coda) {
            SyllableWeight::Heavy
        } else {
            SyllableWeight::Light
        };

        boundaries[start] = true;
        boundaries[end] = true;
        for slot in &mut segment_to_syllable[start..end] {
            *slot = Some(syl_idx);
        }

        syllables.push(Syllable {
            onset,
            nucleus: nuc,
            coda,
            weight,
        });
    }

    WordSyllables {
        syllables,
        segment_to_syllable,
        boundaries,
    }
}

fn is_legal_onset(cluster: &[Segment], config: &SyllableConfig) -> bool {
    if cluster.is_empty() {
        return true;
    }
    if let Some(templates) = &config.allowed_onsets {
        return templates.iter().any(|template| {
            template.len() == cluster.len()
                && template
                    .iter()
                    .zip(cluster.iter())
                    .all(|(slot, seg)| slot.matches(seg))
        });
    }
    match cluster {
        [single] => !single.bundle.syllabic,
        [first, second] => {
            !first.bundle.syllabic
                && !second.bundle.syllabic
                && is_default_onset_obstruent(&first.bundle)
                && matches!(second.bundle.manner, Manner::Lateral | Manner::Rhotic)
        }
        _ => false,
    }
}

const fn is_default_onset_obstruent(bundle: &FeatureBundle) -> bool {
    match bundle.manner {
        Manner::Stop => true,
        Manner::Fricative => matches!(
            bundle.place,
            Some(
                Place::Bilabial | Place::Labiodental | Place::Dental | Place::Velar | Place::Uvular
            )
        ),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phonology::{Backness, Height, Inventory, Stress};

    fn test_inventory() -> Result<Inventory, Box<dyn std::error::Error>> {
        let mut inv = Inventory::new();
        inv.insert(
            "p",
            FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false),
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
            "k",
            FeatureBundle::consonant(Manner::Stop, Place::Velar, false),
        )?;
        inv.insert(
            "g",
            FeatureBundle::consonant(Manner::Stop, Place::Velar, true),
        )?;
        inv.insert(
            "f",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, false),
        )?;
        inv.insert(
            "v",
            FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, true),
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
            "n̩",
            FeatureBundle::consonant(Manner::Nasal, Place::Alveolar, true).with_syllabic(true),
        )?;
        inv.insert(
            "l",
            FeatureBundle::consonant(Manner::Lateral, Place::Alveolar, true),
        )?;
        inv.insert(
            "r",
            FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true),
        )?;
        inv.insert(
            "j",
            FeatureBundle::consonant(Manner::Approximant, Place::Palatal, true),
        )?;
        inv.insert(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
        )?;
        inv.insert(
            "aː",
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
            "iː",
            FeatureBundle::vowel(Height::High, Backness::Front, false).with_long(true),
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
            "ə",
            FeatureBundle::vowel(Height::MidHigh, Backness::Central, false),
        )?;
        Ok(inv)
    }

    #[test]
    fn sonority_rank_is_monotone_across_manners() {
        let stop = FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false);
        let affr = FeatureBundle::consonant(Manner::Affricate, Place::Alveolar, false);
        let fric = FeatureBundle::consonant(Manner::Fricative, Place::Alveolar, false);
        let nasal = FeatureBundle::consonant(Manner::Nasal, Place::Alveolar, true);
        let lat = FeatureBundle::consonant(Manner::Lateral, Place::Alveolar, true);
        let rho = FeatureBundle::consonant(Manner::Rhotic, Place::Alveolar, true);
        let approx = FeatureBundle::consonant(Manner::Approximant, Place::Palatal, true);
        let vowel = FeatureBundle::vowel(Height::Low, Backness::Central, false);

        assert!(sonority_rank(&stop) < sonority_rank(&affr));
        assert!(sonority_rank(&affr) < sonority_rank(&fric));
        assert!(sonority_rank(&fric) < sonority_rank(&nasal));
        assert!(sonority_rank(&nasal) < sonority_rank(&lat));
        assert_eq!(sonority_rank(&lat), sonority_rank(&rho));
        assert!(sonority_rank(&rho) < sonority_rank(&approx));
        assert!(sonority_rank(&approx) < sonority_rank(&vowel));
    }

    #[test]
    fn default_maximal_onset_handles_romance_clusters_hiatus_edges_and_weight()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;
        let cfg = SyllableConfig::default();

        // Obstruent + liquid opens preceding syllable: `pˈe.tram`.
        let petram = Word::from_spaced("p ˈe t r a m", &inv)?;
        let syl = syllabify(&petram, &cfg);
        assert_eq!(syl.len(), 2);
        assert_eq!(syl.to_compact(&petram), "pˈe.tram");
        assert_eq!(syl.to_spaced(&petram), "p ˈe . t r a m");
        assert!(syl.syllables()[0].is_open());
        assert!(syl.syllables()[0].is_light());
        assert!(syl.syllables()[1].is_closed());
        assert!(syl.syllables()[1].is_heavy());
        assert!(syl.is_boundary(0));
        assert!(!syl.is_boundary(1));
        assert!(syl.is_boundary(2));
        assert!(!syl.is_boundary(3));
        assert!(!syl.is_boundary(4));
        assert!(!syl.is_boundary(5));
        assert!(syl.is_boundary(6));

        // Sibilant + stop closes preceding syllable: `tˈes.ta`, `fe.nes.tra`.
        let testa = Word::from_spaced("t ˈe s t a", &inv)?;
        let syl_testa = syllabify(&testa, &cfg);
        assert_eq!(syl_testa.to_compact(&testa), "tˈes.ta");
        assert!(syl_testa.syllables()[0].is_closed());
        assert!(syl_testa.syllables()[0].is_heavy());

        let fenestra = Word::from_spaced("f e n e s t r a", &inv)?;
        let syl_fen = syllabify(&fenestra, &cfg);
        assert_eq!(syl_fen.to_compact(&fenestra), "fe.nes.tra");
        assert!(syl_fen.syllables()[1].is_closed());
        assert!(syl_fen.syllables()[1].is_heavy());

        // Word-initial `sk` attaches to first syllable; medial `s.k` splits: `skˈo.lam` vs `es.kˈo.la`.
        let skolam = Word::from_spaced("s k ˈo l a m", &inv)?;
        assert_eq!(syllabify(&skolam, &cfg).to_compact(&skolam), "skˈo.lam");
        let eskola = Word::from_spaced("e s k ˈo l a", &inv)?;
        assert_eq!(syllabify(&eskola, &cfg).to_compact(&eskola), "es.kˈo.la");

        // Stop + nasal (`kn`) and stop + stop (`pt`) do NOT form legal onsets: `tˈek.no`, `sˈep.tem`.
        let tekno = Word::from_spaced("t ˈe k n o", &inv)?;
        assert_eq!(syllabify(&tekno, &cfg).to_compact(&tekno), "tˈek.no");
        let septem = Word::from_spaced("s ˈe p t e m", &inv)?;
        assert_eq!(syllabify(&septem, &cfg).to_compact(&septem), "sˈep.tem");

        // Hiatus splits into separate syllables: `vˈi.ə`.
        let vie = Word::from_spaced("v ˈi ə", &inv)?;
        let syl_vie = syllabify(&vie, &cfg);
        assert_eq!(syl_vie.len(), 2);
        assert_eq!(syl_vie.to_compact(&vie), "vˈi.ə");
        assert!(syl_vie.is_boundary(2));

        // Long vowel in open syllable is heavy: `a.miː.kus`.
        let amikus = Word::from_spaced("a m iː k u s", &inv)?;
        let syl_amikus = syllabify(&amikus, &cfg);
        assert_eq!(syl_amikus.to_compact(&amikus), "a.miː.kus");
        assert!(syl_amikus.syllables()[1].is_open());
        assert!(syl_amikus.syllables()[1].is_heavy());

        // Syllabic consonant acts as nucleus: `p a.t n̩`.
        let patn = Word::from_spaced("p a t n̩", &inv)?;
        let syl_patn = syllabify(&patn, &cfg);
        assert_eq!(syl_patn.len(), 2);
        assert_eq!(syl_patn.to_compact(&patn), "pa.tn̩");
        Ok(())
    }

    #[test]
    fn custom_onset_templates_coda_weight_and_non_syllabic_words()
    -> Result<(), Box<dyn std::error::Error>> {
        let inv = test_inventory()?;

        // Strict CV onset (`only single consonant`): `pˈe.tram` becomes `pˈet.ram`.
        let single_c = OnsetSlot::Features(FeaturePattern::new().with_syllabic(false));
        let cv_cfg = SyllableConfig::new().with_allowed_onsets(vec![vec![single_c]]);
        let petram = Word::from_spaced("p ˈe t r a m", &inv)?;
        assert_eq!(syllabify(&petram, &cv_cfg).to_compact(&petram), "pˈet.ram");

        // `coda_is_heavy = false`: closed short syllable is light, long vowel remains heavy.
        let light_coda_cfg = SyllableConfig::new().with_coda_is_heavy(false);
        let testa = Word::from_spaced("t ˈe s t a", &inv)?;
        let syl_testa = syllabify(&testa, &light_coda_cfg);
        assert!(syl_testa.syllables()[0].is_closed());
        assert!(syl_testa.syllables()[0].is_light());
        let amikus = Word::from_spaced("a m iː k u s", &inv)?;
        assert!(syllabify(&amikus, &light_coda_cfg).syllables()[1].is_heavy());

        // Words with no syllabic segments have empty syllabification and no boundaries.
        let empty = Word::new(vec![]);
        let syl_empty = syllabify(&empty, &SyllableConfig::default());
        assert!(syl_empty.is_empty());
        assert!(!syl_empty.is_boundary(0));
        assert_eq!(syl_empty.to_compact(&empty), "");

        let stops = Word::from_spaced("p t", &inv)?;
        let syl_stops = syllabify(&stops, &SyllableConfig::default());
        assert!(syl_stops.is_empty());
        assert_eq!(syl_stops.syllable_of(0), None);
        assert!(!syl_stops.is_boundary(0));
        assert!(!syl_stops.is_boundary(1));
        assert!(!syl_stops.is_boundary(2));
        assert_eq!(syl_stops.to_compact(&stops), "pt");
        assert_eq!(syl_stops.to_spaced(&stops), "p t");

        // `SyllableMatch` semantics on open/closed/heavy/light and `None`.
        let any = SyllableMatch::new();
        assert!(any.is_any());
        assert!(any.matches(None));

        let open_heavy = SyllableMatch::new()
            .with_open(true)
            .with_weight(SyllableWeight::Heavy);
        assert!(!open_heavy.is_any());
        assert!(!open_heavy.matches(None));
        let syl_amikus = syllabify(&amikus, &SyllableConfig::default());
        assert!(!open_heavy.matches(syl_amikus.syllable_of(0))); // `a`: open, light
        assert!(open_heavy.matches(syl_amikus.syllable_of(2))); // `miː`: open, heavy
        assert!(!open_heavy.matches(syl_amikus.syllable_of(4))); // `kus`: closed, heavy

        // Ensure `Stress` does not interfere with `OnsetSlot`.
        let stressed_seg = Segment::new(
            "a",
            FeatureBundle::vowel(Height::Low, Backness::Central, false),
            Stress::Primary,
        );
        assert!(OnsetSlot::Literal("a".to_owned()).matches(&stressed_seg));
        assert!(OnsetSlot::Class(BTreeSet::from(["a".to_owned()])).matches(&stressed_seg));
        Ok(())
    }

    #[test]
    fn default_onset_fricative_affricate_lateral_custom_overlong_and_onset_coda_mapping()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut inv = test_inventory()?;
        inv.insert(
            "θ",
            FeatureBundle::consonant(Manner::Fricative, Place::Dental, false),
        )?;
        inv.insert(
            "x",
            FeatureBundle::consonant(Manner::Fricative, Place::Velar, false),
        )?;
        inv.insert(
            "ʃ",
            FeatureBundle::consonant(Manner::Fricative, Place::Postalveolar, false),
        )?;
        inv.insert(
            "h",
            FeatureBundle::consonant(Manner::Fricative, Place::Glottal, false),
        )?;
        inv.insert(
            "tʃ",
            FeatureBundle::consonant(Manner::Affricate, Place::Postalveolar, false),
        )?;

        let cfg = SyllableConfig::default();

        // Legal default 2-consonant onsets: stop + lateral/rhotic and non-sibilant oral fricative + liquid.
        for (input, expected) in [
            ("a p l a", "a.pla"),
            ("a f r a", "a.fra"),
            ("a v l a", "a.vla"),
            ("a θ r a", "a.θra"),
            ("a x r a", "a.xra"),
        ] {
            let word = Word::from_spaced(input, &inv)?;
            assert_eq!(
                syllabify(&word, &cfg).to_compact(&word),
                expected,
                "expected legal default onset for {input}"
            );
        }

        // Illegal default 2-consonant onsets: sibilant/glottal fricative + liquid, affricate + liquid.
        for (input, expected) in [
            ("a s r a", "as.ra"),
            ("a ʃ l a", "aʃ.la"),
            ("a h r a", "ah.ra"),
            ("a tʃ r a", "atʃ.ra"),
        ] {
            let word = Word::from_spaced(input, &inv)?;
            assert_eq!(
                syllabify(&word, &cfg).to_compact(&word),
                expected,
                "expected split cluster for {input}"
            );
        }

        // Custom onset template longer than the intervocalic cluster must NOT match.
        let three_slot = vec![
            OnsetSlot::Literal("s".to_owned()),
            OnsetSlot::Literal("p".to_owned()),
            OnsetSlot::Literal("r".to_owned()),
        ];
        let long_only_cfg = SyllableConfig::new().with_allowed_onsets(vec![three_slot]);
        let apra = Word::from_spaced("a p r a", &inv)?;
        assert_eq!(syllabify(&apra, &long_only_cfg).to_compact(&apra), "apr.a");
        let aspra = Word::from_spaced("a s p r a", &inv)?;
        assert_eq!(
            syllabify(&aspra, &long_only_cfg).to_compact(&aspra),
            "a.spra"
        );

        // `syllable_of` maps onset and coda consonant indices to their containing syllable.
        let patam = Word::from_spaced("p a t a m", &inv)?; // `pa.tam`: syl 0 open/light, syl 1 closed/heavy
        let syls = syllabify(&patam, &cfg);
        assert!(syls.syllable_of(0).is_some_and(Syllable::is_open)); // onset `p` of `pa`
        assert!(syls.syllable_of(1).is_some_and(Syllable::is_open)); // nucleus `a` of `pa`
        assert!(syls.syllable_of(2).is_some_and(Syllable::is_closed)); // onset `t` of `tam`
        assert!(syls.syllable_of(3).is_some_and(Syllable::is_closed)); // nucleus `a` of `tam`
        assert!(syls.syllable_of(4).is_some_and(Syllable::is_closed)); // coda `m` of `tam`
        assert!(syls.syllable_of(4).is_some_and(Syllable::is_heavy));
        assert_eq!(syls.syllable_of(5), None);
        Ok(())
    }
}
