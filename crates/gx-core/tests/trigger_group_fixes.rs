//! Regression tests for review #1042 findings 1, 3, and 4:
//! - Finding 1: a `RealBook`-shaped `Program` (forwarding `TriggerRow` fields
//!   without overriding `Program::trigger_batch`) executes batch triggers once
//!   per batch and reads the full event group.
//! - Finding 3: a batch trigger that does not read `ObjSet::EventGroup` collects
//!   no members and handles 33+ deaths with zero pool use; a group-reading batch
//!   trigger keeps all 32 members, and one of 33 is a counted stall (#6998).
//! - Finding 4: `GET OWNER` on a departed object returns `None` (dead register)
//!   for non-batch triggers, and returns the owner only for event-group members.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::{Filter, MAX_WORDS};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_core::trigger::TrigError;
use gx_state::event::{EmitError, EmitStore, Event};
use gx_state::journal::{Capacity, CapacityExceeded, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const VOLE: u16 = 10;
const REAL_BATCH_GROUP: u16 = 20;
const REAL_BATCH_PLAIN: u16 = 21;
const NON_BATCH_OWNER: u16 = 22;
const GROUP_OWNER: u16 = 23;
const DECK: [u16; 30] = [FILL; 30];

const RT_REAL_BATCH_GROUP: u16 = 0x6001;
const RT_REAL_BATCH_PLAIN: u16 = 0x6002;
const RT_NON_BATCH_OWNER: u16 = 0x5001;
const RT_GROUP_OWNER: u16 = 0x5002;

/// Mimics `gx-bench::real::RealBook::trigger_row`: forwards `Trigger` fields
/// (`on, seat, this, filter, ops, consts, regs, targets`) verbatim and does NOT
/// override `Program::trigger_batch` for the real-card rows.
struct RealLikeBook {
    batch_group_ops: [Instr; 4],
    batch_plain_ops: [Instr; 4],
    non_batch_owner_ops: [Instr; 6],
    group_owner_ops: [Instr; 8],
    group_consts: [u32; MAX_WORDS],
    group_consts_len: usize,
}

impl RealLikeBook {
    fn new() -> Self {
        let mut batch_group_ops = [Instr::ZERO; 4];
        assemble(
            "COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut batch_group_ops,
        )
        .expect("batch_group_ops");

        let mut batch_plain_ops = [Instr::ZERO; 4];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut batch_plain_ops)
            .expect("batch_plain_ops");

        // Non-batch dies trigger reading GET OWNER of its own departed source
        // (CR 603.10a, 608.2h; #1458 item 19): yields owner seat (0..3), adds
        // 1 and gains life.
        let mut non_batch_owner_ops = [Instr::ZERO; 6];
        assemble(
            "GET r0, ctx.self, #5\nADD r0, r0, #1\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut non_batch_owner_ops,
        )
        .expect("non_batch_owner_ops");

        // Batch dies trigger reading GET OWNER of each departed group member.
        let mut group_owner_ops = [Instr::ZERO; 8];
        assemble(
            "LOAD r1, #0\nFOR_EACH_OBJ r0, #0, #6\nGET r2, r0, #5\n\
             ADD r2, r2, #1\nADD r1, r1, r2\nNEXT #1\nGAIN_LIFE ctx.controller, r1\nRET",
            &mut group_owner_ops,
        )
        .expect("group_owner_ops");

        let mut group_consts = [0u32; MAX_WORDS];
        let group_consts_len = Filter::EVENT_GROUP.encode(&mut group_consts);

        Self {
            batch_group_ops,
            batch_plain_ops,
            non_batch_owner_ops,
            group_owner_ops,
            group_consts,
            group_consts_len,
        }
    }

    fn consts(&self) -> &[u32] {
        &self.group_consts[..self.group_consts_len]
    }
}

