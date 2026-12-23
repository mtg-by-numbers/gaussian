//! Rules effects that limit combat (CR 613.11, 508.1c, 509.1b; docs/hld/10-combat.md):
//! "can't block" from a static, "can't be blocked" from an effect that lasts
//! until end of turn, and "can't attack" on the object itself. The rules are
//! bits of the `chars` entry the layer walk's last sweep sets; the declare
//! frames' lists read them. Four seats; every engine call runs armed with
//! zero allocations.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
/// "Stub Fog Wall": creatures your opponents control can't block.
const FOG_WALL: u16 = 102;
/// "Stub Pacifist": this creature can't attack.
const PACIFIST: u16 = 103;
/// "Stub Menacer": a 2/2 with menace.
const MENACER: u16 = 104;
/// "Stub Sitter": a 2/2 that can't block.
const SITTER: u16 = 105;
/// The routines: the wall's static, the pacifist's, and the effect "target
/// creature can't be blocked this turn" ("Stub Shadowstep").
const FOG: u16 = 0x2000;
const PACE: u16 = 0x2001;
const SITS: u16 = 0x2002;
const SHADOWSTEP: u16 = 900;
/// The effects "all creatures able to block target creature this turn do so"
/// ("Stub Beckon") and "target creature must be blocked this turn if able"
/// ("Stub Taunt").
const BECKON: u16 = 901;
const TAUNT: u16 = 902;

/// Invented cards: a 2/2, a 0/3 wall and a 2/2 with a rule static each.
struct Cards;

const FOG_STATIC: [Static; 1] = [Static {
    routine: FOG,
    parts: 1,
    zones: 0,
}];
const SIT_STATIC: [Static; 1] = [Static {
    routine: SITS,
    parts: 1,
    zones: 0,
}];
const PACE_STATIC: [Static; 1] = [Static {
    routine: PACE,
    parts: 1,
    zones: 0,
}];

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness) = match card {
            BEAR | PACIFIST | MENACER | SITTER => (2, 2),
            FOG_WALL => (0, 3),
            _ => return Face::default(),
        };
        Face {
            types: 1 << 3,
            power,
            toughness,
            keywords: if card == MENACER { kw::MENACE } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            FOG_WALL => &FOG_STATIC,
            PACIFIST => &PACE_STATIC,
            SITTER => &SIT_STATIC,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let (arg, filter) = match (routine, part) {
            (FOG, 0) => (
                u64::from(ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT),
                Filter {
                    self_only: false,
                    types_any: 1 << 3,
                    ctl: Rel::Opponent,
                    other: false,
                    attached: false,
                },
            ),
            (PACE, 0) => (
                u64::from(ch_flag::CANT_ATTACK >> ch_flag::RULE_SHIFT),
                Filter::SELF,
            ),
            (SITS, 0) => (
                u64::from(ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT),
                Filter::SELF,
            ),
            (SHADOWSTEP, 0) => (
                u64::from(ch_flag::CANT_BE_BLOCKED >> ch_flag::RULE_SHIFT),
                Filter::SELF,
            ),
            (BECKON, 0) => (
                u64::from(ch_flag::spare::BLOCKED_BY_ALL) << ch_flag::RULE_SPARE_SHIFT,
                Filter::SELF,
            ),
            (TAUNT, 0) => (
                u64::from(ch_flag::spare::BE_BLOCKED) << ch_flag::RULE_SPARE_SHIFT,
                Filter::SELF,
            ),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
struct Log {
    ev: [Event; 8192],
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

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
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

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    #[allow(dead_code)]
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    #[allow(dead_code)]
    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        // Set up as if it had been there since its controller's turn began
        // (CR 302.6): a creature that enters mid-turn is summoning sick.
        self.g.slots[r.slot as usize].status &= !status::SICK;
        r
    }
}

impl W {
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Passes (entry 0) until a decision of `kind`.
    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    /// The decision's legal codes.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).map(|i| self.code(d, i)).collect()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }
}

/// The first opponent of `a` in seat order (entry 0's target).
fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

impl W {
    /// Attack codes offered for `slot` at decision `d`.
    fn attacks_by(&mut self, d: &Decision, slot: u16) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == slot as u32)
            .count()
    }

    /// Block codes at decision `d`.
    fn blocks(&mut self, d: &Decision) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::BLOCK)
            .count()
    }

    /// Declares `o` attacking seat `t`, then DONE; the outcome after.
    fn declare(&mut self, o: ObjRef, t: u8) -> Outcome {
        let d = self.to(DecisionKind::DeclareAttackers);
        let codes = self.codes(&d);
        let want = codes
            .iter()
            .position(|&c| {
                class_of(c) == class::ATTACK
                    && (c & 0xFF_FFFF) == ((o.slot as u32) << 12 | t as u32)
            })
            .expect("attack offered");
        let o = self.apply(&d, want as u16);
        let Outcome::Decision(d) = o else {
            panic!("{o:?}")
        };
        let done = self.codes(&d).len() - 1;
        self.apply(&d, done as u16)
    }

    /// Passes to the declare blockers decision, or `None` when combat ends
    /// with no such decision (no creature may block).
    fn blockers(&mut self, o: Outcome) -> Option<Decision> {
        let armed = gx_alloc::check::arm();
        let o = self.until(o, |w, d| {
            d.kind == DecisionKind::DeclareBlockers || w.rows_in_combat() == 0
        });
        assert_eq!(armed.disarm(), 0);
        match o {
            Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers => Some(d),
            _ => None,
        }
    }

    /// `o`'s `chars` flags after a pull.
    fn flags(&mut self, o: ObjRef) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        cx.pull(ViewId::Chars).unwrap();
        let v = cx.d.view();
        chars::get(&v, o.slot as usize).expect("an entry").flags
    }

    /// One `CeAdd` through `act`, the way a resolving effect writes it:
    /// routine `routine`, scope and source `o`, until end of turn.
    fn effect(&mut self, o: ObjRef, routine: u16, ctl: u8) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("a free effect record");
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[ev],
            &[],
            &payload,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap();
    }
}

