//! The `drop_in_force` filter (`tree::in_force`, #4870): an activation whose whole effect
//! already stands on its source is no candidate after the base answer.
//!
//! Synthetic cards, each with free abilities on seat 0's battlefield: an animation (types and
//! a size), a strip (takes the type away), an animation that also gains life, and a pump.
//! The engine runs the activations, so the records and the stack are the real ones.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self, class, class_of};
use gx_encode::facts::CardFacts;
use gx_policy::{Attach, Heuristic};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Pips, Spell};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::{self, in_force::in_force};
use gx_state::event::{Event, open_mark, rollback};
use gx_state::fork::n4 as fk;
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::Buffer as _;
use gx_view::ce::part::{Face, Filter, Op as P, Part, Program, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;

const CREATURE: u64 = 1 << 3;
const ANIM: u16 = 2;
const DRAW: u16 = 3;
const PUMP: u16 = 4;
const DECK: [u16; 20] = [1; 20];
/// The ability routine of card `c`'s ability `i`.
const fn routine(c: u16, i: u8) -> u16 {
    40 + c * 2 + i as u16
}

struct Book {
    anim: [Op; 2],
    strip: [Op; 2],
    life: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let (mut anim, mut strip, mut life) = ([Op::ZERO; 2], [Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("ADD_EFFECT #0, ctx.self, #1; RET", &mut anim).unwrap();
        assemble("ADD_EFFECT #0, ctx.self, #1; RET", &mut strip).unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nADD_EFFECT #0, ctx.self, #1; RET", &mut life).unwrap();
        Self { anim, strip, life }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let ops: &[Op] = match (card, i) {
            (ANIM, 0) | (PUMP, 0) => &self.anim,
            (ANIM, 1) => &self.strip,
            (DRAW, 0) => &self.life,
            _ => return None,
        };
        let pips: Pips = [0; 8];
        let effect = Spell { ops, routine: routine(card, i), ..Spell::EMPTY };
        Some(Ability { any_player: false, cost: pips, tap: false, mana: false, effect, costs: &[], identity: 0, zone: 0 })
    }
}

fn part(layer: u8, op: P, arg: u64, p: i16) -> Part {
    Part { layer, op, arg, ext: 0, p, t: p, from_regs: false, cda: false, filter: Filter::SELF }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        Face { name: u32::from(card), ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        match (r, i) {
            (r, 0) if r == routine(ANIM, 0) || r == routine(DRAW, 0) => Some(part(layer::L4, P::AddTypes, CREATURE, 0)),
            (r, 1) if r == routine(ANIM, 0) || r == routine(DRAW, 0) => Some(part(layer::L7B, P::SetPt, 0, 2)),
            (r, 0) if r == routine(ANIM, 1) => Some(part(layer::L4, P::RemoveTypes, CREATURE, 0)),
            (r, 0) if r == routine(PUMP, 0) => Some(part(layer::L7C, P::ModPt, 0, 1)),
            _ => None,
        }
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> { None }
    fn spell_by_routine(&self, _: u16) -> Option<Spell<'_>> { None }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> { self.ability_of(card, i) }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [ANIM, DRAW, PUMP].iter().flat_map(|&c| (0..2).map(move |i| (c, i))).find(|&(c, i)| routine(c, i) == r).and_then(|(c, i)| self.ability_of(c, i))
    }
}

struct Game {
    book: Book,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    facts: CardFacts,
    pol: Heuristic,
    o: Outcome,
}

impl Game {
    fn new(card: u16) -> Self {
        let book = Book::new();
        let facts = CardFacts::build(&book, 10);
        let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            game::start_with(&mut cx, &Setup { decks: &decks, life: 20, format: 0 }, Options { autopay: true }).unwrap();
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, 300, pack_dest(zone::battlefield(4), Pos::Bottom), Cause::Create).with_b(u32::from(card));
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[o.slot as usize].set_owner(0);
            cx.g.slots[o.slot as usize].set_controller(0);
        }
        let mut pol = Heuristic::new();
        gx_policy::Policy::reset(&mut pol, 7, 0);
        let o = step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut Env::new(&mut StoreRng, &book, &mut *x)).unwrap();
        Self { book, g, d, x, facts, pol, o }
    }

    fn decision(&self) -> Decision {
        let Outcome::Decision(dec) = self.o else { panic!("the game ended") };
        dec
    }

    fn codes(&mut self) -> Vec<u32> {
        let dec = self.decision();
        legal::posed(&*self.x, &*self.g, &dec).unwrap().to_vec()
    }

    fn apply(&mut self, i: usize) {
        let dec = self.decision();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        self.o = apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, dec.tag, i as u16).unwrap();
    }

    /// Answers one decision without activating: a pass at priority, the heuristic elsewhere.
    fn answer(&mut self) {
        let dec = self.decision();
        let codes = self.codes();
        let i = if dec.kind == DecisionKind::Priority {
            codes.iter().position(|&c| class_of(c) == class::PASS).unwrap()
        } else if dec.kind == DecisionKind::Mulligan {
            codes.iter().position(|&c| class_of(c) == class::KEEP).unwrap_or(0)
        } else {
            gx_chars(self);
            let turn = self.g.turn_plan.turn_no;
            let cx = gx_policy::Ctx { seed: 7, seat: dec.answerer, ordinal: 0, turn };
            let attach = Attach { names: &[], facts: Some(&self.facts) };
            usize::from(gx_policy::answer_with_facts(&mut self.pol, &mut *self.g, Some(self.d.view()), &dec, &codes, &cx, attach))
        };
        self.apply(i);
    }

    fn stack_empty(&self) -> bool {
        !self.g.slots.iter().any(|s| s.zone == zone::stack(4))
    }

    /// Answers until `at` holds at a decision.
    fn until(&mut self, at: impl Fn(&Self, &Decision) -> bool) {
        for _ in 0..2000 {
            let dec = self.decision();
            if at(self, &dec) {
                return;
            }
            self.answer();
        }
        panic!("never reached");
    }

    /// Seat 0 holds priority in its own turn, the stack empty.
    fn mine(&mut self) {
        self.until(|s, d| d.kind == DecisionKind::Priority && d.answerer == 0 && s.g.turn_plan.turn_no >= 1 && s.g.header.seat_fields[2] == 0 && s.stack_empty());
    }

    fn code_of(&mut self, ability: u8) -> u32 {
        let codes = self.codes();
        *codes.iter().find(|&&c| matches!(decode(c), Action::Activate { ability: a, .. } if a == ability)).unwrap_or_else(|| panic!("listed: {:?}", codes.iter().map(|&c| decode(c)).collect::<Vec<_>>()))
    }

    /// Activates `code` and lets it resolve; seat 0 holds priority again.
    fn play(&mut self, code: u32) {
        self.activate(code);
        self.until(|s, d| d.kind == DecisionKind::Priority && d.answerer == 0 && s.stack_empty());
    }

    /// Activates `code` and leaves it on the stack.
    fn activate(&mut self, code: u32) {
        let codes = self.codes();
        let i = codes.iter().position(|&c| c == code).unwrap_or_else(|| panic!("listed: {:?}", codes.iter().map(|&c| decode(c)).collect::<Vec<_>>()));
        self.apply(i);
    }

    fn live(&self, code: u32) -> bool {
        in_force(&self.g, &self.book, code)
    }
}

