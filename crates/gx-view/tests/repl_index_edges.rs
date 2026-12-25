//! Edge cases for `repl_index` and `chars::ability_face`:
//! - Layer-1a `Op::Copy`, `layout::PROTOTYPE` face 1, and `copy_val::PROFILE` (#1399 item 23)
//! - `repl_index::may_hear` under `RemoveAll` / `Op::Copy` / `CeRecord` changes (#1399 item 24)
//! - Command-zone emblems (CR 114.4) (#1399 item 25)
//!
//! Every pull and query runs armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::emit::{
    CREATE_TOKEN, RECORD_WORDS, ce_flag, dur, record_to_words, shield_flag,
};
use gx_state::event::{Event, EventKind as K, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, copy_val, layer, layout};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};
use gx_view::repl_index::{self, NIL, ReplDef, class, filter, flags, qual, routine, stub};

const VANILLA: u16 = 1;
const WARDEN: u16 = 2;
const PROTO: u16 = 3;
const REMOVER: u16 = 4;
const CLONER: u16 = 5;
const EMBLEM: u16 = 6;

const R_COPY: u16 = 101;
const R_REMOVE_ALL: u16 = 102;
const R_STATIC_COPY: u16 = 103;
const R_BODY_PREVENT: u16 = 7;

const PREVENT: [ReplDef; 1] = [ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::SELF,
    source: filter::ANY,
}];

const REMOVER_STATICS: [Static; 1] = [Static {
    routine: R_REMOVE_ALL,
    parts: 1,
    zones: 0,
}];

const CLONER_STATICS: [Static; 1] = [Static {
    routine: R_STATIC_COPY,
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
    fn face(&self, card: u16, face: u8) -> Face {
        if card == EMBLEM {
            return Face {
                types: 0,
                name: u32::from(card),
                ..Face::default()
            };
        }
        Face {
            types: CREATURE,
            power: if card == PROTO && face == 1 { 2 } else { 3 },
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn layout(&self, card: u16) -> u8 {
        if card == PROTO {
            layout::PROTOTYPE
        } else {
            layout::NORMAL
        }
    }
    fn features(&self) -> Features {
        Features { faces: true, ..Features::NONE }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            REMOVER => &REMOVER_STATICS,
            CLONER => &CLONER_STATICS,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        match routine {
            R_COPY => Some(Part {
                ext: 0,
                layer: layer::L1A,
                op: Op::Copy,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            R_REMOVE_ALL => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: ALL_CREATURES,
            }),
            R_STATIC_COPY => Some(Part {
                ext: 0,
                layer: layer::L1A,
                op: Op::Copy,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: ALL_CREATURES,
            }),
            _ => None,
        }
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        match (card, face) {
            (WARDEN, 0) | (PROTO, 0) | (EMBLEM, 0) => &PREVENT,
            _ => &[],
        }
    }
    fn has_repl_routines(&self) -> bool {
        true
    }
    fn repl_routine(&self, routine: u16) -> Option<ReplDef> {
        (routine == R_BODY_PREVENT).then_some(ReplDef {
            kind: K::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::SHIELD, 0),
            affected: filter::ANY,
            source: filter::ANY,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        }
    }
    fn em(&mut self, ev: Event, payload: &[u16]) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, payload).expect("emit");
    }
    fn create_face(&mut self, slot: u32, dest_zone: u8, card: u16, face: u8) -> u32 {
        let to = pack_dest(dest_zone, Pos::Bottom);
        let b = u32::from(card) | u32::from(face) << 16;
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(b), &[]);
        self.g.obj(slot as u16).expect("live").to_u32()
    }
    fn create_token_face(&mut self, slot: u32, dest_zone: u8, card: u16, face: u8) -> u32 {
        let to = pack_dest(dest_zone, Pos::Bottom);
        let b = u32::from(card) | u32::from(face) << 16;
        self.em(
            Event::zone_move(0, slot, to, Cause::Create)
                .with_b(b)
                .with_flags(CREATE_TOKEN),
            &[],
        );
        self.g.obj(slot as u16).expect("live").to_u32()
    }
    fn add_ce(&mut self, row: u32, r: CeRecord) {
        let mut words = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut words));
        self.em(Event::new(K::CeAdd, 0).with_c(row), &words);
    }
    fn end_ce(&mut self, row: u32) {
        self.em(Event::new(K::CeEnd, 0).with_c(row), &[]);
    }
    fn copy_ce(&mut self, row: u32, obj: u32, card: u16, face: u8) {
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: R_COPY,
            regs: copy_val::to_regs(copy_val::pack(card, face, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        self.add_ce(row, r);
    }
}

#[test]
fn copy_ce_gains_and_loses_repl_defs() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let v_obj = w.create_face(0, bf, VANILLA, 0);
    let w_obj = w.create_face(1, bf, WARDEN, 0);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.by_object(0), NIL);
    assert_ne!(idx.by_object(1), NIL);

    // Layer-1a copy: VANILLA copies WARDEN -> gains PREVENT; WARDEN copies VANILLA -> loses it.
    w.copy_ce(0, v_obj, WARDEN, 0);
    w.copy_ce(1, w_obj, VANILLA, 0);
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_ne!(
        idx.by_object(0),
        NIL,
        "copy of WARDEN must expose WARDEN's repl_defs"
    );
    assert_eq!(
        idx.by_object(1),
        NIL,
        "copy of VANILLA must lose WARDEN's repl_defs"
    );
    assert!(
        repl_index::numbering_in_order(&*w.g, &*w.d, &Prog),
        "numbering_in_order must read ability_face"
    );

    // Ending the copies restores the printed definitions.
    w.end_ce(0);
    w.end_ce(1);
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.by_object(0), NIL);
    assert_ne!(idx.by_object(1), NIL);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

