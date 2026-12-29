//! CR 604.3, 611.3a: a card that changes zones moves every counted size and
//! every condition that reads the zone it left or entered. Each condition code
//! and each flag of a count word is put on one board, whether or not anything
//! here names it, and a card is taken through every zone: the kept size must be
//! the size a rebuild gives. So a code or a flag whose zones are missing from
//! `static_cond::zones` or `seed::unread` fails here.

use super::*;
use gx_view::ce::part::static_cond::NOT;
use gx_view::ce::part::{COUNT_HAND, COUNT_YARD};

/// The slot of the source, and the slot of the card that moves.
const SOURCE: u16 = 0;
const CARD: u16 = 2;

/// The card of the source: a 1/1.
const GATED: u16 = 9;

/// One [`GATED`] with "creatures get +2/+2" under condition `cond` and its
/// argument, or "+1/+1 for each" of the count word `count` when it is not 0.
struct Gate {
    cond: u8,
    arg: (u16, u8),
    count: u64,
    /// The counted part sets its source alone (a characteristic-defining part).
    own: bool,
}

impl Program for Gate {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        const S: [Static; 1] = one(1);
        if card == GATED { &S } else { &[] }
    }
    fn part(&self, _routine: u16, i: u8) -> Option<Part> {
        let pump = Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter {
                types_any: CREATURE,
                self_only: self.own,
                ..Filter::default()
            },
        };
        let counted = Part {
            op: Op::ModPtCount,
            arg: self.count,
            p: 1,
            t: 1,
            ..pump
        };
        (i == 0).then_some(if self.count == 0 { pump } else { counted })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == GATED { self.cond } else { static_cond::NONE }
    }
    fn static_cond_arg(&self, _card: u16, _face: u8, _i: u8) -> (u16, u8) {
        self.arg
    }
}

/// The power of the creature beside the source as the kept views have it.
fn kept(w: &mut World, p: &Gate) -> i16 {
    chars::pull(&*w.g, &mut *w.d, p, &mut *w.w).expect("chars");
    chars::get(&w.d.view(), 1).expect("slot").power
}

/// Takes a card of `owner` through every zone of the game beside `p`, and
/// compares the kept size with a rebuilt one at each step. Returns the sizes.
fn through_every_zone(p: &Gate, owner: u8, what: &str) -> Vec<i16> {
    let mut w = World::new();
    w.setup(4);
    w.create(0, u32::from(SOURCE), GATED);
    w.create(0, 1, HOST);
    let (o, seat) = (usize::from(owner), u32::from(owner) << 24);
    let lib = zone::library(o);
    let to = |z| pack_dest(z, Pos::Top);
    w.em(
        Event::zone_move(0, u32::from(CARD), to(lib), Cause::Create)
            .with_b(u32::from(HOST) | seat),
    );
    let mut sizes = vec![kept(&mut w, p)];
    let (hand, stack, yard) = (zone::hand(o), zone::stack(N), zone::graveyard(o));
    let (bf, exile, command) = (zone::battlefield(N), zone::exile(N), zone::command(N));
    // Every pair of neighbours: cast, discarded, milled, returned and so on.
    let route = [
        hand, stack, yard, hand, yard, lib, yard, exile, hand, bf, yard, bf, hand, command, yard,
        stack, exile, lib, hand, lib,
    ];
    let mut at = lib;
    for z in route {
        let c = w.obj(CARD);
        if at == lib && z == hand {
            w.em(Event::draw(0, owner, c));
        } else {
            w.em(Event::zone_move(0, c, to(z), Cause::Effect));
        }
        let size = kept(&mut w, p);
        let mut full = Box::new(Dv::ZERO);
        derive::pull(&*w.g, &mut *full, p, &mut *w.w, ViewId::Chars).expect("full");
        let fresh = chars::get(&full.view(), 1).expect("slot").power;
        assert_eq!(size, fresh, "{what}, seat {owner}: zone {at} to {z}");
        sizes.push(size);
        at = z;
    }
    sizes
}

/// Whether some step changed the size.
fn moved(sizes: &[i16]) -> bool {
    sizes.windows(2).any(|w| w[0] != w[1])
}

/// Every condition code there can be, known or not, plain and negated.
#[test]
fn every_condition_follows_a_card_through_every_zone() {
    let mut follow = Vec::new();
    for cond in static_cond::DYNAMIC..=u8::MAX {
        let id = match cond {
            static_cond::TURN_HISTORY => tally::DRAWS as u16,
            _ => 0,
        };
        for n in [1, 1 | NOT] {
            let p = Gate {
                cond,
                arg: (id, n),
                count: 0,
                own: false,
            };
            let what = format!("condition {cond}, argument {n}");
            if moved(&through_every_zone(&p, 0, &what)) {
                follow.push((cond, n));
            }
            through_every_zone(&p, 1, &what);
        }
    }
    for code in [
        static_cond::YARD_AT_LEAST,
        static_cond::YARD_TYPES_AT_LEAST,
        static_cond::YARD_SUBTYPE_AT_LEAST,
        static_cond::HAND_AT_LEAST,
        static_cond::EXILE_AT_LEAST,
        static_cond::LIBRARY_AT_LEAST,
        static_cond::TURN_HISTORY,
    ] {
        for n in [1, 1 | NOT] {
            assert!(follow.contains(&(code, n)), "condition {code}, {n}: no change");
        }
    }
}

