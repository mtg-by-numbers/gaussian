//! Layer 7 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.4, 613.7):
//! within each sublayer 7a..7d, an effect whose scope reads power or toughness
//! waits for any same-sublayer, same-CDA-class effect that changes power or
//! toughness and alters its scope membership, whatever the timestamps. Across
//! sublayers there is no dependency (613.4); loops fall back to timestamp order
//! (613.8b); waits re-evaluate after each pick (613.8c); without `PT_REACHED`
//! the plain loop runs zero trials; `+1/+1` / `-1/-1` counters still apply
//! after the 7c run (`counter_pt`); more than 32 entries or 32 trial copies is
//! a counted capacity stall.

gx_alloc::install!();

use std::sync::RwLock;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Atom, atom, cmp};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{self, Buffer, DeriveError, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `PT_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_PT_REACHED: u32 = 1 << 18;

/// Card ids (named without card-type words).
const CARD_BEAR: u16 = 1; // 1/1
const CARD_BRUTE_UNIT: u16 = 2; // 4/4
const CARD_TALL_UNIT: u16 = 3; // 1/4
const CARD_ODD_UNIT: u16 = 4; // 1/2
const CARD_BANNER: u16 = 10; // L7C: creatures with power >= 3 get +0/+1
const CARD_WAR_CHANT: u16 = 11; // L7C: creatures get +2/+0
const CARD_ANTHEM: u16 = 12; // L7C: creatures get +1/+1
const CARD_SET_THREE: u16 = 13; // L7B: creatures have base P/T 3/3
const CARD_SET_FIVE_IF_BIG: u16 = 14; // L7B: creatures with power >= 3 have base P/T 5/5
const CARD_SET_PWR_FOUR: u16 = 15; // L7B: creatures have base power 4
const CARD_SET_TGH_FIVE_IF_4: u16 = 16; // L7B: creatures with power >= 4 have base toughness 5
const CARD_LOOP_UP: u16 = 17; // L7C: creatures with power <= 2 get +3/+0
const CARD_LOOP_DOWN: u16 = 18; // L7C: creatures with power >= 4 get -3/+0
const CARD_CHAIN_MID: u16 = 19; // L7C: creatures with power >= 5 get +0/+1
const CARD_CHAIN_TOP: u16 = 20; // L7C: creatures with power >= 3 get +2/+0
const CARD_COUNT_PUMP: u16 = 21; // L7C: ModPtCount +1/+0 per creature you control
const CARD_SWITCH_ALL: u16 = 22; // L7D: switch P/T of all creatures
const CARD_SWITCH_BIG: u16 = 23; // L7D: switch P/T of creatures with power >= 3
const CARD_SET_FIVE_IF_SMALL: u16 = 25; // L7B: two parts, base 5/5 if power and toughness <= 2
const CARD_SET_PWR_ONE: u16 = 26; // L7B: base power 1

/// Resolution routine id for a layer-7c +2/+0 `CeRecord`.
const ROUTINE_PUMP_REC: u16 = 100;

/// Serialises the trial-count test against concurrent tests in this binary.
static TRIAL_LOCK: RwLock<()> = RwLock::new(());

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_BANNER: [Static; 1] = st(10);
const S_WAR_CHANT: [Static; 1] = st(11);
const S_ANTHEM: [Static; 1] = st(12);
const S_SET_THREE: [Static; 1] = st(13);
const S_SET_FIVE_IF_BIG: [Static; 1] = st(14);
const S_SET_PWR_FOUR: [Static; 1] = st(15);
const S_SET_TGH_FIVE_IF_4: [Static; 1] = st(16);
const S_LOOP_UP: [Static; 1] = st(17);
const S_LOOP_DOWN: [Static; 1] = st(18);
const S_CHAIN_MID: [Static; 1] = st(19);
const S_CHAIN_TOP: [Static; 1] = st(20);
const S_COUNT_PUMP: [Static; 1] = st(21);
const S_SWITCH_ALL: [Static; 1] = st(22);
const S_SWITCH_BIG: [Static; 1] = st(23);
const S_SET_FIVE_IF_SMALL: [Static; 1] = [Static {
    routine: 25,
    parts: 2,
    zones: 0,
}];
const S_SET_PWR_ONE: [Static; 1] = st(26);
const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn part(lay: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        layer: lay,
        op,
        arg,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

fn power_filter(op_cmp: u8, value: i16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::POWER,
        cmp: op_cmp,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Prog {
    p_ge_3: pf::Filter,
    p_ge_4: pf::Filter,
    p_ge_5: pf::Filter,
    p_le_2: pf::Filter,
    p_small: pf::Filter,
}

impl Prog {
    fn new() -> Self {
        // Reads both power and toughness: `power <= 2 && toughness <= 2`.
        let mut p_small = power_filter(cmp::LE, 2);
        p_small.atoms[1] = Atom {
            kind: atom::TOUGHNESS,
            cmp: cmp::LE,
            value: 2,
            clauses: 0xff,
        };
        p_small.atoms_n = 2;
        Self {
            p_ge_3: power_filter(cmp::GE, 3),
            p_ge_4: power_filter(cmp::GE, 4),
            p_ge_5: power_filter(cmp::GE, 5),
            p_le_2: power_filter(cmp::LE, 2),
            p_small: p_small.with_reads(),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_BEAR => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
            CARD_BRUTE_UNIT => Face {
                types: CREATURE,
                power: 4,
                toughness: 4,
                name,
                ..Face::default()
            },
            CARD_TALL_UNIT => Face {
                types: CREATURE,
                power: 1,
                toughness: 4,
                name,
                ..Face::default()
            },
            CARD_ODD_UNIT => Face {
                types: CREATURE,
                power: 1,
                toughness: 2,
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

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_BANNER => &S_BANNER,
            CARD_WAR_CHANT => &S_WAR_CHANT,
            CARD_ANTHEM => &S_ANTHEM,
            CARD_SET_THREE => &S_SET_THREE,
            CARD_SET_FIVE_IF_BIG => &S_SET_FIVE_IF_BIG,
            CARD_SET_PWR_FOUR => &S_SET_PWR_FOUR,
            CARD_SET_TGH_FIVE_IF_4 => &S_SET_TGH_FIVE_IF_4,
            CARD_LOOP_UP => &S_LOOP_UP,
            CARD_LOOP_DOWN => &S_LOOP_DOWN,
            CARD_CHAIN_MID => &S_CHAIN_MID,
            CARD_CHAIN_TOP => &S_CHAIN_TOP,
            CARD_COUNT_PUMP => &S_COUNT_PUMP,
            CARD_SWITCH_ALL => &S_SWITCH_ALL,
            CARD_SWITCH_BIG => &S_SWITCH_BIG,
            CARD_SET_FIVE_IF_SMALL => &S_SET_FIVE_IF_SMALL,
            CARD_SET_PWR_ONE => &S_SET_PWR_ONE,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        // One effect, two layer-7b parts: base power 5 and base toughness 5.
        if routine == CARD_SET_FIVE_IF_SMALL {
            return Some(match i {
                0 => part(layer::L7B, Op::SetPower, 0, 5, 0, ALL_CREATURES),
                1 => part(layer::L7B, Op::SetToughness, 0, 0, 5, ALL_CREATURES),
                _ => return None,
            });
        }
        if i != 0 {
            return None;
        }
        let count_arg = u64::from(CREATURE) | (1u64 << 16);
        Some(match routine {
            10 => part(layer::L7C, Op::ModPt, 0, 0, 1, ALL_CREATURES),
            11 => part(layer::L7C, Op::ModPt, 0, 2, 0, ALL_CREATURES),
            12 => part(layer::L7C, Op::ModPt, 0, 1, 1, ALL_CREATURES),
            13 => part(layer::L7B, Op::SetPt, 0, 3, 3, ALL_CREATURES),
            14 => part(layer::L7B, Op::SetPt, 0, 5, 5, ALL_CREATURES),
            15 => part(layer::L7B, Op::SetPower, 0, 4, 0, ALL_CREATURES),
            16 => part(layer::L7B, Op::SetToughness, 0, 0, 5, ALL_CREATURES),
            17 => part(layer::L7C, Op::ModPt, 0, 3, 0, ALL_CREATURES),
            18 => part(layer::L7C, Op::ModPt, 0, -3, 0, ALL_CREATURES),
            19 => part(layer::L7C, Op::ModPt, 0, 0, 1, ALL_CREATURES),
            20 => part(layer::L7C, Op::ModPt, 0, 2, 0, ALL_CREATURES),
            21 => part(layer::L7C, Op::ModPtCount, count_arg, 1, 0, ALL_CREATURES),
            22 => part(layer::L7D, Op::Switch, 0, 0, 0, ALL_CREATURES),
            23 => part(layer::L7D, Op::Switch, 0, 0, 0, ALL_CREATURES),
            26 => part(layer::L7B, Op::SetPower, 0, 1, 0, ALL_CREATURES),
            ROUTINE_PUMP_REC => part(layer::L7C, Op::ModPt, 0, 2, 0, ALL_CREATURES),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        // Both parts of the multi-part effect read power and toughness.
        if routine == CARD_SET_FIVE_IF_SMALL {
            return (part <= 1).then_some(&self.p_small);
        }
        if part != 0 {
            return None;
        }
        match routine {
            10 | 14 | 20 | 23 => Some(&self.p_ge_3),
            16 | 18 => Some(&self.p_ge_4),
            17 => Some(&self.p_le_2),
            19 => Some(&self.p_ge_5),
            _ => None,
        }
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, prog: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, prog, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn add_plus_counters(g: &mut St, d: &mut Dv, obj: u32, count: u32) {
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj)
        .with_c(1 | (count << 8));
    em::<NoJournal>(g, d, ev, &[]);
}

fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
    let mut rec = CeRecord {
        src,
        scope,
        routine,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    em::<NoJournal>(g, d, Event::new(K::CeAdd, 0), &words);
}

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

fn pt(d: &Dv, si: usize) -> (i16, i16) {
    let e = entry(d, si);
    (e.power, e.toughness)
}

fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = ChEntry::ZERO;
        let (mut x, mut y) = (
            chars::get(&d.view(), s).unwrap_or(z),
            chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

fn rebuilt_same(g: &St, d: &Dv, prog: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, prog, w);
    same(d, &full)
}

/// CR 613.8a, 613.4c: an older "creatures with power 3 or greater get +0/+1"
/// waits for a newer "creatures get +2/+0"; nothing allocates, rebuild matches,
/// and reverse timestamp order gives the same result.
#[test]
fn older_power_threshold_pump_waits_for_newer_pump() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BANNER, 0); // older: power >= 3 gets +0/+1
    create(&mut g, &mut d, 2, CARD_WAR_CHANT, 0); // newer: +2/+0
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (3, 2),
        "613.8a: older Banner waits for newer War Chant"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // Reverse timestamp order: War Chant older, Brute Banner newer.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_WAR_CHANT, 0); // older
    create(&mut g2, &mut d2, 2, CARD_BANNER, 0); // newer
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(pt(&d2, 0), (3, 2));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.4: across sublayers (7b set P/T vs 7c power-filtered modify) there
/// is no dependency: sublayer 7b always applies before 7c whatever the
/// timestamps, `PT_REACHED` stays clear, and zero trials run.
#[test]
fn across_sublayers_there_is_no_dependency_613_4() {
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // Older 7c power>=3 (+0/+1) and newer 7b set 3/3: 7b runs first -> 3/4.
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    create(&mut g1, &mut d1, 0, CARD_BEAR, 0);
    create(&mut g1, &mut d1, 1, CARD_BANNER, 0); // older, 7c
    create(&mut g1, &mut d1, 2, CARD_SET_THREE, 0); // newer, 7b
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g1, &mut d1, &prog, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "cross-sublayer pair must run zero trials"
    );
    assert_eq!(special(&d1) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d1, 0), (3, 4));
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // Older 7b set 3/3 and newer 7c power>=3 (+0/+1): same 3/4.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_SET_THREE, 0); // older, 7b
    create(&mut g2, &mut d2, 2, CARD_BANNER, 0); // newer, 7c
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(special(&d2) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d2, 0), (3, 4));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.8a, 613.4b: within sublayer 7b, an older `SetToughness` filtered on
/// power >= 4 waits for a newer `SetPower 4`.
#[test]
fn within_sublayer_7b_set_toughness_waits_for_set_power() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_TGH_FIVE_IF_4, 0); // older 7b: power >= 4 -> t=5
    create(&mut g, &mut d, 2, CARD_SET_PWR_FOUR, 0); // newer 7b: p=4
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(pt(&d, 0), (4, 5));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 613.4d: within sublayer 7d, `Switch` inside the trial swaps the
/// stack copies: an older `Switch` on power >= 3 waits for a newer `Switch` on
/// all creatures, so a 1/4 swaps to 4/1 and then back to 1/4.
#[test]
fn within_sublayer_7d_switch_trial_swaps_copies() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_TALL_UNIT, 0); // 1/4
    create(&mut g, &mut d, 1, CARD_SWITCH_BIG, 0); // older 7d: switch if power >= 3
    create(&mut g, &mut d, 2, CARD_SWITCH_ALL, 0); // newer 7d: switch all creatures
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (1, 4),
        "613.8a: newer Switch yields 4/1, then older power>=3 Switch swaps back to 1/4"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8b: two 7c effects each moving a creature into the other's scope
/// form a dependency loop and fall back to timestamp order in both orders.
#[test]
fn a_layer_seven_loop_falls_back_to_timestamp_order() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // Order 1: LoopUp (older: power<=2 -> +3/+0) then LoopDown (newer: power>=4 -> -3/+0).
    // LoopUp raises 1/1 -> 4/1; LoopDown drops both 4/1 -> 1/1 and 4/4 -> 1/4.
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    create(&mut g1, &mut d1, 0, CARD_BEAR, 0); // 1/1
    create(&mut g1, &mut d1, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g1, &mut d1, 2, CARD_LOOP_UP, 0); // older
    create(&mut g1, &mut d1, 3, CARD_LOOP_DOWN, 0); // newer
    pull_all(&g1, &mut d1, &prog, &mut w);
    assert_eq!(pt(&d1, 0), (1, 1));
    assert_eq!(pt(&d1, 1), (1, 4));
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // Order 2: LoopDown (older) then LoopUp (newer).
    // LoopDown drops 4/4 -> 1/4; LoopUp raises both 1/1 -> 4/1 and 1/4 -> 4/4.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0); // 1/1
    create(&mut g2, &mut d2, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g2, &mut d2, 2, CARD_LOOP_DOWN, 0); // older
    create(&mut g2, &mut d2, 3, CARD_LOOP_UP, 0); // newer
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(pt(&d2, 0), (4, 1));
    assert_eq!(pt(&d2, 1), (4, 4));
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// CR 613.8c: waits re-evaluate after each application. War Chant (oldest:
/// +2/+0), ChainMid (middle: power >= 5 -> +0/+1), ChainTop (newest: power >= 3
/// -> +2/+0). At step 1, ChainTop does not reach the 1/1 bear yet so ChainMid
/// does not wait for it; War Chant applies first (bear -> 3/1), after which
/// ChainTop reaches the bear and ChainMid waits for ChainTop -> 5/2.
#[test]
fn waits_are_reevaluated_after_each_application_613_8c() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_WAR_CHANT, 0); // oldest: +2/+0
    create(&mut g, &mut d, 2, CARD_CHAIN_MID, 0); // middle: power >= 5 -> +0/+1
    create(&mut g, &mut d, 3, CARD_CHAIN_TOP, 0); // newest: power >= 3 -> +2/+0
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(
        pt(&d, 0),
        (5, 2),
        "613.8c: after War Chant applies, ChainMid waits for ChainTop"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// Without a dependent pair (`PT_REACHED` clear), `walk_layers` takes the plain
/// loop and runs zero trials. Adding a power-reading consumer beside a writer
/// sets `PT_REACHED` and runs trials.
#[test]
fn a_game_without_pt_reach_takes_the_plain_loop() {
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_WAR_CHANT, 0); // +2/+0
    create(&mut g, &mut d, 2, CARD_ANTHEM, 0); // +1/+1
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "plain loop must run no trial when PT_REACHED is clear"
    );
    assert_eq!(special(&d) & SP_PT_REACHED, 0);
    assert_eq!(pt(&d, 0), (4, 2));

    // Adding a power-filtered consumer sets PT_REACHED and runs trials.
    create(&mut g, &mut d, 3, CARD_BANNER, 0);
    #[cfg(debug_assertions)]
    let before_dep = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    #[cfg(debug_assertions)]
    assert!(
        chars::trial_count() > before_dep,
        "dependent pair must run trial"
    );
    assert_eq!(pt(&d, 0), (4, 3));
}

/// `Op::ModPtCount` counts objects by types (fixed by layer 4), so it is a
/// producer of power in layer 7c: an older power-threshold static waits for it.
#[test]
fn mod_pt_count_is_a_provider_of_power_in_7c() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BEAR, 0); // 1/1 (2 creatures -> +2/+0)
    create(&mut g, &mut d, 2, CARD_BANNER, 0); // older: power >= 3 -> +0/+1
    create(&mut g, &mut d, 3, CARD_COUNT_PUMP, 0); // newer: ModPtCount +1/+0 per creature
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(
        pt(&d, 0),
        (3, 2),
        "613.8a: older Banner waits for newer ModPtCount"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// A newer layer-7c resolution record (`CeRecord`, +2/+0 to the bear) is a
/// provider for an older power-filtered static.
#[test]
fn resolution_pump_record_is_a_provider_for_older_static() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_BANNER, 0); // older static: power >= 3 -> +0/+1
    add_record(&mut g, &mut d, bear, bear, ROUTINE_PUMP_REC, 0); // newer record: +2/+0
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_PT_REACHED, SP_PT_REACHED);
    assert_eq!(pt(&d, 0), (3, 2));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// Pins the existing counter timing (`counter_pt` runs after the sublayer 7c
/// entry loop):
/// - A 7c power-reading filter (Brute Banner, power >= 3 -> +0/+1) does NOT see
///   `+1/+1` counters on the creature: a 1/1 with two `+1/+1` counters misses
///   the 7c filter and ends up 3/3 (not 3/4).
/// - A 7d power-reading filter (`Switch`, power >= 3) runs after `counter_pt`
///   and DOES see `+1/+1` counters: a 1/2 with two `+1/+1` counters becomes 3/4
///   at the end of 7c, then switches in 7d to 4/3.
#[test]
fn counters_apply_after_7c_entries_pinned() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    // 7c filter does not see +1/+1 counters (even with PT_REACHED active).
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    let bear = create(&mut g1, &mut d1, 0, CARD_BEAR, 0); // 1/1
    add_plus_counters(&mut g1, &mut d1, bear, 2); // +2/+2 in counter_pt
    create(&mut g1, &mut d1, 1, CARD_BANNER, 0); // 7c: power >= 3 -> +0/+1
    pull_all(&g1, &mut d1, &prog, &mut w);
    assert_eq!(
        pt(&d1, 0),
        (3, 3),
        "counter_pt runs after 7c entries, so 7c power filter does not see +1/+1 counters"
    );
    assert!(rebuilt_same(&g1, &d1, &prog, &mut w));

    // 7d filter runs after counter_pt and sees +1/+1 counters.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    let odd = create(&mut g2, &mut d2, 0, CARD_ODD_UNIT, 0); // 1/2
    add_plus_counters(&mut g2, &mut d2, odd, 2); // 3/4 after counter_pt
    create(&mut g2, &mut d2, 1, CARD_SWITCH_BIG, 0); // 7d: switch if power >= 3
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(
        pt(&d2, 0),
        (4, 3),
        "7d runs after counter_pt, so 7d power filter sees +1/+1 counters"
    );
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// An incremental refresh that dirties only a 4/4 still observes a 7b
/// dependency caused by a 1/1 on the board (whose membership in "power >= 3 ->
/// 5/5" changes under "all -> 3/3") and matches a full rebuild.
#[test]
fn incremental_refresh_matches_rebuild_across_cluster() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1: moves into older's scope after newer
    let brute = create(&mut g, &mut d, 1, CARD_BRUTE_UNIT, 0); // 4/4
    create(&mut g, &mut d, 2, CARD_SET_FIVE_IF_BIG, 0); // older 7b: power >= 3 -> 5/5
    create(&mut g, &mut d, 3, CARD_SET_THREE, 0); // newer 7b: all -> 3/3
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(pt(&d, 0), (5, 5));
    assert_eq!(pt(&d, 1), (5, 5));

    // Dirty only the 4/4 with a +1/+1 counter.
    add_plus_counters(&mut g, &mut d, brute, 1);
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(pt(&d, 1), (6, 6));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 613.6, 613.7: parts of one multi-part effect never depend on each
/// other. An older multi-part 7b static (base 5/5 for a creature with power and
/// toughness 2 or less) and a newer single-part 7b static (base power 1) apply
/// in timestamp order: 5/5, then power 1. A spurious cycle between the two parts
/// lets the newer static jump ahead and ends 5/5.
#[test]
fn multi_part_layer7_effect_does_not_depend_on_itself() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0); // 1/1
    create(&mut g, &mut d, 1, CARD_SET_FIVE_IF_SMALL, 0); // older, two 7b parts
    create(&mut g, &mut d, 2, CARD_SET_PWR_ONE, 0); // newer 7b: base power 1
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        pt(&d, 0),
        (1, 5),
        "613.6: one multi-part effect (5/5), then base power 1"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // A lone multi-part 7b static is no pair: `PT_REACHED` stays clear.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_SET_FIVE_IF_SMALL, 0);
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(special(&d2) & SP_PT_REACHED, 0, "613.6: not a pair");
    assert_eq!(pt(&d2, 0), (5, 5));
}

/// More than 32 trial copies returns a counted capacity stall.
#[test]
fn more_than_thirty_two_trial_copies_returns_capacity_error() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    for i in 0..33u32 {
        create(&mut g, &mut d, i, CARD_BEAR, 0);
    }
    create(&mut g, &mut d, 33, CARD_BANNER, 0);
    create(&mut g, &mut d, 34, CARD_WAR_CHANT, 0);
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}

/// More than 32 layer-7c entries in one dependency run returns a counted
/// capacity stall.
#[test]
fn more_than_thirty_two_layer_seven_entries_returns_capacity_error() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0);
    create(&mut g, &mut d, 1, CARD_BANNER, 0);
    for i in 0..32u32 {
        create(&mut g, &mut d, 2 + i, CARD_WAR_CHANT, 0);
    }
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}