#[test]
fn prototype_face1_keeps_face0_repl_defs() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let _p = w.create_face(0, bf, PROTO, 1);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_ne!(
        idx.by_object(0),
        NIL,
        "prototyped permanent (face 1) must keep face 0's repl_defs (CR 719.3b, 719.5)"
    );
    assert_ne!(idx.kinds() & K::DamageDealt.mask(), 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

#[test]
fn profile_face_copy_exposes_no_repl_defs() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    // Token copy of a face-down permanent carrying a stub card id (ignores face in stub::defs)
    // and one carrying a real card id.
    let _stub_tok = w.create_token_face(0, bf, stub::DIE_TO_EXILE, copy_val::PROFILE);
    let _real_tok = w.create_token_face(1, bf, WARDEN, copy_val::PROFILE);
    let v_obj = w.create_face(2, bf, VANILLA, 0);
    assert_ne!(w.g.slots[0].status & status::TOKEN, 0);
    assert_eq!(w.g.slots[0].status & status::FACE_DOWN, 0);

    let guard = gx_alloc::check::arm();
    // Direct defs() rejects PROFILE face even for stub ids.
    assert!(
        repl_index::defs(&Prog, stub::DIE_TO_EXILE, copy_val::PROFILE).is_empty(),
        "defs() must return empty for PROFILE face"
    );

    // Without any active Op::Copy CE (`copies == false`):
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(
        idx.by_object(0),
        NIL,
        "PROFILE-faced stub copy must expose 0 repl_index entries when !copies"
    );
    assert_eq!(
        idx.by_object(1),
        NIL,
        "PROFILE-faced real copy must expose 0 repl_index entries when !copies"
    );
    assert_eq!(idx.kinds(), 0);
    let v = w.d.view();
    assert_eq!(
        chars::ability_face(&Prog, false, &w.g.slots[0], v.chars, 0),
        None,
        "ability_face(!copies) must reject PROFILE face"
    );

    // With an active Op::Copy CE (`copies == true`):
    w.copy_ce(0, v_obj, VANILLA, 0);
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.by_object(0), NIL);
    assert_eq!(idx.by_object(1), NIL);
    assert_eq!(idx.kinds(), 0);
    drop(guard);
}

#[test]
fn may_hear_invalidates_when_remove_all_static_leaves() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let gy0 = zone::graveyard(0);
    let _warden = w.create_face(0, bf, WARDEN, 0);
    let rem = w.create_face(1, bf, REMOVER, 0);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.kinds(), 0, "RemoveAll stripped WARDEN");

    // REMOVER leaves BF; ce and chars have NOT refreshed yet.
    w.em(
        Event::zone_move(0, rem, pack_dest(gy0, Pos::Top), Cause::Destroy),
        &[],
    );
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        None,
        "may_hear must return None after RemoveAll static leaves before ce/chars refresh"
    );

    // Even if only Ce refreshes (clearing REMOVE_ALL from ce_orders) before Chars refreshes:
    derive::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w, ViewId::Ce).unwrap();
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        None,
        "may_hear must return None while ce CHANGED is unconsumed by chars"
    );
    drop(guard);
}

