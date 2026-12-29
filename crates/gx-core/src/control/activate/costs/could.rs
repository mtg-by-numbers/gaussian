//! `gx-core::control::activate::costs::could`: "any type that a permanent
//! passing a filter could produce" (`spell_legs::COULD_PRODUCE`, CR 106.7,
//! 602.5b): an activation instruction, never paid, that keeps the ability
//! from being begun while no permanent passing the leg's filter has a mana
//! ability that could add mana of the leg's type.
//!
//! Costs, timing and the permanent's tapped state are ignored (CR 106.7), so
//! the read is the `ADD_MANA` words of each mana ability of the permanent, a
//! counted amount as it is now and none of it where it is none (a granted or
//! intrinsic basic-land ability included, a chosen colour resolved as the
//! potential resolves it), an identity-limited ability
//! only for a controller whose commander identity has its colour (CR 903.4).
//! A permanent whose own ability carries this leg is followed: its filter is
//! read for that permanent's controller, and a permanent already entered is
//! skipped, so two such lands facing each other, or a land naming itself, add
//! nothing (CR 106.7).
//!
//! Cost: an ability with no such leg never enters this module. The first ask of
//! a step reads every permanent's mana abilities once, into a [`Board`]; an ask
//! then tests the filter on the few permanents that make its type, until one
//! passes. The board is read again when the activation sets or the links move.
//!
//! One transition asks the same leg of the same permanent more than once (the
//! casts' listing, the abilities' listing, a payment's re-checks): [`holds`]
//! keeps each answer, [`Asked`], while no facet is written.
//!
//! The board stands on two generations only: the activation sets' (a permanent,
//! its face, controller, types, colours or abilities moved) and the links' (a
//! chosen colour), and with a counted amount on every facet's, since a count
//! may read anything ([`Board::counted`]). The answer itself is never kept: the filter may read anything. Debug builds run
//! the old walk (`twin`) beside the board and require the same answer.

#[cfg(test)]
mod tests;
#[cfg(debug_assertions)]
mod twin;

use gx_prog::op::Opcode;
use gx_prog::spell::{Ability, Leg};
use gx_prog::spell_legs;
use gx_state::event::chars_field::FieldMask;
use gx_state::event::{facet, mana as unit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::act_sets;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use super::super::super::combat::{SlotSet, members};
use super::super::super::{Ctx, GameStore};
use super::super::SLOT_WORDS;
use super::super::{identity, plain, potential, walk};

/// Whether `seat`, activating the ability of the permanent in `slot`, finds a
/// permanent passing `l.filter` that could make mana of type `l.n`.
///
/// One transition lists the same ability more than once (the casts' walk and
/// the abilities' walk, the payment's re-checks) over a store no write has
/// touched, so the answers are kept in [`Asked`], each with the sum of the
/// facet generations it was read at: a write to any facet moves the sum
/// (generations only go up, a rollback's too), and the answer is read again.
#[inline]
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let stamp = facets(&*cx.d);
    let ask = Ask {
        stamp,
        leg: core::ptr::from_ref(l) as usize,
        slot,
        seat,
        yes: false,
    };
    let i = Asked::at(&ask);
    if let Some(yes) = cx
        .asked
        .as_ref()
        .and_then(|k| k.at.get(i))
        .and_then(|a| a.read(&ask))
    {
        #[cfg(debug_assertions)]
        debug_assert_eq!(yes, fresh(cx, seat, slot, l), "the kept answer");
        noted(cx);
        return yes;
    }
    let yes = fresh(cx, seat, slot, l);
    if let Some(a) = cx.asked.get_or_insert_with(Asked::new).at.get_mut(i) {
        *a = Ask { yes, ..ask };
    }
    noted(cx);
    yes
}

/// Notes that an answer read a count, which a card's own move may change (`Env::cond_always`, CR 601.2a).
fn noted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) {
    cx.env.cond_always |= cx.could.as_ref().is_some_and(|b| b.counted.is_some());
}

