//! Unit tests for incremental 3-form `trig_index` rebuild (`full`, `slots`,
//! `delayed`) and 100% byte parity with a full rebuild from `Derived::ZERO`
//! across zone moves, delayed triggers, `LOST_ALL`, rollbacks, and reused
//! `gx-state::fork` buffers.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::emit::{NO_LKI, TRIG_RECORD_WORDS, bytes_to_words, delayed_to_bytes};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::fork::n4 as fk4;
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::trig_index;

/// Cards:
/// - 1: plain 2/2 creature
/// - 5: ability remover (creatures lose all abilities, layer 6)
/// - `trig_index::stub::DEATH_WATCH` / `ENTER_WATCH` / `NO_CREATURES`
struct Prog;

const REMOVER: [Static; 1] = [Static {
    routine: 5,
    parts: 1,
    zones: 0,
}];

const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

impl Program for Prog {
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
        if card == 5 { &REMOVER } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == 5 && i == 0 {
            Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CREATURES,
            })
        } else {
            None
        }
    }
}

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> u32 {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
        .expect("emit")
        .to_u32()
}

fn create(g: &mut St, d: &mut Dv, id: u32, card: u32, seat: u8, z: u8) -> u32 {
    let ev = Event::zone_move(0, id, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[])
}

fn add_delayed(g: &mut St, d: &mut Dv, src: u32, kind: K, routine: u16) {
    let rec = Delayed {
        source: src,
        routine,
        subject_filter: 0,
        kind: kind as u8,
        qualifier: 0,
        expires: 0,
        flags: 0,
        named_lki: NO_LKI,
        ..Delayed::ZERO
    };
    let mut words = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut words));
    em::<NoJournal>(g, d, Event::new(K::DelayedAdd, 0), &words);
}

fn assert_trig_parity(g: &St, d: &mut Dv, w: &mut Scratch, what: &str) {
    trig_index::pull(g, d, &Prog, w).expect("incremental trig_index pull");
    let mut full = Box::new(Dv::ZERO);
    trig_index::pull(g, &mut *full, &Prog, w).expect("full trig_index pull");
    assert_eq!(
        d.trig_index, full.trig_index,
        "trig_index byte mismatch at `{what}`"
    );
}

#[test]
fn trig_index_three_forms_parity_and_fork_safety() {
    gx_alloc::alone!();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);

    for k in 0..12u32 {
        create(&mut g, &mut d, k, 1, 0, zone::library(0));
    }
    let dw = create(
        &mut g,
        &mut d,
        20,
        u32::from(trig_index::stub::DEATH_WATCH),
        0,
        bf,
    );
    let ew = create(
        &mut g,
        &mut d,
        21,
        u32::from(trig_index::stub::ENTER_WATCH),
        0,
        bf,
    );
    let plain = create(&mut g, &mut d, 22, 1, 0, bf);

    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();

    // 1) Initial build: FULL form.
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(trig_index::form_counts(), [1, 0, 0], "initial build is full");
    assert_trig_parity(&g, &mut d, &mut w, "initial");

    // 2) Moving a non-trigger permanent is QUIET (0 rebuilds).
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(
            0,
            plain,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        ),
        &[],
    );
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(trig_index::form_counts(), [0, 0, 0], "plain move is quiet");
    assert_trig_parity(&g, &mut d, &mut w, "after plain move");

    // 3) Adding a delayed trigger uses DELAYED-ONLY form.
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    add_delayed(&mut g, &mut d, dw, K::StepBegin, 7);
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        trig_index::form_counts(),
        [0, 0, 1],
        "delayed add uses delayed-only form"
    );
    assert_trig_parity(&g, &mut d, &mut w, "after delayed add");

    // 4) Adding a second delayed trigger + expiring the first uses DELAYED-ONLY.
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    add_delayed(&mut g, &mut d, ew, K::ZoneMove, 9);
    em::<NoJournal>(&mut g, &mut d, Event::new(K::DelayedEnd, 0).with_c(0), &[]);
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        trig_index::form_counts(),
        [0, 0, 1],
        "delayed churn uses delayed-only form"
    );
    assert_trig_parity(&g, &mut d, &mut w, "after delayed churn");

    // 5) Moving a trigger source off the battlefield uses SLOTS form.
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(
            0,
            dw,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        ),
        &[],
    );
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        trig_index::form_counts(),
        [0, 1, 0],
        "trigger source move uses slots form"
    );
    assert_trig_parity(&g, &mut d, &mut w, "after trigger source left");

    // 6) Layer-6 LOST_ALL strips remaining trigger source via SLOTS form.
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    let remover = create(&mut g, &mut d, 23, 5, 0, bf);
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        trig_index::form_counts(),
        [0, 1, 0],
        "LOST_ALL change uses slots form"
    );
    assert_trig_parity(&g, &mut d, &mut w, "after LOST_ALL added");

    // Remove LOST_ALL: trigger source returns via SLOTS form.
    #[cfg(debug_assertions)]
    trig_index::reset_form_counts();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(
            0,
            remover,
            pack_dest(zone::exile(N), Pos::Bottom),
            Cause::Exile,
        ),
        &[],
    );
    trig_index::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        trig_index::form_counts(),
        [0, 1, 0],
        "LOST_ALL removal uses slots form"
    );
    assert_trig_parity(&g, &mut d, &mut w, "after LOST_ALL removed");

    // 7) Fork into a REUSED Derived buffer that held a completely different
    //    trig_index, then mutate and incrementally refresh: must stay bit-exact.
    let mut g_reused = Box::new(St::EMPTY);
    let mut d_reused = Box::new(Dv::ZERO);
    create(
        &mut g_reused,
        &mut d_reused,
        50,
        u32::from(trig_index::stub::NO_CREATURES),
        1,
        bf,
    );
    trig_index::pull(&*g_reused, &mut *d_reused, &Prog, &mut *w).unwrap();

    fk4::fork(&g, &d, &mut g_reused, &mut d_reused);
    assert_eq!(
        d_reused.trig_index, d.trig_index,
        "fork preserves trig_index byte-for-byte"
    );
    let h = open_mark::<Undo, (), St>(&mut g_reused, &()).unwrap();
    em::<Undo>(
        &mut g_reused,
        &mut d_reused,
        Event::zone_move(0, ew, pack_dest(zone::hand(0), Pos::Top), Cause::Effect),
        &[],
    );
    assert_trig_parity(&g_reused, &mut d_reused, &mut w, "reused fork after move");
    rollback::<Undo, (), St>(&mut g_reused, &mut d_reused, &mut (), h, &mut [], &[]).unwrap();
    assert_trig_parity(&g_reused, &mut d_reused, &mut w, "reused fork after rollback");
}