impl Program for RealLikeBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            VOLE | NON_BATCH_OWNER => (CREATURE, 2, 2),
            REAL_BATCH_GROUP | REAL_BATCH_PLAIN | GROUP_OWNER => (ENCHANTMENT, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            REAL_BATCH_GROUP => Some(Trigger {
                on: On::Die,
                seat: seat::ANY,
                this: this::ANY | this::BATCH | this::GROUP,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.batch_group_ops,
                    consts: self.consts(),
                    routine: RT_REAL_BATCH_GROUP,
                    regs: 1,
                    ..Spell::EMPTY
                },
            }),
            REAL_BATCH_PLAIN => Some(Trigger {
                on: On::Die,
                seat: seat::ANY,
                this: this::ANY | this::BATCH,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.batch_plain_ops,
                    routine: RT_REAL_BATCH_PLAIN,
                    regs: 0,
                    ..Spell::EMPTY
                },
            }),
            NON_BATCH_OWNER => Some(Trigger {
                on: On::Die,
                seat: seat::ANY,
                this: this::SOURCE,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.non_batch_owner_ops,
                    routine: RT_NON_BATCH_OWNER,
                    regs: 1,
                    ..Spell::EMPTY
                },
            }),
            GROUP_OWNER => Some(Trigger {
                on: On::Die,
                seat: seat::ANY,
                this: this::ANY | this::BATCH | this::GROUP,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.group_owner_ops,
                    consts: self.consts(),
                    routine: RT_GROUP_OWNER,
                    regs: 3,
                    ..Spell::EMPTY
                },
            }),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_REAL_BATCH_GROUP => self.trigger(REAL_BATCH_GROUP, 0, 0),
            RT_REAL_BATCH_PLAIN => self.trigger(REAL_BATCH_PLAIN, 0, 0),
            RT_NON_BATCH_OWNER => self.trigger(NON_BATCH_OWNER, 0, 0),
            RT_GROUP_OWNER => self.trigger(GROUP_OWNER, 0, 0),
            _ => None,
        }
    }
    // Intentionally does NOT override `trigger_batch`: mirrors `RealBook`.
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a RealLikeBook,
}

impl<'a> World<'a> {
    fn new(seed: u64, book: &'a RealLikeBook) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self { g, d, x, book }
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            0,
        )
        .expect("apply")
        {
            Outcome::Decision(d) => d,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn main1(&mut self) -> (u8, u8) {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit");
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = u32::from(card) | (u32::from(owner) << 24);
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(b);
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn destroy_all(&mut self, objs: &[ObjRef]) {
        self.try_destroy_all(objs).expect("destroy_all");
    }

    fn try_destroy_all(&mut self, objs: &[ObjRef]) -> Result<(), act::ActError> {
        let mut evs = [Event::ZERO; 40];
        for (i, &o) in objs.iter().enumerate() {
            let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
            evs[i] = Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::graveyard(owner), Pos::Top),
                Cause::Destroy,
            );
        }
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut pcx,
            &evs[..objs.len()],
            &[],
            &[],
        )
        .map(|_| ())
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn resolve_all(&mut self) {
        let Outcome::Decision(mut d) = step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..32 {
            d = self.apply_zero(d.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return;
            }
        }
        panic!("stack did not drain");
    }

    fn pools_empty(&self) -> (bool, bool, bool) {
        let targets = (0..self.g.targets.len()).all(|i| zone::bit(&self.g.targets_free, i));
        let choices = (0..self.g.choices.len()).all(|i| zone::bit(&self.g.choices_free, i));
        let lki = (0..self.g.lki.len()).all(|i| zone::bit(&self.g.lki_free, i));
        (targets, choices, lki)
    }
}

