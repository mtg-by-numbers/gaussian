//! `gx-core::control::activate::afford::quick`: whether a mana ability's mana
//! cost is paid, read off the seat's other plain sources (CR 605.3a, 601.2g).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Every listing with priority asks this for each mana ability with a mana cost
//! the pool does not pay, and most answers need one other land. The full
//! potential is a walk per source and a second one for the abilities that cost
//! mana, so where this walk cannot tell the ability waits for its mana in the pool
//! ([`quick`]).

use gx_prog::spell::{Ability, Pips, leg};
use gx_prog::spell_legs;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;
use gx_view::derive::{Buffer, Program};

use super::super::potential::{PlainLookup, lookup_plain, plain_word};
use super::super::question::amount;
use super::super::{Ctx, GameStore, StepError, flex, life_cost, pay, plain, walk_lazy};
use crate::control::question;
use crate::mana;

/// Whether `seat`, with priority, pays `t` for mana ability `ab` of the
/// permanent in `slot`: `None` when only the potential tells.
///
/// # Why it is exact
///
/// The cells start from the pool and take one word of each other permanent with
/// a ready plain mana ability (`plain::is_plain`: `{T}` and nothing else), which
/// any order of activations can add. So they hold no more than the potential
/// without `slot`, and paying is monotone in the supply
/// ([`super::pays_with_admit`]): a cost they pay is paid, and the caller asks only of an `ab`
/// with no cost leg that could take one of those permanents ([`lone`]). Where `ab` takes life,
/// a source counts only while the life that all those counted could take leaves enough
/// ([`hurts`], CR 118.3, 119.4): then they pay in any order.
///
/// A no is given when the cells are all there is: no other permanent has a second
/// choice or an ability read here as `open`, no trigger adds mana to a
/// permanent tapped for it (CR 106.12a), and the abilities that cost mana
/// have no unit to begin with. The permanent of an ability with `{T}` adds
/// nothing else; that of one without must have nothing else to add ([`idle`]).
/// Only the battlefield is read, as for the potential and the window's list: a mana ability of a
/// card in a hand or a graveyard (CR 113.6b) is not counted, so what only it could pay waits for
/// its mana in the pool.
pub(super) fn quick<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    ab: &Ability<'_>,
    (t, admit): (&Pips, u128),
    memo: &mut plain::Memo,
    seen: &mut Seen,
) -> Result<Option<bool>, StepError> {
    // The life the cost takes, and what the sources counted may take before it (CR 119.4).
    let own_life = life_cost(ab);
    let have = cx.g.regions().seats.get(usize::from(seat));
    let have = have.map_or(0, |s| s.life).max(0) as u32;
    if let Some(known) = seen.tells(slot, (t, admit), own_life) {
        return Ok(known);
    }
    let mut cells = mana::pool(cx.g, seat);
    let empty = cells.iter().all(|&c| unit::count(c) == 0);
    if !empty && mana::pays_cells(&cells, t, admit) {
        return Ok(Some(true));
    }
    let (mut paid, mut added) = (false, false);
    // What `ab`'s own permanent has, looked at only where nothing else decides.
    let mut own = 0u64;
    let mut payer = None;
    let mut left = Left {
        open: false,
        fed: false,
        hurt: false,
        spare: (own_life != 0).then(|| have.saturating_sub(own_life)),
    };
    walk_lazy(cx, seat, true, |cx, s, want| {
        if s == slot {
            own = want;
            return Ok(true);
        }
        let mut of = Source::of(cx, s, want);
        if let Some(w) = counted(cx, seat, &mut of, memo, &mut left) {
            added = true;
            let w = mana::with_snow(w, mana::slot_is_snow(&*cx.d, s));
            mana::merge(&mut cells, w);
            paid = mana::pays_cells(&cells, t, admit);
            if paid {
                let mut one = [0; unit::CELLS];
                one[0] = w;
                payer = mana::pays_cells(&one, t, admit).then_some(s);
                return Ok(false);
            }
            left.open |= next(cx, seat, &mut of, memo, &mut left).is_some();
        }
        Ok(true)
    })?;
    if paid {
        // Alone, and for whoever may spend it: the listing's next question of this cost.
        let safe = left.spare.map_or(0, |n| n + own_life);
        seen.sole = payer.map(|s| (s, *t, admit, safe)).or(seen.sole);
        return Ok(Some(true));
    }
    let mut open = left.open;
    open |= left.fed && (added || !empty);
    open |= added && cx.env.derive.prog.has_mana_trigger();
    open = open || (!ab.tap && !idle(cx, slot, own, ab));
    // With a source left out for its life the cells are not all there is.
    if !left.hurt && (open || !ab.tap || !ab.costs.is_empty()) {
        note_short(cx, (seat, slot, own), (cells, t, admit), memo, seen);
    }
    Ok((!open).then_some(false))
}

