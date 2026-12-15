//! Granted triggered abilities (CR 113.10, 613.1f, 603.3a, 113.10b, 113.10c,
//! 708.2, 702.26b): a layer-6 `GrantTrigger` part records its routine in the
//! `chars` walk, the walk rewrites the `chars` spill pool canonically, and
//! `trig_index` lists each granted routine with the **granted-to** object as
//! its source — never the granting permanent.
//!
//! Red first: this file names `Op::GrantTrigger`, which did not exist before
//! the change it guards, so it failed to compile rather than to assert. Every
//! board below is a new guard: nothing here passed on the commit before it.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::spell::{On, Spell, Trigger, this};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{EmitDerived, Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, DeriveError, ViewId};
use gx_view::trig_index::{self, NIL};

/// Card ids, named without card-type words.
const CARD_BEAR: u16 = 1; // 2/2 creature, no abilities
const CARD_AURA_GRANT: u16 = 2; // Aura: the enchanted creature has routine 200's trigger
const CARD_AURA_HUSH: u16 = 3; // Aura: the enchanted creature loses all abilities
const CARD_BANNER: u16 = 4; // enchantment: every creature has routine 200's trigger
const CARD_BANNER_SIX: u16 = 5; // the same, six routines a creature

/// The granted triggered ability's effect routine.
const R_TRIG: u16 = 200;
/// One more routine the six-part banner grants, so the pool needs six cells.
const R_TRIG_B: u16 = 201;
const R_GRANT: u16 = 30; // the granting Aura's static
const R_HUSH: u16 = 31; // its losing-all twin
const R_BANNER: u16 = 32;
const R_BANNER_SIX: u16 = 33;
const R_RECORD: u16 = 34; // a resolved grant of R_TRIG to one object

const fn grant_of(routine: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op: Op::GrantTrigger,
        arg: routine,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn hush(filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op: Op::RemoveAll,
        arg: 0,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_GRANT: [Static; 1] = st1(R_GRANT);
const S_HUSH: [Static; 1] = st1(R_HUSH);
const S_BANNER: [Static; 1] = st1(R_BANNER);
const S_BANNER_SIX: [Static; 1] = [Static {
    routine: R_BANNER_SIX,
    parts: 6,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_AURA_GRANT | CARD_AURA_HUSH => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            CARD_BANNER | CARD_BANNER_SIX => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_AURA_GRANT => &S_GRANT,
            CARD_AURA_HUSH => &S_HUSH,
            CARD_BANNER => &S_BANNER,
            CARD_BANNER_SIX => &S_BANNER_SIX,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (R_GRANT, 0) => grant_of(u64::from(R_TRIG), Filter::ATTACHED),
            (R_HUSH, 0) => hush(Filter::ATTACHED),
            (R_BANNER, 0) => grant_of(u64::from(R_TRIG), ALL_CREATURES),
            (R_BANNER_SIX, 0..=3) => grant_of(u64::from(R_TRIG), ALL_CREATURES),
            (R_BANNER_SIX, 4) => grant_of(u64::from(R_TRIG_B), ALL_CREATURES),
            (R_BANNER_SIX, 5) => grant_of(u64::from(R_TRIG_B), ALL_CREATURES),
            // A record's scope names its one object, so the filter is unused.
            (R_RECORD, 0) => grant_of(u64::from(R_TRIG), Filter::SELF),
            _ => return None,
        })
    }

    /// The granted routine's trigger, served by routine only: the granting
    /// card never fires it as its own (CR 603.3a).
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        if routine != R_TRIG && routine != R_TRIG_B {
            return None;
        }
        Some(Trigger {
            on: On::Attacks,
            seat: gx_prog::spell::seat::ANY,
            this: this::SOURCE,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                ops: &[],
                routine,
                regs: 0,
                ..Spell::EMPTY
            },
        })
    }

    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
}

