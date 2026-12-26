//! Adversarial review probes for granted static abilities in the layer system
//! (CR 604.2, 611.2a, 611.3a, 611.3b, 613.1b, 613.1f, 613.2a, 613.4c, 613.6,
//! 613.7a, 613.7c, 613.7e, 613.8a, 613.8b, 613.8c, 122.1b, 301.5d, 707.2, 800.4a).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_prog::filter::{Atom, Clause, Filter as ProgFilter, atom, cmp, patch, sig};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, chars_field as cf, counter, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, GrantedStatic, Op, Part, Program, Rel, Static, attach, copy_val, layer,
    static_cond,
};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};

mod id {
    pub const C_PLAIN: u16 = 1; // 2/2 creature
    pub const C_FLY_TRAMPLE: u16 = 2; // 2/2 creature with flying, trample
    pub const C_EQUIP: u16 = 3; // artifact equipment
    pub const C_SHIELD_ENCH: u16 = 4; // enchantment: other creatures you control with flying have indestructible
    pub const C_GRANTER_CR: u16 = 5; // 2/2 creature: other creatures you control have "this has flying"
    pub const C_HUSH_AURA: u16 = 6; // aura: enchanted creature loses all abilities
    pub const C_AURA_GRANT_HUSH: u16 = 7; // aura: enchanted creature has "other creatures lose all abilities"
    pub const C_AURA_FLY_LOSE_TRAMPLE: u16 = 8; // aura: enchanted permanent has "creatures with flying lose trample"
    pub const C_AURA_TRAMPLE_LOSE_FLY: u16 = 9; // aura: enchanted permanent has "creatures with trample lose flying"
    pub const C_PRINTED_FLY_LOSE_TRAMPLE: u16 = 10; // enchantment: creatures with flying lose trample
    pub const C_PRINTED_TRAMPLE_LOSE_FLY: u16 = 11; // enchantment: creatures with trample lose flying
    pub const C_GIVE_TRAMPLE: u16 = 12; // enchantment: creatures have trample
    pub const C_AURA_GRANT_SHIELD: u16 = 13; // aura: enchanted permanent has "other creatures you control with flying have indestructible"
    pub const C_LOSE_INDESTRUCTIBLE: u16 = 14; // enchantment: creatures lose indestructible
    pub const C_GRANT_BY_FLY: u16 = 15; // enchantment: creatures you control with flying have "this has vigilance"
    pub const C_AURA_GRANT_LOSE_FLY: u16 = 16; // aura: enchanted creature has "this loses flying"
    pub const C_STEAL_AURA: u16 = 17; // aura: L2 you control enchanted permanent
    pub const C_STEAL_ENCH_S2: u16 = 18; // enchantment: L2 seat 2 controls enchantments
    pub const C_AURA_GRANT_L2_CTRL: u16 = 19; // aura: enchanted permanent has L2 "you control all creatures"
    pub const C_AURA_TURN_FLY: u16 = 20; // aura: enchanted creature has "during your turn, this has flying"
    pub const C_AURA_EQ_FLY: u16 = 21; // aura: enchanted equipment has "equipped creature has flying"
    pub const C_SIZE_READ: u16 = 22; // enchantment: L7c creatures with power >= 3 get +0/+1
    pub const C_NEST4_FLY: u16 = 23; // aura: 4-deep grant to L6 flying
    pub const C_NEST4_PUMP: u16 = 24; // aura: 4-deep grant to L7c +2/+2
    pub const C_GIVE_FLY: u16 = 25; // enchantment: creatures have flying
    pub const C_AURA_GRANT_SIZE_READ: u16 = 26; // aura: enchanted permanent has L7c "creatures with power >= 3 get +0/+1"
    pub const C_PUMP_2_0: u16 = 27; // enchantment: L7c creatures get +2/+0
    pub const C_SELF_HUSH_GRANTER: u16 = 28; // creature with 2 statics (same ts): L6 other creatures flying + L6 grant self RemoveAll
    pub const C_CR_GRANT_HUSH: u16 = 29; // creature: other creatures you control have "other creatures lose all abilities"
    pub const C_AURA_GRANT_YOUR_FLY: u16 = 30; // aura: enchanted permanent has "other creatures you control have flying"
    pub const C_STEAL_ENCH_S0: u16 = 31; // enchantment: L2 seat 0 controls enchantments
    pub const C_GLOBAL_GRANT_HUSH: u16 = 32; // enchantment: all creatures have "other creatures lose all abilities"
    pub const C_DUAL_STATIC: u16 = 33; // creature with 2 statics (same ts): shield (reads flying) + grant other yours flying
    pub const C_VIGIL_ENCH: u16 = 34; // enchantment: L6 creatures have vigilance (for wide >32 L6 runs)

    pub const REC_GRANT_FLY: u16 = 60;
    pub const REC_COPY: u16 = 61;

    pub const R_SELF_FLY: u16 = 100;
    pub const R_OTHER_HUSH: u16 = 101;
    pub const R_FLY_LOSE_TRAMPLE: u16 = 102;
    pub const R_TRAMPLE_LOSE_FLY: u16 = 103;
    pub const R_GRANTED_SHIELD: u16 = 104;
    pub const R_SELF_VIGIL: u16 = 105;
    pub const R_SELF_LOSE_FLY: u16 = 106;
    pub const R_L2_CTRL_ALL: u16 = 107;
    pub const R_TURN_FLY: u16 = 108;
    pub const R_EQ_FLY: u16 = 109;
    pub const R_NEST_F1: u16 = 110;
    pub const R_NEST_F2: u16 = 111;
    pub const R_NEST_F3: u16 = 112;
    pub const R_SELF_PUMP: u16 = 113;
    pub const R_NEST_P1: u16 = 114;
    pub const R_NEST_P2: u16 = 115;
    pub const R_NEST_P3: u16 = 116;
    pub const R_GRANTED_SIZE_READ: u16 = 117;
    pub const R_SELF_HUSH: u16 = 118;
    pub const R_OTHER_YOUR_FLY: u16 = 119;
    pub const R_SELF_HUSH_STATIC0: u16 = 120;
    pub const R_SELF_HUSH_STATIC1: u16 = 121;
    pub const R_DUAL_STATIC0: u16 = 122;
    pub const R_DUAL_STATIC1: u16 = 123;
}
use id::*;

const ST: [[Static; 1]; 35] = {
    let mut a = [[Static {
        routine: 0,
        parts: 1,
        zones: 0,
    }]; 35];
    let mut i = 0;
    while i < 35 {
        a[i][0].routine = i as u16;
        i += 1;
    }
    a
};
const ST_SELF_HUSH_GRANTER: [Static; 2] = [
    Static {
        routine: R_SELF_HUSH_STATIC0,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: R_SELF_HUSH_STATIC1,
        parts: 1,
        zones: 0,
    },
];
const ST_DUAL_STATIC: [Static; 2] = [
    Static {
        routine: R_DUAL_STATIC0,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: R_DUAL_STATIC1,
        parts: 1,
        zones: 0,
    },
];

const fn kw_filter(k: u64) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    let b = 1u128 << (sig::KEYWORDS + k.trailing_zeros());
    f.clauses[0] = Clause {
        mask: b,
        want: b,
        patch: patch::NONE,
    };
    f.n = 1;
    f.chars_reads = cf::CHARS_ABILITIES;
    f
}

