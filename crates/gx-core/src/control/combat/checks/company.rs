//! `gx-core::control::combat::checks::company`: which sets of creatures may be declared together
//! (CR 506.5, 508.1c, 509.1b): "can't attack alone", "can only attack alone", "no more than two
//! creatures can block".
//!
//! Each [`Kind::Company`] check says of a creature how many others are declared with it, at least and
//! at most. [`Company`] holds what the checks say of the creatures of one declaration, and answers for
//! a whole set of them ([`Company::legal`]). Only declared creatures count: one put onto the
//! battlefield attacking or blocking is in no set (CR 508.4c, 509.4).
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Company").

use gx_prog::combat::{Check, Kind, company};
use gx_prog::filter::Filter;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Active, MAX_ACTIVE, Row, check_of, matches_creature, passes};
use crate::control::combat::{SlotSet, has_slot, members, set_slot, unit};
use crate::control::{Ctx, GameStore};

/// No slot.
pub(in crate::control::combat) const NOBODY: SlotSet = [0; crate::control::activate::SLOT_WORDS];

/// The creatures in `a` or in `b`.
pub(in crate::control::combat) fn with(a: &SlotSet, b: &SlotSet) -> SlotSet {
    let mut out = *a;
    out.iter_mut().zip(b).for_each(|(w, x)| *w |= x);
    out
}

/// The creatures in `a` and not in `b`.
pub(in crate::control::combat) fn without(a: &SlotSet, b: &SlotSet) -> SlotSet {
    let mut out = *a;
    out.iter_mut().zip(b).for_each(|(w, x)| *w &= !x);
    out
}

/// How many creatures are in `a`.
pub(in crate::control::combat) fn count(a: &SlotSet) -> u32 {
    a.iter().map(|w| w.count_ones()).sum()
}

fn common(a: &SlotSet, b: &SlotSet) -> SlotSet {
    without(a, &without(a, b))
}

/// `least` creatures of `with`, itself not counted, must be declared with the creature in `slot`.
#[derive(Clone, Copy)]
pub(in crate::control::combat) struct Need {
    pub(in crate::control::combat) slot: u16,
    least: u8,
    pub(in crate::control::combat) with: SlotSet,
}

impl Need {
    /// Whether `set` has them.
    fn met(&self, set: &SlotSet) -> bool {
        let mut others = common(set, &self.with);
        // Engine point (CR 506.5): wrong, a creature is company for itself.
        if !gx_state::mutant::on("company-counts-itself") {
            let mut me = NOBODY;
            set_slot(&mut me, self.slot);
            others = without(&others, &me);
        }
        count(&others) >= u32::from(self.least)
    }
}

/// What the checks say of the creatures of one declaration.
#[derive(Clone, Copy)]
pub(in crate::control::combat) struct Company {
    needs: [Need; MAX_ACTIVE],
    n: usize,
    /// Those that no other may be declared with.
    pub(in crate::control::combat) one: SlotSet,
    /// Those that at most one other may be declared with.
    pub(in crate::control::combat) two: SlotSet,
}

impl Company {
    pub(in crate::control::combat) const NONE: Self = Self {
        needs: [Need {
            slot: 0,
            least: 0,
            with: NOBODY,
        }; MAX_ACTIVE],
        n: 0,
        one: NOBODY,
        two: NOBODY,
    };

    /// Adds that `least` creatures of `with` must be declared with the one in `slot`. `false` where
    /// there is no room.
    pub(in crate::control::combat) fn need(&mut self, slot: u16, least: u8, with: SlotSet) -> bool {
        let Some(at) = self.needs.get_mut(self.n) else {
            return false;
        };
        *at = Need { slot, least, with };
        self.n += 1;
        true
    }

    /// The first creature of `set` that has too few others in it.
    pub(in crate::control::combat) fn unmet(&self, set: &SlotSet) -> Option<&Need> {
        let mut needs = self.needs.iter().take(self.n);
        needs.find(|x| has_slot(set, x.slot) && !x.met(set))
    }

