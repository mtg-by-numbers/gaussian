//! Modal triggered abilities at runtime: the controller chooses one mode as
//! the ability is put on the stack, only that mode's targets are chosen, and
//! the resolution executes the mode chosen (CR 603.3c, 700.2a, 700.2c, 608.2b).
//!
//! Invented cards, all "When this enters, choose one —":
//!
//! - `GAIN_OR_DRAW`: you gain 3 life; draw a card.
//! - `DESTROY_OR_GAIN`: destroy target creature; you gain 2 life.
//! - `DOOM_OR_SMASH`: destroy target creature; destroy target artifact.
//! - `SELF_GROUP`: a 4/4 batch trigger reading its event group, with the two
//!   untargeted modes above.
//!
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::cast;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, apply, frame_at, step,
};
use gx_core::exec::zone_code;
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{ModePick, On, PickBy, Spell, Target, Trigger, seat, this};
use gx_state::event::EmitStore;
use gx_state::event::emit::{
    DECISION_PENDING, GROUP_TAG, MODE_TAG, ability_group, ability_group_word_offset};
use gx_state::event::{Event, stack_word};
use gx_state::event::emit::open_mark;
use gx_state::event::rollback;
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const GAIN_OR_DRAW: u16 = 40;
const DESTROY_OR_GAIN: u16 = 41;
const DOOM_OR_SMASH: u16 = 42;
const SELF_GROUP: u16 = 43;
const NO_MODES: u16 = 44;
const BEAR: u16 = 10;
const RELIC: u16 = 11;
const FILL: u16 = 1;

const RT_GAIN: u16 = 201;
const RT_DESTROY: u16 = 202;
const RT_ARTIFACT: u16 = 203;
const RT_GROUP: u16 = 204;
const RT_PLAIN: u16 = 205;

/// `TriggerOrder`'s pc at the mode choice (`control/trigger/targets.rs`
/// `MODE_PC`).
const MODE_PC: u16 = 0x0080;
/// The answer that chooses no further mode.
const DONE: u32 = code(class::DONE, 0);
const DECK: [u16; 20] = [FILL; 20];

const NO_TARGETS: [Target; 0] = [];
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << zone_code::BATTLEFIELD, CREATURE, false)];
const CREATURE_THEN_ARTIFACT: [Target; 2] = [
    Target::plain(1 << zone_code::BATTLEFIELD, CREATURE, false),
    Target::plain(1 << zone_code::BATTLEFIELD, ARTIFACT, false),
];
/// Mode 0 owns target 0 and mode 1 target 1; then one past the last (CR 700.2a).
const TWO_MODES_ONE_TARGET_EACH: [u8; 3] = [0, 1, 2];
/// Mode 0 owns target 0 and mode 1 has none.
const ONE_TARGET_THEN_NONE: [u8; 3] = [0, 1, 1];

struct Book {
    gain_or_draw: [Instr; 9],
    destroy_or_gain: [Instr; 9],
    creature_or_artifact: [Instr; 9],
    plain: [Instr; 2],
    /// How many modes each trigger chooses (`Program::mode_pick`).
    pick: ModePick,
}

impl Book {
    fn new() -> Self {
        let mut gain_or_draw = [Instr::ZERO; 9];
        assemble(
            "MODE r3\nEQ r4, r3, #1\nJUMP_IF_NOT r4, #5\nGAIN_LIFE ctx.controller, #3\n\
             JUMP #7\nEQ r4, r3, #2\nJUMP_IF_NOT r4, #7\nDRAW r1, #1\nRET",
            &mut gain_or_draw,
        )
        .expect("gain_or_draw ops");
        let mut destroy_or_gain = [Instr::ZERO; 9];
        assemble(
            "MODE r3\nEQ r4, r3, #1\nJUMP_IF_NOT r4, #5\nDESTROY r0\n\
             JUMP #7\nEQ r4, r3, #2\nJUMP_IF_NOT r4, #7\nGAIN_LIFE ctx.controller, #2\nRET",
            &mut destroy_or_gain,
        )
        .expect("destroy_or_gain ops");
        let mut creature_or_artifact = [Instr::ZERO; 9];
        assemble(
            "MODE r3\nEQ r4, r3, #1\nJUMP_IF_NOT r4, #5\nDESTROY r0\n\
             JUMP #8\nEQ r4, r3, #2\nJUMP_IF_NOT r4, #8\nDESTROY r1\nRET",
            &mut creature_or_artifact,
        )
        .expect("creature_or_artifact ops");
        let mut plain = [Instr::ZERO; 2];
        assemble("DESTROY r0\nRET", &mut plain).expect("plain ops");
        Self {
            gain_or_draw,
            destroy_or_gain,
            creature_or_artifact,
            plain,
            pick: ModePick::ONE,
        }
    }

