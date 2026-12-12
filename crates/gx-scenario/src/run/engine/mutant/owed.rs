//! `gx-scenario::run::engine::mutant::owed`: mutations for rules that were
//! built before they had scenarios (scen-owed, gx-5ce0): casting and
//! resolving (601.2a, 608.3), the combat steps (508.8, 510.3), seat checks
//! (704.5b, 704.5c), damage results (120.3, 608.2h), attachments (701.3d)
//! and the keywords the card table drops. The deck-check ones (903.5a to
//! 903.5c) live in `deck`, the equip one (701.3c) in `program`. Each breaks
//! the store around one action, outside `emit`: a fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::facet;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, DREW_EMPTY, Pos, status};
use gx_view::ce::part::{Program, attach};
use gx_view::chars::kw;

group! {
    Owed;
    /// A cast leaves the card where it was: it never moves to the stack (CR 601.2a).
    CastLeavesNoStack,
    /// A permanent spell that resolves goes to its owner's graveyard (CR 608.3).
    PermanentSpellLost,
    /// The combat damage step gives no priority: the turn goes on to end of combat (CR 510.3).
    DamageStepWithoutPriority,
    /// No attackers declared skips nothing: the turn goes on to the damage step (CR 508.8).
    NoAttackersNoSkip,
    /// State-based actions never see a seat that drew from an empty library (CR 704.5b).
    DrewEmptyIgnored,
    /// State-based actions never see ten or more poison counters (CR 704.5c).
    PoisonIgnored,
    /// Damage dealt by an op changes no life total, damage or counter (CR 120.3, 120.3a, 120.3c, 120.3e).
    DamageResultsDropped,
    /// Damage from a source that left its zone is not dealt (CR 608.2h).
    DepartedSourceHarmless,
    /// An unattached permanent leaves the battlefield for its owner's graveyard (CR 701.3d).
    UnattachedLeaves,
    /// The card table drops flash (CR 702.8a).
    NoFlash,
    /// The card table drops hexproof (CR 702.11b).
    NoHexproof,
    /// The card table drops shroud (CR 702.18a).
    NoShroud,
    /// The card table drops intimidate (CR 702.13b).
    NoIntimidate,
    /// The card table drops shadow (CR 702.28b).
    NoShadow,
    /// The card table drops horsemanship (CR 702.31b).
    NoHorsemanship,
    /// The card table drops fear (CR 702.36b).
    NoFear,
    /// The card table drops skulk (CR 702.118b).
    NoSkulk,
    /// The card table drops every evasion keyword, and an effect's "can't be
    /// blocked" part sets no rule bit (CR 509.1b).
    EvasionIgnored,
    /// A spell with no effect (no routine, or one of `RET` alone) never
    /// leaves the stack as it resolves: a permanent spell does not enter the
    /// battlefield (CR 608.3a). Its scenario,
    /// `608/a-creature-spell-with-no-effect-enters.scn`, covers a routine of
    /// `RET` alone (a `def` with a `cost` always compiles one); the
    /// routine-less stub (`compiled = false`) is covered by
    /// `crates/gx-core/tests/cast_resolve.rs`.
    StubSpellStays,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::DamageResultsDropped, &["120.3c"]),
    (M::CastLeavesNoStack, &["601.2a", "405.1"]),
    (M::PermanentSpellLost, &["608.3", "110.4b", "110.4"]),
    (M::DamageStepWithoutPriority, &["510.3"]),
    (M::NoAttackersNoSkip, &["508.8"]),
    (M::DrewEmptyIgnored, &["704.5b"]),
    (M::PoisonIgnored, &["704.5c"]),
    (M::DamageResultsDropped, &["120.3", "120.3a", "120.3c", "120.3e"]),
    (M::UnattachedLeaves, &["701.3d"]),
    (M::NoFlash, &["702.8a"]),
    (M::NoHexproof, &["702.11b"]),
    (M::NoShroud, &["702.18a"]),
    (M::NoIntimidate, &["702.13b"]),
    (M::NoShadow, &["702.28b"]),
    (M::NoHorsemanship, &["702.31b"]),
    (M::NoFear, &["702.36b"]),
    (M::NoSkulk, &["702.118b"]),
    (M::StubSpellStays, &["608.3a"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DepartedSourceHarmless,
        &["608.2h"],
        &[
            "damage-from-a-departed-source",
            "sacrificed-source-damage-triggers-filtered-watcher",
        ],
    ),
    // `EvasionIgnored` breaks the two mechanisms CR 509.1b had when the row
    // was written, an evasion keyword and an effect's "can't be blocked" rule
    // bit, so it is scoped to the scenarios that use one of them: a
    // "can't be blocked by ..." check (M1L-7) is neither.
    (
        M::EvasionIgnored,
        &["509.1b"],
        &[
            "a-block-restriction-with-an-unless-reads-current-power",
            "a-menace-attacker-is-never-left-with-one-blocker",
            "an-unblockable-grant-on-one-target-follows-it",
            "unpayable-taxed-blocker-cannot-cover-menace-requirement",
            "fear-blocked-by-black-or-artifact",
            "fear-twice-blocked-by-black-or-artifact",
            "horsemanship-blocked-only-by-riders",
            "horsemanship-twice-blocked-only-by-riders",
            "intimidate-needs-a-shared-colour",
            "shadow-blocked-only-by-shadow",
            "shadow-twice-blocked-only-by-shadow",
            "skulk-not-blocked-by-greater-power",
            "skulk-twice-not-blocked-by-greater-power",
        ],
    ),
];