const FLY_F: ProgFilter = kw_filter(kw::FLYING);
const TRAMPLE_F: ProgFilter = kw_filter(kw::TRAMPLE);
const POW3_F: ProgFilter = {
    let mut f = ProgFilter::ANY;
    f.atoms[0] = Atom {
        kind: atom::POWER,
        cmp: cmp::GE,
        value: 3,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.chars_reads = cf::CHARS_PT;
    f
};

const ALL_CR: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};
const OTHER_CR: Filter = Filter {
    other: true,
    ..ALL_CR
};
const YOUR_CR: Filter = Filter {
    ctl: Rel::You,
    ..ALL_CR
};
const OTHER_YOUR_CR: Filter = Filter {
    ctl: Rel::You,
    other: true,
    ..ALL_CR
};
const ALL_ENCH: Filter = Filter {
    self_only: false,
    types_any: ENCHANTMENT,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn mk(lay: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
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

struct Prog;

impl Program for Prog {
    fn face(&self, c: u16, _: u8) -> Face {
        let name = u32::from(c);
        match c {
            C_PLAIN | C_GRANTER_CR | C_SELF_HUSH_GRANTER | C_CR_GRANT_HUSH | C_DUAL_STATIC => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            C_FLY_TRAMPLE => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::FLYING | kw::TRAMPLE,
                name,
                ..Face::default()
            },
            C_EQUIP => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            C_HUSH_AURA
            | C_AURA_GRANT_HUSH
            | C_AURA_FLY_LOSE_TRAMPLE
            | C_AURA_TRAMPLE_LOSE_FLY
            | C_AURA_GRANT_SHIELD
            | C_AURA_GRANT_LOSE_FLY
            | C_STEAL_AURA
            | C_AURA_GRANT_L2_CTRL
            | C_AURA_TURN_FLY
            | C_AURA_EQ_FLY
            | C_NEST4_FLY
            | C_NEST4_PUMP
            | C_AURA_GRANT_SIZE_READ
            | C_AURA_GRANT_YOUR_FLY => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE | ARTIFACT,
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

    fn has_part_filters(&self) -> bool {
        true
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }

    fn statics(&self, c: u16, face: u8) -> &[Static] {
        if face != 0 {
            return &[];
        }
        match c {
            C_SELF_HUSH_GRANTER => &ST_SELF_HUSH_GRANTER,
            C_DUAL_STATIC => &ST_DUAL_STATIC,
            C_SHIELD_ENCH..=C_VIGIL_ENCH => &ST[c as usize],
            _ => &[],
        }
    }

    fn granted_static(&self, r: u16) -> Option<GrantedStatic<'_>> {
        Some(match r {
            R_SELF_FLY
            | R_OTHER_HUSH
            | R_FLY_LOSE_TRAMPLE
            | R_TRAMPLE_LOSE_FLY
            | R_GRANTED_SHIELD
            | R_SELF_VIGIL
            | R_SELF_LOSE_FLY
            | R_L2_CTRL_ALL
            | R_EQ_FLY
            | R_NEST_F1
            | R_NEST_F2
            | R_NEST_F3
            | R_SELF_PUMP
            | R_NEST_P1
            | R_NEST_P2
            | R_NEST_P3
            | R_GRANTED_SIZE_READ
            | R_SELF_HUSH
            | R_OTHER_YOUR_FLY => GrantedStatic::new(1, static_cond::NONE),
            R_TURN_FLY => GrantedStatic::new(1, static_cond::DURING_YOUR_TURN),
            _ => return None,
        })
    }

    fn part(&self, r: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let gs = |g: u16, f: Filter| mk(layer::L6, Op::GrantStatic, u64::from(g), 0, 0, f);
        Some(match r {
            C_SHIELD_ENCH => mk(layer::L6, Op::AddKeywords, kw::INDESTRUCTIBLE, 0, 0, OTHER_YOUR_CR),
            C_GRANTER_CR => gs(R_SELF_FLY, OTHER_YOUR_CR),
            C_HUSH_AURA => mk(layer::L6, Op::RemoveAll, 0, 0, 0, Filter::ATTACHED),
            C_AURA_GRANT_HUSH => gs(R_OTHER_HUSH, Filter::ATTACHED),
            C_AURA_FLY_LOSE_TRAMPLE => gs(R_FLY_LOSE_TRAMPLE, Filter::ATTACHED),
            C_AURA_TRAMPLE_LOSE_FLY => gs(R_TRAMPLE_LOSE_FLY, Filter::ATTACHED),
            C_PRINTED_FLY_LOSE_TRAMPLE => mk(layer::L6, Op::RemoveKeywords, kw::TRAMPLE, 0, 0, ALL_CR),
            C_PRINTED_TRAMPLE_LOSE_FLY => mk(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, ALL_CR),
            C_GIVE_TRAMPLE => mk(layer::L6, Op::AddKeywords, kw::TRAMPLE, 0, 0, ALL_CR),
            C_AURA_GRANT_SHIELD => gs(R_GRANTED_SHIELD, Filter::ATTACHED),
            C_LOSE_INDESTRUCTIBLE => mk(layer::L6, Op::RemoveKeywords, kw::INDESTRUCTIBLE, 0, 0, ALL_CR),
            C_GRANT_BY_FLY => gs(R_SELF_VIGIL, YOUR_CR),
            C_AURA_GRANT_LOSE_FLY => gs(R_SELF_LOSE_FLY, Filter::ATTACHED),
            C_STEAL_AURA => mk(layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0, Filter::ATTACHED),
            C_STEAL_ENCH_S2 => mk(layer::L2, Op::Control, 2, 0, 0, ALL_ENCH),
            C_AURA_GRANT_L2_CTRL => gs(R_L2_CTRL_ALL, Filter::ATTACHED),
            C_AURA_TURN_FLY => gs(R_TURN_FLY, Filter::ATTACHED),
            C_AURA_EQ_FLY => gs(R_EQ_FLY, Filter::ATTACHED),
            C_SIZE_READ => mk(layer::L7C, Op::ModPt, 0, 0, 1, ALL_CR),
            C_NEST4_FLY => gs(R_NEST_F3, Filter::ATTACHED),
            C_NEST4_PUMP => gs(R_NEST_P3, Filter::ATTACHED),
            C_GIVE_FLY => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, ALL_CR),
            C_AURA_GRANT_SIZE_READ => gs(R_GRANTED_SIZE_READ, Filter::ATTACHED),
            C_PUMP_2_0 => mk(layer::L7C, Op::ModPt, 0, 2, 0, ALL_CR),
            C_CR_GRANT_HUSH => gs(R_OTHER_HUSH, OTHER_YOUR_CR),
            C_AURA_GRANT_YOUR_FLY => gs(R_OTHER_YOUR_FLY, Filter::ATTACHED),
            C_STEAL_ENCH_S0 => mk(layer::L2, Op::Control, 0, 0, 0, ALL_ENCH),
            C_GLOBAL_GRANT_HUSH => gs(R_OTHER_HUSH, ALL_CR),
            C_VIGIL_ENCH => mk(layer::L6, Op::AddKeywords, kw::VIGILANCE, 0, 0, ALL_CR),
            R_SELF_HUSH_STATIC0 => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, OTHER_CR),
            R_SELF_HUSH_STATIC1 => gs(R_SELF_HUSH, Filter::SELF),
            R_DUAL_STATIC0 => mk(layer::L6, Op::AddKeywords, kw::INDESTRUCTIBLE, 0, 0, OTHER_YOUR_CR),
            R_DUAL_STATIC1 => gs(R_SELF_FLY, OTHER_YOUR_CR),
            R_GRANTED_SIZE_READ => mk(layer::L7C, Op::ModPt, 0, 0, 1, ALL_CR),
            R_SELF_HUSH => mk(layer::L6, Op::RemoveAll, 0, 0, 0, Filter::SELF),
            R_OTHER_YOUR_FLY => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, OTHER_YOUR_CR),
            REC_GRANT_FLY => gs(R_SELF_FLY, Filter::SELF),
            REC_COPY => mk(layer::L1A, Op::Copy, 0, 0, 0, Filter::SELF),
            R_SELF_FLY => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, Filter::SELF),
            R_OTHER_HUSH => mk(layer::L6, Op::RemoveAll, 0, 0, 0, OTHER_CR),
            R_FLY_LOSE_TRAMPLE => mk(layer::L6, Op::RemoveKeywords, kw::TRAMPLE, 0, 0, ALL_CR),
            R_TRAMPLE_LOSE_FLY => mk(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, ALL_CR),
            R_GRANTED_SHIELD => mk(layer::L6, Op::AddKeywords, kw::INDESTRUCTIBLE, 0, 0, OTHER_YOUR_CR),
            R_SELF_VIGIL => mk(layer::L6, Op::AddKeywords, kw::VIGILANCE, 0, 0, Filter::SELF),
            R_SELF_LOSE_FLY => mk(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, Filter::SELF),
            R_L2_CTRL_ALL => mk(layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0, ALL_CR),
            R_TURN_FLY => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, Filter::SELF),
            R_EQ_FLY => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, Filter::ATTACHED),
            R_NEST_F3 => gs(R_NEST_F2, Filter::SELF),
            R_NEST_F2 => gs(R_NEST_F1, Filter::SELF),
            R_NEST_F1 => gs(R_SELF_FLY, Filter::SELF),
            R_SELF_PUMP => mk(layer::L7C, Op::ModPt, 0, 2, 2, Filter::SELF),
            R_NEST_P3 => gs(R_NEST_P2, Filter::SELF),
            R_NEST_P2 => gs(R_NEST_P1, Filter::SELF),
            R_NEST_P1 => gs(R_SELF_PUMP, Filter::SELF),
            _ => return None,
        })
    }

    fn part_filter(&self, r: u16, i: u8) -> Option<&ProgFilter> {
        if i != 0 {
            return None;
        }
        match r {
            C_SHIELD_ENCH
            | C_PRINTED_FLY_LOSE_TRAMPLE
            | R_FLY_LOSE_TRAMPLE
            | R_GRANTED_SHIELD
            | C_GRANT_BY_FLY
            | R_DUAL_STATIC0 => Some(&FLY_F),
            C_PRINTED_TRAMPLE_LOSE_FLY | R_TRAMPLE_LOSE_FLY => Some(&TRAMPLE_F),
            C_SIZE_READ | R_GRANTED_SIZE_READ => Some(&POW3_F),
            _ => None,
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    next_slot: u32,
    next_ce: u32,
}

impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = N as u8;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
            next_slot: 0,
            next_ce: 0,
        }
    }

    fn em_j<J: Journal>(&mut self, ev: Event, p: &[u16]) {
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, p).expect("emit");
    }

    fn em(&mut self, ev: Event, p: &[u16]) {
        self.em_j::<NoJournal>(ev, p);
    }

    fn spawn(&mut self, card: u16, seat: u8) -> usize {
        let si = self.next_slot;
        self.next_slot += 1;
        let ev = Event::zone_move(0, si, pack_dest(zone::battlefield(N), Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.em(ev, &[]);
        si as usize
    }

    fn obj(&self, si: usize) -> u32 {
        self.g.obj(si as u16).expect("live obj").to_u32()
    }

    fn attach(&mut self, a: usize, h: usize) {
        self.em(Event::new(K::Attach, 0).with_a(self.obj(a)).with_b(self.obj(h)), &[]);
    }

    fn destroy<J: Journal>(&mut self, si: usize, owner: u8) {
        let ev = Event::zone_move(
            0,
            self.obj(si),
            pack_dest(zone::graveyard(usize::from(owner)), Pos::Bottom),
            Cause::Destroy,
        );
        self.em_j::<J>(ev, &[]);
    }

    fn add_kw_counter<J: Journal>(&mut self, si: usize, bit: u64) {
        let cid = counter::KEYWORD_FROM + bit.trailing_zeros() as u8;
        let ev = Event::new(K::AddCounters, 0)
            .with_seat(SEAT_NONE)
            .with_a(self.obj(si))
            .with_c(u32::from(cid) | (1 << 8));
        self.em_j::<J>(ev, &[]);
    }

    fn turn<J: Journal>(&mut self, seat: u8) {
        self.em_j::<J>(Event::new(K::TurnBegin, 0).with_seat(seat), &[]);
    }

    fn add_grant_rec<J: Journal>(&mut self, src: usize, target: usize, ctl: u8) -> u32 {
        let mut r = CeRecord {
            src: self.obj(src),
            scope: self.obj(target),
            routine: REC_GRANT_FLY,
            layer: layer::L6,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let k = self.next_ce;
        self.next_ce += 1;
        self.em_j::<J>(Event::new(K::CeAdd, 0).with_c(k), &p);
        k
    }

    fn add_copy_rec<J: Journal>(&mut self, target: usize, card: u16, ctl: u8) -> u32 {
        let obj = self.obj(target);
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: REC_COPY,
            layer: layer::L1A,
            regs: copy_val::to_regs(copy_val::pack(card, 0, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let k = self.next_ce;
        self.next_ce += 1;
        self.em_j::<J>(Event::new(K::CeAdd, 0).with_c(k), &p);
        k
    }

    fn pull(&mut self) -> Result<(), DeriveError> {
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).map(|_| ())
    }

    fn snapshot(&self) -> Vec<ChEntry> {
        (0..S)
            .map(|si| {
                let mut e = chars::get(&self.d.view(), si).unwrap_or(ChEntry::ZERO);
                (e.r#gen, e.changed) = (0, 0);
                e
            })
            .collect()
    }

    fn sync_eq_rebuild(&mut self) {
        for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
            derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v).expect("incremental pull");
        }
        let mut fresh = Box::new(Dv::ZERO);
        let mut sw = Box::new(Scratch::ZERO);
        for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
            derive::pull(&*self.g, &mut *fresh, &Prog, &mut *sw, v).expect("rebuild pull");
        }
        for si in 0..S {
            let mut inc = chars::get(&self.d.view(), si).unwrap_or(ChEntry::ZERO);
            let mut reb = chars::get(&fresh.view(), si).unwrap_or(ChEntry::ZERO);
            (inc.r#gen, inc.changed, reb.r#gen, reb.changed) = (0, 0, 0, 0);
            assert_eq!(inc, reb, "incremental != rebuild at slot {si}");
        }
        assert_eq!(self.d.ce_entries, fresh.ce_entries, "ce_entries incremental != rebuild");
        assert_eq!(self.d.chars_spill, fresh.chars_spill, "chars_spill incremental != rebuild");
        assert_eq!(self.d.sba_cand, fresh.sba_cand, "sba_cand incremental != rebuild");
        assert_eq!(self.d.trig_index, fresh.trig_index, "trig_index incremental != rebuild");
        assert_eq!(self.d.repl_index, fresh.repl_index, "repl_index incremental != rebuild");
        #[cfg(debug_assertions)]
        {
            let mut rfresh = Box::new(Dv::ZERO);
            let mut rsw = Box::new(Scratch::ZERO);
            chars::refmode::ON.store(true, core::sync::atomic::Ordering::Relaxed);
            chars::pull(&*self.g, &mut *rfresh, &Prog, &mut *rsw).expect("refmode pull");
            chars::refmode::ON.store(false, core::sync::atomic::Ordering::Relaxed);
            for si in 0..S {
                let mut inc = chars::get(&self.d.view(), si).unwrap_or(ChEntry::ZERO);
                let mut rfe = chars::get(&rfresh.view(), si).unwrap_or(ChEntry::ZERO);
                (inc.r#gen, inc.changed, rfe.r#gen, rfe.changed) = (0, 0, 0, 0);
                assert_eq!(inc, rfe, "normal != refmode at slot {si}");
            }
        }
    }

    fn with_undo(&mut self, mutate: impl FnOnce(&mut Self), check_mutated: impl FnOnce(&mut Self)) {
        self.sync_eq_rebuild();
        let before = self.snapshot();
        let mark = open_mark::<Undo, (), St>(&mut self.g, &()).expect("open mark");
        mutate(self);
        self.sync_eq_rebuild();
        check_mutated(self);
        rollback::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), mark, &mut [], &[])
            .expect("rollback");
        self.sync_eq_rebuild();
        assert_eq!(self.snapshot(), before, "undo did not restore view state");
    }

    fn kw(&self, si: usize, bit: u64) -> bool {
        chars::has(&chars::get(&self.d.view(), si).unwrap(), bit)
    }

    fn lost_all(&self, si: usize) -> bool {
        chars::get(&self.d.view(), si).unwrap().flags & ch_flag::LOST_ALL != 0
    }

    fn pt(&self, si: usize) -> (i16, i16) {
        let v = self.d.view();
        (chars::power(&v, si).unwrap(), chars::toughness(&v, si).unwrap())
    }
}

/// Probe 1: Granter loses its ability in layer 6 (printed RemoveAll AND granted RemoveAll).
/// CR 604.2, 613.1f, 613.8a: RemoveAll reaching the granter removes its static
/// ability before it applies, so it grants nothing and older keyword-reading
/// statics see no flying.
#[test]
fn p1_granter_loses_ability_in_layer6() {
    // 1a: printed RemoveAll on the creature-granter.
    let mut w = World::new();
    let plain = w.spawn(C_PLAIN, 0);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    let granter = w.spawn(C_GRANTER_CR, 0);
    w.sync_eq_rebuild();
    assert!(w.kw(plain, kw::FLYING | kw::INDESTRUCTIBLE));

    let hush = w.spawn(C_HUSH_AURA, 1);
    w.attach(hush, granter);
    w.with_undo(
        |w| w.destroy::<Undo>(hush, 1),
        |w| assert!(w.kw(plain, kw::FLYING | kw::INDESTRUCTIBLE)),
    );
    assert!(w.lost_all(granter));
    assert!(!w.kw(plain, kw::FLYING));
    assert!(!w.kw(plain, kw::INDESTRUCTIBLE));

    // 1b: a GRANTED RemoveAll strips the creature-granter in layer 6.
    let mut w2 = World::new();
    let plain2 = w2.spawn(C_PLAIN, 0);
    let _shield2 = w2.spawn(C_SHIELD_ENCH, 0);
    let granter2 = w2.spawn(C_GRANTER_CR, 0);
    let host = w2.spawn(C_PLAIN, 1);
    let grant_hush = w2.spawn(C_AURA_GRANT_HUSH, 1);
    w2.attach(grant_hush, host);
    w2.with_undo(
        |w| w.destroy::<Undo>(grant_hush, 1),
        |w| assert!(w.kw(plain2, kw::FLYING | kw::INDESTRUCTIBLE)),
    );
    assert!(w2.lost_all(granter2));
    assert!(!w2.kw(plain2, kw::FLYING));
    assert!(!w2.kw(plain2, kw::INDESTRUCTIBLE));
}

/// 2a. Two granters whose granted statics form a CR 613.8b dependency loop.
/// CR 613.8b: loop falls back to timestamp order; the earlier one applies first.
#[test]
fn p2a_two_granters_mutual_loop() {
    for a_first in [true, false] {
        let mut w = World::new();
        let target = w.spawn(C_FLY_TRAMPLE, 0);
        let h1 = w.spawn(C_PLAIN, 0);
        let h2 = w.spawn(C_PLAIN, 0);
        let a1 = w.spawn(C_AURA_FLY_LOSE_TRAMPLE, 0);
        let a2 = w.spawn(C_AURA_TRAMPLE_LOSE_FLY, 0);
        if a_first {
            w.attach(a1, h1);
            w.attach(a2, h2);
        } else {
            w.attach(a2, h2);
            w.attach(a1, h1);
        }
        w.with_undo(
            |w| w.destroy::<Undo>(a2, 0),
            |w| assert_eq!((w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)), (true, false)),
        );
        assert_eq!(
            (w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)),
            (a_first, !a_first),
            "a_first={a_first}"
        );
    }
}

