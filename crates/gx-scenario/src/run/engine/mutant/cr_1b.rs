//! `gx-scenario::run::engine::mutant::cr_1b`: the wrong engines of CR 109 to
//! 123 that the other groups do not own: life from damage (119.2), damage to
//! objects that take none (120.1a), marked damage (120.6), drawing (121.2,
//! 121.4), counters (122.1a, 122.1f, 122.3, 122.5) and the state-based check
//! before priority (117.5). Each edits an `op`'s registers before it runs,
//! or the store after the action, outside `emit`. A fixture, never a game.

use super::super::{Game, Layout};
use super::{Before, Mutation};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::facet;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, DREW_EMPTY, Pos, status};
use gx_view::ce::part::Program;
use gx_view::sba_cand::{counter, ty};

group! {
    Cr1b;
    /// Damage dealt to a player takes no life from it (CR 119.2).
    LifeKeptOnDamage,
    /// Damage is marked on a permanent that is not a creature, planeswalker
    /// or battle (CR 120.1a).
    DamageHitsAnyPermanent,
    /// Marked damage goes at the next decision, not at cleanup (CR 120.6).
    DamageClearedEarly,
    /// An instruction to draw several cards draws one (CR 121.2).
    DrawsOnlyOne,
    /// A draw from an empty library is forgotten at once (CR 121.4).
    EmptyDrawForgotten,
    /// A gain of 0 life is a gain of 1 (CR 119.9). It makes a gain event,
    /// so it breaks 119.9, never 119.10's replacement (#807).
    ZeroGainIsGain,
    /// A payment of 0 life is one that cannot be made (CR 119.4b).
    ZeroLifeUnpayable,
    /// Damage of 0 is dealt as 1 (CR 120.8, 614.7a, 603.2g).
    ZeroDamageIsDealt,
    /// Only a creature deals damage (CR 120.2, 120.2b).
    NoncreatureSourceHarmless,
    /// Counters on a player are not kept (CR 122.1).
    PlayerCountersDropped,
    /// A tapped permanent untaps at the next decision (CR 110.5c).
    TappedStatusLost,
    /// A spell or Aura spell is cast with no target chosen (CR 115.1a, 115.1b).
    SpellTargetsDropped,
    /// A spell that is not an instant is cast at instant timing
    /// (CR 117.1a, 301.1, 302.1, 303.1).
    NonInstantAnyTime,
    /// An activated ability is activated only as a sorcery (CR 117.1b).
    ActivatedAsSorceryOnly,
    /// A spell's mana cost is nothing (CR 118.3, 118.3a).
    ManaCostFree,
    /// A cost's life payment is not made (CR 118.3b).
    LifePaymentSkipped,
    /// A cast card never leaves the hand for the stack (CR 112.1).
    SpellStaysInHand,
    /// A seat's loss is not applied until the next decision (CR 117.5).
    LossDeferred,
    /// Ten poison counters lose nothing (CR 122.1f).
    PoisonLossDeferred,
    /// +1/+1 counters add nothing to power and toughness (CR 122.1a).
    PlusCountersIgnored,
    /// +1/+1 and -1/-1 counters on one permanent stay (CR 122.3).
    CountersStay,
    /// Moving counters copies them: the first object keeps its own (CR 122.5).
    MovedCountersCopied,
    /// A token copy enters with the tapped status of the permanent it copied (CR 110.5a).
    CopyKeepsStatus,
    /// A spell copy on the stack is not offered as a `target spell` candidate (CR 112.1a).
    SpellCopyNotASpell,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::LifeKeptOnDamage, &["119.2"]),
    (M::DamageHitsAnyPermanent, &["120.1", "120.1a"]),
    (M::DamageClearedEarly, &["120.6"]),
    (M::DrawsOnlyOne, &["121.2"]),
    (M::EmptyDrawForgotten, &["121.4"]),
    (M::ZeroGainIsGain, &["119.9"]),
    (M::ZeroLifeUnpayable, &["119.4b"]),
    (M::ZeroDamageIsDealt, &["120.8"]),
    (M::ZeroDamageIsDealt, &["614.7a", "603.2g"]),
    (M::NoncreatureSourceHarmless, &["120.2", "120.2b"]),
    (M::PlayerCountersDropped, &["122.1"]),
    (M::TappedStatusLost, &["110.5", "110.5c"]),
    (M::SpellTargetsDropped, &["115.1a", "115.1b"]),
    (M::NonInstantAnyTime, &["117.1a", "301.1", "302.1", "303.1"]),
    (M::ActivatedAsSorceryOnly, &["117.1b"]),
    (M::ManaCostFree, &["118.3", "118.3a"]),
    (M::LifePaymentSkipped, &["118.3b"]),
    (M::SpellStaysInHand, &["112.1"]),
    (M::LossDeferred, &["117.5", "117.2d"]),
    (M::PoisonLossDeferred, &["122.1f"]),
    (M::PlusCountersIgnored, &["122.1a"]),
    (M::CountersStay, &["122.3"]),
    (M::MovedCountersCopied, &["122.5"]),
    (M::CopyKeepsStatus, &["110.5a"]),
    (M::SpellCopyNotASpell, &["112.1a"]),
];

