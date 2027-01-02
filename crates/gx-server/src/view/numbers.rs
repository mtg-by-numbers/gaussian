//! `gx-server::view::numbers`: the number each recipient is told for an object.
//!
//! A slot keeps its card for the whole game and is given in deck order, so the slot of a card that lies
//! face down would tell a seat that was shown it before which card it is (CR 400.2, 402.3, 406.3, 708.5).
//! An object the recipient knows when it is first there is named by its slot; a hidden one gets a number past every
//! slot, drawn from the game's seed, and keeps it while it is that object (CR 400.7). Once a card of a player that
//! the recipient knew is hidden from it, each card of that player that it sees from then on gets a drawn number
//! too: by the slot it could be told whether that card or an equal one is seen again. What it knew all along keeps
//! its number from zone to zone. A card that is hidden again in a library, or shuffled with others there, gets
//! another. So do all hidden cards of a hand once an event named one there or a known one is hidden there again:
//! the one the recipient was told of can't be found by its number, nor by the others'.
//!
//! The engine names several objects of one time in slot order. That order would tell the slot of one with a drawn number
//! beside others, known or not, so they are told in the order of the numbers ([`run`], [`For::apart`]). A graveyard
//! keeps the order it has in the game (CR 404.2).
//!
//! Each recipient's numbers go on with what it is told: event by event as its message is written ([`Numbers::follow`]),
//! then up to the game as it stands ([`Numbers::catch_up`]). While rows wait for a recipient (`session::held`) its numbers
//! wait too. They are a function of the game and of when it was told, so a replayed or resumed game gives the same.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md) ("Object numbers"); module map row
//! in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeMap;

use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::{self as legal_operand, Action, OBJECT_BASE};
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::seat_view;

use super::{ALL, For, PUBLIC, Together, is_sent, knows, told_as, visible};
use crate::posed::Posed;
use crate::record::Happened;
use crate::session::{N, St};

/// One past the highest number: an operand of 12 bits holds it with [`OBJECT_BASE`] added.
const TOP: u16 = 0x1000 - OBJECT_BASE as u16;

/// No number.
const NONE: u16 = u16::MAX;

/// The slots of a store: the first number of a hidden object.
const SLOTS: usize = <St as EmitStore>::SLOTS;

/// What one recipient is told of one slot.
#[derive(Clone, Copy, Debug)]
struct Entry {
    /// The incarnation the number stands for.
    inc: u16,
    /// The number.
    num: u16,
    /// The number of the object it was before the event now being written, when that lay in a public zone.
    was: u16,
    /// Its zone when the recipient was last told of it.
    zone: u8,
    /// Whether the recipient knew it then.
    known: bool,
    /// How often its number was drawn.
    draws: u16,
    /// When it came to its zone ([`Told::time`]).
    came: u32,
    /// Left the game during the event run now being written; freed once the run finishes.
    gone: bool,
    /// Freed after leaving the game; the next object to occupy this slot starts fresh.
    freed: bool,
}

impl Entry {
    const EMPTY: Self = Self {
        inc: 0,
        num: NONE,
        was: NONE,
        zone: u8::MAX,
        known: false,
        draws: 0,
        came: 0,
        gone: false,
        freed: false,
    };
}

/// One recipient's numbers.
#[derive(Clone, Debug)]
struct Told {
    /// What the numbers are drawn from.
    key: u64,
    slots: Vec<Entry>,
    /// The players of whom a card that the recipient knew was hidden from it.
    lost: u8,
    /// Counts what was told, all that happened at once as one.
    time: u32,
    /// Whether any seat has left the game (reused freed slots get fresh numbers).
    had_leave: bool,
    /// Last-known `(num, known)` of departed incarnations, keyed by packed `ObjRef`.
    past: BTreeMap<u32, (u16, bool)>,
}

/// Every recipient's numbers: the seats, then the public spectator. [`ALL`] knows every object, so it is told slots.
#[derive(Clone, Debug)]
pub struct Numbers {
    to: [Told; N + 1],
}

/// The recipient's row in [`Numbers::to`].
fn row(who: u8) -> Option<usize> {
    match who {
        ALL => None,
        PUBLIC => Some(N),
        s => Some(usize::from(s)).filter(|&s| s < N),
    }
}

/// One step of a 64-bit mixer.
const fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// Seat `q`'s bit.
fn bit(q: u8) -> u8 {
    1u8.checked_shl(u32::from(q)).unwrap_or(0)
}

/// Whether the number `n` was drawn, and isn't the slot.
const fn drawn(n: u16) -> bool {
    n != NONE && n as usize >= SLOTS
}

/// The slot an event's operand names.
fn slot_of(v: u32) -> usize {
    usize::from(v as u16)
}

