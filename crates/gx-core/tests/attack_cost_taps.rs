//! Attack costs are paid from the mana left after every declared attacker
//! taps (CR 508.1d, 508.1f, 508.1g-508.1h; docs/rules/507-508-declare-attackers.md).
//!
//! A creature with no attack cost of its own is not free to declare when its
//! tap removes mana the already-declared attackers' costs need, and every
//! declared mana attacker is out of the supply, however many there are.
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types as ty;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::combat::{Check, Kind, Scope};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::filter::{self as pf, Filter};
use gx_prog::spell::{Ability, GENERIC, Leg, Pips, Spell, leg, mana_bit};
use gx_state::event::{Event, mana as emana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
type Dv = n4::Derived;

/// A land that taps for one green mana.
const GROVE: u16 = 201;
/// A creature that taps for one green mana.
const TENDER: u16 = 202;
/// A plain 2/2 with no abilities.
const RAIDER: u16 = 203;
/// A second plain 2/2 with no abilities.
const SCOUT: u16 = 204;
/// An attack tax of {3} on the seat that controls it.
const TOLL_3: u16 = 205;
/// An attack tax of {1} on the seat that controls it.
const TOLL_1: u16 = 206;

/// A creature with "{T}, Tap an untapped creature you control: Add {G}".
const DRYAD: u16 = 207;

/// The tap of another creature that the [`DRYAD`] pays (CR 602.2b).
const DRYAD_COSTS: [Leg; 1] = {
    let mut f = Filter::ANY;
    let m = (ty::CREATURE as u128) << pf::sig::TYPES;
    (f.clauses[0].mask, f.clauses[0].want) = (m, m);
    (f.clauses[0].patch, f.n) = (pf::patch::NONE, 1);
    [Leg {
        kind: leg::TAP_UNTAPPED,
        n: 1,
        filter: f,
    }]
};

const MANA_ROUTINES: u16 = 900;
const GREEN: [u32; 1] = [emana::word(emana::key(0, 4, emana::GENERIC), 1)];

const fn generic_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

/// "Creatures can't attack you unless their controller pays {3} for each of
/// those creatures" (CR 508.1g-508.1h).
const CHK_TOLL_3: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: generic_pips(3),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];

/// The same tax at {1}.
const CHK_TOLL_1: [Check; 1] = [Check {
    kind: Kind::AttackCost,
    scope: Scope::AttackingYou,
    flags: 0,
    pips: generic_pips(1),
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..Check::NONE
}];

/// The program: two mana sources, two plain attackers and two attack taxes.
struct Book {
    add_mana: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut add_mana = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add_mana).unwrap();
        Self { add_mana }
    }

    /// `{T}: Add {G}` (CR 605.1a).
    fn mana_ab(&self, card: u16) -> Option<Ability<'_>> {
        if !matches!(card, GROVE | TENDER | DRYAD) {
            return None;
        }
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.add_mana,
                consts: &GREEN,
                routine: MANA_ROUTINES + card,
                ..Spell::EMPTY
            },
            costs: if card == DRYAD { &DRYAD_COSTS } else { &[] },
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            GROVE => Face {
                types: ty::LAND,
                name: u32::from(card),
                ..Face::default()
            },
            TENDER | DRYAD => Face {
                types: ty::CREATURE,
                power: 1,
                toughness: 1,
                name: u32::from(card),
                ..Face::default()
            },
            TOLL_3 | TOLL_1 => Face {
                types: ty::ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            RAIDER | SCOUT => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn features(&self) -> Features {
        Features {
            flex_mana: true,
            ..Features::NONE
        }
    }

    fn has_combat_checks(&self) -> bool {
        true
    }

    fn combat_checks(&self, card: u16, _: u8) -> &[Check] {
        match card {
            TOLL_3 => &CHK_TOLL_3,
            TOLL_1 => &CHK_TOLL_1,
            _ => &[],
        }
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0).then(|| self.mana_ab(card)).flatten()
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        r.checked_sub(MANA_ROUTINES)
            .and_then(|card| self.mana_ab(card))
    }
}

const DECK: [u16; 12] = [1; 12];

