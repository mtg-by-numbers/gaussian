//! Turn-level repeat detection for `hbot` and `heuristic` (CR 732.2a, 104.4b,
//! 602.2): a free no-op ability passes after returning to the same state key,
//! a beneficial ability still repeats, and a cast whose colour-filter payment
//! auto-rolls back without `Abandon` (CR 601.2h, 734.1) does not loop.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, SORCERY};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self, class, class_of};
use gx_encode::facts::CardFacts;
use gx_policy::{Attach, Hbot, Heuristic, Policy};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell, Timing, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::Buffer as _;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const FILLER: u16 = 1;
const NOOP_ART: u16 = 2;
const GAIN_ART: u16 = 3;
const RED_SPELL: u16 = 4;
const ROCK_C: u16 = 5;
const FILTER: u16 = 6;
const DECK: [u16; 20] = [FILLER; 20];
const MANA: [[u32; 1]; 6] = [
    [mana::word(mana::key(0, 0, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 1, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 2, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 3, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 4, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 5, mana::GENERIC), 1)],
];

struct Book {
    ret: [Op; 2],
    gain: [Op; 3],
    add: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut gain, mut add) = ([Op::ZERO; 2], [Op::ZERO; 3], [Op::ZERO; 3]);
        assemble("RET", &mut ret).unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { ret, gain, add }
    }

    fn red_spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            timing: Timing::Sorcery,
            ops: &self.ret,
            regs: 1,
            routine: 10,
            ..Spell::EMPTY
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let is_mana = mana_bit(false, true, false, false);
        let (cost, tap, mana, ops, consts, routine): (Pips, bool, bool, &[Op], &[u32], u16) =
            match (card, i) {
                (NOOP_ART, 0) => ([0; 8], false, false, &self.ret, &[], 20),
                (GAIN_ART, 0) => ([0; 8], false, false, &self.gain, &[], 21),
                (ROCK_C, 0) => ([0; 8], true, is_mana, &self.add, &MANA[5], 30),
                (FILTER, 0..=4) => (
                    [0, 0, 0, 0, 0, 0, 0, 2],
                    false,
                    is_mana,
                    &self.add,
                    &MANA[usize::from(i)],
                    40 + u16::from(i),
                ),
                _ => return None,
            };
        Some(Ability {
            any_player: false,
            cost,
            tap,
            mana,
            effect: Spell { ops, consts, routine, ..Spell::EMPTY },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            NOOP_ART | GAIN_ART | ROCK_C | FILTER => Face { types: ARTIFACT, name: u32::from(card), ..Face::default() },
            RED_SPELL => Face { types: SORCERY, mana_value: 1, colours: 1 << 3, name: u32::from(card), ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> { (card == RED_SPELL).then(|| self.red_spell()) }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> { (r == 10).then(|| self.red_spell()) }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> { self.ability_of(card, i) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            20 => self.ability_of(NOOP_ART, 0),
            21 => self.ability_of(GAIN_ART, 0),
            30 => self.ability_of(ROCK_C, 0),
            40..=44 => self.ability_of(FILTER, (r - 40) as u8),
            _ => None,
        }
    }
    fn features(&self) -> Features {
        Features { flex_mana: true, ..Features::NONE }
    }
}

fn run_seat0<P: Policy>(cards: &[(u32, u16, u8)], mut pols: [P; 4]) -> (bool, u32, u32, i32) {
    let book = Book::new();
    let facts = CardFacts::build(&book, 10);
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    g.set_rng(&Xoshiro256::from_seed(7));
    let decks: [&[u16]; 4] = [&DECK; 4];
    {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup { decks: &decks, life: 20, format: 0 };
        game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
        for &(slot, card, z) in cards {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[o.slot as usize].set_owner(0);
            cx.g.slots[o.slot as usize].set_controller(0);
        }
    }
    for (s, p) in pols.iter_mut().enumerate() {
        p.reset(7, s as u8);
    }
    let mut o = step::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x)).unwrap();
    let (mut acts, mut casts, mut seat0_turn) = (0u32, 0u32, None);
    for n in 0..300u32 {
        let Outcome::Decision(dec) = o else { break };
        let turn = g.turn_plan.turn_no;
        if turn >= 1 && g.header.seat_fields[2] == 0 && seat0_turn.is_none() {
            seat0_turn = Some(turn);
        }
        if seat0_turn.is_some_and(|t0| turn > t0) {
            return (true, acts, casts, g.seats[0].life);
        }
        let codes = legal::posed(&*x, &*g, &dec).unwrap().to_vec();
        let i = if dec.kind == DecisionKind::Mulligan {
            codes.iter().position(|&c| class_of(c) == class::KEEP).unwrap_or(0) as u16
        } else {
            gx_view::chars::pull(&*g, &mut *d, &book, &mut *x).expect("chars");
            let cx = gx_policy::Ctx { seed: 7, seat: dec.answerer, ordinal: n, turn };
            let attach = Attach { names: &[], facts: Some(&facts) };
            gx_policy::answer_with_facts(&mut pols[usize::from(dec.answerer)], &mut *g, Some(d.view()), &dec, &codes, &cx, attach)
        };
        if dec.kind == DecisionKind::Priority && dec.answerer == 0 {
            match decode(codes[usize::from(i)]) {
                Action::Activate { .. } => acts += 1,
                Action::Cast { .. } => casts += 1,
                _ => {}
            }
        }
        o = apply::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x), dec.tag, i).unwrap();
    }
    (seat0_turn.is_some_and(|t0| g.turn_plan.turn_no > t0), acts, casts, g.seats[0].life)
}

