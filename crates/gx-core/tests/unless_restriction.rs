//! "Can't attack or block unless you control another creature with power N or
//! greater" (CR 508.1c, 509.1b, 613.4c; docs/hld/10-combat.md): the
//! restriction always applies, and its "unless" is checked when a creature is
//! declared as an attacker or a blocker, against the game as it stands then,
//! after every layer. Four seats; every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, PullCx, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

/// The gated creature: 3/3, can't attack or block unless its controller
/// controls another creature with power 4 or greater.
const GATED: u16 = 201;
/// The same static on a 4/4: 4 power of its own is not "another" creature.
const GATED_BIG: u16 = 202;
/// A 3/3 with "+1/+0 to this": 4 power after layer 7.
const PUMP: u16 = 203;
/// A 5/5 with "-2/-0 to this": 3 power after layer 7.
const SHRINK: u16 = 204;
/// A plain 2/2.
const BEAR: u16 = 205;
/// A 3/3 whose `UNLESS_OTHER_POWER` static only functions in the graveyard.
const GRAVE_ONLY_GATED: u16 = 206;
/// A 3/3 whose `UNLESS_OTHER_POWER` static part has `self_only == false`.
const NON_SELF_GATED: u16 = 207;
/// A 3/3 Class whose `UNLESS_OTHER_POWER` static requires level 2.
const LEVEL_GATED: u16 = 208;
/// A 3/3 Case whose `UNLESS_OTHER_POWER` static requires solved.
const SOLVED_GATED: u16 = 209;
/// The gated statics' routine (two rule parts), the pump, the shrink and an
/// effect "this creature loses all its abilities" (CR 613.1f).
const RESTRICT: u16 = 0x2100;
const PUMPS: u16 = 0x2101;
const SHRINKS: u16 = 0x2102;
const RESTRICT_NON_SELF: u16 = 0x2103;
const REMOVE_ALL: u16 = 901;

const RESTRICTED: [Static; 1] = [Static {
    routine: RESTRICT,
    parts: 2,
    zones: 0,
}];
const GRAVE_RESTRICTED: [Static; 1] = [Static {
    routine: RESTRICT,
    parts: 2,
    zones: gx_view::ce::part::zone_bit::GRAVEYARD,
}];
const NON_SELF_RESTRICTED: [Static; 1] = [Static {
    routine: RESTRICT_NON_SELF,
    parts: 2,
    zones: 0,
}];
const PUMPED: [Static; 1] = [Static {
    routine: PUMPS,
    parts: 1,
    zones: 0,
}];
const SHRUNK: [Static; 1] = [Static {
    routine: SHRINKS,
    parts: 1,
    zones: 0,
}];

