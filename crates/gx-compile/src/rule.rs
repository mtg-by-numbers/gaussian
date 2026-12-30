//! `gx-compile::rule`: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1), as layer parts.
//!
//! A [`Rule`] is one part of the rules layer (CR 613.11, after the layers):
//! its [`Op::Rule`](crate::statics::Op::Rule) carries the rule's bit in the
//! word `gx_view::chars::ch_flag` holds, shifted down by four (the bits
//! here are the view's, `CANT_ATTACK >> 4` and so on; a test in
//! `gx-bench` holds the two lists equal). A static's part takes the
//! static's scope; a continuous effect's the effect's recipient
//! ([`crate::effects`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::statics::{Op, PartRow, Scope};
use gx_ir::rule::Rule;

/// What the compiler makes of a [`Rule`]: a flag of the object, or which family of check or
/// seat rule. Every site in `gx-compile` asks [`kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Flag(u16),
    Goad,
    Seat,
    TurnSeat,
    Tax,
    Lure,
    CombatReq,
    AttackWhere,
    Blocker,
    NoCombatDamage,
    /// An instruction of its own (`Effect::CantBeRegenerated`), never a part.
    NoRegen,
    /// Rows of the can't class, not a part (`crate::replace::cant`).
    CantHappen,
}

/// Whether `x` is a rule for players or for no combat damage, which no static of objects holds.
pub(crate) const fn for_players(x: &Rule) -> bool {
    matches!(kind(x), Kind::Seat | Kind::NoCombatDamage)
}

/// The one place that says what sort of rule `x` is: no `_` arm, so a new rule must choose.
pub(crate) const fn kind(x: &Rule) -> Kind {
    match x {
        Rule::CantAttack => Kind::Flag(CANT_ATTACK),
        Rule::CantBlock => Kind::Flag(CANT_BLOCK),
        Rule::CantBeBlocked => Kind::Flag(CANT_BE_BLOCKED),
        Rule::MustAttack => Kind::Flag(MUST_ATTACK),
        Rule::CantUntap => Kind::Flag(CANT_UNTAP),
        Rule::IgnoreDefender => Kind::Flag(IGNORE_DEFENDER),
        Rule::ToughnessDamage => Kind::Flag(TOUGHNESS_DAMAGE),
        Rule::CantActivate => Kind::Flag(CANT_ACTIVATE),
        Rule::Goad => Kind::Goad,
        Rule::NoMaxHandSize
        | Rule::ExtraLands(_)
        | Rule::Hexproof
        | Rule::Shroud
        | Rule::PlayerProtection(_)
        | Rule::UntapEachOtherStep
        | Rule::MayStayTapped
        | Rule::CantBeCountered
        | Rule::SpellsCantBeCountered(..)
        | Rule::NextSpellFlash(_)
        | Rule::NoLegendRule
        | Rule::DamageStays
        | Rule::DespiteHexproof
        | Rule::CantPlayLands
        | Rule::CantBeTargeted(_)
        | Rule::CantActivateSome(..)
        | Rule::LoyaltyMay(..)
        | Rule::CantBeCaused(..)
        | Rule::CantCrew
        | Rule::CrewsByToughness
        | Rule::SaddlesByToughness
        | Rule::CrewBonus(_)
        | Rule::SaddleBonus(_)
        | Rule::CantBeAttached(_)
        | Rule::DamageFloor(_)
        | Rule::UntapLimit(..)
        | Rule::DecidesBlocks
        | Rule::HandSizeBy(_)
        | Rule::HandSizeIs(_)
        | Rule::ManaBecomes(_)
        | Rule::ManaCostsLife
        | Rule::RadiationGainsLife
        | Rule::SurveilMore(_)
        | Rule::RevealFirstDraw { .. }
        | Rule::AttacksWithOne { .. }
        | Rule::PlotsTop(_)
        | Rule::AdditionalVote(_)
        | Rule::CantSearch
        | Rule::CantBecomeMonarch
        | Rule::KeepsAtZeroLife => Kind::Seat,
        Rule::FlashSpells(_) | Rule::CastFromGraveyard(_) => Kind::TurnSeat,
        Rule::DeclareCost { .. } => Kind::Tax,
        Rule::MustBeBlockedByAll | Rule::MustBeBlockedByAllMatching(_) => Kind::Lure,
        Rule::MustBeBlocked
        | Rule::MustBeBlockedBy(_)
        | Rule::MustBeBlockedByTwo
        | Rule::MustAttackThatCombat
        | Rule::MustAttackHostController
        | Rule::MayExert
        | Rule::MayEnlist
        | Rule::MustBlock
        | Rule::MustBlockObject(_)
        | Rule::MustAttackPlayer(_) => Kind::CombatReq,
        Rule::CantAttackYou { .. }
        | Rule::CantAttackUnless(_)
        | Rule::AttackNearest
        | Rule::CantBlockUnless(_)
        | Rule::CantAttackIf(_) => Kind::AttackWhere,
        Rule::BlockedBy(_)
        | Rule::MaxBlockers(_)
        | Rule::CantBlockMatching(_)
        | Rule::MinBlockers(_)
        | Rule::BlockExtra(_)
        | Rule::Company { .. }
        | Rule::BlocksDespite(_)
        | Rule::AssignAsUnblocked { .. } => Kind::Blocker,
        Rule::NoCombatDamage => Kind::NoCombatDamage,
        Rule::CantBeRegenerated => Kind::NoRegen,
        Rule::CantHappen(_) => Kind::CantHappen,
    }
}

