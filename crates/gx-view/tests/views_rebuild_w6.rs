//! Two cases where the incrementally pulled views differed from a rebuild
//! (AUDIT-w6 W6-1, W6-2; 03 "Undo marks", 06 "The walk over R",
//! "Incremental behaviour" and "Approximations"; D4, D6; CR 613.1b, 613.7e,
//! 613.8a, 701.3, 734.1).
//!
//! W6-1: a host with two Equipment; the one that is not its chain's head is
//! unattached (or moved to another creature) under an undo mark, the views
//! are pulled, the mark is rolled back. The forward edit set the host dirty;
//! the rollback writes no byte of the host, so it must set it dirty from the
//! restored link (`hosts_moved`), or the host keeps the characteristics it
//! had without the Equipment.
//!
//! W6-2: documents the current timestamp-order approximation of CR 613.8a
//! (06 "Approximations"): a control Aura of seat 1 on a creature of seat 0,
//! and a later control record on the Aura that gives it to seat 2. Under
//! CR 613.8a, the Aura's control effect depends on the later effect that
//! changes its controller, so seat 2 should control the creature once
//! layer-2 dependency ordering is built. While layer 2 walks in timestamp
//! order (CR 613.7), the Aura's effect applies first with its controller as
//! the layers stand then (seat 1); a change that re-walks the creature alone
//! must read the Aura's controller the same way, not from its committed
//! entry (seat 2).

gx_alloc::install!();

use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{self, Buffer, ViewId};

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};

/// Cards: 1 a bear; 6 an Equipment (+1/+0 to the equipped creature); 14 a
/// control Aura (613.1b). Routine 101 is a control record on its source.
struct Prog;

const EQUIP: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const CTL_AURA: [Static; 1] = [Static {
    routine: 14,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, filter: Filter) -> Part {
    Part {
        layer,
        op,
        arg: 0,
        p,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            6 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            6 => &EQUIP,
            14 => &CTL_AURA,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (11, 0) => part(layer::L7C, Op::ModPt, 1, Filter::ATTACHED),
            (14, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::ATTACHED)
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, &Prog, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) -> Event {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em::<NoJournal>(g, d, ev, &[]);
    ev
}

/// Slot `si`'s chars entry in `d`, `gen` and `changed` aside.
fn entry(d: &Dv, si: usize) -> gx_state::store::d06_layers::ChEntry {
    let mut e = gx_view::chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// Every slot's chars entry equal to a rebuild's, and the other views.
fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = gx_state::store::d06_layers::ChEntry::ZERO;
        let (mut x, mut y) = (
            gx_view::chars::get(&d.view(), s).unwrap_or(z),
            gx_view::chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

/// W6-1, for each Equipment and each edit: unattached, or moved to the
/// other creature. The host keeps +2/+0 after the rollback, as a rebuild says.
#[test]
fn rollback_of_an_attachment_edit_sets_the_host_dirty() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    for which in 0..2 {
        for moved in [false, true] {
            (*g, *d) = (St::EMPTY, Dv::ZERO);
            let host = create(&mut g, &mut d, 0, 1, 0);
            let other = create(&mut g, &mut d, 1, 1, 0);
            let eq = [
                create(&mut g, &mut d, 2, 6, 0),
                create(&mut g, &mut d, 3, 6, 0),
            ];
            for e in eq {
                attach_to(&mut g, &mut d, e, host);
            }
            let armed = gx_alloc::check::arm();
            pull_all(&g, &mut d, &mut w);
            let before = entry(&d, 0).power;
            let h = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
            let ev = if moved {
                Event::new(K::Attach, 0).with_a(eq[which]).with_b(other)
            } else {
                Event::new(K::Unattach, 0).with_a(eq[which])
            };
            em::<Undo>(&mut g, &mut d, ev, &[]);
            pull_all(&g, &mut d, &mut w);
            assert_eq!(entry(&d, 0).power, before - 1, "the edit takes the bonus");
            rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("rollback");
            pull_all(&g, &mut d, &mut w);
            *full = Dv::ZERO;
            pull_all(&g, &mut full, &mut w);
            assert_eq!(armed.disarm(), 0);
            assert_eq!(before, 3, "a 1/1 with two +1/+0 Equipment");
            assert_eq!(
                entry(&d, 0).power,
                before,
                "Equipment {which}, moved {moved}"
            );
            assert!(
                same(&d, &full),
                "Equipment {which}, moved {moved}: a rebuild differs"
            );
        }
    }
}

/// W6-2: documents the timestamp-order approximation of CR 613.8a (06
/// "Approximations"). Under CR 613.8a seat 2 would control the creature;
/// until layer-2 dependency ordering is built, the creature re-walked alone
/// (a counter on it) must stay controlled by the seat the full walk gives it:
/// the Aura's controller as layer 2 stood when the Aura's effect applied
/// (seat 1), not its final one (seat 2).
#[test]
fn a_control_aura_reads_its_controller_as_the_layers_stand_in_both_walks() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let creature = create(&mut g, &mut d, 0, 1, 0);
    let aura = create(&mut g, &mut d, 1, 14, 1);
    attach_to(&mut g, &mut d, aura, creature);
    // A later control record on the Aura itself, controlled by seat 2.
    let mut rec = CeRecord {
        src: aura,
        scope: aura,
        routine: 101,
        ..CeRecord::ZERO
    };
    rec.set_controller(2);
    let mut p = [0u16; 192];
    assert!(record_to_words(&rec, &mut p));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::CeAdd, 0).with_c(0),
        &p[..RECORD_WORDS],
    );
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        entry(&d, 1).controller(),
        2,
        "the record gives the Aura to seat 2"
    );
    assert_eq!(
        entry(&d, 0).controller(),
        1,
        "the Aura's effect applied first"
    );
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(creature)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &mut w);
    *full = Dv::ZERO;
    pull_all(&g, &mut full, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(entry(&full, 0).controller(), 1, "the full walk");
    assert_eq!(entry(&d, 0).controller(), 1, "the walk over R");
    assert!(same(&d, &full), "a rebuild differs");
}