/// The objects that `h` names to its readers (`super::operands`), each with its slot.
fn names(h: &Happened) -> [Option<(usize, &Option<Slot>)>; 2] {
    let (a, b) = (h.ev.a, h.ev.b);
    let (first, second) = match h.ev.event_kind() {
        Some(
            K::GainLife
            | K::LoseLife
            | K::AddMana
            | K::SpendMana
            | K::EmptyPool
            | K::StepBegin
            | K::TurnBegin
            | K::PriorityTo
            | K::Chance
            | K::Shuffle
            | K::SeatLeaves
            | K::GameOver,
        )
        | None => (false, false),
        Some(K::Draw) => (a != 0, false),
        Some(
            K::Attach
            | K::DeclareAttacker
            | K::DeclareBlocker
            | K::MarkDamage
            | K::DamageDealt
            | K::AddCounters
            | K::RemoveCounters
            | K::PushAbility,
            // A player is a small number, and has no slot.
        ) => (true, b >> 16 != 0),
        Some(_) => (true, false),
    };
    let [x, y] = &h.objs;
    [
        first.then_some((slot_of(a), x)),
        second.then_some((slot_of(b), y)),
    ]
}

/// The card that `h` moves into a place where `who` sees that one lies there and not which: no hand, library or stack.
fn put_down(h: &Happened, who: u8) -> Option<usize> {
    let s = h.objs[0].filter(|s| seat_view::live(s, N) && !knows(s, h.left, who))?;
    let moved = h.ev.event_kind() == Some(K::ZoneMove);
    let seen = !kept_secret(s.zone) && s.zone != zone::stack(N);
    (moved && seen).then_some(slot_of(h.ev.a))
}

/// A hand or a library: its cards have no place of their own that others could follow (CR 401.2, 402.3).
fn kept_secret(z: u8) -> bool {
    matches!(zone::kind(z, N), ZoneKind::Hand | ZoneKind::Library)
}

/// The slot, the incarnation and the owner of the one object `h` names, when `who` does not know it: the engine
/// writes several cards put face down at once in slot order.
fn unseen(h: &Happened, who: u8) -> Option<(u16, u16, u8)> {
    let one = together(h) == Together::Unseen;
    let s = h.objs[0].filter(|s| one && seat_view::live(s, N) && !knows(s, h.left, who))?;
    Some((h.ev.a as u16, s.incarnation, s.owner()))
}

/// How `h` is told beside others of its time.
fn together(h: &Happened) -> Together {
    let told = h.ev.event_kind().and_then(told_as);
    told.map_or(Together::Alone, |t| t.1)
}

/// Whether `b`, in a row with `a`, tells the same of another object at the same time ([`Together`]).
fn at_once(a: &Happened, b: &Happened) -> bool {
    let same = a.ev.event_kind() == b.ev.event_kind();
    let batch = a.ev.batch != 0 && a.ev.batch == b.ev.batch;
    match together(a) {
        Together::Alone => false,
        Together::Unseen => same && batch && unordered(a) && unordered(b),
        Together::Declared => same && a.ev.seat() == b.ev.seat(),
        Together::Batch => same && batch,
        Together::Harm => batch && together(b) == Together::Harm,
        Together::Taken => {
            // The look is a batch of its own, right behind the change of control.
            let look = b.ev.event_kind() == Some(K::LookAt);
            same && batch || look && b.objs[0].is_some_and(|s| !kept_secret(s.zone))
        }
    }
}

/// Whether `h` moves an object to a zone whose simultaneous moves have no intrinsic engine order.
/// Graveyard order is public (CR 404.2, 404.3), so non-simultaneous moves keep their order while
/// simultaneous moves in one batch are ordered by told number when any object is drawn or hidden.
fn unordered(h: &Happened) -> bool {
    let to = zone::kind(zone::unpack_dest(h.ev.c()).0, N);
    let ordered = matches!(to, ZoneKind::Library | ZoneKind::Stack);
    h.ev.event_kind() == Some(K::ZoneMove) && !ordered
}

/// How many of `rows` from the first are told in the order of their numbers: those of [`at_once`], or those in a
/// row on hidden objects of one owner, each as one object.
fn run(rows: &[Happened], who: u8) -> usize {
    let Some((first, others)) = rows.split_first() else {
        return 0;
    };
    let once = 1 + others.iter().take_while(|h| at_once(first, h)).count();
    let of = |h: &Happened| unseen(h, who);
    let Some(first) = of(first) else {
        return once;
    };
    let fits = |k: usize| {
        let x = rows.get(k).and_then(of).filter(|x| x.2 == first.2);
        x.is_some_and(|x| {
            let before = rows.get(..k).unwrap_or_default().iter().filter_map(of);
            before.into_iter().all(|y| y.0 != x.0 || y.1 == x.1)
        })
    };
    once.max(1 + (1..rows.len()).take_while(|&k| fits(k)).count())
}

impl Told {
    /// Gives slot `i` a number no other slot of this recipient has, or had before the event being written.
    fn draw(&mut self, i: usize) {
        let mut used = vec![false; usize::from(TOP)];
        for n in self.slots.iter().flat_map(|e| [e.num, e.was]) {
            if let Some(u) = used.get_mut(usize::from(n)) {
                *u = true;
            }
        }
        let base = SLOTS as u16;
        let span = TOP.saturating_sub(base).max(1);
        let Some(e) = self.slots.get_mut(i) else {
            return;
        };
        e.draws = e.draws.wrapping_add(1);
        let what = (i as u64) << 32 | u64::from(e.inc) << 16 | u64::from(e.draws);
        let from = (mix(self.key ^ mix(what)) % u64::from(span)) as u16;
        let mut all = (0..span).map(|k| base + (from + k) % span);
        let free = all.find(|&n| used.get(usize::from(n)) == Some(&false));
        e.num = free.unwrap_or(base + from);
    }

