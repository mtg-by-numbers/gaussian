//! Pre-batch host capture in phase 2, `LkiRec.attached` storage, rollback
//! restoration, and `GET #ATTACHED` on departed objects at resolution
//! (#1031; CR 603.10c, 608.2h, 113.7a, 400.7, 702.26b).
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{self, Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::{Filter, MAX_WORDS, prop};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, On, Spell, Trigger, leg, seat, this};
use gx_state::event::emit::{NO_LKI, lki_to_bytes};
use gx_state::event::push_ability::LKI_MASK;
use gx_state::event::{EmitStore, Event, EventKind as K, open_mark, rollback, stack_word};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{self, ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Invented stand-in cards (no card-type words in names).
const CARD_BEAR: u16 = 1;
const CARD_GEAR: u16 = 2;
const CARD_WATCHER: u16 = 3;
const CARD_PLAIN_GEAR: u16 = 4;
const CARD_HALO: u16 = 5;
const CARD_SAC_HALO: u16 = 6;

const RT_GEAR_LEAVE: u16 = 11;
const RT_GROUP_LEAVE: u16 = 12;
const RT_HALO_ACT: u16 = 13;
const RT_SAC_HALO_ACT: u16 = 14;

const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];

const DECK: [u16; 10] = [CARD_BEAR; 10];

struct NullLog;
impl FullLog for NullLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct Book {
    gear_ops: [Op; 8],
    gear_n: usize,
    group_ops: [Op; 10],
    group_n: usize,
    group_consts: [u32; MAX_WORDS],
}

impl Book {
    fn new() -> Self {
        let gear_text = format!(
            "GET r0, ctx.self, #{}\nGET r1, r0, #{}\nGAIN_LIFE r1, #3\nDESTROY r0\nRET",
            prop::ATTACHED,
            prop::CONTROLLER,
        );
        let mut gear_ops = [Op::ZERO; 8];
        let gear_n = assemble(&gear_text, &mut gear_ops).expect("gear ops") + 1;

        let group_text = format!(
            "FOR_EACH_OBJ r0, #0, #5\nGET r1, r0, #{}\nGET r2, r1, #{}\nGAIN_LIFE r2, #4\nNEXT #0\nRET",
            prop::ATTACHED,
            prop::CONTROLLER,
        );
        let mut group_ops = [Op::ZERO; 10];
        let group_n = assemble(&group_text, &mut group_ops).expect("group ops") + 1;

        let mut group_consts = [0u32; MAX_WORDS];
        let _ = Filter::EVENT_GROUP.encode(&mut group_consts);

        Self {
            gear_ops,
            gear_n,
            group_ops,
            group_n,
            group_consts,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_BEAR => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            CARD_GEAR | CARD_PLAIN_GEAR => Face {
                types: types::ARTIFACT,
                ..Face::default()
            },
            CARD_HALO | CARD_SAC_HALO => Face {
                types: types::ARTIFACT,
                attach: attach::EQUIPMENT,
                ..Face::default()
            },
            CARD_WATCHER => Face {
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

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if i != 0 {
            return None;
        }
        let (costs, routine): (&[Leg], u16) = match card {
            CARD_HALO => (&[], RT_HALO_ACT),
            CARD_SAC_HALO => (&SAC_SELF, RT_SAC_HALO_ACT),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            costs,
            identity: 0,
            zone: 0,
            effect: Spell {
                ops: &self.gear_ops[..self.gear_n],
                routine,
                regs: 2,
                ..Spell::EMPTY
            },
        })
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            RT_HALO_ACT => self.ability(CARD_HALO, 0, 0),
            RT_SAC_HALO_ACT => self.ability(CARD_SAC_HALO, 0, 0),
            _ => None,
        }
    }

    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            CARD_GEAR => Some(Trigger {
                on: On::Leave,
                seat: seat::ANY,
                this: this::SOURCE,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.gear_ops[..self.gear_n],
                    routine: RT_GEAR_LEAVE,
                    regs: 2,
                    ..Spell::EMPTY
                },
            }),
            CARD_WATCHER => Some(Trigger {
                on: On::Leave,
                seat: seat::ANY,
                this: this::ANY | this::BATCH | this::GROUP,
                filter: Filter::ANY,
                effect: Spell {
                    ops: &self.group_ops[..self.group_n],
                    consts: &self.group_consts,
                    routine: RT_GROUP_LEAVE,
                    regs: 3,
                    ..Spell::EMPTY
                },
            }),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        match routine {
            RT_GEAR_LEAVE => self.trigger(CARD_GEAR, 0, 0),
            RT_GROUP_LEAVE => self.trigger(CARD_WATCHER, 0, 0),
            _ => None,
        }
    }
}

