//! Shared board for the layer-6 keyword-dependency tests: a flyer, a bear, a
//! lord that reads keywords, a keyword strip and a keyword grant, stand-in
//! cards only (CR 613.8a, 613.8b).

// Each includer uses a part of this board.
#![allow(dead_code)]

use std::sync::RwLock;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::{Event, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `ABILITY_REACHED` bit (06 "Header bits").
pub const SPECIAL_AT: usize = 8;
pub const SP_ABILITY_REACHED: u32 = 1 << 16;

pub const CARD_BEAR: u16 = 1; // 2/2
pub const CARD_FLYER: u16 = 2; // 2/2 flying
pub const CARD_LORD: u16 = 3; // 2/2: other creatures you control with flying have indestructible
pub const CARD_GIVER: u16 = 4; // enchantment: creatures you control have flying
pub const CARD_TAKER: u16 = 5; // enchantment: creatures you control lose flying
pub const CARD_X_LOOP: u16 = 6; // enchantment: creatures with flying have trample
pub const CARD_Y_LOOP: u16 = 7; // enchantment: creatures with trample have flying
pub const CARD_TRAMPLER: u16 = 8; // 2/2 trample
pub const CARD_STRIP: u16 = 9; // enchantment: creatures you control lose indestructible

pub static TRIAL_LOCK: RwLock<()> = RwLock::new(());

pub const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

pub const OTHER_YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};
pub const ALL_YOURS: Filter = Filter {
    ctl: Rel::You,
    other: false,
    ..OTHER_YOURS
};
pub const ALL_CREATURES: Filter = Filter {
    ctl: Rel::Any,
    other: false,
    ..OTHER_YOURS
};

pub const fn part(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

pub fn has_keyword(k: u64) -> pf::Filter {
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

pub struct Prog {
    flying: pf::Filter,
    trample: pf::Filter,
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        let creature = |keywords| Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            keywords,
            name,
            ..Face::default()
        };
        match card {
            CARD_FLYER => creature(kw::FLYING),
            CARD_TRAMPLER => creature(kw::TRAMPLE),
            CARD_BEAR | CARD_LORD => creature(0),
            _ => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        const S_LORD: [Static; 1] = st1(10);
        const S_GIVER: [Static; 1] = st1(11);
        const S_TAKER: [Static; 1] = st1(12);
        const S_X: [Static; 1] = st1(13);
        const S_Y: [Static; 1] = st1(14);
        const S_STRIP: [Static; 1] = st1(15);
        match card {
            CARD_LORD => &S_LORD,
            CARD_GIVER => &S_GIVER,
            CARD_TAKER => &S_TAKER,
            CARD_X_LOOP => &S_X,
            CARD_Y_LOOP => &S_Y,
            CARD_STRIP => &S_STRIP,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            10 => part(Op::AddKeywords, kw::INDESTRUCTIBLE, OTHER_YOURS),
            11 => part(Op::AddKeywords, kw::FLYING, ALL_YOURS),
            12 => part(Op::RemoveKeywords, kw::FLYING, ALL_YOURS),
            13 => part(Op::AddKeywords, kw::TRAMPLE, ALL_CREATURES),
            14 => part(Op::AddKeywords, kw::FLYING, ALL_CREATURES),
            15 => part(Op::RemoveKeywords, kw::INDESTRUCTIBLE, ALL_YOURS),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        match (routine, part) {
            (10 | 13, 0) => Some(&self.flying),
            (14, 0) => Some(&self.trample),
            _ => None,
        }
    }
}

pub fn prog() -> Prog {
    Prog {
        flying: has_keyword(kw::FLYING),
        trample: has_keyword(kw::TRAMPLE),
    }
}

pub const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

pub fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, &[]) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

pub fn pull_all(g: &St, d: &mut Dv, p: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, p, w, v).expect("pull");
    }
}

pub fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16) {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card));
    em::<NoJournal>(g, d, ev);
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

pub fn same(d: &Dv, full: &Dv) -> bool {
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

pub fn rebuilt_same(g: &St, d: &Dv, p: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, p, w);
    same(d, &full)
}

pub fn board(cards: &[u16], p: &Prog, w: &mut Scratch) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (i, c) in cards.iter().enumerate() {
        create(&mut g, &mut d, i as u32, *c);
    }
    pull_all(&g, &mut d, p, w);
    (g, d)
}

/// Add one +1/+1 counter to the object in `slot` (a one-slot change).
pub fn add_counter(g: &mut St, d: &mut Dv, slot: usize) {
    let x = ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
    .to_u32();
    let ev = Event::new(gx_state::event::EventKind::AddCounters, 0)
        .with_seat(gx_state::event::SEAT_NONE)
        .with_a(x)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(g, d, ev);
}

/// Flyer X (slot 0, printed flying), bear Y (slot 1), lord A (ts 3: other
/// creatures you control with flying have indestructible), strip C (ts 4:
/// creatures you control lose indestructible), giver B (ts 5: creatures you
/// control have flying).
pub const BOARD: [u16; 5] = [CARD_FLYER, CARD_BEAR, CARD_LORD, CARD_STRIP, CARD_GIVER];
