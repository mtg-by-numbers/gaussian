//! What a counted CDA (`Op::SetPtCount`) costs a `chars` refresh (CR 604.3,
//! 613.4a): its `ce` entry exists for a card in any zone, so R widens to the
//! counted objects (the battlefield segment, whose walked types, controllers
//! and subtypes `pt_count` reads) and to the entry's own source (the counting
//! object), not to every used slot. The second test is the oracle: after the
//! events a counted card cares about, the incremental region equals a rebuild
//! from zero, and the counted size is right in exile and on the battlefield.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{SUBTYPE_CELLS, Subtypes};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    COUNT_HAND, Face, Filter, Op, Part, Program, Static, attach, layer, zone_bit,
};
use gx_view::chars;
use gx_view::derive::{Buffer, Pull, ViewId, pull};

type St = lay::Store;
type Dv = lay::Derived;
const N: usize = lay::N;

const SUB_WOODS: u16 = 101;

const S_CDA_WOODS: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_CDA_HAND: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: zone_bit::ALL,
}];
const S_CONTROL_AURA: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

/// Cards: 1 a 0/0 creature whose size is the number of `SUB_WOODS` lands its
/// controller controls (a counted CDA working in every zone, CR 604.3); 2 a
/// land with `SUB_WOODS`; 3 a 0/0 creature whose size is its controller's
/// hand size; 4 a 1/1 creature; 5 an artifact; 6 an Aura that controls the
/// land it enchants (CR 613.1b).
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == 6 {
            return Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: LAND,
                power: 1,
                toughness: 1,
                ..Face::default()
            };
        }
        Face {
            types: match card {
                1 | 3 | 4 => CREATURE,
                2 => LAND,
                5 => ARTIFACT,
                _ => 0,
            },
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        let mut s = [0u16; SUBTYPE_CELLS];
        if card == 2 {
            s[0] = SUB_WOODS;
        }
        s
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            1 => &S_CDA_WOODS,
            3 => &S_CDA_HAND,
            6 => &S_CONTROL_AURA,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            1 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: u64::from(LAND) | (1 << 16) | (u64::from(SUB_WOODS) << 32),
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            2 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: COUNT_HAND,
                p: 1,
                t: 1,
                from_regs: false,
                cda: true,
                filter: Filter::SELF,
            },
            3 => Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: Part::EFFECT_CONTROLLER,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    attached: true,
                    ..Filter::default()
                },
            },
            // A resolution effect's counted size (CR 611.2, 611.2c).
            4 => Part {
                ext: 0,
                layer: layer::L7A,
                op: Op::SetPtCount,
                arg: u64::from(LAND) | (1 << 16) | (u64::from(SUB_WOODS) << 32),
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            },
            _ => return None,
        })
    }
}

fn create_in(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32, dest: u8) {
    let to = pack_dest(dest, Pos::Bottom);
    let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(card | (owner << 24));
    em_with(g, d, &ev, &[]);
}

fn battlefield() -> u8 {
    zone::battlefield(N)
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, owner: u32) {
    create_in(g, d, slot, card, owner, battlefield());
}

fn em(g: &mut St, d: &mut Dv, ev: &Event) {
    em_with(g, d, ev, &[]);
}

fn em_with(g: &mut St, d: &mut Dv, ev: &Event, payload: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, payload).expect("emit");
}

/// Adds a resolution record (CR 611.2) that locks `members` into set `set`
/// (CR 611.2c) and applies `routine` to them for `ctl`.
fn add_locked_record(
    g: &mut St,
    d: &mut Dv,
    src: u32,
    set: u32,
    routine: u16,
    ctl: u8,
    members: &[u16],
) {
    let mut rec = CeRecord::ZERO;
    rec.src = src;
    rec.scope = ce_scope::SET + set;
    rec.routine = routine;
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS + 2 * (lay::S / 32)];
    assert!(record_to_words(&rec, &mut words));
    for &si in members {
        let w = RECORD_WORDS + 2 * (usize::from(si) / 32);
        words[w + (usize::from(si) % 32) / 16] |= 1 << (si % 16);
    }
    em_with(g, d, &Event::new(EventKind::CeAdd, 0).with_c(set), &words);
}

fn obj(g: &St, slot: usize) -> u32 {
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32()
}

fn game() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    )
}

/// Pulls `ce`, then `chars`, and returns what the `chars` refresh walked: |R|.
fn pull_chars(g: &St, d: &mut Dv, x: &mut Scratch) -> u32 {
    pull(g, d, &Prog, x, ViewId::Ce).expect("ce");
    match pull(g, d, &Prog, x, ViewId::Chars).expect("chars") {
        Pull::Refreshed { entries, .. } => entries,
        Pull::Fresh => 0,
    }
}

