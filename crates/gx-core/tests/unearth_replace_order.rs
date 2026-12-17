//! Unearth participates in `repl_index` and CR 616.1 replacement ordering
//! (CR 702.84a, 616.1e, 614.5, 614.17c, 903.9b, 114.4). Every engine call runs
//! armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::replace::{self, Chosen, Phase1, Rows, result};
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest, unpack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, PullCx};
use gx_view::repl_index::{self, NIL, ReplDef, class, filter, flags, qual, routine};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const BRUTE: u16 = 1;
const DIE_REPL: u16 = 2;
const CANT_DIE: u16 = 3;
const REMOVER: u16 = 4;
const EMBLEM: u16 = 5;

const DIE_GAIN_LIFE: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::Die as u16,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: 0,
    routine: routine::code(routine::GAIN_INSTEAD, 2),
    affected: filter::ANY,
    source: filter::ANY,
}];

const DIE_CANT: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::Die as u16,
    qualifier: qual::ANY,
    class: class::CANT,
    flags: 0,
    routine: routine::code(routine::DROP, 0),
    affected: filter::ANY,
    source: filter::ANY,
}];

const EMBLEM_PREVENT: [ReplDef; 1] = [ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::YOU,
    source: filter::ANY,
}];

const REMOVER_STATIC: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == EMBLEM {
            return Face {
                types: 0,
                name: u32::from(card),
                ..Face::default()
            };
        }
        Face {
            types: CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == REMOVER {
            &REMOVER_STATIC
        } else {
            &[]
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == 10 && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ALL_CREATURES,
        })
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        match card {
            DIE_REPL => &DIE_GAIN_LIFE,
            CANT_DIE => &DIE_CANT,
            EMBLEM => &EMBLEM_PREVENT,
            _ => &[],
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            next_slot: 0,
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    fn create_in(&mut self, seat: u8, dest_zone: u8, card: u16) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let to = pack_dest(dest_zone, Pos::Bottom);
        let b = u32::from(card) | u32::from(seat) << 24;
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(b));
        self.g.obj(slot as u16).expect("live")
    }

    fn mark_unearthed(&mut self, obj: ObjRef) {
        let ev = Event::new(K::Designate, 0)
            .with_a(obj.to_u32())
            .with_seat(gx_state::event::SEAT_NONE)
            .with_c(u32::from(gx_state::facts::id::UNEARTHED));
        self.em(ev);
    }

    fn designate_commander(&mut self, obj: ObjRef) {
        let ev = Event::new(K::Designate, 0)
            .with_a(obj.to_u32())
            .with_c(u32::from(designation::COMMANDER) | (1 << 8));
        self.em(ev);
    }

    fn run_phase1(&mut self, ev: Event, chosen: Option<Chosen>) -> (Phase1, Vec<Event>, u8) {
        let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
        let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
        let mut rows = Rows {
            ev: &mut repl_ev,
            applied: &mut repl_app,
            n: 0,
            result: 0,
        };
        rows.push(ev).expect("push");
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        let out = replace::phase1(&mut *self.g, &mut *self.d, &mut pcx, &mut rows, 0, chosen)
            .expect("phase1");
        (out, rows.rows().to_vec(), rows.result)
    }
}

#[test]
fn unearth_with_other_replacement_poses_cr616_choice() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);

    let brute = w.create_in(0, bf, BRUTE);
    let repl = w.create_in(0, bf, DIE_REPL);
    w.mark_unearthed(brute);

    let die = Event::zone_move(0, brute.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy);

    let guard = gx_alloc::check::arm();
    let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
    let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
    let mut rows = Rows {
        ev: &mut repl_ev,
        applied: &mut repl_app,
        n: 0,
        result: 0,
    };
    rows.push(die).unwrap();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    let out = replace::phase1(&mut *w.g, &mut *w.d, &mut pcx, &mut rows, 0, None).unwrap();
    let (cand, decider) = match out {
        Phase1::Choose {
            cursor: 0,
            cand,
            decider,
            ..
        } => (cand, decider),
        other => panic!("expected Phase1::Choose for unearth + class::OTHER, got {other:?}"),
    };
    assert_eq!(decider, 0);
    assert_eq!(
        repl_index::count(&cand),
        2,
        "both unearth and competing class::OTHER replacement must be candidates"
    );

    let idx = repl_index::read(&*w.d).unwrap();
    let mut die_entry = None;
    let mut unearth_entry = None;
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        if e.source == repl.to_u32() {
            die_entry = Some(i as u16);
        } else if e.source == brute.to_u32()
            && e.flags() & flags::RULES != 0
            && routine::form(e.routine) == routine::REDIRECT
        {
            unearth_entry = Some(i as u16);
        }
    }
    let die_entry = die_entry.expect("competing replacement entry");
    let unearth_entry = unearth_entry.expect("unearth replacement entry");

    // Choosing the competing GAIN_INSTEAD replacement replaces dying with GainLife.
    let res_other = replace::phase1(
        &mut *w.g,
        &mut *w.d,
        &mut pcx,
        &mut rows,
        0,
        Some(Chosen {
            entry: die_entry,
            amount: 0,
        }),
    )
    .unwrap();
    assert_eq!(res_other, Phase1::Done);
    assert_eq!(rows.n, 1);
    assert_eq!(rows.rows()[0].event_kind(), Some(K::GainLife));

    // Choosing unearth instead redirects the move to exile.
    rows.n = 0;
    rows.result = 0;
    rows.push(die).unwrap();
    let res_unearth = replace::phase1(
        &mut *w.g,
        &mut *w.d,
        &mut pcx,
        &mut rows,
        0,
        Some(Chosen {
            entry: unearth_entry,
            amount: 0,
        }),
    )
    .unwrap();
    assert_eq!(res_unearth, Phase1::Done);
    assert_eq!(rows.n, 1);
    assert_eq!(unpack_dest(rows.rows()[0].c()).0, ex);
    drop(guard);
}

