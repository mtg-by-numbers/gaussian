//! `gx-prog::combat`: a face's combat requirement and cost checks
//! (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f), read through
//! `gx_view::ce::part::Program::combat_checks`.
//!
//! One [`Check`] is a static combat requirement or combat cost on a
//! permanent's face: block requirements ("blocks each combat if able",
//! "must be blocked if able", "all creatures able to block it do so"),
//! per-creature attack or block mana costs, and a restriction on which
//! creatures may block which others ("can't be blocked by ...", CR 509.1b,
//! the one rule the `chars` bits cannot hold: every bit of that byte is
//! taken). A face holds at most [`MAX_PER_FACE`] of them.
//!
//! Design: [10-combat.md](../../../docs/hld/10-combat.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Filter, Operand};
use crate::spell::Pips;

/// Most combat checks one face holds.
pub const MAX_PER_FACE: usize = 4;

/// In a granted static part's `ext` (`Op::Rule` with no rule bit): the creature
/// can't be blocked by more than the low byte's count, a limit that stands or
/// falls with the granted ability (CR 509.1b, 613.1f, 613.7, 611.2c).
pub const GRANTED_MAX_BLOCKERS: u16 = 0x8000;

/// What a combat check requires or taxes (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// No check.
    #[default]
    None = 0,
    /// Creatures in scope block each combat if able (CR 509.1c).
    BlockRequire = 1,
    /// Attackers in scope must be blocked if able, as [`be_blocked`] writes into the pips (CR 509.1c).
    BeBlockedRequire = 2,
    /// All creatures passing [`Check::by`] that are able to block an attacker
    /// in scope do so (CR 509.1c): [`Filter::ANY`] for every creature.
    LureRequire = 3,
    /// Per-creature mana cost to attack (CR 508.1g-508.1j).
    AttackCost = 4,
    /// Per-creature mana cost to block (CR 509.1d-509.1f).
    BlockCost = 5,
    /// Attackers in scope can't be blocked by blockers that pass [`Check::by`]
    /// (CR 509.1b), when they also pass [`Check::who`]. A [`Check::by`] of a player
    /// ([`Check::asks_player`]) is asked of the player who controls the blocker, the defending player;
    /// with [`flags::UNLESS`] that player's creatures may block, and no other's.
    CantBeBlockedBy = 6,
    /// Attackers in scope that pass [`Check::who`] can't be blocked by more
    /// than `n` creatures (CR 509.1b): `n` is the check's first pip byte
    /// ([`Check::pips`]`[0]`, at least 1).
    MaxBlockers = 7,
    /// Creatures in scope attack the controller of the permanent the source is
    /// attached to each combat if able (CR 508.1d). An effect's row over [`Scope::ThatPlayers`] has the player
    /// who made it in that place. With a [`Check::by`] they attack a player who is what it asks instead: one
    /// requirement, which an attack on any such player obeys.
    AttackHostController = 8,
    /// Creatures in scope that pass [`Check::who`] can't attack the source's
    /// controller, nor with [`flags::OR_PLANESWALKERS`] a planeswalker that
    /// player controls (CR 508.1c, 802.3a). A battle is attacked through its
    /// protector and is not "you".
    CantAttackYou = 9,
    /// Creatures in scope that pass [`Check::who`] can't attack a defender
    /// who controls no permanent that passes [`Check::by`], read with that
    /// defending player as "you" (CR 508.1c, 506.3), or who is not what the [`Check::by`] of a
    /// player asks ([`Check::asks_player`]). With [`company::ROLE`] 1: can't block unless the
    /// attacking player is (CR 506.2, 509.1b).
    CantAttackUnless = 10,
    /// Creatures in scope that pass [`Check::who`] are goaded by the source's
    /// controller now: they attack another player than that controller if
    /// able (CR 701.15b). A static's "is goaded"; the requirement to attack is
    /// its own layer part.
    GoadedBySource = 11,
    /// Optional attack cost: the attacking player may exert this creature as
    /// it attacks (CR 701.43d, 508.1g). When `pips[0] != 0`, trigger index
    /// `pips[0] - 1` of the same face is its linked trigger (CR 607.2h).
    MayExert = 12,
    /// Creatures in scope that pass [`Check::who`] can block an additional
    /// `n` creatures each combat (CR 509.1a, "can block an
    /// additional creature"): `n` is the check's first pip byte
    /// ([`Check::pips`]`[0]`, at least 1; [`ANY_NUMBER`] is any number), or with
    /// [`Check::each`] so many for each of [`Check::times`], read as blockers are declared;
    /// several add.
    BlockExtra = 13,
    /// Attackers in scope that pass [`Check::who`] can't be blocked except by
    /// `n` or more creatures (CR 509.1b, 702.111a): `n` is the check's first
    /// pip byte ([`Check::pips`]`[0]`, at least 2).
    MinBlockers = 14,
    /// Optional attack cost: the attacking player may tap one untapped creature
    /// they control that is not attacking as this creature attacks, and it gets
    /// +X/+0 until end of turn, X the tapped creature's power (CR 702.154a).
    /// [`Check::scope`] is [`Scope::SelfOnly`]; `pips[0]` is unused (0).
    MayEnlist = 15,
    /// The creature assigns no combat damage (CR 510.1a): from a resolving
    /// effect's one locked object only (`Program::effect_block`).
    NoCombatDamage = 16,
    /// A creature in scope that passes [`Check::who`] assigns its combat damage as though it
    /// weren't blocked (CR 510.1c, 609.4): `pips[0]` 1 always, 0 if its controller so chooses.
    AssignAsUnblocked = 17,
    // 18 is reserved.
    /// A creature in scope that passes [`Check::who`] is declared only with at least as many other
    /// creatures, and at most as many, as [`company`] writes into the pips (CR 506.5, 508.1c, 509.1b).
    /// The least counts those that pass [`Check::by`], read with the check's source as "this".
    Company = 19,
    /// Blockers in scope that pass [`Check::who`] can block an attacker as though the evasion ability
    /// [`despite`] writes into the pips were not in the way (CR 509.1b, 609.4, 702.14c, 702.28b).
    Despite = 20,
    /// Creatures in scope that pass [`Check::who`] attack only the living opponent of their controller who sits
    /// nearest on the side its source chose, and that player's planeswalkers (CR 508.1c, 802.3a): the word 0 is
    /// left, the next in turn order, and 1 right. With nothing chosen the check bars nothing.
    AttackNearest = 21,
    /// No combat check but a rule of a resolving effect (`Program::effect_block`): a permanent in scope that
    /// passes [`Check::who`] can't be the target of what passes [`Check::by`] (CR 115.1, 101.2).
    CantBeTargeted = 22,
    /// Creatures in scope that pass [`Check::who`] can attack as though what [`attack_despite`] writes into the pips
    /// did not keep them from it (CR 302.6, 508.1a, 609.4, 702.3b): any defender, or with a [`Check::by`] of a
    /// player only a player who is what it asks, and with [`flags::OR_PLANESWALKERS`] their planeswalkers.
    AttackDespite = 23,
    /// Only the objects that its effect locked can attack (CR 508.1c, 611.2c); a check of an effect alone.
    OnlyTheseAttack = 26,
    /// No more than `pips[0]` creatures may be declared as attackers attacking a permanent in scope that
    /// passes [`Check::who`] each combat (CR 508.1c).
    MaxAttackersOnPermanent = 27,
}

