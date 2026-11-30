//! A permanent's own entry modifiers (w10-enter; docs/hld/07-replacement.md
//! "Algorithms", the ETB projection; CR 614.1c, 614.1d, 614.12, 122.6, 107.3m,
//! 701.26a, 800.4a): the entering object's `Program::entry` rewrites its
//! `ZoneMove` before any probe. "Tapped" sets the move's `enter_face::TAPPED`
//! bit, so the permanent is tapped as it enters, with no `Tap` event (it
//! never "becomes tapped"); counters ride in the same batch as `AddCounters`
//! rows naming the object the move makes. Four seats; every engine call
//! runs armed, allocating nothing. Invented card names only.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::enter::{Entry, flags};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, On, Spell, Timing, Trigger, seat, this};
use gx_state::event::emit::rollback;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, ViewId};
use gx_view::repl_index::stub;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature costing `{2}`.
const CARD: u16 = 301;
/// "Stub Slow Marsh": a land, `{T}`: add one mana; it enters tapped.
const MARSH: u16 = 320;
/// "Stub Banded Grub": a 2/2 creature costing `{2}`; it enters with two
/// +1/+1 counters.
const GRUB: u16 = 321;
/// "Stub Swelling Grub": a 0/0 creature costing `{X}`; it enters with X
/// +1/+1 counters.
const SWELL: u16 = 322;
/// "Stub Sullen Grub": a 2/2 creature; it enters tapped with one +1/+1 counter.
const SULLEN: u16 = 323;
/// "Stub Tap Watcher": an enchantment, "whenever a permanent becomes
/// tapped, ..." (CR 701.26a).
const WATCH: u16 = 324;
const ROUTINE: u16 = 9;
const WATCH_R: u16 = 12;
const LAND: u16 = 1 << 8;
const CREATURE: u16 = 1 << 3;
const ENCHANTMENT: u16 = 1 << 5;

const ONE_MANA: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

struct Book {
    ret: [Instr; 2],
}

impl Book {
    fn spell(&self, card: u16) -> Spell<'_> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = if card == SWELL { 0 } else { 2 };
        Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: ROUTINE,
            x: card == SWELL,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            MARSH => (LAND, 0),
            WATCH => (ENCHANTMENT, 0),
            SWELL => (CREATURE, 0),
            _ => (CREATURE, 2),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card != MARSH && card != WATCH).then(|| Book::spell(self, card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| Book::spell(self, CARD))
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == MARSH && i == 0).then_some(Ability {
            cost: [0; 8],
            tap: true,
            mana: true,
            effect: Spell {
                timing: Timing::Instant,
                consts: &ONE_MANA,
                routine: 41,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
        })
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (card == WATCH && i == 0).then(|| self.watcher())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_R).then(|| self.watcher())
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        let plus = counter::PLUS_ONE;
        match card {
            MARSH => Entry {
                flags: flags::TAPPED,
                ..Entry::NONE
            },
            GRUB => Entry {
                flags: 0,
                counters: [(plus, 2), (0, 0)],
                ..Entry::NONE
            },
            SWELL => Entry {
                flags: flags::X0,
                counters: [(plus, 0), (0, 0)],
                ..Entry::NONE
            },
            SULLEN => Entry {
                flags: flags::TAPPED,
                counters: [(plus, 1), (0, 0)],
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
}

impl Book {
    fn watcher(&self) -> Trigger<'_> {
        Trigger {
            on: On::Tapped,
            seat: seat::ANY,
            this: this::ANY,
            filter: ProgFilter::ANY,
            effect: Spell {
                ops: &self.ret,
                regs: 1,
                routine: WATCH_R,
                ..Spell::EMPTY
            },
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 8192]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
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

impl Log {
    fn since(&self, at: usize) -> &[Event] {
        &self.0[at.min(self.1)..self.1.min(self.0.len())]
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 8192]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A card `card` owned and controlled by `owner`, created in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    /// Runs `rows` through `act`, armed.
    fn act(&mut self, rows: &[Event]) -> Acted {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| {
            let env = &mut *cx.env;
            act::act::<Full, Log, St>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[])
        });
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap()
    }

    /// The object now in `o`'s slot.
    fn now(&self, o: ObjRef) -> ObjRef {
        self.g.obj(o.slot).unwrap()
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }

    fn on_battlefield(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].zone == zone::battlefield(n4::N)
    }

    /// Power and toughness of the permanent in `slot` after the layer walk.
    fn pt(&mut self, slot: u16) -> (i16, i16) {
        self.with(|cx| {
            cx.pull(ViewId::Chars).unwrap();
            let v = cx.d.view();
            let s = usize::from(slot);
            (
                chars::power(&v, s).unwrap(),
                chars::toughness(&v, s).unwrap(),
            )
        })
    }

    /// Whether `d` lists a mana ability of the permanent in `slot`.
    fn lists_mana_of(&mut self, d: &Decision, slot: u16) -> bool {
        self.index_where(d, |c| {
            class_of(c) == class::MANA && gx_core::control::activate::split(arg_of(c)).0 == slot
        })
        .is_some()
    }

    /// The `AddCounters` rows logged since `at`, as (object, id, amount, batch).
    fn counter_rows(&self, at: usize) -> Vec<(u32, u8, u32, u16)> {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(K::AddCounters))
            .map(|e| (e.a, (e.c() & 0xff) as u8, e.c() >> 8, e.batch))
            .collect()
    }

    fn logged(&self, at: usize, k: K) -> usize {
        self.log
            .since(at)
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .count()
    }

    /// The batch of the logged `ZoneMove` of the object in `slot` onto the
    /// battlefield since `at`.
    fn entering_batch(&self, at: usize, slot: u16) -> Option<u16> {
        self.log
            .since(at)
            .iter()
            .find(|e| {
                e.event_kind() == Some(K::ZoneMove)
                    && ObjRef::from_u32(e.a).slot == slot
                    && zone::unpack_dest(e.c()).0 == zone::battlefield(n4::N)
            })
            .map(|e| e.batch)
    }
}