#[test]
fn unearth_with_commander_903_9b_poses_cr616_choice() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);
    let ex = zone::exile(4);

    let cmdr = w.create_in(0, bf, BRUTE);
    w.designate_commander(cmdr);
    w.mark_unearthed(cmdr);

    let bounce = Event::zone_move(0, cmdr.to_u32(), pack_dest(hand0, Pos::Top), Cause::Effect);
    let (out, _, _) = w.run_phase1(bounce, None);
    let cand = match out {
        Phase1::Choose {
            cursor: 0,
            cand,
            decider: 0,
            ..
        } => cand,
        other => panic!("expected Phase1::Choose for unearth + commander 903.9b, got {other:?}"),
    };
    assert_eq!(
        repl_index::count(&cand),
        2,
        "both commander 903.9b and unearth must be candidates"
    );

    let idx = repl_index::read(&*w.d).unwrap();
    let mut cmdr_entry = None;
    let mut unearth_entry = None;
    let mut m = cand;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        let e = idx.entry(i);
        if repl_index::commander::owner_decides(&e) {
            cmdr_entry = Some(i as u16);
        } else if e.source == cmdr.to_u32() && e.flags() & flags::RULES != 0 {
            unearth_entry = Some(i as u16);
        }
    }
    let cmdr_entry = cmdr_entry.expect("commander 903.9b entry");
    let unearth_entry = unearth_entry.expect("unearth entry");

    // Choosing unearth first sends the commander to exile; 903.9b no longer applies.
    let (out_u, rows_u, _) = w.run_phase1(
        bounce,
        Some(Chosen {
            entry: unearth_entry,
            amount: 0,
        }),
    );
    assert_eq!(out_u, Phase1::Done);
    assert_eq!(unpack_dest(rows_u[0].c()).0, ex);

    // Choosing 903.9b first redirects to command (LeaveOther); unearth still
    // applies as the lone mandatory replacement and redirects to exile.
    let (out_c, rows_c, _) = w.run_phase1(
        bounce,
        Some(Chosen {
            entry: cmdr_entry,
            amount: 0,
        }),
    );
    assert_eq!(out_c, Phase1::Done);
    assert_eq!(unpack_dest(rows_c[0].c()).0, ex);
}

#[test]
fn unearth_does_not_preempt_earlier_cr616_class() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);

    let brute = w.create_in(0, bf, BRUTE);
    let _cant = w.create_in(0, bf, CANT_DIE);
    w.mark_unearthed(brute);

    let die = Event::zone_move(0, brute.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy);
    let (out, rows, res) = w.run_phase1(die, None);
    assert_eq!(out, Phase1::Done);
    assert!(
        rows.is_empty() && res & result::SKIPPED != 0,
        "class::CANT must preempt class::OTHER unearth (rows={rows:?}, res={res})"
    );
}

#[test]
fn unearth_with_remove_all_still_exiles_and_numbering_ok() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let gy0 = zone::graveyard(0);
    let ex = zone::exile(4);

    let brute = w.create_in(0, bf, BRUTE);
    let _rem = w.create_in(0, bf, REMOVER);
    w.mark_unearthed(brute);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.x).unwrap();
    let si = usize::from(brute.slot);
    assert_ne!(
        idx.by_object(si),
        NIL,
        "unearthed permanent still has its unearth repl_index entry under RemoveAll"
    );
    let ch = w.d.view();
    assert_ne!(
        chars::get(&ch, si).unwrap().flags & ch_flag::LOST_ALL,
        0,
        "RemoveAll stripped abilities in layer 6"
    );
    assert!(
        replace::numbering_ok(&*w.g, &*w.d, &Prog),
        "numbering_ok must accept live unearth entry"
    );
    assert!(
        repl_index::numbering_in_order(&*w.g, &*w.d, &Prog),
        "numbering_in_order must accept live unearth entry"
    );

    let die = Event::zone_move(0, brute.to_u32(), pack_dest(gy0, Pos::Top), Cause::Destroy);
    let mut repl_ev = [Event::ZERO; replace::MAX_ROWS];
    let mut repl_app = [repl_index::EMPTY; replace::MAX_ROWS];
    let mut rows = Rows {
        ev: &mut repl_ev,
        applied: &mut repl_app,
        n: 0,
        result: 0,
    };
    rows.push(die).unwrap();
    let mut pcx = PullCx::new(&Prog, &mut *w.x);
    let out = replace::phase1(&mut *w.g, &mut *w.d, &mut pcx, &mut rows, 0, None).unwrap();
    assert_eq!(out, Phase1::Done);
    assert_eq!(rows.n, 1);
    assert_eq!(unpack_dest(rows.rows()[0].c()).0, ex);
    drop(guard);
}

#[test]
fn command_zone_emblem_passes_numbering_ok() {
    let mut w = World::new();
    let cmd = zone::command(4);
    let emb = w.create_in(0, cmd, EMBLEM);
    let si = usize::from(emb.slot);
    assert_eq!(w.g.slots[si].zone, cmd);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.x).unwrap();
    assert_ne!(
        idx.by_object(si),
        NIL,
        "command-zone emblem must be indexed in repl_index"
    );
    assert!(
        replace::numbering_ok(&*w.g, &*w.d, &Prog),
        "numbering_ok must include command-zone emblem"
    );
    drop(guard);
}
