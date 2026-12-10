//! Exact integer phonological distance over [`FeatureBundle`] and [`Segment`].

use crate::phonology::{Backness, FeatureBundle, Height, Manner, Place, Segment};

/// Configurable unsigned integer weights for phonological feature distance and alignment gaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistanceWeights {
    /// Penalty for aligning a segment against a gap (`∅`).
    pub gap_penalty: u32,
    /// Manner penalty between [`Manner::Vowel`] and any non-approximant consonant.
    pub vowel_consonant_penalty: u32,
    /// Cost per articulatory step along [`Place`] (front-to-back).
    pub place_step: u32,
    /// Penalty when exactly one of two non-vowel segments lacks a [`Place`].
    pub place_missing: u32,
    /// Cost per step along [`Height`].
    pub height_step: u32,
    /// Penalty when exactly one of two vowels lacks a [`Height`].
    pub height_missing: u32,
    /// Cost per step along [`Backness`].
    pub backness_step: u32,
    /// Penalty when exactly one of two vowels lacks a [`Backness`].
    pub backness_missing: u32,
    /// Penalty for differing `voiced` values.
    pub voiced: u32,
    /// Penalty for differing `aspirated` values.
    pub aspirated: u32,
    /// Penalty for differing `palatalized` values.
    pub palatalized: u32,
    /// Penalty for differing `labialized` values.
    pub labialized: u32,
    /// Penalty for differing `rounded` values.
    pub rounded: u32,
    /// Penalty for differing `syllabic` values.
    pub syllabic: u32,
    /// Penalty for differing `long` values.
    pub long: u32,
    /// Penalty for differing prosodic [`Stress`](crate::phonology::Stress) in [`segment_distance`].
    pub stress: u32,
}

impl Default for DistanceWeights {
    fn default() -> Self {
        Self {
            gap_penalty: 10,
            vowel_consonant_penalty: 20,
            place_step: 1,
            place_missing: 4,
            height_step: 2,
            height_missing: 4,
            backness_step: 2,
            backness_missing: 4,
            voiced: 2,
            aspirated: 2,
            palatalized: 2,
            labialized: 2,
            rounded: 2,
            syllabic: 4,
            long: 1,
            stress: 0,
        }
    }
}

/// Returns the symmetric integer articulatory distance between two [`Manner`] values.
#[must_use]
pub const fn manner_distance(a: Manner, b: Manner, weights: &DistanceWeights) -> u32 {
    use Manner::{Affricate, Approximant, Fricative, Lateral, Nasal, Rhotic, Stop, Vowel};

    match (a, b) {
        (Stop, Stop)
        | (Fricative, Fricative)
        | (Affricate, Affricate)
        | (Nasal, Nasal)
        | (Lateral, Lateral)
        | (Rhotic, Rhotic)
        | (Approximant, Approximant)
        | (Vowel, Vowel) => 0,

        // Obstruents
        (Stop, Affricate) | (Affricate, Stop) | (Affricate, Fricative) | (Fricative, Affricate) => {
            2
        }
        (Stop, Fricative) | (Fricative, Stop) => 4,

        // Sonorant consonants
        (Lateral, Rhotic) | (Rhotic, Lateral) => 3,
        (Lateral, Approximant)
        | (Approximant, Lateral)
        | (Rhotic, Approximant)
        | (Approximant, Rhotic) => 4,
        (Nasal, Lateral) | (Lateral, Nasal) | (Nasal, Rhotic) | (Rhotic, Nasal) => 5,
        (Nasal, Approximant) | (Approximant, Nasal) => 6,

        // Obstruent <-> sonorant consonant
        (Stop | Fricative | Affricate, Nasal | Lateral | Rhotic | Approximant)
        | (Nasal | Lateral | Rhotic | Approximant, Stop | Fricative | Affricate) => 8,

        // Glide <-> vowel
        (Vowel, Approximant) | (Approximant, Vowel) => 6,

        // Vowel <-> non-approximant consonant
        (Vowel, Stop | Fricative | Affricate | Nasal | Lateral | Rhotic)
        | (Stop | Fricative | Affricate | Nasal | Lateral | Rhotic, Vowel) => {
            weights.vowel_consonant_penalty
        }
    }
}

