//! Grouped ("one or more") and named `On::Unattached` triggers when one batch
//! holds two kinds of "becomes unattached" event: one trigger instance carries
//! every member (CR 603.2c), and a member still on the battlefield keeps its
//! pre-batch host for resolution (CR 603.10c, 608.2h).
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::trigger;
use gx_prog::filter::{Filter, MAX_WORDS, prop};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::NO_LKI;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Invented stand-in cards (no card-type words in names).
const CARD_HOUND: u16 = 1;
const CARD_SPUR: u16 = 2;
const CARD_WARDEN: u16 = 3;

const RT_WARDEN_UNATTACHED: u16 = 31;
const RT_NAMED_UNATTACHED: u16 = 32;

const DECK: [u16; 10] = [CARD_HOUND; 10];

struct Book {
    ops: [Op; 10],
    n: usize,
    consts: [u32; MAX_WORDS],
    named_ops: [Op; 6],
    named_n: usize,
}

impl Book {
    /// "Whenever one or more Equipment become unattached, for each of them,
    /// the controller of the permanent it was attached to gains 4 life."
    fn new() -> Self {
        let text = format!(
            "FOR_EACH_OBJ r0, #0, #5\nGET r1, r0, #{}\nGET r2, r1, #{}\nGAIN_LIFE r2, #4\nNEXT #0\nRET",
            prop::ATTACHED,
            prop::CONTROLLER,
        );
        let mut ops = [Op::ZERO; 10];
        let n = assemble(&text, &mut ops).expect("warden ops") + 1;
        let mut consts = [0u32; MAX_WORDS];
        let _ = Filter::EVENT_GROUP.encode(&mut consts);
        let named_text = format!("GET r1, ctx.event_a, #{}\nTAP r1\nRET", prop::ATTACHED);
        let mut named_ops = [Op::ZERO; 6];
        let named_n = assemble(&named_text, &mut named_ops).expect("named ops") + 1;
        Self {
            ops,
            n,
            consts,
            named_ops,
            named_n,
        }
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
            CARD_WARDEN => Face {
                types: types::ENCHANTMENT,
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
        if card != CARD_WARDEN || i != 0 {
            return None;
        }
        Some(Trigger {
            on: On::Unattached,
            seat: seat::ANY,
            this: this::ANY | this::BATCH | this::GROUP,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.ops[..self.n],
                consts: &self.consts,
                routine: RT_WARDEN_UNATTACHED,
                regs: 3,
                ..Spell::EMPTY
            },
        })
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        if routine == RT_WARDEN_UNATTACHED {
            self.trigger(CARD_WARDEN, 0, 0)
        } else if routine == RT_NAMED_UNATTACHED {
            Some(Trigger {
                on: On::Unattached,
                seat: seat::ANY,
                this: this::ANY,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.named_ops[..self.named_n],
                    routine: RT_NAMED_UNATTACHED,
                    regs: 2,
                    ..Spell::EMPTY
                },
            })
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

    /// The active seat, the next seat and the seat after it, at the active
    /// seat's first main phase.
    fn main1(&mut self) -> (u8, u8, u8) {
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
                return (s0, (s0 + 1) % 4, (s0 + 2) % 4);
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
        self.act_evs(&[attach_ev(spur, host)]).expect("attach");
    }

    fn destroy_ev(&self, obj: ObjRef) -> Event {
        let owner = self.g.slots[usize::from(obj.slot)].owner() as usize;
        Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        )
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

    /// The members of a pending row's event group: `ObjRef`s, a departed or
    /// LKI-held member read through its held row's `old`.
    fn group_members(&self, p: &Pending) -> Vec<u32> {
        let (first, count) = stack_word::run(p.group_at).expect("group run");
        self.g.targets[first..first + count]
            .iter()
            .map(|t| {
                if t.incarnation != 0 {
                    t.to_u32()
                } else {
                    self.g.lki[usize::from(t.slot)].old
                }
            })
            .collect()
    }

    /// The pre-batch host the group holds for member `obj`, if it holds an
    /// LKI row for it.
    fn group_host(&self, p: &Pending, obj: ObjRef) -> Option<u32> {
        let (first, count) = stack_word::run(p.group_at).expect("group run");
        self.g.targets[first..first + count]
            .iter()
            .filter(|t| t.incarnation == 0)
            .map(|t| self.g.lki[usize::from(t.slot)])
            .find(|l| l.old == obj.to_u32())
            .map(|l| l.attached)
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

fn attach_ev(spur: ObjRef, host: ObjRef) -> Event {
    Event::new(K::Attach, 0)
        .with_a(spur.to_u32())
        .with_b(host.to_u32())
}

fn unattach_ev(spur: ObjRef) -> Event {
    Event::new(K::Unattach, 0).with_a(spur.to_u32())
}

/// CR 603.2c, 603.10c: an Equipment unattached on the battlefield (`Unattach`)
/// and another that leaves the battlefield attached (`ZoneMove`) in one batch
/// pend ONE "one or more" trigger whose group holds both, the live one with
/// its pre-batch host.
#[test]
fn unattach_and_leave_in_one_batch_pend_one_group_of_both() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let (s0, s1, _) = w.main1();
    let h1 = w.spawn_bf(s1, CARD_HOUND);
    let h2 = w.spawn_bf(s1, CARD_HOUND);
    let a = w.spawn_bf(s0, CARD_SPUR);
    let b = w.spawn_bf(s0, CARD_SPUR);
    let _warden = w.spawn_bf(s0, CARD_WARDEN);
    w.attach(a, h1);
    w.attach(b, h2);
    assert_eq!(w.pending_count(), 0);

    let armed = gx_alloc::check::arm();
    let leave = w.destroy_ev(b);
    w.act_evs(&[unattach_ev(a), leave]).expect("batch");
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    let members = w.group_members(&p);
    assert_eq!(members.len(), 2, "members {members:?}");
    assert!(members.contains(&a.to_u32()));
    assert!(members.contains(&b.to_u32()));
    assert_eq!(w.group_host(&p, a), Some(h1.to_u32()));
    assert_eq!(w.group_host(&p, b), Some(h2.to_u32()));
}

/// CR 603.2c, 603.10c: a departed Equipment (`ZoneMove`) and another that
/// moves to a different host (`Attach`) in one batch pend ONE "one or more"
/// trigger whose group holds both, the live one with its pre-batch host.
#[test]
fn leave_and_host_change_attach_in_one_batch_pend_one_group_of_both() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(2, &book, ());
    let (s0, s1, s2) = w.main1();
    let h1 = w.spawn_bf(s1, CARD_HOUND);
    let h2 = w.spawn_bf(s1, CARD_HOUND);
    let h3 = w.spawn_bf(s2, CARD_HOUND);
    let a = w.spawn_bf(s0, CARD_SPUR);
    let b = w.spawn_bf(s0, CARD_SPUR);
    let _warden = w.spawn_bf(s0, CARD_WARDEN);
    w.attach(a, h1);
    w.attach(b, h2);

    let armed = gx_alloc::check::arm();
    let leave = w.destroy_ev(b);
    w.act_evs(&[leave, attach_ev(a, h3)]).expect("batch");
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    let members = w.group_members(&p);
    assert_eq!(members.len(), 2, "members {members:?}");
    assert!(members.contains(&a.to_u32()));
    assert!(members.contains(&b.to_u32()));
    assert_eq!(w.group_host(&p, a), Some(h1.to_u32()));
    assert_eq!(w.g.slots[usize::from(a.slot)].attached, h3.to_u32());
}

/// CR 603.10c, 608.2h: at resolution each member of the group reads the host
/// it was attached to before the batch: the unattached one and the re-attached
/// one their former hosts (not none, not the new host), the departed one its
/// last host.
#[test]
fn grouped_live_members_resolve_reading_pre_batch_host() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, s1, s2) = w.main1();
    let h1 = w.spawn_bf(s1, CARD_HOUND);
    let h2 = w.spawn_bf(s1, CARD_HOUND);
    let h3 = w.spawn_bf(s2, CARD_HOUND);
    let h4 = w.spawn_bf(s1, CARD_HOUND);
    let a = w.spawn_bf(s0, CARD_SPUR);
    let b = w.spawn_bf(s0, CARD_SPUR);
    let c = w.spawn_bf(s0, CARD_SPUR);
    let _warden = w.spawn_bf(s0, CARD_WARDEN);
    w.attach(a, h1);
    w.attach(c, h2);
    w.attach(b, h4);

    let armed = gx_alloc::check::arm();
    let leave = w.destroy_ev(b);
    w.act_evs(&[unattach_ev(a), attach_ev(c, h3), leave])
        .expect("batch");
    assert_eq!(w.pending_count(), 1);
    let dec = w.step_to_priority();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    // h1 (a), h2 (c) and h4 (b) are s1's: 3 x 4 life. h3, c's new host, is s2's.
    assert_eq!(w.g.seats[usize::from(s1)].life, 32);
    assert_eq!(w.g.seats[usize::from(s2)].life, 20);
    assert_eq!(w.g.seats[usize::from(s0)].life, 20);
}