fn gx_chars(s: &mut Game) {
    gx_view::chars::pull(&*s.g, &mut *s.d, &s.book, &mut *s.x).expect("chars");
}

#[test]
fn a_second_animation_is_no_candidate_while_the_first_is_in_force() {
    let mut s = Game::new(ANIM);
    s.mine();
    let code = s.code_of(0);
    assert!(!s.live(code), "nothing in force yet");
    s.activate(code);
    s.until(|_, d| d.kind == DecisionKind::Priority && d.answerer == 0);
    assert!(!s.stack_empty() && s.live(code), "the same ability waits on the stack");
    s.until(|s, d| d.kind == DecisionKind::Priority && d.answerer == 0 && s.stack_empty());
    assert!(s.live(code), "the record stands");
}

#[test]
fn it_is_a_candidate_again_after_cleanup() {
    let mut s = Game::new(ANIM);
    s.mine();
    let code = s.code_of(0);
    s.play(code);
    assert!(s.live(code));
    let t = s.g.turn_plan.turn_no;
    s.until(|s, d| d.kind == DecisionKind::Priority && s.g.turn_plan.turn_no > t && d.answerer == 0 || s.g.turn_plan.turn_no > t + 3);
    assert!(!s.live(code), "the until-end-of-turn record is gone");
}

#[test]
fn it_is_a_candidate_when_a_later_effect_took_the_type_away() {
    let mut s = Game::new(ANIM);
    s.mine();
    let (anim, strip) = (s.code_of(0), s.code_of(1));
    s.play(anim);
    assert!(s.live(anim));
    s.play(strip);
    assert!(!s.live(anim), "a later record writes the same layer");
    assert!(s.live(strip), "the strip stands itself");
}

#[test]
fn an_ability_that_also_draws_or_untaps_stays() {
    let mut s = Game::new(DRAW);
    s.mine();
    let code = s.code_of(0);
    s.play(code);
    assert!(!s.live(code), "the second activation gains life again");
    s.activate(code);
    assert!(!s.live(code), "also while it waits on the stack");
}