/// 2b. CR 613.8b sink-loop preemption: {S1(ts=early), S2(ts=late)} form a sink
/// dependency loop around an independent middle effect Mid(ts=mid, "creatures
/// have trample"). Because S1 (earliest in sink loop) < Mid, CR 613.8b applies
/// S1 BEFORE Mid (removing trample), then Mid restores trample, then S2 sees
/// trample and removes flying -> target ends with (flying=false, trample=true).
/// Control board with printed S1 and S2 confirms this exact engine semantics.
#[test]
fn p2b_granted_loop_must_not_be_preempted_by_middle_independent() {
    // Control: printed S1(ts=early), Mid(ts=mid), printed S2(ts=late).
    let mut ctrl = World::new();
    let tc = ctrl.spawn(C_FLY_TRAMPLE, 0);
    let _s1 = ctrl.spawn(C_PRINTED_FLY_LOSE_TRAMPLE, 0);
    let _mid = ctrl.spawn(C_GIVE_TRAMPLE, 0);
    let _s2 = ctrl.spawn(C_PRINTED_TRAMPLE_LOSE_FLY, 0);
    ctrl.sync_eq_rebuild();
    assert_eq!(
        (ctrl.kw(tc, kw::FLYING), ctrl.kw(tc, kw::TRAMPLE)),
        (false, true),
        "printed-static control: S1 -> Mid -> S2 leaves trample, no flying"
    );

    // Same board with both S1 and S2 granted by Auras:
    let mut w = World::new();
    let target = w.spawn(C_FLY_TRAMPLE, 0);
    let h1 = w.spawn(C_PLAIN, 0);
    let h2 = w.spawn(C_PLAIN, 0);
    let a1 = w.spawn(C_AURA_FLY_LOSE_TRAMPLE, 0);
    w.attach(a1, h1); // S1 granted at early ts
    let _mid = w.spawn(C_GIVE_TRAMPLE, 0); // independent middle ts
    let a2 = w.spawn(C_AURA_TRAMPLE_LOSE_FLY, 0);
    w.attach(a2, h2); // S2 granted at late ts
    w.sync_eq_rebuild();
    assert_eq!(
        (w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)),
        (false, true),
        "CR 613.8b: granted sink loop {{S1, S2}} must match printed control (trample, no flying)"
    );
}

