//! Loyalty abilities and per-turn activation limits through `step` and `apply`
//! (CR 209.2, 306.5d, 602.5b, 605.1a, 606.2, 606.3, 606.4, 606.6, 704.5i, 734.1).
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, INSTANT, PLANESWALKER};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// Card 1: planeswalker with +2 (gain 1 life), 0 (gain 2 life), -3 (gain 5 life).
const WALKER: u16 = 1;
/// Card 2: planeswalker with a +1 loyalty ability that adds {G} (CR 605.1a, 606.2).
const MANA_WALKER: u16 = 2;
/// Card 3: planeswalker with a +1 loyalty ability whose `effect.timing` is Instant
/// (verifies `gx-core` enforces CR 606.3 timing even without `Timing::Sorcery`).
const TIMED_WALKER: u16 = 3;
/// Card 4: artifact with two independent `ONCE_PER_TURN` instant abilities (CR 602.5b).
const RELIC: u16 = 4;
/// Card 5: planeswalker with a +2 loyalty ability that also requires paying 5 life
/// (verifies CR 734.1 rollback restores counters and loyalty activation mark).
const ROLLBACK_WALKER: u16 = 5;
/// Card 6: instant spell (for testing non-empty stack).
const FLASH_CARD: u16 = 6;
/// Card 7: vanilla filler card for libraries.
const FILLER: u16 = 7;
/// Card 8: artifact with one `ONCE_EVER` instant ability (CR 602.5b, 400.7).
const VOW: u16 = 8;

const R_PLUS2: u16 = 100;
const R_ZERO: u16 = 101;
const R_MINUS3: u16 = 102;
const R_MANA_PLUS1: u16 = 103;
const R_INSTANT_LOY: u16 = 104;
const R_ONCE_A: u16 = 105;
const R_ONCE_B: u16 = 106;
const R_ROLLBACK: u16 = 107;
const R_INSTANT_SPELL: u16 = 108;
const R_ONCE_EVER: u16 = 109;

const GREEN: u32 = mana::word(mana::key(0, 4, mana::GENERIC), 1);
const GREEN_CONSTS: [u32; 1] = [GREEN];
const DECK: [u16; 20] = [FILLER; 20];

const LEG_PLUS2: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_ADD,
    n: 2,
    filter: Filter::ANY,
}];
const LEG_ZERO: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_ADD,
    n: 0,
    filter: Filter::ANY,
}];
const LEG_MINUS3: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_REMOVE,
    n: 3,
    filter: Filter::ANY,
}];
const LEG_PLUS1: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_ADD,
    n: 1,
    filter: Filter::ANY,
}];
const LEG_ONCE: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 1,
    filter: Filter::ANY,
}];
const LEG_EVER: [Leg; 1] = [Leg {
    kind: spell_legs::ONCE_EVER,
    n: 1,
    filter: Filter::ANY,
}];
const LEG_LOY_AND_LIFE: [Leg; 2] = [
    Leg {
        kind: leg::LOYALTY_ADD,
        n: 2,
        filter: Filter::ANY,
    },
    Leg {
        kind: leg::LIFE,
        n: 5,
        filter: Filter::ANY,
    },
];