/// The views a `chars` board needs: the trigger index depends on `chars`.
const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    match emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn em_rows(g: &mut St, d: &mut Dv, ev: Event, rows: &[u16]) {
    if let Err(e) = emit::<NoJournal, (), St>(g, d, &mut (), &ev, rows) {
        panic!("{ev:?}: {e:?}");
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, &Prog, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> ObjRef {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em(g, d, ev)
}

fn attach_to(g: &mut St, d: &mut Dv, a: ObjRef, b: ObjRef) {
    em(
        g,
        d,
        Event::new(K::Attach, 0)
            .with_a(a.to_u32())
            .with_b(b.to_u32()),
    );
}

fn bury(g: &mut St, d: &mut Dv, o: ObjRef) {
    let ev = Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    em(g, d, ev);
}

fn control_change(g: &mut St, d: &mut Dv, o: ObjRef, seat: u8) {
    em(
        g,
        d,
        Event::new(K::ControlChange, 0)
            .with_a(o.to_u32())
            .with_seat(seat),
    );
}

/// Pokes a slot's status and dirties the facets it moved, as `layer_review`
/// does for the two bits only a physical card can carry.
fn poke_status(g: &mut St, d: &mut Dv, slot: usize, f: impl FnOnce(&mut u16)) {
    let before = g.slots[slot];
    f(&mut g.slots[slot].status);
    let t = gx_state::event::verify::slot_facets(&before, &g.slots[slot]);
    let mut r = EmitDerived::regions(d);
    r.set_dirty_slot(slot, t);
    r.bump(t);
}

/// A `CeAdd` row for `routine` locked to `scope`, controlled by `ctl`.
fn add_record(g: &mut St, d: &mut Dv, src: ObjRef, scope: ObjRef, routine: u16, ctl: u8) {
    let k = (0..g.ce.len())
        .find(|&k| zone::bit(&g.ce_free, k))
        .expect("free record row");
    let mut rec = CeRecord::ZERO;
    rec.src = src.to_u32();
    rec.scope = scope.to_u32();
    rec.routine = routine;
    rec.set_controller(ctl);
    rec.set_flags(gx_state::event::emit::ce_flag::LOCKED);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    em_rows(g, d, Event::new(K::CeAdd, 0).with_c(k as u32), &words);
}

fn end_record(g: &mut St, d: &mut Dv) {
    let k = (0..g.ce.len())
        .find(|&k| !zone::bit(&g.ce_free, k))
        .expect("a live record");
    em(g, d, Event::new(K::CeEnd, 0).with_c(k as u32));
}

fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// The `(source, ability)` rows `trig_index` links to slot `si`.
fn rows_of(d: &Dv, si: usize) -> Vec<(u32, u16)> {
    let ti = trig_index::read(d).expect("index");
    let mut out = Vec::new();
    let mut i = ti.by_object(si);
    while i != NIL {
        let e = ti.entry(usize::from(i));
        out.push((e.source, e.ability));
        i = ti.next(usize::from(i));
    }
    out
}

/// The sources of the entries for the granted routine on slot `si`.
fn granted_sources(d: &Dv, si: usize) -> Vec<u32> {
    rows_of(d, si)
        .into_iter()
        .filter(|&(_, a)| a == R_TRIG || a == R_TRIG_B)
        .map(|(src, _)| src)
        .collect()
}

/// Whether `d` matches a full rebuild's `chars` and `chars_spill` bytes
/// (`gen` and `changed` count this buffer's history, 06 "Data").
fn same_as_rebuild(g: &St, d: &Dv, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, w);
    let chars_equal = (0..S).all(|s| entry(d, s) == entry(&full, s));
    chars_equal && d.chars_spill == full.chars_spill && d.trig_index == full.trig_index
}

/// Two objects: a creature of seat 0 and an Aura of seat 1 on it.
fn enchanted() -> (Box<St>, Box<Dv>, Box<Scratch>, ObjRef, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let aura = create(&mut g, &mut d, 1, CARD_AURA_GRANT, 1);
    attach_to(&mut g, &mut d, aura, bear);
    (g, d, w, bear, aura)
}

/// CR 113.10, 603.3a: the granted trigger's source is the enchanted creature,
/// not the Aura, and its row is a program row (the Aura's own face has none).
#[test]
fn the_granted_routine_belongs_to_the_creature() {
    let (g, mut d, mut w, bear, aura) = enchanted();
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0, "zero allocations");

    let bear_slot = usize::from(bear.slot);
    let aura_slot = usize::from(aura.slot);
    assert_eq!(
        granted_sources(&d, bear_slot),
        vec![bear.to_u32()],
        "the creature is the source of the granted routine"
    );
    assert_eq!(
        entry(&d, bear_slot).granted,
        1,
        "the pool counts one granted routine"
    );
    assert_ne!(entry(&d, bear_slot).spill, 0, "its head names a chain");
    assert_ne!(d.chars_spill[0] | d.chars_spill[1], 0, "the header is set");
    assert!(
        granted_sources(&d, aura_slot).is_empty(),
        "the granting Aura never fires it as its own"
    );
    assert_eq!(entry(&d, aura_slot).granted, 0);
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// CR 603.3a: the trigger's controller is the enchanted creature's, so an
/// Aura of another seat grants to the creature's controller, not its own.
#[test]
fn a_grant_lists_under_the_creatures_controller_not_the_auras() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 2);
    let aura = create(&mut g, &mut d, 1, CARD_AURA_GRANT, 1);
    attach_to(&mut g, &mut d, aura, bear);
    pull_all(&g, &mut d, &mut w);
    let slot = usize::from(bear.slot);
    let e = entry(&d, slot);
    assert_eq!(e.controller(), 2, "the creature is seat 2's");
    assert_eq!(
        granted_sources(&d, slot),
        vec![bear.to_u32()],
        "the creature holds the granted routine, not the seat 1 Aura"
    );
    assert!(
        granted_sources(&d, usize::from(aura.slot)).is_empty(),
        "the Aura lists nothing of its own"
    );
    assert_eq!(entry(&d, usize::from(aura.slot)).controller(), 1);
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// CR 613.1f, 613.7, 113.10b: a later layer-6 "loses all abilities" on the
/// creature removes the granted list; an earlier one does not (113.10c).
#[test]
fn a_later_removal_ends_the_grant_and_an_earlier_one_keeps_it() {
    // Later removal: bear, granting Aura, then the hushing Aura.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let aura = create(&mut g, &mut d, 1, CARD_AURA_GRANT, 0);
    attach_to(&mut g, &mut d, aura, bear);
    let hushing = create(&mut g, &mut d, 2, CARD_AURA_HUSH, 0);
    attach_to(&mut g, &mut d, hushing, bear);
    pull_all(&g, &mut d, &mut w);
    let slot = usize::from(bear.slot);
    assert_ne!(
        entry(&d, slot).flags & chars::ch_flag::LOST_ALL,
        0,
        "the newer removal stripped its abilities"
    );
    assert!(
        granted_sources(&d, slot).is_empty(),
        "CR 113.10b: a later removal drops every grant so far"
    );
    assert_eq!(entry(&d, slot).granted, 0);
    assert!(d.chars_spill.iter().all(|&b| b == 0), "the pool emptied");
    assert!(same_as_rebuild(&g, &d, &mut w));

    // Earlier removal: bear, hushing Aura, then the granting Aura.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    let bear2 = create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    let hushing2 = create(&mut g2, &mut d2, 1, CARD_AURA_HUSH, 0);
    attach_to(&mut g2, &mut d2, hushing2, bear2);
    let aura2 = create(&mut g2, &mut d2, 2, CARD_AURA_GRANT, 0);
    attach_to(&mut g2, &mut d2, aura2, bear2);
    pull_all(&g2, &mut d2, &mut w);
    let slot2 = usize::from(bear2.slot);
    assert_ne!(
        entry(&d2, slot2).flags & chars::ch_flag::LOST_ALL,
        0,
        "the older removal still stripped its printed abilities"
    );
    assert_eq!(
        granted_sources(&d2, slot2),
        vec![bear2.to_u32()],
        "CR 113.10c: the grant applied after the removal stays, though the slot lost all abilities"
    );
    assert!(same_as_rebuild(&g2, &d2, &mut w));
}