/// Computes the symmetric exact integer phonological distance between two [`FeatureBundle`]s.
///
/// Guarantees `feature_distance(a, b, w) == feature_distance(b, a, w)` and
/// `feature_distance(a, a, w) == 0`.
#[must_use]
pub const fn feature_distance(
    a: &FeatureBundle,
    b: &FeatureBundle,
    weights: &DistanceWeights,
) -> u32 {
    let mut dist = manner_distance(a.manner, b.manner, weights);

    let a_vowel = matches!(a.manner, Manner::Vowel);
    let b_vowel = matches!(b.manner, Manner::Vowel);

    // Place distance: only charge `place_missing` when neither segment is a vowel.
    let place_cost = match (a.place, b.place) {
        (Some(p1), Some(p2)) => place_rank(p1)
            .abs_diff(place_rank(p2))
            .saturating_mul(weights.place_step),
        (Some(_), None) | (None, Some(_)) => {
            if !a_vowel && !b_vowel {
                weights.place_missing
            } else {
                0
            }
        }
        (None, None) => 0,
    };
    dist = dist.saturating_add(place_cost);

    // Height distance: only charge `height_missing` when both segments are vowels.
    let height_cost = match (a.height, b.height) {
        (Some(h1), Some(h2)) => height_rank(h1)
            .abs_diff(height_rank(h2))
            .saturating_mul(weights.height_step),
        (Some(_), None) | (None, Some(_)) => {
            if a_vowel && b_vowel {
                weights.height_missing
            } else {
                0
            }
        }
        (None, None) => 0,
    };
    dist = dist.saturating_add(height_cost);

    // Backness distance: only charge `backness_missing` when both segments are vowels.
    let backness_cost = match (a.backness, b.backness) {
        (Some(b1), Some(b2)) => backness_rank(b1)
            .abs_diff(backness_rank(b2))
            .saturating_mul(weights.backness_step),
        (Some(_), None) | (None, Some(_)) => {
            if a_vowel && b_vowel {
                weights.backness_missing
            } else {
                0
            }
        }
        (None, None) => 0,
    };
    dist = dist.saturating_add(backness_cost);

    if a.voiced != b.voiced {
        dist = dist.saturating_add(weights.voiced);
    }
    if a.aspirated != b.aspirated {
        dist = dist.saturating_add(weights.aspirated);
    }
    if a.palatalized != b.palatalized {
        dist = dist.saturating_add(weights.palatalized);
    }
    if a.labialized != b.labialized {
        dist = dist.saturating_add(weights.labialized);
    }
    if a.rounded != b.rounded {
        dist = dist.saturating_add(weights.rounded);
    }
    if a.syllabic != b.syllabic {
        dist = dist.saturating_add(weights.syllabic);
    }
    if a.long != b.long {
        dist = dist.saturating_add(weights.long);
    }

    dist
}

/// Computes the symmetric exact integer distance between two [`Segment`]s, adding
/// [`DistanceWeights::stress`] when their prosodic stress differs.
#[must_use]
pub const fn segment_distance(a: &Segment, b: &Segment, weights: &DistanceWeights) -> u32 {
    let base = feature_distance(&a.bundle, &b.bundle, weights);
    if a.stress as u8 == b.stress as u8 {
        base
    } else {
        base.saturating_add(weights.stress)
    }
}

const fn place_rank(place: Place) -> u32 {
    match place {
        Place::Bilabial => 0,
        Place::Labiodental => 1,
        Place::Dental => 2,
        Place::Alveolar => 3,
        Place::Postalveolar => 4,
        Place::Palatal => 5,
        Place::Velar => 6,
        Place::Uvular => 7,
        Place::Pharyngeal => 8,
        Place::Glottal => 9,
    }
}

