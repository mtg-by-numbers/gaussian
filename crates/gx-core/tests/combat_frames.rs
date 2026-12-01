//! Combat (docs/hld/10-combat.md; CR 506 to 511, D16): the declare
//! attackers and declare blockers frames offer only legal options, one
//! declaration per action through `act`; combat damage is one batch through
//! the damage interface; lethal damage is the `Sba` frame's; the end of
//! combat removes every combatant (511.3). Every engine call runs armed with
//! zero allocations.

gx_alloc::install!();

use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{class, class_of};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, combat_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const ZERO: u16 = 102;
const LEGEND: u16 = 103;
const WALKER: u16 = 104;
const BIG: u16 = 105;
/// Routines of the invented continuous effects the combat check tests use:
/// the object loses the creature type (613.1d), gains a type but stays a
/// creature, and changes controller (613.1b). Each is `Filter::SELF` over
/// the record's locked object.
const LOSE_CREATURE: u16 = 900;
const GAIN_ARTIFACT: u16 = 901;
const STEAL: u16 = 902;

/// Invented cards: a 2/2, a 0/0, a legendary 2/2, a planeswalker, a 5/5.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let creature = 1 << 3;
        let (types, supertypes, power, toughness) = match card {
            BEAR => (creature, 0, 2, 2),
            ZERO => (creature, 0, 0, 0),
            LEGEND => (creature, 1 << 1, 2, 2),
            WALKER => (1 << 11, 0, 0, 0),
            BIG => (creature, 0, 5, 5),
            _ => return Face::default(),
        };
        Face {
            types,
            supertypes,
            power,
            toughness,
            name: card as u32,
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let (layer, op, arg) = match (routine, part) {
            (LOSE_CREATURE, 0) => (layer::L4, Op::RemoveTypes, 1 << 3),
            (GAIN_ARTIFACT, 0) => (layer::L4, Op::AddTypes, 1),
            (STEAL, 0) => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER),
            _ => return None,
        };
        Some(Part {
            layer,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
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
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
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
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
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

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Logged rows of `kind` since row `from`.
    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }
}

impl W {
    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn life(&self, s: usize) -> i32 {
        self.g.seats[s].life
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
            Ctx::<Full, Log, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, i as u32).unwrap()
    }

    fn rows_in_combat(&self) -> usize {
        let h = &self.g.combat;
        u16::from_le_bytes([h[4], h[5]]) as usize
    }
}

/// The first opponent of `a` in seat order: entry 0's target (targets are
/// offered in ascending seat order).
fn next(a: u8) -> u8 {
    u8::from(a == 0)
}

/// CR 508.1a, 508.1b, 508.1f, 510.1a, 510.2, 511.3: one creature attacks
/// its first opponent unblocked; its targets are the three opponents (four
/// seats); it taps; the defender loses 2 life in one combat damage batch;
/// the end of combat removes it from combat.
#[test]
fn combat_an_unblocked_attacker_deals_its_power_to_the_seat_it_attacks() {
    let mut w = W::new(3);
    let a = w.active();
    let bear = w.create(BEAR, a, 0);
    let def = next(a);
    let armed = gx_alloc::check::arm();
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(armed.disarm(), 0);
    let codes = w.codes(&d);
    assert_eq!(codes.len(), 4, "three opponents and DONE: {codes:x?}");
    assert_eq!(class_of(*codes.last().unwrap()), class::DONE);
    assert_eq!(w.posing(&d), Some(FrameKind::DeclareAttackers));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(o, Outcome::Decision(_)));
    assert_eq!(w.rows(from, K::DeclareAttacker).count(), 1);
    assert_ne!(w.g.slots[bear.slot as usize].status & status::TAPPED, 0);
    assert_ne!(w.g.slots[bear.slot as usize].status & status::ATTACKING, 0);
    let armed = gx_alloc::check::arm();
    let o = w.apply(
        &match o {
            Outcome::Decision(d) => d,
            _ => unreachable!(),
        },
        0,
    );
    let _ = w.until(o, |w, _| w.rows_in_combat() == 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.life(def as usize), 18);
    let dealt: Vec<&Event> = w.rows(from, K::DamageDealt).collect();
    assert_eq!(dealt.len(), 1);
    assert_eq!(dealt[0].flags() & 1, 1, "combat damage");
    assert_eq!(w.rows(from, K::RemoveFromCombat).count(), 1);
    assert_eq!(w.g.slots[bear.slot as usize].status & status::ATTACKING, 0);
}