/// 2c. CR 613.8b + CR 113.10c: H1 (granted "other creatures lose all abilities"
/// by Aura a1, ts=early), Mid ("all creatures have flying", ts=mid), and H2
/// (granted "other creatures lose all abilities" by Aura a2, ts=late).
/// Step by step from CR 613.7, 613.8a-c, 113.10c:
/// 1. a1(early) grants R1(early) to h1.
/// 2. R1(early) applies BEFORE Mid(mid) -> h2 loses existing abilities.
/// 3. Mid(mid) applies -> h1 and h2 gain flying (h2 keeps flying).
/// 4. a2(late) is an Enchantment Aura untouched by R1; by CR 113.10c its newer
///    grant of R2(late) to h2 prevails over R1(early), and R2(late) then strips
///    h1 (including Mid's flying on h1).
#[test]
fn p2c_granted_remove_all_loop_must_not_be_preempted_by_middle_independent() {
    let mut w = World::new();
    let h1 = w.spawn(C_PLAIN, 0);
    let h2 = w.spawn(C_PLAIN, 0);
    let a1 = w.spawn(C_AURA_GRANT_HUSH, 0);
    w.attach(a1, h1); // R1 on h1 at early ts
    let _mid = w.spawn(C_GIVE_FLY, 0); // independent middle ts
    let a2 = w.spawn(C_AURA_GRANT_HUSH, 0);
    w.attach(a2, h2); // R2 on h2 at late ts
    w.with_undo(
        |w| w.destroy::<Undo>(a2, 0),
        |w| {
            assert!(!w.lost_all(h1));
            assert!(w.kw(h1, kw::FLYING));
            assert!(w.lost_all(h2));
            assert!(w.kw(h2, kw::FLYING));
        },
    );
    assert!(w.lost_all(h2), "R1(early) strips h2");
    assert!(
        w.kw(h2, kw::FLYING),
        "CR 613.8b: R1(early) applies before Mid(mid) so Mid's flying stays on h2"
    );
    assert!(
        w.lost_all(h1),
        "CR 113.10c: unaffected Aura a2(late) grants R2(late) after R1(early), stripping h1"
    );
    assert!(
        !w.kw(h1, kw::FLYING),
        "CR 113.10c / 613.7: R2(late) applies after Mid(mid) and strips flying from h1"
    );
}