/// A four-seat game and the calls the two cases below make.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u16,
}

impl W {
    /// Seeds the store, starts the four-seat game and steps to the first
    /// priority.
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 400,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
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
        let _ = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            step::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r =
            apply::<Undo, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
                .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        r
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut Self, &Decision) -> bool,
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

    fn to(&mut self, kind: DecisionKind) -> Decision {
        let o = self.step();
        match self.until(o, |_, d| d.kind == kind) {
            Outcome::Decision(d) => d,
            o => panic!("no {kind:?}: {o:?}"),
        }
    }

    /// Puts `card` on the battlefield under `owner`, untapped and not
    /// summoning sick.
    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = gx_state::event::emit::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    /// The codes the engine lists for decision `d`.
    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<Undo, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        (0..d.count)
            .map(|i| gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap())
            .collect()
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Outcome {
        let codes = self.codes(d);
        let i = codes
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("code {want:#x} not in {codes:#x?}"));
        self.apply(d, i as u16)
    }
}

/// The ATTACK code for `o` against `target` (a seat or an object).
fn attack_code(o: ObjRef, target: u32) -> u32 {
    code(
        class::ATTACK,
        gx_core::control::combat::operand(o.slot, target),
    )
}

fn next_seat(a: u8) -> u8 {
    (a + 1) % 4
}

/// CR 508.1d, 508.1f, 508.1h: an attack tax of {3} is payable from two
/// Forests and one mana creature only while that creature is untapped.
/// Declaring a plain attacker against the taxed seat locks {3}; the mana
/// creature then has no attack cost of its own, yet declaring it (against the
/// untaxed seat) taps away the mana the locked total needs, so it is not a
/// legal attacker (CR 508.1d), and the listing must not offer it.
#[test]
fn a_zero_cost_mana_attacker_is_not_offered_while_its_tap_pays_a_declared_tax() {
    let mut w = W::new(31);
    let a = w.active();
    let taxed = next_seat(a);
    let free = (a + 2) % 4;
    let raider = w.create(RAIDER, a);
    let tender = w.create(TENDER, a);
    let scout = w.create(SCOUT, a);
    w.create(GROVE, a);
    w.create(GROVE, a);
    w.create(TOLL_3, taxed);
    assert!(raider.slot < tender.slot, "the plain attacker sits lower");

    let d = w.to(DecisionKind::DeclareAttackers);
    // Nothing is declared: the mana creature may attack the untaxed seat.
    assert!(
        w.codes(&d).contains(&attack_code(tender, u32::from(free))),
        "the mana creature attacks freely while no cost is locked"
    );
    // Lock {3} on the taxed seat: two Forests + the mana creature pay it now.
    let Outcome::Decision(d) = w.pick(&d, attack_code(raider, u32::from(taxed))) else {
        panic!("expected a further DeclareAttackers decision");
    };
    let codes = w.codes(&d);
    assert!(
        !codes.contains(&attack_code(tender, u32::from(free))),
        "declaring the mana creature taps the {{G}} the locked {{3}} needs (CR 508.1d)"
    );
    // The plain attacker still attacks the untaxed seat for nothing extra, and
    // finishing here is legal: {3} is payable from the two Forests alone.
    assert!(codes.contains(&attack_code(scout, u32::from(free))));
    assert!(codes.contains(&code(class::DONE, 0)));
}