/// The object can't attack (`ch_flag::CANT_ATTACK >> 4`).
pub const CANT_ATTACK: u16 = 1;
/// The object can't block (`ch_flag::CANT_BLOCK >> 4`).
pub const CANT_BLOCK: u16 = 2;
/// The object can't be blocked (`ch_flag::CANT_BE_BLOCKED >> 4`).
pub const CANT_BE_BLOCKED: u16 = 4;
/// The object attacks each combat if able (`ch_flag::MUST_ATTACK >> 4`, CR 508.1d).
pub const MUST_ATTACK: u16 = 8;
/// The object does not untap during its controller's untap step
/// (`ch_flag::spare::CANT_UNTAP << ch_flag::RULE_SPARE_SHIFT`, CR 502.3).
pub const CANT_UNTAP: u16 = 16;
/// All creatures able to block the object do so, from an effect
/// (`ch_flag::spare::BLOCKED_BY_ALL << ch_flag::RULE_SPARE_SHIFT`, CR 509.1c).
pub const BLOCKED_BY_ALL: u16 = 32;
/// The object must be blocked if able, from an effect
/// (`ch_flag::spare::BE_BLOCKED << ch_flag::RULE_SPARE_SHIFT`, CR 509.1c).
pub const BE_BLOCKED: u16 = 64;
/// An effect: the object attacks a named player if able
/// (`ch_flag::spare::ATTACK_PLAYER << ch_flag::RULE_SPARE_SHIFT`, CR 508.1d),
/// marked `gx_core::control::combat::require::ATTACK_PLAYER`.
pub const ATTACK_PLAYER: u16 = 512;
/// The register of the routine that holds an [`ATTACK_PLAYER`] part's seat.
pub const ATTACK_PLAYER_REG: i16 = 7;
/// An effect's goad: [`MUST_ATTACK`] and a `p` of the goad marker
/// (`gx_core::control::combat::require::GOAD`), which the program's part table
/// reads off this bit (CR 701.15a, 701.15b).
pub const GOAD: u16 = 1 << 15;
/// The object may attack although it has defender
/// (`ch_flag::spare::IGNORE_DEFENDER << ch_flag::RULE_SPARE_SHIFT`, CR 702.3b).
pub const IGNORE_DEFENDER: u16 = 128;
/// The object assigns combat damage by its toughness
/// (`ch_flag::spare::TOUGHNESS_DAMAGE << ch_flag::RULE_SPARE_SHIFT`, CR 510.1c).
pub const TOUGHNESS_DAMAGE: u16 = 256;
/// The object's activated abilities can't be activated
/// (`ch_flag::spare::CANT_ACTIVATE << ch_flag::RULE_SPARE_SHIFT`, CR 701.35a).
pub const CANT_ACTIVATE: u16 = 1024;

/// The rule bits that live in the flags byte (`ch_flag::RULE_BITS >> 4`).
pub const FLAG_BITS: u16 = CANT_ATTACK | CANT_BLOCK | CANT_BE_BLOCKED | MUST_ATTACK;
/// A rule the object has as a granted ability (CR 113.10, 613.1f): the part is
/// a layer-6 one, so a later "loses all abilities" removes it (CR 613.7). It
/// rides beside [`FLAG_BITS`] and sets no bit of the view.
pub const GRANTED: u16 = 1 << 14;
/// The object attacks in the combat phase that ends the effect, if able (CR 508.1d, 611.2a): no bit at all.
/// The declaration of attackers reads the record's duration (`ce::dur::END_OF_COMBAT_OF`).
pub const THAT_COMBAT: u16 = 0;
/// A live rules-only effect's scope names a resolving seat in
/// `CeRecord.regs[2]` (`gx_view::chars::ch_flag::RULE_LIVE_SEAT`; CR 611.2c, 115.1).
pub const LIVE_SEAT: u16 = 1 << 12;
/// A live rules-only effect's scope excludes a resolving object in
/// `CeRecord.regs[0..2]` (`gx_view::chars::ch_flag::RULE_LIVE_EXCLUDE`; CR 611.2c, 400.7).
pub const LIVE_EXCLUDE: u16 = 1 << 13;