struct World<'a, J: Journal, L: FullLog + 'static> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
    log: L,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog + 'static> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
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
        match apply::<J, dyn FullLog, St, StoreRng>(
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

    fn drive_to(&mut self, cursor: u8) -> (u8, u8) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let Outcome::Decision(mut d) =
            step::<J, dyn FullLog, St, StoreRng>(&mut *self.g, &mut *self.d, &mut self.log, &mut env)
                .expect("step")
        else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == cursor {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn main1(&mut self) -> (u8, u8) {
        self.drive_to(id::MAIN1)
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<J, dyn FullLog, St>(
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

    fn attach(&mut self, gear: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(gear.to_u32())
            .with_b(host.to_u32());
        self.act_evs(&[ev]).expect("attach");
    }

    fn destroy_all(&mut self, objs: &[ObjRef]) -> Result<(), ActError> {
        let mut evs = [Event::ZERO; 8];
        for (i, &o) in objs.iter().enumerate() {
            let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
            evs[i] = Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::graveyard(owner), Pos::Top),
                Cause::Destroy,
            );
        }
        self.act_evs(&evs[..objs.len()])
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

    fn put_pending_on_stack(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<J, dyn FullLog, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        while self.pending_count() > 0 {
            d = self.apply_zero(d.tag);
        }
        d
    }

    /// The top stack ability's held `Lki` row (`cast_flags & LKI_MASK`) and
    /// its `choices` run word count (0 when none).
    fn stack_top(&self) -> (Option<usize>, usize) {
        let g = &self.g;
        let id = n4::ZONE_HEADER_IDX;
        let top = zone::segment(&g.order, &g.zones, &id, zone::stack(n4::N));
        let s = &g.slots[usize::from(*top.first().expect("stack top"))];
        let f = s.cast_flags & LKI_MASK;
        (
            f.checked_sub(1).map(usize::from),
            stack_word::run(s.choice_at).map_or(0, |(_, n)| n),
        )
    }

    fn activate_in_main1(&mut self, src: ObjRef) -> Decision {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let Outcome::Decision(mut d) =
            step::<J, dyn FullLog, St, StoreRng>(&mut *self.g, &mut *self.d, &mut self.log, &mut env)
                .expect("step")
        else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let want = code(class::ACTIVATE, control::activate::operand(src.slot, 0));
                let idx = env.legal[..usize::from(d.count)]
                    .iter()
                    .position(|&c| c == want)
                    .expect("activate action offered");
                return match apply::<J, dyn FullLog, St, StoreRng>(
                    &mut *self.g,
                    &mut *self.d,
                    &mut self.log,
                    &mut env,
                    d.tag,
                    idx as u16,
                )
                .expect("apply activate")
                {
                    Outcome::Decision(next) => next,
                    other => panic!("unexpected outcome {other:?}"),
                };
            }
            let Outcome::Decision(next) = apply::<J, dyn FullLog, St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut self.log,
                &mut env,
                d.tag,
                0,
            )
            .expect("apply") else {
                panic!("expected decision");
            };
            d = next;
        }
        panic!("drive limit reached");
    }

    fn sacrifice(&mut self, obj: ObjRef) {
        let owner = self.g.slots[usize::from(obj.slot)].owner() as usize;
        let ev = Event::zone_move(
            0,
            obj.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Sacrifice,
        );
        self.act_evs(&[ev]).expect("sacrifice");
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

/// CR 603.10c, 608.2h, 113.7a: an Equipment with a self `On::Leave` program
/// trigger destroyed while attached captures its pre-batch host into
/// `LkiRec.attached`, and `GET #ATTACHED` returns that host at resolution.
#[test]
fn leave_trigger_captures_host_and_resolves_get_attached() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let other = w.spawn_bf(s1, CARD_BEAR);
    let gear = w.spawn_bf(s0, CARD_GEAR);
    w.attach(gear, host);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[gear]).expect("destroy gear");
    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    assert_ne!(p.source_lki, NO_LKI);
    assert_eq!(p.subject_lki, p.source_lki);
    assert_eq!(
        w.g.lki[usize::from(p.source_lki)].attached,
        host.to_u32(),
        "TriggerPend LKI image must record the pre-batch host"
    );

    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    // At resolution: GET #ATTACHED returned host -> seat s1 gained 3 life and host was destroyed.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20);
    assert_eq!(w.g.seats[usize::from(s1)].life, 23);
    assert!(store::resolve(w.g.regions().slots, host).is_none());
    assert_eq!(
        w.g.slots[usize::from(host.slot)].zone,
        zone::graveyard(usize::from(s1))
    );
    assert!(store::resolve(w.g.regions().slots, other).is_some());
}