    /// The same cards, each trigger choosing from `min` to `max` modes.
    fn choosing(min: u8, max: u8) -> Self {
        let pick = ModePick {
            min,
            max,
            ..ModePick::ONE
        };
        Self { pick, ..Self::new() }
    }

    /// The same cards, `n` modes of each trigger decided as `by` says.
    fn decided(by: PickBy, n: u8) -> Self {
        let pick = ModePick {
            by,
            ..Self::choosing(n, n).pick
        };
        Self { pick, ..Self::new() }
    }

    /// The trigger whose effect routine is `rt`: two modes, one chosen.
    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let (targets, ops, this): (&[Target], &[Instr], u8) = match rt {
            RT_GAIN => (&NO_TARGETS, &self.gain_or_draw, this::SOURCE),
            RT_DESTROY => (&ONE_CREATURE, &self.destroy_or_gain, this::SOURCE),
            RT_ARTIFACT => (
                &CREATURE_THEN_ARTIFACT,
                &self.creature_or_artifact,
                this::SOURCE,
            ),
            RT_PLAIN => (&ONE_CREATURE, &self.plain, this::SOURCE),
            RT_GROUP => (
                &NO_TARGETS,
                &self.gain_or_draw,
                this::ANY | this::BATCH | this::GROUP,
            ),
            _ => return None,
        };
        Some(Trigger {
            on: On::Enter,
            seat: seat::ANY,
            this,
            filter: Filter::ANY,
            effect: Spell {
                targets,
                ops,
                regs: 5,
                routine: rt,
                modes: if rt == RT_PLAIN { 0 } else { 2 },
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            BEAR => (CREATURE, 2, 2),
            RELIC => (ARTIFACT, 0, 1),
            SELF_GROUP => (CREATURE, 4, 4),
            _ => (ENCHANTMENT, 0, 1),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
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
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        self.trig_of(match card {
            GAIN_OR_DRAW => RT_GAIN,
            DESTROY_OR_GAIN => RT_DESTROY,
            DOOM_OR_SMASH => RT_ARTIFACT,
            SELF_GROUP => RT_GROUP,
            NO_MODES => RT_PLAIN,
            _ => return None,
        })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }
    fn trigger_batch(&self, routine: u16) -> bool {
        routine == RT_GROUP
    }
    fn mode_pick(&self, _: u16) -> ModePick {
        self.pick
    }
    fn mode_targets(&self, routine: u16) -> &[u8] {
        match routine {
            RT_DESTROY => &ONE_TARGET_THEN_NONE,
            RT_ARTIFACT => &TWO_MODES_ONE_TARGET_EACH,
            RT_PLAIN => &[],
            _ => &[],
        }
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

/// The `CHOOSE` code of mode or target `v`.
fn pick(v: u32) -> u32 {
    code(class::CHOOSE, v)
}

/// The `CHOOSE` code of the object in `o`'s slot, a target operand.
fn object(o: ObjRef) -> u32 {
    pick(OBJECT_BASE + u32::from(o.slot))
}

impl<'a> World<'a> {
    fn new(seed: u64, book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK; 4];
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

    fn step(&mut self) -> Outcome {
        step::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step")
    }

    fn apply_i(&mut self, d: &Decision, i: u16) -> Outcome {
        apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            d.tag,
            i,
        )
        .expect("apply")
    }

    fn decision(&mut self) -> Decision {
        match self.step() {
            Outcome::Decision(d) => d,
            other => panic!("no decision: {other:?}"),
        }
    }

    /// The legal codes of `d`, rebuilt entry by entry.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                let mut src = StoreRng;
                let mut log = ();
                let mut env = Env::new(&mut src, self.book, &mut *self.x);
                let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                    &mut *self.g,
                    &mut *self.d,
                    &mut log,
                    &mut env,
                );
                let f = cx.frame(posing).expect("posing frame");
                legal::nth(&mut cx, f, d.kind, u32::from(i)).expect("nth")
            })
            .collect()
    }

    fn posing_kind(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn posing_pc(&mut self, d: &Decision) -> Option<u16> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.pc)
    }

    /// Answers `d` with the entry whose code is `want`.
    fn answer(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("{want:#x} not in {codes:x?}"));
        match self.apply_i(d, i as u16) {
            Outcome::Decision(next) => next,
            other => panic!("no decision: {other:?}"),
        }
    }

    /// Steps (answering entry 0) until `stop` holds for a fresh decision.
    fn until(&mut self, mut stop: impl FnMut(&mut Self, &Decision) -> bool) -> Decision {
        for _ in 0..20_000 {
            let d = self.decision();
            if stop(self, &d) {
                return d;
            }
            let _ = self.apply_i(&d, 0);
        }
        panic!("no stop");
    }

    /// Answers entry 0 until the stack and the pending area are empty, calling
    /// `each` on every decision answered.
    fn drain(&mut self, mut d: Decision, mut each: impl FnMut(&mut Self, &Decision)) {
        for _ in 0..64 {
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return;
            }
            each(self, &d);
            let Outcome::Decision(next) = self.apply_i(&d, 0) else {
                return;
            };
            d = next;
        }
        panic!("the stack did not drain");
    }

    /// The active seat, at its first main phase's first priority.
    fn main1(&mut self) -> u8 {
        let d = self
            .until(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::MAIN1);
        d.seat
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

    fn stack_top(&mut self) -> ObjRef {
        let r = self.g.regions();
        let slot = zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0];
        ObjRef {
            slot,
            incarnation: r.slots[usize::from(slot)].incarnation,
        }
    }

    fn act_evs(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }

    fn spawn(&mut self, owner: u8, card: u16, z: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("a free slot");
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act_evs(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    /// Moves `o` onto the battlefield: its enters trigger pends.
    fn enters(&mut self, o: ObjRef) {
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Effect,
        );
        self.act_evs(&[ev]);
    }

    /// `o`'s slot with the incarnation it holds now.
    fn now(&self, o: ObjRef) -> ObjRef {
        ObjRef {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        }
    }

    fn destroy(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner();
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(usize::from(owner)), Pos::Top),
            Cause::Destroy,
        );
        self.act_evs(&[ev]);
    }

    /// A fresh permanent of `card` for `owner`, entering from its owner's
    /// graveyard.
    fn board(&mut self, owner: u8, card: u16) -> ObjRef {
        let o = self.spawn(owner, card, zone::graveyard(usize::from(owner)));
        self.enters(o);
        o
    }

    fn in_zone(&self, o: ObjRef, z: u8) -> bool {
        self.g.slots[usize::from(o.slot)].zone == z
    }

    fn hand_len(&self, seat: u8) -> u16 {
        self.g.zones[zone::hand(usize::from(seat)) as usize].len
    }

    fn life(&self, seat: u8) -> i32 {
        self.g.seats[usize::from(seat)].life
    }

    /// The words of the top stack ability's `choices` run.
    fn run_words(&mut self, o: ObjRef) -> (usize, usize) {
        stack_word::run(self.g.slots[usize::from(o.slot)].choice_at).expect("a choices run")
    }

    fn pools_empty(&self) -> (bool, bool, bool) {
        let targets = (0..self.g.targets.len()).all(|i| zone::bit(&self.g.targets_free, i));
        let choices = (0..self.g.choices.len()).all(|i| zone::bit(&self.g.choices_free, i));
        let lki = (0..self.g.lki.len()).all(|i| zone::bit(&self.g.lki_free, i));
        (targets, choices, lki)
    }
}

