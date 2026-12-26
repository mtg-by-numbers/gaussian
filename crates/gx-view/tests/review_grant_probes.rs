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
use gx_view::derive::{Buffer, DeriveError, ViewId};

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
}
use id::*;

const ST: [[Static; 1]; 26] = {
    let mut a = [[Static {
        routine: 0,
        parts: 1,
        zones: 0,
    }]; 26];
    let mut i = 0;
    while i < 26 {
        a[i][0].routine = i as u16;
        i += 1;
    }
    a
};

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
            C_PLAIN | C_GRANTER_CR => Face {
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
            | C_NEST4_PUMP => Face {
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
        if face == 0 && (C_SHIELD_ENCH..=C_GIVE_FLY).contains(&c) {
            &ST[c as usize]
        } else {
            &[]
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
            | R_NEST_P3 => GrantedStatic::new(1, static_cond::NONE),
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
            | C_GRANT_BY_FLY => Some(&FLY_F),
            C_PRINTED_TRAMPLE_LOSE_FLY | R_TRAMPLE_LOSE_FLY => Some(&TRAMPLE_F),
            C_SIZE_READ => Some(&POW3_F),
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
        self.pull().expect("incremental pull");
        let mut fresh = Box::new(Dv::ZERO);
        let mut sw = Box::new(Scratch::ZERO);
        chars::pull(&*self.g, &mut *fresh, &Prog, &mut *sw).expect("rebuild pull");
        for si in 0..S {
            let mut inc = chars::get(&self.d.view(), si).unwrap_or(ChEntry::ZERO);
            let mut reb = chars::get(&fresh.view(), si).unwrap_or(ChEntry::ZERO);
            (inc.r#gen, inc.changed, reb.r#gen, reb.changed) = (0, 0, 0, 0);
            assert_eq!(inc, reb, "incremental != rebuild at slot {si}");
        }
        assert_eq!(self.d.chars_spill, fresh.chars_spill, "chars_spill incremental != rebuild");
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

/// 2c. CR 613.8b sink-loop preemption with ONLY RemoveAll (no keyword filters):
/// H1 (granted "other creatures lose all abilities", ts=early) and H2 (granted
/// "other creatures lose all abilities", ts=late) form a sink dependency loop,
/// with independent Mid ("all creatures have flying", ts=mid) in between.
/// CR 613.8b applies H1's RemoveAll BEFORE Mid (stripping H2), then Mid gives
/// flying to both H1 and H2 (exact twin of dep_loop_preemption.rs).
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
    w.sync_eq_rebuild();
    assert!(!w.lost_all(h1), "h1 keeps its abilities");
    assert!(w.lost_all(h2), "h2 loses its abilities to R1");
    assert!(
        w.kw(h2, kw::FLYING),
        "CR 613.8b: R1 (ts early) must apply before Mid (ts mid) so Mid's flying stays on h2"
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
