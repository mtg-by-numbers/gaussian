//! A player-event trigger carries its event's seat to the resolving ability
//! in `ctx.event_a` via `Pending.reserve` byte 0 and stack-object `cast_x`
//! marked by `cast_flags` bit 13 (`SUBJECT_SEAT`) (D-M5; CR 603.2, 120.3;
//! docs/hld/08-triggers.md).
//!
//! Every engine call runs with the allocation guard armed (`gx_alloc::check::arm`).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::damage;
use gx_prog::filter::{Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::{NO_LKI, SUBJECT_SEAT, trig_put};
use gx_state::event::{
    EmitStore, Event, EventKind as K, emit, next_batch, open_mark, push_ability, rollback,
};
use gx_state::journal::{FullLog, Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// `dmgtrig::bits::COMBAT`: combat damage to any player.
const COMBAT_PLAYER: u8 = 1 << 4;

const FILL: u16 = 1;
const VOLE: u16 = 10; // 2/2 vanilla creature
const DRAW_WATCHER: u16 = 20; // enchantment: whenever an opponent draws, that player loses 1 life
const ANY_DRAW_WATCHER: u16 = 21; // enchantment: whenever a player draws, that player loses 1 life
const RAIDER: u16 = 22; // 2/2 creature: whenever this deals combat damage to a player, that player loses 2 life
const ENTERS_WATCHER: u16 = 23; // enchantment: whenever a creature enters, controller gains ctx.event_a + 1 life
const DIES_WATCHER: u16 = 24; // enchantment: whenever a creature dies, controller gains ctx.event_a + 1 life
const GAIN_WATCHER: u16 = 25; // enchantment: whenever a player gains life, that player loses 1 life
const LOSE_WATCHER: u16 = 26; // enchantment: whenever a player loses life, that player gains 1 life
const BATCH_DRAW_WATCHER: u16 = 27; // enchantment: batch draw trigger (must write reserve == 0)

const RT_DRAW_OPP: u16 = 201;
const RT_DRAW_ANY: u16 = 202;
const RT_COMBAT_DMG: u16 = 203;
const RT_ENTERS: u16 = 204;
const RT_DIES: u16 = 205;
const RT_GAIN_LIFE: u16 = 206;
const RT_LOSE_LIFE: u16 = 207;
const RT_BATCH_DRAW: u16 = 208;

const DECK: [u16; 30] = [FILL; 30];

struct Book {
    lose_event_1: [Instr; 2],
    lose_event_2: [Instr; 2],
    gain_event_1: [Instr; 2],
    gain_event_plus_1: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut lose_event_1 = [Instr::ZERO; 2];
        assemble("LOSE_LIFE ctx.event_a, #1\nRET", &mut lose_event_1).expect("lose_event_1");
        let mut lose_event_2 = [Instr::ZERO; 2];
        assemble("LOSE_LIFE ctx.event_a, #2\nRET", &mut lose_event_2).expect("lose_event_2");
        let mut gain_event_1 = [Instr::ZERO; 2];
        assemble("GAIN_LIFE ctx.event_a, #1\nRET", &mut gain_event_1).expect("gain_event_1");
        let mut gain_event_plus_1 = [Instr::ZERO; 3];
        assemble(
            "ADD r0, ctx.event_a, #1\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut gain_event_plus_1,
        )
        .expect("gain_event_plus_1");
        Self {
            lose_event_1,
            lose_event_2,
            gain_event_1,
            gain_event_plus_1,
        }
    }

    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let mut creature_filter = Filter::ANY;
        creature_filter.n = 1;
        creature_filter.clauses[0].mask = u128::from(CREATURE) << sig::TYPES;
        creature_filter.clauses[0].want = creature_filter.clauses[0].mask;
        let cf = creature_filter.with_reads();
        let (l1, l2, g1, gp1) = (
            self.lose_event_1.as_slice(),
            self.lose_event_2.as_slice(),
            self.gain_event_1.as_slice(),
            self.gain_event_plus_1.as_slice(),
        );
        let (on, who, rel, filter, ops, regs) = match rt {
            RT_DRAW_OPP => (On::Draw, seat::OPPONENT, this::ANY, Filter::ANY, l1, 0),
            RT_DRAW_ANY => (On::Draw, seat::ANY, this::ANY, Filter::ANY, l1, 0),
            RT_COMBAT_DMG => (On::Damage, COMBAT_PLAYER, this::SOURCE, Filter::ANY, l2, 0),
            RT_ENTERS => (On::Enter, seat::ANY, this::ANY, cf, gp1, 1),
            RT_DIES => (On::Die, seat::ANY, this::ANY, cf, gp1, 1),
            RT_GAIN_LIFE => (On::GainLife, seat::ANY, this::ANY, Filter::ANY, l1, 0),
            RT_LOSE_LIFE => (On::LoseLife, seat::ANY, this::ANY, Filter::ANY, g1, 0),
            RT_BATCH_DRAW => (
                On::Draw,
                seat::ANY,
                this::ANY | this::BATCH,
                Filter::ANY,
                l1,
                0,
            ),
            _ => return None,
        };
        Some(Trigger {
            on,
            seat: who,
            this: rel,
            filter,
            effect: Spell {
                ops,
                routine: rt,
                regs,
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            VOLE | RAIDER => (CREATURE, 2, 2),
            DRAW_WATCHER | ANY_DRAW_WATCHER | ENTERS_WATCHER | DIES_WATCHER | GAIN_WATCHER
            | LOSE_WATCHER | BATCH_DRAW_WATCHER => (ENCHANTMENT, 0, 0),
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

    fn has_triggers(&self) -> bool {
        true
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            DRAW_WATCHER => self.trig_of(RT_DRAW_OPP),
            ANY_DRAW_WATCHER => self.trig_of(RT_DRAW_ANY),
            RAIDER => self.trig_of(RT_COMBAT_DMG),
            ENTERS_WATCHER => self.trig_of(RT_ENTERS),
            DIES_WATCHER => self.trig_of(RT_DIES),
            GAIN_WATCHER => self.trig_of(RT_GAIN_LIFE),
            LOSE_WATCHER => self.trig_of(RT_LOSE_LIFE),
            BATCH_DRAW_WATCHER => self.trig_of(RT_BATCH_DRAW),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }

    fn trigger_batch(&self, routine: u16) -> bool {
        routine == RT_BATCH_DRAW
    }
}

struct World<'a, J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: &'a Book,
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
                life: 40,
                format: 0,
            },
        )
        .expect("start");
        Self {
            g,
            d,
            x,
            log,
            book,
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

    fn main1(&mut self) -> u8 {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                return self.g.turn_plan.active;
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) {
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
        .expect("act");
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
        self.act_evs(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn draw_card(&mut self, who: u8) {
        let lib = zone::library(usize::from(who));
        let top = {
            let r = self.g.regions();
            let seg = zone::segment(r.order, r.zones, r.index, lib);
            let slot = seg[0];
            ObjRef {
                slot,
                incarnation: r.slots[usize::from(slot)].incarnation,
            }
        };
        let ev = Event::new(K::Draw, 0).with_seat(who).with_a(top.to_u32());
        self.act_evs(&[ev]);
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn first_pending(&mut self) -> (usize, Pending) {
        let r = self.g.regions();
        let idx = (0..r.pending.len())
            .find(|&i| !zone::bit(r.pending_free, i))
            .expect("pending row");
        (idx, r.pending[idx])
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn stack_top(&mut self) -> ObjRef {
        let r = self.g.regions();
        let slot = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0];
        ObjRef {
            slot,
            incarnation: r.slots[usize::from(slot)].incarnation,
        }
    }

    fn put_pending_on_stack(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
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

/// (a) A draw trigger's routine loses 1 life for `ctx.event_a`:
/// seat 2 draws while seat 0 controls the watcher -> seat 2 loses 1 life (39),
/// seat 0 stays at 40; and seat 0 drawing works identically (`cast_x == 0`,
/// with only bit 13 `SUBJECT_SEAT` distinguishing seat 0 from "none").
#[test]
fn draw_trigger_names_drawing_seat_including_seat_zero() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let _ = w.main1();
    w.spawn(0, DRAW_WATCHER);

    let armed = gx_alloc::check::arm();
    w.draw_card(2);
    assert_eq!(w.pending_count(), 1);
    let (_, p) = w.first_pending();
    assert_eq!(p.reserve & 0xFF, 3, "pending reserve byte 0 = seat 2 + 1");
    assert_eq!(p.subject_lki, NO_LKI);

    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(sl.cast_x, 2, "stack object cast_x holds seat 2");
    assert_ne!(
        sl.cast_flags & SUBJECT_SEAT,
        0,
        "stack object sets cast_flags bit 13"
    );

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(w.g.seats[2].life, 39, "seat 2 lost 1 life");
    assert_eq!(w.g.seats[0].life, 40, "controller seat 0 untouched");
    assert_eq!(w.g.seats[1].life, 40);
    assert_eq!(w.g.seats[3].life, 40);

    // Seat 0 drawing: cast_x is 0, and bit 13 distinguishes seat 0 from none.
    let mut w0 = World::<NoJournal, ()>::new(2, &book, ());
    let _ = w0.main1();
    w0.spawn(1, ANY_DRAW_WATCHER);

    let armed = gx_alloc::check::arm();
    w0.draw_card(0);
    assert_eq!(w0.pending_count(), 1);
    let (_, p0) = w0.first_pending();
    assert_eq!(p0.reserve & 0xFF, 1, "pending reserve byte 0 = seat 0 + 1");

    let dec0 = w0.put_pending_on_stack();
    let top0 = w0.stack_top();
    let sl0 = w0.g.slots[usize::from(top0.slot)];
    assert_eq!(sl0.cast_x, 0, "seat 0 stored as 0 in cast_x");
    assert_ne!(
        sl0.cast_flags & SUBJECT_SEAT,
        0,
        "bit 13 tells seat 0 from none"
    );

    let _ = w0.drain_stack(dec0);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(w0.g.seats[0].life, 39, "seat 0 lost 1 life");
    assert_eq!(w0.g.seats[1].life, 40, "controller seat 1 untouched");
}

/// (b) A combat-damage-to-a-player trigger names the seat that was hit, not
/// the creature's controller.
#[test]
fn combat_damage_to_player_trigger_names_damaged_seat() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let _ = w.main1();
    let raider = w.spawn(0, RAIDER);

    let armed = gx_alloc::check::arm();
    w.act_evs(&[damage(raider.to_u32(), 3, 2, true)]);
    assert_eq!(w.pending_count(), 1);
    let (_, p) = w.first_pending();
    assert_eq!(p.reserve & 0xFF, 4, "pending reserve byte 0 = seat 3 + 1");

    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(sl.cast_x, 3);
    assert_ne!(sl.cast_flags & SUBJECT_SEAT, 0);

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(
        w.g.seats[3].life, 36,
        "damaged seat 3 took 2 combat damage and lost 2 more life to trigger"
    );
    assert_eq!(w.g.seats[0].life, 40, "controller seat 0 untouched");
    assert_eq!(w.g.seats[1].life, 40);
    assert_eq!(w.g.seats[2].life, 40);
}

/// (c) Object-event triggers (enters and dies) leave `cast_flags & SUBJECT_SEAT == 0`,
/// keep their subject LKI row, and resolve with `ctx.event_a == 0`.
#[test]
fn object_event_triggers_keep_lki_and_zero_event_a() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let _ = w.main1();
    w.spawn(1, ENTERS_WATCHER);
    w.spawn(1, DIES_WATCHER);

    // Enters trigger: live object subject, reserve == 0, SUBJECT_SEAT clear, ctx.event_a == 0.
    let armed = gx_alloc::check::arm();
    let vole = w.spawn(2, VOLE);
    assert_eq!(w.pending_count(), 1);
    let (_, pe) = w.first_pending();
    assert_eq!(pe.reserve, 0);

    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(sl.cast_flags & SUBJECT_SEAT, 0);
    assert_eq!(sl.cast_x, 0);
    let _ = w.drain_stack(dec);
    assert_eq!(
        w.g.seats[1].life, 41,
        "ctx.event_a == 0 -> controller gains 0 + 1 = 1 life"
    );

    // Dies trigger: departed object subject holds an LKI row in cast_x, SUBJECT_SEAT clear.
    let die_ev = Event::zone_move(
        0,
        vole.to_u32(),
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Destroy,
    );
    w.act_evs(&[die_ev]);
    assert_eq!(w.pending_count(), 1);
    let (_, pd) = w.first_pending();
    assert_eq!(pd.reserve, 0);
    assert_ne!(pd.subject_lki, NO_LKI, "dying creature holds a subject LKI");
    let expected_lki = pd.subject_lki;

    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(sl.cast_flags & SUBJECT_SEAT, 0);
    assert_eq!(sl.cast_x, expected_lki + 1, "cast_x holds subject LKI + 1");

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(w.g.seats[1].life, 42, "ctx.event_a == 0 -> +1 life");
    assert!(
        zone::bit(&w.g.lki_free, usize::from(expected_lki)),
        "dies trigger released its subject LKI row on PopStack"
    );
}

/// (d) Countering/removing a player-subject triggered ability releases no LKI
/// row (even when an LKI row exists at the index `cast_x - 1` would name),
/// copying it (`CopyStack`) preserves `cast_x` and `SUBJECT_SEAT` (bit 13)
/// without touching LKI refcounts, and rolling back to a mark before
/// `TriggerPut` restores `cast_x` and `cast_flags` bytes exactly.
#[test]
fn countered_or_copied_player_trigger_keeps_lki_and_rollback_restores_bytes() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(5, &book, ());
    let _ = w.main1();
    w.spawn(0, DRAW_WATCHER);
    w.spawn(1, DIES_WATCHER);
    let v0 = w.spawn(2, VOLE);
    let v1 = w.spawn(2, VOLE);
    assert_eq!(w.pending_count(), 0);

    // Occupy two LKI rows (rows 0 and 1) with live pending dies triggers so that
    // a player-subject trigger for seat 2 (`cast_x == 2`, which naive `lki_row`
    // would map to LKI row 1!) would visibly corrupt row 1 if LKI release ran.
    let kill = |o: ObjRef| {
        Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(2), Pos::Top),
            Cause::Destroy,
        )
    };
    w.act_evs(&[kill(v0)]);
    w.act_evs(&[kill(v1)]);
    assert_eq!(w.pending_count(), 2);
    let lki_free_before = w.g.lki_free;
    let lki_refs_before = [w.g.lki[0].refs, w.g.lki[1].refs];
    assert!(
        !zone::bit(&lki_free_before, 0) && !zone::bit(&lki_free_before, 1),
        "LKI rows 0 and 1 are in use"
    );

    // Seat 2 draws -> third pending row with reserve byte 0 = 3 (seat 2 + 1).
    let armed = gx_alloc::check::arm();
    w.draw_card(2);
    let draw_row = (0..w.g.pending.len())
        .find(|&i| !zone::bit(&w.g.pending_free, i) && (w.g.pending[i].reserve & 0xFF) == 3)
        .expect("draw pending row");
    let draw_p = w.g.pending[draw_row];

    // Push a triggered ability object and run TriggerPut under an undo mark.
    let free_slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free slot");
    let batch = next_batch(&mut *w.g).expect("batch");
    let push_ev = Event::new(K::PushAbility, batch)
        .with_seat(draw_p.controller)
        .with_a(free_slot as u32)
        .with_b(draw_p.source)
        .with_c(u32::from(draw_p.ability))
        .with_flags(push_ability::PROGRAM_FLAG);
    let ab_ref =
        emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &push_ev, &[]).expect("push ability");
    let before_cast_x = w.g.slots[usize::from(ab_ref.slot)].cast_x;
    let before_cast_flags = w.g.slots[usize::from(ab_ref.slot)].cast_flags;

    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("open mark");
    let put_batch = next_batch(&mut *w.g).expect("put batch");
    let put_ev = Event::new(K::TriggerPut, put_batch)
        .with_a(ab_ref.to_u32())
        .with_c(draw_row as u32)
        .with_cause(trig_put::PUT);
    emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &put_ev, &[]).expect("trigger put");
    assert_eq!(w.g.slots[usize::from(ab_ref.slot)].cast_x, 2);
    assert_ne!(
        w.g.slots[usize::from(ab_ref.slot)].cast_flags & SUBJECT_SEAT,
        0
    );

    // Roll back to the mark taken before TriggerPut: cast_x and cast_flags
    // bytes are restored exactly.
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[])
        .expect("rollback");
    assert_eq!(w.g.slots[usize::from(ab_ref.slot)].cast_x, before_cast_x);
    assert_eq!(
        w.g.slots[usize::from(ab_ref.slot)].cast_flags,
        before_cast_flags
    );
    assert!(
        !zone::bit(&w.g.pending_free, draw_row),
        "pending row restored"
    );

    // Re-apply TriggerPut without rolling back, then test CopyStack and PopStack.
    let put_batch2 = next_batch(&mut *w.g).expect("put batch 2");
    let put_ev2 = Event::new(K::TriggerPut, put_batch2)
        .with_a(ab_ref.to_u32())
        .with_c(draw_row as u32)
        .with_cause(trig_put::PUT);
    emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &put_ev2, &[]).expect("trigger put 2");

    // `copies.rs` copies `cast_x` and `cast_flags` intact: bit 13 (`SUBJECT_SEAT`)
    // travels with the copy, and `copy_lki_deltas` skips the seat in `cast_x`.
    let copy_slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free copy slot");
    let copy_dst = ObjRef {
        slot: copy_slot as u16,
        incarnation: w.g.slots[copy_slot].incarnation,
    };
    let copy_ev = Event::new(K::CopyStack, next_batch(&mut *w.g).expect("copy batch"))
        .with_a(copy_dst.to_u32())
        .with_b(ab_ref.to_u32())
        .with_seat(0);
    let copy_ref =
        emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &copy_ev, &[]).expect("copy stack");
    assert_eq!(w.g.slots[usize::from(copy_ref.slot)].cast_x, 2);
    assert_ne!(
        w.g.slots[usize::from(copy_ref.slot)].cast_flags & SUBJECT_SEAT,
        0,
        "CopyStack preserves SUBJECT_SEAT bit 13"
    );
    assert_eq!(w.g.lki_free, lki_free_before);
    assert_eq!([w.g.lki[0].refs, w.g.lki[1].refs], lki_refs_before);

    // Counter (PopStack) both the copy and the original: LKI free mask and
    // refcounts stay completely untouched.
    let pop_copy = Event::new(K::PopStack, next_batch(&mut *w.g).expect("pop copy batch"))
        .with_a(copy_ref.to_u32())
        .with_cause(Cause::Counter as u8);
    emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &pop_copy, &[]).expect("pop copy");
    let pop_orig = Event::new(K::PopStack, next_batch(&mut *w.g).expect("pop orig batch"))
        .with_a(ab_ref.to_u32())
        .with_cause(Cause::Counter as u8);
    emit::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), &pop_orig, &[]).expect("pop orig");

    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(
        w.g.lki_free, lki_free_before,
        "PopStack of a player-subject trigger releases no LKI row"
    );
    assert_eq!(
        [w.g.lki[0].refs, w.g.lki[1].refs],
        lki_refs_before,
        "LKI refcounts at row 1 (cast_x - 1) are untouched"
    );
}