/// The declare attackers, combat damage and end of combat indexes of `dsl::STEPS`.
const ATTACKERS: u8 = 5;
const DAMAGE: u8 = 7;
const END_COMBAT: u8 = 8;

/// What an owed mutation hid or saw before an action.
#[derive(Default)]
pub(super) struct Owed {
    /// The action's op and its first register, when it was an `op`.
    op: Option<(Opcode, u32)>,
    /// (seat, poison) hidden from a decision verb.
    seats: Vec<(usize, u32)>,
}

impl Mutation {
    /// The keyword bits the card table drops under an owed mutation.
    pub(in crate::run::engine) fn owed_keywords(self) -> u64 {
        match self {
            Mutation::NoFlash => kw::FLASH,
            Mutation::NoHexproof => kw::HEXPROOF,
            Mutation::NoShroud => kw::SHROUD,
            Mutation::NoIntimidate => kw::INTIMIDATE,
            Mutation::NoShadow => kw::SHADOW,
            Mutation::NoHorsemanship => kw::HORSEMANSHIP,
            Mutation::NoFear => kw::FEAR,
            Mutation::NoSkulk => kw::SKULK,
            Mutation::EvasionIgnored => {
                kw::FLYING
                    | kw::MENACE
                    | kw::INTIMIDATE
                    | kw::SHADOW
                    | kw::HORSEMANSHIP
                    | kw::FEAR
                    | kw::SKULK
            }
            _ => 0,
        }
    }
}

impl<G: Layout> Game<G> {
    /// Hides from a decision verb the poison counters the mutation ignores
    /// (704.5c), and notes an `op`'s code.
    pub(super) fn owed_before(&mut self, code: Option<Opcode>, regs: &[u32; 8]) -> Owed {
        let mut o = Owed {
            op: code.map(|c| (c, regs[0])),
            seats: Vec::new(),
        };
        if code.is_some() || self.mutation != Mutation::PoisonIgnored {
            return o;
        }
        for si in 0..self.seats as usize {
            let Some(s) = self.g.regions().seats.get_mut(si) else {
                continue;
            };
            let p = u32::from(s.poison);
            if p < 10 {
                continue;
            }
            s.poison = 0;
            o.seats.push((si, p));
            self.touched(None, Some(si), facet::SEAT_COUNTERS);
        }
        o
    }