/// Rollback restores every `LkiRec` row byte-for-byte (including `attached`).
#[test]
fn rollback_restores_lki_row_byte_equal() {
    let book = Book::new();
    let mut w = World::<Full, NullLog>::new(2, &book, NullLog);
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let gear = w.spawn_bf(s0, CARD_GEAR);
    w.attach(gear, host);

    let lki_before: Vec<[u8; Lki::SIZE]> = w.g.lki.iter().map(lki_to_bytes).collect();
    let free_before = w.g.lki_free;

    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Full, dyn FullLog, St>(&mut *w.g, &w.log).expect("open mark");
    w.destroy_all(&[gear]).expect("destroy gear");

    assert_eq!(w.pending_count(), 1);
    let lki_idx = usize::from(w.first_pending().source_lki);
    assert_eq!(w.g.lki[lki_idx].attached, host.to_u32());

    rollback::<Full, dyn FullLog, St>(&mut *w.g, &mut *w.d, &mut w.log, mark, &mut [], &[])
        .expect("rollback");
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.g.lki_free, free_before);
    for (i, (now, before)) in w.g.lki.iter().zip(lki_before.iter()).enumerate() {
        assert_eq!(
            lki_to_bytes(now),
            *before,
            "LKI row {i} must be byte-equal after rollback"
        );
    }
    assert_eq!(w.g.slots[usize::from(gear.slot)].attached, host.to_u32());
}

/// CR 603.10c, 608.2h, 400.7: when the Equipment and its host are destroyed in
/// one batch, the LKI image records the host's old ObjRef, and `GET #ATTACHED`
/// gives none at resolution because that ObjRef no longer resolves.
#[test]
fn same_batch_destroy_records_old_host_and_get_returns_none() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let gear = w.spawn_bf(s0, CARD_GEAR);
    w.attach(gear, host);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[gear, host]).expect("destroy batch");

    assert_eq!(w.pending_count(), 1);
    let p = w.first_pending();
    assert_ne!(p.source_lki, NO_LKI);
    assert_eq!(
        w.g.lki[usize::from(p.source_lki)].attached,
        host.to_u32(),
        "LKI image must hold the host's old ObjRef captured in phase 2"
    );

    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    // Host left in the same batch: GET #ATTACHED yields none, so neither seat gains life.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20);
    assert_eq!(w.g.seats[usize::from(s1)].life, 20);
}

/// CR 702.26b, 608.2h: an unattached Equipment records `attached == 0`, and a
/// host that phases out before resolution reads as none.
#[test]
fn unattached_records_zero_and_phased_out_host_reads_none() {
    let book = Book::new();
    // 1. Unattached Equipment leaving: attached == 0, GET gives none.
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let gear = w.spawn_bf(s0, CARD_GEAR);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[gear]).expect("destroy unattached gear");
    assert_eq!(w.pending_count(), 1);
    assert_eq!(
        w.g.lki[usize::from(w.first_pending().source_lki)].attached,
        0
    );
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 20);
    assert!(store::resolve(w.g.regions().slots, host).is_some());

    // 2. Host phases out before resolution: GET #ATTACHED gives none (CR 702.26b).
    let mut w = World::<NoJournal, ()>::new(5, &book, ());
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let gear = w.spawn_bf(s0, CARD_GEAR);
    w.attach(gear, host);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[gear]).expect("destroy gear");
    assert_eq!(
        w.g.lki[usize::from(w.first_pending().source_lki)].attached,
        host.to_u32()
    );
    let dec = w.put_pending_on_stack();
    let phase_out = Event::new(K::PhaseOut, 0).with_a(host.to_u32());
    w.act_evs(&[phase_out]).expect("phase out host");
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 20);
    assert!(store::resolve(w.g.regions().slots, host).is_some());
}