struct Book {
    gain1: [Op; 3],
    gain2: [Op; 3],
    gain5: [Op; 3],
    add_g: [Op; 3],
    nop: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let mut gain2 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut gain2).unwrap();
        let mut gain5 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #5\nRET", &mut gain5).unwrap();
        let mut add_g = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_g).unwrap();
        let mut nop = [Op::ZERO; 2];
        assemble("RET", &mut nop).unwrap();
        Self {
            gain1,
            gain2,
            gain5,
            add_g,
            nop,
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let mk = |ops, consts, timing, mana, costs| Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana,
            effect: Spell {
                ops,
                consts,
                timing,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        };
        match routine {
            R_PLUS2 => Some(mk(&self.gain1, &[], Timing::Sorcery, false, &LEG_PLUS2)),
            R_ZERO => Some(mk(&self.gain2, &[], Timing::Sorcery, false, &LEG_ZERO)),
            R_MINUS3 => Some(mk(&self.gain5, &[], Timing::Sorcery, false, &LEG_MINUS3)),
            R_MANA_PLUS1 => Some(mk(
                &self.add_g,
                &GREEN_CONSTS,
                Timing::Sorcery,
                mana_bit(false, true, true, false),
                &LEG_PLUS1,
            )),
            R_INSTANT_LOY => Some(mk(&self.gain1, &[], Timing::Instant, false, &LEG_PLUS1)),
            R_ONCE_A => Some(mk(&self.gain1, &[], Timing::Instant, false, &LEG_ONCE)),
            R_ONCE_EVER => Some(mk(&self.gain1, &[], Timing::Instant, false, &LEG_EVER)),
            R_ONCE_B => Some(mk(&self.gain2, &[], Timing::Instant, false, &LEG_ONCE)),
            R_ROLLBACK => Some(mk(
                &self.gain1,
                &[],
                Timing::Sorcery,
                false,
                &LEG_LOY_AND_LIFE,
            )),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            WALKER | MANA_WALKER | TIMED_WALKER | ROLLBACK_WALKER => PLANESWALKER,
            RELIC | VOW => ARTIFACT,
            FLASH_CARD => INSTANT,
            _ => 0,
        };
        Face {
            types,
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
        (card == FLASH_CARD).then_some(Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.nop,
            consts: &[],
            regs: 1,
            routine: R_INSTANT_SPELL,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, id: u16) -> Option<Spell<'_>> {
        (id == R_INSTANT_SPELL).then(|| self.spell(FLASH_CARD, 0).unwrap())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = match (card, i) {
            (WALKER, 0) => R_PLUS2,
            (WALKER, 1) => R_ZERO,
            (WALKER, 2) => R_MINUS3,
            (MANA_WALKER, 0) => R_MANA_PLUS1,
            (TIMED_WALKER, 0) => R_INSTANT_LOY,
            (RELIC, 0) => R_ONCE_A,
            (RELIC, 1) => R_ONCE_B,
            (VOW, 0) => R_ONCE_EVER,
            (ROLLBACK_WALKER, 0) => R_ROLLBACK,
            _ => return None,
        };
        self.by_routine(r)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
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
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn put(&mut self, seat: u8, z: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(z, Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn loyalty_put(&mut self, o: ObjRef, n: u16) {
        let ev = Event::new(K::AddCounters, 0)
            .with_a(o.to_u32())
            .with_c(u32::from(counter::LOYALTY) | (u32::from(n) << 8));
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap();
    }

    fn loyalty_of(&self, o: ObjRef) -> u32 {
        counters_in(
            &self.g.counter_spill,
            &self.g.slots[o.slot as usize],
            counter::LOYALTY,
        )
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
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
        let posing = dec.frame;
        let kind = dec.kind;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, kind, u32::from(idx)).unwrap()
        })
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        (0..dec.count).find(|&i| self.code_of(dec, i) == want)
    }

    fn has_code(&mut self, dec: &Decision, want: u32) -> bool {
        self.find_code(dec, want).is_some()
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = self
            .find_code(dec, want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_both(&mut self, dec: Decision) -> Decision {
        let d1 = self.apply_code(&dec, code(class::PASS, 0));
        self.apply_code(&d1, code(class::PASS, 0))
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

    fn pass_next_turn(&mut self, mut dec: Decision, seat: u8, want_step: u8) -> Decision {
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == seat
                && self.g.turn_plan.active == seat
                && self.g.turn_plan.cursor == want_step
                && self.g.turn_plan.turn_no > t0
            {
                return dec;
            }
            dec = self.apply_idx(&dec, 0);
        }
        panic!("never reached next turn seat {seat} step {want_step}");
    }

    fn act_code(o: ObjRef, idx: u8) -> u32 {
        code(class::ACTIVATE, activate::operand(o.slot, idx))
    }

    fn used_links(&self) -> usize {
        (0..self.g.links.len())
            .filter(|&i| !zone::bit(&self.g.links_free, i))
            .count()
    }
}

/// CR 606.2, 606.4, 606.6, 209.2, 704.5i, 113.7a: +2, 0 and -3 loyalty abilities
/// adjust counters on activation; -3 is not offered below 3 counters; -3 from 3
/// sends the planeswalker to the graveyard via SBA while its ability still resolves.
#[test]
fn positive_zero_and_negative_loyalty_costs_and_payability() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let pw = w.put(0, bf, WALKER);
    w.loyalty_put(pw, 2);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    // Armed: zero allocations during legal listing, activation, SBA and resolution.
    let guard = gx_alloc::check::arm();
    assert!(w.has_code(&dec, World::act_code(pw, 0)), "+2 offered");
    assert!(w.has_code(&dec, World::act_code(pw, 1)), "0 offered");
    assert!(
        !w.has_code(&dec, World::act_code(pw, 2)),
        "-3 needs 3 loyalty (606.6)"
    );

    // Activate +2: loyalty rises from 2 to 4 at activation before resolution.
    dec = w.apply_code(&dec, World::act_code(pw, 0));
    assert_eq!(w.loyalty_of(pw), 4, "+2 paid at activation (606.4)");
    dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 21);

    // Next turn of seat 0: activate 0 (counters stay 4, still marks used).
    dec = w.pass_next_turn(dec, 0, gx_core::control::step::id::MAIN1);
    dec = w.apply_code(&dec, World::act_code(pw, 1));
    assert_eq!(w.loyalty_of(pw), 4, "0 leaves loyalty unchanged (606.4)");
    dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 23);

    // Next turn of seat 0: lower loyalty to 3 and activate -3 -> SBA kills it,
    // ability still resolves for +5 life (704.5i, 113.7a).
    dec = w.pass_next_turn(dec, 0, gx_core::control::step::id::MAIN1);
    let rm = Event::new(K::RemoveCounters, 0)
        .with_a(pw.to_u32())
        .with_c(u32::from(counter::LOYALTY) | (1 << 8));
    gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &rm, &[]).unwrap();
    assert_eq!(w.loyalty_of(pw), 3);

    dec = w.apply_code(&dec, World::act_code(pw, 2));
    assert_eq!(w.g.slots[pw.slot as usize].zone, zone::graveyard(0));
    let _dec = w.pass_both(dec);
    assert_eq!(w.g.seats[0].life, 28, "ability resolved without source");
    drop(guard);
}

