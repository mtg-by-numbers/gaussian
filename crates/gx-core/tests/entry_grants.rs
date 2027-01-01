//! Entering-counter grants from permanents already on the battlefield
//! (CR 614.1c, 614.12, 122.6, 702.26b, 708.2): two objects entering in one
//! batch each count only permanents already on the battlefield before the
//! batch (neither counts the other), fixed and scaling grants, tokens,
//! own-entry composition, phased-out and face-down exclusions, and merged
//! addition across sources. Every engine call runs armed and allocates nothing.
gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::act::{self, Acted};
use gx_prog::enter::{Entry, Grant};
use gx_prog::filter::Subtypes;
use gx_state::event::{EmitStore, Event, emit::CREATE_TOKEN};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::{Buffer, PullCx, Source, ViewId, Work};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

const SUB_ANGEL: u16 = 1;
const SUB_HUMAN: u16 = 2;

const FONT_SERAPH: u16 = 401;
const DAWN_ANGEL: u16 = 402;
const PLAIN_SQUIRE: u16 = 403;
const FIXED_BEACON: u16 = 404;
const RELIC_FORGE: u16 = 405;
const OWN_COUNTER_ANGEL: u16 = 406;
const HUGE_GRANT: u16 = 407;
const DEFENSE_GRANT: u16 = 408;

const FONT_GRANTS: [Grant; 1] = [Grant {
    types_any: 0,
    subtype: SUB_ANGEL,
    counter: counter::PLUS_ONE,
    n: 1,
    per_types: 0,
    per_subtype: SUB_ANGEL,
    flags: 0,
    ..Grant::NONE
}];

