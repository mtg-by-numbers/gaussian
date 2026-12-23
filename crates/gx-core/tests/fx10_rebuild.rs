//! A seat leaves while a `Replace` frame is open (docs/hld/13-multiplayer.md
//! "Leave"; CR 800.4a, 510.2, 608.3c, 303.4f, 704.5f, 704.5m, 120.3,
//! 702.15b, 616.1):
//! the frame's rows are rebuilt from the store. A row that named an object
//! or pool row the departure took away is dropped, with the rows staged from
//! it; a row whose operand had left before the departure (last-known
//! information) stays; an Aura's `Attach` keeps its place while its move
//! stays. Every engine call around a departure runs armed, allocating
//! nothing.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{GENERIC, Spell, Target, Timing};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind as K, emit, facet, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::kw;
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature and an instant costing `{2}`.
const CARD: u16 = 301;
/// A 2/2 with lifelink (CR 702.15b).
const LINK: u16 = 302;
/// A 2/0 creature: alive only while something gives it toughness.
const FRAIL: u16 = 304;
/// A creature with "creatures get +0/+1" (layer 7c).
const ANTHEM: u16 = 305;
/// An Aura spell costing `{1}`, enchanting any permanent (CR 303.4).
const AURA: u16 = 309;
const ROUTINE: u16 = 9;
const AURA_R: u16 = 11;
const STEAL: u16 = 7;
const ANTHEM_R: u16 = 30;
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
const ANY_PERMANENT: [Target; 1] = [Target::plain(1 << 2, 0, false)];
const ANTHEM_STATIC: [Static; 1] = [Static {
    routine: ANTHEM_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    ret: [Instr; 2],
}

impl Book {
    fn spell(&self, card: u16) -> Spell<'_> {
        let aura = card == AURA;
        let mut cost = [0u8; 8];
        cost[GENERIC] = if aura { 1 } else { 2 };
        Spell {
            cost,
            targets: if aura { &ANY_PERMANENT } else { &[] },
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: if aura { AURA_R } else { ROUTINE },
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let aura = card == AURA;
        Face {
            types: if aura { ENCHANTMENT } else { CREATURE },
            keywords: if card == LINK { kw::LIFELINK } else { 0 },
            attach: u8::from(aura),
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
            ext: 0,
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
            AURA_R => Some(Book::spell(self, AURA)),
            _ => None,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

struct Log(Box<[Event; 4096]>, usize);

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
    /// A four-seat Commander game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 4096]), 0),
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

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner` in `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(n4::N))
    }

    /// A creature that may attack this turn (CR 302.6).
    fn unsick(&mut self, card: u16, owner: u8) -> ObjRef {
        let r = self.bf(card, owner);
        self.g.slots[r.slot as usize].status &= !zone::status::SICK;
        r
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
    fn steal(&mut self, o: ObjRef, ctl: u8, dur_kind: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(0);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &p).unwrap();
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) -> Result<bool, StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| game::leave(cx, mask));
        assert_eq!(armed.disarm(), 0);
        r
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn marked(&self, o: ObjRef) -> u16 {
        self.g.slots[o.slot as usize].damage
    }

    fn life(&self, s: u8) -> i32 {
        self.g.seats[usize::from(s)].life
    }

    fn on_battlefield(&self, o: ObjRef) -> bool {
        self.zone(o) == zone::battlefield(n4::N)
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

    /// The decision after a departure.
    fn next(&mut self) -> Outcome {
        self.try_step().expect("the next decision is posed")
    }
}

fn active(w: &mut W) -> u8 {
    gx_core::control::step::active(&mut *w.g)
}

/// Combat to the damage batch, which waits on seat `b`'s choice between two
/// prevention entries on its blocker `y` (CR 616.1e). `x1` and `x2` attack
/// seat `b`; `y` blocks the second. With `link`, `x1` has lifelink and a
/// plain creature of `b` blocks it.
struct Combat {
    w: W,
    a: u8,
    b: u8,
    x1: ObjRef,
    x2: ObjRef,
    y: ObjRef,
    y1: Option<ObjRef>,
}

fn combat(link: bool) -> Combat {
    let (mut w, _) = W::new(51);
    let a = active(&mut w);
    let b = (a + 1) % 4;
    let x1 = w.unsick(if link { LINK } else { CARD }, a);
    let x2 = w.unsick(CARD, a);
    let y = w.unsick(stub::DOUBLE_PREVENT_ONE, b);
    let y1 = link.then(|| w.unsick(CARD, b));
    let mut d = w.to(|_, d| d.kind == DecisionKind::DeclareAttackers);
    for o in [x1, x2] {
        let want = (o.slot as u32) << 12 | u32::from(b);
        let i = w
            .index_where(&d, |c| {
                class_of(c) == class::ATTACK && (c & 0xFF_FFFF) == want
            })
            .expect("attack offered");
        d = decision(w.apply(&d, i));
    }
    let o = w.apply(&d, d.count - 1);
    let mut d = decision(w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers));
    for (blocker, attacker) in [(Some(y), 1), (y1, 0)] {
        let Some(blocker) = blocker else { continue };
        let i = w
            .index_where(&d, |c| {
                class_of(c) == class::BLOCK
                    && (c & 0xFF_FFFF) >> 12 == blocker.slot as u32
                    && (c & 0xFFF) == attacker
            })
            .expect("block offered");
        d = decision(w.apply(&d, i));
    }
    let mut o = w.apply(&d, d.count - 1);
    for _ in 0..200 {
        let Outcome::Decision(d) = o else { break };
        if w.posing(&d) == Some(FrameKind::Replace) {
            break;
        }
        let i = if d.kind == DecisionKind::DeclareBlockers {
            d.count - 1
        } else {
            0
        };
        o = w.apply(&d, i);
    }
    let d = decision(o);
    assert_eq!(w.posing(&d), Some(FrameKind::Replace), "the damage choice");
    Combat {
        w,
        a,
        b,
        x1,
        x2,
        y,
        y1,
    }
}