/// CR 606.3, 306.5d, 400.7: once per turn per permanent across all loyalty
/// abilities, cleared on TurnBegin, and reset if the permanent leaves and returns.
#[test]
fn loyalty_once_per_turn_resets_next_turn_and_on_zone_change() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let pw = w.put(0, bf, WALKER);
    w.loyalty_put(pw, 3);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    dec = w.apply_code(&dec, World::act_code(pw, 0));
    dec = w.pass_both(dec);

    // Same turn main1: neither +2 nor 0 nor -3 is offered.
    assert!(!w.has_code(&dec, World::act_code(pw, 0)));
    assert!(!w.has_code(&dec, World::act_code(pw, 1)));
    assert!(!w.has_code(&dec, World::act_code(pw, 2)));
    assert_eq!(w.used_links(), 1, "one loyalty mark recorded");

    // Same turn main2: still barred.
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN2);
    assert!(!w.has_code(&dec, World::act_code(pw, 0)));

    // Next turn (seat 1's TurnBegin) clears stale turn marks.
    dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert_eq!(
        w.used_links(),
        0,
        "TurnBegin cleared prior-turn loyalty mark"
    );

    // Back to seat 0's main1: offered again!
    dec = w.pass_next_turn(dec, 0, gx_core::control::step::id::MAIN1);
    assert!(w.has_code(&dec, World::act_code(pw, 0)));
    dec = w.apply_code(&dec, World::act_code(pw, 0));
    dec = w.pass_both(dec);
    assert!(!w.has_code(&dec, World::act_code(pw, 0)));

    // CR 400.7: blink the planeswalker (exile then battlefield) -> new incarnation
    // can activate a loyalty ability again this same turn.
    let to_exile = Event::zone_move(
        0,
        pw.to_u32(),
        pack_dest(zone::exile(4), Pos::Top),
        Cause::Exile,
    );
    let ex =
        gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &to_exile, &[]).unwrap();
    let to_bf = Event::zone_move(0, ex.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let returned =
        gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &to_bf, &[]).unwrap();
    w.loyalty_put(returned, 3);
    assert!(
        w.with(|cx| activate::activatable(cx, 0, returned.slot, 0, false)),
        "new object after blink may activate loyalty ability (400.7, 606.3)"
    );
    drop(guard);
}