    /// Records slot `i`'s current incarnation in `past` before it leaves or changes incarnation.
    fn record_past(&mut self, i: usize, inc: u16, num: u16, known: bool) {
        let obj = ObjRef {
            slot: i as u16,
            incarnation: inc,
        }
        .to_u32();
        self.past.insert(obj, (num, known));
    }

    /// Handles a freed slot reused for a new live object, never inheriting what previously occupied it.
    fn see_freed(&mut self, i: usize, s: &Slot, known: bool, by_slot: bool) {
        let Some(e) = self.slots.get_mut(i) else {
            return;
        };
        let prev_drawn = drawn(e.num);
        e.freed = false;
        e.gone = false;
        e.was = NONE;
        (e.inc, e.zone, e.known, e.came) = (s.incarnation, s.zone, known, self.time);
        if !by_slot || prev_drawn || self.had_leave {
            self.draw(i);
        } else {
            e.num = i as u16;
        }
    }

    /// Marks slot `i` gone when its object leaves the game, recording its last told number in `past`.
    fn see_gone(&mut self, i: usize) {
        let Some(e) = self.slots.get_mut(i) else {
            return;
        };
        if e.num != NONE && !e.gone && !e.freed {
            let (inc, num, was_known) = (e.inc, e.num, e.known);
            e.gone = true;
            self.record_past(i, inc, num, was_known);
        }
    }

    /// Updates a live, non-freed slot `i` for object `s` and returns any hand bit whose card was lost.
    fn see_live(&mut self, i: usize, s: &Slot, known: bool, by_slot: bool) -> u8 {
        let Some(e) = self.slots.get_mut(i) else {
            return 0;
        };
        // A rollback may give an incarnation twice: the zone tells the two apart.
        let new = e.num == NONE || s.incarnation != e.inc || s.zone != e.zone;
        let lost = !new && e.known && !known && kept_secret(s.zone);
        let past = (e.num != NONE && s.incarnation != e.inc).then_some((e.inc, e.num, e.known));
        if e.num != NONE && e.known && !known {
            self.lost |= bit(s.owner());
        }
        // An object that was never hidden: nobody asks which of several it is.
        let met = e.num == NONE || e.known;
        if new && e.num != NONE && !kept_secret(e.zone) && e.was == NONE {
            e.was = e.num;
        }
        (e.inc, e.zone, e.known, e.gone) = (s.incarnation, s.zone, known, false);
        if new {
            e.came = self.time;
        }
        if new && (by_slot || known && e.num == NONE) {
            e.num = i as u16;
        } else if new && !(known && met) || lost {
            self.draw(i);
        }
        if let Some((inc, num, was_known)) = past {
            self.record_past(i, inc, num, was_known);
        }
        let hand = zone::kind(s.zone, N) == ZoneKind::Hand;
        if lost && hand { bit(s.zone / 3) } else { 0 }
    }

    /// The recipient is told of the object `s` in slot `i`, which it knows when `known`. Returns the bit of the hand
    /// in which it no longer knows it.
    fn see(&mut self, i: usize, s: &Slot, known: bool) -> u8 {
        if !seat_view::live(s, N) {
            self.see_gone(i);
            return 0;
        }
        let by_slot = known && self.lost & bit(s.owner()) == 0;
        if self.slots.get(i).is_some_and(|e| e.freed) {
            self.see_freed(i, s, known, by_slot);
            return 0;
        }
        self.see_live(i, s, known, by_slot)
    }

    /// Clears transient `was` markers and transitions slots that left the game into `freed`.
    fn release_gone(&mut self) {
        for e in &mut self.slots {
            e.was = NONE;
            if e.gone {
                e.gone = false;
                e.freed = true;
                e.known = false;
                e.zone = u8::MAX;
            }
        }
    }

    /// The hidden cards of the zones `at` get other numbers.
    fn mixed(&mut self, at: impl Fn(&Entry) -> bool) {
        for i in 0..self.slots.len() {
            let e = self.slots.get(i).filter(|e| e.num != NONE && !e.known);
            if e.is_some_and(&at) {
                self.draw(i);
            }
        }
    }

    /// The hidden cards of the hands of the seats `hands` get other numbers.
    fn mix_hands(&mut self, hands: u8) {
        if hands != 0 {
            self.mixed(|e| zone::kind(e.zone, N) == ZoneKind::Hand && hands & bit(e.zone / 3) != 0);
        }
    }