/// CR 509.1b, 613.11: with no rule, an opponent's creature may block; with
/// "creatures your opponents control can't block" on the attacker's side,
/// no creature of any opponent is a candidate, so the blockers step poses
/// no decision. The wall's own side is untouched.
#[test]
fn a_static_cant_block_keeps_opponents_creatures_out_of_every_block_list() {
    // Control: a bear defends and is offered.
    let mut w = W::new(3);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a, 0);
    w.create(BEAR, def, 0);
    let o = w.declare(atk, def);
    let d = w.blockers(o).expect("a blocker decision");
    assert!(w.blocks(&d) > 0);

    // With the wall on the attacker's side: none of the three opponents blocks.
    let mut w = W::new(3);
    let a = w.active();
    let atk = w.create(BEAR, a, 0);
    w.create(FOG_WALL, a, 0);
    for s in 0..4u8 {
        if s != a {
            w.create(BEAR, s, 0);
        }
    }
    let wall_side = w.create(BEAR, a, 0);
    let o = w.declare(atk, next(a));
    assert!(w.blockers(o).is_none(), "no opponent creature may block");
    assert_eq!(w.flags(wall_side) & ch_flag::CANT_BLOCK, 0);
}

/// CR 509.1b, 611.2a, 613.11: "target creature can't be blocked this
/// turn" makes the attacker never a block candidate; the effect ends with
/// the turn and the bit goes with it.
#[test]
fn an_effect_cant_be_blocked_lasts_until_end_of_turn() {
    let mut w = W::new(4);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a, 0);
    w.create(BEAR, def, 0);
    assert_eq!(w.flags(atk) & ch_flag::CANT_BE_BLOCKED, 0);
    w.effect(atk, SHADOWSTEP, a);
    assert_ne!(w.flags(atk) & ch_flag::CANT_BE_BLOCKED, 0);
    let o = w.declare(atk, def);
    assert!(
        w.blockers(o).is_none(),
        "an unblockable attacker is not blocked"
    );
    // The turn passes: the duration ended and the bit with it.
    let o = w.step();
    let _ = w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.active() != a
    });
    assert_eq!(w.flags(atk) & ch_flag::CANT_BE_BLOCKED, 0);
}

/// CR 508.1c, 613.11: "this creature can't attack" keeps it out of the attack
/// list; another creature of the same seat is offered.
#[test]
fn a_creature_that_cant_attack_is_never_in_the_attack_list() {
    let mut w = W::new(5);
    let a = w.active();
    let pacifist = w.create(PACIFIST, a, 0);
    let bear = w.create(BEAR, a, 0);
    let armed = gx_alloc::check::arm();
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.attacks_by(&d, pacifist.slot), 0);
    assert_eq!(w.attacks_by(&d, bear.slot), 3);
}