/// CR 606.3, 605.1a, 606.2: loyalty timing holds even if `effect.timing` is
/// Instant; a loyalty ability that adds mana is not a mana ability and uses stack.
#[test]
fn loyalty_timing_enforced_by_core_and_never_mana_ability() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let pw = w.put(0, bf, TIMED_WALKER);
    let mpw = w.put(0, bf, MANA_WALKER);
    let spell = w.put(0, zone::hand(0), FLASH_CARD);
    w.loyalty_put(pw, 3);
    w.loyalty_put(mpw, 3);

    // Upkeep: neither loyalty ability is offered (even TIMED_WALKER).
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::UPKEEP);
    let guard = gx_alloc::check::arm();
    assert!(
        !w.has_code(&dec, World::act_code(pw, 0)),
        "606.3 bars upkeep"
    );
    assert!(
        !w.has_code(&dec, World::act_code(mpw, 0)),
        "606.3 bars upkeep"
    );

    // Main1 with empty stack: both offered as ACTIVATE (never MANA).
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);
    assert!(w.has_code(&dec, World::act_code(pw, 0)));
    assert!(w.has_code(&dec, World::act_code(mpw, 0)));
    assert!(
        !w.has_code(&dec, code(class::MANA, activate::operand(mpw.slot, 0))),
        "605.1a, 606.2: loyalty ability adding mana is not a mana ability"
    );

    // Cast instant onto stack: loyalty abilities not offered while stack non-empty.
    dec = w.apply_code(
        &dec,
        code(
            class::CAST,
            gx_core::control::cast::operand(spell.slot, 0, 0),
        ),
    );
    assert!(
        !w.has_code(&dec, World::act_code(pw, 0)),
        "606.3 bars non-empty stack"
    );
    dec = w.pass_both(dec);

    // Activate MANA_WALKER +1: uses the stack, pool still empty until resolution.
    let _dec = w.apply_code(&dec, World::act_code(mpw, 0));
    let stack = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4));
    assert_eq!(stack.len(), 1, "loyalty mana ability uses the stack");
    drop(guard);
}

/// CR 602.5b: per-permanent once-each-turn limits persist across controller
/// changes on the same turn, while distinct abilities on one permanent track separately.
#[test]
fn once_per_turn_persists_across_control_change_and_tracks_per_ability() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let relic = w.put(0, bf, RELIC);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    // Activate ability 0; ability 1 remains available, ability 0 is locked.
    dec = w.apply_code(&dec, World::act_code(relic, 0));
    dec = w.pass_both(dec);
    assert!(
        !w.has_code(&dec, World::act_code(relic, 0)),
        "ability 0 spent"
    );
    assert!(
        w.has_code(&dec, World::act_code(relic, 1)),
        "ability 1 still open"
    );

    // Seat 1 gains control of relic on the same turn (clear ctl_base so layer 2
    // seeds directly from the new controller without a separate CE record).
    let steal = Event::new(K::ControlChange, 0)
        .with_a(relic.to_u32())
        .with_seat(1);
    gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &steal, &[]).unwrap();
    w.g.slots[relic.slot as usize].ctl_base = 0;

    // Pass priority to seat 1 on seat 0's turn: ability 0 still locked (602.5b),
    // ability 1 is offered to seat 1.
    dec = w.apply_code(&dec, code(class::PASS, 0));
    assert!(
        !w.has_code(&dec, World::act_code(relic, 0)),
        "602.5b: restriction persists across controller change"
    );
    assert!(w.has_code(&dec, World::act_code(relic, 1)));

    // On seat 1's turn, ability 0 resets and is offered again.
    dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert!(w.has_code(&dec, World::act_code(relic, 0)));
    drop(guard);
}

