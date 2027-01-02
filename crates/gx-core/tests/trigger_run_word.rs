//! A triggered ability's run word (#4344; CR 603.3d, 601.2c, 115.1d, 608.2b): its one
//! place is skipped and its picks are asked at the `TriggerOrder` frame past the eight
//! places, `DONE` ends them, and a number read from the game bounds them, read once.
//!
//! Invented cards, compiled from IR by `gx_compile::layout`:
//!
//! - `SWEEPER`: an enchantment, "When this enters, destroy any number of target creatures."
//! - `READER`: an enchantment, "When this enters, destroy up to three target creatures",
//!   the three a number the trigger reads as it is put on the stack.
//! - `DIVIDER`: an enchantment, "When this enters, it deals damage equal to the number of creatures divided as
//!   you choose among any number of target creatures" (CR 601.2d).
//!
//! Every engine call runs with the allocation guard armed.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow};
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, Topic, apply, cast, frame_at, step,
};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class, code};
use gx_ir::ability::{Ability as IrAbility, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{
    Body, Effect, Players, Recipient, Target, TargetBase, TargetCount, TargetForm, TargetKind, TargetRead,
};
use gx_ir::filter::{CardType, Filter as IrFilter, ObjRef as IrRef, ObjSet, Zone};
use gx_ir::value::Value;
use gx_prog::spell::{Spell, Trigger};
use gx_state::event::emit::open_mark;
use gx_state::event::{EmitStore, Event, rollback, stack_word};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const SWEEPER: u16 = 50;
const READER: u16 = 51;
const DIVIDER: u16 = 52;
const EXACTER: u16 = 53;
const BEAR: u16 = 10;
const FILL: u16 = 1;
const RT_ANY: u16 = 300;
const RT_READ: u16 = 301;
const RT_DIVIDE: u16 = 302;
const RT_EXACT: u16 = 303;
const DECK: [u16; 20] = [FILL; 20];
/// The `DONE` code that ends an open word (`candidates::upto::DONE`).
const DONE: u32 = code(class::DONE, 0);

/// The enters trigger destroying the picks of "any number of" (`read`: "up to N", N
/// read from the game) target creatures: one place and a run word, as `lower::xrun`
/// lowers it. `exact`: "N target creatures", no fewer.
fn compile(read: Option<i32>, exact: bool) -> TriggerRow {
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
            filter: IrFilter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![Effect::Destroy(ObjSet::RunWord)],
        counts: vec![TargetCount {
            start: 0,
            places: 1,
            min_x: exact,
            max_x: false,
        }],
        read: read.map(|n| TargetRead {
            start: 0,
            places: 1,
            max: Value::Fixed(n),
        }),
        ..Body::default()
    };
    compile_body(body)
}

/// The enters trigger dividing as much damage as there are creatures over its run word, as
/// `lower::xrun::divided` lowers it.
fn compile_divided() -> TriggerRow {
    let creatures = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: IrFilter::Type(CardType::Creature),
    };
    let total = Value::Count(Box::new(creatures));
    let spec = Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 0),
        filter: IrFilter::Type(CardType::Creature),
        players: Players::All,
    };
    compile_body(Body {
        targets: vec![spec.clone()],
        effects: vec![Effect::Damage {
            to: Recipient::Objects(ObjSet::RunWord),
            amount: Value::Share(0),
        }],
        counts: vec![TargetCount {
            start: 0,
            places: 1,
            min_x: false,
            max_x: false,
        }],
        read: Some(TargetRead {
            start: 0,
            places: 1,
            max: total.clone(),
        }),
        divided: Some(TargetForm::Divided {
            spec,
            up_to: total.clone(),
            total,
        }),
        ..Body::default()
    })
}

/// The one trigger of an enchantment that does `body` as it enters.
fn compile_body(body: Body) -> TriggerRow {
    let card = Card {
        types: vec![CardType::Enchantment],
        abilities: vec![IrAbility::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: IrFilter::SameObject(IrRef::Source),
            },
            body,
        }],
        ..Card::default()
    };
    let mut row = layout::compile(&card, &Subtypes::default()).expect("the trigger compiles");
    row.triggers.remove(0)
}