fn active(w: &mut W) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

/// The active seat's priority in its precombat main phase.
fn main_phase(w: &mut W, d: Decision) -> Decision {
    let o = w.until(Outcome::Decision(d), |w, d| {
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            && d.seat == active(w)
    });
    decision(o)
}

/// CR 614.1d, 701.26a, 305.1: "Stub Slow Marsh" played as a land enters
/// tapped; its `{T}` mana ability is not listed; a "whenever a permanent
/// becomes tapped" trigger does not fire (no `Tap` event). A marsh created
/// by a token-like `Create` move is not a played land and enters untapped
/// (its mana ability is listed); tapping it does fire the trigger.
#[test]
fn a_land_that_enters_tapped_is_tapped_and_never_becomes_tapped() {
    let (mut w, d0) = W::new(7);
    w.put(WATCH, 2, zone::battlefield(n4::N));
    let me = active(&mut w);
    let untapped = w.put(MARSH, me, zone::battlefield(n4::N));
    let marsh = w.put(MARSH, me, zone::hand(usize::from(me)));
    let d = main_phase(&mut w, d0);
    assert_eq!(d.seat, me);
    let play = w
        .index_where(&d, |c| {
            class_of(c) == class::SPECIAL
                && gx_core::control::land::split(arg_of(c)).0 == marsh.slot
        })
        .expect("the land is playable");
    let at = w.log.1;
    let p = decision(w.apply(&d, play));
    let m = w.now(marsh);
    assert!(w.on_battlefield(m.slot));
    assert!(w.tapped(m), "614.1d: it enters tapped");
    assert_eq!(w.logged(at, K::Tap), 0, "entering tapped is no Tap event");
    assert_eq!(
        w.logged(at, K::TriggerPend),
        0,
        "701.26a: it never became tapped"
    );
    assert_eq!(p.kind, DecisionKind::Priority);
    assert!(
        !w.lists_mana_of(&p, m.slot),
        "a tapped land's {{T}} is not listed"
    );
    assert!(w.lists_mana_of(&p, untapped.slot), "the untapped one's is");
    let at = w.log.1;
    w.act(&[Event::new(K::Tap, 0).with_a(untapped.to_u32())]);
    assert_eq!(
        w.logged(at, K::TriggerPend),
        1,
        "a Tap does fire the trigger"
    );
}

