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

use gx_core::control::Topic;
use gx_core::legal::operand::{self as legal_operand, Action, OBJECT_BASE};
use gx_state::event::{EmitStore, EventKind as K};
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

/// Whether `h` moves an object to a zone whose objects have no order in the game.
fn unordered(h: &Happened) -> bool {
    let to = zone::kind(zone::unpack_dest(h.ev.c()).0, N);
    let ordered = matches!(
        to,
        ZoneKind::Library | ZoneKind::Graveyard | ZoneKind::Stack
    );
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

    /// The recipient is told of the object `s` in slot `i`, which it knows when `known`. Returns the bit of the hand
    /// in which it no longer knows it.
    fn see(&mut self, i: usize, s: &Slot, known: bool) -> u8 {
        // What left the game keeps its number for the event that says so.
        let Some(e) = self.slots.get_mut(i).filter(|_| seat_view::live(s, N)) else {
            return 0;
        };
        // A rollback may give an incarnation twice: the zone tells the two apart.
        let new = e.num == NONE || s.incarnation != e.inc || s.zone != e.zone;
        let lost = !new && e.known && !known && kept_secret(s.zone);
        if e.num != NONE && e.known && !known {
            self.lost |= bit(s.owner());
        }
        // An object that was never hidden: nobody asks which of several it is.
        let met = e.num == NONE || e.known;
        let by_slot = known && self.lost & bit(s.owner()) == 0;
        if new && e.num != NONE && !kept_secret(e.zone) && e.was == NONE {
            e.was = e.num;
        }
        (e.inc, e.zone, e.known) = (s.incarnation, s.zone, known);
        if new {
            e.came = self.time;
        }
        if new && (by_slot || known && e.num == NONE) {
            e.num = i as u16;
        } else if new && !(known && met) || lost {
            self.draw(i);
        }
        let hand = zone::kind(s.zone, N) == ZoneKind::Hand;
        if lost && hand { bit(s.zone / 3) } else { 0 }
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
                    let hid = |s: &Slot| {
                        let drawn = e.is_some_and(|e| drawn(e.num)) && s.owner() != who;
                        seat_view::live(s, N) && (drawn || !knows(s, h.left, who))
                    };
                    s.as_ref().is_some_and(hid) || e.is_some_and(|e| !e.known)
                })
            };
            if now.iter().any(secret) {
                told.sort_by_key(|h| (kind(h), place(h, h.ev.a), place(h, h.ev.b), h.ev.c()));
            }
            told.into_iter().for_each(|h| write(self, h));
            let to = &mut self.to[r];
            to.slots.iter_mut().for_each(|e| e.was = NONE);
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
        let mut hands = 0;
        for i in 0..SLOTS {
            let known = visible(g, i, who);
            if let Some(s) = EmitStore::regions(g).slots.get(i) {
                hands |= to.see(i, s, known);
            }
        }
        to.slots.iter_mut().for_each(|e| e.was = NONE);
        to.mix_hands(hands);
    }

    fn entry(&self, who: u8, slot: u16) -> Option<&Entry> {
        self.to.get(row(who)?)?.slots.get(usize::from(slot))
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
    /// is hidden, or its number was drawn. Open (#7947): its own known cards keep their place, though that can tell it
    /// something too. One of two equal cards is exiled face down out of its library, the other shuffled into it; which
    /// of them it draws later, the place beside a card of known slot says. Native bots see the same order.
    pub(super) fn apart(&mut self, slot: u16) -> bool {
        let drawn = drawn(self.nums.num(self.seat, slot));
        let s = self.g.slots.get(usize::from(slot));
        drawn && s.is_some_and(|s| s.owner() != self.seat) || self.hidden(slot).is_some()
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
        if kind != ZoneKind::Graveyard {
            let (nums, who) = (self.nums, self.seat);
            let came = |s: u16| nums.entry(who, s).map(|e| e.came);
            for at_once in slots.chunk_by_mut(|&a, &b| came(a) == came(b)) {
                self.arrange(at_once);
            }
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

/// Action code `code` as the recipient is told it: each slot it names is that object's number.
pub(super) fn told_code(f: &mut For<'_>, code: u32, topic: Topic) -> u32 {
    let mut told = code;
    for (slot, at) in named(f.g, code, topic).into_iter().flatten() {
        let num = f.nums.num(f.seat, slot);
        told = told
            .wrapping_add(u32::from(num) << at)
            .wrapping_sub(u32::from(slot) << at);
    }
    if let Action::Block { attacker_row, .. } = legal_operand::decode(code) {
        told = told - attacker_row + told_row(f, attacker_row);
    }
    told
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

/// The places of `slots` in the order of the numbers `seat` is told for them; `None` when their places tell it
/// nothing its numbers do not ([`For::apart`]).
pub(crate) fn unknown_order(
    g: &mut St,
    nums: &Numbers,
    seat: u8,
    slots: &[u16],
) -> Option<Vec<usize>> {
    let told = |g: &mut St, s: u16| {
        let own = g
            .slots
            .get(usize::from(s))
            .is_some_and(|x| x.owner() == seat);
        visible(g, usize::from(s), seat) && (own || !drawn(nums.num(seat, s)))
    };
    if slots.iter().all(|&s| told(g, s)) {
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
    let mut defs = super::Defs::default();
    let mut f = For {
        g,
        seat,
        defs: &mut defs,
        nums,
    };
    let mut codes = p.codes.iter().copied();
    codes.find(|&c| told_code(&mut f, c, p.topic) == id)
}

/// The posed options in the order the recipient is told them. The engine lists them in slot order, so where the place
/// of one would tell more than its number ([`For::apart`]), those on objects are put in the order of their numbers.
pub(crate) fn told_order(f: &mut For<'_>, p: &Posed) -> Vec<u32> {
    let mut codes = p.codes.clone();
    if p.decision.kind == gx_core::control::DecisionKind::Mulligan {
        return codes;
    }
    let slot = |f: &mut For<'_>, c| {
        let slots = named(f.g, c, p.topic);
        slots.into_iter().flatten().map(|(s, _)| s).next()
    };
    let attacker = |f: &mut For<'_>, c| match legal_operand::decode(c) {
        Action::Block { attacker_row, .. } => super::combat::attacker(f.g, attacker_row),
        _ => None,
    };
    let apart = codes.iter().any(|&c| {
        let of = [slot(f, c), attacker(f, c)];
        of.into_iter().flatten().any(|s| f.apart(s))
    });
    if apart {
        by_number(&mut codes, |&c| {
            let s = slot(f, c)?;
            let of = attacker(f, c).map_or(0, |a| f.num(usize::from(a)));
            Some((f.num(usize::from(s)), of))
        });
    }
    codes
}