/// The pip byte of a [`Kind::AttackDespite`] check: what it passes over.
pub mod attack_despite {
    /// Where it is, one of [`SICK`] and [`DEFENDER`].
    pub const WHAT: usize = 1;
    /// That its controller has not controlled it since the turn began: "as though it had haste" (CR 302.6).
    pub const SICK: u8 = 1;
    /// Defender (CR 702.3b).
    pub const DEFENDER: u8 = 2;
}

/// The pip bytes of a [`Kind::Despite`] check: which ability it passes over.
pub mod despite {
    /// A landwalk byte as `Face::landwalk` holds it (CR 702.14a); 0 with [`EVERY`].
    pub const WALK: usize = 0;
    /// 1 for landwalk of every kind.
    pub const EVERY: usize = 1;
    /// What is read as other than it is: [`NO_WALK`], [`NO_SHADOW`], [`HAS_SHADOW`] or [`UNTAPPED`].
    pub const WHAT: usize = 2;
    /// The attacker has not the landwalk of [`WALK`] and [`EVERY`].
    pub const NO_WALK: u8 = 0;
    /// The attacker has no shadow.
    pub const NO_SHADOW: u8 = 1;
    /// The blocker has shadow.
    pub const HAS_SHADOW: u8 = 2;
    /// The blocker is untapped (CR 509.1a).
    pub const UNTAPPED: u8 = 3;
}

