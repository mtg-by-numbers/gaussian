//! Foundation unit tests for `gx_search::pvs`: transposition table replacement
//! and epoch clearing, `position_key`, `adjust_mate`, `TacticalTrigger` /
//! `should_deepen`, `q16_to_q15`, `terminal_score`, `LeafEval`, and `ModelEval`.

gx_alloc::install!();

use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell};
use gx_prog::subtype_kinds::ty;
use gx_search::determinise::{Dv, St};
use gx_search::pvs::{
    Bound, EvalCtx, LeafEval, ModelEval, PvsEval, PvsTt, SCORE_MAX_EVAL, SCORE_WIN,
    TacticalTrigger, TriggerConfig, position_key, q16_to_q15, should_deepen, terminal_score, tt,
};
use gx_search::sim::leaf::{Leaf, POT};
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{self, ViewId};

const CARD_GAIN1: u16 = 4;
const CARD_CREATURE4: u16 = 5;

struct TacBook {
    gain1: [Op; 3],
    gain1_n: usize,
}

impl TacBook {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        let gain1_n = assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap() + 1;
        Self { gain1, gain1_n }
    }

    fn ab(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        if card == CARD_GAIN1 && i == 0 {
            Some(Ability {
                any_player: false,
                cost: [0; 8],
                tap: true,
                mana: false,
                effect: Spell {
                    ops: &self.gain1[..self.gain1_n],
                    routine: 22,
                    ..Spell::EMPTY
                },
                costs: &[],
                identity: 0,
                zone: 0,
            })
        } else {
            None
        }
    }
}

impl Program for TacBook {
    fn face(&self, c: u16, _: u8) -> Face {
        if c == CARD_CREATURE4 {
            Face {
                name: u32::from(c),
                types: ty::CREATURE,
                power: 4,
                toughness: 4,
                ..Face::default()
            }
        } else {
            Face {
                name: u32::from(c),
                ..Face::default()
            }
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ab(c, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 22).then(|| self.ab(CARD_GAIN1, 0)).flatten()
    }
}

fn pull_all(g: &St, d: &mut Dv, book: &dyn Program, x: &mut Scratch) {
    for v in [
        ViewId::Ce,
        ViewId::Chars,
        ViewId::TrigIndex,
        ViewId::ReplIndex,
        ViewId::SbaCand,
    ] {
        derive::pull(g, d, &book, x, v).unwrap();
    }
}

fn build_2p_pos(
    book: &TacBook,
    seed: u64,
    life: [i32; 2],
    perms: &[(u8, u16)],
    want_kind: DecisionKind,
) -> (Box<St>, Box<Dv>, Decision, Vec<u32>) {
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(seed));
    let d0: [u16; 20] = core::array::from_fn(|i| 10 + i as u16);
    let d1: [u16; 20] = core::array::from_fn(|i| 40 + i as u16);
    let decks: [&[u16]; 2] = [&d0, &d1];
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        game::start_with(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
            Options { autopay: true },
        )
        .unwrap();
        for (idx, &(owner, card)) in perms.iter().enumerate() {
            let ev = Event::zone_move(
                cx.batch().unwrap(),
                200 + idx as u32,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card));
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[o.slot as usize].set_owner(owner);
            cx.g.slots[o.slot as usize].set_controller(owner);
            cx.g.slots[o.slot as usize].status &= !zone::status::SICK;
        }
        cx.g.seats[0].life = life[0];
        cx.g.seats[1].life = life[1];
    }
    let mut o = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, book, &mut *x),
    )
    .unwrap();
    for _ in 0..128 {
        let Outcome::Decision(dec) = o else {
            panic!("game ended before target decision")
        };
        let codes = legal::posed(&*x, &*g, &dec).unwrap().to_vec();
        if dec.kind == want_kind && dec.answerer == 0 && codes.len() >= 2 {
            pull_all(&g, &mut d, book, &mut x);
            return (g, d, dec, codes);
        }
        let want = if dec.kind == DecisionKind::Mulligan {
            class::KEEP
        } else {
            class::PASS
        };
        let ans = codes
            .iter()
            .position(|&c| class_of(c) == want)
            .unwrap_or(0) as u16;
        o = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, book, &mut *x),
            dec.tag,
            ans,
        )
        .unwrap();
    }
    panic!("never reached requested decision kind")
}