/// CR 603.3c, 700.2a: a modal enters trigger poses its modes as a `CHOOSE`
/// decision at the mode stage; the chosen mode alone runs (mode 0 gains 3
/// life and draws nothing).
#[test]
fn modal_etb_offers_its_modes_and_runs_the_one_chosen() {
    let book = Book::new();
    let mut w = World::new(1, &book);
    let s0 = w.main1();
    w.board(s0, GAIN_OR_DRAW);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.posing_kind(&d), Some(FrameKind::TriggerOrder));
    assert_eq!(w.posing_pc(&d), Some(MODE_PC), "the mode stage (700.2a)");
    assert_eq!(w.codes(&d), vec![pick(0), pick(1)]);

    let (life, hand) = (w.life(s0), w.hand_len(s0));
    let next = w.answer(&d, pick(0));
    w.drain(next, |_, _| {});
    assert_eq!(w.life(s0), life + 3, "mode 0: you gain 3 life");
    assert_eq!(w.hand_len(s0), hand, "mode 0 does not draw");
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 700.2a: the other mode runs alone too (mode 1 draws a card and gains
/// nothing).
#[test]
fn modal_etb_runs_the_other_mode_alone() {
    let book = Book::new();
    let mut w = World::new(2, &book);
    let s0 = w.main1();
    w.board(s0, GAIN_OR_DRAW);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    let (life, hand) = (w.life(s0), w.hand_len(s0));
    let next = w.answer(&d, pick(1));
    w.drain(next, |_, _| {});
    assert_eq!(w.hand_len(s0), hand + 1, "mode 1: draw a card");
    assert_eq!(w.life(s0), life, "mode 1 does not gain life");
}

/// CR 603.3c, 700.2a: a mode whose only target has no legal candidate is not
/// offered, the trigger stays viabled by the mode that has none, and no
/// target decision is posed for the mode not chosen.
#[test]
fn a_mode_without_a_candidate_is_not_offered() {
    let book = Book::new();
    let mut w = World::new(3, &book);
    let s0 = w.main1();
    w.board(s0, DESTROY_OR_GAIN);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(1)], "only mode 1 has legal targets");

    let life = w.life(s0);
    let next = w.answer(&d, pick(1));
    w.drain(next, |_, d| {
        assert_ne!(d.topic, Topic::Target, "mode 1 has no targets to choose");
    });
    assert_eq!(w.life(s0), life + 2, "mode 1: you gain 2 life");
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 700.2c, 603.3d: with both creatures and an artifact about, mode 0 poses
/// only mode 0's target (a creature, never the artifact) and destroys it.
#[test]
fn the_chosen_mode_chooses_only_its_own_targets() {
    let book = Book::new();
    let mut w = World::new(4, &book);
    let s0 = w.main1();
    let bear = w.board(s0, BEAR);
    let relic = w.board(s0, RELIC);
    w.board(s0, DOOM_OR_SMASH);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(0), pick(1)], "both modes are legal");
    let target = w.answer(&d, pick(0));
    assert_eq!(target.topic, Topic::Target, "mode 0's target comes next");
    assert_eq!(
        w.codes(&target),
        vec![object(bear)],
        "mode 0 targets a creature, never the artifact"
    );
    let next = w.answer(&target, object(bear));
    w.drain(next, |_, _| {});
    assert!(
        !w.in_zone(bear, zone::battlefield(n4::N)),
        "mode 0 destroyed it"
    );
    assert!(
        w.in_zone(relic, zone::battlefield(n4::N)),
        "the artifact is untouched"
    );
}

