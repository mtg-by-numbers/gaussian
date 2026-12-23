use gx_view::ce::part::features::Features;
use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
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
use gx_view::derive::{Buffer, ViewId};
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
use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};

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
            x: u8::from(card == SWELL),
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
            any_player: false,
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
            zone: 0,
        })
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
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
            act::act::<Full, dyn FullLog, St>(cx.g, cx.d, cx.log, &mut env.derive, rows, &[], &[])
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