#[test]
fn may_hear_invalidates_when_remove_all_ce_ends() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let warden = w.create_face(0, bf, WARDEN, 0);

    let mut r = CeRecord {
        src: warden,
        scope: warden,
        routine: R_REMOVE_ALL,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    r.set_flags(ce_flag::LOCKED);
    w.add_ce(0, r);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.kinds(), 0, "RemoveAll CeRecord stripped WARDEN");

    // End the RemoveAll CeRecord without pulling ce/chars.
    w.end_ce(0);
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        None,
        "may_hear must return None after RemoveAll CeEnd"
    );
    drop(guard);
}

#[test]
fn may_hear_invalidates_on_copy_ce_and_static_copy() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let v_obj = w.create_face(0, bf, VANILLA, 0);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.kinds(), 0);

    // CeAdd(Op::Copy) onto VANILLA copying WARDEN without pulling ce/chars:
    w.copy_ce(0, v_obj, WARDEN, 0);
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        None,
        "may_hear must return None after CeAdd(Op::Copy)"
    );
    drop(guard);

    // Static Op::Copy permanent entering when COPY was not previously in ce::special:
    let mut w2 = World::new();
    let _v = w2.create_face(0, bf, VANILLA, 0);
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w2.g, &mut *w2.d, &Prog, &mut *w2.w).unwrap();
    assert_eq!(idx.kinds(), 0);

    let _cloner = w2.create_face(1, bf, CLONER, 0);
    assert_eq!(
        repl_index::may_hear(&*w2.g, &mut *w2.d, &Prog),
        None,
        "may_hear must return None when a static Op::Copy permanent enters"
    );
    drop(guard);
}

#[test]
fn may_hear_has_no_false_pull_on_plain_move() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let _v0 = w.create_face(0, bf, VANILLA, 0);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.kinds(), 0);

    let _v1 = w.create_face(1, bf, VANILLA, 0);
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        Some(0),
        "plain zone move with no RemoveAll/Copy/CeRecord must not cause a false pull"
    );
    drop(guard);
}

#[test]
fn command_zone_emblem_repl_defs_indexed_and_heard() {
    let mut w = World::new();
    let cmd = zone::command(N);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(idx.kinds(), 0);

    // Creating a command-zone emblem with repl_defs must invalidate may_hear.
    let _emb = w.create_face(0, cmd, EMBLEM, 0);
    assert_eq!(
        repl_index::may_hear(&*w.g, &mut *w.d, &Prog),
        None,
        "may_hear must return None when a command-zone emblem with repl_defs enters"
    );

    // Pulling repl_index indexes the emblem.
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_ne!(
        idx.by_object(0),
        NIL,
        "command-zone emblem must be indexed in repl_index (CR 114.4)"
    );
    assert_ne!(idx.kinds() & K::DamageDealt.mask(), 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

#[test]
fn a_body_row_indexes_the_def_its_routine_serves() {
    let mut w = World::new();
    w.g.shields[0] = Shield {
        recipient: 0,
        source: 0,
        remaining: u16::MAX,
        source_filter: 0,
        rider: R_BODY_PREVENT,
        bits_controller: 0,
        flags: shield_flag::BODY,
    };
    w.g.shields_free[0] &= !1;

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 1);
    assert_ne!(idx.kinds() & K::DamageDealt.mask(), 0);
    let e = idx.entry(0);
    assert_eq!(e.shield, 0);
    assert_eq!(e.class(), class::OTHER);
    assert_ne!(e.flags() & flags::PREVENTION, 0);
    assert_eq!(
        (e.qualifier, e.affected_filter),
        (qual::COMBAT, filter::ANY)
    );
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

#[test]
fn a_body_row_with_no_served_def_writes_no_entry() {
    let mut w = World::new();
    w.g.shields[0] = Shield {
        recipient: 0,
        source: 0,
        remaining: u16::MAX,
        source_filter: 0,
        rider: 99,
        bits_controller: 0,
        flags: shield_flag::BODY,
    };
    w.g.shields_free[0] &= !1;

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

/// A commander outside the command zone holds one live entry, its 903.9b
/// rules entry (CR 903.9b); `live_entries` reads it without a pull.
#[test]
fn live_entries_counts_a_commander_outside_the_command_zone() {
    let mut w = World::new();
    assert_eq!(repl_index::live_entries(&*w.d), 0);
    let o = w.create_face(0, zone::hand(0), VANILLA, 0);
    w.em(
        Event::new(K::Designate, 0)
            .with_a(o)
            .with_c(u32::from(designation::COMMANDER) | 1 << 8),
        &[],
    );
    repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::live_entries(&*w.d), 1);
}

/// `filter::GRAVEYARD_OWNER` (`stub::DREDGE_TWO`, CR 702.52a): listed only
/// while the card is in its owner's graveyard (not battlefield, hand or face
/// down), refreshes incrementally when moving into/out of the graveyard, and
/// keeps `may_hear` and `numbering_in_order` accurate with zero allocations.
#[test]
fn dredge_lists_only_in_owners_graveyard_and_refreshes_incrementally() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let obj = w.create_face(0, bf, stub::DREDGE_TWO, 0);
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);

    // Move battlefield -> owner's graveyard: `may_hear` invalidates and pull lists it.
    let gy = zone::graveyard(0);
    w.em(
        Event::zone_move(0, obj, pack_dest(gy, Pos::Top), Cause::Destroy),
        &[],
    );
    let guard = gx_alloc::check::arm();
    assert_eq!(repl_index::may_hear(&*w.g, &mut *w.d, &Prog), None);
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 1);
    let e = idx.entry(0);
    assert_eq!(e.affected_filter, filter::GRAVEYARD_OWNER);
    assert_eq!(
        e.routine,
        routine::code(routine::ZONE_REPL, routine::DREDGE | 2)
    );
    assert_ne!(e.flags() & flags::OPTIONAL, 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    let obj2 = gx_state::store::ObjRef {
        slot: gx_state::store::ObjRef::from_u32(obj).slot,
        incarnation: w.g.slots[gx_state::store::ObjRef::from_u32(obj).slot as usize].incarnation,
    }
    .to_u32();
    drop(guard);

    // Move graveyard -> hand: entry disappears cleanly.
    w.em(
        Event::zone_move(0, obj2, pack_dest(zone::hand(0), Pos::Top), Cause::Effect),
        &[],
    );
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_eq!(repl_index::count(&idx.live()), 0);
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &Prog));
    drop(guard);
}