/// Every slot's `chars` entry, this buffer's `gen` and `changed` aside (they
/// count its history, 06 "Data"): the region's bytes.
fn chars_same(a: &Dv, b: &Dv) -> bool {
    (0..lay::S).all(|si| {
        let mut x = chars::get(&a.view(), si).unwrap_or(ChEntry::ZERO);
        let mut y = chars::get(&b.view(), si).unwrap_or(ChEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    })
}

/// The incremental `chars` region equals a rebuild from zero.
fn assert_oracle(g: &St, d: &mut Dv, x: &mut Scratch, full: &mut Dv, what: &str) {
    *full = Dv::ZERO;
    pull(g, full, &Prog, x, ViewId::Chars).expect("rebuild");
    assert!(chars_same(d, full), "{what}: incremental chars differs");
}

/// A store with a counted CDA in seat 0's library and 44 more used slots: 39
/// fillers across the libraries, hands and graveyards, and five battlefield
/// permanents (three `SUB_WOODS` lands for seat 0, one for seat 1, an
/// artifact). Slot 0 holds the counted creature; slots 40 to 44 the
/// battlefield.
fn walked_store() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let (mut g, mut d, x) = game();
    // Slot 0 is the counting CDA (CR 604.3: it works in every zone); the card
    // made before it is the top of seat 0's library.
    create_in(&mut g, &mut d, 1, 4, 0, zone::library(0));
    create_in(&mut g, &mut d, 0, 1, 0, zone::library(0));
    for seat in 0..N {
        for k in 0..9u32 {
            let slot = 2 + (seat as u32) * 9 + k;
            let dest = match k % 3 {
                0 => zone::library(seat),
                1 => zone::hand(seat),
                _ => zone::graveyard(seat),
            };
            create_in(&mut g, &mut d, slot, 4, seat as u32, dest);
        }
    }
    create(&mut g, &mut d, 40, 2, 0);
    create(&mut g, &mut d, 41, 2, 0);
    create(&mut g, &mut d, 42, 2, 0);
    create(&mut g, &mut d, 43, 2, 1);
    create(&mut g, &mut d, 44, 5, 0);
    (g, d, x)
}

/// A counted CDA whose source sits in a library walks the battlefield (the
/// counted objects) and its own source, not every used slot, when a field
/// land taps (CR 604.3, 613.4a, 06 "Incremental behaviour"): origin/main
/// widened R to every used slot (45 walked), where the battlefield, the
/// source and the dirty slot are at most 7. A resolution effect's locked
/// members, which may sit in any zone, are walked too while its count may
/// have moved (CR 611.2c).
#[test]
fn counted_cda_in_a_library_widens_r_to_the_battlefield() {
    let (mut g, mut d, mut x) = walked_store();
    let mut full = Box::new(Dv::ZERO);
    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    // Three SUB_WOODS lands under seat 0's control: the counted size.
    assert_eq!(chars::power(&v, 0), Some(3));
    assert_eq!(chars::toughness(&v, 0), Some(3));

    let used = usize::from(g.header.slot_high);
    let bf = g.zone_slots(battlefield()).len();
    assert_eq!(bf, 5);
    let tap = Event::tap(0, obj(&g, 40));
    em(&mut g, &mut d, &tap);
    let walked = pull_chars(&g, &mut d, &mut x);
    // The battlefield segment, the one counted entry's source, the dirty slot
    // (the tapped land is on the battlefield): no other used slot is walked.
    let bound = bf as u32 + 1 + 1;
    assert!(
        walked <= bound,
        "{walked} slots walked of {used} used; the battlefield, the CDA source \
         and the dirty slot are at most {bound}"
    );
    // A tap of a land counts nothing new, and the counted size stands.
    assert_eq!(chars::power(&d.view(), 0), Some(3));
    assert_oracle(&g, &mut d, &mut x, &mut full, "tap");

    // A resolution effect locks a battlefield creature and a card in seat 0's
    // hand, and sizes them by the same count (611.2c). The count is the whole
    // battlefield's, so the hand member is walked wherever it is.
    create(&mut g, &mut d, 45, 4, 0);
    let source = obj(&g, 40);
    add_locked_record(&mut g, &mut d, source, 0, 4, 0, &[45, 3]);
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 45), Some(3), "a locked member");
    assert_eq!(chars::power(&v, 3), Some(3), "a member in hand");
    assert_oracle(&g, &mut d, &mut x, &mut full, "locked record");
    // A land enters: the count rises, so every member follows it.
    create(&mut g, &mut d, 46, 2, 0);
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 3), Some(4), "the hand member follows");
    assert_eq!(chars::power(&v, 45), Some(4), "the field member follows");
    assert_oracle(&g, &mut d, &mut x, &mut full, "count rises");
}

