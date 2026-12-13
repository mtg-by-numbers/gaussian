//! The dependency order over boards whose layer runs pass the hot path's 32
//! entries (CR 613.7, 613.8a, 613.8c): the early pick (the earliest open group
//! is picked when it waits for nothing, so the other rows are not asked) must
//! give the same board as asking every row of every round.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("Dependency order").

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, kw, refmode};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};
use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;

/// One test flips the switch at a time.
static SWITCH: Mutex<()> = Mutex::new(());

const BEAR: u16 = 1;
const PLOT: u16 = 2;
/// Statics are the cards `FIRST..FIRST + N_ST`, one routine each.
const FIRST: u16 = 3;
const N_ST: u16 = 13;
/// A self-animation: creature, all creature types, 2/2.
const ANIM: u16 = 100;
/// The same with vigilance (a different effect for the same land).
const ANIM_V: u16 = 101;

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}
const STATICS: [[Static; 1]; N_ST as usize] = [
    st(3),
    st(4),
    st(5),
    st(6),
    st(7),
    st(8),
    st(9),
    st(10),
    st(11),
    st(12),
    st(13),
    st(14),
    st(15),
];

const fn on(types_any: u16) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl: Rel::Any,
        other: false,
        attached: false,
    }
}
const fn part(layer: u8, op: Op, arg: u64, (pw, t): (i16, i16), filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: pw,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

struct Prog {
    has_vigilance: pf::Filter,
    has_flying: pf::Filter,
}

/// A keyword filter: the scope's objects must have keyword `k`.
fn has(k: u64) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    let m = 1u128 << (sig::KEYWORDS + k.trailing_zeros());
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

impl Program for Prog {
    fn face(&self, card: u16, _f: u8) -> Face {
        let name = u32::from(card);
        match card {
            BEAR => Face {
                types: CREATURE,
                power: 3,
                toughness: 3,
                name,
                ..Face::default()
            },
            PLOT => Face {
                types: LAND,
                name,
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _f: u8) -> &[Static] {
        if (FIRST..FIRST + N_ST).contains(&card) {
            &STATICS[usize::from(card - FIRST)]
        } else {
            &[]
        }
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        let me = Filter {
            self_only: true,
            ..on(0)
        };
        if r == ANIM || r == ANIM_V {
            return match (i, r) {
                (0, _) => Some(part(layer::L4, Op::AddTypes, u64::from(CREATURE), (0, 0), me)),
                (1, _) => Some(part(layer::L4, Op::AddSubtypes, pf::ALL_CREATURE_TYPES, (0, 0), me)),
                (2, ANIM_V) => Some(part(layer::L6, Op::AddKeywords, kw::VIGILANCE, (0, 0), me)),
                (2, _) | (3, ANIM_V) => Some(part(layer::L7B, Op::SetPt, 0, (2, 2), me)),
                _ => None,
            };
        }
        if i != 0 {
            return None;
        }
        let ty = |op, t: u16, scope| part(layer::L4, op, u64::from(t), (0, 0), on(scope));
        Some(match r {
            3 => ty(Op::AddTypes, ARTIFACT, CREATURE),
            4 => ty(Op::AddTypes, CREATURE, ARTIFACT),
            5 => ty(Op::SetTypes, ARTIFACT, CREATURE),
            6 => ty(Op::SetTypes, CREATURE, ARTIFACT),
            7 => ty(Op::AddTypes, LAND, ENCHANTMENT),
            8 => ty(Op::RemoveTypes, CREATURE, LAND),
            9 => part(layer::L6, Op::RemoveAll, 0, (0, 0), on(ENCHANTMENT)),
            10 => part(layer::L6, Op::RemoveKeywords, kw::VIGILANCE, (0, 0), on(0)),
            11 => part(layer::L6, Op::AddKeywords, kw::VIGILANCE, (0, 0), on(0)),
            12 => part(layer::L6, Op::AddKeywords, kw::FLYING, (0, 0), on(CREATURE)),
            13 => part(layer::L7B, Op::SetPt, 0, (0, 1), on(CREATURE)),
            14 => part(layer::L7C, Op::ModPt, 0, (1, 1), on(CREATURE)),
            15 => ty(Op::AddTypes, CREATURE, LAND),
            _ => return None,
        })
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, r: u16, i: u8) -> Option<&pf::Filter> {
        match (r, i) {
            (10, 0) => Some(&self.has_vigilance),
            (11, 0) => Some(&self.has_flying),
            _ => None,
        }
    }
}

fn emit_one(g: &mut St, d: &mut Dv, ev: Event, pl: &[u16]) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, pl).expect("emit");
}

#[derive(Clone, Copy)]
enum Step {
    /// A card enters the battlefield.
    Enter(u16),
    /// The land at this index is animated until end of turn, by this routine.
    Animate(usize, u16),
    /// A record of the land at this index: routine, first part, layer, `regs`
    /// word and controller.
    Rec(usize, u16, (u8, u8), (i16, u8)),
}

/// Plays the steps in time order into an empty store.
fn build(g: &mut St, d: &mut Dv, steps: &[Step]) {
    *g = St::EMPTY;
    *d = Dv::ZERO;
    g.header.seat_fields[0] = N as u8;
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    let (mut slot, mut k) = (0u32, 0u32);
    for s in steps {
        match *s {
            Step::Enter(c) => {
                let ev = Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(c));
                emit_one(g, d, ev, &[]);
                slot += 1;
            }
            Step::Animate(o, r) => add_record(g, d, &mut k, (o, r, (0, layer::L4), (0, 0))),
            Step::Rec(o, r, pl, tag) => add_record(g, d, &mut k, (o, r, pl, tag)),
        }
    }
}

