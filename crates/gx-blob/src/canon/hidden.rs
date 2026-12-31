//! `gx-blob::canon::hidden`: the numbers that a seat's copy gives the face-down cards it hides, by the
//! rewrite of the canonical form (12 "Redact"; CR 708.5, 406.3, 401.2).
//!
//! A slot keeps its card for the whole game, so its number tells a seat that once saw the card which one
//! lies face down now. In a copy the cards hidden from the seat share the numbers they have among
//! them, by owner: a library from the top, the hand, then what lies face down elsewhere. The last are
//! ordered by what the copy shows of them and by nothing else, so neither a number nor a timestamp
//! tells which card of a hand it was. A reference to such a card
//! follows it, and one to the spell it was; one to another object that is gone does not, and what a
//! frame names is withheld.

use super::rewrite::{
    HIDDEN_NAMED, HIDDEN_SPELL, WAS_SPELL, is_tag_valued_link, link_owner_hidden, rewrite_pools,
    rewrite_rest, rewrite_slots, visit_pool_refs,
};
use super::{CanonError, Parts, PartsMut, W, order, pairs, used};
use crate::redact::hidden_from;
use gx_state::event::emit::{
    ACTIVATE_KIND, CAST_KIND, GAME_KIND, PRIORITY_KIND, REDACTED_RESOLVE, REPLACE_KIND, STEP_KIND,
    TURN_KIND, combat_role as role, frame as fr,
};
use gx_state::facts;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::d04_control_stack::Control;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::d10_combat::{BlockPair, Combatant};
use gx_state::zone::{self, END, HIDDEN_INCARNATION, ZoneKind};

/// Whether `s` is a live card hidden from `seat` that is in no library or hand.
fn face_down(s: &Slot, seat: u8, n: usize) -> bool {
    hidden_from(s.zone, s.known, seat, n) && !in_pile(s, n)
}

/// Whether `s` is in a library or a hand.
fn in_pile(s: &Slot, n: usize) -> bool {
    matches!(zone::kind(s.zone, n), ZoneKind::Library | ZoneKind::Hand)
}

/// Whether the copy of `seat` hides a card that is in no library or hand.
pub(super) fn any(p: &Parts<'_>, seat: u8) -> bool {
    p.slots.iter().any(|s| face_down(s, seat, p.n))
}

/// Every slot keeps its number and its timestamp.
fn stay(p: &Parts<'_>, w: &mut W<'_>) {
    for (i, x) in w.inv.iter_mut().enumerate() {
        *x = i as u16;
    }
    for (i, x) in w.perm.iter_mut().enumerate() {
        *x = i as u16;
    }
    for (x, s) in w.rank.iter_mut().zip(p.slots) {
        *x = s.timestamp;
    }
    w.was.fill(0);
}

/// First pass: no card moves, and each hidden one is named by the one incarnation of such cards: how
/// often a card moved would tell which it is, and the order of [`number`] may not depend on it.
pub(super) fn name(p: &Parts<'_>, w: &mut W<'_>, seat: u8) {
    stay(p, w);
    for (i, (x, s)) in w.was.iter_mut().zip(p.slots).enumerate() {
        if face_down(s, seat, p.n) {
            // CR 708.4: a permanent that was cast was a spell just before.
            let cast = p
                .facts
                .get(i)
                .is_some_and(|&f| facts::get(f, facts::ZONE) != 0)
                && zone::kind(s.zone, p.n) == ZoneKind::Battlefield;
            *x = s.incarnation | if cast { WAS_SPELL } else { 0 };
        }
    }
}

