//! A player-event trigger carries its event's seat to the resolving ability
//! in `ctx.event_a` via `Pending.reserve` byte 0 and the stack object's facts
//! word `REF_SEAT` (seat + 1, D-ARCH1; `cast_flags` bit 13 stays clear) (D-M5; CR 603.2, 120.3;
//! docs/hld/08-triggers.md).
//!
//! Every engine call runs with the allocation guard armed (`gx_alloc::check::arm`).

gx_alloc::install!();

mod player_subject_support;

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::damage;
use gx_state::event::emit::{NO_LKI, trig_put};
use gx_state::event::{
    EmitStore, Event, EventKind as K, emit, next_batch, open_mark, push_ability, rollback,
};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::PullCx;
use player_subject_support::{
    ANY_DRAW_WATCHER, BATCH_DRAW_WATCHER, Book, DECK, DIES_WATCHER, DRAW_WATCHER, ENTERS_WATCHER,
    GAIN_WATCHER, LOSE_WATCHER, RAIDER, STEP_WATCHER, TAP_WATCHER, VOLE,
};

type St = n4::Store;
type Dv = n4::Derived;

/// `cast_flags` bit 13: reserve since D-ARCH1 (it once marked a seat in `cast_x`).
const BIT_13: u16 = 1 << 13;

/// The `REF_SEAT` value (seat + 1, 0 none) of the stack object at `slot`.
fn ref_seat<J: Journal, L: FullLog>(w: &World<'_, J, L>, slot: u16) -> u64 {
    facts::get(w.g.facts[usize::from(slot)], facts::REF_SEAT)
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

    fn library_len(&mut self, who: u8) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(usize::from(who))).len()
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
/// with only `REF_SEAT` = 1 distinguishing seat 0 from "none").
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
    assert_eq!(ref_seat(&w, top.slot), 3, "REF_SEAT = seat 2 + 1");
    assert_eq!(sl.cast_x, 0, "cast_x holds no LKI row");
    assert_eq!(sl.cast_flags & BIT_13, 0, "cast_flags bit 13 stays clear");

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
    assert_eq!(sl0.cast_x, 0, "cast_x holds no LKI row");
    assert_eq!(
        ref_seat(&w0, top0.slot),
        1,
        "REF_SEAT tells seat 0 from none"
    );

    let _ = w0.drain_stack(dec0);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(w0.g.seats[0].life, 39, "seat 0 lost 1 life");
    assert_eq!(w0.g.seats[1].life, 40, "controller seat 1 untouched");
}

/// CR 121.4: a draw from an empty library draws no card, so a "whenever a
/// player draws a card" trigger does not fire; the attempt still sets the
/// drew-from-empty flag (704.5b).
#[test]
fn empty_library_draw_fires_no_draw_trigger() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let _ = w.main1();
    while w.library_len(2) > 0 {
        w.draw_card(2);
    }
    w.spawn(0, DRAW_WATCHER);

    w.act_evs(&[Event::new(K::Draw, 0).with_seat(2).with_a(0)]);
    assert_eq!(w.pending_count(), 0, "no card drawn, no trigger");
    assert_ne!(
        w.g.seats[2].flags & zone::DREW_EMPTY,
        0,
        "the attempt is still recorded"
    );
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
    assert_eq!(ref_seat(&w, top.slot), 4, "REF_SEAT = seat 3 + 1");
    assert_eq!(sl.cast_x, 0);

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

/// (c) An object-event trigger names the controller its object had at the
/// event (CR 603.2, 603.10a): an enters trigger (live subject) carries the
/// seat in `Pending.reserve` byte 0, which `TriggerPut` writes to `cast_x`
/// with `REF_SEAT`; a dies trigger (departed subject) keeps its subject
/// LKI row in `cast_x` and resolves `ctx.event_a` from that row's controller,
/// releasing the row on `PopStack`.
#[test]
fn object_event_triggers_name_the_objects_controller() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let _ = w.main1();
    w.spawn(1, ENTERS_WATCHER);
    w.spawn(1, DIES_WATCHER);

    // Enters trigger: live object subject controlled by seat 2.
    let armed = gx_alloc::check::arm();
    let vole = w.spawn(2, VOLE);
    assert_eq!(w.pending_count(), 1);
    let (_, pe) = w.first_pending();
    assert_eq!(
        pe.reserve & 0xFF,
        3,
        "reserve byte 0 = controller seat 2 + 1"
    );
    assert_eq!(pe.subject_lki, NO_LKI, "a live subject holds no LKI row");

    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(
        ref_seat(&w, top.slot),
        3,
        "REF_SEAT = controller seat 2 + 1"
    );
    assert_eq!(sl.cast_x, 0, "no LKI row");
    let _ = w.drain_stack(dec);
    assert_eq!(
        w.g.seats[1].life, 43,
        "ctx.event_a == seat 2 -> controller gains 2 + 1 = 3 life"
    );
    assert_eq!(w.g.seats[0].life, 40, "seat 0 is untouched");

    // Dies trigger: departed object subject keeps an LKI row in cast_x, and
    // the row's controller is the player the event named.
    let die_ev = Event::zone_move(
        0,
        vole.to_u32(),
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Destroy,
    );
    w.act_evs(&[die_ev]);
    assert_eq!(w.pending_count(), 1);
    let (_, pd) = w.first_pending();
    assert_eq!(
        pd.reserve & 0xFF,
        3,
        "reserve byte 0 = controller seat 2 + 1"
    );
    assert_ne!(pd.subject_lki, NO_LKI, "dying creature holds a subject LKI");
    let expected_lki = pd.subject_lki;

    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let sl = w.g.slots[usize::from(top.slot)];
    assert_eq!(
        ref_seat(&w, top.slot),
        0,
        "a departed subject names no REF_SEAT"
    );
    assert_eq!(sl.cast_x, expected_lki + 1, "cast_x holds subject LKI + 1");

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(
        w.g.seats[1].life, 46,
        "ctx.event_a == seat 2 -> controller gains 3 more life"
    );
    assert_eq!(w.g.seats[0].life, 40, "seat 0 is untouched");
    assert!(
        zone::bit(&w.g.lki_free, usize::from(expected_lki)),
        "dies trigger released its subject LKI row on PopStack"
    );
}