/// The events a counted CDA reads leave the incremental region equal to a
/// rebuild from zero: a tap, a draw (the hand CDA's count), a creature
/// entering, a permanent leaving, and a control change (the "you" of the
/// counted filter), with the counted creature then in exile and on the
/// battlefield (CR 604.3, 613.4a, 06 "Incremental behaviour").
#[test]
fn incremental_counted_cda_equals_a_rebuild() {
    let (mut g, mut d, mut x) = game();
    let mut full = Box::new(Dv::ZERO);
    // Slot 0 is the top of seat 0's library, slot 1 the counted CDA creature,
    // slots 2 to 4 SUB_WOODS lands for seat 0, slot 5 one for seat 1, slot 6
    // an artifact, slots 7 and 8 seat 0's hand, slot 9 its graveyard.
    create_in(&mut g, &mut d, 0, 4, 0, zone::library(0));
    create_in(&mut g, &mut d, 1, 1, 0, zone::library(0));
    create(&mut g, &mut d, 2, 2, 0);
    create(&mut g, &mut d, 3, 2, 0);
    create(&mut g, &mut d, 4, 2, 0);
    create(&mut g, &mut d, 5, 2, 1);
    create(&mut g, &mut d, 6, 5, 0);
    create_in(&mut g, &mut d, 7, 4, 0, zone::hand(0));
    create_in(&mut g, &mut d, 8, 4, 0, zone::hand(0));
    create_in(&mut g, &mut d, 9, 4, 0, zone::graveyard(0));
    // A hand-size CDA on the battlefield (card 3): the draw moves it.
    create(&mut g, &mut d, 10, 3, 0);

    let _arm = gx_alloc::check::arm();
    pull_chars(&g, &mut d, &mut x);
    let v = d.view();
    assert_eq!(chars::power(&v, 1), Some(3), "three SUB_WOODS lands");
    assert_eq!(chars::power(&v, 10), Some(2), "two cards in hand");

    // A land taps.
    let tap = Event::tap(0, obj(&g, 2));
    em(&mut g, &mut d, &tap);
    pull_chars(&g, &mut d, &mut x);
    assert_oracle(&g, &mut d, &mut x, &mut full, "tap");

    // A draw: three cards in hand, so the hand CDA grows.
    let top = obj(&g, 0);
    let draw = Event::draw(0, 0, top);
    em(&mut g, &mut d, &draw);
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(chars::power(&d.view(), 10), Some(3), "after the draw");
    assert_oracle(&g, &mut d, &mut x, &mut full, "draw");

    // A creature enters (not a counted land) and the artifact leaves.
    create(&mut g, &mut d, 11, 4, 1);
    pull_chars(&g, &mut d, &mut x);
    assert_oracle(&g, &mut d, &mut x, &mut full, "creature enters");
    let die = Event::zone_move(
        0,
        obj(&g, 6),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    em(&mut g, &mut d, &die);
    pull_chars(&g, &mut d, &mut x);
    assert_oracle(&g, &mut d, &mut x, &mut full, "artifact leaves");

    // A control Aura under seat 1 (CR 613.1b) takes one of the counted lands:
    // seat 0's count drops to two.
    create(&mut g, &mut d, 12, 6, 1);
    let link = Event::new(EventKind::Attach, 0)
        .with_a(obj(&g, 12))
        .with_b(obj(&g, 4));
    em(&mut g, &mut d, &link);
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(
        chars::power(&d.view(), 1),
        Some(2),
        "after the control change"
    );
    assert_oracle(&g, &mut d, &mut x, &mut full, "control change");

    // The counted creature in exile still counts (CR 604.3).
    let to_exile = Event::zone_move(
        0,
        obj(&g, 1),
        pack_dest(zone::exile(N), Pos::Top),
        Cause::Effect,
    );
    em(&mut g, &mut d, &to_exile);
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(g.slots[1].zone, zone::exile(N));
    assert_eq!(chars::power(&d.view(), 1), Some(2), "in exile");
    assert_oracle(&g, &mut d, &mut x, &mut full, "in exile");

    // And on the battlefield.
    let to_field = Event::zone_move(
        0,
        obj(&g, 1),
        pack_dest(battlefield(), Pos::Bottom),
        Cause::Effect,
    );
    em(&mut g, &mut d, &to_field);
    pull_chars(&g, &mut d, &mut x);
    assert_eq!(g.slots[1].zone, battlefield());
    assert_eq!(chars::power(&d.view(), 1), Some(2), "on the battlefield");
    assert_eq!(chars::toughness(&d.view(), 1), Some(2));
    assert_oracle(&g, &mut d, &mut x, &mut full, "on the battlefield");
}
