//! A mana ability whose cost is mana is paid by a source's unit that may be
//! spent on it, and what the listing offers is then paid to the end, by hand in
//! the mana window and by automatic payment (CR 106.6, 601.2g, 605.1a, 605.3a).
//! Board A: a land of `{C}` or restricted `{U}`, and `{1}, {T}: add {G}{U}`,
//! pay `{1}{U}`. Board B: the same land and a once-each-turn `{1}`: any
//! colour, pay `{W}`. Board C: a creature of `{T}: add {C}{U}` for abilities
//! only and `{1}, {T}: add {U}{R}` pay an ability of `{R}`; mana for spells
//! only does not. Board D (#6402): a permanent of `{T}: add {C}{C}` for artifact
//! spells or abilities of artifacts and an artifact of `{2}, {T}`, sacrifice
//! it: add `{U}{R}`, pay `{U}{R}`. Board E: the same artifact and a permanent of
//! `{T}: add {U}` for artifact spells or `{T}: add {U}{U}` for abilities of
//! artifacts, pay `{U}{R}`. Board F (#6454): a permanent of three mana of any
//! one colour and `{1}, {T}: add {U}{R}` pay `{2}{U}{R}`; board G: a permanent
//! of two mana of any one colour for artifacts and an artifact of `{1}, {T}: add
//! {U}{R}` pay `{U}{R}`. Every run is armed: zero allocations.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 1;
/// `{T}: add {C}`; `{T}: add {U}`, spent only on a creature spell.
const HAVEN: u16 = 2;
/// `{1}, {T}: add {G}{U}`.
const SIGNET: u16 = 3;
/// `{1}: add one mana of any colour`, once each turn (one ability a colour).
const PRISM: u16 = 4;
/// `{T}: add {C}{U}`, spent only to activate abilities.
const ADVISOR: u16 = 5;
/// `{1}, {T}: add {U}{R}`.
const LAKE: u16 = 6;
/// `{R}`: nothing (an ability that is no mana ability).
const LIZARD: u16 = 7;
/// `{T}: add {C}{U}`, spent only to cast spells.
const SCRIBE: u16 = 8;
/// `{T}: add {C}{C}`, spent only on artifact spells or abilities of artifacts.
const WRIGHT: u16 = 9;
/// An artifact: `{2}, {T}`, sacrifice it: add `{U}{R}`.
const KILN: u16 = 10;
/// `{T}: add {U}`, spent only on artifact spells; `{T}: add {U}{U}`, spent only
/// on abilities of artifacts.
const OPERATOR: u16 = 11;
/// `{T}`: add three mana of any one colour (one ability a colour).
const LOTUS: u16 = 12;
/// `{T}`: add two mana of any one colour, spent only on artifact spells or
/// abilities of artifacts (one ability a colour).
const ENGINEER: u16 = 13;
/// An artifact: `{1}, {T}`: add `{U}{R}`.
const SIGNET_ART: u16 = 14;

const SPELL_CREATURE: u8 = 2 << 3;
const ABILITIES: u8 = 1;
const SPELLS: u8 = 1 << 3;
/// Artifact spells or abilities of artifacts (use code 3 on both sides).
const ON_ARTIFACTS: u8 = 3 << 3 | 3;
const fn unit(class: u8, ty: u8) -> u32 {
    mana::word(mana::key(class, ty, mana::GENERIC), 1)
}
const C: u32 = unit(0, 5);
const U: u32 = unit(0, 1);
const R: u32 = unit(0, 3);
const G: u32 = unit(0, 4);
const COLOURS: [[u32; 1]; 5] = [[unit(0, 0)], [U], [unit(0, 2)], [R], [G]];
const fn units(class: u8, n: u8) -> [[u32; 1]; 5] {
    let mut out = [[0; 1]; 5];
    let mut t = 0;
    while t < 5 {
        out[t as usize] = [mana::word(mana::key(class, t, mana::GENERIC), n)];
        t += 1;
    }
    out
}
const THREES: [[u32; 1]; 5] = units(0, 3);
const ART_PAIRS: [[u32; 1]; 5] = units(ON_ARTIFACTS, 2);
const KC: [u32; 1] = [C];
const KRESTRICTED_U: [u32; 1] = [unit(SPELL_CREATURE, 1)];
const KGU: [u32; 2] = [G, U];
const KUR: [u32; 2] = [U, R];
const KADVISOR: [u32; 2] = [unit(ABILITIES, 5), unit(ABILITIES, 1)];
const KSCRIBE: [u32; 2] = [unit(SPELLS, 5), unit(SPELLS, 1)];
const KWRIGHT: [u32; 2] = [unit(ON_ARTIFACTS, 5), unit(ON_ARTIFACTS, 5)];
const KOP_SPELL: [u32; 1] = [unit(3 << 3, 1)];
const KOP_PAIR: [u32; 1] = [mana::word(mana::key(3, 1, mana::GENERIC), 2)];
const ONE: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
const TWO: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 2];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: Filter::ANY,
}];
const ONCE: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 0x8001,
    filter: Filter::ANY,
}];
const DECK: [u16; 20] = [SPELL; 20];

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    two: [Op; 4],
    cost: [u8; 8],
}