    /// The numbers go on with event `h`. Returns the seats with a hand of which it names a card.
    fn event(&mut self, h: &Happened, who: u8) -> u8 {
        if h.left != 0 || h.ev.event_kind() == Some(K::SeatLeaves) {
            self.had_leave = true;
        }
        let mut hands = 0;
        for (i, s) in names(h).into_iter().flatten() {
            if let Some(s) = s.as_ref() {
                hands |= self.see(i, s, knows(s, h.left, who));
                if seat_view::live(s, N) && zone::kind(s.zone, N) == ZoneKind::Hand {
                    hands |= bit(s.zone / 3);
                }
            }
        }
        if h.ev.event_kind() == Some(K::Shuffle) {
            let library = |z: u8| zone::kind(z, N) == ZoneKind::Library && z / 3 == h.ev.seat();
            for e in self.slots.iter_mut().filter(|e| library(e.zone)) {
                if e.known {
                    self.lost |= bit(h.ev.seat());
                }
                e.known = false;
            }
            self.mixed(|e| library(e.zone));
        }
        hands
    }
}

impl Numbers {
    /// No object yet, in the game of `seed`; `mask`: `crate::session::Setup::mask`.
    pub fn new(seed: u64, mask: u64) -> Self {
        let told = |r: usize| Told {
            key: mix(mix(mix(seed) ^ mask) ^ r as u64),
            slots: vec![Entry::EMPTY; SLOTS],
            lost: 0,
            time: 0,
            had_leave: false,
            past: BTreeMap::new(),
        };
        Self {
            to: core::array::from_fn(told),
        }
    }

    /// The numbers of the store as it stands (a store that no session plays).
    pub fn of(g: &mut St) -> Self {
        let mut n = Self::new(0, 0);
        for who in (0..N as u8).chain([PUBLIC]) {
            n.catch_up(who, g);
        }
        n
    }

    /// Goes through `rows`, the events that `who` is told of now, and has `write` write each with the numbers of that
    /// moment. Those in a row on hidden objects of one owner come by their numbers and not as the engine wrote them.
    pub fn follow(&mut self, who: u8, rows: &[Happened], mut write: impl FnMut(&Self, &Happened)) {
        let Some(r) = row(who) else {
            rows.iter().for_each(|h| write(self, h));
            return;
        };
        let mut down: Vec<usize> = rows.iter().filter_map(|h| put_down(h, who)).collect();
        down.dedup();
        // A row that nobody is sent stands between two that are, and names no object.
        let sent: Vec<Happened> = rows.iter().filter(|h| is_sent(&h.ev)).copied().collect();
        let mut rest = &sent[..];
        while !rest.is_empty() {
            let (now, later) = rest.split_at(run(rest, who).min(rest.len()));
            rest = later;
            let to = &mut self.to[r];
            to.time += 1;
            let hands = now.iter().fold(0, |m, h| m | to.event(h, who));
            // Several that were put down in one message can't be told apart.
            for h in now.iter().filter(|_| down.len() > 1) {
                let e = put_down(h, who).and_then(|i| to.slots.get_mut(i));
                e.into_iter().for_each(|e| e.was = NONE);
            }
            let mut told: Vec<&Happened> = now.iter().collect();
            // A player is a small number, and has no slot.
            let place = |h: &Happened, v: u32| {
                let player = v >> 16 == 0 && h.ev.event_kind() != Some(K::ZoneMove);
                if player {
                    v
                } else {
                    u32::from(self.num(who, v as u16))
                }
            };
            // The kinds one behind another, as the engine wrote the first of each.
            let kind = |h: &Happened| now.iter().position(|x| x.ev.kind == h.ev.kind);
            let secret = |h: &Happened| {
                // Then, or at the end of the run: a look follows what was told of the card before it.
                let mut of = names(h).into_iter().flatten();
                of.any(|(i, s)| {
                    let e = self.entry(who, i as u16);
                    let hid = |s: &Slot| seat_view::live(s, N) && !knows(s, h.left, who);
                    s.as_ref().is_some_and(hid) || e.is_some_and(|e| !e.known || drawn(e.num))
                })
            };
            if now.iter().any(secret) {
                told.sort_by_key(|h| (kind(h), place(h, h.ev.a), place(h, h.ev.b), h.ev.c()));
            }
            told.into_iter().for_each(|h| write(self, h));
            let to = &mut self.to[r];
            to.release_gone();
            to.mix_hands(hands);
        }
    }

    /// Brings the numbers of `who`, who was told of all that happened, up to `g`: what no event sent to it says, as
    /// that a card shown before is hidden again. Cost: one read per slot.
    pub fn catch_up(&mut self, who: u8, g: &mut St) {
        let Some(to) = row(who).and_then(|r| self.to.get_mut(r)) else {
            return;
        };
        to.time += 1;
        let left = zone::left_seats(&EmitStore::regions(g).header.seat_fields);
        if left != 0 {
            to.had_leave = true;
        }
        let mut hands = 0;
        for i in 0..SLOTS {
            let known = visible(g, i, who);
            if let Some(s) = EmitStore::regions(g).slots.get(i) {
                hands |= to.see(i, s, known);
            }
        }
        to.release_gone();
        to.mix_hands(hands);
    }

    fn entry(&self, who: u8, slot: u16) -> Option<&Entry> {
        self.to.get(row(who)?)?.slots.get(usize::from(slot))
    }