/// The characteristics an ask of `l` has read (D12), after [`holds`]: what
/// its filter and the filters of the permanents it followed read, and every
/// field but power and toughness for the mana abilities, since no fixed mana
/// word counts them. Every field when an amount is counted, or no board is kept.
pub(super) fn reads<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    l: &Leg,
) -> FieldMask {
    use gx_state::event::chars_field::CHARS_PT;
    let fixed = cx.could.as_ref().filter(|b| b.counted.is_none());
    fixed.map_or(FieldMask::MAX, |b| {
        (FieldMask::MAX & !CHARS_PT) | super::requires::filter_reads(&l.filter) | b.follow_reads
    })
}

/// What [`holds`] answered, kept for the transition (a small direct-mapped
/// table: a lost entry is asked again). The context holds none until the
/// first ask, so a program with no such leg pays nothing for it.
#[derive(Clone, Copy)]
pub(crate) struct Asked {
    at: [Ask; ASKED],
}

/// Entries of [`Asked`].
const ASKED: usize = 32;

#[derive(Clone, Copy)]
struct Ask {
    /// The wrapping sum of the facet generations, plus one (0: empty). The
    /// views stand on the same kind of sum; a transition does not write four
    /// billion times.
    stamp: u32,
    /// The leg's place in the program: one leg is one place for the run.
    leg: usize,
    slot: u16,
    seat: u8,
    yes: bool,
}

impl Asked {
    pub(crate) const fn new() -> Self {
        Self {
            at: [Ask {
                stamp: 0,
                leg: 0,
                slot: 0,
                seat: 0,
                yes: false,
            }; ASKED],
        }
    }

    fn at(a: &Ask) -> usize {
        (usize::from(a.slot) + a.leg / size_of::<Leg>()) % ASKED
    }
}

impl Ask {
    /// The answer kept in this entry, when it is `ask`'s.
    fn read(&self, ask: &Ask) -> Option<bool> {
        (self.stamp == ask.stamp
            && self.leg == ask.leg
            && self.slot == ask.slot
            && self.seat == ask.seat)
            .then_some(self.yes)
    }
}

/// The wrapping sum of every facet's generation, plus one: it moves when any facet is
/// written, so the store, and the views built from it, are as they were when
/// it is the same.
fn facets<D: Buffer + ?Sized>(d: &D) -> u32 {
    sum(d.view().generations)
}

/// [`facets`] of the words `generations`: the facets' only. The words after them hold what is built
/// from the store, and the stamp of the check for ended links (`gx-view::derive::links_seen`), which
/// may go down and so hide a write.
fn sum(generations: &[u8]) -> u32 {
    let words = generations.as_chunks::<4>().0.iter().take(facet::COUNT);
    words.fold(1u32, |s, &b| s.wrapping_add(u32::from_le_bytes(b)))
}

/// Fast-path check borrowing `cx.could` in place when `!b.has_follows`.
#[inline]
fn fresh_no_follows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let set = if l.n & spell_legs::COULD_NONE != 0 {
        l.n & !spell_legs::COULD_NONE
    } else {
        1 << l.n
    };
    let mut mask = set & ((1u16 << unit::TYPES) - 1);
    let who = (seat, slot, false, None, None);
    let sw = usize::from(slot) / 32;
    let sb = 1u32 << (slot % 32);
    while mask != 0 {
        let ty = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        let mut left = cx
            .could
            .as_ref()
            .and_then(|b| b.makes.get(ty).copied())
            .unwrap_or([0; SLOT_WORDS]);
        if let Some(w) = left.get_mut(sw) {
            *w &= !sb;
        }
        if left.iter().any(|&w| w != 0) && super::pick::any_fits(cx, l, who, &left) {
            return true;
        }
    }
    false
}