/// Casts the spell in `slot` from `d`'s list with X = `x` when it has X.
fn cast(w: &mut W, d: &Decision, slot: u16, x: Option<u16>) -> Outcome {
    let i = w
        .index_where(d, |c| {
            class_of(c) == class::CAST && gx_core::control::cast::split(arg_of(c)).0 == slot
        })
        .expect("the spell is castable");
    let mut o = w.apply(d, i);
    if let Some(x) = x {
        let xd = decision(o);
        assert_eq!(xd.kind, DecisionKind::Choose, "X is announced");
        o = w.apply(&xd, x.min(xd.count - 1));
    }
    o
}

/// Passes until the stack is empty at a priority decision.
fn resolve_fully(w: &mut W, o: Outcome) -> Decision {
    let stack = usize::from(zone::stack(n4::N));
    decision(w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.g.zones[stack].len == 0
    }))
}

/// Puts `card` in every hand with `n` mana in every pool, passes `d0`,
/// and returns the next priority holder's copy (as an object) and its
/// decision: every spell here is instant speed.
fn held_by_next(w: &mut W, d0: Decision, card: u16, n: u8) -> (ObjRef, Decision) {
    let mut held = [ObjRef::from_u32(0); 4];
    for s in 0..4u8 {
        held[usize::from(s)] = w.put(card, s, zone::hand(usize::from(s)));
        w.add_mana(s, n);
    }
    let d = decision(w.apply(&d0, 0));
    (held[usize::from(d.seat)], d)
}

/// CR 122.6, 614.1c: "Stub Banded Grub" resolves and enters with two
/// +1/+1 counters, put by one `AddCounters` row of amount 2 in its entering
/// batch, naming the object the move made: what a "whenever counters are
/// put" trigger sees, once, with that amount. It is not tapped.
#[test]
fn a_creature_enters_with_its_counters_in_its_entering_batch() {
    let (mut w, d0) = W::new(3);
    let grub = held_by_next(&mut w, d0, GRUB, 2);
    let d = grub.1;
    let grub = grub.0;
    let at = w.log.1;
    let o = cast(&mut w, &d, grub.slot, None);
    resolve_fully(&mut w, o);
    let g = w.now(grub);
    assert!(w.on_battlefield(g.slot));
    assert!(!w.tapped(g));
    assert_eq!(w.pt(g.slot), (4, 4), "two +1/+1 counters");
    let rows = w.counter_rows(at);
    let batch = w.entering_batch(at, g.slot).expect("it entered");
    assert_eq!(rows, vec![(g.to_u32(), counter::PLUS_ONE, 2, batch)]);
}

/// CR 107.3m, 122.6: "Stub Swelling Grub", cast with X = 3, enters with
/// three +1/+1 counters: the amount is the X it was cast with.
#[test]
fn an_x_creature_enters_with_x_counters() {
    let (mut w, d0) = W::new(5);
    let swell = held_by_next(&mut w, d0, SWELL, 3);
    let d = swell.1;
    let swell = swell.0;
    let at = w.log.1;
    let o = cast(&mut w, &d, swell.slot, Some(3));
    resolve_fully(&mut w, o);
    let s = w.now(swell);
    assert!(w.on_battlefield(s.slot), "a 0/0 with three counters lives");
    assert_eq!(w.pt(s.slot), (3, 3));
    assert_eq!(w.counter_rows(at).len(), 1);
}