/// CR 603.10c, 608.2h, 610.3: a delayed "becomes unattached" trigger that
/// names an Equipment, firing on that Equipment's `Unattach` on the
/// battlefield, holds the Equipment's LKI with its pre-batch host.
#[test]
fn named_unattached_trigger_keeps_host_lki() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let (s0, s1, _) = w.main1();
    let h1 = w.spawn_bf(s1, CARD_HOUND);
    let a = w.spawn_bf(s0, CARD_SPUR);
    let src = w.spawn_bf(s0, CARD_HOUND);
    w.attach(a, h1);
    let rec = Delayed {
        source: src.to_u32(),
        named: a.to_u32(),
        routine: RT_NAMED_UNATTACHED,
        subject_filter: 0,
        named_lki: NO_LKI,
        expires: u16::MAX,
        kind: K::Unattach as u8,
        qualifier: 0,
        controller: s0,
        flags: 1,
        player: 0,
        reserve: 0,
        number: 0,
    };
    trigger::delay::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &rec, 0).expect("delay");

    let armed = gx_alloc::check::arm();
    w.act_evs(&[unattach_ev(a)]).expect("unattach");
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    assert_eq!(p.subject, a.to_u32());
    assert_ne!(p.subject_lki, NO_LKI, "named live member holds no LKI");
    assert_eq!(w.g.lki[usize::from(p.subject_lki)].attached, h1.to_u32());
    assert_eq!(w.group_members(&p), [a.to_u32()]);
}