    /// The first creature of `set` that has too many others in it, and how many it may have.
    pub(in crate::control::combat) fn crowded(&self, set: &SlotSet) -> Option<(usize, u32)> {
        let n = count(set);
        let first = |of: &SlotSet| members(&common(set, of), 0).next();
        if n > 1
            && let Some(s) = first(&self.one)
        {
            return Some((s, 0));
        }
        first(&self.two).filter(|_| n > 2).map(|s| (s, 1))
    }

    /// Whether these creatures and no others may be declared.
    pub(in crate::control::combat) fn legal(&self, set: &SlotSet) -> bool {
        self.unmet(set).is_none() && self.crowded(set).is_none()
    }

    /// The largest legal set in `set` that has no creature with a limit: a creature without the
    /// company it needs goes, and it is company for nobody then.
    pub(in crate::control::combat) fn settled(&self, set: &SlotSet) -> SlotSet {
        let mut set = without(&without(set, &self.one), &self.two);
        while let Some(x) = self.unmet(&set) {
            let mut gone = NOBODY;
            set_slot(&mut gone, x.slot);
            set = without(&set, &gone);
        }
        set
    }
}

impl Active {
    /// Whether some active check says who may attack together (CR 508.1c).
    #[inline]
    pub(in crate::control::combat) const fn has_attack_company(&self) -> bool {
        self.company & 1 != 0
    }

    /// Whether some active check says who may block together (CR 509.1b).
    #[inline]
    pub(in crate::control::combat) const fn has_block_company(&self) -> bool {
        self.company & 2 != 0
    }

    /// What the active checks say of the creatures `who` as attackers, or as blockers.
    #[cold]
    #[inline(never)]
    pub(in crate::control::combat) fn company<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        blocks: bool,
        who: &SlotSet,
    ) -> Company {
        let mut out = Company::NONE;
        for r in self.rows.iter().take(self.n) {
            if r.check.kind != Kind::Company || r.check.pips[company::ROLE] != u8::from(blocks) {
                continue;
            }
            let Some(c) = check_of(cx.env.derive.prog, r) else {
                continue;
            };
            says(cx, r, &c, who, &mut out);
        }
        out
    }
}

/// Adds to `out` what check `c` of row `r` says of each of the creatures `who` that it is about.
fn says<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: &Row,
    c: &Check,
    who: &SlotSet,
    out: &mut Company,
) {
    let [_, least, most, ..] = r.check.pips;
    // Engine point (CR 508.1c, 509.1b): wrong, one more than the limit may be declared.
    let most = most.saturating_add(u8::from(gx_state::mutant::on("company-limit-one-more")));
    let you = (r.ctl, r.slot);
    let mut others = None;
    for slot in members(who, 0) {
        let Some(u) = unit(cx, slot) else {
            continue;
        };
        if !matches_creature(r.check.scope, r.slot, r.attached, r.ctl, &u)
            || !passes(cx, &c.who, &u, you)
        {
            continue;
        }
        match most {
            0 => set_slot(&mut out.one, u.obj.slot),
            1 => set_slot(&mut out.two, u.obj.slot),
            _ => {}
        }
        if least == 0 {
            continue;
        }
        let others = *others.get_or_insert_with(|| companions(cx, &c.by, who, you));
        if !out.need(u.obj.slot, least, others) {
            cx.env.stalls = cx.env.stalls.saturating_add(1);
        }
    }
}

/// Those of the creatures `who` that `by` takes, for the permanent `you` (its controller, its slot).
fn companions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    by: &Filter,
    who: &SlotSet,
    you: (u8, u16),
) -> SlotSet {
    // Engine point (CR 508.1c): wrong, any creature is the company it needs.
    if by.is_any() || gx_state::mutant::on("company-of-any-kind") {
        return *who;
    }
    let mut set = NOBODY;
    for o in members(who, 0) {
        if unit(cx, o).is_some_and(|o| passes(cx, by, &o, you)) {
            set_slot(&mut set, o as u16);
        }
    }
    set
}
