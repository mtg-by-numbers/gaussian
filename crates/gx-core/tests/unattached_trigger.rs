//! `On::Unattached` triggers on `EventKind::Unattach`, host-change
//! `EventKind::Attach`, and SBA 704.5n unattaching after host death, while
//! skipping unattached->attached and same-host no-op `Attach` (CR 603.10c,
//! 608.2h, 400.7, 702.26b).
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::{Filter, prop};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::NO_LKI;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{self, ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Invented stand-in cards (no card-type words in names).
const CARD_HOUND: u16 = 1;
const CARD_SPUR: u16 = 2;

const RT_SPUR_UNATTACHED: u16 = 21;

const DECK: [u16; 10] = [CARD_HOUND; 10];

struct Book {
    spur_ops: [Op; 8],
    spur_n: usize,
}

impl Book {
    fn new() -> Self {
        let text = format!(
            "GET r0, ctx.self, #{}\nDESTROY r0\nGAIN_LIFE ctx.controller, #2\nRET",
            prop::ATTACHED,
        );
        let mut spur_ops = [Op::ZERO; 8];
        let spur_n = assemble(&text, &mut spur_ops).expect("spur ops") + 1;
        Self { spur_ops, spur_n }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_HOUND => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CARD_SPUR => Face {
                types: types::ARTIFACT,
                attach: attach::EQUIPMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        if card != CARD_SPUR || i != 0 {
            return None;
        }
        Some(Trigger {
            on: On::Unattached,
            seat: seat::ANY,
            this: this::SOURCE,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.spur_ops[..self.spur_n],
                routine: RT_SPUR_UNATTACHED,
                regs: 1,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        if routine == RT_SPUR_UNATTACHED {
            self.trigger(CARD_SPUR, 0, 0)
        } else {
            None
        }
    }
}

struct World<'a, J: Journal, L: FullLog> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
    log: L,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self {
            g,
            d,
            x,
            book,
            log,
            _j: core::marker::PhantomData,
        }
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            0,
        )
        .expect("apply")
        {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    fn main1(&mut self) -> (u8, u8) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let Outcome::Decision(mut d) =
            step::<J, L, St, StoreRng>(&mut *self.g, &mut *self.d, &mut self.log, &mut env)
                .expect("step")
        else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<J, L, St>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut pcx,
            evs,
            &[],
            &[],
        )
        .map(|_| ())
    }

    fn spawn_bf(&mut self, owner: u8, card: u16) -> ObjRef {
        let bf = zone::battlefield(n4::N);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let ev = Event::zone_move(0, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        self.act_evs(&[ev]).expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn attach(&mut self, spur: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(spur.to_u32())
            .with_b(host.to_u32());
        self.act_evs(&[ev]).expect("attach");
    }

    fn unattach(&mut self, spur: ObjRef) {
        let ev = Event::new(K::Unattach, 0).with_a(spur.to_u32());
        self.act_evs(&[ev]).expect("unattach");
    }

    fn destroy(&mut self, obj: ObjRef) {
        let owner = self.g.slots[usize::from(obj.slot)].owner() as usize;
        let ev = Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        );
        self.act_evs(&[ev]).expect("destroy");
    }

    fn pending_count(&self) -> usize {
        (0..self.g.pending.len())
            .filter(|&i| !zone::bit(&self.g.pending_free, i))
            .count()
    }

    fn first_pending(&self) -> Pending {
        let i = (0..self.g.pending.len())
            .find(|&i| !zone::bit(&self.g.pending_free, i))
            .expect("pending row");
        self.g.pending[i]
    }

    fn stack_len(&self) -> usize {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(n4::N),
        )
        .len()
    }

    fn step_to_priority(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..32 {
            if d.kind == DecisionKind::Priority && self.pending_count() == 0 {
                return d;
            }
            d = self.apply_zero(d.tag);
        }
        panic!("did not reach priority");
    }

    fn drain_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..32 {
            dec = self.apply_zero(dec.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return dec;
            }
        }
        panic!("stack did not drain");
    }
}

