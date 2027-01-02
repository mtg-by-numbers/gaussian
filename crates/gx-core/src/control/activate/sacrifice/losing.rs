//! `gx-core::control::activate::sacrifice::losing`: which mana abilities of a payment window could
//! use up what the rest still needs, so that the payment judge is asked (CR 601.2g, 118.3; #6939).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Who asks the judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;

use super::super::{
    ABILITY, Bar, OBJ, ability_of, costs, every_mana_mask, flex, operand, plain, stage, walk,
};
use crate::control::activate::question::after;
use crate::control::question::after::After;
use crate::control::question::given;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, class, code};

/// What the costs of a seat's mana abilities could use up that another ability, or the play itself,
/// needs.
#[derive(Clone, Copy, Default)]
pub(crate) struct Eats {
    /// Life, or an object besides the source.
    pub(crate) more: bool,
    pub(crate) mana: bool,
    /// The most generic mana one costs; [`u8::MAX`] where one costs mana of a type.
    pub(crate) fee: u8,
    /// The most objects besides the source one takes, where any object does as well as the next;
    /// [`u8::MAX`] where that is not told.
    pub(crate) objs: u8,
    /// One costs more than mana and {T}.
    pub(crate) legs: bool,
    /// One is listed that no test says the rest is payable after ([`super::Lister::loose`]).
    pub(crate) loose: bool,
}

/// Permanents whose listed abilities are held.
const HELD: usize = 24;

/// The mana abilities a list has, an ability a bit for each permanent.
#[derive(Clone, Copy, Default)]
pub(crate) struct Listed {
    rows: [(u16, u64); HELD],
    n: usize,
}

impl Listed {
    pub(super) fn note(&mut self, slot: u16, abilities: u64) {
        if abilities != 0 {
            if let Some(to) = self.rows.get_mut(self.n) {
                *to = (slot, abilities);
            }
            self.n += 1;
        }
    }

    /// Lists again what it has, less what `lost` says loses, in the same order; `None` if it does not
    /// hold everything, else how many.
    pub(crate) fn again(&self, lost: Option<&After>, sink: &mut Sink) -> Option<u32> {
        let from = sink.count();
        for &(slot, abilities) in self.rows.get(..self.n)? {
            if !push(slot, kept(lost, slot, abilities), sink) {
                break;
            }
        }
        Some(sink.count() - from)
    }

    /// Whether `lost` says that one of what it holds loses the payment.
    pub(crate) fn any(&self, lost: &After) -> bool {
        let mut rows = self.rows.iter().take(self.n);
        rows.any(|&(s, all)| kept(Some(lost), s, all) != all)
    }

    /// Whether the permanent in `slot` could have one of `abilities` listed.
    pub(crate) fn has(&self, slot: u16, abilities: u64) -> bool {
        let mut rows = self.rows.iter().take(self.n);
        self.n > HELD || rows.any(|&(s, a)| s == slot && a & abilities != 0)
    }
}

/// Whether a cost part of kind `k` of a mana ability takes nothing but its source, or is no payment.
fn takes_nothing(k: u8) -> bool {
    costs::no_payment(k)
        || matches!(
            k,
            leg::SACRIFICE_SELF
                | leg::ADD_COUNTERS_SELF
                | leg::REMOVE_COUNTERS_SELF
                | spell_legs::MOVE_SELF
                | spell_legs::MOVE_SELF_EXILE
                | spell_legs::MOVE_SELF_BOTTOM
                | spell_legs::UNTAP_SELF
        )
}

impl Eats {
    /// Adds what the cost of `ab` takes.
    pub(super) fn note(&mut self, ab: &Ability<'_>) {
        // A cost with no name here takes what is not told.
        let none = |k: u8| takes_nothing(k) || k == leg::LIFE;
        self.more |= ab.costs.iter().any(|l| !takes_nothing(l.kind));
        self.mana |= ab.cost != [0; 8];
        self.legs |= !ab.costs.is_empty();
        let one = |l: &Leg| {
            matches!(
                l.kind,
                leg::TAP_UNTAPPED | leg::SACRIFICE | leg::SACRIFICE_OTHER | leg::DISCARD
            ) && l.n == 1
        };
        let mut takes = ab.costs.iter().filter(|l| !none(l.kind));
        self.objs = self.objs.max(match (takes.next(), takes.next()) {
            (None, _) => 0,
            (Some(l), None) if one(l) => 1,
            _ => u8::MAX,
        });
        let (generic, typed) = ab.cost.split_last().unwrap_or((&u8::MAX, &[]));
        let odd = typed.iter().any(|&n| n != 0) || flex::any(ab);
        self.fee = self.fee.max(if odd { u8::MAX } else { *generic });
    }
}

/// Adds what the abilities `all` of the permanent in `slot` take from others when one gives its source
/// up, and an effect of that one gives them their mana ability or haste (CR 611.3b): which of them needs it is
/// not told.
#[inline(always)]
pub(super) fn note_giver<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    all: u64,
    eats: &mut Eats,
) {
    if given::from(cx, slot) {
        gives_up(cx, slot, all, eats);
    }
}

#[cold]
#[inline(never)]
fn gives_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    all: u64,
    eats: &mut Eats,
) {
    let mut leaves = |i: u8| {
        all >> i & 1 != 0
            && ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i)
                .is_some_and(|ab| after::uses_up(cx, slot, &ab))
    };
    if (0..64u8).any(&mut leaves) {
        (eats.more, eats.objs) = (true, u8::MAX);
    }
}

