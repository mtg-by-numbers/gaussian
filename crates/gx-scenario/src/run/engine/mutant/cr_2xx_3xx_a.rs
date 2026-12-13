// group: Cr2xx3xxA + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_2xx_3xx_a`: wrong engines of their own
//! for 17 ids of CR 200 to 300 that only a neighbour's kill proved (#4806).
//! Each reads one rule wrongly and nothing else; each is claim-scoped to the
//! scenario that shows the rule, so the kill credits that id alone. Engine
//! points (`POINTS`) sit in gx-view and gx-core cold code and compile out of a
//! release build. A fixture, never a game.

use super::Mutation;
use super::hooks::FaceCtx;
use gx_prog::subtype_kinds::ty::{ARTIFACT, LAND};
use gx_view::ce::part::{Face, Op, layout};
use gx_view::chars::kw;

group! {
    Cr2xx3xxA;
    /// A token's colour is not read: it is colourless (wrong, CR 200.3).
    TokenColourUnread,
    /// Two named objects always share a name (wrong, CR 201.2a).
    NameSharesAnyNamed,
    /// A double-faced card's back face name is no card name to choose (wrong, CR 201.4d).
    DfcBackNameUnnamed,
    /// An adventurer's Adventure name is no card name to choose (wrong, CR 201.4f).
    AdventureNameUnnamed,
    /// A mana cost's colour symbols read as the next colour (wrong, CR 202.2a).
    CostColourRotated,
    /// A cost of several colours keeps only its first (wrong, CR 202.2c).
    CostColoursFirstOnly,
    /// A colour indicator reads as the next colour (wrong, CR 202.2e).
    IndicatorColourRotated,
    /// A counted set that excludes several card types excludes only the first (wrong, CR 205.2).
    CountNegatedTypesFirstOnly,
    /// A card-type filter reads only the last card type of an object (wrong, CR 205.2b).
    TypeFilterReadsLastType,
    /// A token has no card types (wrong, CR 205.2c).
    TokenTypesUnread,
    /// A land keeps only one of its supertypes (wrong, CR 205.4b).
    LandKeepsOneSupertype,
    /// A characteristic-defining size sets power alone (wrong, CR 208.2a).
    CdaSetsPowerOnly,
    /// An effect that sets power and toughness adds them instead (wrong, CR 208.4).
    SetPtAddsToBase,
    /// An effect that sets power and toughness sets the toughness to the power (wrong, CR 208.4a).
    SetPtReadsPowerTwice,
    /// A planeswalker's printed loyalty reads as its mana value (wrong, CR 209.1).
    LoyaltyReadsManaValue,
    /// A battle's printed defense reads as its mana value (wrong, CR 210.1).
    DefenseReadsManaValue,
    /// Artifact is no card type: its type bit is not read (wrong, CR 300.1).
    ArtifactNotACardType,
}

/// The `gx_state::mutant::on` name each engine point turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::TokenColourUnread, "token-colour-unread"),
    (M::NameSharesAnyNamed, "name-shares-any-named"),
    (M::TypeFilterReadsLastType, "type-filter-reads-last-type"),
    (M::TokenTypesUnread, "token-types-unread"),
];

/// No wrong engine is rule-wide: each is claim-scoped to its scenario.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped wrong engines: each kills its id on one scenario's `[expect]`.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokenColourUnread,
        &["200.3"],
        &["a-token-has-the-characteristic-parts"],
    ),
    (M::NameSharesAnyNamed, &["201.2a"], &["two-copies-share-a-name"]),
    (
        M::DfcBackNameUnnamed,
        &["201.4d"],
        &["every-face-of-a-card-may-be-named"],
    ),
    (
        M::AdventureNameUnnamed,
        &["201.4f"],
        &["every-face-of-a-card-may-be-named"],
    ),
    (
        M::CostColourRotated,
        &["202.2a"],
        &["colour-comes-from-the-mana-cost"],
    ),
    (
        M::CostColoursFirstOnly,
        &["202.2c"],
        &["colour-comes-from-the-mana-cost"],
    ),
    (
        M::IndicatorColourRotated,
        &["202.2e"],
        &["a-colour-indicator-gives-its-colour"],
    ),
    (
        M::CountNegatedTypesFirstOnly,
        &["205.2"],
        &["a-counted-pump-reads-negated-types-in-a-graveyard"],
    ),
    (
        M::TypeFilterReadsLastType,
        &["205.2b"],
        &["an-object-with-two-card-types-matches-both-filters"],
    ),
    (
        M::TokenTypesUnread,
        &["205.2c"],
        &["an-object-with-two-card-types-matches-both-filters"],
    ),
    (
        M::LandKeepsOneSupertype,
        &["205.4b"],
        &["a-legendary-snow-land-keeps-both-supertypes"],
    ),
    (M::CdaSetsPowerOnly, &["208.2a"], &["a-cda-sets-the-base-size"]),
    (
        M::SetPtAddsToBase,
        &["208.4"],
        &["a-set-then-a-pump-then-a-switch"],
    ),
    (
        M::SetPtReadsPowerTwice,
        &["208.4a"],
        &["a-set-then-a-pump-then-a-switch"],
    ),
    (
        M::LoyaltyReadsManaValue,
        &["209.1"],
        &["a-planeswalker-enters-with-printed-loyalty"],
    ),
    (
        M::DefenseReadsManaValue,
        &["210.1"],
        &["a-battle-enters-with-printed-defense"],
    ),
    (
        M::ArtifactNotACardType,
        &["300.1"],
        &["an-object-with-two-card-types-matches-both-filters"],
    ),
];