/// CR 700.2c: choosing mode 1 poses mode 1's target alone (the artifact).
#[test]
fn the_other_mode_chooses_its_own_targets() {
    let book = Book::new();
    let mut w = World::new(5, &book);
    let s0 = w.main1();
    let bear = w.board(s0, BEAR);
    let relic = w.board(s0, RELIC);
    w.board(s0, DOOM_OR_SMASH);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    let target = w.answer(&d, pick(1));
    assert_eq!(target.topic, Topic::Target);
    assert_eq!(
        w.codes(&target),
        vec![object(relic)],
        "mode 1 targets an artifact"
    );
    let next = w.answer(&target, object(relic));
    w.drain(next, |_, _| {});
    assert!(!w.in_zone(relic, zone::battlefield(n4::N)));
    assert!(
        w.in_zone(bear, zone::battlefield(n4::N)),
        "the creature is untouched"
    );
}

/// CR 700.2a: no mode of the trigger has a legal target, so the ability is
/// removed from the stack before it is put (603.3d): it never resolves.
#[test]
fn a_trigger_whose_every_mode_has_no_candidate_is_dropped() {
    let book = Book::new();
    let mut w = World::new(6, &book);
    let s0 = w.main1();
    w.board(s0, DOOM_OR_SMASH);

    let d = w.until(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    assert_eq!(d.topic, Topic::Plain);
    assert_eq!(
        w.stack_len(),
        0,
        "no mode is legal: nothing goes on the stack"
    );
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 603.3c, 608.2h, D-ARCH1: a grouped trigger's mode word and event-group
/// word share a two-word `choices` run, and a source that leaves while the
/// ability is on the stack takes an `Lki` row of its own, leaving that run
/// alone; the resolution executes the mode chosen before both.
#[test]
fn mode_group_and_row_keep_their_own_storage() {
    let book = Book::new();
    let mut w = World::new(7, &book);
    let s0 = w.main1();
    let src = w.spawn(s0, SELF_GROUP, zone::graveyard(usize::from(s0)));
    w.enters(src);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    let next = w.answer(&d, pick(0));
    let top = w.stack_top();
    let (_, count) = w.run_words(top);
    assert_eq!(count, 2, "the event-group word and the mode word");
    assert_eq!(
        ability_group_word_offset(&w.g.slots, &w.g.choices, usize::from(top.slot)),
        Some(0),
        "the group word is the run's first"
    );

    // CR 113.7a: the source leaves while the ability is on the stack. Its row
    // holds the departure; the run keeps the two tag words as they were.
    let old_src = w.now(src);
    w.destroy(old_src);
    let top = w.stack_top();
    let si = usize::from(top.slot);
    let (first, count) = w.run_words(top);
    assert_eq!(count, 2, "the event-group word and the mode word");
    let tags = &w.g.choices[first..first + count];
    assert!(
        tags.iter().any(|&w| w & 0xFF00_0000 == MODE_TAG),
        "the mode word survived: {tags:x?}"
    );
    assert!(
        tags.iter().any(|&w| w & 0xFF00_0000 == GROUP_TAG),
        "the event-group word survived: {tags:x?}"
    );
    assert!(
        ability_group(&w.g.slots, &w.g.choices, si).is_some(),
        "the group handle is still readable"
    );
    assert_eq!(cast::mode_of(&mut *w.g, top), 1, "mode 0's bit");
    assert_eq!(
        ability_group_word_offset(&w.g.slots, &w.g.choices, si),
        Some(0),
        "the group word is still the run's first word"
    );
    let row = {
        let flags = w.g.slots[si].cast_flags & gx_state::event::push_ability::LKI_MASK;
        flags
            .checked_sub(1)
            .map(usize::from)
            .expect("the ability holds a row")
    };
    assert_eq!(
        w.g.lki[row].old,
        old_src.to_u32(),
        "the row is the departure"
    );

    let life = w.life(s0);
    w.drain(next, |_, _| {});
    assert_eq!(w.life(s0), life + 3, "the chosen mode still runs");
    assert_eq!(w.pools_empty(), (true, true, true), "every pool is freed");
}

/// A plain (non-modal) trigger still poses one target decision per target at
/// the target stage: the mode machinery is off for `modes == 0` (CR 603.3d).
#[test]
fn a_trigger_without_modes_keeps_its_target_stage() {
    let book = Book::new();
    let mut w = World::new(8, &book);
    let s0 = w.main1();
    let bear = w.board(s0, BEAR);
    w.board(s0, NO_MODES);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose);
    assert_eq!(d.topic, Topic::Target, "no mode decision for modes == 0");
    assert!(w.posing_pc(&d).is_some_and(|pc| pc >= 0x100));
    assert_eq!(w.codes(&d), vec![object(bear)]);
    let next = w.answer(&d, object(bear));
    w.drain(next, |_, _| {});
    assert!(!w.in_zone(bear, zone::battlefield(n4::N)));
}

/// CR 603.3c, 700.2a: a trigger that must choose two modes and can choose only one
/// is removed from the stack, with no mode asked for.
#[test]
fn a_trigger_short_of_a_mode_it_must_choose_is_dropped() {
    let book = Book::choosing(2, 2);
    let mut w = World::new(9, &book);
    let s0 = w.main1();
    let life = w.life(s0);
    w.board(s0, DESTROY_OR_GAIN);

    let d = w.until(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    assert_eq!(d.topic, Topic::Plain);
    assert_eq!(w.stack_len(), 0, "one mode of two has no target");
    assert_eq!(w.life(s0), life, "the other mode does not run");
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 700.2d, D-ARCH1: the second mode of a grouped trigger joins the first in its
/// mode word, and the event-group word beside it stays as it was.
#[test]
fn a_second_mode_joins_the_mode_word_and_keeps_the_group() {
    let book = Book::choosing(1, 2);
    let mut w = World::new(10, &book);
    let s0 = w.main1();
    let src = w.spawn(s0, SELF_GROUP, zone::graveyard(usize::from(s0)));
    w.enters(src);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(0), pick(1)], "one mode at least");
    let d = w.answer(&d, pick(1));
    assert_eq!(w.posing_pc(&d), Some(MODE_PC), "the mode stage asks again");
    assert_eq!(w.codes(&d), vec![pick(0), DONE], "a chosen mode is not listed");
    let group = |w: &World<'_>, o: ObjRef| {
        ability_group(&w.g.slots, &w.g.choices, usize::from(o.slot))
    };
    let top = w.stack_top();
    let before = group(&w, top);
    assert!(before.is_some(), "the trigger has its event group");
    let next = w.answer(&d, pick(0));
    let top = w.stack_top();
    assert_eq!(cast::mode_of(&mut *w.g, top), 3, "both modes' bits");
    assert_eq!(w.run_words(top).1, 2, "still one mode word");
    assert_eq!(group(&w, top), before);
    w.drain(next, |_, _| {});
    assert_eq!(w.pools_empty(), (true, true, true), "every pool is freed");
}

