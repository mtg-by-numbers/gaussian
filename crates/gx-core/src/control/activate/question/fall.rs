//! `gx-core::control::activate::question::fall`: a payment that is only made once a card discarded
//! for mana is counted in the graveyard (CR 601.2g, 605.3a, 608.2h).
//!
//! The judge holds one amount for each mana ability, and one that counts the cards of a graveyard adds
//! more after a discard. Where the judge does not know, such a discard is made under an undo
//! mark, the question is asked on that board, and the discard is taken back: a yes is a way to pay
//! that begins with it, and anything else says nothing. One card of each kind that the counts tell
//! apart is tried, never two in a row.
//!
//! It is not tried where the discard does something else: where an effect could replace the move (CR
//! 614.6), and where a triggered ability hears it, one of the card's own included (CR 603.2).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{MAX_TRIGGERS, leg};
use gx_state::event::Event;
use gx_state::event::emit::open_mark;
use gx_state::store::ObjRef;
use gx_state::zone::{Cause, Pos, ZoneClass, pack_dest, status};
use gx_view::derive::ViewId;
use gx_view::trig_index;

use super::super::{costs, falls, room, try_activatable, zone_moves_replaced};
use super::*;
use crate::control::question::hand;

/// The abilities looked at that discard, those that count, the kinds of cards, and the discards tried for
/// one play.
const GIVES: usize = 2;
const COUNTS: usize = 4;
const KINDS: usize = 6;
pub(in crate::control) const TRIES: usize = 4;

/// What there is to discard for mana: the same for each question of one listing
/// ([`Listing`](crate::control::question::listing::Listing)).
#[derive(Clone, Copy)]
pub(in crate::control) struct Fall {
    gives: [Option<((u16, u8), Yield)>; GIVES],
    kinds: [Option<Kind>; KINDS],
}

/// Cards of the hand that the counts of the graveyard, and the abilities that discard, do not tell
/// apart.
#[derive(Clone, Copy)]
struct Kind {
    /// How much more each counting ability adds.
    more: [u8; COUNTS],
    /// From the graveyard it brings a condition or an effect with which the judge knows less.
    vague: bool,
    /// The abilities of [`Fall::gives`] that can discard it, a bit each.
    by: u8,
    /// The first two: one can be what is cast.
    cards: [Option<u16>; 2],
}

impl Kind {
    /// The card of it to discard, not `keep`.
    fn card(&self, keep: Option<u16>) -> Option<u16> {
        self.cards.into_iter().flatten().find(|&c| keep != Some(c))
    }

    /// Whether a discard of `other` does nothing that one of this does not.
    fn beats(&self, other: &Self) -> bool {
        let more = self.more.iter().zip(&other.more).all(|(a, b)| a >= b);
        more && self.vague <= other.vague && other.by & !self.by == 0
    }

    fn alike(&self, other: &Self) -> bool {
        self.beats(other) && other.beats(self)
    }
}

/// One discard to try: the ability, the mana it adds and the card.
pub(in crate::control) type Try = ((u16, u8), Yield, u16);

/// The slot and the ability that discards, and what was found after it.
pub(super) type Found<R> = ((u16, u8), R);

/// The discards for mana by `seat` to try, one for each kind of card that no other is as good as: which
/// comes first in the hand or on the battlefield does not matter. `keep` is a card that is not
/// discarded: the one being cast.
#[cold]
#[inline(never)]
pub(in crate::control) fn tries<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, keep): (u8, Option<u16>),
) -> Result<[Option<Try>; TRIES], StepError> {
    let mut out = [None; TRIES];
    // Engine point (wrong): an amount is never read after a discard.
    if gx_state::mutant::on("judge-discard-uncounted") {
        return Ok(out);
    }
    let found = match cx.env.judge.fall() {
        Some(found) => found,
        None => {
            let found = find(cx, seat)?;
            cx.env.judge.keep_fall(found);
            found
        }
    };
    let Some(f) = found else {
        return Ok(out);
    };
    let kinds = || f.kinds.iter().flatten().filter(|k| k.card(keep).is_some());
    let best = kinds().filter(|k| !kinds().any(|b| b.beats(k) && !b.alike(k)));
    let gives = |k: &Kind| {
        let (by, card) = (k.by, k.card(keep));
        let gives = f.gives.into_iter().enumerate();
        let gives = gives.filter(move |(i, _)| by >> i & 1 != 0);
        gives.filter_map(move |(_, g)| g.zip(card).map(|((by, add), c)| (by, add, c)))
    };
    for (to, t) in out.iter_mut().zip(best.flat_map(gives)) {
        *to = Some(t);
    }
    Ok(out)
}

