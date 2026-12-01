//! The indexes rebuild only for a slot that is or was a source, and `chars`
//! consumes its own dirty bits without waiting for the stale views (03, 06,
//! 07, 08 "Incremental behaviour"; D4, D11; CR 400.7, 613.1f, 603.2, 614.2).
//!
//! `trig_index`, `repl_index` and `sba_cand` each keep an **owed set**: a
//! take of a bit they read (by `chars`, or by another view) records the slot
//! there, and `chars` records a slot whose abilities it removed or restored.
//! The tests count what a refresh re-tests: a rebuild re-tests every slot
//! (`entries >= S`), a quiet refresh a handful. Each also checks the bytes
//! against a rebuild from a zeroed `derived`, so a skip taken wrongly fails.

gx_alloc::install!();

use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::{self, Pull, ViewId};
use gx_view::{repl_index, trig_index};

use gx_compile::layout::types::CREATURE;
/// An ability remover: creatures lose all abilities (CR 613.1f).
const REMOVER: u16 = 3;
/// A creature with toughness 0: a state-based action candidate while it
/// is on the battlefield (CR 704.5f).
const ZERO: u16 = 60;

struct Prog;

const REMOVE: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: if card == ZERO { 0 } else { 1 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == REMOVER { &REMOVE } else { &[] }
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

/// A board: the store, the views, a fresh copy to rebuild into, and scratch.
struct World {
    g: Box<St>,
    d: Box<Dv>,
    full: Box<Dv>,
    w: Box<Scratch>,
    next: u32,
}

const WATCH: u16 = trig_index::stub::ENTER_WATCH;
const DRAW: u16 = repl_index::stub::DRAW_TWO;
const PLAIN: u16 = 40;

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        Self {
            g,
            d: Box::new(Dv::ZERO),
            full: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            next: 0,
        }
    }

    fn em(&mut self, ev: Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("emit");
    }

    /// Creates `card` in `to` for seat 0 and returns its slot.
    fn create(&mut self, card: u16, to: u8) -> u32 {
        let slot = self.next;
        self.next += 1;
        self.em(
            Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card)),
        );
        slot
    }

    fn obj(&self, slot: u32) -> u32 {
        self.g.obj(slot as u16).expect("live").to_u32()
    }

    fn move_to(&mut self, slot: u32, to: u8) {
        let o = self.obj(slot);
        self.em(Event::zone_move(
            0,
            o,
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
    }

    fn pull(&mut self, v: ViewId) -> Pull {
        derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v).expect("built")
    }

    /// Pulls every view the oracle pulls.
    fn settle(&mut self) {
        for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
            self.pull(v);
        }
    }

    /// Slots a pull of `v` re-tested (a rebuild re-tests every slot).
    fn retested(&mut self, v: ViewId) -> u32 {
        match self.pull(v) {
            Pull::Fresh => 0,
            Pull::Refreshed { entries, .. } => entries,
        }
    }

    /// The incremental indexes equal a rebuild from a zeroed `derived`.
    fn equals_rebuild(&mut self) -> bool {
        self.settle();
        *self.full = Dv::ZERO;
        for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
            derive::pull(&*self.g, &mut *self.full, &Prog, &mut *self.w, v).expect("built");
        }
        self.d.trig_index == self.full.trig_index
            && self.d.repl_index == self.full.repl_index
            && self.d.sba_cand == self.full.sba_cand
    }

    /// A board with a trigger source, a replacement source and plain
    /// creatures on the battlefield, every view settled.
    fn board() -> (Self, [u32; 4]) {
        let mut w = Self::new();
        let bf = zone::battlefield(N);
        let ids = [
            w.create(WATCH, bf),
            w.create(DRAW, bf),
            w.create(PLAIN, bf),
            w.create(PLAIN + 1, bf),
        ];
        w.settle();
        assert!(w.equals_rebuild());
        (w, ids)
    }
}

/// A rebuild re-tests every slot below the mark; a quiet refresh far fewer.
fn rebuilt(entries: u32) -> bool {
    entries as usize >= S / 2
}

/// 603.2, 614.2: a non-source slot that enters, leaves or is created leaves
/// both indexes alone: no relink, one test.
#[test]
fn a_non_source_moving_does_not_rebuild() {
    let (mut w, ids) = World::board();
    let bf = zone::battlefield(N);
    w.move_to(ids[2], zone::graveyard(0));
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(!rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
    w.create(PLAIN + 2, bf);
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(!rebuilt(w.retested(ViewId::ReplIndex)));
    w.move_to(ids[2], bf);
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(!rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
}

/// A source that leaves, and one that enters, rebuild the index it feeds and
/// not the other (the trigger source is no replacement source).
#[test]
fn a_source_moving_rebuilds_its_index() {
    let (mut w, ids) = World::board();
    let bf = zone::battlefield(N);
    w.move_to(ids[0], zone::graveyard(0));
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(!rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
    w.move_to(ids[0], bf);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(w.equals_rebuild());
    w.move_to(ids[1], zone::hand(0));
    assert!(rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
    w.create(WATCH, bf);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(w.equals_rebuild());
}

/// CR 400.7, 111.7: a slot freed and reused. A source's slot reused by a
/// plain permanent rebuilds (it WAS a source); a plain slot reused by a
/// source rebuilds (it IS one); a plain slot reused by a plain one does not.
#[test]
fn a_slot_freed_and_reused_follows_its_source_history() {
    let (mut w, ids) = World::board();
    let bf = zone::battlefield(N);
    let cease = |w: &mut World, slot: u32| {
        let o = w.obj(slot);
        w.em(Event::zone_move(
            0,
            o,
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        ));
    };
    let reuse = |w: &mut World, card: u16| {
        let slot = w.g.alloc_slot().expect("free slot");
        w.em(Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(bf, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card)));
        u32::from(slot)
    };
    cease(&mut w, ids[2]);
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    let s = reuse(&mut w, PLAIN + 5);
    assert_eq!(s, ids[2]);
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(w.equals_rebuild());
    cease(&mut w, ids[0]);
    let s = reuse(&mut w, PLAIN + 6);
    assert_eq!(s, ids[0]);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)), "it was a source");
    assert!(w.equals_rebuild());
    cease(&mut w, ids[3]);
    let s = reuse(&mut w, WATCH);
    assert_eq!(s, ids[3]);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)), "it is a source");
    assert!(w.equals_rebuild());
}