/// `ReplIndex::has_cant` distinguishes `class::CANT` entries from `class::OTHER`
/// replacements on the same event kind across full, slots, and shields rebuilds.
#[test]
fn has_cant_distinguishes_cant_from_other_across_rebuilds() {
    let mut w = World::new();
    let bf = zone::battlefield(N);
    let _other_zm = w.create_face(0, bf, stub::DIE_TO_EXILE, 0);
    let _other_ctr = w.create_face(1, bf, stub::DOUBLE_COUNTERS, 0);

    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_ne!(idx.kinds() & K::ZoneMove.mask(), 0);
    assert_ne!(idx.kinds() & K::AddCounters.mask(), 0);
    assert!(!idx.has_cant(K::ZoneMove));
    assert!(!idx.has_cant(K::AddCounters));
    assert!(!idx.has_cant(K::Tap));
    assert!(!idx.has_cant(K::RemoveCounters));
    drop(guard);

    // Add a `class::CANT` ZoneMove permanent (`slots` rebuild).
    let cant_zm = w.create_face(2, bf, stub::NOT_DESTROYED, 0);
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert!(idx.has_cant(K::ZoneMove));
    assert!(!idx.has_cant(K::AddCounters));
    assert!(!idx.has_cant(K::Tap));
    drop(guard);

    // Add a prevention shield (`shields` rebuild): `has_cant` must survive intact.
    let sh = gx_state::store::d07_replacement::Shield {
        recipient: cant_zm,
        remaining: 1,
        ..gx_state::store::d07_replacement::Shield::ZERO
    };
    let mut words = [0u16; gx_state::event::emit::SHIELD_WORDS];
    assert!(gx_state::event::emit::shield_to_words(&sh, &mut words));
    w.em(Event::new(K::ShieldAdd, 0).with_c(0), &words);
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert!(idx.has_cant(K::ZoneMove));
    assert!(!idx.has_cant(K::Tap));
    drop(guard);

    // Remove the `class::CANT` permanent (`slots` rebuild): clears back to false
    // even while the non-`CANT` `DIE_TO_EXILE` entry stays live.
    w.em(
        Event::zone_move(
            0,
            cant_zm,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Effect,
        ),
        &[],
    );
    let guard = gx_alloc::check::arm();
    let idx = repl_index::pull(&*w.g, &mut *w.d, &Prog, &mut *w.w).unwrap();
    assert_ne!(idx.kinds() & K::ZoneMove.mask(), 0);
    assert!(!idx.has_cant(K::ZoneMove));
    drop(guard);
}
