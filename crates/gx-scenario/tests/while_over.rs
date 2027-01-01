//! CR 611.2b, 603.3: "for as long as you control this" of a trigger that is not on the stack yet. The
//! source is phased out and in while the trigger waits, so its duration has ended and the effect does
//! nothing; a trigger that fires afterwards has a duration of its own. Saved and loaded or undone, the
//! game goes the same way.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, priority, step};
use gx_core::legal::{class, code};
use gx_core::marks::link::WHILE_OVER;
use gx_core::marks::used_rows;
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::{Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{CardMasks, Face, Op, Part, Program, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, ViewId, pull};

type St = n4::Store;
const SRC: u16 = 2;
const RT: u16 = 40;

/// "Whenever a creature enters, this gets +1/+1 for as long as you control it."
const CONTROLLED: &str = "LOAD r0, ctx.self\nADD_EFFECT #0, r0, #4\nRET";
/// "... tap this. It gets +1/+1 for as long as it remains tapped."
const TAP_FIRST: &str = "LOAD r0, ctx.self\nTAP r0\nADD_EFFECT #0, r0, #8\nRET";
/// "... this gets +1/+1 for as long as it remains tapped. Tap it."
const TAP_LAST: &str = "LOAD r0, ctx.self\nADD_EFFECT #0, r0, #8\nTAP r0\nRET";
/// "... this phases in. It gets +1/+1 for as long as you control it."
const PHASE_FIRST: &str = "LOAD r0, ctx.self\nPHASE_IN r0\nADD_EFFECT #0, r0, #4\nRET";

/// The card whose trigger does what the text says.
struct Cards(Vec<Instr>);

impl Cards {
    fn new(text: &str) -> Self {
        let mut ops = [Instr::ZERO; 6];
        let n = assemble(text, &mut ops).expect("the text");
        Self(ops[..n].to_vec())
    }
    fn row(&self) -> Trigger<'_> {
        Trigger {
            on: On::Enter,
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.0,
                regs: 1,
                routine: RT,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Cards {
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn card_masks(&self) -> Option<CardMasks<'_>> {
        Some(CardMasks::default())
    }
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        (r == RT && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: gx_view::ce::part::Filter::default(),
        })
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (c == SRC && i == 0).then(|| self.row())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == RT).then(|| self.row())
    }
}

struct Table {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    prog: Cards,
}

impl Table {
    /// The first main phase of four players, with the source just entered and its trigger waiting.
    fn new() -> (Self, ObjRef) {
        Self::of(CONTROLLED)
    }
    fn of(text: &str) -> (Self, ObjRef) {
        let mut t = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: Cards::new(text),
        };
        t.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&[1; 16]; 4];
        let setup = Setup { decks: &decks, life: 40, format: 0 };
        t.with(|cx| game::start(cx, &setup).expect("start"));
        let mut out = t.drive(None);
        while let Outcome::Decision(dec) = out {
            let main = t.g.turn_plan.cursor == gx_core::control::step::id::MAIN1;
            if dec.kind == DecisionKind::Priority && main {
                break;
            }
            out = t.answer(&dec);
        }
        let src = t.enter(SRC);
        (t, src)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Undo, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }
    fn drive(&mut self, act: Option<(u32, u16)>) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        match act {
            None => step::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((tag, i)) => apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i),
        }
        .expect("a step")
    }
    /// Passes, or takes the first option.
    fn answer(&mut self, dec: &gx_core::control::Decision) -> Outcome {
        let pass = code(class::PASS, 0);
        let all = &self.x.legal[..usize::from(dec.count)];
        let i = all.iter().position(|&c| c == pass).unwrap_or(0);
        self.drive(Some((dec.tag, i as u16)))
    }
    fn act(&mut self, ev: Event) {
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        act::act::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, &[ev], &[], &[])
            .expect("a batch");
    }
    /// Player 0 puts a new `card` onto the battlefield.
    fn enter(&mut self, card: u16) -> ObjRef {
        let slot = u32::from(self.g.header.slot_high);
        let made = Event::zone_move(0, slot, pack_dest(zone::hand(0), Pos::Top), Cause::Create)
            .with_b(u32::from(card));
        let o = emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &made, &[]).expect("a card");
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        self.act(Event::zone_move(0, o.to_u32(), to, Cause::Effect));
        self.g.obj(o.slot).expect("on the battlefield")
    }
    fn phase_out_and_in(&mut self, o: ObjRef) {
        self.each(o, &[K::PhaseOut, K::PhaseIn]);
    }
    fn each(&mut self, o: ObjRef, kinds: &[K]) {
        for &k in kinds {
            self.act(Event::new(k, 0).with_a(o.to_u32()));
        }
    }
    fn marks(&self) -> Vec<(u32, u16)> {
        used_rows(&self.g.links_free, self.g.links.len())
            .map(|i| self.g.links[i])
            .filter(|l| l.link == WHILE_OVER)
            .map(|l| (l.owner, l.value))
            .collect()
    }
    /// The game saved and loaded into a new process: nothing derived is kept.
    fn reload(&mut self) {
        let mut blob = vec![0; St::MAX_BYTES];
        let n = self.g.encode(&mut blob).expect("saves");
        let mut g = Box::new(St::EMPTY);
        g.decode(&blob[..n]).expect("loads");
        (self.g, self.d, self.x) = (g, Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    }
    /// The waiting triggers go on the stack and resolve; the source's power then.
    fn power_after(&mut self, o: ObjRef) -> i32 {
        self.with(|cx| priority::after_injected(cx).expect("priority"));
        let mut out = self.drive(None);
        let mut seen = 0;
        while let Outcome::Decision(dec) = out {
            if dec.kind == DecisionKind::Priority && !self.stack_is_used() {
                break;
            }
            seen += 1;
            assert!(seen < 40, "the stack never empties");
            out = self.answer(&dec);
        }
        assert!(seen > 0, "no trigger was put on the stack");
        pull(&*self.g, &mut *self.d, &self.prog, &mut *self.x, ViewId::Chars).expect("chars");
        let v = self.d.view();
        i32::from(chars::get(&v, usize::from(o.slot)).expect("the source").power)
    }
    fn stack_is_used(&self) -> bool {
        self.g.slots.iter().any(|s| s.zone == zone::stack(n4::N))
    }
}