/// CR 508.1f, 508.1h: every declared non-vigilance mana attacker is out of
/// the supply, not only the first two. One Forest and four mana creatures pay
/// a {1}-per-attacker tax: after two of them attack the taxed seat, a third
/// one costs {3} and only the Forest and the fourth creature (2 mana) remain,
/// so the third is not offered there. It is still offered against the untaxed
/// seat, where {2} pays the locked total.
#[test]
fn every_declared_mana_attacker_is_out_of_the_supply() {
    let mut w = W::new(32);
    let a = w.active();
    let taxed = next_seat(a);
    let free = (a + 2) % 4;
    let t1 = w.create(TENDER, a);
    let t2 = w.create(TENDER, a);
    let t3 = w.create(TENDER, a);
    let t4 = w.create(TENDER, a);
    w.create(GROVE, a);
    w.create(TOLL_1, taxed);

    let d = w.to(DecisionKind::DeclareAttackers);
    let Outcome::Decision(d) = w.pick(&d, attack_code(t1, u32::from(taxed))) else {
        panic!("expected a further DeclareAttackers decision");
    };
    let Outcome::Decision(d) = w.pick(&d, attack_code(t2, u32::from(taxed))) else {
        panic!("expected a further DeclareAttackers decision");
    };
    // {2} is locked and two mana creatures are declared: only the Forest and
    // the fourth creature are left (2 mana), so this one's {1} is unpayable.
    assert!(
        !w.codes(&d).contains(&attack_code(t3, u32::from(taxed))),
        "a third declared mana attacker must be skipped from the supply"
    );
    // Without a cost the same creature is legal: {2} pays from the same 2 mana.
    assert!(
        w.codes(&d).contains(&attack_code(t3, u32::from(free))),
        "the untaxed seat still costs nothing extra"
    );
    let _ = t4;
}

/// CR 508.1b, 508.1d, 508.1h: with 40 attackers and three seats to attack, more attacks than a
/// listing asks about at one time, each is listed once and in order: all of them while one Forest
/// pays the {1} of one attacker, and none more at the taxed seat once one is chosen there.
#[test]
fn a_listing_of_more_attacks_than_are_asked_about_at_one_time_is_whole() {
    let mut w = W::new(33);
    let a = w.active();
    let taxed = next_seat(a);
    let men: Vec<ObjRef> = (0..40).map(|_| w.create(RAIDER, a)).collect();
    w.create(GROVE, a);
    w.create(TOLL_1, taxed);
    let all = |men: &[ObjRef], at: &dyn Fn(u8) -> bool| -> Vec<u32> {
        let seats = || (0..4).filter(|&s| s != a && at(s));
        let of = |&o: &ObjRef| seats().map(move |s| attack_code(o, u32::from(s)));
        let done = code(class::DONE, 0);
        men.iter().flat_map(of).chain([done]).collect()
    };

    let d = w.to(DecisionKind::DeclareAttackers);
    assert_eq!(w.codes(&d), all(&men, &|_| true));
    let Outcome::Decision(d) = w.pick(&d, attack_code(men[0], u32::from(taxed))) else {
        panic!("expected a further DeclareAttackers decision");
    };
    assert_eq!(w.codes(&d), all(&men[1..], &|s| s != taxed));
}

/// CR 508.1d, 508.1f, 508.1h: a mana ability whose cost taps another untapped
/// creature is no supply for an attack cost once every creature it could tap
/// is a declared attacker, for declaring taps them (CR 508.1f) before the
/// cost is paid (CR 508.1h). One Forest and a creature of that kind pay a {1}
/// tax per attacker; with one attacker declared at the taxed seat, a second
/// plain attacker would lock {2}, which the Forest alone cannot pay (the
/// creature has nothing left to tap), so the second must not be offered there,
/// or the declaration would roll back to the same list at the mana window
/// (the soak loop, #5263).
#[test]
fn a_tap_creature_mana_ability_is_no_supply_once_its_creatures_attack() {
    let mut w = W::new(33);
    let a = w.active();
    let taxed = next_seat(a);
    let free = (a + 2) % 4;
    let first = w.create(DRYAD, a);
    let second = w.create(RAIDER, a);
    w.create(DRYAD, a);
    w.create(GROVE, a);
    w.create(TOLL_1, taxed);
    assert!(first.slot < second.slot, "the first attacker sits lower");

    let d = w.to(DecisionKind::DeclareAttackers);
    let Outcome::Decision(d) = w.pick(&d, attack_code(first, u32::from(taxed))) else {
        panic!("expected a further DeclareAttackers decision");
    };
    let codes = w.codes(&d);
    assert!(
        !codes.contains(&attack_code(second, u32::from(taxed))),
        "the Forest pays {{1}} and the other creature has no creature left to tap for {{2}}"
    );
    // Against the untaxed seat it costs nothing extra: the locked {1} stays payable.
    assert!(codes.contains(&attack_code(second, u32::from(free))));
}