    /// The number and visibility `who` was told for departed object `obj` (packed `ObjRef`) before
    /// it left its zone or the game.
    pub(super) fn past(&self, who: u8, obj: u32) -> Option<(u16, bool)> {
        if who == ALL {
            return Some((obj as u16, true));
        }
        self.to.get(row(who)?)?.past.get(&obj).copied()
    }

    /// The number `who` is told for the object in `slot`.
    pub fn num(&self, who: u8, slot: u16) -> u16 {
        let told = self.entry(who, slot).map(|e| e.num);
        // An empty slot no object was in.
        told.filter(|&n| n != NONE).unwrap_or(slot)
    }

    /// The number of the object `slot` was before the event being written moved it, when it has another now.
    pub fn was(&self, who: u8, slot: u16) -> Option<u16> {
        let e = self.entry(who, slot)?;
        (e.was != NONE && e.was != e.num).then_some(e.was)
    }
}

/// Sorts the items `key` gives a number by it, among the places they hold: their order would tell their slots' order.
pub(super) fn by_number<T: Clone, K: Ord + Copy>(
    items: &mut [T],
    mut key: impl FnMut(&T) -> Option<K>,
) {
    let mut held: Vec<(usize, K)> = Vec::new();
    for (i, x) in items.iter().enumerate() {
        held.extend(key(x).map(|n| (i, n)));
    }
    let places: Vec<usize> = held.iter().map(|h| h.0).collect();
    held.sort_by_key(|h| h.1);
    let sorted: Vec<T> = held
        .iter()
        .filter_map(|h| items.get(h.0).cloned())
        .collect();
    for (at, x) in places.into_iter().zip(sorted) {
        if let Some(p) = items.get_mut(at) {
            *p = x;
        }
    }
}

impl For<'_> {
    /// The number the recipient is told for the object in `slot`.
    pub(super) fn num(&self, slot: usize) -> i64 {
        i64::from(self.nums.num(self.seat, slot as u16))
    }

    /// The number of the object in `slot` when the recipient doesn't know it.
    pub(super) fn hidden(&mut self, slot: u16) -> Option<u16> {
        let vis = visible(self.g, usize::from(slot), self.seat);
        (!vis).then(|| self.nums.num(self.seat, slot))
    }

    /// Whether the place of the object in `slot` among others would tell the recipient what its number does not: it
    /// is hidden, or its number was drawn.
    pub(super) fn apart(&mut self, slot: u16) -> bool {
        is_apart(self.g, self.nums, self.seat, slot)
    }

    /// Puts `slots` in the order of their numbers when one of them is [`apart`](Self::apart).
    pub(super) fn arrange(&mut self, slots: &mut [u16]) {
        if slots.len() > 1 && slots.iter().any(|&s| self.apart(s)) {
            slots.sort_by_key(|&s| self.nums.num(self.seat, s));
        }
    }

    /// The objects `slots` of the zone `z`, which the game lists as they came, in the order the recipient is told
    /// them: those that came at once by their numbers, and the hidden ones among their places.
    pub(super) fn listed(&mut self, z: u8, slots: &mut [u16]) {
        let kind = zone::kind(z, N);
        if kind == ZoneKind::Stack {
            return;
        }
        let (nums, who) = (self.nums, self.seat);
        let came = |s: u16| nums.entry(who, s).map(|e| e.came);
        for at_once in slots.chunk_by_mut(|&a, &b| came(a) == came(b)) {
            self.arrange(at_once);
        }
        by_number(slots, |&s| self.hidden(s));
    }
}

/// The slots action code `code` names, each with its place in the operand.
fn named(g: &mut St, code: u32, topic: Topic) -> [Option<(u16, u32)>; 2] {
    let object = |r| match r {
        legal_operand::Ref::Object(slot) => Some((slot, 0)),
        legal_operand::Ref::Seat(_) => None,
    };
    match legal_operand::decode(code) {
        Action::PlayLand { slot, .. }
        | Action::TurnFaceUp { slot }
        | Action::Suspend { slot }
        | Action::Foretell { slot }
        | Action::Plot { slot }
        | Action::EndEffect { slot }
        | Action::Cast { slot, .. }
        | Action::Mana { slot, .. }
        | Action::Activate { slot, .. } => [Some((slot, 8)), None],
        Action::Attack { slot, target } => [Some((slot, 12)), object(target)],
        // Its attacker's row is no slot: `told_row`.
        Action::Block { slot, .. } => [Some((slot, 12)), None],
        Action::Choose { n } if topic == Topic::Mana => [
            Some((gx_core::control::cast::convoke::decode(n).0, 3)),
            None,
        ],
        Action::Choose { n } => [super::operand::offered(g, topic, n).map(|s| (s, 0)), None],
        _ => [None, None],
    }
}

/// Action code `code` as the recipient is told it: each slot it names is that object's number, and
/// a `TriggerOrder` row uses the per-question [`OrderRows`] mapping when present.
pub(super) fn told_code_with(
    f: &mut For<'_>,
    code: u32,
    topic: Topic,
    orders: Option<&OrderRows>,
) -> u32 {
    let mut told = code;
    for (slot, at) in named(f.g, code, topic).into_iter().flatten() {
        let num = f.nums.num(f.seat, slot);
        told = told
            .wrapping_add(u32::from(num) << at)
            .wrapping_sub(u32::from(slot) << at);
    }
    match legal_operand::decode(code) {
        Action::Block { attacker_row, .. } => {
            told = told - attacker_row + told_row(f, attacker_row);
        }
        Action::Order { row } => {
            let next = orders.map_or(row, |o| o.told(row));
            told = told - row + next;
        }
        _ => {}
    }
    told
}

