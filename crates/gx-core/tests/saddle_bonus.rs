//! A creature that "crews Vehicles as though its power were 2 greater" has that
//! bonus for crew only (CR 702.122a), not for saddle (CR 702.171a): the same 1/1
//! reaches a crew 3 leg and falls short of a saddle 3 leg. Saddling is a
//! designation (bit 45) that lasts until cleanup ends "until end of turn" effects
//! and is gone when the permanent leaves the battlefield (CR 702.171b, 514.2,
//! 400.7). Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, activate, apply, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Filter, atom, cmp, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::player_rule::{PlayerRule, kind as rule_kind, taps_as, whom};
use gx_prog::spell::{Ability, Cond, Leg, Spell, Timing, cond, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::Buffer as _;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// A 0/4 Vehicle with crew 3 (power 0, so it adds nothing to the other leg).
const CREWED: u16 = 1;
/// A 0/4 Mount with saddle 3.
const SADDLED: u16 = 2;
/// A 1/1 whose own rule makes it crew as though its power were 2 greater.
const PILOT: u16 = 3;
/// A plain 1/1.
const PLAIN: u16 = 4;
const FILLER: u16 = 5;
/// A 1/1 that saddles as though its power were 2 greater.
const RIDER: u16 = 6;
/// A -1/4 that does both.
const SOUR: u16 = 7;
/// A 1/4 that crews by its toughness.
const STOUT: u16 = 8;
const R_CREW: u16 = 100;
const R_SADDLE: u16 = 101;
const fn power_leg(kind: u8) -> [Leg; 1] {
    [Leg {
        kind,
        n: 3,
        filter: Filter::ANY,
    }]
}
const CREW_LEG: [Leg; 1] = power_leg(leg::TAP_POWER);
const SADDLE_LEG: [Leg; 1] = power_leg(spell_legs::TAP_POWER_SADDLE);
const ITSELF: Filter = {
    let mut f = Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::EQ,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f
};
const fn itself(n: u8) -> PlayerRule {
    PlayerRule {
        kind: rule_kind::TAPS_AS | whom::EACH,
        n,
        filter: ITSELF,
    }
}
const PILOT_RULES: [PlayerRule; 1] = [itself(taps_as::CREW | taps_as::GREATER)];
const RIDER_RULES: [PlayerRule; 1] = [itself(taps_as::SADDLE | taps_as::GREATER)];
const SOUR_RULES: [PlayerRule; 2] = [
    itself(taps_as::CREW | taps_as::GREATER),
    itself(taps_as::SADDLE | taps_as::GREATER),
];
const STOUT_RULES: [PlayerRule; 1] = [itself(taps_as::CREW)];
/// What is crewed and saddled by those rules: an artifact here.
const HOST: Cond = {
    let mut f = Filter::ANY;
    f.clauses[0].mask = (ARTIFACT as u128) << sig::TYPES;
    f.clauses[0].want = f.clauses[0].mask;
    f.n = 1;
    Cond {
        kind: cond::SOURCE,
        filter: f,
        ..Cond::NONE
    }
};

struct Book {
    ops: [Op; 3],
    saddle_ops: [Op; 3],
}

impl Book {
    fn ability(&self, routine: u16) -> Option<Ability<'_>> {
        let costs: &[Leg] = match routine {
            R_CREW => &CREW_LEG,
            R_SADDLE => &SADDLE_LEG,
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: if routine == R_SADDLE {
                    &self.saddle_ops
                } else {
                    &self.ops
                },
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power) = match card {
            CREWED | SADDLED => (ARTIFACT | CREATURE, 0),
            PILOT | PLAIN | RIDER | STOUT => (CREATURE, 1),
            SOUR => (CREATURE, -1),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness: 4,
            ..Face::default()
        }
    }
    fn player_rules(&self, card: u16, _: u8) -> &[PlayerRule] {
        match card {
            PILOT => &PILOT_RULES,
            RIDER => &RIDER_RULES,
            SOUR => &SOUR_RULES,
            STOUT => &STOUT_RULES,
            _ => &[],
        }
    }
    fn repl_cond(&self, _: u16, _: u8, k: u16) -> Option<(&Cond, u16)> {
        (k == 0).then_some((&HOST, 0))
    }
    fn rare(&self) -> u32 {
        gx_prog::rare::CAST_BAN | gx_prog::rare::PRINTED_BAN
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (CREWED, 0) => self.ability(R_CREW),
            (SADDLED, 0) => self.ability(R_SADDLE),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.ability(routine)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut ops).unwrap();
        let mut saddle_ops = [Op::ZERO; 3];
        let obj_saddled = gx_core::control::combat::require::OBJ_SADDLED;
        assemble(
            &format!("DESIGNATE ctx.self, #{obj_saddled}, #0\nRET"),
            &mut saddle_ops,
        )
        .unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book { ops, saddle_ops },
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&[FILLER; 20]; 2];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        w
    }

    fn put(&mut self, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    /// Whether the ability `i` of `o` is activatable now, for seat 0.
    fn offered(&mut self, o: ObjRef, i: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        activate::activatable(&mut cx, 0, o.slot, i, false)
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn code_of(&mut self, dec: &Decision, idx: u16) -> u32 {
        let (posing, kind) = (dec.frame, dec.kind);
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, kind, u32::from(idx)).unwrap()
        })
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = (0..dec.count)
            .find(|&i| self.code_of(dec, i) == want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_to(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached seat {seat} step {want_step}");
    }

    fn saddled(&self, o: ObjRef) -> bool {
        gx_state::facts::get(self.g.facts[usize::from(o.slot)], gx_state::facts::SADDLED) != 0
    }

    fn start(&mut self) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out =
            step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env);
        assert!(matches!(out, Ok(Outcome::Decision(_))));
    }
}