/// A controller change moves no index entry (the entry names the source,
/// not its controller): no rebuild, bytes equal a rebuild.
#[test]
fn a_controller_change_of_a_source_keeps_the_index() {
    let (mut w, ids) = World::board();
    let o = w.obj(ids[0]);
    w.em(Event::new(EventKind::ControlChange, 0)
        .with_a(o)
        .with_seat(1));
    assert!(!rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(w.equals_rebuild());
}

/// CR 613.1f: an ability remover entering strips every source of its
/// abilities without writing a dirty bit on any of them; `chars` owes those
/// slots to the indexes. Leaving restores them.
#[test]
fn losing_and_regaining_abilities_rebuilds_the_indexes() {
    let (mut w, _) = World::board();
    let bf = zone::battlefield(N);
    let r = w.create(REMOVER, bf);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
    w.move_to(r, zone::graveyard(0));
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(rebuilt(w.retested(ViewId::ReplIndex)));
    assert!(w.equals_rebuild());
}

/// `chars` takes the dirty bits it reads even while the indexes and
/// `sba_cand` are stale: nothing it reads lingers to be re-walked.
#[test]
fn chars_consumes_its_bits_while_other_views_are_stale() {
    let (mut w, ids) = World::board();
    let bf = zone::battlefield(N);
    w.move_to(ids[2], zone::graveyard(0));
    w.create(PLAIN + 3, bf);
    let o = w.obj(ids[3]);
    w.em(Event::tap(0, o));
    w.pull(ViewId::Chars);
    {
        let regions = emit::EmitDerived::regions(&mut *w.d);
        for si in 0..S {
            assert_eq!(
                regions.dirty_slot(si) & gx_view::chars::SLOT_INPUTS,
                0,
                "slot {si} keeps a bit chars read"
            );
        }
    }
    // The stale views still see every change: bytes equal a rebuild.
    assert!(w.equals_rebuild());
    // A second round: a refresh of `chars` alone, repeated, walks nothing.
    w.create(PLAIN + 4, bf);
    w.pull(ViewId::Chars);
    let again = w.retested(ViewId::Chars);
    assert_eq!(again, 0);
    assert!(w.equals_rebuild());
}

/// CR 704.5f, 400.7: `sba_cand` re-tests a slot whose `ZONE` bit `chars`
/// took while it was stale. A toughness-0 creature that leaves the
/// battlefield is no longer a candidate, and `chars` moved no field of it, so
/// only the owed set names the slot.
#[test]
fn sba_cand_retests_a_slot_chars_took_the_bit_of() {
    let (mut w, _) = World::board();
    let z = w.create(ZERO, zone::battlefield(N));
    w.settle();
    assert!(w.equals_rebuild());
    w.move_to(z, zone::graveyard(0));
    w.pull(ViewId::Chars);
    assert!(w.equals_rebuild());
}

/// CR 704.5p: a creature attached to a permanent becomes unattached. The
/// attachment is a `chars` input (`ATTACH`) that moves no `chars` field, so
/// once `chars` takes it only the owed set tells `sba_cand` to re-test.
#[test]
fn sba_cand_retests_an_attachment_chars_took_the_bit_of() {
    let (mut w, ids) = World::board();
    let (o, host) = (w.obj(ids[2]), w.obj(ids[3]));
    w.em(Event::new(EventKind::Attach, 0).with_a(o).with_b(host));
    w.pull(ViewId::Chars);
    assert!(w.equals_rebuild());
}

/// A `chars` rebuilt from zero while the indexes keep their bytes owes them
/// every slot: the abilities it restores were not flipped in its entries.
#[test]
fn a_chars_rebuilt_from_zero_owes_every_slot() {
    let (mut w, _) = World::board();
    let bf = zone::battlefield(N);
    let r = w.create(REMOVER, bf);
    w.settle();
    assert!(w.equals_rebuild());
    w.move_to(r, zone::graveyard(0));
    // Wipe `chars` and its generation (view 1): the next refresh is full.
    w.d.chars.fill(0);
    let at = 4 * (64 + ViewId::Chars as usize);
    w.d.generations[at..at + 4].fill(0);
    assert!(rebuilt(w.retested(ViewId::TrigIndex)));
    assert!(w.equals_rebuild());
}
