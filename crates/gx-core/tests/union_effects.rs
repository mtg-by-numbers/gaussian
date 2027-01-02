//! End-to-end `gx-core` runtime tests for `PlayerSet::Union` and `Recipients::Union`
//! (CR 121.2c, 608.2f, 608.2h):
//! - `Draw` over a player-set union runs in APNAP order (active seat first), not IR arm order.
//! - Dynamic `Count` amounts in `Draw` and `Mill` unions evaluate once before zone mutations.
//! - `DealDamage` over single-player unions targeting self hits once; edge cases (departed seat,
//!   dead target register, zero amount) behave cleanly.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::CREATURE;
use gx_compile::routine;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::op::Ctx as OpCtx;
use gx_state::event::emit::set_tail;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const CARD: u16 = 1;

struct Faces;

impl Program for Faces {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct Rec {
    draws: [u8; 32],
    ndraws: usize,
    mills: [u8; 32],
    nmills: usize,
}

impl Rec {
    const NEW: Self = Self {
        draws: [0; 32],
        ndraws: 0,
        mills: [0; 32],
        nmills: 0,
    };
}

impl FullLog for Rec {
    fn append(&mut self, ev: &Event) {
        match ev.event_kind() {
            Some(K::Draw) if self.ndraws < self.draws.len() => {
                self.draws[self.ndraws] = ev.seat();
                self.ndraws += 1;
            }
            Some(K::ZoneMove)
                if ev.cause == Cause::Mill as u8 && self.nmills < self.mills.len() =>
            {
                let (to, _) = zone::unpack_dest(ev.c());
                let seat = to / 3;
                self.mills[self.nmills] = seat;
                self.nmills += 1;
            }
            _ => {}
        }
    }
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Rec,
    next: u16,
}

impl World {
    fn new(seats: u8) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = seats;
        for s in 0..usize::from(seats) {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Rec::NEW,
            next: 0,
        }
    }

    fn put(&mut self, z: u8, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Top);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(u32::from(CARD) | (owner as u32) << 24);
        let mut quiet = Rec::NEW;
        emit::<NoJournal, dyn FullLog, St>(&mut self.g, &mut self.d, &mut quiet, &ev, &[]).unwrap()
    }

    fn count_zone(&mut self, z: u8) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, z).len()
    }

    fn run_body(
        &mut self,
        body: &Body,
        controller: u8,
        active: u8,
        source: Option<ObjRef>,
        regs: &[u32],
        dead_mask: u8,
    ) {
        let compiled = routine::compile(body, &Subtypes::default()).expect("body compiles");
        assert!(compiled.adds.is_empty());
        let rt = Routine {
            ops: &compiled.ops,
            consts: &compiled.words,
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 8];
        let mut ctx = Context::seats(controller, active);
        if let Some(src) = source {
            ctx.slots[OpCtx::Source as usize] = src.to_u32();
        }
        // The frame's set registers, as the resolution of a spell has them.
        let sets = 512u16;
        self.g.frames[usize::from(sets) + set_tail::K] = 6;
        self.g.control.used = sets + 512;
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.dead = dead_mask;
        ex.sets = Some(sets);
        let r = ex.run::<Full, dyn FullLog, St, Rng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Rng::new(Xoshiro256::from_seed(7)),
            &rt,
            256,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.unwrap();
    }
}

/// Simultaneous union batch sentinel matching `gx-front::lower::ability::unions::batch`.
fn union_batch(arms: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::OnEvent(Box::new(Cond::All(Vec::new()))),
        then: arms,
        otherwise: Vec::new(),
    }
}

/// CR 121.2c: seat 1 casts "You and target opponent each draw a card" during
/// seat 0's turn targeting seat 0. Active player (seat 0) must draw before the
/// spell's controller (seat 1).
#[test]
fn apnap_draw_order_active_seat_draws_before_caster() {
    let mut w = World::new(2);
    w.put(zone::library(0), 0);
    w.put(zone::library(1), 1);

    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::Opponents,
        }],
        effects: vec![union_batch(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), Value::Fixed(1)),
        ])],
        ..Default::default()
    };

    // Controller = seat 1, Active = seat 0, target r0 = seat 0.
    w.run_body(&body, 1, 0, None, &[0], 0);
    assert_eq!(
        &w.log.draws[..w.log.ndraws],
        &[0, 1],
        "CR 121.2c: active seat 0 must draw before controller seat 1"
    );
    assert_eq!(w.count_zone(zone::hand(0)), 1);
    assert_eq!(w.count_zone(zone::hand(1)), 1);
}