/// Adds one end-of-turn record on land `o`.
fn add_record(g: &mut St, d: &mut Dv, k: &mut u32, (o, r, (part, lay), (regs, ctl)): Rec) {
    let obj = o as u32 | (u32::from(g.slots[o].incarnation) << 16);
    let mut rec = CeRecord {
        src: obj,
        scope: obj,
        routine: r,
        part,
        layer: lay,
        dur_kind: dur::END_OF_TURN,
        regs: [regs, 0, 0],
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    let mut pl = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut pl));
    emit_one(g, d, Event::new(K::CeAdd, 0).with_a(0).with_c(*k), &pl);
    *k += 1;
}

type Rec = (usize, u16, (u8, u8), (i16, u8));

/// Every characteristics row, apart from the generation and the changed mask.
fn walk(g: &St, d: &mut Dv, x: &mut Scratch, prog: &Prog) -> Result<Vec<ChEntry>, DeriveError> {
    *d = Dv::ZERO;
    derive::pull(g, d, prog, x, ViewId::Chars)?;
    Ok((0..S)
        .map(|i| {
            let mut e = chars::get(&d.view(), i).unwrap_or(ChEntry::ZERO);
            (e.r#gen, e.changed) = (0, 0);
            e
        })
        .collect())
}

/// A few lands, a bear, and up to `anims` animations of the lands mixed in
/// time with the statics (some boards hold no static at all).
fn random_steps(rng: &mut Xoshiro256, anims: u64) -> Vec<Step> {
    let mut r = |n: u64| rng.next_u64() % n;
    let lands = 1 + r(3);
    let mut v: Vec<Step> = (0..lands).map(|_| Step::Enter(PLOT)).collect();
    v.push(Step::Enter(BEAR));
    let (a, s) = (anims / 2 + r(anims / 2 + 1), r(9));
    let mut rest: Vec<bool> = (0..a).map(|_| true).chain((0..s).map(|_| false)).collect();
    for i in (1..rest.len()).rev() {
        rest.swap(i, r(i as u64 + 1) as usize);
    }
    for animate in rest {
        v.push(if animate {
            Step::Animate(r(lands) as usize, if r(3) == 0 { ANIM_V } else { ANIM })
        } else {
            Step::Enter(FIRST + r(u64::from(N_ST)) as u16)
        });
    }
    v
}

/// Rounds so far: narrow and wide, picked the earliest or a later group.
fn rounds() -> [u64; 4] {
    std::array::from_fn(|i| refmode::ROUNDS[i].load(Relaxed))
}

/// CR 613.8a: the early pick gives the order of asking every row, over seeded
/// boards of 4, 16 and 40 animations beside thirteen statics; the runs of the
/// larger boards pass the hot path's 32 entries.
#[test]
fn wide_order_equals_the_order_with_every_row_tried() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    let prog = Prog {
        has_vigilance: has(kw::VIGILANCE),
        has_flying: has(kw::FLYING),
    };
    let mut rng = Xoshiro256::from_seed(0x6138b);
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let before = rounds();
    for anims in [4u64, 16, 40] {
        let (mut agree, mut stalls) = (0, 0);
        for _ in 0..500 {
            build(&mut g, &mut d, &random_steps(&mut rng, anims));
            refmode::ON.store(true, Relaxed);
            let every = walk(&g, &mut d, &mut x, &prog);
            refmode::ON.store(false, Relaxed);
            let early = walk(&g, &mut d, &mut x, &prog);
            match (every, early) {
                (Ok(a), Ok(b)) => {
                    assert!(a == b, "anims<={anims}: the early pick changed a board");
                    agree += 1;
                }
                (Err(_), Err(_)) => stalls += 1,
                _ => panic!("anims<={anims}: one order stalled and the other did not"),
            }
        }
        assert!(agree > 400, "anims<={anims}: {agree} boards agreed, {stalls} stalled");
    }
    let after = rounds();
    assert!(after[1] > before[1], "no narrow round picked a later group");
    assert!(after[3] > before[3], "no wide round picked a later group");
}