/// The live pending rows controlled by the same seat as `row` when a `TriggerOrder` frame is on top
/// (`FrameKind::TriggerOrder`, not `Resolve`'s copy order), each as `(row, source_obj_ref)`.
fn order_rows(g: &mut St, row: u32) -> Vec<(u32, u32)> {
    let r = EmitStore::regions(g);
    let is_trig = gx_core::control::frame_at(r.frames, r.control.used, r.control.top)
        .is_some_and(|fr| fr.kind == gx_core::control::FrameKind::TriggerOrder);
    let Ok(i) = usize::try_from(row) else {
        return Vec::new();
    };
    let is_used = |idx: usize| {
        r.pending_free
            .get(idx / 32)
            .is_some_and(|w| w & (1 << (idx % 32)) == 0)
    };
    let Some(ctl) = (is_trig && is_used(i))
        .then(|| r.pending.get(i))
        .flatten()
        .map(|p| p.controller)
    else {
        return Vec::new();
    };
    (0..r.pending.len())
        .filter(|&k| is_used(k))
        .filter_map(|k| {
            let p = r.pending.get(k)?;
            (p.controller == ctl).then_some((k as u32, p.source))
        })
        .collect()
}

/// Told number and `apart` flag of a pending trigger's `source` (`ObjRef`), following the object
/// rather than the raw slot: live incarnation via `resolve`, else departed incarnation via `past`.
fn pending_source_info(g: &mut St, nums: &Numbers, seat: u8, source: u32) -> Option<(u16, bool)> {
    if source == 0 {
        return None;
    }
    let live = gx_state::store::resolve(EmitStore::regions(g).slots, ObjRef::from_u32(source));
    if let Some(slot) = live {
        return Some((nums.num(seat, slot), is_apart(g, nums, seat, slot)));
    }
    let (num, was_known) = nums.past(seat, source)?;
    Some((num, drawn(num) || !was_known))
}

/// The waiting triggers of a `TriggerOrder` question in the order the recipient is told them
/// (`rows[told_index] == engine_row`, `by_row[engine_row] == told_index`), scanned once per
/// question with O(1) forward and inverse lookups (CR 400.2, 406.3, 603.3b).
pub(crate) struct OrderRows {
    rows: Vec<u32>,
    by_row: Vec<u16>,
    apart: bool,
}

impl OrderRows {
    /// Builds the told row order once for a posed `TriggerOrder` question (`FrameKind::TriggerOrder`,
    /// not `Resolve`'s copy order); `None` for any other question.
    pub(crate) fn of(
        g: &mut St,
        nums: &Numbers,
        seat: u8,
        d: &Decision,
        codes: &[u32],
    ) -> Option<Self> {
        if d.kind != DecisionKind::TriggerOrder {
            return None;
        }
        let raw: Vec<(u32, u32)> = {
            let r = EmitStore::regions(g);
            let is_trig = gx_core::control::frame_at(r.frames, r.control.used, r.control.top)
                .is_some_and(|fr| fr.kind == gx_core::control::FrameKind::TriggerOrder);
            if !is_trig {
                return None;
            }
            codes
                .iter()
                .filter_map(|&c| match legal_operand::decode(c) {
                    Action::Order { row } => {
                        let i = usize::try_from(row).ok()?;
                        let used = r
                            .pending_free
                            .get(i / 32)
                            .is_some_and(|w| w & (1 << (i % 32)) == 0);
                        let p = used.then(|| r.pending.get(i)).flatten()?;
                        Some((row, p.source))
                    }
                    _ => None,
                })
                .collect()
        };
        (!raw.is_empty()).then(|| Self::from_rows(g, nums, seat, &raw))
    }

    /// Scans the live pending triggers controlled by the same seat as `row` when a `TriggerOrder`
    /// frame is on top (for standalone [`super::write_option`] calls without a posed question).
    pub(super) fn of_row(g: &mut St, nums: &Numbers, seat: u8, row: u32) -> Option<Self> {
        let raw = order_rows(g, row);
        (!raw.is_empty()).then(|| Self::from_rows(g, nums, seat, &raw))
    }

    /// Sorts `raw` by source number when any waiting trigger's source is `apart`, otherwise keeps
    /// engine order; builds O(1) forward (`by_row`) and inverse (`rows`) maps.
    fn from_rows(g: &mut St, nums: &Numbers, seat: u8, raw: &[(u32, u32)]) -> Self {
        let mut all: Vec<(u32, u16, bool)> = raw
            .iter()
            .map(|&(row, src)| {
                let (num, apart) = pending_source_info(g, nums, seat, src).unwrap_or((NONE, false));
                (row, num, apart)
            })
            .collect();
        let apart = all.iter().any(|x| x.2);
        if apart {
            all.sort_unstable_by_key(|&(k, num, _)| (num, k));
        }
        let max_row = all.iter().map(|x| x.0 as usize).max().unwrap_or(0);
        let mut by_row = vec![NONE; max_row + 1];
        let mut rows = Vec::with_capacity(all.len());
        for (idx, &(row, _, _)) in all.iter().enumerate() {
            rows.push(row);
            if let Some(cell) = by_row.get_mut(row as usize) {
                *cell = idx as u16;
            }
        }
        Self {
            rows,
            by_row,
            apart,
        }
    }