/// The mana ability of `seat` that discards a card for mana, and what `ask` finds on the board after it,
/// with that mana to come, for the first of [`tries`] where it finds something.
pub(in crate::control) fn first<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, Option<u16>),
    mut ask: impl FnMut(&mut Ctx<'_, '_, J, L, G, C>, Yield) -> Option<R>,
) -> Result<Option<Found<R>>, StepError> {
    for (by, add, card) in tries(cx, who)?.into_iter().flatten() {
        if let Some(r) = with(cx, (who.0, card), |cx| ask(cx, add))? {
            return Ok(Some((by, r)));
        }
    }
    Ok(None)
}

/// A set of cards in a hand, by slot.
type Hand = [u32; SLOT_WORDS];

/// The mana abilities of a seat that matter for [`Fall`].
struct Seen<'p> {
    /// Those that discard a card, with what they add, and the cards each can discard.
    gives: [Option<((u16, u8), Yield)>; GIVES],
    hands: [Hand; GIVES],
    /// One of each object that counts a graveyard.
    counts: [Option<(u16, Ability<'p>)>; COUNTS],
}

impl<'p> Seen<'p> {
    /// Notes `ab` of `slot` if it counts a graveyard. Each colour of a choice is an ability of its own,
    /// with the same count.
    fn count(&mut self, slot: u16, ab: Ability<'p>) {
        // Engine point (wrong): one ability that counts is as good as any other.
        let full = self.counts.iter().any(Option::is_some)
            && gx_state::mutant::on("judge-discard-first-count");
        let known = self.counts.iter().flatten().any(|c| c.0 == slot);
        if full || known || !counted::of_yard(&ab) {
            return;
        }
        if let Some(to) = self.counts.iter_mut().find(|c| c.is_none()) {
            *to = Some((slot, ab));
        }
    }

    /// Notes that `by` adds `add` for one of the cards `hand`, if no other does the same.
    fn give(&mut self, by: (u16, u8), (add, hand): (Yield, Hand)) {
        let mut all = self.gives.iter().flatten().zip(&self.hands);
        if all.any(|(g, h)| g.1 == add && *h == hand) {
            return;
        }
        let mut free = self.gives.iter_mut().zip(&mut self.hands);
        if let Some((g, h)) = free.find(|(g, _)| g.is_none()) {
            (*g, *h) = (Some((by, add)), hand);
        }
    }

    /// The abilities of `gives` that can discard `card`, a bit each.
    fn by(&self, card: u16) -> u8 {
        let has = |h: &Hand| hand::has(h, card);
        let bits = self.hands.iter().zip(0..);
        bits.fold(0, |m, (h, k)| m | u8::from(has(h)) << k)
    }

    /// How much each counting ability adds for `seat` now.
    fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> [u32; COUNTS] {
        let mut reads = counted::Reads::new(true, [0; SLOT_WORDS], false);
        reads.yard = true;
        let n = self.counts.each_ref().map(|c| {
            let (slot, ab) = c.as_ref()?;
            counted::amount(cx, (seat, *slot), ab, &reads)
        });
        n.map(|y| y.map_or(0, |(y, _)| y.units()))
    }
}

/// Whether the object in `slot` has an effect that is worked out anew from the board, with which the
/// judge knows less of a count ([`least`]).
fn vague<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> bool {
    let o = object(cx.g, slot);
    ce::of_source(&cx.d.view(), o).any(|e| e.flags & ce::flag::FULL_WALK != 0)
}

/// The abilities of `seat` that discard a card for mana, and the kinds of cards for which an ability
/// that counts a graveyard adds more.
fn find<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Option<Fall>, StepError> {
    let prog = cx.env.derive.prog;
    let mut seen = Seen {
        gives: [None; GIVES],
        hands: [[0; SLOT_WORDS]; GIVES],
        counts: [const { None }; COUNTS],
    };
    each(cx, seat, true, |cx, slot| {
        let mut want = mana_mask(cx, slot)?;
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i) else {
                continue;
            };
            if let Some(gives) = discards(cx, (seat, slot, i), &ab)? {
                seen.give((slot, i), gives);
            }
            seen.count(slot, ab);
        }
        Ok(true)
    })?;
    if seen.gives.iter().all(Option::is_none) || seen.counts.iter().all(Option::is_none) {
        return Ok(None);
    }
    let kinds = kinds(cx, seat, &seen)?;
    let some = kinds.iter().any(Option::is_some);
    let gives = seen.gives;
    Ok(some.then_some(Fall { gives, kinds }))
}