/// Second pass, over what the first one wrote: the new numbers.
pub(super) fn number(p: &Parts<'_>, w: &mut W<'_>, seat: u8) -> Result<(), CanonError> {
    if any(p, seat) {
        order(p, w, Some((seat, p.n)))?;
    }
    stay(p, w);
    for owner in 0..p.n {
        let piled = piles(p, w, seat, owner);
        let all = lying(p, w, (seat, owner), piled);
        for k in 0..all {
            let s = w.sk.get(k).map_or(0, |x| usize::from(*x as u16));
            if let Some(x) = w.acc.get_mut(k) {
                *x = s as u64;
            }
            if let Some(x) = w.was.get_mut(s) {
                *x = if k < piled {
                    HIDDEN_INCARNATION
                } else {
                    HIDDEN_NAMED | WAS_SPELL
                };
            }
        }
        let numbers = w.acc.get_mut(..all).unwrap_or(&mut []);
        numbers.sort_unstable();
        for (x, &c) in w.sk.iter().zip(numbers.iter()) {
            if let Some(i) = w.inv.get_mut(usize::from(*x as u16)) {
                *i = c as u16;
            }
            if let Some(i) = w.perm.get_mut(c as usize) {
                *i = *x as u16;
            }
        }
    }
    Ok(())
}

/// Lists in `w.sk` the hidden cards of `owner`'s library, from the top, and hand; returns how many.
fn piles(p: &Parts<'_>, w: &mut W<'_>, seat: u8, owner: usize) -> usize {
    let mut n = 0;
    for z in [zone::library(owner), zone::hand(owner)] {
        let h = zone::header_of(p.index, z).and_then(|h| p.zones.get(h));
        let seg = h.and_then(|h| {
            p.order
                .get(usize::from(h.start)..)?
                .get(..usize::from(h.len))
        });
        for &i in seg.unwrap_or(&[]) {
            let s = p.slots.get(usize::from(i));
            if s.is_some_and(|s| s.zone == z && hidden_from(z, s.known, seat, p.n))
                && let Some(x) = w.sk.get_mut(n)
            {
                *x = u128::from(i);
                n += 1;
            }
        }
    }
    n
}

/// Stamps this far apart at most may have come in one batch: a card that is put face down is stamped as it
/// moves and again as it is turned (CR 613.7d, 613.7f), with nothing of another between.
const CAME_TOGETHER: u32 = 2;

/// Lists in `w.edges`, ascending, the first timestamp of each run of the face-down cards hidden from `seat`;
/// returns how many. A run is stamps with no more than [`CAME_TOGETHER`] from one to the next. Something else
/// was stamped between two runs, so all saw which came first (CR 708.6). Within one, the store does not say: two
/// cards put face down at once, by their slots, and two manifested one after the other (CR 701.40e) are stamped alike.
/// So a run is ordered by what the copy shows, which tells no slot and may give the second kind the other way round.
fn runs(p: &Parts<'_>, w: &mut W<'_>, seat: u8) -> usize {
    let mut n = 0;
    for s in p.slots.iter().filter(|s| face_down(s, seat, p.n)) {
        if let Some(x) = w.edges.get_mut(n) {
            (*x, n) = (u64::from(s.timestamp), n + 1);
        }
    }
    let all = w.edges.get_mut(..n).unwrap_or(&mut []);
    all.sort_unstable();
    let (mut starts, mut last) = (0, 0);
    for i in 0..all.len() {
        let t = all.get(i).copied().unwrap_or(0);
        if (i == 0 || t > last + u64::from(CAME_TOGETHER))
            && let Some(x) = all.get_mut(starts)
        {
            (*x, starts) = (t, starts + 1);
        }
        last = t;
    }
    starts
}

