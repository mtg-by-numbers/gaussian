//! REVIEW-main F10, F16, F29 in the views: an object that lost all its
//! abilities has no triggered ability (CR 613.1f, 603.2), +1/+1 and -1/-1
//! counters change power and toughness in layer 7c, spill cells included
//! (CR 613.4c, 122.1a), and a delayed record's qualifier names a row of
//! zone-move classes (08 "Delayed triggers").

gx_alloc::install!();

use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter;
use gx_view::trig_index::{self, stub, zq_of_row};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::CREATURE;
const REMOVER: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

/// Card 1 a 2/2; card 3 removes every creature's abilities (layer 6);
/// the trigger stubs are 1/1s.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (p, t) = match card {
            1 => (2, 2),
            3 => (0, 4),
            0xFE00.. => (1, 1),
            _ => return Face::default(),
        };
        Face {
            types: CREATURE,
            power: p,
            toughness: t,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == 3 { &REMOVER } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 3 && i == 0).then_some(Part {
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
fn sc() -> MutexGuard<'static, Scratch> {
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(n4::N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card));
    em(g, d, ev);
    g.obj(slot as u16).unwrap().to_u32()
}

/// F10 (CR 613.1f, 603.2): a death watcher whose abilities a layer-6
/// effect removed has no `trig_index` entry; without the remover it has.
#[test]
fn a_permanent_without_abilities_has_no_trigger_entry() {
    for remover in [false, true] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        create(&mut g, &mut d, 0, stub::DEATH_WATCH);
        if remover {
            create(&mut g, &mut d, 1, 3);
        }
        let armed = gx_alloc::check::arm();
        trig_index::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
        assert_eq!(armed.disarm(), 0);
        let t = trig_index::read(&*d).unwrap();
        let has = t.by_object(0) != u16::MAX;
        assert_eq!(has, !remover, "remover {remover}");
    }
}

/// F16 (CR 613.4c, 122.1a): two +1/+1 counters and one -1/-1 counter make
/// a 2/2 a 3/3; a fourth kind's spill cell is read too.
#[test]
fn counters_change_power_and_toughness_in_layer_7c() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let a = create(&mut g, &mut d, 0, 1);
    let add = |id: u8, n: u32| {
        Event::new(EventKind::AddCounters, 1)
            .with_a(a)
            .with_c(u32::from(id) | n << 8)
    };
    // Three other kinds first, so the +1/+1 counters spill (01).
    for id in [counter::LOYALTY, 40, 41] {
        em(&mut g, &mut d, add(id, 1));
    }
    em(&mut g, &mut d, add(counter::PLUS_ONE, 2));
    em(&mut g, &mut d, add(counter::MINUS_ONE, 1));
    assert_ne!(g.slots[0].spill, u16::MAX);
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &Prog, &mut *sc()).unwrap();
    assert_eq!(armed.disarm(), 0);
    let e = chars::get(&d.view(), 0).unwrap();
    assert_eq!((e.power, e.toughness), (3, 3));
}

/// F29 (08 "Delayed triggers"): qualifier row 0 is every zone-move class
/// and row `c + 1` class `c`, so the classes past bit 7 are reachable.
#[test]
fn a_delayed_qualifier_names_a_row_of_classes() {
    assert_eq!(zq_of_row(0).count_ones() as usize, ZoneClass::COUNT);
    let exile = ZoneClass::ToExile as u8;
    assert!(exile >= 8);
    assert_eq!(zq_of_row(exile + 1), 1 << exile);
    assert_eq!(zq_of_row(ZoneClass::COUNT as u8 + 1), 0);
}