/// What ability `i` of `slot`, `ab`, adds for one card discarded, and which cards those can be; `None`
/// where it costs anything else, or cannot be activated now.
fn discards<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, i): (u8, u16, u8),
    ab: &Ability<'_>,
) -> Result<Option<(Yield, Hand)>, StepError> {
    let [l] = ab.costs else {
        return Ok(None);
    };
    let lone = l.kind == leg::DISCARD && l.n == 1 && !ab.tap && ab.cost == [0; 8];
    if !lone || !try_activatable(cx, seat, slot, i, true)? {
        return Ok(None);
    }
    let Some((add, 0)) = amount(cx, slot, ab)? else {
        return Ok(None);
    };
    let mut hand = [0; SLOT_WORDS];
    costs::pick::each_unordered(cx, l, (seat, slot, false, None, None), |card| {
        mark(&mut hand, card);
        true
    });
    Ok(Some((add, hand)))
}

/// The kinds of cards that `seen` can discard and that raise a count of it.
fn kinds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    seen: &Seen<'_>,
) -> Result<[Option<Kind>; KINDS], StepError> {
    let now = seen.read(cx, seat);
    let mut kinds: [Option<Kind>; KINDS] = [None; KINDS];
    for card in 0..(SLOT_WORDS * 32) as u16 {
        let by = seen.by(card);
        if by == 0 || !silent(cx, (seat, card))? {
            continue;
        }
        let said = with(cx, (seat, card), |cx| {
            Some((seen.read(cx, seat), vague(cx, card)))
        })?;
        let Some((n, vague)) = said else {
            continue;
        };
        let mut more = [0u8; COUNTS];
        for (to, (n, was)) in more.iter_mut().zip(n.iter().zip(&now)) {
            *to = n.saturating_sub(*was).min(255) as u8;
        }
        if more == [0; COUNTS] {
            continue;
        }
        let kind = Kind {
            more,
            vague,
            by,
            cards: [Some(card), None],
        };
        // Engine point (wrong): one card is as good as any other.
        let one = gx_state::mutant::on("judge-discard-first-card");
        if one && kinds.iter().any(Option::is_some) {
            break;
        }
        match kinds.iter_mut().find(|k| k.is_none_or(|k| k.alike(&kind))) {
            Some(Some(Kind { cards: [_, to], .. })) => *to = to.or(Some(card)),
            Some(to) => *to = Some(kind),
            None => {}
        }
    }
    Ok(kinds)
}

