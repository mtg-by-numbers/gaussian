//! `gx-scenario::run::engine::mutant::cr2_layers`: the wrong engines of the
//! wave-2 `layers` lane. Each reads a layer word's part wrongly when the card
//! table is built (`program::cr2_layers`): in the wrong layer, as the wrong
//! change, or not at all. Only this group's mutations act on those words.

use crate::dsl::{Action, Arg, Verb};
use crate::run::engine::{Game, Layout};
use gx_prog::spell::Timing;
use gx_view::ce::part::Face;

group! {
    Cr2Layers;
    /// An effect that sets power and toughness applies after the switching
    /// layer, so a pump has already changed what it sets (CR 613.4b, 613.4c).
    SetPtLate,
    /// An effect that switches power and toughness applies before the sublayers
    /// that set and modify them (CR 613.4d).
    SwitchEarly,
    /// A characteristic-defining ability is an ordinary effect: it waits its
    /// turn by timestamp (CR 613.3, 604.3).
    CdaNotFirst,
    /// A counted characteristic-defining size ability does nothing, leaving
    /// the creature at its printed power and toughness (CR 604.3, 613.4a).
    CdaCountDropped,
    /// A characteristic-defining ability functions only on the battlefield,
    /// so a card elsewhere has its printed power and toughness (CR 604.3).
    CdaBattlefieldOnly,
    /// Colour-changing effects do nothing (CR 613.1e).
    ColoursDropped,
    /// An effect that adds a colour replaces the colours the object had (CR 105.3).
    ColourAddReplaces,
    /// An effect that adds a card type does nothing (CR 613.1d, 205.1b).
    TypeAddDropped,
    /// An effect that adds a card type replaces the types the object had (CR 205.1b).
    TypeAddReplaces,
    /// An effect that sets a card type or subtype adds it to the ones the
    /// object had instead of replacing them (CR 205.1a).
    TypeSetAdds,
    /// A spell's effect that sets power and toughness always applies before
    /// the statics' (it is the oldest, CR 613.7b).
    EffectsFirst,
    /// A spell's effect that sets power and toughness always applies after
    /// the statics' (it is the newest, CR 613.7a, 613.7b).
    EffectsLast,
    /// A creature card's printed power and toughness are not read (CR 208.1).
    FaceSizeDropped,
    /// A creature with no power or toughness value has 1, not 0 (CR 208.5).
    NoSizeIsOne,
    /// A noncreature card with a printed power and toughness has them (CR 208.3).
    NoncreatureKeepsSize,
    /// A card's colours are not read from its mana symbols or indicator (CR 105.2).
    FaceColoursDropped,
    /// A colourless card is white (CR 105.2c).
    ColourlessIsWhite,
    /// An effect that removes all abilities does nothing (CR 113.10, 613.1f).
    LoseAllDropped,
    /// A card's colour indicator gives no colour: `program::face::build` drops
    /// `w.colours` while preserving `cost_colours` (CR 204.2, 202.2e).
    IndicatorIgnored,
    /// Layer-6 static keyword grants are marked as CDAs so they apply before
    /// non-CDA ability-removal effects, bypassing CR 613.8a dependency order.
    AbilityDependencyIgnored,
    /// Layer-7 static power/toughness scope filters drop `CHARS_PT` from their
    /// read mask so `PT_REACHED` stays clear and layer 7 falls back to
    /// timestamp order, bypassing CR 613.8a dependency order.
    PtDependencyIgnored,
    /// Layer-6 static scope filters drop `CHARS_ABILITIES` from their read mask
    /// so a keyword-filtered grant never waits for the effect that gives or
    /// takes the keyword it reads, bypassing CR 613.8a dependency order.
    KeywordFilterDependencyIgnored,
    /// A non-CDA static layer-7b part that sets base power and toughness is
    /// dropped, leaving affected creatures at their printed size (CR 613.4b).
    StaticSizeIgnored,
    /// An effect that doubles a creature's power and toughness adds 2 to each
    /// instead of doubling the size the earlier effects made (CR 613.4c,
    /// 613.8b).
    DoubleAddsTwo,
    /// An effect that doubles a creature's power and toughness multiplies the
    /// layers' running value instead of giving the +X/+Y fixed as it begins,
    /// so the P/T counters are added after the doubling and a bonus follows
    /// what leaves later (CR 701.10b, 611.2c).
    DoubleReadsLive,
    /// A counted P/T part reads the battlefield only: a count of graveyard
    /// cards counts nothing (CR 107.1a, 613.4c).
    CountSkipsYards,
    /// A choice of a colour is dropped: the colour asked for is never
    /// picked (CR 105.4).
    ColourChoiceDropped,
    /// A permission to cast a card from the graveyard is never used: the
    /// static ability does not apply there (CR 604.6).
    YardPermissionIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::SetPtLate, &["613.4", "613.4a", "613.4b", "208.2", "208.2a", "208.4", "208.4a", "604.3"]),
    (M::SwitchEarly, &["613.4d"]),
    (M::CdaNotFirst, &["613.3"]),
    (M::ColoursDropped, &["613.1e", "105.3", "613.6"]),
    (M::ColourAddReplaces, &["105.3"]),
    (M::TypeAddDropped, &["205.1b", "613.1", "208.3a"]),
    (M::TypeAddReplaces, &["205.1b"]),
    (M::TypeSetAdds, &["205.1a"]),
    (M::EffectsFirst, &["613.7a", "613.7b"]),
    (M::EffectsLast, &["613.7a", "613.7b"]),
    (M::NoncreatureKeepsSize, &["208.3"]),
    (M::FaceSizeDropped, &["208.1"]),
    (M::NoSizeIsOne, &["208.5"]),
    (
        M::FaceColoursDropped,
        &[
            "105.1", "105.2", "105.2a", "105.2b", "202.2", "202.2a", "202.2c",
        ],
    ),
    (M::ColourlessIsWhite, &["105.2c", "202.2b"]),
    (M::LoseAllDropped, &["113.10", "113.10b", "113.10c"]),
    (M::IndicatorIgnored, &["204.2", "202.2e"]),
    (M::StaticSizeIgnored, &["613.4b"]),
    (M::ColourChoiceDropped, &["105.4"]),
    (M::YardPermissionIgnored, &["604.6"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::CountSkipsYards,
        &["613.4c"],
        &["a-pump-counts-cards-in-opponents-graveyards"],
    ),
    (
        M::DoubleAddsTwo,
        &["613.4c", "613.8b"],
        &["a-double-reads-what-earlier-effects-made"],
    ),
    (
        M::DoubleAddsTwo,
        &["613.8b"],
        &["a-double-reads-what-earlier-effects-made"],
    ),
    (
        M::DoubleReadsLive,
        &["701.10b"],
        &[
            "doubling-a-creature-with-a-counter-reads-its-full-size",
            "a-doubling-bonus-is-fixed-when-it-resolves",
        ],
    ),
    (
        M::CdaCountDropped,
        &["613.4a"],
        &["a-cda-sets-size-to-a-count"],
    ),
    (
        M::CdaBattlefieldOnly,
        &["604.3", "208.2"],
        &[
            "a-cda-sets-size-to-a-count",
            "a-star-power-counts-in-every-zone",
        ],
    ),
    (
        M::AbilityDependencyIgnored,
        &["613.8a"],
        &[
            "a-lord-that-loses-its-ability-grants-nothing-whatever-the-timestamps",
            "ward-respects-layer-six-timestamps-and-removal",
        ],
    ),
    (
        M::PtDependencyIgnored,
        &["613.8a", "613.8"],
        &["an-older-power-threshold-effect-waits-for-the-newer-pump"],
    ),
    (
        M::PtDependencyIgnored,
        &["613.8"],
        &["an-older-power-threshold-effect-waits-for-the-newer-pump"],
    ),
    (
        M::KeywordFilterDependencyIgnored,
        &["613.8a"],
        &["a-keyword-filtered-grant-waits-for-the-newer-keyword-grant"],
    ),
];