/// `GainLife`, `LoseLife`, and batch triggers: `GainLife`/`LoseLife` carry the
/// event's seat into `ctx.event_a`, while a batch trigger writes `reserve == 0`.
#[test]
fn life_events_and_batch_trigger_subject_byte() {
    let book = Book::new();

    // GainLife only
    let mut wg = World::<NoJournal, ()>::new(7, &book, ());
    let _ = wg.main1();
    wg.spawn(0, GAIN_WATCHER);
    let armed = gx_alloc::check::arm();
    wg.act_evs(&[Event::new(K::GainLife, 0).with_seat(3).with_b(5)]);
    assert_eq!(wg.pending_count(), 1);
    assert_eq!(wg.first_pending().1.reserve & 0xFF, 4);
    let dec = wg.put_pending_on_stack();
    let _ = wg.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(wg.g.seats[3].life, 44, "seat 3 gained 5 then lost 1");
    assert_eq!(wg.g.seats[0].life, 40, "controller untouched");

    // LoseLife only
    let mut wl = World::<NoJournal, ()>::new(8, &book, ());
    let _ = wl.main1();
    wl.spawn(0, LOSE_WATCHER);
    let armed = gx_alloc::check::arm();
    wl.act_evs(&[Event::new(K::LoseLife, 0).with_seat(2).with_b(5)]);
    assert_eq!(wl.pending_count(), 1);
    assert_eq!(wl.first_pending().1.reserve & 0xFF, 3);
    let dec = wl.put_pending_on_stack();
    let _ = wl.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(wl.g.seats[2].life, 36, "seat 2 lost 5 then gained 1");
    assert_eq!(wl.g.seats[0].life, 40, "controller untouched");

    // Batch trigger writes reserve == 0.
    let mut wb = World::<NoJournal, ()>::new(9, &book, ());
    let _ = wb.main1();
    wb.spawn(0, BATCH_DRAW_WATCHER);
    let armed = gx_alloc::check::arm();
    wb.draw_card(2);
    assert_eq!(wb.pending_count(), 1);
    assert_eq!(
        wb.first_pending().1.reserve,
        0,
        "batch trigger writes reserve == 0"
    );
    assert_eq!(armed.disarm(), 0);
}