/// Lists after the first `from` entries of `w.sk` what else `owner` has that is hidden from `seat`,
/// ordered by zone, place in an ordered one, run of timestamps ([`runs`], so the order all saw stays), and
/// what the copy shows of it (the key of the canonical form). Its own timestamp is no part of the order:
/// cards that come together are stamped by their slots. So those of one zone and run get the timestamps
/// they have among them in this order too, which changes no play: a face-down card has no ability that a
/// timestamp orders, and turned up it gets a new one (CR 613.7f). Returns the length of the whole list.
fn lying(p: &Parts<'_>, w: &mut W<'_>, (seat, owner): (u8, usize), from: usize) -> usize {
    let starts = runs(p, w, seat);
    let mut n = from;
    for (i, s) in p.slots.iter().enumerate() {
        if usize::from(s.owner()) == owner
            && face_down(s, seat, p.n)
            && let Some(x) = w.sk.get_mut(n)
        {
            let pos = w.pos.get(i).copied().unwrap_or(END);
            let key = w.key.get(i).copied().unwrap_or(0);
            let came = w.edges.get(..starts).unwrap_or(&[]);
            let run = came.partition_point(|&t| t <= u64::from(s.timestamp));
            // The place has 24 bits, the run 12: there are no more runs than slots.
            *x = u128::from(place(s.zone, pos)) << 92
                | (run as u128) << 80
                | u128::from(key) << 16
                | i as u128;
            n += 1;
        }
    }
    let list = w.sk.get_mut(from..n).unwrap_or(&mut []);
    list.sort_unstable();
    for one in list.chunk_by(|a, b| a >> 80 == b >> 80) {
        let stamp = |x: &u128| {
            p.slots
                .get(usize::from(*x as u16))
                .map_or(0, |s| s.timestamp)
        };
        for (t, x) in w.acc.iter_mut().zip(one) {
            *t = u64::from(stamp(x));
        }
        let stamps = w.acc.get_mut(..one.len()).unwrap_or(&mut []);
        stamps.sort_unstable();
        for (x, t) in one.iter().zip(stamps.iter()) {
            if let Some(r) = w.rank.get_mut(usize::from(*x as u16)) {
                *r = *t as u32;
            }
        }
    }
    n
}

/// Zone `z` and the place `pos` in it, if it is an ordered one.
fn place(z: u8, pos: u16) -> u32 {
    u32::from(z) << 16 | u32::from(pos)
}

/// Rewrites everything that names a slot, and the names of the cards themselves.
pub(super) fn rewrite(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>, seat: u8) {
    rewrite_slots(p, w, o);
    rewrite_pools(p, w, o, Some((seat, p.n)));
    rewrite_rest(p, w, o);
    for (s, &was) in o.slots.iter_mut().zip(w.was.iter()) {
        if was != 0 && was != HIDDEN_INCARNATION {
            s.incarnation = HIDDEN_NAMED;
        }
    }
    // A card that came from a hand or a library, where the seat did not see it: the row of what it was
    // there says which one lies here now.
    for r in o.lki.iter_mut() {
        let there = matches!(zone::kind(r.from, p.n), ZoneKind::Library | ZoneKind::Hand);
        if there && ObjRef::from_u32(r.new_ref).incarnation == HIDDEN_NAMED {
            (r.old, r.new_ref) = (0, 0);
        }
    }
}

/// Writes into `o`, a copy of the store of `p`, the same game with other numbers for the cards of each
/// library and hand that are hidden from `seat`: each owner's in reverse order, if `reverse`, and every
/// record that names one following. Records keep their places in their pools, and unordered zones are
/// sorted by number. `seat` must get the same copy of both (12 "Redact"); the check compares the two with
/// `reverse` and without. Returns whether an owner has two such cards.
///
/// Face-down cards keep theirs: a record may name, by a number that all saw, an object that such a card was
/// before, and renumbering that changes what was public.
pub(super) fn exchange(
    p: &Parts<'_>,
    w: &mut W<'_>,
    o: &mut PartsMut<'_>,
    (seat, reverse): (u8, bool),
) -> bool {
    stay(p, w);
    let mut moved = false;
    for owner in 0..p.n {
        let mut n = 0;
        for (i, s) in p.slots.iter().enumerate() {
            if usize::from(s.owner()) == owner
                && hidden_from(s.zone, s.known, seat, p.n)
                && in_pile(s, p.n)
                && let Some(x) = w.sk.get_mut(n)
            {
                (*x, n) = (i as u128, n + 1);
            }
        }
        moved |= n > 1;
        let list = w.sk.get(..n).unwrap_or(&[]);
        for (a, b) in list.iter().zip(list.iter().rev()).filter(|_| reverse) {
            let (a, b) = (usize::from(*a as u16), *b as u16);
            if let Some(x) = w.inv.get_mut(a) {
                *x = b;
            }
            if let Some(x) = w.perm.get_mut(a) {
                *x = b;
            }
        }
    }
    let to = w.to();
    rewrite_slots(p, w, o);
    visit_pool_refs(o, &mut |v| to.obj(v), &mut |link, owner, t| {
        to.tag(link, owner, t, link_owner_hidden(owner, p.slots, None))
    });
    rewrite_rest(p, w, o);
    for (a, &b) in w.perm.iter().enumerate() {
        let b = usize::from(b);
        if a < b && b < o.slots.len() {
            o.slots.swap(a, b);
            o.facts.swap(a, b);
        }
    }
    moved
}