    /// The row the recipient is told for pending trigger row `row`: O(1) lookup.
    pub(super) fn told(&self, row: u32) -> u32 {
        self.by_row
            .get(row as usize)
            .copied()
            .filter(|&k| k != NONE)
            .map_or(row, u32::from)
    }

    /// The engine pending row corresponding to told row index `told`: O(1) lookup.
    fn engine(&self, told: u32) -> Option<u32> {
        self.rows.get(told as usize).copied()
    }
}

/// The row the recipient is told for the attacker in combat row `row`. Attackers get their rows in slot order, so
/// the rows would tell the slots of face-down ones apart (CR 708.5): they are dealt out by the attackers' numbers.
pub(super) fn told_row(f: &mut For<'_>, row: u32) -> u32 {
    let all = super::combat::read(f.g);
    let mut by: Vec<(i64, u16)> = all
        .iter()
        .map(|a| (f.num(usize::from(a.attacker)), a.row))
        .collect();
    by.sort_unstable();
    let at = by.iter().position(|x| u32::from(x.1) == row);
    let told = at.and_then(|k| all.get(k)).map(|a| u32::from(a.row));
    told.unwrap_or(row)
}

/// Whether the place of the object in `slot` among others would tell `seat` what its number does not: it is hidden,
/// or its number was drawn.
fn is_apart(g: &mut St, nums: &Numbers, seat: u8, slot: u16) -> bool {
    drawn(nums.num(seat, slot)) || !visible(g, usize::from(slot), seat)
}

/// The places of `slots` in the order of the numbers `seat` is told for them; `None` when their places tell it
/// nothing its numbers do not ([`For::apart`]).
pub(crate) fn unknown_order(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    slots: &[u16],
) -> Option<Vec<usize>> {
    if slots.iter().all(|&s| !is_apart(g, nums, seat, s)) {
        return None;
    }
    let mut of: Vec<(u16, usize)> = (slots.iter().map(|&s| nums.num(seat, s)))
        .zip(0..)
        .collect();
    of.sort_unstable();
    Some(of.into_iter().map(|x| x.1).collect())
}

/// The posed option seat `seat` was told as `id`: `None` when it was told no such one.
pub(crate) fn code_of(g: &mut St, nums: &Numbers, seat: u8, p: &Posed, id: u32) -> Option<u32> {
    let orders = OrderRows::of(g, nums, seat, &p.decision, &p.codes);
    if let Some(o) = &orders
        && let Action::Order { row } = legal_operand::decode(id)
    {
        return o
            .engine(row)
            .map(|eng| gx_core::legal::code(gx_core::legal::class::ORDER, eng));
    }
    let mut defs = super::Defs::default();
    let mut f = For {
        g,
        seat,
        defs: &mut defs,
        nums,
    };
    p.codes
        .iter()
        .copied()
        .find(|&c| told_code_with(&mut f, c, p.topic, orders.as_ref()) == id)
}

/// The ids seat `seat` is told for the options `codes` of posed decision `p`: what [`code_of`] reads back.
pub(crate) fn ids_of(g: &mut St, nums: &Numbers, seat: u8, p: &Posed, codes: &[u32]) -> Vec<u32> {
    let orders = OrderRows::of(g, nums, seat, &p.decision, &p.codes);
    let mut defs = super::Defs::default();
    let mut f = For {
        g,
        seat,
        defs: &mut defs,
        nums,
    };
    (codes.iter())
        .map(|&c| told_code_with(&mut f, c, p.topic, orders.as_ref()))
        .collect()
}

/// Resolves several wire option ids against the same posed decision `p`, scanning waiting triggers
/// at most once for the whole batch with O(1) lookup per `TriggerOrder` id.
pub(crate) fn codes_of(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    p: &Posed,
    ids: &[Option<u32>],
) -> Vec<Option<u32>> {
    let orders = OrderRows::of(g, nums, seat, &p.decision, &p.codes);
    if let Some(o) = &orders {
        return ids
            .iter()
            .map(|&want| {
                let Action::Order { row } = legal_operand::decode(want?) else {
                    return None;
                };
                o.engine(row)
                    .map(|eng| gx_core::legal::code(gx_core::legal::class::ORDER, eng))
            })
            .collect();
    }
    let mut defs = super::Defs::default();
    let mut f = For {
        g,
        seat,
        defs: &mut defs,
        nums,
    };
    ids.iter()
        .map(|&want| {
            let id = want?;
            p.codes
                .iter()
                .copied()
                .find(|&c| told_code_with(&mut f, c, p.topic, None) == id)
        })
        .collect()
}