/// 2d. Even a SINGLE granted static in a 613.8b loop breaks sink-SCC preemption:
/// printed S1(ts=early) <-> granted S2(ts=late), with independent Mid(ts=mid).
#[test]
fn p2d_printed_and_granted_loop_must_not_be_preempted() {
    let mut w = World::new();
    let target = w.spawn(C_FLY_TRAMPLE, 0);
    let h2 = w.spawn(C_PLAIN, 0);
    let _s1 = w.spawn(C_PRINTED_FLY_LOSE_TRAMPLE, 0);
    let _mid = w.spawn(C_GIVE_TRAMPLE, 0);
    let a2 = w.spawn(C_AURA_TRAMPLE_LOSE_FLY, 0);
    w.attach(a2, h2);
    w.sync_eq_rebuild();
    assert_eq!(
        (w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)),
        (false, true),
        "CR 613.8b: printed S1 + granted S2 sink loop must not let Mid jump ahead of S1"
    );
}

/// 3. Granted static with a newer keyword counter (CR 122.1b, 613.1f, 613.7c, 613.8a).
#[test]
fn p3_granted_static_with_newer_keyword_counter() {
    // 3a: granted keyword-reader + middle LoseIndestructible + newer flying counter.
    let mut w = World::new();
    let host = w.spawn(C_PLAIN, 0);
    let target = w.spawn(C_PLAIN, 0);
    let aura = w.spawn(C_AURA_GRANT_SHIELD, 0);
    w.attach(aura, host);
    let _lose_ind = w.spawn(C_LOSE_INDESTRUCTIBLE, 1);
    w.sync_eq_rebuild();
    assert!(!w.kw(target, kw::INDESTRUCTIBLE));
    w.with_undo(
        |w| w.add_kw_counter::<Undo>(target, kw::FLYING),
        |w| assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE)),
    );

    // 3b: granter whose OWN scope reads flying + newer flying counter.
    let mut w2 = World::new();
    let target2 = w2.spawn(C_PLAIN, 0);
    let _granter = w2.spawn(C_GRANT_BY_FLY, 0);
    w2.sync_eq_rebuild();
    assert!(!w2.kw(target2, kw::VIGILANCE));
    w2.with_undo(
        |w| w.add_kw_counter::<Undo>(target2, kw::FLYING),
        |w| assert!(w.kw(target2, kw::FLYING | kw::VIGILANCE)),
    );

    // 3c: older shield + granted lose-flying + newer flying counter.
    // Counter (ts newest) applies after granted lose-flying, then shield waits for counter.
    let mut w3 = World::new();
    let target3 = w3.spawn(C_PLAIN, 0);
    let _shield = w3.spawn(C_SHIELD_ENCH, 0);
    let lose_fly = w3.spawn(C_AURA_GRANT_LOSE_FLY, 1);
    w3.attach(lose_fly, target3);
    w3.sync_eq_rebuild();
    w3.with_undo(
        |w| w.add_kw_counter::<Undo>(target3, kw::FLYING),
        |w| assert!(w.kw(target3, kw::FLYING | kw::INDESTRUCTIBLE)),
    );
}

/// Probe 4: The granter leaves in the same turn (static ends per CR 604.2/611.3b;
/// resolved effect persists per CR 611.2a).
#[test]
fn p4_granter_leaves_in_same_turn() {
    // 4a: static granter leaves -> granted static and dependent indestructible both vanish.
    let mut w = World::new();
    w.turn::<NoJournal>(0);
    let target = w.spawn(C_PLAIN, 0);
    let eq = w.spawn(C_EQUIP, 0);
    w.attach(eq, target);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    let aura = w.spawn(C_AURA_EQ_FLY, 0);
    w.attach(aura, eq);
    w.with_undo(
        |w| w.destroy::<Undo>(aura, 0),
        |w| {
            assert!(!w.kw(target, kw::FLYING));
            assert!(!w.kw(target, kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE));

    // 4b: resolved-effect granter's source permanent leaves -> effect stays until EOT (CR 611.2a).
    let mut w2 = World::new();
    w2.turn::<NoJournal>(0);
    let target2 = w2.spawn(C_PLAIN, 0);
    let src = w2.spawn(C_PLAIN, 0);
    let _shield2 = w2.spawn(C_SHIELD_ENCH, 0);
    w2.add_grant_rec::<NoJournal>(src, target2, 0);
    w2.with_undo(
        |w| w.destroy::<Undo>(src, 0),
        |w| assert!(w.kw(target2, kw::FLYING | kw::INDESTRUCTIBLE)),
    );
}

/// Probe 5: Control layer (Layer 2) changing who the granter's effect reaches, plus
/// a granted static whose own part is in Layer 2.
#[test]
fn p5_control_layer_and_granted_layer2_static() {
    // 5a: L2 steal of creature-granter moves its granted flying + older L6 shield from seat 0 to seat 1.
    let mut w = World::new();
    let cr0 = w.spawn(C_PLAIN, 0);
    let cr1 = w.spawn(C_PLAIN, 1);
    let _s0 = w.spawn(C_SHIELD_ENCH, 0);
    let _s1 = w.spawn(C_SHIELD_ENCH, 1);
    let granter = w.spawn(C_GRANTER_CR, 0);
    w.sync_eq_rebuild();
    assert!(w.kw(cr0, kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(!w.kw(cr1, kw::FLYING));

    let steal = w.spawn(C_STEAL_AURA, 1);
    w.attach(steal, granter);
    w.with_undo(
        |w| w.destroy::<Undo>(steal, 1),
        |w| {
            assert!(w.kw(cr0, kw::FLYING | kw::INDESTRUCTIBLE));
            assert!(!w.kw(cr1, kw::FLYING));
        },
    );
    assert!(!w.kw(cr0, kw::FLYING));
    assert!(!w.kw(cr0, kw::INDESTRUCTIBLE));
    assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));

    // 5b: L2 dependency (seat 2 steals seat 1's steal Aura) moves granter to seat 2.
    let cr2 = w.spawn(C_PLAIN, 2);
    let _s2 = w.spawn(C_SHIELD_ENCH, 2);
    let thief = w.spawn(C_STEAL_ENCH_S2, 2);
    w.with_undo(
        |w| w.destroy::<Undo>(thief, 2),
        |w| {
            assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));
            assert!(!w.kw(cr2, kw::FLYING));
        },
    );
    assert!(!w.kw(cr1, kw::FLYING));
    assert!(w.kw(cr2, kw::FLYING | kw::INDESTRUCTIBLE));

    // 5c: A granted static whose own part is in Layer 2 (CR 613.1b/613.1f: L2 already passed,
    // engine refuses with NotBuilt(Chars)).
    let mut w3 = World::new();
    let host = w3.spawn(C_PLAIN, 0);
    let aura_l2 = w3.spawn(C_AURA_GRANT_L2_CTRL, 1);
    w3.attach(aura_l2, host);
    assert_eq!(w3.pull(), Err(DeriveError::NotBuilt(ViewId::Chars)));
}