/// The pip byte of a [`Kind::BeBlockedRequire`] check: what obeys it (CR 509.1c).
pub mod be_blocked {
    /// Where it is.
    pub const WHAT: usize = 0;
    /// One creature.
    pub const ONE: u8 = 0;
    /// Two creatures or more. Never the only requirement of its source: it stands beside a
    /// [`ONE`], so a second creature never obeys more than the first.
    pub const TWO: u8 = 1;
    /// One creature that passes [`super::Check::by`].
    pub const KIND: u8 = 2;
    /// Exactly one creature: a second one breaks it.
    pub const EXACTLY_ONE: u8 = 3;
}

/// The pip bytes of a [`Kind::Company`] check.
pub mod company {
    use super::Pips;

    /// The declaration it is about: 0 of attackers, 1 of blockers.
    pub const ROLE: usize = 0;
    /// How many others must be declared with it.
    pub const LEAST: usize = 1;
    /// How many others may be: 0, 1, or [`NO_LIMIT`].
    pub const MOST: usize = 2;
    /// The [`MOST`] of a creature that any number of others may be declared with.
    pub const NO_LIMIT: u8 = u8::MAX;

    /// The pips that say so. The last byte stays free for the check's condition.
    #[must_use]
    pub const fn pips(blocks: bool, least: u8, most: u8) -> Pips {
        [blocks as u8, least, most, 0, 0, 0, 0, 0]
    }
}

/// The count of a [`Kind::BlockExtra`] check of a creature that can block any number of
/// creatures (CR 509.1a).
pub const ANY_NUMBER: u8 = u8::MAX;

/// Which creatures or pairs a combat check applies to, relative to its source
/// permanent's slot, attachment link and layer-2 controller.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// The source permanent itself.
    #[default]
    SelfOnly = 0,
    /// The permanent the source is attached to (CR 301.5f, 303.4m).
    Attached = 1,
    /// Creatures controlled by the source's controller.
    YourCreatures = 2,
    /// Creatures controlled by opponents of the source's controller.
    OpponentsCreatures = 3,
    /// Every creature.
    AllCreatures = 4,
    /// Any creature attacking the source's controller (CR 508.1h).
    AttackingYou = 5,
    /// Any creature blocking the source itself (CR 509.1d).
    BlockingThis = 6,
    /// Any creature blocking a creature the source's controller controls (CR 509.1d).
    BlockingYours = 7,
    /// Any creature attacking the source's controller or a planeswalker that
    /// player controls (CR 508.1h).
    AttackingYouOrYours = 8,
    /// Any creature attacking a planeswalker the source's controller controls (CR 508.1h).
    AttackingYours = 10,
    /// Any creature blocking the creature the source is attached to (CR 509.1d).
    BlockingAttached = 11,
    /// Creatures controlled by the player an effect names, whom its record holds (CR 611.2a, 109.4).
    ThatPlayers = 9,
}

/// One combat requirement or cost check of a face.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Check {
    /// What the check requires or taxes.
    pub kind: Kind,
    /// Which creatures or pairs it applies to.
    pub scope: Scope,
    /// Check flags ([`flags`]): 0 for a mandatory cost and requirement.
    pub flags: u8,
    /// Mana cost in [`Pips`] order (for [`Kind::AttackCost`] and [`Kind::BlockCost`]); for every
    /// other kind the first byte is its number and the last its condition ([`Check::cond`]).
    pub pips: Pips,
    /// The generic mana a cost has beside [`Self::pips`] for each one of the number [`Self::times`], which is
    /// read as the total cost is determined (CR 508.1h, 509.1d): of the source, or with [`flags::OF_IT`] of the
    /// creature that is declared.
    pub each: u8,
    /// The number of [`Self::each`]; [`Operand::NONE`] for a check that counts nothing.
    pub times: Operand,
    /// Which attackers of the scope a [`Kind::CantBeBlockedBy`] check covers,
    /// tested on their current characteristics with the source's controller
    /// as "you" (CR 109.5, 509.1b): [`Filter::ANY`] for all of them. Of a cost, which creatures that attack or
    /// block have it.
    pub who: Filter,
    /// Blocker filter (tested with the source's controller as "you" and the
    /// source as `ctx.self`, CR 109.5): for [`Kind::CantBeBlockedBy`], which
    /// blockers may not block (`Filter::ANY` = can't be blocked, CR 509.1b);
    /// for [`Kind::LureRequire`], which blockers are required to block
    /// (`Filter::ANY` = all creatures able to block, CR 509.1c); for [`Kind::BlockCost`], which attackers
    /// a block costs for (CR 509.1d).
    pub by: Filter,
}