/// CR 603.10c, 608.2h: a `GROUP` batch trigger over departed objects reads
/// each departed member's pre-batch host via `group_lki_row`.
#[test]
fn group_trigger_reads_departed_member_attached_host() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(6, &book, ());
    let (s0, s1) = w.main1();
    let host = w.spawn_bf(s1, CARD_BEAR);
    let plain_gear = w.spawn_bf(s0, CARD_PLAIN_GEAR);
    let _watcher = w.spawn_bf(s0, CARD_WATCHER);
    w.attach(plain_gear, host);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[plain_gear]).expect("destroy plain gear");
    assert_eq!(w.pending_count(), 1);
    let group_p = w.first_pending();
    assert_ne!(group_p.group_at, 0);
    assert_ne!(group_p.subject_lki, NO_LKI);
    assert_eq!(
        w.g.lki[usize::from(group_p.subject_lki)].attached,
        host.to_u32()
    );

    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);

    // Group trigger read departed member's host via group_lki_row -> seat s1 gained 4 life.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20);
    assert_eq!(w.g.seats[usize::from(s1)].life, 24);
}

fn setup_halo(
    book: &Book,
    seed: u64,
    card: u16,
    attached: bool,
) -> (World<'_, NoJournal, ()>, u8, ObjRef, ObjRef) {
    let mut w = World::<NoJournal, ()>::new(seed, book, ());
    let (s0, s1) = w.drive_to(id::UPKEEP);
    let (host, halo) = (w.spawn_bf(s1, CARD_BEAR), w.spawn_bf(s0, card));
    if attached {
        w.attach(halo, host);
    }
    (w, s1, host, halo)
}

/// CR 113.7a, 608.2h, 400.7, 702.26b: an activated ability whose source is
/// sacrificed in response (or as a cost) holds an `Lki` row with its pre-batch
/// host in `attached`. At resolution the host is destroyed only while it still resolves and is
/// phased in; what is asked about it is what was last known. `choices` keeps no source image.
#[test]
fn activated_ability_source_sacrificed_reads_its_row_host() {
    let book = Book::new();

    // 1. Source sacrificed in response while activated ability is on the stack.
    let (mut w, s1, host, halo) = setup_halo(&book, 7, CARD_HALO, true);
    let other = w.spawn_bf(s1, CARD_BEAR);
    let armed = gx_alloc::check::arm();
    let dec = w.activate_in_main1(halo);
    assert_eq!(w.stack_len(), 1);
    w.sacrifice(halo);
    assert_eq!(w.stack_top().1, 0, "no source image in choices");
    let row = w.stack_top().0.expect("the ability holds its source's row");
    assert_eq!(w.g.lki[row].attached, host.to_u32());
    assert_eq!(w.g.lki[row].old, halo.to_u32());
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 23);
    assert!(store::resolve(w.g.regions().slots, host).is_none());
    assert_eq!(
        w.g.slots[usize::from(host.slot)].zone,
        zone::graveyard(usize::from(s1))
    );
    assert!(store::resolve(w.g.regions().slots, other).is_some());

    // 2. Source sacrificed as its own activation cost.
    let (mut w, s1, host, halo) = setup_halo(&book, 8, CARD_SAC_HALO, true);
    let armed = gx_alloc::check::arm();
    let dec = w.activate_in_main1(halo);
    let row = w.stack_top().0.expect("the cost's departure gave the row");
    assert_eq!(w.g.lki[row].attached, host.to_u32());
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 23);
    assert!(store::resolve(w.g.regions().slots, host).is_none());

    // 3. Host leaves after source: host LKI gives controller (CR 608.2h); DESTROY no-ops (400.7).
    let (mut w, s1, host, halo) = setup_halo(&book, 9, CARD_HALO, true);
    let armed = gx_alloc::check::arm();
    let dec = w.activate_in_main1(halo);
    w.sacrifice(halo);
    w.destroy_all(&[host]).expect("destroy host");
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 23);

    // 4. Host phases out before resolution: it is as if it were not there (CR 702.26b), so its controller
    // is the one it last had (CR 608.2h), as in 3, and it is not destroyed.
    let (mut w, s1, host, halo) = setup_halo(&book, 10, CARD_HALO, true);
    let armed = gx_alloc::check::arm();
    let dec = w.activate_in_main1(halo);
    w.sacrifice(halo);
    w.act_evs(&[Event::new(K::PhaseOut, 0).with_a(host.to_u32())])
        .expect("phase out host");
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 23);
    assert!(store::resolve(w.g.regions().slots, host).is_some());

    // 5. Unattached source sacrificed in response: the row's host is NONE (0).
    let (mut w, s1, host, halo) = setup_halo(&book, 11, CARD_HALO, false);
    let armed = gx_alloc::check::arm();
    let dec = w.activate_in_main1(halo);
    w.sacrifice(halo);
    let row = w.stack_top().0.expect("the ability holds the row");
    assert_eq!(w.g.lki[row].attached, ObjRef::NONE.to_u32());
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s1)].life, 20);
    assert!(store::resolve(w.g.regions().slots, host).is_some());
}