/// #1425 item 6 (CR 603.10c, 608.2h): a delayed named `Unattach` trigger puts
/// its captured `subject_lki` into `cast_x` on `TriggerPut`; at resolution
/// `GET #ATTACHED` on `ctx.event_a` resolves the pre-batch host `H1`, even when
/// the Equipment was unattached or re-attached to a new host `H2` before
/// resolution.
#[test]
fn named_unattached_trigger_resolves_pre_batch_host_lki() {
    for reattach in [false, true] {
        let book = Book::new();
        let mut w = World::<NoJournal, ()>::new(5 + u64::from(reattach), &book, ());
        let (s0, s1, _) = w.main1();
        let h1 = w.spawn_bf(s1, CARD_HOUND);
        let h2 = w.spawn_bf(s1, CARD_HOUND);
        let eq = w.spawn_bf(s0, CARD_SPUR);
        let src = w.spawn_bf(s0, CARD_HOUND);
        w.attach(eq, h1);
        let rec = Delayed {
            source: src.to_u32(),
            named: eq.to_u32(),
            routine: RT_NAMED_UNATTACHED,
            subject_filter: 0,
            named_lki: NO_LKI,
            expires: u16::MAX,
            kind: K::Unattach as u8,
            qualifier: 0,
            controller: s0,
            flags: 1,
            player: 0,
            reserve: 0,
            number: 0,
        };
        trigger::delay::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &rec, 0).expect("delay");

        let armed = gx_alloc::check::arm();
        w.act_evs(&[unattach_ev(eq)]).expect("unattach");
        assert_eq!(w.pending_count(), 1);
        if reattach {
            w.attach(eq, h2);
        }
        let dec = w.step_to_priority();
        assert_eq!(w.stack_len(), 1);
        let _ = w.drain_stack(dec);
        assert_eq!(armed.disarm(), 0);

        assert_ne!(
            w.g.slots[usize::from(h1.slot)].status & zone::status::TAPPED,
            0,
            "reattach={reattach}: pre-batch host H1 must be tapped"
        );
        assert_eq!(
            w.g.slots[usize::from(h2.slot)].status & zone::status::TAPPED,
            0,
            "reattach={reattach}: new host H2 must stay untapped"
        );
    }
}