impl Book {
    fn new(cost: [u8; 8]) -> Self {
        let (mut spell, mut add, mut two) = ([Op::ZERO; 2], [Op::ZERO; 3], [Op::ZERO; 4]);
        assemble("RET", &mut spell).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nADD_MANA ctx.controller, k1\nRET", &mut two)
            .unwrap();
        Self { spell, add, two, cost }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (tap, cost, ops, consts, costs): (bool, [u8; 8], &[Op], &[u32], &[Leg]) =
            match (card, i) {
                (HAVEN, 0) => (true, [0; 8], &self.add, &KC, &[]),
                (HAVEN, 1) => (true, [0; 8], &self.add, &KRESTRICTED_U, &[]),
                (SIGNET, 0) => (true, ONE, &self.two, &KGU, &[]),
                (PRISM, 0..=4) => (false, ONE, &self.add, &COLOURS[usize::from(i)], &ONCE),
                (ADVISOR, 0) => (true, [0; 8], &self.two, &KADVISOR, &[]),
                (SCRIBE, 0) => (true, [0; 8], &self.two, &KSCRIBE, &[]),
                (LAKE, 0) => (true, ONE, &self.two, &KUR, &[]),
                (LIZARD, 0) => (false, [0, 0, 0, 1, 0, 0, 0, 0], &self.spell, &[], &[]),
                (WRIGHT, 0) => (true, [0; 8], &self.two, &KWRIGHT, &[]),
                (KILN, 0) => (true, TWO, &self.two, &KUR, &SAC_SELF),
                (OPERATOR, 0) => (true, [0; 8], &self.add, &KOP_SPELL, &[]),
                (OPERATOR, 1) => (true, [0; 8], &self.add, &KOP_PAIR, &[]),
                (LOTUS, 0..=4) => (true, [0; 8], &self.add, &THREES[usize::from(i)], &[]),
                (ENGINEER, 0..=4) => (true, [0; 8], &self.add, &ART_PAIRS[usize::from(i)], &[]),
                (SIGNET_ART, 0) => (true, ONE, &self.two, &KUR, &[]),
                _ => return None,
            };
        Some(Ability {
            any_player: false,
            cost,
            tap,
            mana: mana_bit(false, card != LIZARD, false, false),
            effect: Spell {
                ops,
                consts,
                routine: 100 + 8 * card + u16::from(i),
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
        let types = match card {
            HAVEN => gx_compile::layout::types::LAND,
            SPELL => gx_compile::layout::types::CREATURE,
            KILN | SIGNET_ART => gx_compile::layout::types::ARTIFACT,
            _ => 0,
        };
        Face { types, ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL).then_some(Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: 7,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 7).then(|| self.spell(SPELL, 0)).flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [
            HAVEN, SIGNET, PRISM, ADVISOR, SCRIBE, LAKE, LIZARD, WRIGHT, KILN, OPERATOR, LOTUS,
            ENGINEER, SIGNET_ART,
        ]
        .into_iter()
            .flat_map(|c| (0..5).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
    fn features(&self) -> Features {
        Features { flex_mana: true, ..Features::NONE }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    /// A started game whose seats each control `cards`, in order from slot
    /// `300 + 4 * seat`.
    fn new(cost: [u8; 8], autopay: bool, cards: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup { decks: &decks, life: 20, format: 0 };
            game::start_with(cx, &setup, Options { autopay }).unwrap();
        });
        for s in 0..4u8 {
            for (k, &card) in cards.iter().enumerate() {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, src(s, k as u32), to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(s);
            }
        }
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let posing = d.frame;
        (0..d.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap() == want
            })
        })
    }
    fn class_at(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        let posing = d.frame;
        (0..d.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                class_of(gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()) == cls
            })
        })
    }
    /// The first priority decision that lists the cast, or the first ability
    /// of source `k` when `activate` names it, and that entry's index.
    fn offered(&mut self, activate: Option<u32>) -> Option<(Decision, u16)> {
        let mut o = self.step();
        for _ in 0..400 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                let at = match activate {
                    Some(k) => {
                        let c = code(class::ACTIVATE, operand(src(d.seat, k) as u16, 0));
                        self.index_of(&d, c)
                    }
                    None => self.class_at(&d, class::CAST),
                };
                if let Some(at) = at {
                    return Some((d, at));
                }
            }
            o = self.apply(&d, 0);
        }
        None
    }
    /// Answers the window from `o`: each `(source, ability)` of `picks` in
    /// order, then `DONE`, until it closes.
    fn by_hand(&mut self, mut o: Outcome, seat: u8, picks: &[(u32, u8)]) -> Outcome {
        let ends = picks.iter().map(|&(k, i)| mana_code(src(seat, k), i));
        for c in ends.chain([code(class::DONE, 0)]) {
            let mut win = decision(o);
            // Which mana pays a source's own cost: as the engine would.
            while let Some(at) = self.index_of(&win, code(class::CHOOSE, 0)) {
                o = self.apply(&win, at);
                win = decision(o);
            }
            if win.kind != DecisionKind::Choose {
                break; // paid in full: the window closed itself
            }
            let at = self.index_of(&win, c).expect("listed");
            o = self.apply(&win, at);
        }
        o
    }
    fn tapped(&self, slot: u32) -> bool {
        self.g.slots[slot as usize].status & status::TAPPED != 0
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn src(seat: u8, k: u32) -> u32 {
    300 + 4 * u32::from(seat) + k
}

fn mana_code(slot: u32, i: u8) -> u32 {
    code(class::MANA, operand(slot as u16, i))
}

/// What is offered, then paid: by the rule (automatic payment) and by hand
/// through the window, each `(source, ability)` of `picks` answered in order,
/// then `DONE`. `activate` is the source whose first ability is offered (none:
/// the cast); `taps` the sources it leaves tapped.
fn pays(cost: [u8; 8], board: &[u16], activate: Option<u32>, picks: &[(u32, u8)], taps: &[u32]) {
    for auto in [true, false] {
        let mut w = World::new(cost, auto, board);
        let armed = gx_alloc::check::arm();
        let (d, at) = w.offered(activate).expect("offered");
        let seat = d.seat;
        let mut o = w.apply(&d, at);
        if !auto {
            o = w.by_hand(o, seat, picks);
        }
        let next = decision(o);
        assert_eq!(armed.disarm(), 0);
        assert_eq!((next.kind, next.seat), (DecisionKind::Priority, seat), "auto {auto}");
        assert!(taps.iter().all(|&k| w.tapped(src(seat, k))), "auto {auto}");
    }
}

/// Whether the board offers the cast or the activation at all.
fn is_offered(cost: [u8; 8], board: &[u16], activate: Option<u32>) -> bool {
    World::new(cost, true, board).offered(activate).is_some()
}

const NOTHING: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 9];
const fn cost_of(w: u8, u: u8, r: u8, any: u8) -> [u8; 8] {
    [w, u, 0, r, 0, 0, 0, any]
}