/// Puts the places `0..n` of `t` that have a key in its order, equal ones as they are; `swap` exchanges two.
fn sift<T: ?Sized>(
    t: &mut T,
    n: usize,
    key: impl Fn(&T, usize) -> Option<u64>,
    swap: impl Fn(&mut T, usize, usize),
) {
    for i in 0..n {
        let (mut at, Some(k)) = (i, key(t, i)) else {
            continue;
        };
        for before in (0..i).rev() {
            match key(t, before) {
                Some(b) if b > k => swap(t, before, at),
                Some(_) => break,
                None => continue,
            }
            at = before;
        }
    }
}

/// Third pass, over what [`rewrite`] wrote with the new numbers: the engine writes the rows of several cards in the
/// order of their slots, so those of the hidden ones that no other record names by their place, or only one
/// that is rewritten here, change places until they follow the new numbers. Those are the links, the
/// combatants with their pairs, and the counters, whose timestamps are shared out in the same order.
pub(super) fn settle(p: &Parts<'_>, w: &W<'_>, o: &mut PartsMut<'_>) {
    let hidden = |c: u16| {
        let s = w.perm.get(usize::from(c));
        s.and_then(|&s| w.was.get(usize::from(s)))
            .is_some_and(|&x| x != 0)
    };
    let number = |v: u32| {
        let r = ObjRef::from_u32(v);
        matches!(r.incarnation, HIDDEN_NAMED | HIDDEN_SPELL).then_some(u64::from(r.slot))
    };
    let link = |l: &[LinkedAbilityRecord], i: usize| {
        let l = l.get(i).filter(|_| used(p.links.1, i))?;
        let tag = (l.value & 0x0FFF, l.value >> 12);
        let named = is_tag_valued_link(l.link)
            && hidden(tag.0)
            && [HIDDEN_NAMED & 15, HIDDEN_SPELL & 15].contains(&tag.1);
        number(l.owner).or(named.then_some(u64::from(tag.0)))
    };
    sift(&mut *o.links, p.links.0.len(), link, |l, a, b| l.swap(a, b));
    fight(p, o, number);
    count(p, o, hidden);
}

/// [`settle`] for the combat table: the hidden combatants of one role, then the pairs that name one.
fn fight(p: &Parts<'_>, o: &mut PartsMut<'_>, number: impl Fn(u32) -> Option<u64>) {
    let n = pairs(p.combat).min(o.block_pairs.len());
    let rows = o.combatants.len();
    let mut table = (
        &mut *o.combatants,
        o.block_pairs.get_mut(..n).unwrap_or(&mut []),
    );
    for role in [role::ATTACKER, role::BLOCKER, role::ATTACKED] {
        let key = |t: &(&mut [Combatant], &mut [BlockPair]), i: usize| {
            let c = t.0.get(i).filter(|c| c.flags & role::MASK == role)?;
            number(c.obj)
        };
        sift(&mut table, rows, key, |t, a, b| {
            t.0.swap(a, b);
            for x in
                t.1.iter_mut()
                    .flat_map(|x| [&mut x.blocker, &mut x.attacker])
            {
                *x = other(*x, (a as u16, b as u16));
            }
        });
    }
    let (combatants, pairs) = table;
    let hid = |row: u16| {
        let c = combatants.get(usize::from(row));
        c.is_some_and(|c| number(c.obj).is_some())
    };
    let key = |t: &[BlockPair], i: usize| {
        let x = t.get(i).filter(|x| hid(x.blocker) || hid(x.attacker))?;
        Some(u64::from(x.attacker) << 16 | u64::from(x.blocker))
    };
    sift(pairs, n, key, |t, a, b| t.swap(a, b));
}