/// The module each declared wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // Non-instant spells are given instant timing: the sorcery-speed gate is bypassed.
    (M::NonInstantAnyTime, "gx-core::control::cast"),
];

/// What these mutations saw before an action.
#[derive(Default)]
pub(super) struct Saved {
    /// The action's op, when it was an `op`.
    op: Option<Opcode>,
    /// The mask of seats that left the game (`seat_fields[4]`).
    left: u8,
    /// Each seat's poison counters.
    poison: [u16; 8],
}

/// The seat header byte of the mask of seats that left the game.
const LEFT: usize = 4;

impl<G: Layout> Game<G> {
    /// What the action is, before it runs.
    pub(super) fn cr_1b_before(&mut self, code: Option<Opcode>) -> Saved {
        let r = self.g.regions();
        let mut poison = [0u16; 8];
        for (p, s) in poison.iter_mut().zip(r.seats.iter()) {
            *p = s.poison;
        }
        Saved {
            op: code,
            left: r.header.seat_fields[LEFT],
            poison,
        }
    }

    /// An `op`'s registers as the wrong engine reads them.
    pub(in crate::run::engine) fn cr_1b_regs(
        &mut self,
        code: Opcode,
        mut regs: [u32; 8],
    ) -> [u32; 8] {
        match (self.mutation, code) {
            (Mutation::DrawsOnlyOne, Opcode::Draw) => regs[1] = regs[1].min(1),
            (Mutation::ZeroGainIsGain, Opcode::GainLife) if regs[1] == 0 => regs[1] = 1,
            (Mutation::ZeroLifeUnpayable, Opcode::PayLife) if regs[1] == 0 => regs[1] = u32::MAX >> 1,
            (Mutation::ZeroDamageIsDealt, Opcode::DealDamage) if regs[2] == 0 => regs[2] = 1,
            (
                Mutation::NoncreatureSourceHarmless,
                Opcode::DealDamage | Opcode::DealDamageExcess,
            ) => {
                let slots = self.g.regions().slots;
                let src = store::resolve(slots, ObjRef::from_u32(regs[0]));
                let creature = src.is_some_and(|i| {
                    let s = slots[i as usize];
                    self.prog.face(s.card, s.face).types & ty::CREATURE != 0
                });
                if !creature {
                    regs[2] = 0;
                }
            }
            _ => {}
        }
        regs
    }

    /// Breaks the store after an action under a `cr_1b` mutation.
    pub(super) fn cr_1b_after(&mut self, b: &Before) -> Result<(), Refusal> {
        let m = self.mutation;
        match m {
            Mutation::LifeKeptOnDamage if b.cr.op == Some(Opcode::DealDamage) => {
                self.restore_lives(b);
            }
            Mutation::DamageHitsAnyPermanent if b.cr.op == Some(Opcode::DealDamage) => {
                self.damage_non_creatures(b);
            }
            Mutation::DamageClearedEarly if b.decided => self.clear_all(b, |s| s.damage = 0),
            Mutation::EmptyDrawForgotten => self.cr_forget_empty(),
            Mutation::LossDeferred if b.decided => self.restore_left(b),
            Mutation::PoisonLossDeferred if b.decided => self.defer_poison_loss(b),
            Mutation::PlayerCountersDropped if b.cr.op == Some(Opcode::AddCounters) => {
                self.restore_poison(b);
            }
            Mutation::TappedStatusLost if b.decided => {
                self.clear_all(b, |s| s.status &= !status::TAPPED);
            }
            Mutation::SpellStaysInHand if b.decided => self.recall_spells(b)?,
            Mutation::PlusCountersIgnored => self.drop_counters(counter::PLUS_ONE),
            Mutation::CountersStay if b.decided => self.restore_counters(b, false),
            Mutation::MovedCountersCopied if b.cr.op == Some(Opcode::MoveCounters) => {
                self.restore_counters(b, true);
            }
            Mutation::CopyKeepsStatus => self.copy_keeps_status(b),
            _ => {}
        }
        Ok(())
    }