/// Board A (CR 106.6, 601.2g, 605.1a): the land's `{C}` pays the signet's
/// `{1}` beside its restricted `{U}`; the signet's `{G}{U}` pay `{1}{U}`.
#[test]
fn a_land_with_a_restricted_second_ability_pays_the_signet_to_the_end() {
    pays(cost_of(0, 1, 0, 1), &[HAVEN, SIGNET], None, &[(0, 0), (1, 0)], &[0, 1]);
}

/// Board B: the land's `{C}` pays the prism's `{1}`, the prism makes `{W}`.
#[test]
fn a_land_with_a_restricted_second_ability_pays_the_prism_to_the_end() {
    pays(cost_of(1, 0, 0, 0), &[HAVEN, PRISM], None, &[(0, 0), (1, 0)], &[0]);
}

/// Board C: mana for abilities only pays the lake's `{1}`; the lake's `{R}`
/// pays the lizard's ability.
#[test]
fn mana_for_abilities_only_pays_a_mana_abilitys_cost_to_the_end() {
    pays(NOTHING, &[ADVISOR, LAKE, LIZARD], Some(2), &[(0, 0), (1, 0)], &[0, 1]);
}

/// Mana for spells only pays no ability's cost, a mana ability's included
/// (CR 106.6): the same board with the scribe in the advisor's place offers
/// nothing, and the lake alone does not either.
#[test]
fn mana_for_spells_only_pays_no_mana_abilitys_cost() {
    assert!(is_offered(NOTHING, &[ADVISOR, LAKE, LIZARD], Some(2)));
    assert!(!is_offered(NOTHING, &[SCRIBE, LAKE, LIZARD], Some(2)));
}

