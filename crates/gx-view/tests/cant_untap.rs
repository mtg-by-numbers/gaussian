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
/// untap (spare bit 0); card 3 is a 2/2 whose own static says all creatures
/// able to block it do so (spare bit 1).
struct Book;

const STUCK: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const LURED: [Static; 1] = [Static {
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
            3 => &LURED,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let bit = match (routine, i) {
            (2, 0) => ch_flag::spare::CANT_UNTAP,
            (3, 0) => ch_flag::spare::MUST_BE_BLOCKED_BY_ALL,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: u64::from(bit) << ch_flag::RULE_SPARE_SHIFT,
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
    let lured = create(&mut g, &mut d, 3, 0);
    chars::pull(&*g, &mut *d, &Book, &mut *w).expect("chars builds");
    let v = d.view();
    let e = |slot: u16| chars::get(&v, usize::from(slot)).expect("an entry");
    let untap_bit = 1u128 << sig::SPARE_CANT_UNTAP;
    let lure_bit = 1u128 << sig::SPARE_LURE;
    assert_eq!(signature(&e(plain)) & (untap_bit | lure_bit), 0);
    assert_ne!(signature(&e(stuck)) & untap_bit, 0);
    assert_eq!(signature(&e(stuck)) & lure_bit, 0);
    assert_ne!(signature(&e(lured)) & lure_bit, 0);
    assert_eq!(signature(&e(lured)) & untap_bit, 0);
    assert!(!chars::cant_untap(&v, usize::from(plain)));
    assert!(chars::cant_untap(&v, usize::from(stuck)));
    assert!(!chars::cant_untap(&v, usize::from(lured)));
    assert!(!chars::must_be_blocked_by_all(&v, usize::from(plain)));
    assert!(!chars::must_be_blocked_by_all(&v, usize::from(stuck)));
    assert!(chars::rules::must_be_blocked_by_all(&v, usize::from(lured)));
    assert_eq!(e(plain).changed & cf::CHARS_RULES, 0);
    assert_ne!(e(stuck).changed & cf::CHARS_RULES, 0);
    assert_ne!(e(lured).changed & cf::CHARS_RULES, 0);
}