/// Game-state conditions on a combat check (CR 611.3a): a check whose
/// condition does not hold at the declaration is not collected, so its
/// requirement or tax is not charged at all.
///
/// `Check::flags` holds a bitwise or of these.
pub mod flags {
    /// The check applies only while its source is untapped (CR 110.5).
    pub const SOURCE_UNTAPPED: u8 = 1;
    /// The check applies only while its source is an attacking creature
    /// (CR 506.4).
    pub const SOURCE_ATTACKING: u8 = 2;
    /// A [`super::Kind::CantAttackYou`] check also covers the planeswalkers
    /// its controller controls (CR 508.1c).
    pub const OR_PLANESWALKERS: u8 = 4;
    /// The check applies only while its source is attacking and no other
    /// creature is (CR 506.5).
    pub const SOURCE_ATTACKING_ALONE: u8 = 8;
    /// The check applies only while the permanent its source is attached to
    /// is attacking and no other creature is (CR 506.5, 303.4).
    pub const HOST_ATTACKING_ALONE: u8 = 16;
    /// The check applies only while its source's controller has an enduring
    /// story (CR 702.195b, 611.3a).
    pub const ENDURING_STORY: u8 = 32;
    /// The [`super::Kind::CantAttackUnless`] check forbids a defender who does control one
    /// ("can't attack if defending player controls ...", CR 508.1c).
    pub const DEFENDER_CONTROLS: u8 = 64;
    /// A [`super::Kind::CantAttackYou`] check, which has no other use for this bit, names its
    /// source's owner and not its controller (CR 108.3, 508.1c).
    pub const OWNER: u8 = DEFENDER_CONTROLS;
    /// A [`super::Kind::CantAttackUnless`] check, which has no other use for this bit, names the player attacked
    /// and nothing of theirs: a planeswalker of that player may be attacked (CR 508.1b, 508.1c).
    pub const PLAYER_ONLY: u8 = OR_PLANESWALKERS;
    /// A [`super::Kind::CantBeBlockedBy`] check, which has no other use for this bit, asks its question of a
    /// player the other way round: "can't be blocked unless defending player ..." (CR 509.1b).
    pub const UNLESS: u8 = DEFENDER_CONTROLS;
    /// A [`super::Kind::CantAttackYou`] check covers each permanent its controller controls, a planeswalker or
    /// a battle, and not that player (CR 310.9, 508.1b, 508.1c); with a [`super::Check::by`] each permanent that
    /// passes it.
    pub const PERMANENTS: u8 = 128;
    /// A cost, which has no other use for this bit, reads its number of the creature that is declared and not of
    /// its source: "for each counter on that creature" (CR 508.1h).
    pub const OF_IT: u8 = PERMANENTS;
}

impl Check {
    /// A check that does nothing.
    pub const NONE: Check = Check {
        kind: Kind::None,
        scope: Scope::SelfOnly,
        flags: 0,
        pips: [0; 8],
        each: 0,
        times: Operand::NONE,
        who: Filter::ANY,
        by: Filter::ANY,
    };

    /// Whether [`Check::by`] asks what a player is, not what they control.
    pub fn asks_player(&self) -> bool {
        self.by.holds(crate::filter::atom::SEAT_QUALITY)
    }

    /// The place of the condition in [`Check::pips`] of a check that is no cost.
    const COND: usize = 7;

    /// The condition the check holds under (CR 611.3a), as [`crate::player_rule::gate`] writes the
    /// place of a row of its face's `Program::repl_cond`; 0 for none. A cost has none: all its
    /// bytes are mana.
    pub const fn cond(&self) -> u8 {
        cond_of(self.kind, &self.pips)
    }

    /// The check with the condition `n`; `None` for a cost.
    #[must_use]
    pub const fn with_cond(mut self, n: u8) -> Option<Check> {
        if matches!(self.kind, Kind::AttackCost | Kind::BlockCost) {
            return None;
        }
        self.pips[Self::COND] = n;
        Some(self)
    }
}

/// [`Check::cond`] of a check of `kind` with these `pips`.
pub const fn cond_of(kind: Kind, pips: &Pips) -> u8 {
    match kind {
        Kind::AttackCost | Kind::BlockCost => 0,
        _ => pips[Check::COND],
    }
}