const FIXED_GRANTS: [Grant; 1] = [Grant {
    types_any: CREATURE,
    subtype: 0,
    counter: counter::PLUS_ONE,
    n: 2,
    per_types: 0,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

const RELIC_PER_GRANTS: [Grant; 1] = [Grant {
    types_any: ARTIFACT,
    subtype: 0,
    counter: counter::PLUS_ONE,
    n: 1,
    per_types: ARTIFACT,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

const HUGE_GRANTS: [Grant; 1] = [Grant {
    types_any: 0,
    subtype: SUB_ANGEL,
    counter: counter::PLUS_ONE,
    n: 200,
    per_types: 0,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

const DEFENSE_GRANTS: [Grant; 1] = [Grant {
    types_any: 0,
    subtype: SUB_ANGEL,
    counter: counter::DEFENSE,
    n: 3,
    per_types: 0,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

struct Book {
    grants_enabled: bool,
}

impl Default for Book {
    fn default() -> Self {
        Self {
            grants_enabled: true,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            RELIC_FORGE => ARTIFACT,
            _ => CREATURE,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        match card {
            FONT_SERAPH | DAWN_ANGEL | OWN_COUNTER_ANGEL => [SUB_ANGEL, 0, 0, 0, 0, 0],
            PLAIN_SQUIRE => [SUB_HUMAN, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _face: u8) -> Entry {
        if card == OWN_COUNTER_ANGEL {
            Entry {
                flags: 0,
                counters: [(counter::PLUS_ONE, 2), (0, 0)],
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn has_entry_grants(&self) -> bool {
        self.grants_enabled
    }
    fn entry_grants(&self, card: u16, _face: u8) -> &[Grant] {
        match card {
            FONT_SERAPH => &FONT_GRANTS,
            FIXED_BEACON => &FIXED_GRANTS,
            RELIC_FORGE => &RELIC_PER_GRANTS,
            HUGE_GRANT => &HUGE_GRANTS,
            DEFENSE_GRANT => &DEFENSE_GRANTS,
            _ => &[],
        }
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: 0,
            chain_hash: 0,
        }
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn new_world() -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let g = Box::new(St::EMPTY);
    let d = Box::new(Dv::ZERO);
    let x = Box::new(Scratch::ZERO);
    (g, d, x)
}

fn put(g: &mut St, d: &mut Dv, seat: u8, zone_id: u8, card: u16) -> ObjRef {
    let slot = {
        let r = g.regions();
        (0..r.slots.len())
            .find(|&i| zone::bit(r.free, i))
            .expect("free slot")
    };
    let ev = Event::zone_move(
        0,
        slot as u32 | u32::from(card) << 16,
        pack_dest(zone_id, Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    let mut log = NoLog;
    gx_state::event::emit::<Full, _, _>(g, d, &mut log, &ev, &[]).expect("put")
}

fn free_slot(g: &mut St, after: usize) -> usize {
    let r = g.regions();
    (after..r.slots.len())
        .find(|&i| zone::bit(r.free, i))
        .expect("free slot")
}

fn counters_of(g: &St, slot: usize, id: u8) -> u32 {
    let f = g.facts();
    counters_in(f.counter_spill, &f.slots[slot], id)
}

fn run_batch(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &dyn Program, events: &[Event]) {
    let _arm = gx_alloc::check::arm();
    let mut pcx = PullCx {
        prog,
        work: Work::work(x),
    };
    let mut log = NoLog;
    let res =
        act::act::<Full, _, _>(g, d, &mut log, &mut pcx, events, &[], &[]).expect("act succeeds");
    assert!(matches!(res, Acted::Done { .. }));
}

#[test]
fn two_angels_entering_in_one_batch_do_not_count_each_other() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);

    // Seat 0 already controls one Angel (Font Seraph) on the battlefield.
    put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    let a1 = put(&mut g, &mut d, 0, hand0, DAWN_ANGEL);
    let a2 = put(&mut g, &mut d, 0, hand0, DAWN_ANGEL);

    // Move both Dawn Angels onto the battlefield in a single batch (CR 614.12).
    let batch = [
        Event::zone_move(0, a1.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
        Event::zone_move(0, a2.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
    ];
    run_batch(&mut g, &mut d, &mut w, &book, &batch);

    assert_eq!(counters_of(&g, usize::from(a1.slot), counter::PLUS_ONE), 1);
    assert_eq!(counters_of(&g, usize::from(a2.slot), counter::PLUS_ONE), 1);
}

#[test]
fn two_angel_tokens_created_in_one_batch_do_not_count_each_other() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);

    // Seat 0 controls Font Seraph and one Dawn Angel (2 Angels already there).
    put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    put(&mut g, &mut d, 0, bf, DAWN_ANGEL);

    let s1 = free_slot(&mut g, 0);
    let s2 = free_slot(&mut g, s1 + 1);
    let mk = |s: usize| {
        Event::zone_move(
            0,
            s as u32 | u32::from(DAWN_ANGEL) << 16,
            pack_dest(bf, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(DAWN_ANGEL))
        .with_flags(CREATE_TOKEN)
    };
    let batch = [mk(s1), mk(s2)];
    run_batch(&mut g, &mut d, &mut w, &book, &batch);

    // Each token counts only the 2 Angels already on the battlefield, not each other.
    assert_eq!(counters_of(&g, s1, counter::PLUS_ONE), 2);
    assert_eq!(counters_of(&g, s2, counter::PLUS_ONE), 2);
}

#[test]
fn fixed_grant_own_entry_two_kinds_and_merged_addition() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);

    put(&mut g, &mut d, 0, bf, FIXED_BEACON);
    put(&mut g, &mut d, 0, bf, DEFENSE_GRANT);
    put(&mut g, &mut d, 0, bf, HUGE_GRANT);
    put(&mut g, &mut d, 0, bf, HUGE_GRANT);

    // OWN_COUNTER_ANGEL has 2 own +1/+1 counters, plus fixed +2 and 2*200
    // granted +1/+1 counters, merged into one row (CR 122.6, 616.1), plus 3
    // granted defense counters.
    let a = put(&mut g, &mut d, 0, hand0, OWN_COUNTER_ANGEL);
    let ev = Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    run_batch(&mut g, &mut d, &mut w, &book, &[ev]);

    // 2 own + 2 + 200 + 200 granted = 404 (u16 accumulator: nothing lost).
    assert_eq!(counters_of(&g, usize::from(a.slot), counter::PLUS_ONE), 404);
    assert_eq!(counters_of(&g, usize::from(a.slot), counter::DEFENSE), 3);
}

#[test]
fn face_down_and_phased_out_exclusions_and_types_filter() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book::default();
    let bf = zone::battlefield(4);
    let stack = zone::stack(4);
    let hand0 = zone::hand(0);

    // Face-down Font Seraph grants nothing (CR 708.2), phased-out Font Seraph grants nothing (702.26b).
    let fd_src = put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    let po_src = put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    g.regions().slots[usize::from(fd_src.slot)].status |= status::FACE_DOWN;
    g.regions().slots[usize::from(po_src.slot)].status |= status::PHASED_OUT;

    let a1 = put(&mut g, &mut d, 0, hand0, DAWN_ANGEL);
    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            a1.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Effect,
        )],
    );
    assert_eq!(counters_of(&g, usize::from(a1.slot), counter::PLUS_ONE), 0);

    // A face-down entering spell from the stack is a 2/2 creature with no
    // subtypes (CR 708.2a): it meets no Angel (subtype) grant. Creature and
    // untyped grants do apply to it (entry_grants_face_down.rs).
    put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    let fd_spell = put(&mut g, &mut d, 0, stack, DAWN_ANGEL);
    g.regions().slots[usize::from(fd_spell.slot)].status |= status::FACE_DOWN;
    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            fd_spell.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Resolve,
        )],
    );
    assert_eq!(
        counters_of(&g, usize::from(fd_spell.slot), counter::PLUS_ONE),
        0
    );

    // types_any + per_types grant: RELIC_FORGE grants 1 per artifact to entering artifacts.
    put(&mut g, &mut d, 0, bf, RELIC_FORGE);
    let art = put(&mut g, &mut d, 0, hand0, RELIC_FORGE);
    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            art.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Effect,
        )],
    );
    assert_eq!(counters_of(&g, usize::from(art.slot), counter::PLUS_ONE), 1);
}

#[test]
fn disabled_has_entry_grants_skips_grants() {
    let (mut g, mut d, mut w) = new_world();
    let book = Book {
        grants_enabled: false,
    };
    let bf = zone::battlefield(4);
    let hand0 = zone::hand(0);

    put(&mut g, &mut d, 0, bf, FONT_SERAPH);
    let a = put(&mut g, &mut d, 0, hand0, DAWN_ANGEL);
    run_batch(
        &mut g,
        &mut d,
        &mut w,
        &book,
        &[Event::zone_move(
            0,
            a.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Effect,
        )],
    );
    assert_eq!(counters_of(&g, usize::from(a.slot), counter::PLUS_ONE), 0);

    // Ensure Chars view still pulls cleanly after the fast path.
    let mut pcx = PullCx {
        prog: &book,
        work: Work::work(&mut *w),
    };
    pcx.pull(&*g, &mut *d, ViewId::Chars).expect("chars pull");
    assert!(d.view().chars.len() >= 48);
}