/// CR 608.2h, 121.2: seat 0 has 1 card left in hand after casting "You and
/// target opponent each draw cards equal to the number of cards in your hand".
/// The hand count is determined once before seat 0 draws, so BOTH players draw
/// 1 card (not 1 for seat 0 and 2 for seat 1).
#[test]
fn dynamic_count_draw_evaluates_once_before_mutation() {
    let mut w = World::new(2);
    w.put(zone::hand(0), 0);
    for _ in 0..5 {
        w.put(zone::library(0), 0);
        w.put(zone::library(1), 1);
    }

    let hand_count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    }));
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::Opponents,
        }],
        effects: vec![union_batch(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::You), hand_count.clone()),
            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), hand_count),
        ])],
        ..Default::default()
    };

    // Controller = seat 0, Active = seat 0, target r0 = seat 1.
    w.run_body(&body, 0, 0, None, &[1], 0);
    assert_eq!(
        w.count_zone(zone::hand(0)),
        2,
        "seat 0 started with 1 card and drew 1"
    );
    assert_eq!(
        w.count_zone(zone::hand(1)),
        1,
        "CR 608.2h: seat 1 must draw the initial count (1), not post-draw hand size (2)"
    );
    assert_eq!(&w.log.draws[..w.log.ndraws], &[0, 1]);
}

/// CR 608.2h: seat 0 has 1 card in graveyard and casts "You and target opponent
/// each mill cards equal to the number of cards in your graveyard". Both seats
/// mill 1 card (not 1 for seat 0 and 2 for seat 1). Also checks APNAP order
/// when seat 1 casts during seat 0's turn targeting seat 0.
#[test]
fn dynamic_count_mill_evaluates_once_before_mutation() {
    let mut w = World::new(2);
    w.put(zone::graveyard(0), 0);
    for _ in 0..5 {
        w.put(zone::library(0), 0);
        w.put(zone::library(1), 1);
    }

    let gy_count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    }));
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::Opponents,
        }],
        effects: vec![union_batch(vec![
            Effect::Mill(PlayerSet::One(PlayerRef::You), gy_count.clone()),
            Effect::Mill(PlayerSet::One(PlayerRef::Target(0)), gy_count),
        ])],
        ..Default::default()
    };

    // Controller = seat 0, Active = seat 0, target r0 = seat 1.
    w.run_body(&body, 0, 0, None, &[1], 0);
    assert_eq!(
        w.count_zone(zone::graveyard(0)),
        2,
        "seat 0 started with 1 card in graveyard and milled 1"
    );
    assert_eq!(
        w.count_zone(zone::graveyard(1)),
        1,
        "CR 608.2h: seat 1 must mill the initial count (1), not post-mill graveyard size (2)"
    );

    // APNAP order for mill: seat 1 casts during seat 0's turn targeting seat 0.
    let mut w2 = World::new(2);
    w2.put(zone::graveyard(1), 1);
    for _ in 0..3 {
        w2.put(zone::library(0), 0);
        w2.put(zone::library(1), 1);
    }
    w2.run_body(&body, 1, 0, None, &[0], 0);
    assert_eq!(
        &w2.log.mills[..w2.log.nmills],
        &[0, 1],
        "active seat 0 mills before controller seat 1"
    );
    assert_eq!(w2.count_zone(zone::graveyard(0)), 1);
    assert_eq!(w2.count_zone(zone::graveyard(1)), 2);
}

/// CR 608.2f: `DealDamage` over `Union([Players(One(You)), Players(One(Target(0)))])`
/// targeting `You` deals damage once (guard test).
#[test]
fn damage_union_you_and_target_player_targeting_self_hits_once() {
    let mut w = World::new(2);
    let src = w.put(zone::battlefield(4), 0);

    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![union_batch(vec![
            Effect::Damage {
                to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
                amount: Value::Fixed(3),
            },
            Effect::Damage {
                to: Recipient::Players(PlayerSet::One(PlayerRef::Target(0))),
                amount: Value::Fixed(3),
            },
        ])],
        ..Default::default()
    };

    // Controller = seat 0, Active = seat 0, target r0 = seat 0 (self).
    w.run_body(&body, 0, 0, Some(src), &[0], 0);
    assert_eq!(
        w.g.seats[0].life, 17,
        "CR 608.2f: overlapping single-player arms hit self once"
    );
}