/// [`Eats`] of ability `i` of the permanent in `slot` alone.
pub(crate) fn one<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (slot, i): (u16, u8),
) -> Eats {
    let mut eats = Eats::default();
    let prog = cx.env.derive.prog;
    // One that costs {T} alone takes nothing.
    if let Some((card, face)) = plain::face_of(cx.g, &*cx.d, prog, slot)
        && let Some(Some((w, _))) = prog.plain_mana_word(card, face, i)
        && w != plain::NO_WORD
    {
        return eats;
    }
    match ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i) {
        Some(ab) => {
            eats.note(&ab);
            note_giver(cx, slot, 1u64.checked_shl(i.into()).unwrap_or(0), &mut eats);
        }
        None => (eats.objs, eats.legs) = (u8::MAX, true),
    }
    eats
}

/// Adds what the costs of the abilities `want` of the permanent in `slot` take.
pub(crate) fn note_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    mut want: u64,
    eats: &mut Eats,
) {
    note_giver(cx, slot, want, eats);
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, slot);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if let Some((ab, _)) = plain::ability_in(cx, at, slot, i) {
            eats.note(&ab);
        }
    }
}

/// [`Eats`] over every mana ability a window of `seat` reads, for a list that stopped before the last;
/// `loose` is said of the ones that count.
pub(crate) fn all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (bar, loose): (&Bar, bool),
) -> Result<Eats, StepError> {
    let mut eats = Eats {
        loose,
        ..Eats::default()
    };
    walk(cx, seat, true, true, |cx, slot, want| {
        let want = beside_own(cx, bar, slot, want);
        note_all(cx, slot, want, &mut eats);
        Ok(true)
    })?;
    Ok(eats)
}

/// Of the abilities `listed` of the permanent in `slot`, those after which the payment is not surely
/// lost.
pub(super) fn kept(lost: Option<&After>, slot: u16, listed: u64) -> u64 {
    let Some(lost) = lost else {
        return listed;
    };
    let loses = |i: &u8| listed >> i & 1 != 0 && lost.loses(slot, *i);
    (0..64u8).filter(loses).fold(listed, |m, i| m & !(1 << i))
}

/// Lists the mana abilities `listed` of the permanent in `slot`; `false` means stop.
pub(super) fn push(slot: u16, mut listed: u64, sink: &mut Sink) -> bool {
    while listed != 0 {
        let i = listed.trailing_zeros() as u8;
        listed &= listed - 1;
        if !sink.push(code(class::MANA, operand(slot, i))) {
            return false;
        }
    }
    true
}

/// Whether abilities `a` and `b` of `slot` are halves of one printed ability
/// (`Program::mana_with_prev`, CR 605.3c).
pub(in crate::control) fn same_printed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    a: u8,
    b: u8,
) -> bool {
    let (lo, hi) = (a.min(b), a.max(b));
    let prog = cx.env.derive.prog;
    lo == hi
        || (lo..hi).all(|k| {
            ability_of(cx.g, &*cx.d, prog, slot, k + 1)
                .is_some_and(|ab| prog.mana_with_prev(ab.effect.routine))
        })
}

/// The mana abilities of `slot` that are under way in the payments that frame `f` stands in, its own with them, a
/// bit each: none is begun again before it has resolved (CR 605.3c).
pub(in crate::control) fn under_way<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    slot: u16,
) -> Result<u64, StepError> {
    let (mut out, mut at) = (0u64, Some(f));
    let paid = |f: &FrameRef| f.kind == FrameKind::Activate && f.pc == stage::MANA;
    while let Some(f) = at.filter(paid) {
        at = cx.frame(f.below);
        let base = usize::from(f.at);
        if ObjRef::from_u32(cx.read(base + OBJ, 4) as u32).slot != slot {
            continue;
        }
        let routine = cx.read(base + ABILITY, 2) as u16;
        let all = every_mana_mask(cx, slot)?;
        let prog = cx.env.derive.prog;
        let is = |i: &u8| {
            all >> i & 1 != 0
                && ability_of(cx.g, &*cx.d, prog, slot, *i)
                    .is_some_and(|ab| ab.effect.routine == routine)
        };
        if let Some(own) = (0..64).find(is) {
            let halves = (0..64).filter(|&i| all >> i & 1 != 0 && same_printed(cx, slot, own, i));
            out |= halves.fold(0, |m, i| m | 1 << i);
        }
    }
    Ok(out)
}

/// The mana abilities `want` of `slot` that can be activated before the play's own cost is paid.
/// Of the source that cost needs, those that neither tap it nor give it up (CR 601.2g, 601.2h,
/// 602.2b): the bar still refuses each, and [`super::Lister::offered`] lists the one the judge needs.
pub(in crate::control::activate) fn beside_own<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bar: &Bar,
    slot: u16,
    want: u64,
) -> u64 {
    if bar.reserved() != Some(slot) {
        return want;
    }
    let (mut keep, mut left) = (0u64, want);
    // Engine point (wrong): the source pays for nothing of its own cost, whatever it costs.
    while left != 0 && !gx_state::mutant::on("own-source-never-helps") {
        let i = left.trailing_zeros() as u8;
        left &= left - 1;
        let prog = cx.env.derive.prog;
        let ab = ability_of(cx.g, &*cx.d, prog, slot, i);
        if ab.is_some_and(|ab| !ab.tap && !costs::sacrifices_self(&ab)) {
            keep |= 1u64 << i;
        }
    }
    keep
}