/// CR 104.3a, 800.4a, 510.2 (item 1): the attacking seat concedes at the
/// replacement choice inside its own combat damage batch. Its creatures
/// ceased, so no damage is dealt by them: the batch finishes, no answer errs
/// with `Stale`, and nobody is dealt anything.
#[test]
fn an_attacker_conceding_in_combat_damage_leaves_the_game_going() {
    let mut c = combat(false);
    assert_eq!(c.w.concede(1 << c.a), Ok(true));
    let o = c.w.next();
    assert_eq!(c.w.life(c.b), 40, "no damage from ceased attackers");
    assert_eq!(c.w.marked(c.y), 0, "the blocker was dealt nothing");
    c.w.play_on(o, 1 << c.a, 300);
}

/// CR 800.4a, 510.2 (item 3): the blocker's owner concedes. The blocker
/// ceased, so the damage it would deal to the attacker is not dealt: the
/// attacker is not marked and lives.
#[test]
fn a_blocker_that_left_deals_no_damage() {
    let mut c = combat(false);
    assert_eq!(c.w.concede(1 << c.b), Ok(true));
    let o = c.w.next();
    assert!(
        c.w.on_battlefield(c.x2),
        "no damage from a creature that left"
    );
    assert_eq!(c.w.marked(c.x2), 0);
    c.w.play_on(o, 1 << c.b, 300);
}

/// CR 800.4a, 120.3, 702.15b (item 3, F8): a lifelinking attacker's damage
/// to a blocker was staged with its lifelink gain before the choice on a
/// later row. The blocker's owner concedes: the damage is not dealt, so the
/// life it would gain is not gained.
#[test]
fn a_dropped_damage_row_takes_its_lifelink_gain() {
    let mut c = combat(true);
    assert_eq!(c.w.concede(1 << c.b), Ok(true));
    let o = c.w.next();
    assert_eq!(c.w.life(c.a), 40, "no life from damage that was not dealt");
    assert!(c.y1.is_some_and(|y1| !c.w.on_battlefield(y1)));
    assert_eq!(c.w.marked(c.x1), 0);
    c.w.play_on(o, 1 << c.b, 300);
}

/// A bystander's concession (CR 800.4a): the batch goes on with its
/// damage, since nothing it names left.
#[test]
fn a_bystanders_concession_keeps_combat_damage() {
    let mut c = combat(false);
    let c3 = (c.a + 2) % 4;
    assert_eq!(c.w.concede(1 << c3), Ok(true));
    let mut o = c.w.next();
    while let Outcome::Decision(d) = o {
        if c.w.posing(&d) != Some(FrameKind::Replace) {
            break;
        }
        o = c.w.apply(&d, 0);
    }
    assert_eq!(
        c.w.life(c.b),
        38,
        "the unblocked attacker's damage is dealt"
    );
    c.w.play_on(o, 1 << c3, 300);
}