/// Whether `codes` of a `DeclareAttackers` decision contains at least two distinct attacker slots
/// and at least one of them is [`is_apart`], so the session buffers single-step attacker picks in
/// told order and maps them back to engine slot order before `gx-core` sees them (CR 508.1a).
pub(crate) fn has_apart_attacker(g: &mut St, nums: &Numbers, seat: u8, codes: &[u32]) -> bool {
    let mut first: Option<u16> = None;
    let mut multiple = false;
    let mut apart = false;
    for &c in codes {
        if let Action::Attack { slot, .. } = legal_operand::decode(c) {
            if let Some(prev) = first {
                if prev != slot {
                    multiple = true;
                }
            } else {
                first = Some(slot);
            }
            if !apart && is_apart(g, nums, seat, slot) {
                apart = true;
            }
            if multiple && apart {
                return true;
            }
        }
    }
    false
}

/// Whether option `code` names an object whose engine order would tell `seat` more than its number ([`is_apart`]).
fn option_apart(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    d: &Decision,
    code: u32,
    orders: Option<&OrderRows>,
) -> bool {
    let [a, b] = named(g, code, d.topic);
    if let Some((s, _)) = a
        && is_apart(g, nums, seat, s)
    {
        return true;
    }
    if let Some((s, _)) = b
        && is_apart(g, nums, seat, s)
    {
        return true;
    }
    match legal_operand::decode(code) {
        Action::Block { attacker_row, .. } => {
            super::combat::attacker(g, attacker_row).is_some_and(|s| is_apart(g, nums, seat, s))
        }
        Action::Order { .. } => orders.is_some_and(|o| o.apart),
        _ => false,
    }
}

/// The posed options `codes` in the order `seat` is told them; `None` when none of them names an object whose place
/// would tell more than its number ([`For::apart`]), so games without hidden or drawn options make no copy. Both
/// wire decisions (`session::lines`) and native bots (`session::native`) use this order.
pub(crate) fn told_order(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    d: &Decision,
    codes: &[u32],
) -> Option<Vec<u32>> {
    let orders = OrderRows::of(g, nums, seat, d, codes);
    told_order_with(g, nums, seat, d, codes, orders.as_ref())
}

/// [`told_order`] reusing an [`OrderRows`] already built for this question.
pub(crate) fn told_order_with(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    d: &Decision,
    codes: &[u32],
    orders: Option<&OrderRows>,
) -> Option<Vec<u32>> {
    if d.kind == DecisionKind::Mulligan || codes.len() <= 1 {
        return None;
    }
    if d.kind == DecisionKind::TriggerOrder
        && let Some(o) = orders
    {
        return o.apart.then(|| {
            o.rows
                .iter()
                .map(|&r| gx_core::legal::code(gx_core::legal::class::ORDER, r))
                .collect()
        });
    }
    if !codes
        .iter()
        .any(|&c| option_apart(g, nums, seat, d, c, orders))
    {
        return None;
    }
    let mut out = codes.to_vec();
    let mut defs = super::Defs::default();
    let mut f = For {
        g,
        seat,
        defs: &mut defs,
        nums,
    };
    out.sort_by_cached_key(|&c| told_code_with(&mut f, c, d.topic, orders));
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_state::event::Event;

    #[test]
    fn same_batch_leave_and_reuse_clears_gone() {
        let mut nums = Numbers::new(7, 0);
        let slot = 12usize;
        let base = St::EMPTY.slots[0];
        let live1 = Slot {
            zone: zone::battlefield(N),
            incarnation: 1,
            card: 3,
            known: 0x0f,
            ..base
        };
        let dead = Slot {
            zone: zone::NONE,
            incarnation: 1,
            card: 3,
            known: 0,
            ..base
        };
        let live2 = Slot {
            zone: zone::battlefield(N),
            incarnation: 2,
            card: 4,
            known: 0x0f,
            ..base
        };
        let dest_bf = zone::pack_dest(zone::battlefield(N), zone::Pos::Bottom);
        let dest_none = zone::pack_dest(zone::NONE, zone::Pos::Bottom);
        let h_enter = Happened {
            ev: Event::zone_move(1, slot as u32, dest_bf, zone::Cause::Create),
            objs: [Some(live1), None],
            left: 0,
        };
        nums.follow(0, &[h_enter], |_, _| {});
        // Leave and reuse of the same slot in one batch (same `ev.batch`).
        let h_leave = Happened {
            ev: Event::zone_move(2, slot as u32, dest_none, zone::Cause::Effect),
            objs: [Some(dead), None],
            left: 0,
        };
        let h_reuse = Happened {
            ev: Event::zone_move(2, slot as u32, dest_bf, zone::Cause::Create),
            objs: [Some(live2), None],
            left: 0,
        };
        nums.follow(0, &[h_leave, h_reuse], |_, _| {});
        let e = nums.entry(0, slot as u16).expect("entry");
        assert!(
            !e.gone && !e.freed,
            "new live object must not be marked freed"
        );
        assert_eq!(e.inc, 2);
        assert_eq!(e.zone, zone::battlefield(N));
    }
}