/// CR 603.3c: with none chosen, a trigger that may choose up to one mode leaves the stack.
#[test]
fn a_trigger_that_chooses_no_mode_leaves_the_stack() {
    let book = Book::choosing(0, 1);
    let mut w = World::new(11, &book);
    let s0 = w.main1();
    let life = w.life(s0);
    w.board(s0, GAIN_OR_DRAW);

    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(0), pick(1), DONE]);
    let next = w.answer(&d, DONE);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.life(s0), life);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 603.3c, 700.2a: a mode is chosen, then the only target of the other one it must choose
/// is gone (as when a player leaves): the trigger is short of a mode and leaves the stack.
#[test]
fn a_trigger_that_falls_short_after_its_first_mode_leaves_the_stack() {
    let book = Book::choosing(2, 2);
    let mut w = World::new(14, &book);
    let s0 = w.main1();
    let bear = w.board(s0, BEAR);
    let life = w.life(s0);
    w.board(s0, DESTROY_OR_GAIN);
    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(0), pick(1)]);
    let d = w.answer(&d, pick(1));
    assert_eq!(w.codes(&d), vec![pick(0)], "it may not stop at one");
    let bear = w.now(bear);
    w.destroy(bear);
    // A posed decision stands; a player who leaves clears it, and the stage runs again (CR 800.4a).
    w.g.control.flags &= !DECISION_PENDING;
    let d = w.decision();
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0, "one mode of two is not enough");
    assert_eq!(w.life(s0), life, "the chosen mode does not run");
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// The mode word of the trigger of `card` put on the stack with nobody asked, first in a
/// marked step that is rolled back, then again (CR 700.2b, 603.3c).
fn drawn_twice(seed: u64, card: u16) -> (u32, u32) {
    let book = Book::decided(PickBy::Random, 1);
    let mut w = World::new(seed, &book);
    let s0 = w.main1();
    w.board(s0, card);
    let asked = w.decision();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).expect("mark");
    let first = apply::<Undo, (), St, StoreRng>(
        &mut *w.g,
        &mut *w.d,
        &mut (),
        &mut Env::new(&mut StoreRng, &book, &mut *w.x),
        asked.tag,
        0,
    )
    .expect("apply");
    let Outcome::Decision(d) = first else {
        panic!("no decision: {first:?}");
    };
    assert_eq!(d.kind, DecisionKind::Priority, "no mode is asked for");
    let top = w.stack_top();
    let was = cast::mode_of(&mut *w.g, top);
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).expect("rollback");
    assert_eq!(w.stack_len(), 0, "the ability is not on the stack yet");
    let asked = w.decision();
    let Outcome::Decision(d) = w.apply_i(&asked, 0) else {
        panic!("no decision");
    };
    assert_eq!(d.kind, DecisionKind::Priority);
    let top = w.stack_top();
    let now = cast::mode_of(&mut *w.g, top);
    w.drain(d, |_, _| {});
    assert_eq!(w.pools_empty(), (true, true, true));
    (was, now)
}