/// Board D, the seed 1440 shape (#6402): the permanent's restricted `{C}{C}`
/// pays the artifact's `{2}` (a mana ability of an artifact is an ability of an
/// artifact, CR 106.6, 605.1a), and the artifact's `{U}{R}` pays the spell, by
/// hand in the window as the listing counts it, and by automatic payment: it
/// floats the pair the cast itself cannot spend into the artifact's cost and
/// asks nothing, for the window would offer only that pair (#6454).
#[test]
fn mana_for_artifact_abilities_pays_an_artifacts_mana_ability_to_the_end() {
    pays(cost_of(0, 1, 1, 0), &[WRIGHT, KILN], None, &[(0, 0), (1, 0)], &[0]);
}

/// Board F (#6454): three of one colour, one unit into the `{1}`, and the two
/// left pay the `{2}` (CR 106.1, 106.4, 605.3a): listed, and paid both ways.
#[test]
fn the_rest_of_a_colour_choice_pays_after_one_unit_pays_a_filter() {
    pays(cost_of(0, 1, 1, 2), &[LOTUS, LAKE], None, &[(0, 4), (1, 0)], &[0, 1]);
    assert!(!is_offered(cost_of(0, 1, 1, 3), &[LOTUS, LAKE], None));
}

/// Board G (#6454): two of one colour for artifacts pay the artifact's `{1}`
/// (CR 106.6, 605.1a); the unit left stays in the pool, which the spell may not
/// spend. Automatic payment floats the pair into that cost and asks nothing.
#[test]
fn a_colour_choice_for_artifacts_pays_an_artifacts_mana_ability() {
    pays(cost_of(0, 1, 1, 0), &[ENGINEER, SIGNET_ART], None, &[(0, 0), (1, 0)], &[0, 1]);
    assert!(!is_offered(cost_of(0, 1, 1, 1), &[ENGINEER, SIGNET_ART], None));
}

/// Board E, the seed 7570 shape (#6402): the one `{T}` of a source of two
/// alternatives makes the pair for abilities of artifacts, and both its units
/// pay the artifact's `{2}` (CR 605.3a: the second stays in the pool), so the
/// listing counts the cast, and the window pays it by hand.
#[test]
fn both_units_of_a_restricted_pair_pay_an_artifacts_mana_ability() {
    assert!(is_offered(cost_of(0, 1, 1, 0), &[OPERATOR, KILN], None));
    let mut w = World::new(cost_of(0, 1, 1, 0), false, &[OPERATOR, KILN]);
    let armed = gx_alloc::check::arm();
    let (d, at) = w.offered(None).expect("offered");
    let o = w.apply(&d, at);
    let next = decision(w.by_hand(o, d.seat, &[(0, 1), (1, 0)]));
    assert_eq!(armed.disarm(), 0);
    assert_eq!((next.kind, next.seat), (DecisionKind::Priority, d.seat));
    assert!(w.tapped(src(d.seat, 0)));
}