/// CR 800.4a, 614.12: "Stub Banded Grub" resolves while a "Stub May Enter"
/// permanent makes its entering batch wait on a replacement choice. A
/// bystander concedes at that choice: the `AddCounters` row names the
/// object the move will make, which does not exist yet; it is kept with
/// the move, and the creature enters with its counters.
#[test]
fn the_counters_row_survives_a_bystanders_concession() {
    let (mut w, d0) = W::new(3);
    let holder = (d0.seat + 2) % 4;
    w.put(stub::MAY_ENTER, holder, zone::battlefield(n4::N));
    for s in 0..4 {
        w.put(GRUB, s, zone::hand(usize::from(s)));
        w.add_mana(s, 2);
    }
    let d = decision(w.apply(&d0, 0));
    let caster = d.seat;
    let grub = w
        .with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(caster)))
                .iter()
                .copied()
                .find(|&s| r.slots[usize::from(s)].card == GRUB)
        })
        .expect("the caster holds a grub");
    let at = w.log.1;
    let o = cast(&mut w, &d, grub, None);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    assert!(
        matches!(o, Outcome::Decision(_)),
        "the entry waits on a choice"
    );
    let by = (0..4u8).find(|&s| s != caster && s != holder).unwrap();
    let armed = gx_alloc::check::arm();
    let left = w.with(|cx| game::leave(cx, 1 << by));
    assert_eq!(armed.disarm(), 0);
    assert_eq!(left, Ok(true));
    let o = w.step();
    resolve_fully(&mut w, o);
    assert!(w.on_battlefield(grub), "it entered");
    assert_eq!(w.pt(grub), (4, 4), "with its two counters");
    assert_eq!(w.counter_rows(at).len(), 1);
}

/// CR 614.1c, 122.6: a permanent put onto the battlefield by an effect (an
/// exec `MOVE` to the battlefield, not cast and not played) enters tapped
/// and with its counter too. Its X is 0: it was not cast (107.3m).
#[test]
fn an_effect_that_puts_it_onto_the_battlefield_applies_its_entry() {
    let (mut w, _) = W::new(9);
    let sullen = w.put(SULLEN, 1, zone::hand(1));
    let swell = w.put(SWELL, 1, zone::hand(1));
    let mut ops = [Instr::ZERO; 4];
    let n = assemble("MOVE r0, #2, #0\nMOVE r1, #2, #0\nRET", &mut ops).unwrap();
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 64];
    let mut payload = [0u16; 128];
    let at = w.log.1;
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(1, 1),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&*BOOK, &mut *w.x),
        },
    );
    ex.regs.r[0] = sullen.to_u32();
    ex.regs.r[1] = swell.to_u32();
    let r = ex.run::<Full, Log, St, _>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut StoreRng,
        &routine,
        1000,
    );
    assert_eq!(armed.disarm(), 0, "exec allocated");
    r.unwrap();
    let s = w.now(sullen);
    assert!(w.on_battlefield(s.slot));
    assert!(w.tapped(s), "it enters tapped");
    assert_eq!(w.logged(at, K::Tap), 0);
    assert_eq!(
        w.counter_rows(at).len(),
        1,
        "one counter row; X 0 puts none"
    );
    assert_eq!(w.pt(s.slot), (3, 3));
}

/// D6, CR 614.1c, 614.1d: an entering batch with a tapped entry and a counter,
/// rolled back to the mark before it, restores the slot byte for byte.
#[test]
fn rollback_restores_the_entering_slot_byte_for_byte() {
    let (mut w, _) = W::new(11);
    let sullen = w.put(SULLEN, 2, zone::hand(2));
    let before = w.g.slots[sullen.slot as usize];
    let spill = w.g.counter_spill;
    let h = open_mark::<Full, Log, St>(&mut w.g, &w.log).unwrap();
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv = Event::zone_move(0, sullen.to_u32(), to, Cause::Effect);
    assert!(matches!(w.act(&[mv]), Acted::Done { emitted: 2, .. }));
    let s = w.now(sullen);
    assert!(w.tapped(s));
    assert_eq!(w.pt(s.slot), (3, 3));
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    rollback::<Full, Log, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.slots[sullen.slot as usize], before);
    assert_eq!(w.g.counter_spill, spill, "the counter cells too");
}

/// A program with no entries pays one bool per batch: a creature with no
/// entry enters as proposed, one row.
#[test]
fn a_creature_with_no_entry_enters_as_proposed() {
    let (mut w, _) = W::new(13);
    let c = w.put(CARD, 3, zone::hand(3));
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv = Event::zone_move(0, c.to_u32(), to, Cause::Effect);
    assert!(matches!(w.act(&[mv]), Acted::Done { emitted: 1, .. }));
    assert!(!w.tapped(w.now(c)));
}

// ---- 614.12, 122.6: a redirected entry puts no counters (issue #693) ----

