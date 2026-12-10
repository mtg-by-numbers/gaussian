//! A counter event on a replacement source re-lists `repl_index` only when it
//! changes an entry: a +1/+1 counter (CR 122.1a) changes none, a shield
//! counter (CR 122.1c) and a finality counter (CR 122.1h) each add one. The
//! form counters (debug builds) say whether a refresh rebuilt.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::{Event, EventKind, SEAT_NONE, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{ViewId, pull};
use gx_view::repl_index::{self, ReplDef, class, filter, flags, qual, routine};
use gx_view::sba_cand::counter;

const PREVENT: [ReplDef; 1] = [ReplDef {
    kind: EventKind::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::SELF,
    source: filter::ANY,
}];

/// Card 2 is a 2/2 with a prevention entry; every other card a 2/2.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        if card == 2 { &PREVENT } else { &[] }
    }
}

fn em(g: &mut St, d: &mut Dv, ev: &Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), ev, &[]).expect("emit");
}

fn counters(g: &mut St, d: &mut Dv, slot: usize, kind: u8, remove: bool) {
    let k = if remove {
        EventKind::RemoveCounters
    } else {
        EventKind::AddCounters
    };
    let obj = ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    };
    let ev = Event::new(k, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj.to_u32())
        .with_c(u32::from(kind) | 1 << 8);
    em(g, d, &ev);
}

fn refresh(g: &St, d: &mut Dv, x: &mut Scratch) -> [u32; 3] {
    repl_index::reset_form_counts();
    for v in [
        ViewId::Ce,
        ViewId::Chars,
        ViewId::TrigIndex,
        ViewId::ReplIndex,
    ] {
        pull(g, d, &Prog, x, v).expect("pull");
    }
    repl_index::form_counts()
}

#[test]
fn only_a_rule_counter_relists_a_source() {
    gx_alloc::alone!();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    for s in 0..8u32 {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let card = if s == 5 { 2 } else { 1 };
        let ev = Event::zone_move(0, s, to, Cause::Create).with_b(card | (s % N as u32) << 24);
        em(&mut g, &mut d, &ev);
    }
    refresh(&g, &mut d, &mut x);
    let zm = EventKind::ZoneMove.mask();
    // +1/+1 on the source, and on a creature that is none: no rebuild at all.
    for slot in [5, 2] {
        counters(&mut g, &mut d, slot, counter::PLUS_ONE, false);
        assert_eq!(refresh(&g, &mut d, &mut x), [0; 3], "+1/+1 on slot {slot}");
    }
    // A shield counter on the source adds entries; removing it takes them away.
    counters(&mut g, &mut d, 5, counter::SHIELD, false);
    assert_ne!(refresh(&g, &mut d, &mut x), [0; 3], "shield counter put on");
    assert_ne!(repl_index::read(&*d).expect("built").kinds() & zm, 0);
    // A second +1/+1 counter beside it changes nothing.
    counters(&mut g, &mut d, 5, counter::PLUS_ONE, false);
    assert_eq!(refresh(&g, &mut d, &mut x), [0; 3], "+1/+1 beside a shield");
    counters(&mut g, &mut d, 5, counter::SHIELD, true);
    assert_ne!(
        refresh(&g, &mut d, &mut x),
        [0; 3],
        "shield counter removed"
    );
    assert_eq!(repl_index::read(&*d).expect("built").kinds() & zm, 0);
    // A finality counter on a creature with no definitions lists one entry.
    counters(&mut g, &mut d, 2, counter::FINALITY, false);
    assert_ne!(
        refresh(&g, &mut d, &mut x),
        [0; 3],
        "finality counter put on"
    );
    assert_ne!(repl_index::read(&*d).expect("built").kinds() & zm, 0);
}