/// CR 708.2: a face-down permanent still gets layer-6 grants, so the granted
/// routine is listed; CR 702.26b: a phased-out one has none.
#[test]
fn a_face_down_creature_keeps_the_grant_and_a_phased_out_one_loses_it() {
    let (mut g, mut d, mut w, bear, _aura) = enchanted();
    let slot = usize::from(bear.slot);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(granted_sources(&d, slot).len(), 1);

    poke_status(&mut g, &mut d, slot, |s| *s |= status::FACE_DOWN);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        granted_sources(&d, slot),
        vec![bear.to_u32()],
        "CR 708.2: a face-down permanent's grants still function"
    );
    assert!(same_as_rebuild(&g, &d, &mut w));

    poke_status(&mut g, &mut d, slot, |s| *s |= status::PHASED_OUT);
    pull_all(&g, &mut d, &mut w);
    assert!(
        granted_sources(&d, slot).is_empty(),
        "CR 702.26b: a phased-out permanent has no abilities"
    );
    poke_status(&mut g, &mut d, slot, |s| {
        *s &= !status::PHASED_OUT;
        *s &= !status::FACE_DOWN;
    });
    pull_all(&g, &mut d, &mut w);
    assert_eq!(granted_sources(&d, slot).len(), 1, "and back again");
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// CR 113.10, 611.2c: a resolved (record) grant lists its routine for the one
/// object its locked scope names, until the record ends.
#[test]
fn a_record_grant_lists_until_the_record_ends() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let other = create(&mut g, &mut d, 1, CARD_BEAR, 0);
    let source = create(&mut g, &mut d, 2, CARD_BEAR, 1);
    let slot = usize::from(bear.slot);
    pull_all(&g, &mut d, &mut w);
    assert!(granted_sources(&d, slot).is_empty());

    add_record(&mut g, &mut d, source, bear, R_RECORD, 0);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        granted_sources(&d, slot),
        vec![bear.to_u32()],
        "the record's grant reaches its locked object"
    );
    assert!(
        granted_sources(&d, usize::from(other.slot)).is_empty(),
        "and no other object"
    );
    assert!(same_as_rebuild(&g, &d, &mut w));

    end_record(&mut g, &mut d);
    pull_all(&g, &mut d, &mut w);
    assert!(
        granted_sources(&d, slot).is_empty(),
        "the door closes when the record ends"
    );
    assert_eq!(entry(&d, slot).granted, 0);
    assert!(d.chars_spill.iter().all(|&b| b == 0), "the pool emptied");
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// CR 113.10, 603.3a: detaching or burying the granting Aura removes the
/// grant, and `trig_index`'s quiet refresh does not hide the change.
#[test]
fn losing_the_aura_removes_the_grant_and_quiet_sees_it() {
    let (mut g, mut d, mut w, bear, aura) = enchanted();
    let slot = usize::from(bear.slot);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(granted_sources(&d, slot).len(), 1);

    bury(&mut g, &mut d, aura);
    // `chars` alone first: the pool empties, and the slot is owed to
    // `trig_index`, whose stale head still names the entry.
    chars::pull(&*g, &mut *d, &Prog, &mut *w).expect("chars");
    assert_eq!(entry(&d, slot).granted, 0, "no chain");
    assert_eq!(entry(&d, slot).spill, 0);
    assert!(
        d.chars_spill.iter().all(|&b| b == 0),
        "the pool emptied when the Aura left"
    );
    let owed =
        |which: usize, si: usize| d.slot_marks[(2 + which) * S / 8 + si / 8] & (1 << (si % 8));
    assert_ne!(owed(0, slot), 0, "the slot is owed to `trig_index`");

    pull_all(&g, &mut d, &mut w);
    assert!(
        granted_sources(&d, slot).is_empty(),
        "the Aura left, so the creature has no granted routine"
    );
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// A board with no grant writes nothing: the header is 0, every `ChEntry.spill`
/// is 0 and every `chars_spill` byte is 0 (06 "Granted abilities").
#[test]
fn a_board_with_no_grant_leaves_the_pool_all_zero() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    for si in 0..4u32 {
        create(&mut g, &mut d, si, CARD_BEAR, si as u8);
    }
    pull_all(&g, &mut d, &mut w);
    assert!(
        d.chars_spill.iter().all(|&b| b == 0),
        "the whole pool is zero"
    );
    for si in 0..16 {
        assert_eq!(entry(&d, si).spill, 0, "slot {si} names no chain");
        assert_eq!(entry(&d, si).granted, 0);
    }
    // And a board that grants nothing anywhere pays only the header test: the
    // bytes stay zero through an incremental refresh too.
    let first = ObjRef {
        slot: 0,
        incarnation: g.slots[0].incarnation,
    };
    control_change(&mut g, &mut d, first, 1);
    pull_all(&g, &mut d, &mut w);
    assert!(d.chars_spill.iter().all(|&b| b == 0));
}