/// CR 509.1a, 510.1c, 510.1d, 704.5g: a defender blocks with its 2/2; both
/// deal 2 in one batch, no player loses life, and the `Sba` frame destroys
/// both. A creature already blocking is offered no second block.
#[test]
fn combat_a_blocked_attacker_and_its_blocker_trade() {
    let mut w = W::new(5);
    let a = w.active();
    let def = next(a);
    let bear = w.create(BEAR, a, 0);
    let wall = w.create(BEAR, def, 0);
    let d = w.to(DecisionKind::DeclareAttackers);
    let from = w.log.n;
    let o = w.apply(&d, 0);
    let armed = gx_alloc::check::arm();
    let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    assert_eq!(d.seat, def);
    let codes = w.codes(&d);
    assert_eq!(codes.len(), 2, "one block and DONE: {codes:x?}");
    assert_eq!(class_of(codes[0]), class::BLOCK);
    let armed = gx_alloc::check::arm();
    let o = w.apply(&d, 0);
    let _ = w.until(o, |w, _| {
        w.zone(bear) != zone::battlefield(n4::N) && w.rows_in_combat() == 0
    });
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.rows(from, K::DeclareBlocker).count(), 1);
    let dealt: Vec<&Event> = w.rows(from, K::DamageDealt).collect();
    assert_eq!(dealt.len(), 2);
    assert_eq!(dealt[0].batch, dealt[1].batch, "one damage batch (510.2)");
    assert_eq!(w.zone(bear), zone::graveyard(a as usize));
    assert_eq!(w.zone(wall), zone::graveyard(def as usize));
    for s in 0..4 {
        assert_eq!(w.life(s), 20);
    }
}