/// The colours rotated one place along white, blue, black, red, green.
fn rotated(c: u8) -> u8 {
    (c << 1 | c >> 4) & 0x1F
}

/// A layer-0 face as the wrong engine reads it (CR 202.2, 205.4b, 300.1).
pub(in crate::run::engine) fn face(ctx: &FaceCtx<'_>, f: &mut Face, m: Mutation) {
    const LEGENDARY_SNOW: u8 = 1 << 1 | 1 << 3;
    let indicator = ctx.unmasked_colours & !ctx.cost_colours;
    if f.keywords & kw::DEVOID == 0 {
        match m {
            Mutation::CostColourRotated => f.colours = rotated(ctx.cost_colours) | indicator,
            Mutation::CostColoursFirstOnly if f.colours.count_ones() > 1 => {
                f.colours = f.colours.isolate_lowest_one();
            }
            Mutation::IndicatorColourRotated => f.colours = ctx.cost_colours | rotated(indicator),
            _ => {}
        }
    }
    match m {
        Mutation::LandKeepsOneSupertype if f.types & LAND != 0 && f.supertypes & LEGENDARY_SNOW == LEGENDARY_SNOW => {
            f.supertypes &= !(1 << 3);
        }
        Mutation::ArtifactNotACardType => f.types &= !ARTIFACT,
        _ => {}
    }
}

/// A layers word's operation and size as the wrong engine reads them
/// (CR 208.2a, 208.4, 208.4a).
pub(in crate::run::engine) fn part(cda: bool, op: Op, p: i16, t: i16, m: Mutation) -> (Op, i16, i16) {
    match (m, op) {
        (Mutation::CdaSetsPowerOnly, Op::SetPt) if cda => (op, p, 0),
        (Mutation::SetPtAddsToBase, Op::SetPt) if !cda => (Op::ModPt, p, t),
        (Mutation::SetPtReadsPowerTwice, Op::SetPt) if !cda => (op, p, p),
        _ => (op, p, t),
    }
}

/// A counted set's packed argument as the wrong engine reads it: only the
/// lowest excluded card type stays (CR 205.2).
pub(in crate::run::engine) fn count(arg: u64, shift: u32, m: Mutation) -> u64 {
    if m != Mutation::CountNegatedTypesFirstOnly {
        return arg;
    }
    let field = (arg >> shift) & 0xFFFF;
    arg & !(0xFFFF << shift) | field.isolate_lowest_one() << shift
}

/// The loyalty (`loyalty`) or defense a def prints, as the wrong engine reads
/// it: the mana value (CR 209.1, 210.1).
pub(in crate::run::engine) fn printed(n: u8, mana_value: u8, (loyalty, m): (bool, Mutation)) -> u8 {
    match m {
        Mutation::LoyaltyReadsManaValue if loyalty => mana_value,
        Mutation::DefenseReadsManaValue if !loyalty => mana_value,
        _ => n,
    }
}

/// Whether the layout's back face name is no card name to choose: `base`
/// (a wrong engine that drops every back name), a double-faced card's (CR
/// 201.4d) or an adventurer's (CR 201.4f).
pub(in crate::run::engine) fn drops_back_name(row_layout: u8, base: bool, m: Mutation) -> bool {
    base || match m {
        Mutation::DfcBackNameUnnamed => matches!(row_layout, layout::TRANSFORMING | layout::MODAL),
        Mutation::AdventureNameUnnamed => row_layout == layout::ADVENTURE,
        _ => false,
    }
}
