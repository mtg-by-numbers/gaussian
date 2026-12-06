//! Test program and helpers for `layer7_dependency`.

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
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `PT_REACHED` bit (06 "Header bits").
pub const SPECIAL_AT: usize = 8;
pub const SP_PT_REACHED: u32 = 1 << 18;

/// Card ids (named without card-type words).
pub const CARD_BEAR: u16 = 1; // 1/1
pub const CARD_BRUTE_UNIT: u16 = 2; // 4/4
pub const CARD_TALL_UNIT: u16 = 3; // 1/4
pub const CARD_ODD_UNIT: u16 = 4; // 1/2
pub const CARD_BANNER: u16 = 10; // L7C: creatures with power >= 3 get +0/+1
pub const CARD_WAR_CHANT: u16 = 11; // L7C: creatures get +2/+0
pub const CARD_ANTHEM: u16 = 12; // L7C: creatures get +1/+1
pub const CARD_SET_THREE: u16 = 13; // L7B: creatures have base P/T 3/3
pub const CARD_SET_FIVE_IF_BIG: u16 = 14; // L7B: creatures with power >= 3 have base P/T 5/5
pub const CARD_SET_PWR_FOUR: u16 = 15; // L7B: creatures have base power 4
pub const CARD_SET_TGH_FIVE_IF_4: u16 = 16; // L7B: creatures with power >= 4 have base toughness 5
pub const CARD_LOOP_UP: u16 = 17; // L7C: creatures with power <= 2 get +3/+0
pub const CARD_LOOP_DOWN: u16 = 18; // L7C: creatures with power >= 4 get -3/+0
pub const CARD_CHAIN_MID: u16 = 19; // L7C: creatures with power >= 5 get +0/+1
pub const CARD_CHAIN_TOP: u16 = 20; // L7C: creatures with power >= 3 get +2/+0
pub const CARD_COUNT_PUMP: u16 = 21; // L7C: ModPtCount +1/+0 per creature you control
pub const CARD_SWITCH_ALL: u16 = 22; // L7D: switch P/T of all creatures
pub const CARD_SWITCH_BIG: u16 = 23; // L7D: switch P/T of creatures with power >= 3
pub const CARD_SET_FIVE_IF_SMALL: u16 = 25; // L7B: two parts, base 5/5 if power and toughness <= 2
pub const CARD_SET_PWR_ONE: u16 = 26; // L7B: base power 1
pub const CARD_SET_TGH_ONE_IF_4: u16 = 27; // L7B: creatures with power >= 4 have base toughness 1
pub const CARD_SET_FIVE_TWO_PARTS: u16 = 28; // L7B: two parts, SetPower(5) + SetToughness(5)
pub const CARD_SET_TWO_IF_BIG_PT: u16 = 29; // L7B: creatures with power >= 4 && toughness >= 4 have base P/T 2/2

/// Resolution routine id for a layer-7c +2/+0 `CeRecord`.
pub const ROUTINE_PUMP_REC: u16 = 100;

/// Serialises the trial-count test against concurrent tests in this binary.
pub static TRIAL_LOCK: RwLock<()> = RwLock::new(());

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
const S_SET_TGH_ONE_IF_4: [Static; 1] = st(27);
const S_SET_FIVE_TWO_PARTS: [Static; 1] = [Static {
    routine: 28,
    parts: 2,
    zones: 0,
}];
const S_SET_TWO_IF_BIG_PT: [Static; 1] = st(29);

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn part(lay: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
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

pub struct Prog {
    p_ge_3: pf::Filter,
    p_ge_4: pf::Filter,
    p_ge_5: pf::Filter,
    p_le_2: pf::Filter,
    p_small: pf::Filter,
    pt_ge_4: pf::Filter,
}

impl Prog {
    pub fn new() -> Self {
        // Reads both power and toughness: `power <= 2 && toughness <= 2`.
        let mut p_small = power_filter(cmp::LE, 2);
        p_small.atoms[1] = Atom {
            kind: atom::TOUGHNESS,
            cmp: cmp::LE,
            value: 2,
            clauses: 0xff,
        };
        p_small.atoms_n = 2;

        // Reads both power and toughness: `power >= 4 && toughness >= 4`.
        let mut pt_ge_4 = power_filter(cmp::GE, 4);
        pt_ge_4.atoms[1] = Atom {
            kind: atom::TOUGHNESS,
            cmp: cmp::GE,
            value: 4,
            clauses: 0xff,
        };
        pt_ge_4.atoms_n = 2;

        Self {
            p_ge_3: power_filter(cmp::GE, 3),
            p_ge_4: power_filter(cmp::GE, 4),
            p_ge_5: power_filter(cmp::GE, 5),
            p_le_2: power_filter(cmp::LE, 2),
            p_small: p_small.with_reads(),
            pt_ge_4: pt_ge_4.with_reads(),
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
            CARD_SET_TGH_ONE_IF_4 => &S_SET_TGH_ONE_IF_4,
            CARD_SET_FIVE_TWO_PARTS => &S_SET_FIVE_TWO_PARTS,
            CARD_SET_TWO_IF_BIG_PT => &S_SET_TWO_IF_BIG_PT,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        // One effect, two layer-7b parts: base power 5 and base toughness 5.
        if matches!(routine, CARD_SET_FIVE_IF_SMALL | CARD_SET_FIVE_TWO_PARTS) {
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
            27 => part(layer::L7B, Op::SetToughness, 0, 0, 1, ALL_CREATURES),
            29 => part(layer::L7B, Op::SetPt, 0, 2, 2, ALL_CREATURES),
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
            16 | 18 | 27 => Some(&self.p_ge_4),
            17 => Some(&self.p_le_2),
            19 => Some(&self.p_ge_5),
            29 => Some(&self.pt_ge_4),
            _ => None,
        }
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

pub fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

pub fn pull_all(g: &St, d: &mut Dv, prog: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, prog, w, v).expect("pull");
    }
}

pub fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

pub fn add_plus_counters(g: &mut St, d: &mut Dv, obj: u32, count: u32) {
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj)
        .with_c(1 | (count << 8));
    em::<NoJournal>(g, d, ev, &[]);
}

pub fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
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

pub fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

pub fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

pub fn pt(d: &Dv, si: usize) -> (i16, i16) {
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

pub fn rebuilt_same(g: &St, d: &Dv, prog: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, prog, w);
    same(d, &full)
}