#[test]
fn noop_free_ability_passes_after_returning_to_same_state() {
    let (done, acts, _, _) = run_seat0(&[(300, NOOP_ART, zone::battlefield(4))], core::array::from_fn(|_| Hbot::new()));
    assert!(done, "turn should finish without capping");
    assert_eq!(acts, 1, "no-op ability dropped after first trial");
}

#[test]
fn beneficial_free_ability_still_repeats() {
    let (done, acts, _, life) = run_seat0(&[(300, GAIN_ART, zone::battlefield(4))], core::array::from_fn(|_| Hbot::new()));
    assert!(done, "turn should finish");
    assert!(acts >= 4 && life >= 24, "expected repeats: acts={acts} life={life}");
}

#[test]
fn rolled_back_cast_via_wrong_colour_filter_does_not_loop() {
    let bf = zone::battlefield(4);
    let setup = [(300, ROCK_C, bf), (301, ROCK_C, bf), (302, FILTER, bf), (303, RED_SPELL, zone::hand(0))];
    let (done_h, _, casts_h, _) = run_seat0(&setup, core::array::from_fn(|_| Hbot::new()));
    assert!(done_h && casts_h == 1, "hbot: done={done_h} casts={casts_h}");
    let (done_v, _, casts_v, _) = run_seat0(&setup, core::array::from_fn(|_| Heuristic::new()));
    assert!(done_v && casts_v == 1, "heuristic: done={done_v} casts={casts_v}");
}

/// Asks a fresh `hbot` one optional yes/no per entry of `lives`, at that life
/// total and with a priority decision before each: its answers.
fn optional(lives: &[i32]) -> Vec<u16> {
    let book = Book::new();
    let facts = CardFacts::build(&book, 10);
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(7));
    let decks: [&[u16]; 4] = [&DECK; 4];
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let setup = Setup { decks: &decks, life: 20, format: 0 };
    game::start_with(&mut cx, &setup, Options { autopay: true }).unwrap();
    let o = step::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x)).unwrap();
    let Outcome::Decision(mut dec) = o else { panic!("a decision") };
    gx_view::chars::pull(&*g, &mut *d, &book, &mut *x).expect("chars");
    let mut hbot = Hbot::new();
    hbot.reset(7, dec.answerer);
    let mut ask = |g: &mut St, kind, topic, codes: &[u32]| {
        (dec.kind, dec.topic, dec.count) = (kind, topic, codes.len() as u16);
        let cx = gx_policy::Ctx { seed: 7, seat: dec.answerer, ordinal: 0, turn: g.turn_plan.turn_no };
        let attach = Attach { names: &[], facts: Some(&facts) };
        gx_policy::answer_with_facts(&mut hbot, g, Some(d.view()), &dec, codes, &cx, attach)
    };
    lives
        .iter()
        .map(|&life| {
            g.seats[0].life = life;
            ask(&mut g, DecisionKind::Priority, Topic::Plain, &[legal::code(class::PASS, 0)]);
            let yes_no = [legal::code(class::CHOOSE, 0), legal::code(class::CHOOSE, 1)];
            ask(&mut g, DecisionKind::Choose, Topic::YesNo, &yes_no)
        })
        .collect()
}

/// #6577: a loop of optional triggers and state-based choices ends only when
/// its owner says no (CR 732.2a, 104.4b).
#[test]
fn an_optional_choice_that_led_back_to_its_state_is_declined() {
    assert_eq!(optional(&[20, 20, 20]), [1, 0, 0]);
    assert_eq!(optional(&[20, 21, 22, 23]), [1; 4], "each yes changed something");
}