/// CR 603.10c, 608.2h: `UNATTACH` fires `On::Unattached`, captures pre-batch
/// host LKI for the live Equipment, and destroys that former host at resolution;
/// unattached -> attached and same-host `Attach` do not trigger.
#[test]
fn unattach_and_host_change_attach_trigger_with_pre_batch_host_lki() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let (s0, _) = w.main1();
    let h1 = w.spawn_bf(s0, CARD_HOUND);
    let h2 = w.spawn_bf(s0, CARD_HOUND);
    let h4 = w.spawn_bf(s0, CARD_HOUND);
    let spur = w.spawn_bf(s0, CARD_SPUR);

    let armed = gx_alloc::check::arm();

    // 1. Attaching from unattached onto h1 must NOT trigger.
    w.attach(spur, h1);
    assert_eq!(w.pending_count(), 0);

    // 2. No-op attach to the same host h1 must NOT trigger.
    w.attach(spur, h1);
    assert_eq!(w.pending_count(), 0);

    // 3. UNATTACH triggers and captures h1 in Lki.attached.
    w.unattach(spur);
    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    assert_ne!(p.source_lki, NO_LKI);
    assert_eq!(w.g.lki[usize::from(p.source_lki)].attached, h1.to_u32());

    let dec = w.step_to_priority();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert!(store::resolve(w.g.regions().slots, spur).is_some());
    assert!(store::resolve(w.g.regions().slots, h1).is_none());
    assert_eq!(w.g.seats[usize::from(s0)].life, 22);

    // 4. Attaching from unattached onto h2 must NOT trigger.
    w.attach(spur, h2);
    assert_eq!(w.pending_count(), 0);

    // 5. Re-attaching from h2 onto h4 MUST trigger with Lki.attached == h2.
    w.attach(spur, h4);
    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    assert_ne!(p.source_lki, NO_LKI);
    assert_eq!(w.g.lki[usize::from(p.source_lki)].attached, h2.to_u32());

    let dec = w.step_to_priority();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    // h2 destroyed via pre-batch host LKI; h4 remains live and equipped.
    assert!(store::resolve(w.g.regions().slots, h2).is_none());
    assert!(store::resolve(w.g.regions().slots, h4).is_some());
    assert_eq!(w.g.slots[usize::from(spur.slot)].attached, h4.to_u32());
    assert_eq!(w.g.seats[usize::from(s0)].life, 24);
}

/// CR 603.10c, 704.5n: when a host dies and SBA 704.5n unattaches the
/// Equipment (whose `slot.attached` is stale), `On::Unattached` still triggers
/// and resolves without reading any later host.
#[test]
fn sba_host_death_unattaches_and_triggers() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(2, &book, ());
    let (s0, _) = w.main1();
    let h3 = w.spawn_bf(s0, CARD_HOUND);
    let h4 = w.spawn_bf(s0, CARD_HOUND);
    let spur = w.spawn_bf(s0, CARD_SPUR);
    w.attach(spur, h3);

    let armed = gx_alloc::check::arm();
    w.destroy(h3);
    assert_eq!(w.pending_count(), 0);

    // Passing priority triggers the SBA check (CR 704.3, 704.5n): SBA emits
    // K::Unattach on spur while its `slot.attached` is stale, which pends and
    // puts On::Unattached onto the stack.
    let dec = w.step_to_priority();
    let dec = w.apply_zero(dec.tag);
    assert_eq!(
        w.g.slots[usize::from(spur.slot)].attached,
        ObjRef::NONE.to_u32()
    );
    assert_eq!(w.stack_len(), 1);

    // Even if spur re-attaches to h4 before resolution, the SBA trigger must
    // NOT destroy h4 (its pre-batch host h3 was already gone).
    w.attach(spur, h4);
    assert_eq!(w.pending_count(), 0);

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    assert!(store::resolve(w.g.regions().slots, h3).is_none());
    assert!(store::resolve(w.g.regions().slots, h4).is_some());
    assert_eq!(w.g.seats[usize::from(s0)].life, 22);
}

/// CR 603.10c, 400.7, 702.26b: if the former host leaves or phases out before a
/// host-change `On::Unattached` trigger resolves, `GET #ATTACHED` yields none
/// instead of falling back to the Equipment's new host.
#[test]
fn host_change_former_host_gone_or_phased_out_does_not_hit_new_host() {
    let book = Book::new();
    // 1. Former host phases out in response.
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, _) = w.main1();
    let h2 = w.spawn_bf(s0, CARD_HOUND);
    let h4 = w.spawn_bf(s0, CARD_HOUND);
    let spur = w.spawn_bf(s0, CARD_SPUR);
    w.attach(spur, h2);

    let armed = gx_alloc::check::arm();
    w.attach(spur, h4);
    let dec = w.step_to_priority();
    assert_eq!(w.stack_len(), 1);
    w.act_evs(&[Event::new(K::PhaseOut, 0).with_a(h2.to_u32())])
        .expect("phase out h2");
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    assert!(store::resolve(w.g.regions().slots, h2).is_some());
    assert!(store::resolve(w.g.regions().slots, h4).is_some());
    assert_eq!(w.g.seats[usize::from(s0)].life, 22);
}