/// The most life that ability `i` of the permanent in `s`, read from the face `at`, takes from its
/// player besides adding its mana; `None` when that is not known (CR 119.4, 601.2g).
fn hurts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u16,
    (at, i): (Option<(u16, u8)>, u8),
) -> Option<u32> {
    // Engine point (wrong): the life a source takes is still there for the cost.
    if gx_state::mutant::on("paid-mana-ability-source-life-unread") {
        return Some(0);
    }
    let (ab, _) = plain::ability_in(cx, at, s, i)?;
    let (_, n) = amount(cx, s, &ab).ok()??;
    Some(n.into())
}

/// Whether the cost parts of `ab` take nothing that a mana ability of another permanent needs which
/// costs that one at most itself: its own source, life, limits and conditions. A trigger on mana
/// could take the life first; what the source itself takes, [`quick`] keeps apart ([`hurts`]).
pub(super) fn lone(prog: &dyn Program, ab: &Ability<'_>) -> bool {
    ab.costs.iter().all(|l| match l.kind {
        leg::SACRIFICE_SELF
        | spell_legs::MOVE_SELF
        | spell_legs::MOVE_SELF_EXILE
        | spell_legs::MOVE_SELF_BOTTOM => true,
        leg::LIFE => !prog.has_mana_trigger(),
        _ => question::passive(l),
    })
}

/// Notes `t` as [`Seen::short`] where `cells`, the pool and the plain word of every permanent but
/// the one in `s`, do not pay it with that one's either. It has the abilities `want`.
fn note_short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, s, want): (u8, u16, u64),
    (mut cells, t, admit): ([u32; unit::CELLS], &Pips, u128),
    memo: &mut plain::Memo,
    seen: &mut Seen,
) {
    // All of its words, tapped or not: at most a walk too many.
    let mut of = Source {
        taps: true,
        ..Source::of(cx, s, want)
    };
    let mut left = Left {
        open: false,
        fed: false,
        hurt: false,
        spare: None,
    };
    while let Some((_, w)) = next(cx, seat, &mut of, memo, &mut left) {
        let snow = mana::slot_is_snow(&*cx.d, s);
        mana::merge(&mut cells, mana::with_snow(w, snow));
    }
    if !mana::pays_cells(&cells, t, admit) {
        seen.short.rotate_right(1);
        seen.short[0] = Some((*t, admit));
    }
}

/// Whether mana ability `ab` of the permanent in `s` gets no mana from that permanent's other
/// abilities `want`: each costs the same mana, so none can begin before `ab` could (CR 602.2b).
fn idle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u16,
    mut want: u64,
    ab: &Ability<'_>,
) -> bool {
    let prog = cx.env.derive.prog;
    let at = plain::face_of(cx.g, &*cx.d, prog, s);
    let waits =
        |o: &Ability<'_>| o.cost == ab.cost && !flex::any(o) && !super::costs::reduce::moves(o);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        if !plain::ability_in(cx, at, s, i).is_some_and(|(o, _)| waits(&o)) {
            return false;
        }
    }
    true
}

/// What the questions of one listing say about the next ones of the same cost, where that cost has
/// no other part that could take a permanent.
#[derive(Clone, Copy)]
pub(super) struct Seen {
    /// A permanent whose own mana pays this cost with the pool and nothing else, and takes nothing
    /// but itself: its plain word. With the restricted mana the cost admits, here and below.
    /// Last, the most life a cost may take beside it (CR 119.4): 0 where none was asked about.
    pub(super) sole: Option<(u16, Pips, u128, u32)>,
    /// The last costs, one of each colour and one more, that the pool and the plain word of every
    /// permanent do not pay: this walk has no yes for them, whichever permanent is left out.
    short: [Option<(Pips, u128)>; 6],
    /// The last answer, for a cost of mana and `{T}` alone: of which permanent, and its total.
    last: Option<(Asked, bool)>,
}

/// A cost of mana and `{T}` alone: of which permanent, its total and the restricted mana it admits.
type Asked = (u16, Pips, u128);

impl Seen {
    pub(super) const NONE: Self = Self {
        sole: None,
        short: [None; 6],
        last: None,
    };

    /// The last answer, if it is that of `cost`.
    pub(super) fn last(&self, cost: Option<Asked>) -> Option<bool> {
        let last = self.last.filter(|(c, _)| Some(*c) == cost);
        last.map(|(_, ok)| ok)
    }