/// (d) Countering/removing a player-subject triggered ability releases no LKI
/// row (even when an LKI row exists at the index `cast_x - 1` would name),
/// copying it (`CopyStack`) preserves `REF_SEAT`
/// without touching LKI refcounts, and rolling back to a mark before
/// `TriggerPut` restores `cast_x` and `cast_flags` bytes exactly.
#[test]
fn countered_or_copied_player_trigger_keeps_lki_and_rollback_restores_bytes() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(5, &book, ());
    let _ = w.main1();
    let watcher = w.spawn(0, DRAW_WATCHER);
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
        .find(|&i| {
            !zone::bit(&w.g.pending_free, i)
                && w.g.pending[i].source == watcher.to_u32()
                && (w.g.pending[i].reserve & 0xFF) == 3
        })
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
    assert_eq!(ref_seat(&w, ab_ref.slot), 3);
    assert_eq!(w.g.slots[usize::from(ab_ref.slot)].cast_x, 0);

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
    assert_eq!(ref_seat(&w, ab_ref.slot), 0, "rollback clears REF_SEAT");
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

    // `copies.rs` carries the facts word's `COPY_MASK` bits (CR 707.10): `REF_SEAT`
    // travels with the copy, and `copy_lki_deltas` sees no LKI row in `cast_x`.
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
    assert_eq!(w.g.slots[usize::from(copy_ref.slot)].cast_x, 0);
    assert_eq!(
        ref_seat(&w, copy_ref.slot),
        3,
        "CopyStack keeps REF_SEAT (COPY_MASK)"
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

/// (e) A step's trigger names the seat whose step began (CR 500.1, 603.2),
/// and a tap trigger names the tapped permanent's controller (CR 701.26a):
/// both ride `Pending.reserve` byte 0 into `REF_SEAT`.
#[test]
fn step_and_tap_triggers_name_the_seat_the_event_names() {
    let book = Book::new();
    let mut w = World::<NoJournal, ()>::new(6, &book, ());
    let _ = w.main1();
    w.spawn(0, STEP_WATCHER);

    let armed = gx_alloc::check::arm();
    // Seat 3's upkeep begins: the step's own seat, never the first seat.
    let step_ev = Event::new(K::StepBegin, 0)
        .with_seat(3)
        .with_c(u32::from(id::UPKEEP));
    w.act_evs(&[step_ev]);
    assert_eq!(w.pending_count(), 1);
    let (_, p) = w.first_pending();
    assert_eq!(p.reserve & 0xFF, 4, "seat 3 + 1");
    let dec = w.put_pending_on_stack();
    let top_slot = w.stack_top().slot;
    let sl = w.g.slots[usize::from(top_slot)];
    assert_eq!(ref_seat(&w, top_slot), 4, "REF_SEAT holds the step's seat");
    assert_eq!(sl.cast_x, 0);
    let _ = w.drain_stack(dec);
    assert_eq!(
        w.g.seats[0].life, 44,
        "controller gains seat 3 + 1 = 4 life"
    );
    assert_eq!(w.g.seats[3].life, 40, "the named seat is not the gainer");

    // A permanent seat 2 controls becomes tapped.
    let vole = w.spawn(2, VOLE);
    w.spawn(0, TAP_WATCHER);
    let tap_ev = Event::tap(0, vole.to_u32());
    w.act_evs(&[tap_ev]);
    assert_eq!(w.pending_count(), 1);
    let (_, p) = w.first_pending();
    assert_eq!(p.reserve & 0xFF, 3, "controller seat 2 + 1");
    let dec = w.put_pending_on_stack();
    let top_slot = w.stack_top().slot;
    let sl = w.g.slots[usize::from(top_slot)];
    assert_eq!(
        ref_seat(&w, top_slot),
        3,
        "REF_SEAT holds the tapped permanent's controller"
    );
    assert_eq!(sl.cast_x, 0);
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0, "zero allocations");
    assert_eq!(
        w.g.seats[0].life, 47,
        "controller gains seat 2 + 1 = 3 life"
    );
    assert_eq!(
        w.g.seats[2].life, 40,
        "the tapped permanent's controller is named"
    );
}