#[test]
fn pvs_tt_store_probe_replacement_and_clear() {
    let mut table = PvsTt::new(64);
    assert!(table.probe(0x1234).is_none());

    table.store(0x1234, 4, 1_500, Bound::Exact, 3);
    let e = table.probe(0x1234).expect("stored entry should hit");
    assert_eq!((e.depth, e.score, e.bound, e.best_move), (4, 1_500, Bound::Exact, 3));

    // Shallower non-exact entry for the same key must not overwrite deeper exact.
    table.store(0x1234, 2, 900, Bound::Lower, 1);
    let e2 = table.probe(0x1234).unwrap();
    assert_eq!((e2.depth, e2.score, e2.best_move), (4, 1_500, 3));

    // Shallower colliding key must not evict deeper live entry; equal/deeper does.
    let collide = 0x1234 + 64;
    table.store(collide, 3, -400, Bound::Upper, 2);
    assert!(table.probe(collide).is_none());
    assert!(table.probe(0x1234).is_some());
    table.store(collide, 4, -400, Bound::Upper, 2);
    assert_eq!(table.probe(collide).map(|x| x.score), Some(-400));

    // Zero-alloc probe/store hot path.
    let armed = gx_alloc::check::arm();
    table.store(0x5678, 5, 777, Bound::Exact, 0);
    let hit = table.probe(0x5678);
    assert_eq!(armed.disarm(), 0, "TT store/probe must allocate zero bytes");
    assert_eq!(hit.map(|x| x.score), Some(777));

    // Epoch clear invalidates live entries in O(1).
    table.clear();
    assert!(table.probe(0x5678).is_none());

    // Mate-distance adjustment preserves non-mate scores and shifts mate scores.
    assert_eq!(tt::adjust_mate(1_234, 3), 1_234);
    assert_eq!(tt::adjust_mate(SCORE_WIN - 5, 5), SCORE_WIN);
    assert_eq!(tt::adjust_mate(-(SCORE_WIN - 5), 5), -SCORE_WIN);
}

#[test]
fn pvs_trigger_classifier_and_eval_adapters() {
    let book = TacBook::new();
    let (mut gq, mut dq, decq, _) = build_2p_pos(
        &book,
        31,
        [20, 20],
        &[(0, CARD_GAIN1)],
        DecisionKind::Priority,
    );
    let trig = TacticalTrigger::default();
    let quiet_r = trig.classify(&gq, Some(&dq), &decq, Some(&[55_000, 10_000]), Some(POT / 2));
    assert!(!quiet_r.combat && !quiet_r.stack_contested && !quiet_r.lethal_race);
    assert!(!quiet_r.split_prior && quiet_r.live_pivot);
    assert!(!quiet_r.should_deepen());

    // Split neural prior (< 0.15 gap) inside live pivot [0.25, 0.75] fires deepening.
    assert!(should_deepen(
        &gq,
        Some(&dq),
        &decq,
        Some(&[35_000, 30_000]),
        Some(32_768),
        &TriggerConfig::DEFAULT,
    ));
    // Same split prior outside live pivot (val = 0.90) does NOT fire deepening.
    assert!(!should_deepen(
        &gq,
        Some(&dq),
        &decq,
        Some(&[35_000, 30_000]),
        Some(59_000),
        &TriggerConfig::DEFAULT,
    ));

    // Combat + lethal board power triggers both combat and lethal_race.
    let (gc, dc, decc, _) = build_2p_pos(
        &book,
        33,
        [20, 4],
        &[(0, CARD_CREATURE4)],
        DecisionKind::DeclareAttackers,
    );
    let cr = trig.classify(&gc, Some(&dc), &decc, None, None);
    assert!(cr.combat && cr.lethal_race && cr.should_deepen());

    // Score mapping and non-terminal terminal_score checks.
    assert_eq!(q16_to_q15(POT / 2), 0);
    assert_eq!(q16_to_q15(POT), SCORE_MAX_EVAL);
    assert_eq!(q16_to_q15(0), -SCORE_MAX_EVAL);
    assert_eq!(terminal_score(&gq, 0, 2), 0);

    // position_key is deterministic and zero-alloc, and sensitive to decision fields.
    let mut alt_dec = decq;
    alt_dec.answerer = 1;
    let mut x = Box::new(Scratch::ZERO);
    let armed = gx_alloc::check::arm();
    let k1 = position_key(&mut gq, &decq);
    let k2 = position_key(&mut gq, &decq);
    let k3 = position_key(&mut gq, &alt_dec);
    let mut cx = EvalCtx {
        g: &mut gq,
        d: &mut dq,
        x: &mut x,
        program: &book,
    };
    let mut leaf_eval = LeafEval(Leaf::Played);
    let lv = leaf_eval.eval_value(&mut cx, 0);
    assert_eq!(armed.disarm(), 0, "position_key and LeafEval must allocate zero");
    assert_eq!(k1, k2);
    assert_ne!(k1, k3);
    assert!((-SCORE_MAX_EVAL..=SCORE_MAX_EVAL).contains(&lv));

    // ModelEval falls back cleanly to LeafEval when Uniform has no eval_view fast path.
    let uni = gx_infer::model::Uniform::new(2, &gx_encode::rows::ROWS_2);
    let mut me = ModelEval::new(&uni, None);
    let mv = me.eval_value(&mut cx, 0);
    assert_eq!(mv, lv);
}