/// Probe 6: A copy of the granter (CR 707.2, 613.2a, 613.8a): Layer-6 RemoveAll on
/// the original is not copiable; the copy grants flying and older shield waits.
#[test]
fn p6_copy_of_granter() {
    let mut w = World::new();
    let target = w.spawn(C_PLAIN, 0);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    let orig = w.spawn(C_GRANTER_CR, 0);
    let hush = w.spawn(C_HUSH_AURA, 1);
    w.attach(hush, orig);
    let copy_slot = w.spawn(C_PLAIN, 0);
    w.sync_eq_rebuild();
    assert!(w.lost_all(orig));
    assert!(!w.kw(target, kw::FLYING));

    w.with_undo(
        |w| {
            w.add_copy_rec::<Undo>(copy_slot, C_GRANTER_CR, 0);
        },
        |w| {
            assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE));
            // Copy is newer than hush, so orig even receives flying after hush (CR 113.10c).
            assert!(w.kw(orig, kw::FLYING | kw::INDESTRUCTIBLE));
        },
    );
    assert!(!w.kw(target, kw::FLYING));
}

/// Probe 7: "During your turn" / opponent's turn condition on a granted static
/// (CR 611.3a, 102.1, 613.1b, 613.8a), with and without ABILITY_REACHED and
/// across Layer-2 controller changes.
#[test]
fn p7_during_your_turn_granted_static() {
    // 7a: WITH older shield (ABILITY_REACHED set).
    let mut w = World::new();
    w.turn::<NoJournal>(0);
    let target = w.spawn(C_PLAIN, 0);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    let aura = w.spawn(C_AURA_TURN_FLY, 0);
    w.attach(aura, target);
    w.sync_eq_rebuild();
    assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE));
    w.with_undo(
        |w| w.turn::<Undo>(1),
        |w| {
            assert!(!w.kw(target, kw::FLYING));
            assert!(!w.kw(target, kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE));

    // 7b: WITHOUT ABILITY_REACHED (only the granted turn-static on board).
    let mut w2 = World::new();
    w2.turn::<NoJournal>(0);
    let t2 = w2.spawn(C_PLAIN, 0);
    let a2 = w2.spawn(C_AURA_TURN_FLY, 0);
    w2.attach(a2, t2);
    w2.sync_eq_rebuild();
    assert!(w2.kw(t2, kw::FLYING));
    w2.with_undo(
        |w| w.turn::<Undo>(1),
        |w| assert!(!w.kw(t2, kw::FLYING)),
    );
    assert!(w2.kw(t2, kw::FLYING));

    // 7c: On seat 1's turn, seat 1 steals seat 0's creature carrying R_TURN_FLY:
    // controller is now active player -> turns ON, seat 1's older shield waits.
    w.turn::<NoJournal>(1);
    let _s1 = w.spawn(C_SHIELD_ENCH, 1);
    w.sync_eq_rebuild();
    assert!(!w.kw(target, kw::FLYING));
    let steal = w.spawn(C_STEAL_AURA, 1);
    w.attach(steal, target);
    w.with_undo(
        |w| w.destroy::<Undo>(steal, 1),
        |w| assert!(!w.kw(target, kw::FLYING)),
    );
    assert!(w.kw(target, kw::FLYING | kw::INDESTRUCTIBLE));
}

/// Probe 8: Four players (CR 109.5, 301.5d, 613.1b, 613.8a, 800.4a):
/// seat 0 enchants seat 1's equipment attached to seat 1's creature;
/// seat 2 steals seat 1's creature (equipment stays attached) and has an older shield;
/// seat 3 has an older shield + creature that gets a flying counter; then seat 2 leaves.
#[test]
fn p8_four_players_grants_steal_and_departure() {
    let mut w = World::new();
    let cr1 = w.spawn(C_PLAIN, 1);
    let eq1 = w.spawn(C_EQUIP, 1);
    w.attach(eq1, cr1);
    let _s2 = w.spawn(C_SHIELD_ENCH, 2);
    let _s3 = w.spawn(C_SHIELD_ENCH, 3);
    let cr3 = w.spawn(C_PLAIN, 3);
    let aura0 = w.spawn(C_AURA_EQ_FLY, 0);
    w.attach(aura0, eq1);
    let steal2 = w.spawn(C_STEAL_AURA, 2);
    w.attach(steal2, cr1);
    w.add_kw_counter::<NoJournal>(cr3, kw::FLYING);
    w.sync_eq_rebuild();

    // Seat 2 controls cr1 (flying via seat 0's aura on seat 1's equip, indestructible via seat 2's shield).
    assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));
    // Seat 3 controls cr3 (flying counter + seat 3's older shield).
    assert!(w.kw(cr3, kw::FLYING | kw::INDESTRUCTIBLE));

    // Seat 2 leaves the game (CR 800.4a): steal2's control ends, cr1 returns to seat 1, loses seat 2's shield.
    w.with_undo(
        |w| w.em_j::<Undo>(Event::new(K::SeatLeaves, 0).with_b(1u32 << 2), &[]),
        |w| {
            assert!(w.kw(cr1, kw::FLYING));
            assert!(!w.kw(cr1, kw::INDESTRUCTIBLE));
            assert!(w.kw(cr3, kw::FLYING | kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));
}

/// 9a. 4-deep grant without a keyword reader: refused uniformly with Capacity.
#[test]
fn p9a_four_deep_without_reader_does_not_stall() {
    let mut w1 = World::new();
    let target1 = w1.spawn(C_PLAIN, 0);
    let n4 = w1.spawn(C_NEST4_FLY, 0);
    w1.attach(n4, target1);
    assert_eq!(
        w1.pull(),
        Err(DeriveError::Capacity(ViewId::Chars)),
        "9a: nested grant is refused uniformly with Capacity even without a reader"
    );
}

/// 9b. 4-deep L6 grant OLDER than shield: normal mode returns Ok(()), while
/// refmode::ON returns Err(Capacity) — normal solver disagrees with reference mode.
#[test]
fn p9b_four_deep_older_than_shield_disagrees_with_refmode() {
    let mut w2 = World::new();
    let target2 = w2.spawn(C_PLAIN, 0);
    let n4b = w2.spawn(C_NEST4_FLY, 0);
    w2.attach(n4b, target2);
    let _shield = w2.spawn(C_SHIELD_ENCH, 0);
    let normal = w2.pull();
    #[cfg(debug_assertions)]
    {
        let mut fresh = Box::new(Dv::ZERO);
        let mut sw = Box::new(Scratch::ZERO);
        chars::refmode::ON.store(true, core::sync::atomic::Ordering::Relaxed);
        let ref_res = chars::pull(&*w2.g, &mut *fresh, &Prog, &mut *sw).map(|_| ());
        chars::refmode::ON.store(false, core::sync::atomic::Ordering::Relaxed);
        assert_eq!(normal, ref_res, "normal mode must agree with refmode on 4-deep grant");
    }
}

/// 9c. 4-deep grant to L7c +2/+2 with older L7c power>=3 -> +0/+1 reader:
/// for_granted_parts drops depth>=3 outside L6 so PT_REACHED stays false,
/// silently producing wrong P/T (4, 4) instead of (4, 5) or Capacity!
#[test]
fn p9c_four_deep_l7c_misses_pt_reached_and_gives_wrong_pt() {
    let mut w3 = World::new();
    let target3 = w3.spawn(C_PLAIN, 0);
    let _reader = w3.spawn(C_SIZE_READ, 0);
    let n4p = w3.spawn(C_NEST4_PUMP, 0);
    w3.attach(n4p, target3);
    match w3.pull() {
        Err(DeriveError::Capacity(ViewId::Chars)) => {}
        Ok(()) => {
            assert_eq!(
                w3.pt(target3),
                (4, 5),
                "CR 613.8a: 4-deep L7c grant must either stall or order (4, 5), never silent (4, 4)"
            );
        }
        Err(other) => panic!("unexpected error: {other:?}"),
    }
}

/// Probe 10: Dependency between a granted static and a printed static in BOTH
/// timestamp orders, across both Layer 6 and Layer 7c (CR 613.8a, 613.4c, 613.7).
#[test]
fn p10_granted_vs_printed_both_orders_l6_and_l7c() {
    // 10a: L6 granted keyword reader + printed keyword giver + printed remover, both orders.
    for granted_older in [true, false] {
        let mut w = World::new();
        let host = w.spawn(C_PLAIN, 0);
        let target = w.spawn(C_PLAIN, 0);
        let aura = if granted_older {
            let a = w.spawn(C_AURA_GRANT_SHIELD, 0);
            w.attach(a, host);
            let _lose = w.spawn(C_LOSE_INDESTRUCTIBLE, 1);
            let _fly = w.spawn(C_GIVE_FLY, 0);
            a
        } else {
            let _fly = w.spawn(C_GIVE_FLY, 0);
            let a = w.spawn(C_AURA_GRANT_SHIELD, 0);
            w.attach(a, host);
            let _lose = w.spawn(C_LOSE_INDESTRUCTIBLE, 1);
            a
        };
        w.with_undo(
            |w| w.destroy::<Undo>(aura, 0),
            |w| {
                assert!(w.kw(target, kw::FLYING));
                assert!(!w.kw(target, kw::INDESTRUCTIBLE));
            },
        );
        assert!(w.kw(target, kw::FLYING));
        assert_eq!(
            w.kw(target, kw::INDESTRUCTIBLE),
            granted_older,
            "granted_older={granted_older}: CR 613.8a waits past middle remover only when older than giver"
        );
    }

    // 10b: L7c granted power>=3 reader vs printed +2/+0 pump, both timestamp orders.
    for granted_older in [true, false] {
        let mut w = World::new();
        let host = w.spawn(C_PLAIN, 0);
        let target = w.spawn(C_PLAIN, 0);
        let pump = if granted_older {
            let a = w.spawn(C_AURA_GRANT_SIZE_READ, 0);
            w.attach(a, host);
            w.spawn(C_PUMP_2_0, 0)
        } else {
            let p = w.spawn(C_PUMP_2_0, 0);
            let a = w.spawn(C_AURA_GRANT_SIZE_READ, 0);
            w.attach(a, host);
            p
        };
        w.with_undo(
            |w| w.destroy::<Undo>(pump, 0),
            |w| assert_eq!(w.pt(target), (2, 2)),
        );
        assert_eq!(
            w.pt(target),
            (4, 3),
            "granted_older={granted_older}: CR 613.8a L7c granted reader waits for printed pump"
        );
    }
}

/// Probe 11: A grant that takes away the ability that grants (CR 613.8a, 113.10b, 604.2).
#[test]
fn p11_grant_that_takes_away_granting_ability() {
    // 11a: Creature with two statics (flying lord + self-grant RemoveAll):
    // self-grant RemoveAll strips the creature before its flying lord applies.
    let mut w = World::new();
    let ally = w.spawn(C_PLAIN, 0);
    let self_hush = w.spawn(C_SELF_HUSH_GRANTER, 0);
    w.with_undo(
        |w| w.destroy::<Undo>(self_hush, 0),
        |w| assert!(!w.kw(ally, kw::FLYING)),
    );
    assert!(w.lost_all(self_hush));
    assert!(
        !w.kw(ally, kw::FLYING),
        "CR 613.8a: granted self-RemoveAll strips source before sibling flying static applies"
    );

    // 11b: Creature g2 grants host h2 "other creatures lose all abilities", taking
    // away both g1's older flying-granting ability and g2's own granting ability.
    let mut w2 = World::new();
    let ally2 = w2.spawn(C_PLAIN, 0);
    let g1 = w2.spawn(C_GRANTER_CR, 0);
    let h2 = w2.spawn(C_PLAIN, 1);
    let g2 = w2.spawn(C_CR_GRANT_HUSH, 1);
    w2.with_undo(
        |w| w.destroy::<Undo>(g2, 1),
        |w| {
            assert!(!w.lost_all(g1));
            assert!(w.kw(ally2, kw::FLYING));
        },
    );
    assert!(!w2.lost_all(h2));
    assert!(w2.lost_all(g1));
    assert!(w2.lost_all(g2));
    assert!(
        !w2.kw(ally2, kw::FLYING),
        "CR 613.8a: g1 waits for g2's granted RemoveAll which strips g1 before it grants"
    );
}

/// Probe 12: Control changes flipping the host of a granted "other creatures you
/// control" static and re-routing an older keyword-reading shield via L2 dependency
/// (CR 613.1b, 613.8a, 611.3a).
#[test]
fn p12_control_changes_reroute_granted_static_and_dependent_shield() {
    let mut w = World::new();
    let host = w.spawn(C_PLAIN, 0);
    let ally0 = w.spawn(C_PLAIN, 0);
    let ally1 = w.spawn(C_PLAIN, 1);
    let _s0 = w.spawn(C_SHIELD_ENCH, 0);
    let _s1 = w.spawn(C_SHIELD_ENCH, 1);
    let aura = w.spawn(C_AURA_GRANT_YOUR_FLY, 0);
    w.attach(aura, host);
    w.sync_eq_rebuild();
    assert!(w.kw(ally0, kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(!w.kw(ally1, kw::FLYING));

    // Seat 1 steals host -> granted static now reaches seat 1's ally1, and older s1 waits.
    let steal1 = w.spawn(C_STEAL_AURA, 1);
    w.attach(steal1, host);
    w.with_undo(
        |w| w.destroy::<Undo>(steal1, 1),
        |w| {
            assert!(w.kw(ally0, kw::FLYING | kw::INDESTRUCTIBLE));
            assert!(!w.kw(ally1, kw::FLYING));
        },
    );
    assert!(!w.kw(ally0, kw::FLYING));
    assert!(w.kw(ally1, kw::FLYING | kw::INDESTRUCTIBLE));

    // Seat 0 steals steal1 in L2 -> L2 dependency flips host back to seat 0.
    let steal_back = w.spawn(C_STEAL_ENCH_S0, 0);
    w.with_undo(
        |w| w.destroy::<Undo>(steal_back, 0),
        |w| {
            assert!(!w.kw(ally0, kw::FLYING));
            assert!(w.kw(ally1, kw::FLYING | kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(ally0, kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(!w.kw(ally1, kw::FLYING));
}

/// Probe 13: Two equal timestamps — (a) global granter stamping two hosts at the
/// exact same grant timestamp in a mutual RemoveAll loop; (b) two statics on one
/// permanent sharing one timestamp where static 0 depends on static 1's grant
/// (CR 613.7a, 613.8a, 613.8b).
#[test]
fn p13_equal_timestamps_on_granted_statics() {
    // 13a: Global granter grants both h1 and h2 R_OTHER_HUSH at identical ts = grant_ts.
    let mut w = World::new();
    let h1 = w.spawn(C_PLAIN, 0);
    let h2 = w.spawn(C_PLAIN, 1);
    let global = w.spawn(C_GLOBAL_GRANT_HUSH, 0);
    w.with_undo(
        |w| w.destroy::<Undo>(global, 0),
        |w| {
            assert!(!w.lost_all(h1));
            assert!(!w.lost_all(h2));
        },
    );
    // Deterministic loop tie-break: h1 (slot 0, lower effect id) strips h2.
    assert!(!w.lost_all(h1));
    assert!(w.lost_all(h2));

    // 13b: Single permanent with static 0 (flying -> indestructible) and static 1
    // (grant other yours flying) at identical slot.timestamp: static 0 waits for static 1.
    let mut w2 = World::new();
    let ally = w2.spawn(C_PLAIN, 0);
    let dual = w2.spawn(C_DUAL_STATIC, 0);
    w2.with_undo(
        |w| w.destroy::<Undo>(dual, 0),
        |w| {
            assert!(!w.kw(ally, kw::FLYING));
            assert!(!w.kw(ally, kw::INDESTRUCTIBLE));
        },
    );
    assert!(w2.kw(ally, kw::FLYING | kw::INDESTRUCTIBLE));
}

/// Probe 14: Four players with mutual granted loop, middle independent effect,
/// Layer-2 control change, newer flying counter, and seat departure
/// (CR 109.5, 613.1b, 613.8a, 613.8b, 800.4a).
#[test]
fn p14_four_players_mutual_loop_control_counter_and_departure() {
    let mut w = World::new();
    let target = w.spawn(C_FLY_TRAMPLE, 0);
    let h1 = w.spawn(C_PLAIN, 1);
    let h3 = w.spawn(C_PLAIN, 3);
    let cr3 = w.spawn(C_PLAIN, 3);
    let a0 = w.spawn(C_AURA_FLY_LOSE_TRAMPLE, 0);
    w.attach(a0, h1); // S1 early
    let _mid = w.spawn(C_GIVE_TRAMPLE, 1); // middle independent
    let a2 = w.spawn(C_AURA_TRAMPLE_LOSE_FLY, 2);
    w.attach(a2, h3); // S2 late
    let steal2 = w.spawn(C_STEAL_AURA, 2);
    w.attach(steal2, target);
    let a3 = w.spawn(C_AURA_GRANT_SHIELD, 3);
    w.attach(a3, h3);
    w.sync_eq_rebuild();

    // Without cr3's flying counter, mutual granted loop {S1, S2} around Mid is a sink SCC
    // earlier than Mid -> S1(early) -> Mid(mid) -> S2(late) leaves target (flying=false, trample=true).
    assert_eq!((w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)), (false, true));
    assert!(!w.kw(cr3, kw::FLYING));

    // Adding a newer flying counter on cr3 (CR 122.1b, 613.7c, 613.8a-b): S1 ("creatures with
    // flying lose trample") now depends on cr3's counter, so {S1, S2} is no longer a sink SCC!
    // Mid(mid) now applies BEFORE the counter and BEFORE {S1, S2}, flipping target to (true, false),
    // while cr3 gets flying + indestructible from a3's granted shield. Undo restores (false, true).
    w.with_undo(
        |w| w.add_kw_counter::<Undo>(cr3, kw::FLYING),
        |w| {
            assert_eq!((w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)), (true, false));
            assert!(w.kw(cr3, kw::FLYING | kw::INDESTRUCTIBLE));
        },
    );
    assert_eq!((w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)), (false, true));

    // Seat 2 leaves (CR 800.4a): steal2 ends (target returns to seat 0) while a2 stays on h3
    // in this view-level test (SeatLeaves only sets Facts.left, leaving a2 live); views match rebuild.
    w.with_undo(
        |w| w.em_j::<Undo>(Event::new(K::SeatLeaves, 0).with_b(1u32 << 2), &[]),
        |w| {
            assert_eq!(chars::get(&w.d.view(), target).unwrap().controller(), 0);
            assert_eq!((w.kw(target, kw::FLYING), w.kw(target, kw::TRAMPLE)), (false, true));
        },
    );
    assert_eq!(chars::get(&w.d.view(), target).unwrap().controller(), 2);
}

/// Probe 15: Creature-granter RemoveAll loop around middle flying (CR 613.8b):
/// unlike p2c (where Aura a2 is untouched by R1), here g1 and g2 are creatures
/// granting R_OTHER_HUSH to their allies h1 and h2. {g1, g2} is a sink loop
/// earlier than Mid -> g1 grants R1 -> R1 strips g2 and h2 before Mid -> g2
/// never grants R2 -> Mid gives flying to every creature and h1 keeps abilities.
#[test]
fn p15_creature_granter_remove_all_loop_preemption() {
    let mut w = World::new();
    let h1 = w.spawn(C_PLAIN, 0);
    let h2 = w.spawn(C_PLAIN, 1);
    let g1 = w.spawn(C_CR_GRANT_HUSH, 0); // early: grants h1 R_OTHER_HUSH
    let _mid = w.spawn(C_GIVE_FLY, 0); // middle: all creatures have flying
    let g2 = w.spawn(C_CR_GRANT_HUSH, 1); // late: grants h2 R_OTHER_HUSH
    w.with_undo(
        |w| w.destroy::<Undo>(g1, 0),
        |w| {
            // Without g1, Mid(mid) gives flying first, then g2(late)'s R2 strips h1 (losing flying).
            assert!(!w.lost_all(h2));
            assert!(w.lost_all(h1));
            assert!(!w.kw(h1, kw::FLYING));
            assert!(w.kw(h2, kw::FLYING));
        },
    );
    assert!(!w.lost_all(h1), "h1 keeps abilities because R1 stripped g2 before g2 could grant R2");
    assert!(w.lost_all(h2), "R1 strips h2");
    assert!(w.lost_all(g2), "R1 strips creature-granter g2");
    assert!(w.kw(h1, kw::FLYING));
    assert!(w.kw(h2, kw::FLYING), "CR 613.8b: R1(early) applies before Mid(mid)");
}

/// Probe 16: Wide (> 32 entries) Layer-6 dependency run with granted statics
/// exercising layer_wide, fill_merged, and multi-word ce_done retirement
/// (CR 613.8a, 613.8c).
#[test]
fn p16_wide_layer6_dependency_run_with_granted_static() {
    let mut w = World::new();
    let target = w.spawn(C_PLAIN, 0);
    let eq = w.spawn(C_EQUIP, 0);
    w.attach(eq, target);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    for _ in 0..34 {
        w.spawn(C_VIGIL_ENCH, 0);
    }
    let aura = w.spawn(C_AURA_EQ_FLY, 0);
    w.attach(aura, eq);
    w.with_undo(
        |w| w.destroy::<Undo>(aura, 0),
        |w| {
            assert!(w.kw(target, kw::VIGILANCE));
            assert!(!w.kw(target, kw::FLYING));
            assert!(!w.kw(target, kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(target, kw::VIGILANCE | kw::FLYING | kw::INDESTRUCTIBLE));
}

/// Probe 17: Equipment carrying a granted-flying Aura re-attaches from cr1 to
/// cr2 (which carries an older granted lose-flying Aura), re-stamping the
/// Equipment per CR 613.7e / 613.7a so flying now wins over lose-flying and
/// an older shield waits; incremental indexes equal rebuild after attach and undo.
#[test]
fn p17_equipment_reattach_restamps_granted_static_over_older_lose_flying() {
    let mut w = World::new();
    let cr1 = w.spawn(C_PLAIN, 0);
    let cr2 = w.spawn(C_PLAIN, 0);
    let eq = w.spawn(C_EQUIP, 0);
    w.attach(eq, cr1);
    let _shield = w.spawn(C_SHIELD_ENCH, 0);
    let aura_fly = w.spawn(C_AURA_EQ_FLY, 0);
    w.attach(aura_fly, eq); // ts(aura_fly)
    let lose_fly = w.spawn(C_AURA_GRANT_LOSE_FLY, 1);
    w.attach(lose_fly, cr2); // ts(lose_fly) > ts(aura_fly)
    w.sync_eq_rebuild();
    assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(!w.kw(cr2, kw::FLYING));

    // Re-attach eq -> cr2: CR 613.7e gives eq a new timestamp > ts(lose_fly),
    // and CR 613.7a gives eq's granted static max(ts(aura_fly), ts(eq)) = ts(eq).
    w.with_undo(
        |w| {
            let ev = Event::new(K::Attach, 0)
                .with_a(w.obj(eq))
                .with_b(w.obj(cr2));
            w.em_j::<Undo>(ev, &[]);
        },
        |w| {
            assert!(!w.kw(cr1, kw::FLYING));
            assert!(!w.kw(cr1, kw::INDESTRUCTIBLE));
            assert!(w.kw(cr2, kw::FLYING | kw::INDESTRUCTIBLE));
        },
    );
    assert!(w.kw(cr1, kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(!w.kw(cr2, kw::FLYING));
}