/// One part of an effect's Ring-bearer designation (CR 701.54a, 701.54c): the
/// program's part table marks it with the Ring-bearer marker
/// (`gx_core::control::combat::require::RING_BEARER`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    /// Layer 4: the creature is legendary (CR 701.54c, level 1), marked.
    Legendary,
    /// The rules layer: the creature is marked for combat, so a creature of
    /// greater power can't block it (CR 701.54c, 509.1b), marked.
    Rule,
    /// Legendary with no marker: the wrong compile `ring-tempt-real-keeps-old-bearer`
    /// makes, which the replacement of the old bearer never finds.
    Unmarked,
}

/// One part of an effect's suspect designation (CR 701.60a, 701.60c): the program's part
/// table marks it with `gx_core::control::combat::require::SUSPECT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspect {
    /// Layer 6: the creature has menace, marked.
    Menace,
    /// The rules layer: the creature can't block, marked.
    CantBlock,
    /// Menace with no marker: the wrong compile `suspect-real-unmarked` makes, which neither
    /// a second suspect nor the end of one finds.
    Unmarked,
}

/// The rule bits of `x`, `None` for any rule that is not a layer bit.
pub const fn bits(x: &Rule) -> Option<u16> {
    match kind(x) {
        Kind::Flag(b) => Some(b),
        Kind::Goad
        | Kind::Seat
        | Kind::TurnSeat
        | Kind::Tax
        | Kind::Lure
        | Kind::CombatReq
        | Kind::AttackWhere
        | Kind::Blocker
        | Kind::NoCombatDamage
        | Kind::NoRegen
        | Kind::CantHappen => None,
    }
}

/// The part op of a rule change `x`, `None` for a combat tax.
pub const fn op(x: &Rule) -> Option<Op> {
    match bits(x) {
        Some(b) => Some(Op::Rule(b)),
        None => None,
    }
}

/// The part op of a rule change `x` that an effect makes (CR 611.2c): [`op`],
/// and the two block requirements that name no blocker, which a static
/// compiles to a combat check of its face instead (`crate::combat`).
pub const fn effect_op(x: &Rule) -> Option<Op> {
    match x {
        Rule::MustBeBlockedByAll => Some(Op::Rule(BLOCKED_BY_ALL)),
        Rule::MustBeBlocked => Some(Op::Rule(BE_BLOCKED)),
        Rule::Goad => Some(Op::Rule(GOAD)),
        Rule::MustAttackThatCombat => Some(Op::Rule(THAT_COMBAT)),
        _ => op(x),
    }
}

/// [`part`] of a rule change `x` of the static `s` (whose layer scope is `sc`):
/// "is goaded" (CR 701.15b) is the part `MUST_ATTACK` and, beside it, a combat
/// check pushed on `combat` that names the source's controller as the goader.
pub fn static_part(
    x: &Rule,
    s: &gx_ir::statics::StaticAbility,
    sc: &Scope,
    st: &crate::filter::Subtypes,
    combat: &mut Vec<gx_prog::combat::Check>,
) -> Result<PartRow, Refusal> {
    if !matches!(x, Rule::Goad) {
        return part(x, sc);
    }
    combat.push(crate::combat::goaded(&s.scope, s.cond.is_some(), st)?);
    Ok(PartRow {
        ext: 0,
        op: Op::Rule(MUST_ATTACK),
        scope: *sc,
    })
}

/// Refusal text for a rule that makes no layer part at `site` (`"part"` or `"effect"`).
pub(crate) fn refusal(x: &Rule, site: &str) -> Refusal {
    let what = match kind(x) {
        Kind::Seat => "player rule",
        Kind::Lure => "lure",
        Kind::CombatReq => "combat req",
        Kind::AttackWhere => "attack where",
        Kind::Goad => "goad",
        Kind::NoRegen => "regeneration ban",
        Kind::CantHappen => "event ban",
        Kind::Flag(_) | Kind::TurnSeat | Kind::Tax | Kind::Blocker | Kind::NoCombatDamage => {
            "combat tax"
        }
    };
    format!("engine:{what} {site}")
}

/// Compiles a rule change `x` of a static whose scope is `sc` into one part
/// row; a combat tax is [`crate::combat`]'s check, never a part.
pub fn part(x: &Rule, sc: &Scope) -> Result<PartRow, Refusal> {
    let op = op(x).ok_or_else(|| refusal(x, "part"))?;
    Ok(PartRow {
        ext: 0,
        op,
        scope: *sc,
    })
}
