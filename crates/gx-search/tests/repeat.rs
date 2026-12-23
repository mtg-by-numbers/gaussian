//! The search's root repeat check (CR 732.2a, 104.4b, 602.2): a searched priority
//! point drops a candidate that led back to a state already seen this turn, so
//! a free ability that changes nothing is tried once and then passed over,
//! while one that gains something each time is still repeated.
//!
//! Synthetic position: seat 0 controls one free artifact ability (a no-op, or
//! one that gains 1 life); every seat is walked by `Heuristic`, and seat 0's
//! priority points with two or more actions are searched.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self, class, class_of};
use gx_encode::facts::CardFacts;
use gx_policy::repeat::TurnHistory;
use gx_policy::{Attach, Heuristic};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell};
use gx_search::sim::{Config, Never, Root, SearchCtx, flat};
use gx_search::tree;
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::Buffer as _;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const FILLER: u16 = 1;
const NOOP_ART: u16 = 2;
const GAIN_ART: u16 = 3;
const DECK: [u16; 20] = [FILLER; 20];

struct Book {
    ret: [Op; 2],
    gain: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut gain) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut ret).unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain).unwrap();
        Self { ret, gain }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (ops, routine): (&[Op], u16) = match (card, i) {
            (NOOP_ART, 0) => (&self.ret, 20),
            (GAIN_ART, 0) => (&self.gain, 21),
            _ => return None,
        };
        let pips: Pips = [0; 8];
        Some(Ability {
            any_player: false,
            cost: pips,
            tap: false,
            mana: false,
            effect: Spell { ops, routine, ..Spell::EMPTY },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            NOOP_ART | GAIN_ART => Face { name: u32::from(card), ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> { None }
    fn spell_by_routine(&self, _: u16) -> Option<Spell<'_>> { None }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> { self.ability_of(card, i) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            20 => self.ability_of(NOOP_ART, 0),
            21 => self.ability_of(GAIN_ART, 0),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
enum Arm {
    Flat,
    Tree,
    /// A searcher per decision, handed the turn history of the last (#6578).
    FlatEach,
    TreeEach,
}

const ARMS: [Arm; 4] = [Arm::Flat, Arm::Tree, Arm::FlatEach, Arm::TreeEach];

/// Plays until seat 0's first turn ends; returns (finished, activations seat 0 chose, its life).
fn play(card: u16, arm: Arm) -> (bool, u32, i32) {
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
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(b, 300, pack_dest(zone::battlefield(4), Pos::Bottom), Cause::Create)
            .with_b(u32::from(card));
        let o = cx.emit_with(&ev, &[]).unwrap();
        cx.g.slots[o.slot as usize].set_owner(0);
        cx.g.slots[o.slot as usize].set_controller(0);
    }
    let mut pols: [Heuristic; 4] = core::array::from_fn(|_| Heuristic::new());
    for (s, p) in pols.iter_mut().enumerate() {
        gx_policy::Policy::reset(p, 7, s as u8);
    }
    let cfg = Config { sims: 12, ..Config::DEFAULT };
    let mut flat_s = flat::Searcher::new(&book).with_repeat_guard();
    let mut seen = TurnHistory::NEW;
    let mut tree_s = tree::Searcher::new(&book).with_repeat_guard();
    let mut o = step::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x)).unwrap();
    let (mut acts, mut seat0_turn) = (0u32, None);
    for n in 0..600u32 {
        let Outcome::Decision(dec) = o else { break };
        let turn = g.turn_plan.turn_no;
        if turn >= 1 && g.header.seat_fields[2] == 0 && seat0_turn.is_none() {
            seat0_turn = Some(turn);
        }
        if seat0_turn.is_some_and(|t0| turn > t0) {
            return (true, acts, g.seats[0].life);
        }
        let codes = legal::posed(&*x, &*g, &dec).unwrap().to_vec();
        gx_view::chars::pull(&*g, &mut *d, &book, &mut *x).expect("chars");
        let searched = dec.kind == DecisionKind::Priority && dec.answerer == 0 && codes.len() > 1 && seat0_turn.is_some();
        let i = if searched {
            let root = Root::new(&g, &d, &book, dec, &codes);
            let cx = SearchCtx { seed: 7 + u64::from(n) };
            match arm {
                Arm::Flat => flat_s.run(&root, &cx, &cfg, &mut Never).choice,
                Arm::Tree => tree_s.run(&root, &cx, &cfg, &mut Never).choice,
                Arm::FlatEach => {
                    let mut s = flat::Searcher::new(&book).guarded_by(0, seen);
                    let choice = s.run(&root, &cx, &cfg, &mut Never).choice;
                    seen = s.history(0);
                    choice
                }
                Arm::TreeEach => {
                    let mut s = tree::Searcher::new(&book).guarded_by(0, seen);
                    let choice = s.run(&root, &cx, &cfg, &mut Never).choice;
                    seen = s.history(0);
                    choice
                }
            }
        } else if dec.kind == DecisionKind::Mulligan {
            codes.iter().position(|&c| class_of(c) == class::KEEP).unwrap_or(0) as u16
        } else {
            let cx = gx_policy::Ctx { seed: 7, seat: dec.answerer, ordinal: n, turn };
            let attach = Attach { names: &[], facts: Some(&facts) };
            gx_policy::answer_with_facts(&mut pols[usize::from(dec.answerer)], &mut *g, Some(d.view()), &dec, &codes, &cx, attach)
        };
        if dec.kind == DecisionKind::Priority
            && dec.answerer == 0
            && matches!(decode(codes[usize::from(i)]), Action::Activate { .. })
        {
            acts += 1;
        }
        o = apply::<J, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x), dec.tag, i).unwrap();
    }
    (seat0_turn.is_some_and(|t0| g.turn_plan.turn_no > t0), acts, g.seats[0].life)
}

#[test]
fn noop_free_ability_is_tried_once_then_passed_over() {
    for arm in ARMS {
        let (done, acts, _) = play(NOOP_ART, arm);
        assert!(done, "the turn finishes without the decision cap");
        assert!(acts <= 2, "a no-op ability is not repeated: {acts} activations");
    }
}

#[test]
fn free_ability_that_gains_each_time_still_repeats() {
    for arm in [Arm::Flat, Arm::Tree] {
        let (_, acts, life) = play(GAIN_ART, arm);
        assert!(acts >= 3 && life >= 23, "a gaining ability repeats: acts={acts} life={life}");
    }
}