/// Derives `steps` with every row tried and with the twins, and returns the
/// board of the second after checking that it equals the first.
fn same_both_ways(steps: &[Step], what: &str) -> Option<Vec<ChEntry>> {
    let prog = Prog {
        has_vigilance: has(kw::VIGILANCE),
        has_flying: has(kw::FLYING),
    };
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    build(&mut g, &mut d, steps);
    refmode::ON.store(true, Relaxed);
    let every = walk(&g, &mut d, &mut x, &prog);
    refmode::ON.store(false, Relaxed);
    match (every, walk(&g, &mut d, &mut x, &prog)) {
        (Ok(a), Ok(b)) => {
            assert!(a == b, "{what}: the twins changed a board");
            Some(b)
        }
        (Err(_), Err(_)) => None,
        _ => panic!("{what}: one order stalled and the other did not"),
    }
}

/// Lands, then `steps` in time order.
fn lands_then(lands: usize, steps: impl IntoIterator<Item = Step>) -> Vec<Step> {
    let mut v: Vec<Step> = (0..lands).map(|_| Step::Enter(PLOT)).collect();
    v.extend(steps);
    v
}

/// CR 613.8a: twins that provide for each other wait for each other, so the
/// first of them is not forced out of its place; boards of animations of one
/// land beside statics that read what an animation adds come out as with
/// every row tried.
#[test]
fn twins_wait_for_each_other_when_one_provides_for_the_other() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    let mut rng = Xoshiro256::from_seed(0x6138c);
    let mut agree = 0;
    for i in 0..600u64 {
        let mut r = |n: u64| rng.next_u64() % n;
        let anims = 2 + r(8) as usize;
        let mut v = lands_then(1, []);
        for k in 0..anims + 1 {
            if r(3) == 0 || k == anims {
                v.push(Step::Enter(FIRST + r(u64::from(N_ST)) as u16));
            }
            if k < anims {
                v.push(Step::Animate(0, ANIM));
            }
        }
        agree += usize::from(same_both_ways(&v, &format!("board {i}")).is_some());
    }
    assert!(agree > 500, "{agree} boards agreed");
}