    /// Restores what [`Game::owed_before`] hid, then breaks the store after
    /// the action as the owed mutation says.
    pub(super) fn owed_after(&mut self, b: &Before) -> Result<(), Refusal> {
        for &(si, p) in &b.owed.seats {
            if let Some(s) = self.g.regions().seats.get_mut(si) {
                s.poison = s.poison.saturating_add(p as _);
            }
            self.touched(None, Some(si), facet::SEAT_COUNTERS);
        }
        if self.mutation == Mutation::DrewEmptyIgnored {
            self.forget_empty_draws();
        }
        let cursor = self.g.regions().turn_plan.cursor;
        let to = match self.mutation {
            Mutation::DamageStepWithoutPriority if b.decided && cursor == DAMAGE => END_COMBAT,
            Mutation::NoAttackersNoSkip
                if b.decided && b.cursor == ATTACKERS && cursor == END_COMBAT =>
            {
                DAMAGE
            }
            _ => cursor,
        };
        if to != cursor {
            self.g.regions().turn_plan.cursor = to;
            self.touched(None, None, facet::TURN_PLAN);
        }
        match (self.mutation, b.owed.op) {
            (Mutation::DamageResultsDropped, Some((Opcode::DealDamage, _))) => {
                self.undo_op_damage(b, true);
            }
            (Mutation::DepartedSourceHarmless, Some((Opcode::DealDamage, src))) => {
                let gone = store::resolve(self.g.regions().slots, ObjRef::from_u32(src)).is_none();
                if gone {
                    self.undo_op_damage(b, false);
                }
            }
            (Mutation::DepartedSourceHarmless, None) => {
                super::cr2_combat::drop_ability_source_lki(self, false)?;
            }
            (Mutation::UnattachedLeaves, Some((Opcode::Unattach, _))) => self.owed_moves(b)?,
            (
                Mutation::CastLeavesNoStack
                | Mutation::PermanentSpellLost
                | Mutation::StubSpellStays,
                None,
            ) => {
                self.owed_moves(b)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// No seat keeps the drew-from-empty mark past an action (704.5b broken).
    fn forget_empty_draws(&mut self) {
        for si in 0..self.seats as usize {
            let marked = self.g.regions().seats.get_mut(si).is_some_and(|s| {
                let m = s.flags & DREW_EMPTY != 0;
                s.flags &= !DREW_EMPTY;
                m
            });
            if marked {
                self.touched(None, Some(si), facet::SEAT_STATUS);
            }
        }
    }

    /// Puts back the life totals and, with `objects`, the damage, counters
    /// and deathtouch marks an op's damage wrote (120.3 broken).
    fn undo_op_damage(&mut self, b: &Before, objects: bool) {
        for (si, l) in b.lives.iter().enumerate() {
            self.set_life(si, *l);
        }
        if !objects {
            return;
        }
        for (i, old) in b.slots.iter().enumerate() {
            let same = self
                .g
                .regions()
                .slots
                .get(i)
                .is_some_and(|s| s.zone == old.zone && s.incarnation == old.incarnation);
            if same {
                self.write_slot(i, |s| {
                    s.damage = old.damage;
                    s.counters_0 = old.counters_0;
                    s.counters_1 = old.counters_1;
                    s.counters_2 = old.counters_2;
                    s.status =
                        (s.status & !status::DEATHTOUCHED) | (old.status & status::DEATHTOUCHED);
                });
            }
        }
    }

    /// Whether spell routine `r` has no effect: none at all (a stub), or
    /// one whose every op is `RET` (a def with a cost alone; 608.3a).
    fn no_effect(&self, r: u16) -> bool {
        self.prog.spell_by_routine(r).is_none_or(|sp| {
            sp.ops
                .iter()
                .all(|&op| gx_prog::op::Instr::decode(op).is_ok_and(|i| i.op == Opcode::Ret))
        })
    }

    /// The zone moves of the owed mutations: a cast card back to its
    /// owner's hand (601.2a), a resolved permanent spell or an unattached
    /// permanent on to its owner's graveyard (608.3, 701.3d).
    fn owed_moves(&mut self, b: &Before) -> Result<(), Refusal> {
        let n = self.n();
        let none = ObjRef::NONE.to_u32();
        let (stack, bf) = (zone::stack(n), zone::battlefield(n));
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            let owner = usize::from(now.owner());
            let to = match self.mutation {
                Mutation::CastLeavesNoStack
                    if old.zone == zone::hand(owner) && now.zone == stack =>
                {
                    zone::hand(owner)
                }
                Mutation::PermanentSpellLost
                    if old.zone == stack
                        && now.zone == bf
                        && self.prog.face(now.card, now.face).attach != attach::AURA =>
                {
                    zone::graveyard(owner)
                }
                Mutation::StubSpellStays
                    if old.zone == stack
                        && now.zone != stack
                        && now.zone != zone::NONE
                        && old.stack_source == 0
                        && self.no_effect(old.stack_ability) =>
                {
                    stack
                }
                Mutation::UnattachedLeaves
                    if old.zone == bf
                        && now.zone == bf
                        && old.attached != none
                        && now.attached == none =>
                {
                    zone::graveyard(owner)
                }
                _ => continue,
            };
            self.move_slot_dirty(i, now.zone, to, Pos::Top)?;
        }
        Ok(())
    }
}
