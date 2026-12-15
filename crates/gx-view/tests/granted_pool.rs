//! The granted-ability pool's compare and rewrite (CR 113.10, 113.10b, 113.10c,
//! 613.1f); design: [06-layers.md](../../../docs/hld/06-layers.md). Red first:
//! `chars::records_read` did not exist, so this file failed to compile.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::spell::{On, Spell, Trigger, this};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, DeriveError, ViewId};

const CARD_BEAR: u16 = 1;
const CARD_AURA_GRANT: u16 = 2; // the enchanted creature has routine 200's trigger
const CARD_AURA_HUSH: u16 = 3; // the enchanted creature loses all abilities
const CARD_BANNER: u16 = 4; // every creature has routine 200's trigger
const CARD_BANNER_SIX: u16 = 5; // four of routine 200's, then two of 201's

const R_TRIG: u16 = 200;
const R_TRIG_B: u16 = 201;
const R_GRANT: u16 = 30;
const R_HUSH: u16 = 31;
const R_BANNER: u16 = 32;
const R_BANNER_SIX: u16 = 33;

const fn part(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op,
        arg,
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

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}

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
            CARD_AURA_GRANT => &const { st(R_GRANT, 1) },
            CARD_AURA_HUSH => &const { st(R_HUSH, 1) },
            CARD_BANNER => &const { st(R_BANNER, 1) },
            CARD_BANNER_SIX => &const { st(R_BANNER_SIX, 6) },
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let grant = |r: u16, f| part(Op::GrantTrigger, u64::from(r), f);
        Some(match (routine, i) {
            (R_GRANT, 0) => grant(R_TRIG, Filter::ATTACHED),
            (R_HUSH, 0) => part(Op::RemoveAll, 0, Filter::ATTACHED),
            (R_BANNER, 0) => grant(R_TRIG, ALL_CREATURES),
            (R_BANNER_SIX, 0..=3) => grant(R_TRIG, ALL_CREATURES),
            (R_BANNER_SIX, 4..=5) => grant(R_TRIG_B, ALL_CREATURES),
            _ => return None,
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == R_TRIG || routine == R_TRIG_B).then_some(Trigger {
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

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

/// The helpers of one layout: the same board code at four and at eight seats.
macro_rules! kit {
    ($m:ident, $n:ident, $seats:expr) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$n::Scratch;
            use gx_state::store::$n::{Derived as Dv, S, Store as St};

            pub(super) struct Board {
                pub g: Box<St>,
                pub d: Box<Dv>,
                pub w: Box<Scratch>,
            }

            #[allow(dead_code)]
            impl Board {
                pub fn new() -> Self {
                    Self {
                        g: Box::new(St::EMPTY),
                        d: Box::new(Dv::ZERO),
                        w: Box::new(Scratch::ZERO),
                    }
                }

                pub fn create(&mut self, slot: u32, card: u16) -> ObjRef {
                    let ev = Event::zone_move(
                        0,
                        slot,
                        pack_dest(zone::battlefield($seats), Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b(u32::from(card));
                    emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
                        .expect("create")
                }

                pub fn attach(&mut self, a: ObjRef, b: ObjRef) {
                    let ev = Event::new(K::Attach, 0)
                        .with_a(a.to_u32())
                        .with_b(b.to_u32());
                    emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
                        .expect("attach");
                }

                pub fn counter(&mut self, o: ObjRef) {
                    let ev = Event::new(K::AddCounters, 0)
                        .with_seat(gx_state::event::SEAT_NONE)
                        .with_a(o.to_u32())
                        .with_c(1 | (1 << 8));
                    emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
                        .expect("counter");
                }

                pub fn pull(&mut self) -> Result<(), DeriveError> {
                    for v in TOP {
                        derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v)?;
                    }
                    Ok(())
                }

                /// Slot `si`'s routines in pool order.
                pub fn routines(&self, si: usize) -> Vec<u16> {
                    let e = chars::get(&self.d.view(), si).expect("entry");
                    let (mut at, mut left) = (usize::from(e.spill), usize::from(e.granted));
                    let mut out = Vec::new();
                    while left != 0 && at != 0 {
                        let b = &self.d.chars_spill[16 * at..16 * at + 16];
                        let k = usize::from(b[3]);
                        for j in 0..k.min(left) {
                            out.push(u16::from_le_bytes([b[4 + 2 * j], b[5 + 2 * j]]));
                        }
                        left = left.saturating_sub(k);
                        at = usize::from(u16::from_le_bytes([b[0], b[1]]));
                    }
                    out
                }

                pub fn gen_of(&self, si: usize) -> u16 {
                    chars::get(&self.d.view(), si).expect("entry").r#gen
                }

                /// Whether a full rebuild gives the same `chars_spill` and list heads.
                pub fn same_as_rebuild(&mut self) -> bool {
                    let mut full = Box::new(Dv::ZERO);
                    for v in TOP {
                        derive::pull(&*self.g, &mut *full, &Prog, &mut *self.w, v).expect("pull");
                    }
                    let head = |d: &Dv, s| chars::get(&d.view(), s).map(|e| (e.spill, e.granted));
                    self.d.chars_spill == full.chars_spill
                        && (0..S).all(|s| head(&self.d, s) == head(&full, s))
                }
            }
        }
    };
}

kit!(four, n4, 4);
kit!(eight, n8, 8);

/// CR 613.1f, 613.7: two parts that both grant to the same three objects record
/// part by part, so the records of the objects interleave; each object still
/// lists its own in walk order, and a later walk keeps them.
#[test]
fn many_parts_that_grant_to_the_same_objects_keep_each_objects_order() {
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    b.create(1, CARD_BANNER_SIX);
    let bears = [2, 3, 4].map(|s| b.create(s, CARD_BEAR));
    b.pull().expect("pull");
    let want = [R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG_B, R_TRIG_B];
    for o in bears {
        assert_eq!(b.routines(usize::from(o.slot)), want);
    }
    assert!(b.same_as_rebuild());

    // A later object: its records come after the others' in the table.
    let late = b.create(5, CARD_BEAR);
    b.counter(bears[1]);
    b.pull().expect("pull");
    assert_eq!(b.routines(usize::from(late.slot)), want);
    assert!(b.same_as_rebuild());
}

/// CR 113.10b: an object that lost all abilities between two that kept theirs
/// loses only its own list; the others' bytes and `gen` stay.
#[test]
fn a_lost_list_between_kept_ones_is_seen() {
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    let bears = [1, 2, 3].map(|s| b.create(s, CARD_BEAR));
    b.pull().expect("pull");
    let slots = bears.map(|o| usize::from(o.slot));
    let gens = slots.map(|s| b.gen_of(s));
    let hush = b.create(4, CARD_AURA_HUSH);
    b.attach(hush, bears[1]);
    b.pull().expect("pull");
    assert_eq!(b.routines(slots[0]), [R_TRIG]);
    assert!(b.routines(slots[1]).is_empty(), "the middle one lost its list");
    assert_eq!(b.routines(slots[2]), [R_TRIG]);
    assert_ne!(b.gen_of(slots[1]), gens[1], "its list changed");
    assert_eq!(b.gen_of(slots[0]), gens[0], "a list that stayed keeps its gen");
    assert_eq!(b.gen_of(slots[2]), gens[2]);
    assert!(b.same_as_rebuild());
}

/// CR 113.10c: a grant applied after a removal stays, while the grants before
/// the removal are gone; the objects beside it keep what they had.
#[test]
fn a_grant_after_a_removal_stays() {
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    let bears = [1, 2, 3].map(|s| b.create(s, CARD_BEAR));
    let hush = b.create(4, CARD_AURA_HUSH);
    b.attach(hush, bears[1]);
    b.pull().expect("pull");
    let slots = bears.map(|o| usize::from(o.slot));
    assert!(b.routines(slots[1]).is_empty());
    let grant = b.create(5, CARD_AURA_GRANT);
    b.attach(grant, bears[1]);
    b.pull().expect("pull");
    assert_eq!(b.routines(slots[0]), [R_TRIG]);
    assert_eq!(b.routines(slots[1]), [R_TRIG], "only the later grant");
    assert_eq!(b.routines(slots[2]), [R_TRIG]);
    assert!(b.same_as_rebuild());
}

/// Records one commit reads: `n` objects with one routine each, one list grows.
#[cfg(debug_assertions)]
fn reads_for(n: u32) -> usize {
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    let bears: Vec<_> = (0..n).map(|s| b.create(1 + s, CARD_BEAR)).collect();
    b.pull().expect("pull");
    let aura = b.create(1 + n, CARD_AURA_GRANT);
    b.attach(aura, bears[n as usize / 2]);
    let before = chars::records_read();
    b.pull().expect("pull");
    assert!(b.same_as_rebuild());
    chars::records_read() - before
}

/// The compare and the rewrite read each record a bounded number of times, so
/// twice the objects and records is about twice the reads, not four times.
#[test]
#[cfg(debug_assertions)]
fn the_compare_is_linear_in_the_records() {
    gx_alloc::alone!();
    let (small, large) = (reads_for(20), reads_for(40));
    assert!(small >= 20, "the commit read the records: {small}");
    assert!(large < 3 * small, "{small} reads for 20 objects, {large} for 40");
}

/// The table filled to its last word at eight seats: 639 records, nine to an
/// object, parts of four sources interleaved. The pool is written, in order.
#[test]
fn a_table_filled_to_its_last_word_at_eight_seats() {
    let mut b = eight::Board::new();
    for s in 0..3 {
        b.create(s, CARD_BANNER);
    }
    b.create(3, CARD_BANNER_SIX);
    let objects = (gx_state::scratch::n8::S as u32 / 2 - 1) / 9;
    assert_eq!(objects * 9, gx_state::scratch::n8::S as u32 / 2 - 1);
    let bears: Vec<_> = (0..objects).map(|k| b.create(4 + k, CARD_BEAR)).collect();
    b.pull().expect("a table filled to its last word is no stall");
    let want = [R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG_B, R_TRIG_B];
    for o in &bears {
        assert_eq!(b.routines(usize::from(o.slot)), want);
    }
    assert!(b.same_as_rebuild());
}

/// CR 113.10, 613.1f: the grants a game holds are bounded by the pool, those a
/// walk records by the table. 300 creatures hold one grant each (301 of the
/// pool's 320 entries are free after the first walk); 25 more arrive through a
/// walk of 25 creatures. The walk used to stage the 300 beside its own 25 and
/// stall on the 320th record, though the pool had 20 entries to spare.
#[test]
fn a_small_walk_does_not_stage_the_grants_of_the_board() {
    let held = gx_state::store::n4::S as u32 / 2 - 20;
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    let bears: Vec<_> = (0..held).map(|k| b.create(1 + k, CARD_BEAR)).collect();
    chars::pull(&*b.g, &mut *b.d, &Prog, &mut *b.w).expect("the first walk");
    for (k, bear) in bears.iter().take(25).enumerate() {
        let aura = b.create(1 + held + k as u32, CARD_AURA_GRANT);
        b.attach(aura, *bear);
    }
    let r = chars::pull(&*b.g, &mut *b.d, &Prog, &mut *b.w);
    assert_eq!(r.err(), None, "a walk of 25 creatures records 25 grants");
    assert_eq!(b.routines(1), [R_TRIG, R_TRIG]);
    assert_eq!(b.routines(25), [R_TRIG, R_TRIG]);
    assert_eq!(b.routines(26), [R_TRIG]);
    assert_eq!(b.routines(held as usize), [R_TRIG]);
}

/// A chain that gains an entry moves every later chain up, one that loses an
/// entry moves them down, and a chain of R between two that stay is written
/// in its place; each time the pool is a rebuild's, byte for byte.
#[test]
fn chains_outside_the_walk_move_with_the_pool() {
    let mut b = four::Board::new();
    b.create(0, CARD_BANNER);
    let bears: Vec<_> = (0..40).map(|k| b.create(1 + k, CARD_BEAR)).collect();
    b.pull().expect("pull");
    // Six more grants on the second creature: its chain needs a second entry.
    let auras: Vec<_> = (0..6).map(|k| b.create(50 + k, CARD_AURA_GRANT)).collect();
    for a in &auras {
        b.attach(*a, bears[1]);
    }
    b.pull().expect("grow");
    assert_eq!(b.routines(2), [R_TRIG; 7]);
    for s in [1, 3, 40] {
        assert_eq!(b.routines(s), [R_TRIG], "slot {s} after the move up");
    }
    assert!(b.same_as_rebuild(), "grown");
    // One of the six leaves with its grant; the chain keeps two entries.
    let hush = b.create(60, CARD_AURA_HUSH);
    b.attach(hush, bears[0]);
    b.pull().expect("a list lost");
    assert!(b.routines(1).is_empty());
    assert!(b.same_as_rebuild(), "a head list lost");
    let hush = b.create(61, CARD_AURA_HUSH);
    b.attach(hush, bears[1]);
    b.pull().expect("shrink by two entries");
    assert!(b.routines(2).is_empty());
    for s in [3, 40] {
        assert_eq!(b.routines(s), [R_TRIG], "slot {s} after the move down");
    }
    assert!(b.same_as_rebuild(), "shrunk");
}

/// CR 113.10, 613.1f: one walk may record as many grants as the pool holds. A
/// banner of six parts gives each of `n` creatures six routines: 600 records at
/// 100 creatures, more than the old table's 319, and 720 at 120, more than the
/// key array of the sort. Each creature's six stay in order.
#[test]
fn a_full_walk_records_as_many_grants_as_the_pool_holds() {
    for n in [100u32, 120] {
        let mut b = four::Board::new();
        b.create(0, CARD_BANNER_SIX);
        for k in 0..n {
            b.create(1 + k, CARD_BEAR);
        }
        // The `chars` view alone: the trigger index holds S/2 entries, its own bound.
        chars::pull(&*b.g, &mut *b.d, &Prog, &mut *b.w)
            .unwrap_or_else(|e| panic!("a walk of {} records: {e:?}", 6 * n));
        let want = [R_TRIG, R_TRIG, R_TRIG, R_TRIG, R_TRIG_B, R_TRIG_B];
        for slot in 1..=n as usize {
            assert_eq!(b.routines(slot), want, "slot {slot}");
        }
    }
}