/// D2, D6: rolling the store back across the effect restores it byte for
/// byte, and the rule bit with it.
#[test]
fn rollback_restores_the_store_across_the_effect() {
    let mut w = W::new(6);
    let a = w.active();
    let atk = w.create(BEAR, a, 0);
    assert_eq!(w.flags(atk) & ch_flag::CANT_BE_BLOCKED, 0);
    let snap = *w.g;
    let h = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let k = (0..w.g.ce.len())
        .find(|&k| w.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
        .expect("a free effect record");
    let mut r = CeRecord {
        src: atk.to_u32(),
        scope: atk.to_u32(),
        routine: SHADOWSTEP,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    r.set_controller(a);
    r.set_flags(ce_flag::LOCKED);
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&r, &mut payload));
    let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
    let mut pcx = PullCx::new(&PROG, &mut *w.x);
    let armed = gx_alloc::check::arm();
    act::act::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), &mut pcx, &[ev], &[], &payload).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g != snap);
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert!(*w.g == snap, "store differs after rollback");
    assert_eq!(w.flags(atk) & ch_flag::CANT_BE_BLOCKED, 0);
}

/// CR 702.111b, 509.1b, 613.11: a menace attacker needs two blockers. With one
/// creature that may block and one that "can't block", no first blocker may be
/// offered (it could never be joined), and the seat is never left owing a
/// second blocker with nothing to pick. With two that may block, both are offered.
#[test]
fn menace_is_not_offered_a_first_blocker_when_the_second_cannot_block() {
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let atk = w.create(MENACER, a, 0);
    w.create(BEAR, def, 0);
    w.create(SITTER, def, 0);
    let o = w.declare(atk, def);
    let offered = w.blockers(o).map_or(0, |d| w.blocks(&d));
    assert_eq!(offered, 0, "no first blocker without a possible second");

    // Control: two creatures that may block are both offered.
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let atk = w.create(MENACER, a, 0);
    w.create(BEAR, def, 0);
    w.create(BEAR, def, 0);
    let o = w.declare(atk, def);
    let d = w.blockers(o).expect("a blocker decision");
    assert_eq!(w.blocks(&d), 2);
}

/// CR 509.1, 702.111b: with a menace attacker and one creature that "can't
/// block" beside one that may, the seat is either skipped (no block possible)
/// or holds a decision that lists a legal answer; never an empty decision.
#[test]
fn a_menace_attacked_seat_never_holds_an_empty_decision() {
    for sitters in 1..=2u8 {
        let mut w = W::new(7);
        let a = w.active();
        let def = next(a);
        let atk = w.create(MENACER, a, 0);
        if sitters == 1 {
            w.create(BEAR, def, 0);
        }
        w.create(SITTER, def, 0);
        let o = w.declare(atk, def);
        if let Some(d) = w.blockers(o) {
            assert_eq!(w.blocks(&d), 0);
            assert!(!w.codes(&d).is_empty(), "declaring no blocks stays legal");
        }
    }
}

/// CR 509.1c, 611.2c: an effect's "all creatures able to block it do so" holds
/// each untapped creature of the seat to it, in a program without one combat
/// check; a tapped creature is not asked.
#[test]
fn an_effects_lure_holds_every_able_blocker() {
    let mut w = W::new(8);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a, 0);
    w.create(BEAR, def, 0);
    w.create(BEAR, def, 0);
    let tapped = w.create(BEAR, def, 0);
    w.em(Event::tap(0, tapped.to_u32()));
    w.effect(atk, BECKON, a);
    let o = w.declare(atk, def);
    let d = w.blockers(o).expect("a blocker decision");
    assert_eq!((w.blocks(&d), w.codes(&d).len()), (2, 2), "no DONE");
    let o = w.apply(&d, 0);
    let d = w.blockers(o).expect("the second blocker is owed too");
    assert_eq!((w.blocks(&d), w.codes(&d).len()), (1, 1));
    let o = w.apply(&d, 0);
    assert!(w.blockers(o).is_none(), "both blocks are declared");
}

/// CR 509.1c, 611.2c: an effect's "must be blocked if able" asks for one
/// blocker; with it declared the seat may finish.
#[test]
fn an_effects_must_be_blocked_asks_for_one_blocker() {
    let mut w = W::new(9);
    let a = w.active();
    let def = next(a);
    let atk = w.create(BEAR, a, 0);
    w.create(BEAR, def, 0);
    w.create(BEAR, def, 0);
    w.effect(atk, TAUNT, a);
    let o = w.declare(atk, def);
    let d = w.blockers(o).expect("a blocker decision");
    assert_eq!((w.blocks(&d), w.codes(&d).len()), (2, 2), "no DONE");
    let o = w.apply(&d, 0);
    let d = w.blockers(o).expect("the other may still block");
    assert_eq!((w.blocks(&d), w.codes(&d).len()), (1, 2), "DONE is back");
}