/// Every flag of a count word (bits 18 to 25), alone and in pairs, for each
/// relation, with and without a card type.
#[test]
fn every_count_follows_a_card_through_every_zone() {
    let mut follow = Vec::new();
    for a in 18..26u32 {
        for b in a..26 {
            for low in [0, CREATURE].map(u64::from) {
                for rel in 0..4u64 {
                    let count = low | (rel << 16) | (1 << a) | (1 << b);
                    let p = Gate {
                        cond: static_cond::NONE,
                        arg: (0, 0),
                        count,
                        own: false,
                    };
                    let what = format!("count {count:#x}");
                    if (0..2).any(|o| moved(&through_every_zone(&p, o, &what))) {
                        follow.push(count);
                    }
                }
            }
        }
    }
    let creature = u64::from(CREATURE);
    for count in [COUNT_HAND, COUNT_YARD, creature | COUNT_YARD] {
        assert!(follow.contains(&count), "count {count:#x}: no change");
    }
}

/// CR 402.1, 611.3a: "as long as you have a card in hand" and "as long as you
/// have no cards in hand" change as a card is drawn, cast, drawn and discarded.
#[test]
fn a_hand_gate_follows_a_card_drawn_cast_and_discarded() {
    let (hand, yard) = (zone::hand(0), zone::graveyard(0));
    for (n, with, without) in [(1, 3, 1), (1 | NOT, 1, 3)] {
        let p = Gate {
            cond: static_cond::HAND_AT_LEAST,
            arg: (0, n),
            count: 0,
            own: false,
        };
        let mut w = World::new();
        w.setup(2);
        w.create(0, u32::from(SOURCE), GATED);
        w.create(0, 1, HOST);
        let to = |z| pack_dest(z, Pos::Top);
        let lib = pack_dest(zone::library(0), Pos::Bottom);
        for s in [CARD, CARD + 1] {
            let ev = Event::zone_move(0, u32::from(s), lib, Cause::Create);
            w.em(ev.with_b(u32::from(HOST)));
        }
        assert_eq!(kept(&mut w, &p), without, "{n}: an empty hand");
        for (s, leaves) in [(CARD, zone::stack(N)), (CARD + 1, yard)] {
            let o = w.obj(s);
            w.em(Event::draw(0, 0, o));
            assert_eq!(w.g.slots[usize::from(s)].zone, hand);
            assert_eq!(kept(&mut w, &p), with, "{n}: drawn");
            let o = w.obj(s);
            w.em(Event::zone_move(0, o, to(leaves), Cause::Effect));
            assert_eq!(kept(&mut w, &p), without, "{n}: to zone {leaves}");
        }
    }
}

/// CR 601.2a, 604.3, 611.3a: what a card's move from a hand to the stack can
/// change on the board, as the listing asks it before it tries the move
/// (`hand_stack_writes`): nothing for a board that reads neither zone, power and
/// toughness for a counted hand (of the source alone when its part sets that
/// alone), and every field for a condition on a hand.
#[test]
fn a_hand_reading_part_names_what_a_card_leaving_the_hand_can_change() {
    use gx_state::event::chars_field::{CHARS_PT, FieldMask};
    let gate = |cond, arg, count, own| Gate {
        cond,
        arg,
        count,
        own,
    };
    let none = static_cond::NONE;
    let cases: [(Gate, FieldMask, Vec<u16>, &str); 5] = [
        (gate(none, (0, 0), 0, false), 0, vec![], "no reads"),
        (gate(none, (0, 0), COUNT_YARD, false), 0, vec![], "a graveyard"),
        (gate(none, (0, 0), COUNT_HAND, true), CHARS_PT, vec![SOURCE], "its own hand"),
        (gate(none, (0, 0), COUNT_HAND, false), CHARS_PT, vec![chars::WIDE], "a hand"),
        (
            gate(static_cond::HAND_AT_LEAST, (0, 1), 0, false),
            FieldMask::MAX,
            vec![],
            "a condition",
        ),
    ];
    for (p, want, slots, what) in cases {
        let mut w = World::new();
        w.setup(2);
        w.create(0, u32::from(SOURCE), GATED);
        w.create(0, 1, HOST);
        w.em(Event::zone_move(
            0,
            u32::from(CARD),
            pack_dest(zone::hand(0), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(HOST)));
        kept(&mut w, &p);
        let mut got = Vec::new();
        let mask = chars::hand_stack_writes(&derive::Source::facts(&*w.g), &p, &w.d.view(), 0, &mut |s| got.push(s));
        assert_eq!((mask, got), (want, slots), "{what}");
        // CR 109.5: a size that counts its controller's hand stays when another player's card moves.
        let other = chars::hand_stack_writes(&derive::Source::facts(&*w.g), &p, &w.d.view(), 1, &mut |_| {});
        assert_eq!(other, if want == CHARS_PT { 0 } else { want }, "{what}, of another player");
    }
}