/// [`holds`] read from the board.
#[inline(never)]
fn fresh<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    if cx.pull(ViewId::Chars).is_err() || cx.pull(ViewId::SbaCand).is_err() {
        return false;
    }
    let now = stamp(&*cx.d);
    let all = facets(&*cx.d);
    let kept = |b: &Board| b.stamp == now && b.counted.is_none_or(|c| c == all);
    if !cx.could.as_ref().is_some_and(kept) {
        let b = build_board(cx, now);
        cx.could = Some(b);
    }
    let r = if cx.could.as_ref().is_some_and(|b| !b.has_follows) {
        // Fast path: no `COULD_PRODUCE` follower on the board, so borrow `cx.could`
        // in place without moving the 1.5 KB `Board` out of `cx.could`.
        fresh_no_follows(cx, seat, slot, l)
    } else {
        let Some(b) = cx.could.take() else {
            return false;
        };
        let r = types(l).any(|one| {
            // The source is entered first: its own ability adds nothing to itself.
            let mut seen: SlotSet = [0u32; SLOT_WORDS];
            mark(&mut seen, slot);
            reach(cx, &b, (seat, slot), &one, &mut seen)
        });
        cx.could = Some(b);
        r
    };
    // The twin for nothing to produce holds when no type can be (CR 106.7).
    let r = r != (l.n & spell_legs::COULD_NONE != 0);
    #[cfg(debug_assertions)]
    {
        let none = l.n & spell_legs::COULD_NONE != 0;
        let t = types(l).any(|one| {
            let mut seen: SlotSet = [0u32; SLOT_WORDS];
            mark(&mut seen, slot);
            twin::any(cx, seat, slot, &one, &mut seen)
        });
        debug_assert_eq!(r, t != none, "the board");
    }
    r
}

/// The legs `l` asks, one per type: itself with its one type, or for the twin
/// for nothing to produce ([`spell_legs::COULD_NONE`]) one per type in its set.
fn types(l: &Leg) -> impl Iterator<Item = Leg> + '_ {
    let set = if l.n & spell_legs::COULD_NONE != 0 {
        l.n & !spell_legs::COULD_NONE
    } else {
        1 << l.n
    };
    (0..unit::TYPES as u16)
        .filter(move |t| set >> t & 1 != 0)
        .map(|n| Leg { n, ..*l })
}

/// For each mana type, the permanents that could make it on their own
/// (`makes`) and those that could if another permanent does (`follows`: the
/// ability carries the leg itself). It holds nothing about who asks: the
/// controller, the filter and phasing are read at the ask.
pub(crate) struct Board {
    stamp: [u32; 2],
    makes: [SlotSet; unit::TYPES],
    follows: [SlotSet; unit::TYPES],
    has_follows: bool,
    /// What the filters of the followed permanents' own legs read
    /// ([`reads`]).
    follow_reads: FieldMask,
    /// The sum of the facet generations ([`facets`]) it was read at, when an
    /// amount in it is counted.
    counted: Option<u32>,
}

/// The generations a [`Board`] stands on: the activation sets' own (built
/// again when a permanent, its face, its controller or its abilities move)
/// and the links' (the colour a permanent chose). Generations only go up, a
/// rollback's too. A tap moves neither.
fn stamp<D: Buffer + ?Sized>(d: &D) -> [u32; 2] {
    let v = d.view();
    let at = 4 * gx_state::event::facet::LINK.trailing_zeros() as usize;
    let mut w = [0u8; 4];
    if let Some(b) = v.generations.get(at..at + 4) {
        w.copy_from_slice(b);
    }
    [
        v.view_generation(ViewId::SbaCand as usize),
        u32::from_le_bytes(w),
    ]
}

