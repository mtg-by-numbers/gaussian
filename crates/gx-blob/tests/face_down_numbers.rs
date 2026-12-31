//! Which card of a hand lies face down is told by nothing in the copy of a seat that may not look at
//! it (CR 708.5, 400.2; #7825; docs/hld/12-state-blob.md, "Redact"): two games that differ in that alone
//! give the seat one blob, whatever names the card, and what named it still does.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::canon::link_tag;
use gx_blob::redact::{N4, Room, SeatNumbers, cover, redact};
use gx_state::event::emit::{combat_at, combat_role};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};

const N: usize = 4;
const OWNER: u8 = 3;

fn em(g: &mut Store, d: &mut Derived, ev: Event) -> u32 {
    let to = emit::<NoJournal, (), Store>(g, d, &mut (), &ev, &[]);
    to.unwrap().to_u32()
}

/// Seat 0 knew the three cards in seat 3's hand; `which` of them lies face down on the battlefield
/// now. Returns it too.
fn game(which: u16) -> (Box<Store>, Box<Derived>, u32) {
    let (mut g, mut d) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
    let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
    for slot in 0..3 {
        let ev = Event::zone_move(0, slot, hand, Cause::Create);
        em(&mut g, &mut d, ev.with_b((101 + slot) | u32::from(OWNER) << 24));
    }
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    // An object all can see, of seat 0.
    em(&mut g, &mut d, Event::zone_move(0, 5, bf, Cause::Create).with_b(500));
    let o = g.obj(which).unwrap().to_u32();
    let down = em(&mut g, &mut d, Event::zone_move(1, o, bf, Cause::Effect));
    em(&mut g, &mut d, Event::new(K::TurnFaceDown, 1).with_a(down));
    (g, d, down)
}

/// The copy of `g` that `seat` gets.
fn copy(g: &Store, seat: u8) -> Vec<u8> {
    let (mut raw, mut out) = (vec![0u8; Store::MAX_BYTES], vec![0u8; Store::MAX_BYTES]);
    let n = g.encode(&mut raw).unwrap();
    let k = redact(&raw[..n], seat, &mut Box::new(Room::<Store>::ZERO), &mut out).unwrap();
    out.truncate(k);
    out
}

#[test]
fn a_hidden_card_that_lies_face_down_gives_one_copy_whichever_it_is() {
    let ((a, ..), (b, ..)) = (game(0), game(1));
    for seat in 0..N as u8 {
        assert_eq!(copy(&a, seat) == copy(&b, seat), seat != OWNER, "seat {seat}");
        let mut back = Box::new(Store::EMPTY);
        back.decode(&copy(&a, seat)).expect("it is played on from");
    }
    // The control: without the new numbers the copies differ.
    let covered = |g: &Store| {
        let (mut raw, mut out) = (vec![0u8; Store::MAX_BYTES], vec![0u8; Store::MAX_BYTES]);
        let n = g.encode(&mut raw).unwrap();
        cover(&N4, &raw[..n], 0, &mut out).unwrap();
        out
    };
    assert!(covered(&a) != covered(&b));
}