    /// Keeps the answer for `cost`.
    pub(super) fn keep(&mut self, cost: Option<Asked>, ok: bool) {
        self.last = cost.map(|c| (c, ok));
    }

    /// The answer of [`quick`] for `t` and the permanent in `slot`, if it is known; the cost takes
    /// `life` too.
    fn tells(&self, slot: u16, (t, admit): (&Pips, u128), life: u32) -> Option<Option<bool>> {
        if self
            .sole
            .is_some_and(|(s, c, by, safe)| s != slot && c == *t && by == admit && life <= safe)
        {
            return Some(Some(true));
        }
        self.short.contains(&Some((*t, admit))).then_some(None)
    }
}

/// What the walk met and did not count.
struct Left {
    /// An ability that may pay and only the potential can count.
    open: bool,
    /// An ability that costs mana: it adds none before some other mana is there.
    fed: bool,
    /// A plain ability left out for the life it takes.
    hurt: bool,
    /// The life the sources may still take, where the cost takes some (CR 119.4).
    spare: Option<u32>,
}

/// A permanent the walk is at.
struct Source {
    slot: u16,
    /// Its face, and whether that has its printed abilities.
    at: Option<(u16, u8)>,
    printed: bool,
    /// Whether it can be tapped.
    taps: bool,
    /// Its mana abilities not looked at yet.
    want: u64,
}

impl Source {
    fn of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        slot: u16,
        want: u64,
    ) -> Self {
        let at = plain::face_of(cx.g, &*cx.d, cx.env.derive.prog, slot);
        let flags = chars::flags_at(cx.d.view().chars, usize::from(slot));
        Self {
            slot,
            at,
            printed: at.is_some() && flags & chars::ch_flag::LOST_ALL == 0,
            taps: pay::can_tap(cx, slot),
            want,
        }
    }
}

/// The next plain ability of `of` that could be activated, and the word it adds.
#[inline(always)]
fn next<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: &mut Source,
    memo: &mut plain::Memo,
    left: &mut Left,
) -> Option<(u8, u32)> {
    while of.want != 0 {
        let i = of.want.trailing_zeros() as u8;
        of.want &= of.want - 1;
        let w = word(
            cx,
            (seat, of.slot, of.taps),
            (of.at, i, of.printed),
            memo,
            left,
        )?;
        if let Some(w) = w.filter(|_| of.taps) {
            return Some((i, w));
        }
    }
    None
}

/// The word of the first of them that leaves the life the cost takes.
#[inline(always)]
fn counted<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    of: &mut Source,
    memo: &mut plain::Memo,
    left: &mut Left,
) -> Option<u32> {
    while let Some((i, w)) = next(cx, seat, of, memo, left) {
        let Some(spare) = left.spare else {
            return Some(w);
        };
        match hurts(cx, of.slot, (of.at, i)).and_then(|n| spare.checked_sub(n)) {
            Some(rest) => {
                left.spare = Some(rest);
                return Some(w);
            }
            None => (left.open, left.hurt) = (true, true),
        }
    }
    None
}

/// The word ability `i` of the permanent in `s` adds when it is a plain mana
/// ability; any other that could be activated (`taps`: its permanent can be
/// tapped) is noted in `left`. `None` past the last ability.
#[inline(always)]
fn word<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, s, taps): (u8, u16, bool),
    (at, i, pre_ok): (Option<(u16, u8)>, u8, bool),
    memo: &mut plain::Memo,
    left: &mut Left,
) -> Option<Option<u32>> {
    let prog = cx.env.derive.prog;
    let (card, face) = at.unwrap_or((0, u8::MAX));
    let look = lookup_plain(cx, seat, (card, face, i), pre_ok, memo);
    match look {
        PlainLookup::Word(w) => return Some(Some(w)),
        PlainLookup::Skip => return Some(None),
        // Not a plain one, and what it is changes nothing any more.
        PlainLookup::Fallback if left.open => return Some(None),
        PlainLookup::Fallback | PlainLookup::Miss => {}
    }
    let (other, own) = plain::ability_in(cx, at, s, i)?;
    let w = (own && matches!(look, PlainLookup::Miss))
        .then(|| plain_word(prog, &other))
        .flatten();
    if w.is_none() && (taps || !other.tap) {
        let costs =
            other.cost != [0; 8] && !flex::any(&other) && !super::costs::reduce::moves(&other);
        left.fed |= costs;
        left.open |= !costs;
    }
    Some(w)
}