fn mark(seen: &mut SlotSet, slot: u16) {
    if let Some(w) = seen.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn marked(seen: &SlotSet, slot: u16) -> bool {
    seen.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

/// Builds a fresh [`Board`] stamped with `now`.
fn build_board<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    now: [u32; 2],
) -> Board {
    let mut b = Board {
        stamp: now,
        makes: [[0; SLOT_WORDS]; unit::TYPES],
        follows: [[0; SLOT_WORDS]; unit::TYPES],
        has_follows: false,
        follow_reads: 0,
        counted: None,
    };
    let mut cache = [(u32::MAX, 0u8); 16];
    let mut next = 0usize;
    for seat in 0..cx.layout_seats() {
        let mut words = act_sets::walked(&cx.d.view(), seat, true).mask();
        while words != 0 {
            let k = words.trailing_zeros() as usize;
            words &= words - 1;
            let mut w = act_sets::walked(&cx.d.view(), seat, true).word(k);
            while w != 0 {
                let si = (32 * k + w.trailing_zeros() as usize) as u16;
                w &= w - 1;
                note(cx, &mut b, si, seat as u8, (&mut cache, &mut next));
            }
        }
    }
    b
}

/// Applies a cached `makes` type bitmask for permanent `si`.
#[inline(always)]
fn apply_makes_mask(b: &mut Board, si: u16, mut mask: u8) {
    while mask != 0 {
        let ty = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        if let Some(s) = b.makes.get_mut(ty) {
            mark(s, si);
        }
    }
}

/// Enters one mana ability `ab` of permanent `si` into `b`, updating `cacheable`
/// and `makes_mask`.
#[inline(always)]
fn note_ability<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &mut Board,
    (si, ctrl): (u16, u8),
    ab: &Ability<'_>,
    chosen: &mut Option<u16>,
    (cacheable, makes_mask): (&mut bool, &mut u8),
) {
    let follow = leg_of(ab);
    let is_follow = follow.is_some();
    let to = if let Some(l) = follow {
        *cacheable = false;
        b.has_follows = true;
        b.follow_reads |= super::requires::filter_reads(&l.filter);
        &mut b.follows
    } else {
        &mut b.makes
    };
    for (pc, &op) in ab.effect.ops.iter().enumerate() {
        if let Some(w) = potential::word_of(op, ab.effect.consts) {
            let wk = unit::key_of(w);
            if unit::ty(wk) == unit::CHOSEN || unit::of_type(unit::attr(wk)) {
                *cacheable = false;
            }
        } else if op.is(Opcode::AddMana) {
            *cacheable = false;
            b.counted = Some(facets(&*cx.d));
        }
        if let Some(ty) = adds(cx, (si, ctrl), ab, pc, chosen)
            && let Some(s) = to.get_mut(usize::from(ty))
        {
            mark(s, si);
            if !is_follow && usize::from(ty) < unit::TYPES {
                *makes_mask |= 1u8 << ty;
            }
        }
    }
}

/// Fast path for `note` when `prog` precomputes plain mana words: returns `true`
/// if ability `i` was handled without decoding `Ability`.
#[inline(always)]
fn note_plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &mut Board,
    (si, ctrl, card, face, i): (u16, u8, u16, u8, u8),
    (cacheable, makes_mask): (&mut bool, &mut u8),
) -> bool {
    let Some(Some((w, id))) = cx.env.derive.prog.plain_mana_word(card, face, i) else {
        return false;
    };
    if id != 0 {
        *cacheable = false;
        // Before the word test: an ability the identity bars needs no decode.
        if !identity::identity_ok(cx.g, ctrl, id) {
            return true;
        }
    }
    if w == plain::NO_WORD {
        return false;
    }
    if (w >> 16) & 0xff != 0 {
        let ty = usize::from(unit::ty(unit::key_of(w)));
        if let Some(s) = b.makes.get_mut(ty) {
            mark(s, si);
            if ty < unit::TYPES {
                *makes_mask |= 1u8 << ty;
            }
        }
    }
    true
}