/// Finding 1: a `RealBook`-shaped `Program` (without `trigger_batch` override)
/// carries `BATCH` and `GROUP` through `Trigger.this`, firing once for 3 deaths
/// and reading all 3 event-group members.
#[test]
fn real_book_shaped_program_fires_once_and_reads_event_group() {
    let book = RealLikeBook::new();
    let mut w = World::new(101, &book);
    let (s0, s1) = w.main1();
    w.spawn(s0, REAL_BATCH_GROUP);
    let a = w.spawn(s1, VOLE);
    let b = w.spawn(s1, VOLE);
    let c = w.spawn(s1, VOLE);

    w.destroy_all(&[a, b, c]);
    assert_eq!(w.pending_count(), 1, "batch trigger must fire once");
    w.resolve_all();
    assert_eq!(w.g.seats[usize::from(s0)].life, 23, "counted all 3 members");
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// Finding 3 (part 1): a batch trigger whose routine never reads `EventGroup`
/// collects no members, touches no `targets` pool, and survives a 33-death wipe.
#[test]
fn non_group_batch_watcher_survives_33_deaths_with_no_group_pool_use() {
    let book = RealLikeBook::new();
    let mut w = World::new(102, &book);
    let (s0, s1) = w.main1();
    w.spawn(s0, REAL_BATCH_PLAIN);
    let mut victims = [ObjRef::NONE; 33];
    for v in &mut victims {
        *v = w.spawn(s1, VOLE);
    }

    w.destroy_all(&victims);
    assert_eq!(w.pending_count(), 1);
    assert!(
        w.pools_empty().0,
        "non-group batch must not allocate targets pool"
    );
    w.resolve_all();
    assert_eq!(w.g.seats[usize::from(s0)].life, 21);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// Finding 3 (part 2): the group of a wipe holds every creature that died (CR 603.2c).
/// One `targets` run holds 32 members, so a wipe of 33 is a counted stall that leaves
/// the store as it was, never a short group. When #6998 lets a group be larger, the
/// second half asserts 33.
#[test]
fn a_group_reading_batch_watcher_reads_32_deaths_and_stalls_on_33() {
    let book = RealLikeBook::new();
    let mut w = World::new(103, &book);
    let (s0, s1) = w.main1();
    w.spawn(s0, REAL_BATCH_GROUP);
    let mut victims = [ObjRef::NONE; 33];
    for v in &mut victims {
        *v = w.spawn(s1, VOLE);
    }

    let err = w.try_destroy_all(&victims).expect_err("33 members (#6998)");
    let full = CapacityExceeded {
        what: Capacity::Pool,
        need: 33,
        free: 32,
    };
    assert_eq!(
        err,
        act::ActError::Trigger(TrigError::Emit(EmitError::Capacity(full)))
    );
    assert_eq!(w.pending_count(), 0);
    assert_eq!(w.pools_empty(), (true, true, true));

    w.destroy_all(&victims[..32]);
    assert_eq!(w.pending_count(), 1);
    w.resolve_all();
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 32);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// `GET OWNER` on a departed triggered-ability source reads its held
/// `source_lki` row (CR 603.10a, 608.2h; #1458 item 19, superseding #1042's
/// group-only scoping), and `GET OWNER` on a departed event-group member reads
/// its held LKI owner.
#[test]
fn get_owner_on_departed_object_reads_source_and_group_lki() {
    let book = RealLikeBook::new();

    // Non-batch trigger whose source died: GET OWNER reads top_source_lki_row.
    let mut w = World::new(104, &book);
    let (s0, _) = w.main1();
    let src = w.spawn(s0, NON_BATCH_OWNER);
    w.destroy_all(&[src]);
    assert_eq!(w.pending_count(), 1);
    w.resolve_all();
    assert_eq!(
        w.g.seats[usize::from(s0)].life,
        20 + i32::from(s0) + 1,
        "non-batch GET OWNER on departed source reads held source_lki owner"
    );

    // Batch trigger reading GET OWNER of departed group members: returns owner seat.
    let mut w2 = World::new(105, &book);
    let (s0, s1) = w2.main1();
    w2.spawn(s0, GROUP_OWNER);
    let a = w2.spawn(s1, VOLE);
    let b = w2.spawn(s1, VOLE);
    w2.destroy_all(&[a, b]);
    assert_eq!(w2.pending_count(), 1);
    w2.resolve_all();
    let want = 20 + 2 * (i32::from(s1) + 1);
    assert_eq!(w2.g.seats[usize::from(s0)].life, want);
    assert_eq!(w2.pools_empty(), (true, true, true));
}