/// CR 700.2b, 603.3c: the mode of a "choose one at random" trigger is drawn as it is put on the
/// stack, from the game's own generator: undone and put again it is the same. Both come up.
#[test]
fn a_random_mode_is_drawn_and_the_same_after_an_undo() {
    let mut seen = 0;
    for seed in 1..=16 {
        let (was, now) = drawn_twice(seed, GAIN_OR_DRAW);
        assert!(was == 1 || was == 2, "one mode");
        assert_eq!(was, now, "seed {seed}");
        seen |= was;
    }
    assert_eq!(seen, 3, "either mode may be drawn");
}

/// CR 700.2b: a mode with no legal target is not among the modes drawn from.
#[test]
fn a_random_mode_is_one_that_can_be_chosen() {
    for seed in 1..=8 {
        assert_eq!(drawn_twice(seed, DESTROY_OR_GAIN), (2, 2), "seed {seed}");
    }
}

/// CR 603.3c, 700.2b: "you may choose two" offers none at first, and after the first mode only
/// the second.
#[test]
fn two_modes_that_may_be_declined_are_both_chosen_or_none() {
    let book = Book::decided(PickBy::MayDecline, 2);
    let mut w = World::new(12, &book);
    let s0 = w.main1();
    w.board(s0, GAIN_OR_DRAW);
    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    assert_eq!(w.codes(&d), vec![pick(0), pick(1), DONE]);
    let d = w.answer(&d, pick(1));
    assert_eq!(w.codes(&d), vec![pick(0)], "one alone is no answer");
    let d = w.answer(&d, pick(0));
    w.drain(d, |_, _| {});
    w.board(s0, GAIN_OR_DRAW);
    let d = w.until(|_, d| d.kind == DecisionKind::Choose && d.topic == Topic::Announce);
    let d = w.answer(&d, DONE);
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0, "declined, it leaves the stack");
}