/// CR 506.4: a combatant that leaves the battlefield leaves combat in its
/// zone move's fold; its attacker stays blocked (509.1h) and, with no
/// blocker left, deals no damage (510.1c).
#[test]
fn combat_a_blocker_that_leaves_leaves_its_attacker_blocked() {
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let _bear = w.create(BIG, a, 0);
    let wall = w.create(BEAR, def, 0);
    let d = w.to(DecisionKind::DeclareAttackers);
    let from = w.log.n;
    let o = w.apply(&d, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    let Outcome::Decision(d) = o else {
        panic!("{o:?}")
    };
    let o = w.apply(&d, 0);
    let Outcome::Decision(p) = o else {
        panic!("{o:?}")
    };
    assert_eq!(p.kind, DecisionKind::Priority);
    let gone = Event::zone_move(
        0,
        wall.to_u32(),
        pack_dest(zone::exile(n4::N), Pos::Top),
        Cause::Exile,
    );
    w.em(gone);
    assert_eq!(w.g.slots[wall.slot as usize].status & status::BLOCKING, 0);
    let armed = gx_alloc::check::arm();
    let o = w.apply(&p, 0);
    let _ = w.until(o, |w, _| w.rows_in_combat() == 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 0);
    assert_eq!(w.life(def as usize), 20);
}

/// CR 508.8, 510.4 (REVIEW-main-1b83484 F6): the declare blockers and
/// combat damage steps are skipped only when no creature was declared as an
/// attacker. An attacker that leaves the battlefield during the declare
/// attackers step leaves both steps in the turn; the next combat's
/// beginning clears the declared flag.
#[test]
fn combat_removing_the_only_attacker_keeps_the_combat_steps() {
    let mut w = W::new(3);
    let a = w.active();
    let bear = w.create(BEAR, a, 0);
    let d = w.to(DecisionKind::DeclareAttackers);
    let o = w.apply(&d, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(w.rows_in_combat(), 1);
    let from = w.log.n;
    let grave = pack_dest(zone::graveyard(a as usize), Pos::Top);
    w.em(Event::zone_move(0, bear.to_u32(), grave, Cause::Destroy));
    assert_eq!(w.rows_in_combat(), 0);
    let armed = gx_alloc::check::arm();
    let mut o = o;
    for _ in 0..200 {
        let main2 = w
            .rows(from, K::StepBegin)
            .any(|e| e.c() == u32::from(gx_core::control::step::id::MAIN2));
        if main2 {
            break;
        }
        let Outcome::Decision(d) = o else { break };
        o = w.apply(&d, 0);
    }
    assert_eq!(armed.disarm(), 0);
    let steps: Vec<u32> = w.rows(from, K::StepBegin).map(|e| e.c()).collect();
    for s in [
        gx_core::control::step::id::BLOCKERS,
        gx_core::control::step::id::DAMAGE,
    ] {
        assert!(steps.contains(&u32::from(s)), "step {s} ran: {steps:?}");
    }
    assert_eq!(
        u32::from(gx_core::control::step::id::BEGIN_COMBAT),
        4,
        "the fold's BEGIN_COMBAT"
    );
}

/// CR 506.4, 702.26b (REVIEW-main-c078104 F26): an attacker that phases out
/// is removed from combat by the combat check before damage; it deals no
/// damage and is not attacking when it phases in again.
#[test]
fn combat_a_phased_out_attacker_leaves_combat() {
    let mut w = W::new(7);
    let a = w.active();
    let def = next(a);
    let bear = w.create(BIG, a, 0);
    let d = w.to(DecisionKind::DeclareAttackers);
    let from = w.log.n;
    let o = w.apply(&d, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    let Outcome::Decision(p) = o else {
        panic!("{o:?}")
    };
    assert_ne!(w.g.slots[bear.slot as usize].status & status::ATTACKING, 0);
    w.g.slots[bear.slot as usize].status |= status::PHASED_OUT;
    let armed = gx_alloc::check::arm();
    let o = w.apply(&p, 0);
    let _ = w.until(o, |w, _| w.rows_in_combat() == 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.rows(from, K::DamageDealt).count(), 0);
    assert_eq!(w.life(def as usize), 20);
    // Removed by the check before damage, not by the end of combat (511.3).
    let pos = |w: &W, f: &dyn Fn(&Event) -> bool| (from..w.log.n).find(|&i| f(&w.log.ev[i]));
    let removed = pos(&w, &|e| {
        e.event_kind() == Some(K::RemoveFromCombat) && e.a == bear.to_u32()
    })
    .expect("removed from combat");
    let end =
        pos(&w, &|e| e.event_kind() == Some(K::StepBegin) && e.c() == 8).unwrap_or(usize::MAX);
    assert!(
        removed < end,
        "506.4: removed at {removed}, end of combat at {end}"
    );
}

impl W {
    /// Declares `a` (a permanent of the active seat) an attacker of seat
    /// `target`, as the declare-attackers frame's fold does (508.1a).
    fn attack(&mut self, a: ObjRef, target: u8) {
        self.em(Event::new(K::DeclareAttacker, 1)
            .with_a(a.to_u32())
            .with_b(u32::from(target)));
    }

    /// Declares `b` a blocker of attacker `a` (509.1a).
    fn block(&mut self, b: ObjRef, a: ObjRef) {
        self.em(Event::new(K::DeclareBlocker, 1)
            .with_a(b.to_u32())
            .with_b(a.to_u32()));
    }

    /// One `CeAdd` through `act`, the way a resolving effect writes it: the
    /// record's routine `routine`, scope and source `o`, controller `ctl`.
    /// Returns the log row of the `CeAdd` and runs armed (zero allocations).
    fn effect(&mut self, o: ObjRef, routine: u16, ctl: u8) -> usize {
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
        let from = self.log.n;
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, Log, St>(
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
        (from..self.log.n)
            .find(|&i| self.log.ev[i].event_kind() == Some(K::CeAdd))
            .expect("the CeAdd was logged")
    }

    /// Combatant rows still live (removed rows are zeroed, not compacted).
    fn live_combatants(&mut self) -> usize {
        self.g
            .regions()
            .combatants
            .iter()
            .filter(|c| c.obj != 0)
            .count()
    }

    /// The batch id of the first `RemoveFromCombat` for `o` since row `from`.
    fn removed_in(&self, from: usize, o: ObjRef) -> Option<u16> {
        self.rows(from, K::RemoveFromCombat)
            .find(|e| e.a == o.to_u32())
            .map(|e| e.batch)
    }
}

/// CR 506.4, 613.1d (REVIEW-main-c078104 F26; 10 "Combat check"): an
/// attacker that stops being a creature through a continuous effect is
/// removed from combat by the check at the end of the `act` batch that
/// wrote the effect, in that same batch. The effect's own row is a `CeAdd`,
/// whose fold touches no combat byte, so only the check can remove it. An
/// effect that leaves it a creature removes nothing. No `StepBegin`, damage
/// or end of combat runs between the write and the assertion.
#[test]
fn the_act_check_removes_an_attacker_that_stops_being_a_creature() {
    let mut w = W::new(3);
    let a = w.active();
    let def = next(a);
    let bear = w.create(BEAR, a, 0);
    let other = w.create(BEAR, a, 0);
    w.attack(bear, def);
    w.attack(other, def);
    assert_eq!(w.live_combatants(), 2);
    // Still a creature: nothing to remove.
    let at = w.effect(bear, GAIN_ARTIFACT, a);
    assert_eq!(w.removed_in(at, bear), None);
    assert_eq!(w.live_combatants(), 2);
    // No longer a creature: removed in the CeAdd's own batch.
    let at = w.effect(bear, LOSE_CREATURE, a);
    let ce = w.log.ev[at].batch;
    assert_eq!(w.removed_in(at, bear), Some(ce), "same batch as the CeAdd");
    assert_eq!(w.removed_in(at, other), None);
    assert_eq!(w.live_combatants(), 1);
    assert_eq!(w.g.slots[bear.slot as usize].status & status::ATTACKING, 0);
    assert_ne!(w.g.slots[other.slot as usize].status & status::ATTACKING, 0);
}

/// CR 506.4, 509.1a, 613.1b (REVIEW-main-c078104 F26; 10 "Combat check"): a
/// blocker whose controller changes to another *defending* seat leaves
/// combat. The first check (a controller that is not defending at all) does
/// not catch it, since the new controller is attacked too; only the check
/// against the seat the blocker defends does. Four seats: the active seat
/// attacks two opponents, one blocks for itself, then the other takes
/// control of that blocker by a layer-2 effect (no `ControlChange` row). The
/// attacker it blocked stays blocked (509.1h).
#[test]
fn the_act_check_removes_a_blocker_taken_by_another_defender() {
    let mut w = W::new(5);
    let a = w.active();
    let (x, y) = {
        let mut o = (0..4u8).filter(|&s| s != a);
        (o.next().unwrap(), o.next().unwrap())
    };
    let atk_x = w.create(BEAR, a, 0);
    let atk_y = w.create(BEAR, a, 0);
    let wall = w.create(BEAR, x, 0);
    w.attack(atk_x, x);
    w.attack(atk_y, y);
    w.block(wall, atk_x);
    assert_eq!(w.live_combatants(), 3);
    // A change that leaves the controller alone changes nothing.
    let at = w.effect(wall, GAIN_ARTIFACT, x);
    assert_eq!(w.removed_in(at, wall), None);
    // Seat y takes the blocker: y defends too, but not the attacker it blocks.
    let at = w.effect(wall, STEAL, y);
    let ce = w.log.ev[at].batch;
    assert_eq!(w.removed_in(at, wall), Some(ce), "same batch as the CeAdd");
    assert_eq!(w.live_combatants(), 2);
    assert_eq!(w.g.slots[wall.slot as usize].status & status::BLOCKING, 0);
    assert_ne!(w.g.slots[atk_x.slot as usize].status & status::ATTACKING, 0);
    assert_eq!(
        w.removed_in(at, atk_x),
        None,
        "its attacker stays in combat"
    );
    let row =
        w.g.regions()
            .combatants
            .iter()
            .find(|c| c.obj == atk_x.to_u32())
            .copied()
            .expect("the attacker's row");
    assert_ne!(
        row.flags & combat_flag::BLOCKED,
        0,
        "its attacker stays blocked (509.1h)"
    );
}
