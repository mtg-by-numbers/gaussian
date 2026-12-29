//! Neither search has an edge for a number that another player chooses secretly (CR 101.4): below one, the searching
//! seat would choose its own as if it knew the other. The tree search has none for any number (`walk::searched`).

use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply,
    game::{self, Options, Setup},
    step,
};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Spell};
use gx_search::batched::{BatchedConfig, BatchedSearch, ONE_Q16, SEATS};
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree::Searcher;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{self, ViewId};

use super::*;

/// Seat 1 chooses a number, then seat 0; both are shown and seat 0 gains 1 life.
const TEXT: &str = "LOAD r0, #1
LOAD r1, #RANGE
CHOOSE_VALUE r1, #3, r0
HIDE_ANSWER r1, r0
LOAD r1, #RANGE
CHOOSE_VALUE r1, #3, ctx.controller
HIDE_ANSWER r1, ctx.controller
REVEAL_ANSWERS #0
GAIN_LIFE ctx.controller, #1
REVEAL_ANSWERS #1
RET";
const CARD: u16 = 3;
const ROUTINE: u16 = 21;

struct Book(Vec<Op>);

impl Book {
    fn new() -> Self {
        let range = gx_prog::op::number_range(0, 3).expect("a range");
        let mut ops = vec![Op::ZERO; TEXT.lines().count()];
        assemble(&TEXT.replace("RANGE", &range.to_string()), &mut ops).expect("the routine");
        Self(ops)
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        ((c, i) == (CARD, 0)).then(|| Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                ops: &self.0,
                routine: ROUTINE,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ROUTINE).then(|| self.ability(CARD, 0, 0)).flatten()
    }
}

/// The first priority of seat 0 at which it can activate the ability.
fn root(book: &Book) -> (Box<St>, Box<Dv>, Decision, Vec<u32>) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(5));
    let decks: [[u16; 20]; N] =
        core::array::from_fn(|s| core::array::from_fn(|i| (10 + s * 30 + i) as u16));
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let decks = decks.each_ref().map(|d| &d[..]);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay: true }).expect("a game");
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(cx.batch().expect("a batch"), 300, to, Cause::Create);
        let o = cx
            .emit_with(&ev.with_b(u32::from(CARD)), &[])
            .expect("a permanent");
        cx.g.slots[usize::from(o.slot)].set_owner(0);
        cx.g.slots[usize::from(o.slot)].set_controller(0);
    }
    let mut src = StoreRng;
    let env = &mut Env::new(&mut src, book, &mut *x);
    let mut o = step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), env).expect("a step");
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("ended early")
        };
        let codes = legal::posed(&*x, &*g, &dec).expect("a list").to_vec();
        if dec.kind == DecisionKind::Priority && dec.answerer == 0 && codes.len() > 1 {
            for v in [
                ViewId::Ce,
                ViewId::Chars,
                ViewId::TrigIndex,
                ViewId::ReplIndex,
                ViewId::SbaCand,
            ] {
                derive::pull(&*g, &mut *d, book, &mut *x, v).expect("a view");
            }
            return (g, d, dec, codes);
        }
        let want = if dec.kind == DecisionKind::Mulligan {
            class::KEEP
        } else {
            class::PASS
        };
        let ans = codes.iter().position(|&c| class_of(c) == want).unwrap_or(0) as u16;
        let env = &mut Env::new(&mut src, book, &mut *x);
        o = apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), env, dec.tag, ans)
            .expect("an answer");
    }
    panic!("no priority of seat 0")
}

/// The kinds of question the tree search's nodes ask, leaves left out, and how many options each has.
fn in_the_tree(book: &Book) -> Vec<(u8, u8)> {
    let (g, d, dec, codes) = root(book);
    let root = Root::new(&g, &d, book, dec, &codes);
    let mut s = Searcher::new(book);
    let cfg = Config {
        sims: 200,
        opponent_nodes: true,
        ..Config::DEFAULT
    };
    let _ = s.run(&root, &SearchCtx { seed: 11 }, &cfg, &mut Never);
    let t = s.tree();
    let nodes = (0..t.len()).map(|i| t.node(i)).filter(|n| !n.leaf());
    nodes.map(|n| (n.kind, n.n_edges)).collect()
}

/// How many nodes of the batched search are a number seat 0 chooses, and how many one of another seat. Its nodes say
/// whose they are, not what is asked: a number has four options.
fn in_the_batch(book: &Book) -> (usize, usize) {
    let (g, d, dec, codes) = root(book);
    let cfg = BatchedConfig {
        sims: 200,
        worlds: 4,
        vl_batch: 1,
        seed: 11,
        ..BatchedConfig::default()
    };
    let mut s = BatchedSearch::from_root(&Root::new(&g, &d, book, dec, &codes), None, cfg);
    s.run_sync(book, |_, _, _, legal| {
        let each = 65_535 / legal.len().max(1) as u16;
        (vec![each; legal.len()], vec![ONE_Q16 / SEATS as i64; SEATS])
    });
    let nodes = &s.tree().nodes;
    let of = |own: bool| {
        let numbers = nodes.iter().filter(|n| n.edges.len() == 4);
        numbers.filter(|n| (n.seat == 0) == own).count()
    };
    (of(true), of(false))
}

#[test]
fn no_search_has_an_edge_for_a_number_another_player_chose_secretly() {
    let book = Book::new();
    let nodes = in_the_tree(&book);
    assert!(nodes.len() > 1, "the tree is only its root");
    let choose = DecisionKind::Choose as u8;
    assert!(nodes.iter().all(|n| n.0 != choose), "{nodes:?}");

    let (own, others) = in_the_batch(&book);
    assert!(own > 0, "seat 0 is never asked for its own number");
    assert_eq!(others, 0);
}