/// "Stub May Exile Entering" (`stub::MAY_EXILE_ENTERING`): "if a creature
/// would enter, exile it instead" (optional; choice 0 applies it, 1
/// declines).
fn exile_holder(w: &mut W, d0: &Decision) -> u8 {
    let holder = (d0.seat + 2) % 4;
    w.put(stub::MAY_EXILE_ENTERING, holder, zone::battlefield(n4::N));
    holder
}

/// The count of +1/+1 counters on the object in `slot`.
fn plus_ones(w: &W, slot: u16) -> u32 {
    gx_view::sba_cand::counters_in(
        &w.g.counter_spill,
        &w.g.slots[usize::from(slot)],
        counter::PLUS_ONE,
    )
}

/// Casts "Stub Banded Grub" with the exile replacement in play, answers
/// its choice with `pick`, resolves, and returns (world, the grub, the log
/// position before the cast).
fn cast_grub_under_exile(pick: u16) -> (W, ObjRef, usize) {
    let (mut w, d0) = W::new(3);
    exile_holder(&mut w, &d0);
    for s in 0..4 {
        w.put(GRUB, s, zone::hand(usize::from(s)));
        w.add_mana(s, 2);
    }
    let d = decision(w.apply(&d0, 0));
    let caster = d.seat;
    let grub = w
        .with(|cx| {
            let r = cx.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(caster)))
                .iter()
                .copied()
                .find(|&s| r.slots[usize::from(s)].card == GRUB)
        })
        .expect("the caster holds a grub");
    let at = w.log.1;
    let o = cast(&mut w, &d, grub, None);
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Replace));
    let choice = decision(o);
    let o = w.apply(&choice, pick);
    resolve_fully(&mut w, o);
    let obj = w.g.obj(grub).unwrap();
    (w, obj, at)
}

/// CR 614.12, 122.6, 614.1c: "Stub Banded Grub" would enter with two +1/+1
/// counters, but the chosen replacement exiles it instead: it ends in
/// exile, no `AddCounters` row is applied and no counter is on the card.
#[test]
fn a_creature_exiled_instead_of_entering_gets_no_counters() {
    let (w, grub, at) = cast_grub_under_exile(0);
    assert_eq!(w.g.slots[usize::from(grub.slot)].zone, zone::exile(n4::N));
    assert!(w.counter_rows(at).is_empty(), "no counter row applied");
    assert_eq!(
        plus_ones(&w, grub.slot),
        0,
        "no counters on the exiled card"
    );
}

/// CR 614.12, 122.6: the same cast with the replacement declined enters
/// with its two counters, as before.
#[test]
fn a_declined_exile_leaves_the_entry_counters_alone() {
    let (mut w, grub, at) = cast_grub_under_exile(1);
    assert!(w.on_battlefield(grub.slot));
    assert_eq!(w.counter_rows(at).len(), 1);
    assert_eq!(plus_ones(&w, grub.slot), 2);
    assert_eq!(w.pt(grub.slot), (4, 4));
}

/// CR 614.12, 122.6, 111.7: a token that would enter with counters and is
/// exiled instead is never made, and no counter row is applied; the row is
/// dropped, not held. Rolling the whole batch back restores the store byte
/// for byte (D6).
#[test]
fn a_token_exiled_instead_of_entering_has_no_counter_row() {
    let (mut w, d0) = W::new(17);
    exile_holder(&mut w, &d0);
    let slot = w.next;
    w.next += 1;
    let before = (w.g.slots[usize::from(slot)], w.g.counter_spill);
    let h = open_mark::<Full, Log, St>(&mut w.g, &w.log).unwrap();
    let at = w.log.1;
    let to = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mv =
        Event::zone_move(0, u32::from(slot), to, Cause::Create).with_b(u32::from(GRUB) | 1 << 24);
    assert!(matches!(w.act(&[mv]), Acted::Suspended { .. }));
    let o = w.step();
    let choice = decision(o);
    w.apply(&choice, 0);
    assert!(w.counter_rows(at).is_empty(), "no counter row applied");
    assert_eq!(plus_ones(&w, slot), 0);
    assert!(!w.on_battlefield(slot), "no token entered");
    let mut keeps = [Event::ZERO; 4];
    let armed = gx_alloc::check::arm();
    rollback::<Full, Log, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!((w.g.slots[usize::from(slot)], w.g.counter_spill), before);
}