/// Enters the mana abilities of the permanent in `si` into `b`, caching pure
/// printed mana sources by `(card, face, want)` so identical lands across all
/// seats decode once.
fn note<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &mut Board,
    si: u16,
    ctrl: u8,
    (cache, next): (&mut [(u32, u8); 16], &mut usize),
) {
    let prog = cx.env.derive.prog;
    let Some(slot) = cx.g.regions().slots.get(usize::from(si)).copied() else {
        return;
    };
    let (at, mut want, lost_all) = {
        let v = cx.d.view();
        let at = chars::ability_face(prog, chars::copies(v.ce_orders), &slot, v.chars, si.into());
        let m = act_sets::to_decode(&v, usize::from(si), true, false);
        let lost_all = chars::flags_at(v.chars, usize::from(si)) & chars::ch_flag::LOST_ALL != 0;
        (at, u64::from(m), lost_all)
    };
    if want == u64::from(act_sets::OVERFLOW) {
        want = walk::decode_overflow_slot(cx, si, true, false);
    }
    let key = at
        .filter(|_| !lost_all && want != 0 && want < 256)
        .map(|(card, face)| (u32::from(card) << 16) | (u32::from(face) << 8) | (want as u32));
    if let Some(k) = key
        && let Some(&(_, mask)) = cache.iter().find(|&&(ck, _)| ck == k)
    {
        apply_makes_mask(b, si, mask);
        return;
    }
    let mut chosen = None;
    let mut cacheable = key.is_some();
    let mut makes_mask = 0u8;
    let mut left = want;
    let mut past = plain::Past::new();
    while left != 0 {
        let i = left.trailing_zeros() as u8;
        left &= left - 1;
        if !lost_all
            && let Some((card, face)) = at
            && note_plain(
                cx,
                b,
                (si, ctrl, card, face, i),
                (&mut cacheable, &mut makes_mask),
            )
        {
            continue;
        }
        let Some((ab, own)) = past.ability_in_own(&*cx.d, prog, at, (si, i, left != 0)) else {
            cacheable = false;
            break;
        };
        if !own || ab.identity != 0 {
            cacheable = false;
        }
        if ab.costs.iter().any(spell_legs::among) {
            // The colours among some objects are no part of the stamp: the board is read again.
            (cacheable, b.stamp) = (false, NEVER);
        }
        if ab.mana
            && identity::identity_ok(cx.g, ctrl, ab.identity)
            && colour_there(cx, ctrl, si, &ab)
        {
            note_ability(
                cx,
                b,
                (si, ctrl),
                &ab,
                &mut chosen,
                (&mut cacheable, &mut makes_mask),
            );
        }
    }
    if cacheable
        && let Some(k) = key
        && let Some(cell) = cache.get_mut(*next & 15)
    {
        *cell = (k, makes_mask);
        *next = next.wrapping_add(1);
    }
}

/// The [`stamp`] of a board that is not kept: no view's generation is this high.
const NEVER: [u32; 2] = [u32::MAX; 2];

/// Whether `ab`, if it chooses among the colours of some objects, finds the one it adds there: that is
/// what it does, not a cost or a time (CR 106.7).
fn colour_there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ctrl: u8,
    si: u16,
    ab: &Ability<'_>,
) -> bool {
    // Engine point (wrong): what it could add is every colour.
    let all = gx_state::mutant::on("could-produce-any-colour-among");
    let mut asks = ab.costs.iter().filter(|l| spell_legs::among(l) && !all);
    asks.all(|l| super::requires::met(cx, ctrl, si, l))
}

/// The leg of this kind `ab` carries itself (CR 106.7).
fn leg_of<'e>(ab: &Ability<'e>) -> Option<&'e Leg> {
    ab.costs
        .iter()
        .find(|x| x.kind == spell_legs::COULD_PRODUCE)
}