const fn height_rank(height: Height) -> u32 {
    match height {
        Height::High => 0,
        Height::MidHigh => 1,
        Height::MidLow => 2,
        Height::Low => 3,
    }
}

const fn backness_rank(backness: Backness) -> u32 {
    match backness {
        Backness::Front => 0,
        Backness::Central => 1,
        Backness::Back => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phonology::Stress;

    #[test]
    fn manner_distance_is_symmetric_and_zero_on_diagonal() {
        let weights = DistanceWeights::default();
        let all = [
            Manner::Stop,
            Manner::Fricative,
            Manner::Affricate,
            Manner::Nasal,
            Manner::Lateral,
            Manner::Rhotic,
            Manner::Approximant,
            Manner::Vowel,
        ];
        for &a in &all {
            assert_eq!(manner_distance(a, a, &weights), 0);
            for &b in &all {
                assert_eq!(
                    manner_distance(a, b, &weights),
                    manner_distance(b, a, &weights)
                );
            }
        }
    }

    #[test]
    fn feature_distance_matches_phonological_intuitions_and_spec_values() {
        let w = DistanceWeights::default();
        let p = FeatureBundle::consonant(Manner::Stop, Place::Bilabial, false);
        let b = FeatureBundle::consonant(Manner::Stop, Place::Bilabial, true);
        let v = FeatureBundle::consonant(Manner::Fricative, Place::Labiodental, true);
        let kw = FeatureBundle::consonant(Manner::Stop, Place::Velar, false).with_labialized(true);
        let s = FeatureBundle::consonant(Manner::Fricative, Place::Alveolar, false);
        let h = FeatureBundle::consonant(Manner::Fricative, Place::Glottal, false);
        let j = FeatureBundle::consonant(Manner::Approximant, Place::Palatal, true);
        let i = FeatureBundle::vowel(Height::High, Backness::Front, false);
        let a = FeatureBundle::vowel(Height::Low, Backness::Central, false);
        let a_long = a.with_long(true);
        let e_long = FeatureBundle::vowel(Height::MidHigh, Backness::Front, false).with_long(true);

        assert_eq!(feature_distance(&p, &p, &w), 0);
        assert_eq!(feature_distance(&p, &b, &w), 2);
        assert_eq!(feature_distance(&p, &v, &w), 7);
        assert_eq!(feature_distance(&kw, &p, &w), 8);
        assert_eq!(feature_distance(&s, &h, &w), 6);
        assert_eq!(feature_distance(&a_long, &e_long, &w), 6);
        assert_eq!(feature_distance(&a, &a_long, &w), 1);
        assert_eq!(feature_distance(&j, &i, &w), 10);
        assert!(feature_distance(&p, &a, &w) >= 2 * w.gap_penalty);

        // Symmetry check across representative pairs.
        for (x, y) in [(&p, &v), (&kw, &p), (&s, &h), (&j, &i), (&p, &a)] {
            assert_eq!(feature_distance(x, y, &w), feature_distance(y, x, &w));
        }
    }

    #[test]
    fn segment_distance_respects_stress_weight_and_missing_dimensions() {
        let a = FeatureBundle::vowel(Height::Low, Backness::Central, false);
        let stressed = Segment::new("a", a, Stress::Primary);
        let unstressed = Segment::unstressed("a", a);

        let default_w = DistanceWeights::default();
        assert_eq!(segment_distance(&stressed, &unstressed, &default_w), 0);

        let stress_w = DistanceWeights {
            stress: 3,
            ..DistanceWeights::default()
        };
        assert_eq!(segment_distance(&stressed, &unstressed, &stress_w), 3);
        assert_eq!(segment_distance(&stressed, &stressed, &stress_w), 0);

        // Missing optional dimensions within same macro-class incur missing penalty.
        let mut placeless_stop = FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false);
        placeless_stop.place = None;
        let t = FeatureBundle::consonant(Manner::Stop, Place::Alveolar, false);
        assert_eq!(feature_distance(&t, &placeless_stop, &default_w), 4);
    }
}