/// CR 734.1: rolling back a loyalty activation mid-cost-stage restores both the
/// loyalty counters and the per-turn loyalty mark.
#[test]
fn loyalty_activation_rollback_restores_counters_and_mark() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let pw = w.put(0, bf, ROLLBACK_WALKER);
    w.loyalty_put(pw, 3);
    let dec = w.step();
    let _dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    // Begin activation while seat 0 has 20 life (payable), then drop seat 0's
    // life below 5 right before the second leg (`LIFE: 5`) is paid, forcing
    // `costs::run` to return `Paid::Fail` and `abandon` to roll back.
    w.with(|cx| {
        activate::begin(cx, 0, pw.slot, 0).unwrap();
        // Run PROPOSE -> TOTAL -> PAY -> COSTS leg 0 (LOYALTY_ADD +2).
        for _ in 0..4 {
            let f = cx.top().unwrap();
            activate::run(cx, f).unwrap();
        }
    });
    assert_eq!(w.loyalty_of(pw), 5, "leg 0 added 2 loyalty before rollback");
    assert_eq!(w.used_links(), 1, "leg 0 set loyalty mark before rollback");

    // Drop life below 5 via LoseLife so leg 1 fails and rolls back the whole activation.
    let lose = Event::lose_life(0, 0, 18, 0);
    gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &lose, &[]).unwrap();
    w.with(|cx| {
        let f = cx.top().unwrap();
        activate::run(cx, f).unwrap();
    });
    assert_eq!(w.loyalty_of(pw), 3, "rollback restored loyalty counters");
    assert_eq!(w.used_links(), 0, "rollback cleared loyalty mark");
    assert!(
        w.with(|cx| activate::activatable(cx, 0, pw.slot, 0, false)),
        "after rollback, planeswalker may still activate a loyalty ability this turn"
    );
    drop(guard);
}

/// CR 602.5b, 400.7: an "activate only once" ability is not offered again on
/// the same turn or on a later one, but a new object (the same card after a
/// blink) is offered it, and the old object's mark is freed at the next turn.
#[test]
fn once_ever_holds_for_the_object_and_not_for_a_new_one() {
    let mut w = World::new();
    let bf = zone::battlefield(4);
    let vow = w.put(0, bf, VOW);
    let mut dec = w.step();
    dec = w.pass_to(dec, 0, gx_core::control::step::id::MAIN1);

    let guard = gx_alloc::check::arm();
    assert!(w.has_code(&dec, World::act_code(vow, 0)));
    dec = w.apply_code(&dec, World::act_code(vow, 0));
    dec = w.pass_both(dec);
    assert!(!w.has_code(&dec, World::act_code(vow, 0)), "same turn");
    assert_eq!(w.used_links(), 1, "one object-lifetime mark");

    // A later turn does not free it (the once-each-turn mark would be gone).
    dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    dec = w.pass_next_turn(dec, 0, gx_core::control::step::id::MAIN1);
    assert!(!w.has_code(&dec, World::act_code(vow, 0)), "later turn");
    assert_eq!(w.used_links(), 1, "the mark outlives the turn");

    // CR 400.7: a blink makes a new object, which may activate it again.
    let to_exile = Event::zone_move(
        0,
        vow.to_u32(),
        pack_dest(zone::exile(4), Pos::Top),
        Cause::Exile,
    );
    let ex =
        gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &to_exile, &[]).unwrap();
    let to_bf = Event::zone_move(0, ex.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let back =
        gx_state::event::emit::<J, _, _>(&mut *w.g, &mut *w.d, &mut NoLog, &to_bf, &[]).unwrap();
    assert!(
        w.with(|cx| activate::activatable(cx, 0, back.slot, 0, false)),
        "a new object is offered the ability (400.7)"
    );

    // The old object's row is freed by the next turn's sweep.
    dec = w.pass_next_turn(dec, 1, gx_core::control::step::id::MAIN1);
    assert_eq!(w.used_links(), 0, "the departed object's mark is swept");
    let _ = dec;
    drop(guard);
}