/// Whether the discard of `card` by `seat` puts it into the graveyard and does nothing else.
fn silent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, card): (u8, u16),
) -> Result<bool, StepError> {
    // Engine point (wrong): what else a discard does is not looked at.
    if gx_state::mutant::on("judge-discard-heard-or-replaced") {
        return Ok(true);
    }
    let yard = ZoneClass::ToGraveyard.bit();
    cx.pull(ViewId::TrigIndex)?;
    let heard = trig_index::read(&*cx.d).map_err(crate::control::derive_error)?;
    if heard.zq() & yard != 0 {
        return Ok(false);
    }
    let prog = cx.env.derive.prog;
    let Some(s) = cx.g.regions().slots.get(usize::from(card)) else {
        return Ok(false);
    };
    let own = (0..MAX_TRIGGERS).map_while(|k| prog.trigger(s.card, s.face, k));
    if own
        .into_iter()
        .any(|t| trig_index::zone_classes(t.on) & yard != 0)
    {
        return Ok(false);
    }
    let moves = zone_moves_replaced(cx)?;
    Ok(falls(cx, (seat, card), moves))
}

/// What `read` says once `seat` has discarded `card`, taken back after.
pub(in crate::control) fn with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    R,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, card): (u8, u16),
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Option<R>,
) -> Result<Option<R>, StepError> {
    marked(cx, |cx| {
        let gone = bury(cx, seat, card, Cause::Discard);
        gone.then(|| read(cx)).flatten()
    })
}

/// What `read` says under an undo mark, with all that it does taken back after.
pub(super) fn marked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Option<R>,
) -> Result<Option<R>, StepError> {
    if room::no_trial(cx) {
        return Ok(None);
    }
    let Ok(h) = open_mark::<J, L, G>(cx.g, cx.log) else {
        return Ok(None);
    };
    cx.env.listing_memo.1 = 0;
    let said = read(cx);
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    cx.env.listing_memo.1 = 0;
    Ok(said)
}

/// The object in `slot`.
fn object<G: GameStore>(g: &mut G, slot: u16) -> ObjRef {
    let s = g.regions().slots.get(usize::from(slot));
    ObjRef {
        slot,
        incarnation: s.map_or(0, |s| s.incarnation),
    }
}

/// Puts the card in slot `card` into the graveyard of `owner`; whether that could be done.
pub(super) fn bury<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    owner: u8,
    card: u16,
    cause: Cause,
) -> bool {
    let o = object(cx.g, card);
    let to = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
    let e = Event::zone_move(0, o.to_u32(), to, cause);
    cx.emit_with(&e, &[]).is_ok()
}

/// What `read` says once each card of `gone` that is not in a graveyard is in that of its owner, taken
/// back after. No token is a card (CR 108.2, 111.7).
pub(super) fn with_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, R>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    gone: &Hand,
    read: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Option<R>,
) -> Result<Option<R>, StepError> {
    if room::no_trial(cx) {
        return Ok(None);
    }
    let Ok(h) = open_mark::<J, L, G>(cx.g, cx.log) else {
        return Ok(None);
    };
    cx.env.listing_memo.1 = 0;
    let (n, mut all) = (cx.layout_seats(), true);
    for card in (0..(SLOT_WORDS * 32) as u16).filter(|&c| hand::has(gone, c)) {
        let Some(&s) = cx.g.regions().slots.get(usize::from(card)) else {
            continue;
        };
        let there = zone::kind(s.zone, n) == zone::ZoneKind::Graveyard;
        // CR 713.8, 731.3: a melded or merged permanent is more cards than one.
        all &= s.pile == 0;
        // Engine point (CR 608.2h, wrong): what is given up is in no count.
        let stays = gx_state::mutant::on("judge-most-of-a-count-is-now");
        if !there && s.status & status::TOKEN == 0 && !stays {
            all &= bury(cx, s.owner(), card, Cause::Discard);
        }
    }
    let said = if all { read(cx) } else { None };
    crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
    cx.env.listing_memo.1 = 0;
    Ok(said)
}
