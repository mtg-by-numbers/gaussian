//! The rules-layer spare bit that says an object does not untap (CR 502.3):
//! a `ChEntry` walked with `Op::Rule(1 << 4)` carries the signature's spare
//! bit and `diff` reports the chars field the spare byte moves.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::chars_field as cf;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{d06_layers::ChEntry, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::chars::{self, ch_flag, sig};
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

/// Card 1 is a plain 2/2; card 2 is a 2/2 whose own static says it does not
/// untap (the rules part's bit 4 is the signature's spare byte); card 3's
/// sets the two block requirements of an effect (CR 509.1c).
struct Book;

const STUCK: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

const SIEGE: [Static; 1] = [Static {
    routine: 4,
    parts: 1,
    zones: 0,
}];

const TOUGH: [Static; 1] = [Static {
    routine: 5,
    parts: 1,
    zones: 0,
}];

const TAUNTS: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &STUCK,
            3 => &TAUNTS,
            4 => &SIEGE,
            5 => &TOUGH,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let bits = match (routine, i) {
            (2, 0) => ch_flag::spare::CANT_UNTAP,
            (3, 0) => ch_flag::spare::BLOCK_REQS,
            (4, 0) => ch_flag::spare::IGNORE_DEFENDER,
            (5, 0) => ch_flag::spare::TOUGHNESS_DAMAGE,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: u64::from(bits) << ch_flag::RULE_SPARE_SHIFT,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
}

fn em(g: &mut St, d: &mut Dv, ev: &Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).expect("the event applies");
}

/// Card `card` under seat `seat`, on the battlefield; its slot.
fn create(g: &mut St, d: &mut Dv, card: u16, seat: u8) -> u16 {
    let slot = g.alloc_slot().expect("a free slot");
    let ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em(g, d, &ev);
    slot
}

fn signature(e: &ChEntry) -> u128 {
    u128::from_le_bytes(e.signature)
}

/// CR 502.3: the walk reads the part's spare bit as the signature's bit 56,
/// and the change is reported in the chars fields (bit 9, `CHARS_RULES`).
#[test]
fn the_walk_sets_the_spare_bit_and_diff_reports_it() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let plain = create(&mut g, &mut d, 1, 0);
    let stuck = create(&mut g, &mut d, 2, 0);
    let taunt = create(&mut g, &mut d, 3, 0);
    chars::pull(&*g, &mut *d, &Book, &mut *w).expect("chars builds");
    let v = d.view();
    let e = |slot: u16| chars::get(&v, usize::from(slot)).expect("an entry");
    let bit = 1u128 << sig::SPARE_CANT_UNTAP;
    assert_eq!(signature(&e(plain)) & bit, 0, "no spare bit");
    assert_ne!(signature(&e(stuck)) & bit, 0, "the spare bit is set");
    assert!(!chars::cant_untap(&v, usize::from(plain)));
    assert!(chars::cant_untap(&v, usize::from(stuck)));
    assert!(!chars::cant_untap(&v, usize::from(taunt)));
    assert_eq!(
        [plain, stuck, taunt].map(|s| chars::block_reqs(&e(s))),
        [0, 0, ch_flag::spare::BLOCK_REQS]
    );
    assert_ne!(e(taunt).changed & cf::CHARS_RULES, 0);
    assert_eq!(
        e(plain).changed & cf::CHARS_RULES,
        0,
        "no rules field moved"
    );
    assert_ne!(
        e(stuck).changed & cf::CHARS_RULES,
        0,
        "the rules field moved"
    );
}

/// CR 702.3b, 510.1c: the spare byte's fourth and fifth bits (the part's
/// argument is wider than a byte) read back through their own readers, and
/// neither is the other's, nor "does not untap".
#[test]
fn the_defender_and_toughness_bits_read_back_alone() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let plain = create(&mut g, &mut d, 1, 0);
    let siege = create(&mut g, &mut d, 4, 0);
    let tough = create(&mut g, &mut d, 5, 0);
    chars::pull(&*g, &mut *d, &Book, &mut *w).expect("chars builds");
    let v = d.view();
    let at = |slot: u16| usize::from(slot);
    assert!(!chars::ignore_defender(&v, at(plain)));
    assert!(!chars::toughness_damage(&v, at(plain)));
    assert!(chars::ignore_defender(&v, at(siege)));
    assert!(!chars::toughness_damage(&v, at(siege)));
    assert!(!chars::ignore_defender(&v, at(tough)));
    assert!(chars::toughness_damage(&v, at(tough)));
    assert!(!chars::cant_untap(&v, at(siege)) && !chars::cant_untap(&v, at(tough)));
}

/// CR 510.1c: the fact the seat view hands a bot (`view_fields`) is the one
/// the engine reads (`toughness_damage`), slot for slot, and the shared
/// damage function turns it into the same number: a 0/5 under the rule deals 5.
#[test]
fn the_bots_damage_fact_is_the_engines() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let slots = [1u16, 4, 5].map(|id| create(&mut g, &mut d, id, 0));
    chars::pull(&*g, &mut *d, &Book, &mut *w).expect("chars builds");
    let v = d.view();
    for s in slots {
        let at = usize::from(s);
        let f = chars::view_fields(&v, at).expect("fields");
        assert_eq!(f.by_toughness, chars::toughness_damage(&v, at));
        let n = chars::combat_damage(i32::from(f.power), i32::from(f.toughness), f.by_toughness);
        let want = if f.by_toughness { f.toughness } else { f.power };
        assert_eq!(n, want.max(0) as u32);
    }
    assert_eq!(chars::combat_damage(0, 5, true), 5);
    assert_eq!(chars::combat_damage(0, 5, false), 0);
    assert_eq!(chars::combat_damage(-1, -2, true), 0);
}