/// Invented cards: the gated creature, its two enablers and a plain one.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (power, toughness) = match card {
            GATED | PUMP | GRAVE_ONLY_GATED | NON_SELF_GATED | LEVEL_GATED | SOLVED_GATED => (3, 3),
            GATED_BIG => (4, 4),
            SHRINK => (5, 5),
            BEAR => (2, 2),
            _ => return Face::default(),
        };
        Face {
            types: 1 << 3,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            GATED | GATED_BIG | LEVEL_GATED | SOLVED_GATED => &RESTRICTED,
            GRAVE_ONLY_GATED => &GRAVE_RESTRICTED,
            NON_SELF_GATED => &NON_SELF_RESTRICTED,
            PUMP => &PUMPED,
            SHRINK => &SHRUNK,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let (layer, op, bit, p, t, filter) = match (routine, part) {
            (RESTRICT, 0) => (
                layer::RULES,
                Op::Rule,
                ch_flag::CANT_ATTACK >> ch_flag::RULE_SHIFT,
                0,
                0,
                Filter::SELF,
            ),
            (RESTRICT, 1) => (
                layer::RULES,
                Op::Rule,
                ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT,
                0,
                0,
                Filter::SELF,
            ),
            (RESTRICT_NON_SELF, 0) => (
                layer::RULES,
                Op::Rule,
                ch_flag::CANT_ATTACK >> ch_flag::RULE_SHIFT,
                0,
                0,
                Filter {
                    self_only: false,
                    other: true,
                    ..Filter::default()
                },
            ),
            (RESTRICT_NON_SELF, 1) => (
                layer::RULES,
                Op::Rule,
                ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT,
                0,
                0,
                Filter {
                    self_only: false,
                    other: true,
                    ..Filter::default()
                },
            ),
            (PUMPS, 0) => (layer::L7C, Op::ModPt, 0, 1, 0, Filter::SELF),
            (SHRINKS, 0) => (layer::L7C, Op::ModPt, 0, -2, 0, Filter::SELF),
            (REMOVE_ALL, 0) => (layer::L6, Op::RemoveAll, 0, 0, 0, Filter::SELF),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg: u64::from(bit),
            p,
            t,
            from_regs: false,
            cda: false,
            filter,
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_unless_rules(&self) -> bool {
        true
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_class_levels(&self) -> bool {
        true
    }
    fn static_min_level(&self, card: u16, _face: u8, _i: u8) -> u8 {
        if card == LEVEL_GATED { 2 } else { 0 }
    }
    fn has_cases(&self) -> bool {
        true
    }
    fn static_requires_solved(&self, card: u16, _face: u8, _i: u8) -> bool {
        card == SOLVED_GATED
    }
    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        match card {
            GATED | GATED_BIG | GRAVE_ONLY_GATED | NON_SELF_GATED | LEVEL_GATED | SOLVED_GATED => {
                static_cond::UNLESS_OTHER_POWER
            }
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        match card {
            GATED | GATED_BIG | GRAVE_ONLY_GATED | NON_SELF_GATED | LEVEL_GATED | SOLVED_GATED => {
                (0, 4)
            }
            _ => (0, 0),
        }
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

    /// Attack codes offered for `slot` at decision `d`.
    fn attacks_by(&mut self, d: &Decision, slot: u16) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::ATTACK && (c & 0xFF_FFFF) >> 12 == slot as u32)
            .count()
    }

    /// Block codes offered for blocker `slot` at decision `d`.
    fn blocks_by(&mut self, d: &Decision, slot: u16) -> usize {
        self.codes(d)
            .iter()
            .filter(|&&c| class_of(c) == class::BLOCK && (c & 0xFF_FFFF) >> 12 == slot as u32)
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

    /// The first opponent of `a` in seat order (entry 0's target).
    fn next(&self, a: u8) -> u8 {
        u8::from(a == 0)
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

/// Whether `card`, with `others` beside it on the same seat, is offered as an
/// attacker by the active seat.
fn may_attack(card: u16, others: &[u16]) -> bool {
    let mut w = W::new(3);
    let a = w.active();
    let o = w.create(card, a, 0);
    for &c in others {
        w.create(c, a, 0);
    }
    let d = w.to(DecisionKind::DeclareAttackers);
    w.attacks_by(&d, o.slot) > 0
}

/// Whether `card`, with `others` beside it on the defending seat, is offered
/// as a blocker of the active seat's bear.
fn may_block(card: u16, others: &[u16]) -> bool {
    let mut w = W::new(7);
    let a = w.active();
    let def = w.next(a);
    let atk = w.create(BEAR, a, 0);
    let b = w.create(card, def, 0);
    for &c in others {
        w.create(c, def, 0);
    }
    let o = w.declare(atk, def);
    match w.blockers(o) {
        Some(d) => w.blocks_by(&d, b.slot) > 0,
        None => false,
    }
}

/// CR 508.1c, 509.1b, 613.4c: a 3-power creature pumped to 4 by a `+1/+0`
/// static lifts the restriction, though its printed power is 3 and the layers
/// have made it 4: the creature may attack and may block.
#[test]
fn another_creature_pumped_to_the_power_lifts_the_restriction() {
    assert!(
        may_attack(GATED, &[PUMP]),
        "a pumped 4-power creature lifts attack"
    );
    assert!(
        may_block(GATED, &[PUMP]),
        "a pumped 4-power creature lifts block"
    );
}

/// CR 508.1c, 509.1b, 613.4c: a 5-power creature shrunk to 3 by a `-2/-0`
/// static no longer lifts the restriction, though its printed power is 5: the
/// creature may neither attack nor block.
#[test]
fn another_creature_shrunk_below_the_power_keeps_the_restriction() {
    assert!(
        !may_attack(GATED, &[SHRINK]),
        "a shrunk 3-power creature does not lift attack"
    );
    assert!(
        !may_block(GATED, &[SHRINK]),
        "a shrunk 3-power creature does not lift block"
    );
}

/// CR 508.1c: the restricted creature's own power is not "another" creature's,
/// so a 4/4 gated creature alone may not attack.
#[test]
fn the_restricted_creature_is_not_its_own_another_creature() {
    let mut w = W::new(5);
    let a = w.active();
    let big = w.create(GATED_BIG, a, 0);
    let bear = w.create(BEAR, a, 0);
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(
        w.attacks_by(&d, big.slot),
        0,
        "its own power does not count"
    );
    assert!(w.attacks_by(&d, bear.slot) > 0, "the plain bear is offered");
}

/// CR 613.1f, 508.1c: a creature that lost all abilities has no restriction of
/// its own, so a lone 4/4 may attack.
#[test]
fn a_creature_that_lost_all_abilities_has_no_restriction() {
    let mut w = W::new(11);
    let a = w.active();
    let o = w.create(GATED_BIG, a, 0);
    w.effect(o, REMOVE_ALL, a);
    assert_ne!(w.flags(o) & ch_flag::LOST_ALL, 0, "lost all abilities");
    let d = w.to(DecisionKind::DeclareAttackers);
    assert!(
        w.attacks_by(&d, o.slot) > 0,
        "a restricted creature that lost all abilities attacks alone"
    );
}

/// CR 604.5, 508.1c, 509.1b: a static whose zone mask excludes the battlefield
/// does not restrict a battlefield permanent.
#[test]
fn non_battlefield_zone_static_does_not_restrict() {
    assert!(
        may_attack(GRAVE_ONLY_GATED, &[BEAR]),
        "graveyard-only unless static must not forbid attacking"
    );
    assert!(
        may_block(GRAVE_ONLY_GATED, &[BEAR]),
        "graveyard-only unless static must not forbid blocking"
    );
}

/// CR 508.1c, 509.1b: a static whose rule part does not carry `self_only` does
/// not restrict its own source slot.
#[test]
fn non_self_only_static_does_not_restrict() {
    assert!(
        may_attack(NON_SELF_GATED, &[BEAR]),
        "non-self_only unless static must not forbid attacking"
    );
    assert!(
        may_block(NON_SELF_GATED, &[BEAR]),
        "non-self_only unless static must not forbid blocking"
    );
}

/// CR 717.2a, 720.3c: Class level and Case solved gates apply to `unless`
/// statics just as `ce` applies them.
#[test]
fn class_level_and_case_solved_gate_unless_statics() {
    // Level 1 (default): level-2 static is inactive -> may attack.
    assert!(
        may_attack(LEVEL_GATED, &[BEAR]),
        "level-2 unless static must not restrict at level 1"
    );
    // At level 2: level-2 static is active -> restricted alone.
    {
        let mut w = W::new(13);
        let a = w.active();
        let o = w.create(LEVEL_GATED, a, 0);
        let _bear = w.create(BEAR, a, 0);
        let sl = &mut w.g.slots[o.slot as usize];
        sl.ctl_base = gx_state::event::emit::with_class_level(sl.ctl_base, 2);
        let d = w.to(DecisionKind::DeclareAttackers);
        assert_eq!(
            w.attacks_by(&d, o.slot),
            0,
            "level-2 unless static must restrict at level 2"
        );
    }
    // Unsolved Case: solved static is inactive -> may attack.
    assert!(
        may_attack(SOLVED_GATED, &[BEAR]),
        "solved-only unless static must not restrict while unsolved"
    );
    // Solved Case: solved static is active -> restricted alone.
    {
        let mut w = W::new(17);
        let a = w.active();
        let o = w.create(SOLVED_GATED, a, 0);
        let _bear = w.create(BEAR, a, 0);
        let sl = &mut w.g.slots[o.slot as usize];
        sl.ctl_base = gx_state::event::emit::with_solved(sl.ctl_base, true);
        let d = w.to(DecisionKind::DeclareAttackers);
        assert_eq!(
            w.attacks_by(&d, o.slot),
            0,
            "solved-only unless static must restrict once solved"
        );
    }
}