/// A `DamageDealt` row staged by the test: source `src`, recipient `y`, 3
/// damage, no combat flag (CR 120.3). `y` carries two prevention entries,
/// so the row waits on a choice. Returns whether `y` was dealt damage after
/// seat `c` concedes at that choice and the game plays on.
fn damage_row_then_concession(src_gone_before: bool) -> bool {
    let (mut w, pending) = W::new(60);
    let (c, b) = (1, 2);
    let y = w.bf(stub::DOUBLE_PREVENT_ONE, b);
    let src = w.bf(CARD, c);
    if src_gone_before {
        let to = pack_dest(zone::graveyard(usize::from(c)), Pos::Top);
        w.em(Event::zone_move(0, src.to_u32(), to, Cause::Discard));
    }
    let row = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(y.to_u32())
        .with_c(3);
    let acted = w.with(|cx| {
        let env = &mut *cx.env;
        act::act::<Full, dyn FullLog, St>(cx.g, cx.d, cx.log, &mut env.derive, &[row], &[], &[])
    });
    assert!(matches!(acted, Ok(Acted::Suspended { .. })), "{acted:?}");
    // The priority decision pending below the frame is answered (a pass), so
    // the frame poses its own choice.
    w.with(|cx| cx.answer(pending.frame, code(class::PASS, 0)).unwrap());
    let d = decision(w.step());
    assert_eq!(w.posing(&d), Some(FrameKind::Replace));
    assert_eq!(w.concede(1 << c), Ok(true));
    let mut o = w.next();
    while let Outcome::Decision(d) = o {
        if w.posing(&d) != Some(FrameKind::Replace) {
            break;
        }
        o = w.apply(&d, 0);
    }
    let dealt = w.marked(y) > 0 || !w.on_battlefield(y);
    w.play_on(o, 1 << c, 300);
    dealt
}

/// CR 800.4a, 608.2h (item 1): a source that ceased in the departure deals
/// nothing; one that had already left before it is read as last-known
/// information, and its row stays.
#[test]
fn a_source_gone_before_the_departure_keeps_its_row() {
    assert!(!damage_row_then_concession(false), "the leaver's source");
    assert!(damage_row_then_concession(true), "last-known source");
}

/// The cleanup batch (CR 514.2) of a damaged creature with an optional
/// replacement, plus an ending row for something seat 1 owns. Seat 1
/// concedes at the choice: the departure frees what the row names, so the
/// row is dropped, the choice is posed again to the creature's owner and
/// the batch finishes.
fn cleanup_with(setup: impl FnOnce(&mut W, ObjRef)) {
    let (mut w, _) = W::new(36);
    w.bf(stub::MAY_KEEP_DAMAGE, 1);
    w.bf(stub::MAY_KEEP_DAMAGE, 2);
    let x = w.bf(CARD, 2);
    w.damage(x, 1);
    setup(&mut w, x);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    assert_eq!(w.concede(1 << 1), Ok(true));
    let again = decision(w.step());
    assert_eq!(w.posing(&again), Some(FrameKind::Replace));
    w.play_on(Outcome::Decision(again), 1 << 1, 200);
    assert!(w.on_battlefield(x));
    let _ = d;
}

/// CR 514.2, 800.4a (item 1): a leaver's "until end of turn" control effect
/// is freed by the departure; its staged `CeEnd` row drops.
#[test]
fn a_leavers_ended_effect_in_a_cleanup_batch_is_dropped() {
    cleanup_with(|w, x| w.steal(x, 1, dur::END_OF_TURN));
}

/// CR 514.2, 615.1, 800.4a (item 1): a shield on a leaver is ended by the
/// departure; its staged `ShieldEnd` row drops.
#[test]
fn a_leavers_shield_in_a_cleanup_batch_is_dropped() {
    cleanup_with(|w, _| {
        w.g.shields[0] = Shield {
            recipient: 1,
            remaining: 1,
            ..Shield::ZERO
        };
        w.g.shields_free[0] &= !1;
        EmitDerived::regions(&mut *w.d).bump(facet::SHIELDS);
    });
}

/// An Aura spell on the stack, aimed at a permanent that waits on an
/// optional "enters" choice (CR 608.3c). Returns the world at that choice,
/// the Aura's slot, the host and the caster.
fn aura_entering() -> (W, u16, ObjRef, u8) {
    let (mut w, d0) = W::new(3);
    let host = w.bf(stub::MAY_ENTER, (d0.seat + 2) % 4);
    for s in 0..4 {
        w.put(AURA, s, zone::hand(usize::from(s)));
        w.add_mana(s, 1);
    }
    // The next seat to hold priority casts: the mana and cards were put
    // after `d0` was posed, so its list is stale.
    let d = decision(w.apply(&d0, 0));
    let caster = d.seat;
    assert_ne!(caster, w.g.slots[host.slot as usize].owner());
    let i = w
        .index_where(&d, |c| class_of(c) == class::CAST)
        .expect("the Aura is castable");
    let t = decision(w.apply(&d, i));
    let p = decision(w.apply(&t, 0));
    let aura = w.with(|cx| {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(n4::N))[0]
    });
    let o = w.until(Outcome::Decision(p), |w, d| {
        w.posing(d) == Some(FrameKind::Replace)
    });
    assert!(
        matches!(o, Outcome::Decision(_)),
        "the entry waits on a choice"
    );
    (w, aura, host, caster)
}