/// CR 113.10: a granted list on a slot is a `chars` field, so an incremental
/// walk and a full rebuild agree byte for byte, `chars_spill` included.
#[test]
fn an_incremental_walk_and_a_rebuild_are_byte_equal() {
    let (mut g, mut d, mut w, bear, aura) = enchanted();
    pull_all(&g, &mut d, &mut w);
    let slot = usize::from(bear.slot);
    assert_ne!(entry(&d, slot).granted, 0);

    // Touch the board so the next refresh is incremental, and move the chain:
    // a second Aura grants a second routine, then a third object leaves.
    let second = create(&mut g, &mut d, 4, CARD_AURA_GRANT, 0);
    attach_to(&mut g, &mut d, second, bear);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        entry(&d, slot).granted,
        2,
        "two grants, one chain of one cell"
    );
    assert!(same_as_rebuild(&g, &d, &mut w));

    // Enough grants that the chain needs two cells, in two slots.
    let other = create(&mut g, &mut d, 5, CARD_BEAR, 0);
    for k in 0..4u32 {
        let a = create(&mut g, &mut d, 6 + k, CARD_AURA_GRANT, 0);
        attach_to(&mut g, &mut d, a, other);
    }
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, usize::from(other.slot)).granted, 4);
    assert!(same_as_rebuild(&g, &d, &mut w));

    bury(&mut g, &mut d, aura);
    pull_all(&g, &mut d, &mut w);
    assert!(same_as_rebuild(&g, &d, &mut w));
}