impl super::hooks::Hooks for M {
    fn row(self, ctx: &super::hooks::FaceCtx<'_>, face: &mut Face, _timing: &mut Timing) {
        match self {
            M::FaceSizeDropped => (face.power, face.toughness) = (0, 0),
            M::NoSizeIsOne if !ctx.has_pt => (face.power, face.toughness) = (1, 1),
            M::NoncreatureKeepsSize if ctx.has_pt => face.types |= 1 << 3,
            M::FaceColoursDropped => face.colours = 0,
            M::ColourlessIsWhite if face.colours == 0 => face.colours = 1,
            _ => {}
        }
    }

    /// `ColourChoiceDropped` answers a `choose` of one of the five colours by
    /// doing nothing; `YardPermissionIgnored` does the same for a cast `as yard`.
    fn decide<G: Layout>(self, _g: &mut Game<G>, a: &Action) -> Option<u32> {
        let word = |w: &str| a.args.iter().any(|x| matches!(x, Arg::Word(k) if k == w));
        match self {
            M::ColourChoiceDropped
                if a.verb == Verb::Choose
                    && ["W", "U", "B", "R", "G"].iter().any(|c| word(c)) =>
            {
                Some(0)
            }
            M::YardPermissionIgnored if a.verb == Verb::Cast && word("yard") => Some(0),
            _ => None,
        }
    }
}