fn resolve_fully(w: &mut W, o: Outcome) {
    let stack = usize::from(zone::stack(n4::N));
    let o = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.g.zones[stack].len == 0
    });
    assert!(matches!(o, Outcome::Decision(_)));
}

/// CR 608.3c, 303.4f (item 2): a bystander concedes while the Aura's
/// entering waits on a choice. Its `Attach` names the object the move makes,
/// which does not exist yet; it is kept with the move, and the Aura enters
/// attached.
#[test]
fn a_bystanders_concession_keeps_an_entering_aura_attached() {
    let (mut w, aura, host, caster) = aura_entering();
    let by = (0..4u8)
        .find(|&s| s != caster && s != host_owner(&w, host))
        .unwrap();
    assert_eq!(w.concede(1 << by), Ok(true));
    let o = w.step();
    resolve_fully(&mut w, o);
    let s = &w.g.slots[usize::from(aura)];
    assert_eq!(
        (s.zone, s.attached),
        (zone::battlefield(n4::N), host.to_u32())
    );
}

fn host_owner(w: &W, host: ObjRef) -> u8 {
    w.g.slots[host.slot as usize].owner()
}

/// CR 608.3c, 704.5m (item 2): the host's controller concedes. The host
/// ceased, so the `Attach` row is dropped with nothing left to attach to;
/// the Aura enters unattached and the state-based check puts it away. No
/// error, and the game goes on.
#[test]
fn a_hosts_concession_drops_the_aura_attach_row() {
    let (mut w, aura, host, caster) = aura_entering();
    let h = host_owner(&w, host);
    assert_ne!(h, caster);
    assert_eq!(w.concede(1 << h), Ok(true));
    let o = w.step();
    resolve_fully(&mut w, o);
    let s = &w.g.slots[usize::from(aura)];
    assert_ne!(
        s.zone,
        zone::battlefield(n4::N),
        "an unattached Aura does not stay"
    );
    assert_eq!(s.attached, 0);
}

/// #386, CR 704.5f, 800.4a, 616.1 (item 4): the decider of a state-based
/// batch's only replacement choice concedes and every row drops, so the
/// check the departure needs runs again before the next player acts. The
/// conceding seat's static kept the 0-toughness creature alive; with it
/// gone the creature dies, and its two "dies to exile" effects make that
/// death a replacement choice for its controller. Each such choice is
/// answered; the creature is gone before any `Priority` decision.
#[test]
fn a_concession_that_drops_every_state_based_row_still_runs_the_check() {
    let (mut w, d) = W::new(44);
    let h = d.seat;
    let v = (h + 2) % 4;
    w.bf(ANTHEM, v);
    let frail = w.bf(FRAIL, h);
    w.bf(stub::DIE_TO_EXILE, (h + 1) % 4);
    w.bf(stub::DIE_TO_EXILE, (h + 3) % 4);
    let dying = w.bf(CARD, v);
    w.damage(dying, 3);
    let d = w.to(|w, d| w.posing(d) == Some(FrameKind::Replace));
    assert_eq!(d.answerer, v);
    assert!(w.on_battlefield(frail), "alive by the static");
    assert_eq!(w.concede(1 << v), Ok(true));
    let armed = gx_alloc::check::arm();
    let mut o = w.next();
    let mut asked = 0;
    let next = loop {
        let d = decision(o);
        if d.kind == DecisionKind::Priority {
            break d;
        }
        assert_eq!(w.posing(&d), Some(FrameKind::Replace), "616.1: {d:?}");
        assert_eq!(d.answerer, h, "616.1: the dying creature's controller");
        asked += 1;
        o = w.try_apply(&d, 0).expect("the answer is taken");
    };
    assert_eq!(armed.disarm(), 0);
    assert!(asked >= 1, "the death waited on a replacement choice");
    assert_ne!(next.answerer, v, "800.4a: no left seat acts");
    assert!(!w.on_battlefield(frail), "dead before anyone acts");
}