/// Edge cases for `PlayerSet::Union` `Draw`:
/// - self-target draws once (automatic deduplication in `FOR_EACH_SEAT`),
/// - dead target register (even when first arm!) does not draw for unrelated seats,
/// - departed seat is skipped (CR 800.4a),
/// - zero dynamic amount draws nothing.
#[test]
fn draw_union_edge_cases_self_dead_departed_and_zero() {
    // 1. Self-target: seat 0 targets seat 0 -> draws 2 once, not 4.
    let mut w = World::new(2);
    for _ in 0..5 {
        w.put(zone::library(0), 0);
        w.put(zone::library(1), 1);
    }
    let self_body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![union_batch(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(2)),
            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), Value::Fixed(2)),
        ])],
        ..Default::default()
    };
    w.run_body(&self_body, 0, 0, None, &[0], 0);
    assert_eq!(w.count_zone(zone::hand(0)), 2);
    assert_eq!(w.count_zone(zone::hand(1)), 0);

    // 2. Dead target register as FIRST arm in 4-seat game: only controller draws.
    let mut w = World::new(4);
    for s in 0..4u8 {
        w.put(zone::library(usize::from(s)), s);
    }
    let target_first = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![union_batch(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), Value::Fixed(1)),
            Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
        ])],
        ..Default::default()
    };
    // Seat 1 is controller, seat 0 active, r0 is dead (bit 0 set).
    w.run_body(&target_first, 1, 0, None, &[0], 1 << 0);
    assert_eq!(&w.log.draws[..w.log.ndraws], &[1]);
    assert_eq!(w.count_zone(zone::hand(0)), 0);
    assert_eq!(w.count_zone(zone::hand(1)), 1);
    assert_eq!(w.count_zone(zone::hand(2)), 0);
    assert_eq!(w.count_zone(zone::hand(3)), 0);

    // 3. Departed target seat (CR 800.4a): seat 1 has left the game.
    let mut w = World::new(2);
    w.put(zone::library(0), 0);
    w.put(zone::library(0), 0);
    w.put(zone::library(1), 1);
    w.put(zone::library(1), 1);
    w.g.header.seat_fields[4] = 1 << 1; // seat 1 left
    w.run_body(&self_body, 0, 0, None, &[1], 0);
    assert_eq!(&w.log.draws[..w.log.ndraws], &[0, 0]);
    assert_eq!(w.count_zone(zone::hand(0)), 2);
    assert_eq!(w.count_zone(zone::hand(1)), 0);

    // 4. Zero dynamic amount: empty hand -> neither player draws.
    let mut w = World::new(2);
    w.put(zone::library(0), 0);
    w.put(zone::library(1), 1);
    let zero_count = Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    }));
    let zero_body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::Opponents,
        }],
        effects: vec![union_batch(vec![
            Effect::Draw(PlayerSet::One(PlayerRef::You), zero_count.clone()),
            Effect::Draw(PlayerSet::One(PlayerRef::Target(0)), zero_count),
        ])],
        ..Default::default()
    };
    w.run_body(&zero_body, 0, 0, None, &[1], 0);
    assert_eq!(w.log.ndraws, 0);
    assert_eq!(w.count_zone(zone::hand(0)), 0);
    assert_eq!(w.count_zone(zone::hand(1)), 0);
}

/// CR 608.2f: "deals 3 damage to target player and to you" with the target
/// being you deals 3 damage to you once; a creature or another player as the
/// target is dealt damage beside you.
#[test]
fn a_union_targeting_you_and_naming_you_deals_damage_once() {
    let arms = |kind| Body {
        targets: vec![Target {
            kind,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![union_batch(vec![
            Effect::Damage {
                to: Recipient::Target(0),
                amount: Value::Fixed(3),
            },
            Effect::Damage {
                to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
                amount: Value::Fixed(3),
            },
        ])],
        ..Default::default()
    };

    // Target player = seat 0 (the controller): life drops by 3 once.
    let mut w = World::new(2);
    let src = w.put(zone::battlefield(4), 0);
    w.run_body(&arms(TargetKind::Player), 0, 0, Some(src), &[0], 0);
    assert_eq!(
        w.g.seats[0].life, 17,
        "CR 608.2f: you are dealt damage once"
    );
    assert_eq!(w.g.seats[1].life, 20);

    // Guard: "any target" naming seat 1: both seats are dealt 3.
    let mut w = World::new(2);
    let src = w.put(zone::battlefield(4), 0);
    w.run_body(&arms(TargetKind::Any), 0, 0, Some(src), &[1], 0);
    assert_eq!(w.g.seats[0].life, 17);
    assert_eq!(w.g.seats[1].life, 17);
}