/// A place that names an object: its name, what puts the name `o` there, and what reads it back.
type Place = (&'static str, fn(&mut Store, u32), fn(&Store) -> u32);

/// Takes row 0 of a pool.
fn take(free: &mut [u32]) {
    zone::set_bit(free, 0, false);
}

const PLACES: &[Place] = &[
    ("Slot::attached", |g, o| g.slots[5].attached = o, |g| g.slots[5].attached),
    ("Slot::stack_source", |g, o| g.slots[5].stack_source = o, |g| g.slots[5].stack_source),
    ("Lki::old", |g, o| { take(&mut g.lki_free); g.lki[0].old = o }, |g| g.lki[0].old),
    ("Lki::new_ref", |g, o| {
        take(&mut g.lki_free);
        (g.lki[0].new_ref, g.lki[0].from) = (o, zone::battlefield(N))
    }, |g| g.lki[0].new_ref),
    ("Lki::attached", |g, o| { take(&mut g.lki_free); g.lki[0].attached = o }, |g| g.lki[0].attached),
    ("Pending::source", |g, o| { take(&mut g.pending_free); g.pending[0].source = o }, |g| g.pending[0].source),
    ("Pending::subject", |g, o| { take(&mut g.pending_free); g.pending[0].subject = o }, |g| g.pending[0].subject),
    ("Delayed::source", |g, o| { take(&mut g.delayed_free); g.delayed[0].source = o }, |g| g.delayed[0].source),
    ("Delayed::named", |g, o| { take(&mut g.delayed_free); g.delayed[0].named = o }, |g| g.delayed[0].named),
    ("TrigMark::source", |g, o| { take(&mut g.trig_free); g.trig_records[0].source = o }, |g| g.trig_records[0].source),
    ("Shield::source", |g, o| { take(&mut g.shields_free); g.shields[0].source = o }, |g| g.shields[0].source),
    ("Shield::recipient", |g, o| { take(&mut g.shields_free); g.shields[0].recipient = o }, |g| g.shields[0].recipient),
    ("CeRecord::src", |g, o| { take(&mut g.ce_free); g.ce[0].src = o }, |g| g.ce[0].src),
    ("CeRecord::scope", |g, o| { take(&mut g.ce_free); g.ce[0].scope = o }, |g| g.ce[0].scope),
    ("Combatant::obj", |g, o| g.combatants[0].obj = o, |g| g.combatants[0].obj),
    ("Combatant::target", |g, o| g.combatants[0].target = o, |g| g.combatants[0].target),
    ("Combatant::declared_target", |g, o| g.combatants[0].declared_target = o, |g| g.combatants[0].declared_target),
    ("targets", |g, o| { take(&mut g.targets_free); g.targets[0] = ObjRef::from_u32(o) }, |g| g.targets[0].to_u32()),
    ("LinkedAbilityRecord::owner", |g, o| { take(&mut g.links_free); g.links[0].owner = o }, |g| g.links[0].owner),
    ("Pile::obj", |g, o| { take(&mut g.piles_free); g.piles[0].obj = o }, |g| g.piles[0].obj),
    ("Sticker::obj", |g, o| { take(&mut g.stickers_free); g.stickers[0].obj = o }, |g| g.stickers[0].obj),
];

/// The face-down card in a copy: the last of its owner's three numbers, at the one incarnation of such
/// cards.
const NAMED: u32 = (zone::HIDDEN_INCARNATION as u32 + 2) << 16 | 2;

/// The store of the copy that seat 0 gets of `g`, with its new numbers.
fn numbered(g: &Store) -> (Vec<u8>, Box<Store>) {
    let mut out = vec![0u8; Store::MAX_BYTES];
    let mut covered = Box::new(*g);
    for s in covered.slots.iter_mut().filter(|s| s.zone != zone::NONE && s.known & 1 == 0) {
        // What `cover` does to the slots of this board: every card but the public one is seat 3's.
        (s.card, s.known) = (0, 0);
        if s.zone != zone::battlefield(N) {
            s.timestamp = 0;
        }
    }
    let mut work = Box::new(<Store as SeatNumbers>::WORK);
    let mut to = Box::new(Store::EMPTY);
    let c = covered.number(0, &mut work, &mut to).unwrap().expect("a card lies face down");
    let n = c.encode(&mut out).unwrap();
    out.truncate(n);
    (out, to)
}

#[test]
fn whatever_names_the_card_follows_it_and_tells_nothing() {
    for (name, put, read) in PLACES {
        let of = |which: u16| {
            let (mut g, _, down) = game(which);
            put(&mut g, down);
            assert_eq!(read(&g), down, "{name}: the board");
            let (blob, seen) = numbered(&g);
            assert_eq!(read(&seen), NAMED, "{name}");
            blob
        };
        assert!(of(0) == of(1), "{name}: a seat can tell which card it is");
    }
}

/// The places that hold no whole name: a slot number, a slot plus one, a tag, a bit of a set.
#[test]
fn a_part_of_a_name_follows_the_card_too() {
    let of = |which: u16| {
        let (mut g, _, down) = game(which);
        let slot = down as u16;
        for free in [&mut g.counter_free[..], &mut g.links_free[..], &mut g.locked_free[..]] {
            take(free);
        }
        g.counter_spill[0].slot = slot;
        g.links[0].link = 1;
        g.links[0].value = link_tag(down);
        g.seat_facts[1].ring_bearer = slot + 1;
        g.slots[5].attach_head = slot + 1;
        g.slots[5].attach_next = slot + 1;
        zone::set_bit(&mut g.locked[0], usize::from(slot), true);
        let (blob, seen) = numbered(&g);
        assert_eq!(seen.counter_spill[0].slot, 2);
        assert_eq!(seen.links[0].value, link_tag(NAMED));
        assert_eq!(seen.seat_facts[1].ring_bearer, 3);
        assert_eq!((seen.slots[5].attach_head, seen.slots[5].attach_next), (3, 3));
        assert_eq!(seen.locked[0][0], 1 << 2);
        blob
    };
    assert!(of(0) == of(1), "a seat can tell which card it is");
}

/// A reference to an object that is gone, and had the slot of the card, does not become one to the
/// card: it stays as the seat saw it (CR 400.7), and tells of no card.
#[test]
fn a_name_of_an_object_that_is_gone_does_not_follow_the_card() {
    let (mut g, _, down) = game(1);
    let gone = down - (1 << 16);
    g.combatants[0].declared_target = gone;
    let (_, seen) = numbered(&g);
    assert_eq!(seen.combatants[0].declared_target, gone);
}

/// All saw the face-down spell become the permanent, so what names the spell must not tell its slot
/// either: it has the new number, and still names an object that is gone (CR 400.7, 708.4).
#[test]
fn what_names_the_spell_that_the_card_was_tells_nothing() {
    let of = |which: u16, cast: bool| {
        let (mut g, _, down) = game(which);
        if cast {
            g.facts[usize::from(which)] = 1 << gx_state::facts::ZONE.mask().trailing_zeros();
        }
        g.combatants[0].declared_target = down - (1 << 16);
        let (blob, seen) = numbered(&g);
        (blob, seen.combatants[0].declared_target)
    };
    assert_eq!(of(0, true).1, NAMED - (1 << 16));
    assert!(of(0, true).0 == of(1, true).0, "the name of the spell tells which card it was");
    // The control: a card that was no spell is not said to be what lay in its slot before.
    assert_ne!(of(0, false).1, of(1, false).1);
}

/// Two cards that came at one time are told apart by neither their slots nor the timestamps they got in
/// the order of those.
#[test]
fn two_cards_that_come_at_one_time_tell_nothing_by_their_order() {
    // Seat 3 puts two of three cards down; one of the two gets a counter, in either order.
    let of = |first: u16, second: u16| {
        let (mut g, mut d) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
        let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
        for slot in 0..3 {
            let ev = Event::zone_move(0, slot, hand, Cause::Create);
            em(&mut g, &mut d, ev.with_b((101 + slot) | u32::from(OWNER) << 24));
        }
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        let mut two = [first, second];
        two.sort_unstable();
        for slot in two {
            let o = g.obj(slot).unwrap().to_u32();
            let o = em(&mut g, &mut d, Event::zone_move(1, o, bf, Cause::Effect));
            em(&mut g, &mut d, Event::new(K::TurnFaceDown, 1).with_a(o));
        }
        let o = g.obj(first).unwrap().to_u32();
        em(&mut g, &mut d, Event::new(K::AddCounters, 2).with_a(o).with_c(1 << 8 | 1));
        g
    };
    let one = copy(&of(0, 1), 0);
    for (first, second) in [(1, 0), (0, 2), (2, 0), (1, 2), (2, 1)] {
        assert!(copy(&of(first, second), 0) == one, "slots {first} and {second}");
    }
}

/// A copy of a copy is the copy.
#[test]
fn a_copy_of_a_copy_is_the_same() {
    let once = copy(&game(1).0, 0);
    let mut back = Box::new(Store::EMPTY);
    back.decode(&once).unwrap();
    assert!(copy(&back, 0) == once);
}

/// Seat 3's cards 0 and 1 lie face down; `put` writes something of the one named first, then of the other.
fn two(first: u16, put: fn(&mut Store, &mut Derived, [u32; 2])) -> Vec<u8> {
    let (mut g, mut d) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
    let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
    let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
    for slot in 0..3 {
        let ev = Event::zone_move(0, slot, hand, Cause::Create);
        em(&mut g, &mut d, ev.with_b((101 + slot) | u32::from(OWNER) << 24));
    }
    // Two equal objects that all can see.
    for slot in [5, 6] {
        em(&mut g, &mut d, Event::zone_move(0, slot, bf, Cause::Create).with_b(500));
    }
    for slot in [0, 1] {
        let o = g.obj(slot).unwrap().to_u32();
        let o = em(&mut g, &mut d, Event::zone_move(1, o, bf, Cause::Effect));
        em(&mut g, &mut d, Event::new(K::TurnFaceDown, 1).with_a(o));
    }
    let names = [first, 1 - first].map(|s| g.obj(s).unwrap().to_u32());
    put(&mut g, &mut d, names);
    copy(&g, 0)
}

/// CR 708.5: what the copy shows elsewhere tells two face-down cards apart, and never by the slots they have. Each
/// board is written twice, the cards changed about, and the seat gets one copy.
#[test]
fn what_tells_two_face_down_cards_apart_does_not_tell_their_slots() {
    type Put = fn(&mut Store, &mut Derived, [u32; 2]);
    let boards: [(&str, Put); 7] = [
        ("a target of a spell", |g, _, [a, _]| {
            take(&mut g.targets_free);
            g.targets[0] = ObjRef::from_u32(a);
            g.slots[5].targets_at = 1; // A run of one from the first entry (`stack_word`).
        }),
        ("one of two equal Auras on each", |g, d, two| {
            for (aura, o) in [5, 6].into_iter().zip(two) {
                let aura = g.obj(aura).unwrap().to_u32();
                em(g, d, Event::new(K::Attach, 2).with_a(aura).with_b(o));
            }
        }),
        ("a link each, one after the other", |g, _, two| {
            for (i, o) in two.into_iter().enumerate() {
                zone::set_bit(&mut g.links_free, i, false);
                (g.links[i].owner, g.links[i].link) = (o, 0x7F5B);
            }
        }),
        ("links in the order of the slots", |g, _, two| {
            for (i, slot) in [0u16, 1].into_iter().enumerate() {
                let o = g.obj(slot).unwrap().to_u32();
                zone::set_bit(&mut g.links_free, i, false);
                (g.links[i].owner, g.links[i].link) = (g.obj(5).unwrap().to_u32(), 1);
                g.links[i].value = link_tag(o);
            }
            g.slots[usize::from(two[1] as u16)].status |= zone::status::TAPPED;
        }),
        ("counters in rows in the order of the slots", |g, _, [a, b]| {
            for (i, slot) in [0u16, 1].into_iter().enumerate() {
                zone::set_bit(&mut g.counter_free, i, false);
                let cell = if slot == a as u16 { 0x0900_0001 } else { 0x0900_0002 };
                (g.counter_spill[i].cell, g.counter_spill[i].stamp) = (cell, 90 + i as u32);
                (g.counter_spill[i].slot, g.counter_spill[i].next) = (slot, zone::END);
                g.slots[usize::from(slot)].spill = i as u16;
            }
            assert_ne!(a, b);
        }),
        ("attackers in the order of the slots", |g, _, [a, _]| {
            for (i, slot) in [0u16, 1].into_iter().enumerate() {
                g.combatants[i].obj = g.obj(slot).unwrap().to_u32();
                g.combatants[i].flags = combat_role::ATTACKER;
            }
            g.combat[combat_at::N_COMBATANTS] = 2;
            g.slots[usize::from(a as u16)].status |= zone::status::TAPPED;
        }),
        ("a block of each of two equal attackers", |g, _, [a, _]| {
            for (i, slot) in [5u16, 6, 0, 1].into_iter().enumerate() {
                g.combatants[i].obj = g.obj(slot).unwrap().to_u32();
                g.combatants[i].flags = if i < 2 { combat_role::ATTACKER } else { combat_role::BLOCKER };
            }
            g.combat[combat_at::N_COMBATANTS] = 4;
            g.combat[combat_at::N_PAIRS] = 2;
            for (i, attacker) in [a as u16, 1 - a as u16].into_iter().enumerate() {
                (g.block_pairs[i].blocker, g.block_pairs[i].attacker) = (2 + i as u16, attacker);
            }
        }),
    ];
    for (name, put) in boards {
        assert!(two(0, put) == two(1, put), "{name}: a seat can tell which card is which");
    }
}

/// CR 708.6: which of two face-down permanents came first is public. Two cards put face down one after the other,
/// with something else stamped between, keep that order in the copy, whichever slot each has, also when a counter on
/// one of them sets it apart from the other.
#[test]
fn a_seat_copy_keeps_the_order_in_which_face_down_cards_came() {
    let of = |first: u16, counter_on_first: bool| {
        let (mut g, mut d) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
        let hand = pack_dest(zone::hand(usize::from(OWNER)), Pos::Bottom);
        let bf = pack_dest(zone::battlefield(N), Pos::Bottom);
        for slot in 0..3 {
            let ev = Event::zone_move(0, slot, hand, Cause::Create);
            em(&mut g, &mut d, ev.with_b((101 + slot) | u32::from(OWNER) << 24));
        }
        let mut down = [0; 2];
        for (i, slot) in [first, 1 - first].into_iter().enumerate() {
            let o = g.obj(slot).unwrap().to_u32();
            down[i] = em(&mut g, &mut d, Event::zone_move(1, o, bf, Cause::Effect));
            em(&mut g, &mut d, Event::new(K::TurnFaceDown, 1).with_a(down[i]));
            // Something that all see comes in between.
            let between = Event::zone_move(1, 5 + i as u32, bf, Cause::Create);
            em(&mut g, &mut d, between.with_b(500));
        }
        let on = down[usize::from(!counter_on_first)];
        em(&mut g, &mut d, Event::new(K::AddCounters, 2).with_a(on).with_c(1 << 8 | 1));
        copy(&g, 0)
    };
    for counter_on_first in [true, false] {
        let one = of(0, counter_on_first);
        assert!(one == of(1, counter_on_first), "the slots tell nothing");
        let mut back = Box::new(Store::EMPTY);
        back.decode(&one).unwrap();
        let down = |s: &&gx_state::store::d01_store_identity_zones::Slot| {
            s.zone == zone::battlefield(N) && s.status & zone::status::FACE_DOWN != 0
        };
        let mut two = back.slots.iter().filter(down).map(|s| (s.timestamp, s.counters_0 != 0));
        let (a, b) = (two.next().unwrap(), two.next().unwrap());
        let first = if a.0 < b.0 { a } else { b };
        assert_eq!(first.1, counter_on_first, "the older one is the older one in the copy");
    }
}