/// CR 702.122a, 702.171a: the 1/1 with the bonus counts 3 for crew 3 and 1 for
/// saddle 3; a plain 1/1 counts 1 for both.
#[test]
fn the_crew_bonus_is_not_counted_for_saddle() {
    let mut w = World::new();
    let crewed = w.put(CREWED);
    let saddled = w.put(SADDLED);
    w.start();

    let guard = gx_alloc::check::arm();
    let plain = w.put(PLAIN);
    assert!(!w.offered(crewed, 0), "a plain 1/1 is short of crew 3");
    assert!(!w.offered(saddled, 0), "a plain 1/1 is short of saddle 3");
    let _ = plain;

    let _pilot = w.put(PILOT);
    assert!(w.offered(crewed, 0), "1 + 2 reaches crew 3 beside the 1/1");
    assert!(
        !w.offered(saddled, 0),
        "the bonus is crew's alone: 1 + 1 is short of saddle 3"
    );
    let _more = w.put(PLAIN);
    assert!(w.offered(saddled, 0), "three 1/1s reach saddle 3");
    drop(guard);
}

/// CR 702.122a, 702.171a, 609.4, 107.1b, 613.4c: each bonus counts for its own cost, for a power below 0
/// and a rule may say that the toughness counts; a cost of total power that is neither's, which teamwork's is
/// too, takes neither, and so does the cost of what is no Vehicle or no Mount.
#[test]
fn each_bonus_counts_for_its_own_cost_alone() {
    use gx_core::control::player_rules::tapped_power;
    let mut w = World::new();
    w.start();
    let legs = [
        leg::TAP_POWER,
        spell_legs::TAP_POWER_SADDLE,
        spell_legs::TAP_POWER_PLAIN,
    ];
    let host = usize::from(w.put(CREWED).slot);
    let other = usize::from(w.put(PLAIN).slot);
    for (card, want) in [
        (PLAIN, [1, 1, 1]),
        (PILOT, [3, 1, 1]),
        (RIDER, [1, 3, 1]),
        (SOUR, [1, 1, -1]),
        (STOUT, [4, 1, 1]),
    ] {
        let o = w.put(card);
        let got = w.with(|cx| {
            cx.pull(gx_view::derive::ViewId::Chars).unwrap();
            let v = cx.d.view();
            let si = usize::from(o.slot);
            [host, other]
                .map(|h| legs.map(|l| tapped_power(cx.env.derive.prog, cx.g, &v, (si, h, l))))
        });
        assert_eq!(got, [want, [want[2]; 3]], "card {card}");
    }
}

/// CR 702.171a, 702.171b, 514.2: paying the saddle leg and resolving the
/// ability designates the Mount saddled (bit 45); it is still saddled in the
/// end step and no longer once the next turn is under way, because the cleanup
/// step ended "until end of turn" effects.
#[test]
fn saddle_designates_until_cleanup() {
    use gx_core::control::step::id;
    let mut w = World::new();
    let mount = w.put(SADDLED);
    let picks = [w.put(PLAIN), w.put(PLAIN), w.put(PLAIN)];
    // A spare creature, so the picks end with DONE rather than by exhaustion.
    let _spare = w.put(PLAIN);
    let d = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(d) => d,
            o => panic!("{o:?}"),
        }
    };
    let mut dec = w.pass_to(d, 0, id::MAIN1);
    assert!(!w.saddled(mount));
    dec = w.apply_code(
        &dec,
        code(class::ACTIVATE, activate::operand(mount.slot, 0)),
    );
    for o in picks {
        dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(o.slot) + 16));
    }
    dec = w.apply_code(&dec, code(class::DONE, 0));
    // Both players pass: the ability resolves.
    dec = w.apply_code(&dec, code(class::PASS, 0));
    dec = w.apply_code(&dec, code(class::PASS, 0));
    assert!(w.saddled(mount), "the resolved saddle ability designates");
    dec = w.pass_to(dec, 0, id::END);
    assert!(w.saddled(mount), "still saddled through the end step");
    let turn = w.g.turn_plan.turn_no;
    dec = w.pass_to(dec, 1, id::MAIN1);
    assert!(w.g.turn_plan.turn_no > turn);
    assert!(!w.saddled(mount), "cleanup ended the saddled designation");
    let _ = dec;
}

/// CR 702.171b, 400.7: a Mount that leaves the battlefield and returns is a new
/// object that is not saddled.
#[test]
fn a_blinked_mount_is_not_saddled() {
    let mut w = World::new();
    let mount = w.put(SADDLED);
    w.start();
    let des = Event::new(K::Designate, 0)
        .with_a(mount.to_u32())
        .with_c(u32::from(gx_state::facts::id::SADDLED));
    gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &des, &[]).unwrap();
    assert!(w.saddled(mount));
    let out = Event::new(K::ZoneMove, 0)
        .with_a(mount.to_u32())
        .with_c(pack_dest(zone::exile(4), Pos::Top))
        .with_cause(Cause::Effect as u8);
    gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &out, &[]).unwrap();
    let back = w.g.obj(mount.slot).unwrap();
    let ret = Event::new(K::ZoneMove, 0)
        .with_a(back.to_u32())
        .with_c(pack_dest(zone::battlefield(4), Pos::Top))
        .with_cause(Cause::Effect as u8);
    let again =
        gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &ret, &[]).unwrap();
    assert!(!w.saddled(again), "a zone move clears the designation");
}