/// Cost and allocation (06): a walk that records more grants than the table
/// holds is a counted stall on `chars`, and the pool is left untouched. Both
/// a board that fills the table cell by cell and one that fills the pool six
/// routines at a time end here; the table and the pool hold the same number of
/// words (`S/2`), so the table's `S/2 - 1` records are the tighter bound and
/// the pool's `S/2 - 1` entries are checked before any byte is written.
#[test]
fn filling_the_grant_table_is_a_counted_stall() {
    // One routine a creature: S/2 creatures is one record too many.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BANNER, 0);
    for si in 0..(S as u32 / 2) {
        create(&mut g, &mut d, 1 + si, CARD_BEAR, 0);
    }
    let mut d2 = Box::new(Dv::ZERO);
    let r = chars::pull(&*g, &mut *d2, &Prog, &mut *w);
    assert_eq!(
        r.err(),
        Some(DeriveError::Capacity(chars::ID)),
        "a full grant table is a counted stall"
    );
    assert!(
        d2.chars_spill.iter().all(|&b| b == 0),
        "the stall writes no pool byte"
    );

    // Six routines a creature: the pool's cells fill faster, the same bound.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_BANNER_SIX, 0);
    let mut slot = 1u32;
    while slot < S as u32 / 2 + 1 {
        create(&mut g, &mut d, slot, CARD_BEAR, 0);
        slot += 1;
    }
    let mut d3 = Box::new(Dv::ZERO);
    let r = chars::pull(&*g, &mut *d3, &Prog, &mut *w);
    assert_eq!(
        r.err(),
        Some(DeriveError::Capacity(chars::ID)),
        "six routines a creature reaches the same bound"
    );
    assert!(d3.chars_spill.iter().all(|&b| b == 0));
    let _ = d;
}

/// CR 113.10: a refresh that gives every walked object the list it has leaves
/// the pool alone. A list that came, went or changed its order is written. The
/// pool equals a rebuild's each time.
#[test]
#[cfg(debug_assertions)]
fn the_pool_is_rewritten_only_when_a_list_changed() {
    gx_alloc::alone!();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bears = [0, 1, 2].map(|s| create(&mut g, &mut d, s, CARD_BEAR, 0));
    let banner = create(&mut g, &mut d, 3, CARD_BANNER, 0);
    create(&mut g, &mut d, 4, CARD_BANNER_SIX, 0);
    let mut writes = |g: &St, d: &mut Dv, want: usize, why: &str| {
        let before = chars::pool_writes();
        pull_all(g, d, &mut w);
        assert_eq!(chars::pool_writes() - before, want, "{why}");
        assert!(same_as_rebuild(g, d, &mut w), "{why}");
    };
    writes(&g, &mut d, 1, "the first walk");
    assert_eq!(entry(&d, 0).granted, 7);
    let aura = create(&mut g, &mut d, 5, CARD_AURA_GRANT, 0);
    writes(&g, &mut d, 0, "a permanent with no list enters");
    let counter = Event::new(K::AddCounters, 0)
        .with_seat(gx_state::event::SEAT_NONE)
        .with_a(bears[1].to_u32())
        .with_c(1 | (1 << 8));
    em(&mut g, &mut d, counter);
    writes(&g, &mut d, 0, "a creature with a list gets a counter");
    attach_to(&mut g, &mut d, aura, bears[1]);
    writes(&g, &mut d, 1, "one list grows");
    bury(&mut g, &mut d, bears[0]);
    writes(&g, &mut d, 1, "a creature with a list leaves");
    bury(&mut g, &mut d, banner);
    writes(&g, &mut d, 1, "a source leaves");
    create(&mut g, &mut d, 6, CARD_BANNER, 0);
    writes(&g, &mut d, 1, "it comes back, last in order");
}
