//! A seat leaves while another decision is open (docs/hld/13-multiplayer.md
//! "Leave"; CR 104.3a, 800.4a, 800.4h, 800.4j, 616.1, 614.5, 117.5, 601.2,
//! 734.1): every pending decision is withdrawn and posed again from the
//! store, an open `Replace` frame is rebuilt (rows of ceased objects and of
//! left seats dropped, every other row kept with its applied set in the new
//! entry numbers), and an open cast of any seat is rolled back before the
//! departure, so no later rollback undoes it. Every engine call around a
//! departure runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, cast,
    frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_core::replace::DECLINE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Target, Timing, mana_bit};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature and an instant costing `{2}`.
const CARD: u16 = 301;
/// A 2/0 creature: alive only while something gives it toughness.
const FRAIL: u16 = 304;
/// A creature with "creatures get +0/+1" (layer 7c).
const ANTHEM: u16 = 305;
/// An instant costing `{1}` with one target creature (CR 601.2c).
const BOLT: u16 = 306;
/// `{T}`: add `{C}`, a mana ability (CR 605.1a).
const STONE: u16 = 308;

const ROUTINE: u16 = 9;
const BOLT_R: u16 = 10;
const STEAL: u16 = 7;
const STONE_R: u16 = 20;
const ANTHEM_R: u16 = 30;
use gx_compile::layout::types::CREATURE;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const COLOURLESS: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const ANTHEM_STATIC: [Static; 1] = [Static {
    routine: ANTHEM_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    stone: [Instr; 3],
    ret: [Instr; 2],
}

fn cost(n: u8) -> [u8; 8] {
    let mut c = [0u8; 8];
    c[GENERIC] = n;
    c
}

impl Book {
    fn spell(&self, card: u16) -> Spell<'_> {
        let bolt = card == BOLT;
        Spell {
            cost: cost(if bolt { 1 } else { 2 }),
            targets: if bolt { &ONE_CREATURE } else { &[] },
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: if bolt { BOLT_R } else { ROUTINE },
            ..Spell::EMPTY
        }
    }
    fn ability_of(&self, card: u16) -> Option<Ability<'_>> {
        match card {
            STONE => Some(Ability {
                cost: [0; 8],
                tap: true,
                mana: mana_bit(false, true, false, false),
                effect: Spell {
                    ops: &self.stone,
                    consts: &COLOURLESS,
                    routine: STONE_R,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        // A stone is an artifact, so it taps the turn it arrives (302.6).
        let types = if card == STONE { 1 } else { CREATURE };
        Face {
            types,
            power: 2,
            toughness: if card == FRAIL { 0 } else { 2 },
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == ANTHEM { &ANTHEM_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let base = Part {
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
        match (routine, i) {
            (STEAL, 0) => Some(base),
            (ANTHEM_R, 0) => Some(Part {
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                t: 1,
                filter: Filter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
                ..base
            }),
            _ => None,
        }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        Some(Book::spell(self, card))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            ROUTINE => Some(Book::spell(self, CARD)),
            BOLT_R => Some(Book::spell(self, BOLT)),
            _ => None,
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card).filter(|_| i == 0)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            STONE_R => self.ability_of(STONE),
            _ => None,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut stone = [Instr::ZERO; 3];
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut stone).unwrap();
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { stone, ret }
});

struct Log {
    ev: [Event; 16384],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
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
    /// A four-seat Commander game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 16384],
                n: 0,
            }),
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
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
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

    fn to(&mut self, stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let o = self.step();
        decision(self.until(o, stop))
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
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner` in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(n4::N))
    }

    fn damage(&mut self, o: ObjRef, n: u32) {
        self.em(Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n));
    }

    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(0);
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    fn left(&mut self) -> u8 {
        self.g.regions().header.seat_fields[4]
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) -> Result<bool, StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| game::leave(cx, mask));
        assert_eq!(armed.disarm(), 0);
        r
    }

    fn log_from(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(self.log.ev.len())]
    }

    fn draws(&self, from: usize, seat: u8) -> usize {
        self.log_from(from)
            .iter()
            .filter(|e| e.event_kind() == Some(K::Draw) && e.seat() == seat)
            .count()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Plays on, armed, from `o` while no seat in `gone` is asked, `n` answers.
    fn play_on(&mut self, mut o: Outcome, gone: u8, n: usize) {
        let armed = gx_alloc::check::arm();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(gone & (1 << x.answerer), 0, "a left seat is asked {x:?}");
            o = self.try_apply(&x, 0).expect("the game goes on");
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// The active seat (CR 102.1).
fn active(w: &mut W) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

/// Whether `c` applies a replacement entry (not a decline).
fn applies(c: u32) -> bool {
    class_of(c) == class::CHOOSE && arg_of(c) & u32::from(DECLINE) == 0
}

/// Whether `c` declines an optional replacement entry (CR 614.1).
fn declines(c: u32) -> bool {
    class_of(c) == class::CHOOSE && arg_of(c) & u32::from(DECLINE) != 0
}

// ------------------------------------------------------------------ item 1

/// One seat's replacement permanent per seat, then the active seat's
/// optional draw replacement at a higher slot: every bystander's entry is
/// numbered below it (07 "Entry numbering").
fn optional_draw_offer(seed: u64) -> (W, Decision, u8) {
    let (mut w, _) = W::new(seed);
    for s in 0..4 {
        w.bf(stub::PREVENT_SELF, s);
    }
    for s in 0..4 {
        w.bf(stub::MAY_DRAW_TWO, s);
    }
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    let a = active(&mut w);
    assert_eq!(d.answerer, a, "the drawing seat decides (616.1)");
    (w, d, a)
}

/// CR 800.4a, 616.1, 614.1 (R1 (a)): a bystander whose replacement source
/// is numbered below the open optional offer concedes. The offer is posed
/// again in the new entry numbers, and both its answers are accepted and
/// do what they say: applying it draws two, declining it draws one.
#[test]
fn a_bystanders_concession_keeps_an_optional_offer_answerable() {
    for (want, n) in [(applies as fn(u32) -> bool, 2), (declines, 1)] {
        let (mut w, d, a) = optional_draw_offer(31);
        let b = (a + 1) % 4;
        let from = w.log.n;
        assert_eq!(w.concede(1 << b), Ok(true));
        let again = decision(w.step());
        assert_eq!(w.posing(&again), Some(FrameKind::Replace));
        assert_eq!(again.answerer, a);
        assert_ne!(again.tag, d.tag, "the offer is posed again");
        let i = w.index_where(&again, want).expect("the answer is listed");
        let o = w.try_apply(&again, i).expect("the answer is accepted");
        let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        assert_eq!(w.draws(from, a), n, "the answer applied to its own entry");
        w.play_on(o, 1 << b, 200);
    }
}

/// A wipe of seat 0's creature, two of seat 1's and one of seat 2's, with
/// three "dies: exile instead" sources, the lowest numbered of them seat 2's.
fn wipe(seed: u64) -> (W, Decision, [ObjRef; 4]) {
    let (mut w, _) = W::new(seed);
    w.bf(stub::DIE_TO_EXILE, 2);
    w.bf(stub::DIE_TO_EXILE, 3);
    w.bf(stub::DIE_TO_EXILE, 3);
    let v = [w.bf(CARD, 0), w.bf(CARD, 1), w.bf(CARD, 1), w.bf(CARD, 2)];
    for o in v {
        w.damage(o, 2);
    }
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    (w, d, v)
}

/// CR 800.4a, 616.1 (R1 (b)): seat 2 concedes while seat 0 chooses inside
/// a wipe. The batch finishes: the live seats' creatures are exiled by a
/// live source, and no row names seat 2's ceased creature.
#[test]
fn a_bystanders_concession_inside_a_wipe_finishes_the_batch() {
    // The first choice is the active player's (CR 101.4): seat 0's here.
    let (mut w, _, v) = (32..).map(wipe).find(|(_, d, _)| d.answerer == 0).unwrap();
    let from = w.log.n;
    assert_eq!(w.concede(1 << 2), Ok(true));
    let o = w.step();
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    let exile = zone::exile(n4::N);
    for o in &v[..3] {
        assert_eq!(w.zone(*o), exile, "exiled instead of dying (614.1)");
    }
    let gone = v[3].to_u32();
    let moves = |e: &&Event| e.event_kind() == Some(K::ZoneMove) && e.a == gone;
    let named = w.log_from(from).iter().filter(moves).count();
    let row = w.log_from(from).iter().find(moves).unwrap();
    assert_eq!(named, 1, "only the departure names the ceased creature");
    assert_eq!(row.cause, Cause::Cease as u8, "ceased by the departure");
    w.play_on(o, 1 << 2, 200);
}

// ------------------------------------------------------------------ item 2

/// CR 800.4a (R2): seat 1 concedes at its first row's choice in a wipe of
/// two of its creatures; its second row names a ceased object and goes too.
#[test]
fn a_leaver_conceding_inside_a_wipe_of_its_creatures_errs_nowhere() {
    let (mut w, _) = W::new(33);
    w.bf(stub::DIE_TO_EXILE, 3);
    w.bf(stub::DIE_TO_EXILE, 3);
    let v = [w.bf(CARD, 1), w.bf(CARD, 1)];
    for o in v {
        w.damage(o, 2);
    }
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    assert_eq!(d.answerer, 1);
    assert_eq!(w.concede(1 << 1), Ok(true), "the concession succeeds");
    let o = w.try_step().expect("the game goes on");
    w.play_on(o, 1 << 1, 200);
}

/// The active seat's draw with a mandatory "draw two instead" and an
/// optional one: it applies the mandatory one first (the lower entry), and
/// its first child row waits on the optional offer.
fn draw_two_children(seed: u64) -> (W, Decision, u8) {
    let (mut w, _) = W::new(seed);
    for s in 0..4 {
        w.bf(stub::PREVENT_SELF, s);
    }
    for s in 0..4 {
        w.bf(stub::DRAW_TWO, s);
    }
    for s in 0..4 {
        w.bf(stub::MAY_DRAW_TWO, s);
    }
    let first = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    let a = active(&mut w);
    assert_eq!(first.answerer, a);
    let i = w.index_where(&first, applies).unwrap();
    let child = decision(w.apply(&first, i));
    assert_eq!(
        w.posing(&child),
        Some(FrameKind::Replace),
        "the child's offer"
    );
    (w, child, a)
}

/// CR 800.4a (R2): the drawing seat concedes at its draw-two child's offer:
/// no `Draw` row is emitted for the left seat.
#[test]
fn a_leavers_draw_two_children_are_dropped() {
    let (mut w, _, a) = draw_two_children(34);
    let from = w.log.n;
    assert_eq!(w.concede(1 << a), Ok(true));
    assert_eq!(w.draws(from, a), 0, "no draw for the left seat");
    let o = w.try_step().expect("the game goes on");
    assert_eq!(w.draws(from, a), 0);
    w.play_on(o, 1 << a, 200);
}

// ------------------------------------------------------------------ item 3

/// CR 800.4j, 614.10a (R3 (a)): the active seat concedes at its step-skip
/// choice. Its skip effects ceased with it, so the step begins for the
/// table: the `StepBegin` row is kept and emitted, and the turn goes on.
#[test]
fn an_active_seat_conceding_at_a_step_skip_choice_skips_nothing() {
    let (mut w, _) = W::new(35);
    for s in 0..4 {
        w.bf(stub::SKIP_STEP, s);
        w.bf(stub::SKIP_STEP_GAIN, s);
    }
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    let a = active(&mut w);
    assert_eq!(d.answerer, a);
    let from = w.log.n;
    assert_eq!(w.concede(1 << a), Ok(true));
    let began = w
        .log_from(from)
        .iter()
        .any(|e| e.event_kind() == Some(K::StepBegin));
    assert!(began, "the step begins without its active seat (800.4j)");
    let o = w.try_step().expect("the game goes on");
    w.play_on(o, 1 << a, 200);
}

/// CR 800.4a, 616.1, 613.1b (R3 (b)): seat 1 controls seat 2's damaged
/// creature through a control effect and concedes at its cleanup choice.
/// The creature returns to seat 2 and its `ClearDamage` row is kept: the
/// choice is posed again, to seat 2, its controller now.
#[test]
fn a_stolen_permanents_row_survives_its_controller_leaving() {
    let (mut w, _) = W::new(36);
    w.bf(stub::MAY_KEEP_DAMAGE, 1);
    w.bf(stub::MAY_KEEP_DAMAGE, 2);
    let x = w.bf(CARD, 2);
    w.steal(x, 1);
    w.damage(x, 1);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    assert_eq!(d.answerer, 1, "the creature's controller decides");
    assert_eq!(w.concede(1 << 1), Ok(true));
    let again = decision(w.step());
    assert_eq!(
        w.posing(&again),
        Some(FrameKind::Replace),
        "the row is kept"
    );
    assert_eq!(again.answerer, 2, "decided by its controller now");
    assert_eq!(w.zone(x), zone::battlefield(n4::N));
    w.play_on(Outcome::Decision(again), 1 << 1, 200);
}

/// CR 614.5 (R3 (c)): a bystander concedes after the mandatory draw-two
/// applied to the draw; it applies to no row again: two draws in all.
#[test]
fn an_applied_entry_never_applies_twice_after_a_departure() {
    let (mut w, _, a) = draw_two_children(37);
    let from = w.log.n;
    let b = (a + 1) % 4;
    assert_eq!(w.concede(1 << b), Ok(true));
    let mut o = w.step();
    for _ in 0..8 {
        let Outcome::Decision(d) = o else { break };
        if w.posing(&d) != Some(FrameKind::Replace) {
            break;
        }
        let i = w.index_where(&d, declines).expect("a decline is listed");
        o = w.try_apply(&d, i).expect("the decline is accepted");
    }
    assert_eq!(w.draws(from, a), 2, "draw two applied once (614.5)");
    w.play_on(o, 1 << b, 200);
}

// ------------------------------------------------------------------ item 4

/// From the first priority, seat `c` gets priority with `n` colourless mana
/// and its stone untapped; returns that decision.
fn priority_with_mana(w: &mut W, c: u8, n: u8) -> Decision {
    let pool = |w: &W| -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&w.g.seats[c as usize].mana_pool, i))))
            .sum()
    };
    // The pool is filled at one decision and the list read at the next
    // one in the same step, so the cast is listed (500.4 empties it).
    let mut filled = false;
    w.to(|w, d| {
        let have = pool(w);
        if d.kind == DecisionKind::Priority && d.seat == c && filled && have == u32::from(n) {
            return true;
        }
        w.add_mana(c, n.saturating_sub(have as u8));
        filled = true;
        false
    })
}

/// Seat `c` casts the card in `card` at `d`, targets `target` if it is
/// asked to, and stops at its payment window (601.2g, 601.2h).
fn to_payment(w: &mut W, d: &Decision, card: ObjRef, target: Option<ObjRef>) -> Decision {
    let cast = code(class::CAST, cast::operand(card.slot, 0, 0));
    let i = w.index_where(d, |c| c == cast).expect("the cast is listed");
    let mut x = decision(w.apply(d, i));
    if let Some(t) = target {
        let want = u32::from(t.slot) + 16;
        let i = w
            .index_where(&x, |c| arg_of(c) == want)
            .expect("the target is listed");
        x = decision(w.apply(&x, i));
    }
    assert_eq!(w.posing(&x), Some(FrameKind::Cast), "the payment window");
    x
}

/// Seat 2 concedes at seat 0's payment window; the open cast is rolled
/// back before the departure. Seat 2 stays out, `SeatLeaves` is logged,
/// none of `seat2` is back and seat 0 holds priority.
fn concede_at_payment(w: &mut W, x: &Decision, seat2: &[ObjRef]) {
    let from = w.log.n;
    assert_eq!(w.concede(1 << 2), Ok(true));
    let o = w.step();
    if let Outcome::Decision(d) = o {
        assert_ne!(
            w.posing(&d),
            Some(FrameKind::Cast),
            "the cast was rolled back by the departure"
        );
    }
    assert_ne!(w.left() & 1 << 2, 0, "seat 2 stays out (104.3a)");
    assert!(
        w.log_from(from)
            .iter()
            .any(|e| e.event_kind() == Some(K::SeatLeaves)),
        "the departure is logged"
    );
    let r = w.g.regions();
    for o in seat2 {
        assert!(
            gx_state::store::resolve(r.slots, *o).is_none(),
            "seat 2's object stays gone"
        );
    }
    let d = decision(o);
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, x.seat));
    w.play_on(Outcome::Decision(d), 1 << 2, 200);
}

/// CR 104.3a, 800.4a, 601.2h, 734.1 (F1): seat 0 pays for a spell with
/// seat 2's mana stone, which it controls; seat 2 concedes in the payment
/// window, so the payment can no longer be made. Abandoning it rolls the
/// cast back, and that rollback must not undo the departure.
#[test]
fn another_seats_open_cast_never_undoes_a_concession() {
    let (mut w, _) = W::new(41);
    let bolt = w.put(BOLT, 0, zone::hand(0));
    let stone = w.bf(STONE, 2);
    w.steal(stone, 0);
    let t = w.bf(CARD, 1);
    let d = priority_with_mana(&mut w, 0, 0);
    let x = to_payment(&mut w, &d, bolt, Some(t));
    concede_at_payment(&mut w, &x, &[stone]);
    assert_eq!(w.zone(bolt), zone::hand(0), "the card is back in hand");
}

/// CR 800.4a, 601.2, 734.1 (F1): a cast that needs nothing of the leaver's
/// is rolled back too when another seat concedes during it: the price of
/// rolling back every open cast, so that no departure is inside a mark.
#[test]
fn a_cast_with_no_target_is_rolled_back_by_another_seats_concession() {
    let (mut w, _) = W::new(43);
    let card = w.put(CARD, 0, zone::hand(0));
    w.bf(STONE, 0);
    let t = w.bf(CARD, 2);
    let d = priority_with_mana(&mut w, 0, 2);
    let x = to_payment(&mut w, &d, card, None);
    concede_at_payment(&mut w, &x, &[t]);
    assert_eq!(w.zone(card), zone::hand(0), "the card is back in hand");
}

// ------------------------------------------------------------------ item 5

/// CR 117.5, 704.5f, 800.4a (F2 (a)): seat 2's static keeps another seat's
/// creature alive; seat 2 concedes while that seat holds priority. The state-
/// based check runs before the holder is asked again.
#[test]
fn a_concession_runs_the_sba_check_before_the_holder_acts() {
    let (mut w, d) = W::new(44);
    let h = d.seat;
    let v = (h + 2) % 4;
    w.bf(ANTHEM, v);
    let frail = w.bf(FRAIL, h);
    let d = w.to(|_, d| d.kind == DecisionKind::Priority && d.seat == h);
    assert_eq!(
        w.zone(frail),
        zone::battlefield(n4::N),
        "alive by the static"
    );
    assert_eq!(w.concede(1 << v), Ok(true));
    let next = decision(w.step());
    assert_ne!(next.tag, d.tag, "the decision is posed again");
    assert_ne!(
        w.zone(frail),
        zone::battlefield(n4::N),
        "dead before anyone acts"
    );
    w.play_on(Outcome::Decision(next), 1 << v, 200);
}

/// CR 601.2c, 800.4a (F2 (b)): seat 0 is choosing a target among which is
/// seat 2's creature when seat 2 concedes; the old list's answer is
/// refused (the decision is stale), so no ceased object is ever chosen.
#[test]
fn a_concession_retires_a_target_list_naming_the_leavers_objects() {
    let (mut w, _) = W::new(45);
    let bolt = w.put(BOLT, 0, zone::hand(0));
    let t = w.bf(CARD, 2);
    let d = priority_with_mana(&mut w, 0, 1);
    let cast_bolt = code(class::CAST, cast::operand(bolt.slot, 0, 0));
    let i = w.index_where(&d, |c| c == cast_bolt).unwrap();
    let x = decision(w.apply(&d, i));
    let want = u32::from(t.slot) + 16;
    let k = w
        .index_where(&x, |c| arg_of(c) == want)
        .expect("seat 2's creature is listed");
    assert_eq!(w.concede(1 << 2), Ok(true));
    assert!(w.try_apply(&x, k).is_err(), "the old list is retired");
    let next = decision(w.step());
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, 0));
    assert!(gx_state::store::resolve(w.g.regions().slots, t).is_none());
}