#[test]
fn a_pump_stays() {
    let mut s = Game::new(PUMP);
    s.mine();
    let code = s.code_of(0);
    s.play(code);
    assert!(!s.live(code), "each pump adds up");
}

/// The root candidates of a search at seat 0's priority.
fn root(s: &mut Game, drop_in_force: bool) -> tree::Outcome {
    gx_chars(s);
    let dec = s.decision();
    let codes = s.codes();
    let cfg = Config { sims: 12, drop_in_force, ..Config::DEFAULT };
    let r = Root::new(&s.g, &s.d, &s.book, dec, &codes);
    tree::Searcher::new(&s.book).run(&r, &SearchCtx { seed: 7 }, &cfg, &mut Never)
}

#[test]
fn the_base_answer_is_never_dropped() {
    let mut s = Game::new(ANIM);
    s.mine();
    let code = s.code_of(0);
    s.play(code);
    let (off, on) = (root(&mut s, false), root(&mut s, true));
    let codes = s.codes();
    let listed = |o: &tree::Outcome| o.root_codes[..usize::from(o.root_n)].iter().map(|&i| codes[usize::from(i)]).collect::<Vec<_>>();
    assert_eq!(listed(&on)[0], listed(&off)[0], "the lead stays");
    assert!(listed(&off).contains(&code) || listed(&off)[0] == code, "off lists the repeat");
    assert!(listed(&on).iter().skip(1).all(|&c| !s.live(c)), "on lists no repeat after the lead");
    assert!(on.root_n < off.root_n || listed(&off)[0] == code);
}

#[test]
fn knob_off_is_bit_identical() {
    let default = std::hint::black_box(Config::DEFAULT);
    assert!(!default.drop_in_force, "off by default");
    // A board where nothing is ever in force (a pump adds up): the knob changes nothing.
    let mut s = Game::new(PUMP);
    s.mine();
    let code = s.code_of(0);
    s.play(code);
    assert_eq!(root(&mut s, false), root(&mut s, true));
    let (gx, d) = (root(&mut s, false), Config::DEFAULT);
    gx_chars(&mut s);
    let (dec, codes) = (s.decision(), s.codes());
    let r = Root::new(&s.g, &s.d, &s.book, dec, &codes);
    let by_default = tree::Searcher::new(&s.book).run(&r, &SearchCtx { seed: 7 }, &Config { sims: 12, ..d }, &mut Never);
    assert_eq!(gx, by_default);
}

/// The walk stops at the store's high-water mark (`in_force::used`): an ability waiting on the
/// stack in the highest slot in use is still found, in a fork of the store, and after a rollback
/// that took the slot (and the mark) away it is not.
#[test]
fn the_ability_in_the_highest_slot_is_found_in_a_fork_and_not_after_an_undo() {
    let mut s = Game::new(ANIM);
    s.mine();
    let code = s.code_of(0);
    // Fill every free slot below the mark (a bare edit: the objects are never read), so the
    // ability's slot is a new, the highest, one.
    for k in 0..usize::from(s.g.header.slot_high) {
        if zone::bit(&s.g.free, k) {
            zone::set_bit(&mut s.g.free, k, false);
            s.g.slots[k].zone = zone::exile(4);
        }
    }
    let before = (s.g.clone(), s.d.clone());
    let high_before = s.g.header.slot_high;
    assert!(!s.live(code));
    let h = open_mark::<Undo, (), St>(&mut s.g, &()).expect("mark");
    let dec = s.decision();
    let i = s.codes().iter().position(|&c| c == code).unwrap();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &s.book, &mut *s.x);
        apply::<Undo, (), St, StoreRng>(&mut s.g, &mut s.d, &mut (), &mut env, dec.tag, i as u16).unwrap();
    }
    let hi = usize::from(s.g.header.slot_high);
    assert!(hi > usize::from(high_before), "the ability took a new slot");
    assert_eq!(s.g.slots[hi - 1].zone, zone::stack(4), "it is the highest slot in use");
    assert!(s.live(code), "found in the highest slot");
    let (mut fg, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    fk::fork(&s.g, &s.d, &mut fg, &mut fd);
    assert!(in_force(&fg, &s.book, code), "found in a fork");
    // A fork into a buffer that held a game with a higher mark.
    let (mut og, mut od) = (s.g.clone(), s.d.clone());
    fk::fork(&before.0, &before.1, &mut og, &mut od);
    assert!(!in_force(&og, &s.book, code), "no ability waits in the fork of the earlier store");
    rollback::<Undo, (), St>(&mut s.g, &mut s.d, &mut (), h, &mut [], &[]).expect("rollback");
    assert_eq!(s.g.header.slot_high, high_before, "the mark came back");
    assert!(!s.live(code), "not after the undo");
}