/// The type that the op at `pc` of `ab` adds if it resolves now for `ctrl`, the
/// controller of the permanent in `si` (CR 106.7): an amount that is counted as
/// none adds no type. `chosen`, what the source chose, is read only for a word
/// that asks for it.
fn adds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (si, ctrl): (u16, u8),
    ab: &Ability<'_>,
    pc: usize,
    chosen: &mut Option<u16>,
) -> Option<u8> {
    let (ops, consts) = (ab.effect.ops, ab.effect.consts);
    let op = *ops.get(pc)?;
    let w = match potential::word_of(op, consts) {
        Some(w) => w,
        // Engine point (CR 106.7): wrong, mana that is counted is no mana it could produce.
        None if !op.is(Opcode::AddMana) || gx_state::mutant::on("could-produce-skips-counted") => {
            return None;
        }
        None => potential::counted_yield(cx, ops, consts, ctrl, Some(si), pc)?,
    };
    let key = unit::key_of(w);
    let w = if unit::ty(key) == unit::CHOSEN || unit::of_type(unit::attr(key)) {
        let c = *chosen.get_or_insert_with(|| potential::chosen_ty(cx, si));
        potential::settled(w, (c, false))?
    } else {
        w
    };
    ((w >> 16) & 0xff != 0).then(|| unit::ty(unit::key_of(w)))
}

/// Calls `f` with each mana ability of the permanent in `si` that its
/// controller's identity allows (CR 903.4), until it returns false. The tapped
/// state is ignored (CR 106.7).
fn mana_abilities<'e, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'e, J, L, G, C>,
    si: u16,
    mut f: impl FnMut(&mut Ctx<'_, 'e, J, L, G, C>, &Ability<'e>) -> bool,
) {
    let prog = cx.env.derive.prog;
    let Some(slot) = cx.g.regions().slots.get(usize::from(si)).copied() else {
        return;
    };
    let (at, ctrl, mut want) = {
        let v = cx.d.view();
        let at = chars::ability_face(prog, chars::copies(v.ce_orders), &slot, v.chars, si.into());
        let ctrl = chars::controller_at(&v, usize::from(si)).unwrap_or(0);
        let m = act_sets::to_decode(&v, usize::from(si), true, false);
        (at, ctrl, u64::from(m))
    };
    if want == u64::from(act_sets::OVERFLOW) {
        want = walk::decode_overflow_slot(cx, si, true, false);
    }
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, si, i) else {
            break;
        };
        if ab.mana && identity::identity_ok(cx.g, ctrl, ab.identity) && !f(cx, &ab) {
            return;
        }
    }
}

/// Whether some permanent passing `l.filter` for `seat` (the source in `slot`
/// being the ability's) that is not in `seen` could make type `l.n`: one that
/// makes it itself first, then each that follows another, for its own
/// controller (CR 106.7).
fn reach<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: &Board,
    (seat, slot): (u8, u16),
    l: &Leg,
    seen: &mut SlotSet,
) -> bool {
    let ty = usize::from(l.n);
    let (Some(makes), Some(follows)) = (b.makes.get(ty), b.follows.get(ty)) else {
        return false;
    };
    let who = (seat, slot, false, None, None);
    let mut left = *makes;
    for (w, s) in left.iter_mut().zip(seen.iter()) {
        *w &= !s;
    }
    if super::pick::any_fits(cx, l, who, &left) {
        return true;
    }
    if !b.has_follows {
        return false;
    }
    for si in members(follows, 0) {
        let si = si as u16;
        if marked(seen, si) || !super::fits(cx, l, who, usize::from(si)) {
            continue;
        }
        mark(seen, si);
        let ctrl = chars::controller_at(&cx.d.view(), usize::from(si)).unwrap_or(0);
        let (mut found, mut chosen) = (false, None);
        mana_abilities(cx, si, |cx, ab| {
            if let Some(n) = leg_of(ab)
                && (0..ab.effect.ops.len()).any(|pc| {
                    adds(cx, (si, ctrl), ab, pc, &mut chosen).map(usize::from) == Some(ty)
                })
            {
                found = reach(cx, b, (ctrl, si), n, seen);
            }
            !found
        });
        if found {
            return true;
        }
    }
    false
}