#[test]
fn a_waiting_trigger_whose_duration_ended_does_nothing() {
    let (mut t, o) = Table::new();
    assert_eq!(t.power_after(o), 2, "nothing ended: the effect applies");

    for reloads in [[false, false], [true, false], [false, true]] {
        let (mut t, o) = Table::new();
        if reloads[0] {
            t.reload();
        }
        t.phase_out_and_in(o);
        assert_eq!(t.marks().len(), 1, "{reloads:?}");
        if reloads[1] {
            t.reload();
        }
        assert_eq!(t.power_after(o), 1, "{reloads:?}");
        assert!(t.marks().iter().all(|m| m.0 != o.to_u32()), "the source keeps no mark");
    }
}

/// A trigger that fires after the source is back has a duration of its own.
#[test]
fn a_trigger_made_afterwards_applies() {
    let (mut t, o) = Table::new();
    t.phase_out_and_in(o);
    t.enter(1);
    assert_eq!(t.power_after(o), 2);
    assert!(t.marks().iter().all(|m| m.0 != o.to_u32()));
}

#[test]
fn the_mark_of_a_waiting_trigger_is_undone() {
    let (mut t, o) = Table::new();
    let m = open_mark::<Undo, (), St>(&mut *t.g, &()).expect("a mark");
    t.phase_out_and_in(o);
    assert_eq!(t.marks().len(), 1);
    rollback::<Undo, (), St>(&mut *t.g, &mut *t.d, &mut (), m, &mut [Event::ZERO; 8], &[]).expect("undone");
    assert!(t.marks().is_empty());
    assert_eq!(t.power_after(o), 2);
}

/// CR 611.2b, 608.2c: a duration that was over begins again when the resolving ability itself taps the
/// source before the effect would begin. Tapped after that moment, or tapped again by something else
/// before the ability resolves, the effect does nothing.
#[test]
fn the_ability_that_taps_its_source_first_begins_the_duration_again() {
    let untapped = [K::Tap, K::Untap];
    let tapped_again = [K::Tap, K::Untap, K::Tap];
    for (text, before, power) in [
        (TAP_FIRST, &untapped[..], 2),
        (TAP_LAST, &untapped[..], 1),
        (TAP_FIRST, &tapped_again[..], 1),
        (TAP_FIRST, &[][..], 2),
        (TAP_LAST, &[][..], 1),
    ] {
        for reload in [false, true] {
            let (mut t, o) = Table::of(text);
            t.each(o, before);
            assert_eq!(t.marks().len(), usize::from(!before.is_empty()), "{text}");
            if reload {
                t.reload();
            }
            assert_eq!(t.power_after(o), power, "{text} after {} changes", before.len());
        }
    }
}

/// A source that is phased in already phases in no more, so the duration that was over stays over.
#[test]
fn phasing_in_what_is_there_begins_nothing_again() {
    let (mut t, o) = Table::of(PHASE_FIRST);
    t.phase_out_and_in(o);
    assert_eq!(t.power_after(o), 1);
}