    /// Every seat's life goes back to its value before the action.
    fn restore_lives(&mut self, b: &Before) {
        for (si, l) in b.lives.iter().enumerate() {
            self.set_life(si, *l);
        }
    }

    /// Applies `f` to every slot that existed before the action.
    fn clear_all(&mut self, b: &Before, f: impl Fn(&mut store::d01_store_identity_zones::Slot) + Copy) {
        for i in 0..b.slots.len() {
            self.write_slot(i, f);
        }
    }

    /// A seat with ten or more poison counters stays in the game.
    fn defer_poison_loss(&mut self, b: &Before) {
        let poisoned = self.g.regions().seats.iter().any(|s| s.poison >= 10);
        if poisoned {
            self.restore_left(b);
        }
    }

    /// Every seat's poison count goes back to its value before the action.
    fn restore_poison(&mut self, b: &Before) {
        for (si, p) in b.cr.poison.iter().enumerate() {
            if let Some(s) = self.g.regions().seats.get_mut(si) {
                s.poison = *p;
            }
            self.touched(None, Some(si), facet::SEAT_COUNTERS);
        }
    }

    /// A card that went from its owner's hand to the stack goes back.
    fn recall_spells(&mut self, b: &Before) -> Result<(), Refusal> {
        let stack = zone::stack(self.n());
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            let hand = zone::hand(usize::from(now.owner()));
            if old.zone == hand && now.zone == stack {
                self.move_slot_dirty(i, stack, hand, Pos::Top)?;
            }
        }
        Ok(())
    }

    /// One damage on every battlefield permanent that is neither a creature,
    /// a planeswalker nor a battle.
    fn damage_non_creatures(&mut self, b: &Before) {
        let bf = zone::battlefield(self.n());
        for i in 0..b.slots.len() {
            let s = self.g.regions().slots[i];
            let t = self.prog.face(s.card, s.face).types;
            if s.zone == bf && t & (ty::CREATURE | ty::PLANESWALKER) == 0 {
                self.write_slot(i, |s| s.damage = s.damage.saturating_add(1));
            }
        }
    }

    /// The seats that left the game are the ones that had left before.
    fn restore_left(&mut self, b: &Before) {
        self.g.regions().header.seat_fields[LEFT] = b.cr.left;
        self.touched(None, None, facet::SEAT_STATUS);
    }

    /// No seat keeps the drew-from-empty mark past an action.
    fn cr_forget_empty(&mut self) {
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

    /// Every counter cell of kind `id` is emptied.
    fn drop_counters(&mut self, id: u8) {
        for i in 0..self.g.regions().slots.len() {
            let hit = |c: u32| c != 0 && c & 0xff == u32::from(id);
            self.write_slot(i, |s| {
                for c in [&mut s.counters_0, &mut s.counters_1, &mut s.counters_2] {
                    if hit(*c) {
                        *c = 0;
                    }
                }
            });
        }
    }

    /// The counters an object had before the action, put back on the objects
    /// still there; with `fewer`, only those that now have fewer.
    fn restore_counters(&mut self, b: &Before, fewer: bool) {
        for (i, old) in b.slots.iter().enumerate() {
            let Some(now) = self.g.regions().slots.get(i).copied() else {
                continue;
            };
            let same = now.zone == old.zone && now.incarnation == old.incarnation;
            let lost = [old.counters_0, old.counters_1, old.counters_2]
                != [now.counters_0, now.counters_1, now.counters_2];
            if same && lost && (!fewer || now.counters_0 < old.counters_0) {
                self.write_slot(i, |s| {
                    s.counters_0 = old.counters_0;
                    s.counters_1 = old.counters_1;
                    s.counters_2 = old.counters_2;
                });
            }
        }
    }

    /// Every token that newly entered the battlefield takes the tapped status
    /// of a same-card battlefield permanent that existed before the action
    /// (CR 110.5a broken).
    fn copy_keeps_status(&mut self, b: &Before) {
        let bf = zone::battlefield(self.n());
        let len = self.g.regions().slots.len().min(b.slots.len());
        for i in 0..len {
            let old = b.slots[i];
            let now = self.g.regions().slots[i];
            let entered = old.zone != bf && now.zone == bf && now.status & status::TOKEN != 0;
            if !entered {
                continue;
            }
            let tapped_src = b
                .slots
                .iter()
                .any(|s| s.zone == bf && s.card == now.card && s.status & status::TAPPED != 0);
            if tapped_src {
                self.write_slot(i, |s| s.status |= status::TAPPED);
            }
        }
    }
}