/// CR 613.8c: an older static that reads what the animation adds goes between
/// two equal animations of a land, and the second still shows.
#[test]
fn an_older_static_goes_between_two_equal_effects() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    // "Creatures are artifacts only", then two equal animations.
    let v = [
        Step::Enter(PLOT),
        Step::Enter(FIRST + 2),
        Step::Animate(0, ANIM),
        Step::Animate(0, ANIM),
    ];
    let board = same_both_ways(&v, "static between").expect("no stall");
    assert_eq!(chars::types(&board[0]) & CREATURE, CREATURE, "the land is a creature");
    assert_eq!(chars::types(&board[0]) & LAND, 0, "the static set its types");
}

/// Trials one derive of `steps` ran (debug builds count them).
fn trials(steps: &[Step]) -> u32 {
    let prog = Prog {
        has_vigilance: has(kw::VIGILANCE),
        has_flying: has(kw::FLYING),
    };
    let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    build(&mut g, &mut d, steps);
    let before = chars::trial_count();
    walk(&g, &mut d, &mut x, &prog).expect("derive");
    chars::trial_count() - before
}

/// Records of one routine whose `regs` or controller differ are not twins:
/// each is asked for alone, so the trials pass what equal ones cost.
#[test]
fn effects_with_other_values_are_not_twins() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    let n = 17;
    let rec = |_k: usize, tag: (i16, u8)| Step::Rec(0, ANIM, (0, layer::L4), (tag.0, tag.1));
    let equal = trials(&lands_then(1, (0..n).map(|k| rec(k, (0, 0)))));
    let regs = trials(&lands_then(1, (0..n).map(|k| rec(k, (k as i16, 0)))));
    let ctl = trials(&lands_then(1, (0..n).map(|k| rec(k, (0, k as u8 % 2)))));
    assert!(equal <= 2 * n as u32, "equal records: {equal} trials");
    assert!(regs > 2 * equal, "other regs: {regs} trials against {equal}");
    assert!(ctl > equal, "other controllers: {ctl} trials against {equal}");
    for tag in [(1i16, 0u8), (0, 1)] {
        let v = lands_then(1, (0..20).map(|k| rec(k, if k % 2 == 0 { tag } else { (0, 0) })));
        same_both_ways(&v, "other values");
    }
}

/// An effect that began in an earlier layer is no twin of an equal one that
/// has not: the second is asked about before it applies a part, the first
/// after.
#[test]
fn an_effect_started_in_an_earlier_layer_is_no_twin_of_one_that_is_not() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    let mut rng = Xoshiro256::from_seed(0x6138d);
    let mut agree = 0;
    for i in 0..300u64 {
        let mut r = |n: u64| rng.next_u64() % n;
        let mut v = lands_then(1 + r(2) as usize, []);
        for _ in 0..16 + r(24) {
            v.push(if r(2) == 0 {
                Step::Animate(0, ANIM_V)
            } else {
                // The same routine, begun at its last layer.
                Step::Rec(0, ANIM_V, (3, layer::L7B), (0, 0))
            });
            if r(8) == 0 {
                v.push(Step::Enter(FIRST + r(u64::from(N_ST)) as u16));
            }
        }
        agree += usize::from(same_both_ways(&v, &format!("board {i}")).is_some());
    }
    assert!(agree > 200, "{agree} boards agreed");
}

/// The trials of one derive of `n` equal two-part animations of one land: the
/// gated bench rows hold no board over 32 entries in one layer, so this is the
/// check that a repeat of one effect costs one trial and not one per pair.
#[test]
fn repeats_of_one_effect_cost_one_trial_each() {
    gx_alloc::alone!();
    let _g = SWITCH.lock().unwrap_or_else(|e| e.into_inner());
    for n in [17usize, 40, 60] {
        let t = trials(&lands_then(1, (0..n).map(|_| Step::Animate(0, ANIM))));
        assert!(t <= 2 * n as u32, "{n} equal animations: {t} trials");
    }
}