struct Book {
    any: TriggerRow,
    read: TriggerRow,
    exact: TriggerRow,
    divided: TriggerRow,
}

impl Book {
    fn new() -> Self {
        Self {
            any: compile(None, false),
            read: compile(Some(3), false),
            exact: compile(Some(3), true),
            divided: compile_divided(),
        }
    }

    fn row(&self, rt: u16) -> Option<&TriggerRow> {
        match rt {
            RT_ANY => Some(&self.any),
            RT_READ => Some(&self.read),
            RT_EXACT => Some(&self.exact),
            RT_DIVIDE => Some(&self.divided),
            _ => None,
        }
    }

    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let r = self.row(rt)?;
        Some(Trigger {
            on: r.on,
            seat: r.seat,
            this: r.this,
            filter: r.filter,
            effect: Spell {
                targets: &r.targets,
                ops: &r.ops,
                consts: &r.words,
                regs: r.regs,
                routine: rt,
                divide: r.divide,
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            BEAR => (CREATURE, 2, 2),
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
        match (card, i) {
            (SWEEPER, 0) => self.trig_of(RT_ANY),
            (READER, 0) => self.trig_of(RT_READ),
            (EXACTER, 0) => self.trig_of(RT_EXACT),
            (DIVIDER, 0) => self.trig_of(RT_DIVIDE),
            _ => None,
        }
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }
    fn up_to_targets(&self, routine: u16) -> u16 {
        self.row(routine).map_or(0, |r| r.up_to)
    }
    fn run_word(&self, routine: u16) -> u8 {
        self.row(routine).map_or(0, |r| r.run_word)
    }
    fn has_run_words(&self) -> bool {
        true
    }
    fn trigger_count(&self, routine: u16) -> Option<gx_prog::spell::CountRead> {
        self.row(routine)?.count_read
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

/// The `CHOOSE` code of the object in `o`'s slot, a target operand.
fn object(o: ObjRef) -> u32 {
    code(class::CHOOSE, OBJECT_BASE + u32::from(o.slot))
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
        self.apply_in::<NoJournal>(d, i)
    }

    fn apply_in<J: Journal>(&mut self, d: &Decision, i: u16) -> Outcome {
        apply::<J, (), St, StoreRng>(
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

    /// Whether `d` is a target decision of the `TriggerOrder` frame.
    fn trigger_target(&mut self, d: &Decision) -> bool {
        let r = self.g.regions();
        d.topic == Topic::Target
            && frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
                == Some(FrameKind::TriggerOrder)
    }

    /// Answers `d` with the entry whose code is `want`.
    fn answer(&mut self, d: &Decision, want: u32) -> Decision {
        self.answer_in::<NoJournal>(d, want)
    }

    fn answer_in<J: Journal>(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("{want:#x} not in {codes:x?}"));
        match self.apply_in::<J>(d, i as u16) {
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

    /// Answers entry 0 until the stack and the pending area are empty.
    fn drain(&mut self, mut d: Decision) {
        for _ in 0..64 {
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return;
            }
            let Outcome::Decision(next) = self.apply_i(&d, 0) else {
                return;
            };
            d = next;
        }
        panic!("the stack did not drain");
    }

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

    /// The count of stack object `o`'s targets run.
    fn run_count(&mut self, o: ObjRef) -> usize {
        stack_word::run(self.g.slots[usize::from(o.slot)].targets_at).map_or(0, |(_, n)| n)
    }

    fn act_evs(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }

    /// A fresh permanent of `card` for `owner`, entering from its owner's graveyard.
    fn board(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("a free slot");
        let gy = zone::graveyard(usize::from(owner));
        let ev = Event::zone_move(0, slot as u32, pack_dest(gy, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act_evs(&[ev]);
        let o = ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        };
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        self.act_evs(&[Event::zone_move(0, o.to_u32(), to, Cause::Effect)]);
        ObjRef {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        }
    }

    fn on_battlefield(&self, o: ObjRef) -> bool {
        self.g.slots[usize::from(o.slot)].zone == zone::battlefield(n4::N)
            && self.g.slots[usize::from(o.slot)].incarnation == o.incarnation
    }
}

/// `n` bears for the seat after `s0`.
fn bears(w: &mut World<'_>, s0: u8, n: usize) -> Vec<ObjRef> {
    (0..n).map(|_| w.board((s0 + 1) % 4, BEAR)).collect()
}

/// CR 603.3d, 601.2c, 115.1d: an "any number of" trigger's picks run past the eight
/// places: after eight a ninth and a tenth are offered with `DONE`; the run holds the
/// place and one entry per candidate, and resolving destroys the nine picked only.
#[test]
fn an_any_number_trigger_picks_past_eight_and_destroys_them() {
    let book = Book::new();
    assert_eq!(
        (book.any.run_word, book.any.targets.len()),
        (2, 1),
        "one place, picks from entry 1"
    );
    let mut w = World::new(1, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 10);
    w.board(s0, SWEEPER);

    let mut d = w.until(|w, d| w.trigger_target(d));
    for (k, &b) in bs.iter().take(9).enumerate() {
        assert!(w.trigger_target(&d), "pick {k} is asked at the trigger");
        let codes = w.codes(&d);
        assert_eq!(codes.first(), Some(&DONE), "pick {k}: DONE is listed first");
        for &other in bs.iter().skip(k) {
            assert!(codes.contains(&object(other)), "pick {k} offers every bear left");
        }
        for &taken in bs.iter().take(k) {
            assert!(!codes.contains(&object(taken)), "pick {k} repeats none");
        }
        d = w.answer(&d, object(b));
    }
    assert!(w.trigger_target(&d), "a tenth pick is still asked");
    assert_eq!(w.codes(&d), vec![DONE, object(bs[9])]);
    let o = w.stack_top();
    assert_eq!(w.run_count(o), 11, "the place and ten candidates");
    let d = w.answer(&d, DONE);
    assert!(!w.trigger_target(&d), "DONE ends the word");
    w.drain(d);
    for (k, &b) in bs.iter().enumerate() {
        assert_eq!(w.on_battlefield(b), k == 9, "bear {k}");
    }
}

/// CR 603.3d, 601.2c (#6670): the word asks on past its first 32 entries, and every one of
/// the 40 picked is destroyed.
#[test]
fn an_any_number_trigger_picks_past_thirty_two_and_destroys_them() {
    let book = Book::new();
    let mut w = World::new(1, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 41);
    w.board(s0, SWEEPER);

    let mut d = w.until(|w, d| w.trigger_target(d));
    for (k, &b) in bs.iter().take(40).enumerate() {
        assert!(w.trigger_target(&d), "pick {k} is asked at the trigger");
        d = w.answer(&d, object(b));
    }
    assert_eq!(w.codes(&d), vec![DONE, object(bs[40])]);
    let d = w.answer(&d, DONE);
    assert!(!w.trigger_target(&d), "DONE ends the word");
    w.drain(d);
    for (k, &b) in bs.iter().enumerate() {
        assert_eq!(w.on_battlefield(b), k == 40, "bear {k}");
    }
}

/// CR 601.2c, 603.3d: a trigger's number read from the game bounds its picks: with
/// three read and five bears, the stage ends after the third pick, and only the three
/// picked are destroyed.
#[test]
fn a_read_number_ends_a_trigger_run_at_the_number_read() {
    let book = Book::new();
    assert!(book.read.count_read.is_some(), "the row reads its number");
    let mut w = World::new(2, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 5);
    w.board(s0, READER);

    let mut d = w.until(|w, d| w.trigger_target(d));
    for &b in bs.iter().take(3) {
        assert!(w.trigger_target(&d));
        assert!(w.codes(&d).contains(&DONE), "an up-to word may stop");
        d = w.answer(&d, object(b));
    }
    assert!(!w.trigger_target(&d), "no fourth pick past the three read");
    let o = w.stack_top();
    assert_eq!(w.run_count(o), 4, "the place and the three read");
    w.drain(d);
    for (k, &b) in bs.iter().enumerate() {
        assert_eq!(w.on_battlefield(b), k >= 3, "bear {k}");
    }
}

/// CR 603.3d, 601.2c: a trigger that needs exactly the three targets read offers no `DONE`, also after an
/// undo to its first pick, and with two creatures it is removed from the stack.
#[test]
fn exactly_the_number_read_is_picked_or_the_trigger_is_removed() {
    let book = Book::new();
    assert!(book.exact.count_read.is_some_and(|r| r.exact));
    let mut w = World::new(5, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 5);
    w.board(s0, EXACTER);
    let first = w.until(|w, d| w.trigger_target(d));
    let mark = open_mark::<Undo, (), St>(&mut w.g, &()).expect("mark");
    for picks in [[0usize, 1, 2], [4, 3, 0]] {
        let mut d = if picks[0] == 0 { first } else { w.decision() };
        for k in picks {
            assert!(w.trigger_target(&d), "bear {k} is asked for");
            assert!(!w.codes(&d).contains(&DONE), "no fewer than three");
            d = w.answer_in::<Undo>(&d, object(bs[k]));
        }
        assert!(!w.trigger_target(&d), "no fourth pick");
        if picks[0] == 0 {
            let mut keeps = [Event::ZERO; 16];
            rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), mark, &mut keeps, &[]).expect("rollback");
            continue;
        }
        w.drain(d);
        let alive: Vec<bool> = bs.iter().map(|&b| w.on_battlefield(b)).collect();
        assert_eq!(alive, [false, true, true, false, false]);
    }
    // Two are left: not enough for the next one.
    w.board(s0, EXACTER);
    let d = w.decision();
    assert!(!w.trigger_target(&d), "it is not asked");
    assert!(w.on_battlefield(bs[1]) && w.on_battlefield(bs[2]));
}

/// CR 601.2c, 115.1d: `DONE` after two picks ends the word with the rest of the run
/// unchosen; only the two are destroyed.
#[test]
fn done_ends_a_trigger_run_early() {
    let book = Book::new();
    let mut w = World::new(3, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 4);
    w.board(s0, SWEEPER);

    let mut d = w.until(|w, d| w.trigger_target(d));
    d = w.answer(&d, object(bs[0]));
    d = w.answer(&d, object(bs[1]));
    let d = w.answer(&d, DONE);
    assert!(!w.trigger_target(&d));
    w.drain(d);
    let alive: Vec<bool> = bs.iter().map(|&b| w.on_battlefield(b)).collect();
    assert_eq!(alive, [false, false, true, true]);
}

/// CR 603.3d, 601.2d: a trigger divides a number read from the game among the picks of its run word: the
/// first of three may take what leaves 1 for each other, the last takes the rest, and no pick past the
/// number is asked. Rolled back to the first pick and answered again, the shares are the new ones.
#[test]
fn a_trigger_divides_the_number_read_among_its_picks_again_after_an_undo() {
    let book = Book::new();
    let mut w = World::new(4, &book);
    let s0 = w.main1();
    let bs = bears(&mut w, s0, 5);
    w.board(s0, DIVIDER);
    let first = w.until(|w, d| w.trigger_target(d));

    let mark = open_mark::<Undo, (), St>(&mut w.g, &()).expect("mark");
    let share = |n: u32| code(class::CHOOSE, n);
    for (picks, shares) in [([0usize, 1, 2], [3u32, 1, 1]), ([4, 3, 0], [1, 2, 2])] {
        let mut d = if picks[0] == 0 { first } else { w.decision() };
        for k in picks {
            assert!(w.trigger_target(&d), "bear {k} is asked for");
            d = w.answer_in::<Undo>(&d, object(bs[k]));
        }
        d = w.answer_in::<Undo>(&d, DONE);
        assert_eq!(w.codes(&d), (1..=3).map(share).collect::<Vec<_>>(), "1 is left for each other");
        for n in shares {
            d = w.answer_in::<Undo>(&d, share(n));
        }
        assert!(!w.trigger_target(&d));
        let o = w.stack_top();
        let got: Vec<u16> = (1..=3).map(|i| cast::share_of(&mut *w.g, o, i)).collect();
        assert_eq!(got, shares.map(|n| n as u16), "{picks:?}");
        if picks[0] == 0 {
            let mut keeps = [Event::ZERO; 16];
            rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), mark, &mut keeps, &[]).expect("rollback");
            continue;
        }
        w.drain(d);
        let alive: Vec<bool> = bs.iter().map(|&b| w.on_battlefield(b)).collect();
        assert_eq!(alive, [false, true, true, false, true], "2 damage is lethal, 1 is not");
    }
}