/// [`settle`] for the counters past a slot's own cells.
fn count(p: &Parts<'_>, o: &mut PartsMut<'_>, hidden: impl Fn(u16) -> bool) {
    let n = o.counters.len();
    let mut cells = (&mut *o.counters, &mut *o.slots);
    type Cells<'a> = (&'a mut [CounterCell], &'a mut [Slot]);
    let of = |t: &Cells<'_>, i: usize| {
        let c = t.0.get(i).filter(|_| used(p.counters.1, i));
        c.filter(|c| hidden(c.slot)).copied()
    };
    let key =
        |t: &Cells<'_>, i: usize| of(t, i).map(|c| u64::from(c.slot) << 32 | u64::from(c.stamp));
    sift(&mut cells, n, key, |t, a, b| {
        t.0.swap(a, b);
        let chain =
            t.0.iter_mut()
                .enumerate()
                .filter(|(i, _)| used(p.counters.1, *i));
        let heads = t.1.iter_mut().map(|s| &mut s.spill);
        for x in chain.map(|(_, c)| &mut c.next).chain(heads) {
            *x = other(*x, (a as u16, b as u16));
        }
    });
    let stamp = |t: &Cells<'_>, i: usize| of(t, i).map(|c| u64::from(c.stamp)).filter(|&x| x != 0);
    sift(&mut cells, n, stamp, |t, a, b| {
        if let Ok([x, y]) = t.0.get_disjoint_mut([a, b]) {
            core::mem::swap(&mut x.stamp, &mut y.stamp);
        }
    });
}

/// The place `x` after `a` and `b` changed places.
fn other(x: u16, (a, b): (u16, u16)) -> u16 {
    match x {
        x if x == a => b,
        x if x == b => a,
        x => x,
    }
}

/// Zeroes the body of every frame that may name an object, while a card lies face down hidden from the
/// seat (`down`): only the frames of the game, the turn, the step and priority never do. Of the others,
/// a cast or an activation is withheld too while its card is one of a hidden hand or library, as one that
/// is being foretold (CR 402.3). Such a copy is looked at and not played on from
/// ([`REDACTED_RESOLVE`]). Returns whether a frame was withheld.
pub(super) fn withhold(
    frames: &mut [u8],
    control: &mut Control,
    slots: &[Slot],
    (seat, n, down): (u8, usize, bool),
) -> bool {
    let used = usize::from(control.used).min(frames.len());
    let mut at = usize::from(control.top);
    let mut any = false;
    for _ in 0..control.depth {
        let Some(&[kind, _, s0, s1, _, _, b0, b1]) = frames.get(at..at + fr::HEADER) else {
            break;
        };
        let end = at + usize::from(u16::from_le_bytes([s0, s1]));
        let Some(body) = frames.get_mut(at + fr::HEADER..end).filter(|_| end <= used) else {
            break;
        };
        let told = match (kind, &*body) {
            (GAME_KIND | TURN_KIND | STEP_KIND | PRIORITY_KIND, _) => false,
            // The object is the first word after the header (05, "Cast frame").
            (CAST_KIND | ACTIVATE_KIND, &[lo, hi, ..]) => {
                let s = slots.get(usize::from(u16::from_le_bytes([lo, hi])));
                down || s.is_some_and(|s| hidden_from(s.zone, s.known, seat, n))
            }
            // Staged event rows and payloads in an unpacked `Replace` frame are renumbered
            // (`frames::visit_frames`) rather than withheld unless a hidden face-down card exists.
            (REPLACE_KIND, _) => down || gx_state::mutant::on("seat-copy-blanks-replace-frame"),
            _ => down,
        };
        if told {
            body.fill(0);
            control.flags |= REDACTED_RESOLVE;
            any = true;
        }
        let below = u16::from_le_bytes([b0, b1]);
        if below == fr::NONE_BELOW {
            break;
        }
        at = usize::from(below);
    }
    any
}
