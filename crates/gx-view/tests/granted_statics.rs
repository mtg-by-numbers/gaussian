//! Granted static abilities as walk-made entries (CR 113.10, 113.10b, 113.10c,
//! 613.1f, 613.6, 613.7a, 613.11). Red first: names `Op::GrantStatic` & `Program::granted_static`.

gx_alloc::install!();

#[rustfmt::skip]
use {
    gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT},
    gx_prog::filter::{Atom, Clause, Filter as ProgFilter, atom, cmp, patch, sig},
    gx_state::event::{Event, EventKind as K, chars_field as cf, emit, emit::{RECORD_WORDS, record_to_words}, open_mark, rollback},
    gx_state::{journal::{Journal, NoJournal, Undo}, scratch::n4::Scratch, store::{d06_layers::CeRecord, n4::{Derived as Dv, N, Store as St}}},
    gx_state::zone::{self, Cause, Pos, pack_dest},
    gx_view::{act_sets, ce::part::{Face, Filter, GrantedStatic, Op, Part, Program, Rel, Static, attach, layer, static_cond}},
    gx_view::{chars::{self, ch_flag, kw}, derive::{Buffer, DeriveError, ViewId}, trig_index},
};

// 1 Bear, 2 Equip, 3..=15 Auras (routine = card), 16..=20 Globals/Lord,
// 21..=34 CR 613.8a/b/c granted-static boards, 35 CeRecord.
#[rustfmt::skip]
mod id {
    pub const BEAR: u16 = 1; pub const EQUIP: u16 = 2; pub const EQ_BUFF: u16 = 3; pub const ANTHEM: u16 = 4; pub const HUSH: u16 = 5;
    pub const RULE: u16 = 6; pub const TURN: u16 = 7; pub const UNTAP: u16 = 8; pub const FLY_COND: u16 = 9; pub const CTRL: u16 = 10;
    pub const FLY: u16 = 11; pub const EARLY: u16 = 12; pub const STEAL: u16 = 13; pub const SELF_7C: u16 = 14; pub const GRANT_FLY: u16 = 15;
    pub const MULTI: u16 = 16; pub const ALL_HUSH: u16 = 17; pub const LORD_FLY: u16 = 18; pub const SET_1: u16 = 19; pub const SET_5: u16 = 20;
    pub const FLYER: u16 = 21; pub const TRAMPLER: u16 = 22; pub const SHIELD: u16 = 23; pub const EQ_FLY: u16 = 24; pub const LOSE_FLY_AURA: u16 = 25;
    pub const STRIKE_LORD: u16 = 26; pub const SIZE_READ: u16 = 27; pub const LOOP_TRAMPLE: u16 = 28; pub const LOOP_GRANT_FLY: u16 = 29;
    pub const FLY_TRAMPLE: u16 = 30; pub const LOSE_TRAMPLE: u16 = 31; pub const NEST2: u16 = 32; pub const NEST3: u16 = 33; pub const NEST4: u16 = 34;
    pub const REC_ANTHEM: u16 = 40; pub const REC_TURN_FS: u16 = 41;
}
use id::*;

#[rustfmt::skip]
const ST: [[Static; 1]; 35] = {
    let (mut a, mut i) = ([[Static { routine: 0, parts: 1, zones: 0 }]; 35], 0);
    while i < 35 { a[i][0].routine = i as u16; i += 1; } a
};
#[rustfmt::skip]
const fn kw_filter(k: u64) -> ProgFilter {
    let (mut f, b) = (ProgFilter::ANY, 1u128 << (sig::KEYWORDS + k.trailing_zeros()));
    f.clauses[0] = Clause { mask: b, want: b, patch: patch::NONE }; f.n = 1; f.chars_reads = cf::CHARS_ABILITIES; f
}
const FLY_F: ProgFilter = kw_filter(kw::FLYING);
const FS_F: ProgFilter = kw_filter(kw::FIRST_STRIKE);
const TRAMPLE_F: ProgFilter = kw_filter(kw::TRAMPLE);
const POW3_F: ProgFilter = {
    let mut f = ProgFilter::ANY;
    f.atoms[0] = Atom { kind: atom::POWER, cmp: cmp::GE, value: 3, clauses: 0xff };
    f.atoms_n = 1;
    f.chars_reads = cf::CHARS_PT;
    f
};
#[rustfmt::skip]
const ALL_CR: Filter = Filter { self_only: false, types_any: CREATURE, ctl: Rel::Any, other: false, attached: false };
const YOUR_CR: Filter = Filter { ctl: Rel::You, ..ALL_CR };
const OTHER_YOUR_CR: Filter = Filter { ctl: Rel::You, other: true, ..ALL_CR };
#[rustfmt::skip]
const fn mk(layer: u8, op: Op, arg: u64, p: i16, t: i16, filter: Filter) -> Part {
    Part { ext: 0, layer, op, arg, p, t, from_regs: false, cda: false, filter }
}

struct Prog;
#[rustfmt::skip]
impl Program for Prog {
    fn face(&self, c: u16, _: u8) -> Face {
        let name = u32::from(c);
        match c {
            EQUIP => Face { types: ARTIFACT, attach: attach::EQUIPMENT, name, ..Face::default() },
            EQ_BUFF..=GRANT_FLY | EQ_FLY | LOSE_FLY_AURA | LOOP_GRANT_FLY | NEST2..=NEST4 => {
                Face { types: ENCHANTMENT, attach: attach::AURA, enchant: CREATURE | ARTIFACT, name, ..Face::default() }
            }
            MULTI | ALL_HUSH | SET_1 | SET_5 | SIZE_READ | LOOP_TRAMPLE | FLY_TRAMPLE | LOSE_TRAMPLE => {
                Face { types: ENCHANTMENT, name, ..Face::default() }
            }
            FLYER => Face { types: CREATURE, power: 2, toughness: 3, keywords: kw::FLYING, name, ..Face::default() },
            TRAMPLER => Face { types: CREATURE, power: 2, toughness: 2, keywords: kw::FLYING | kw::TRAMPLE, name, ..Face::default() },
            _ => Face { types: CREATURE, power: 2, toughness: 2, name, ..Face::default() },
        }
    }
    fn has_rules(&self) -> bool { true }
    fn has_part_filters(&self) -> bool { true }
    fn has_static_conds(&self) -> bool { true }
    fn has_dynamic_static_conds(&self) -> bool { true }
    fn statics(&self, c: u16, _: u8) -> &[Static] {
        if matches!(c, EQ_BUFF..=SET_5 | SHIELD..=NEST4) { &ST[c as usize] } else { &[] }
    }
    fn granted_static(&self, r: u16) -> Option<GrantedStatic<'_>> {
        Some(match r {
            100 | 108 => GrantedStatic::new(2, static_cond::NONE),
            101 | 102 | 107 | 109..=117 => GrantedStatic::new(1, static_cond::NONE),
            103 | 118 => GrantedStatic::new(1, static_cond::DURING_YOUR_TURN),
            104 => GrantedStatic::new(1, static_cond::SOURCE_UNTAPPED),
            105 => GrantedStatic { words: 0, parts: 1, cond: static_cond::SOURCE_MATCHES, cond_arg: (0, 0), cond_filter: Some(&FLY_F), cost_mods: &[], player_rules: &[], casting: None, repl: &[] },
            106 => GrantedStatic { words: 0, parts: 1, cond: static_cond::CONTROLS_AT_LEAST, cond_arg: (CREATURE, 2), cond_filter: None, cost_mods: &[], player_rules: &[], casting: None, repl: &[] },
            _ => return None,
        })
    }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        let (gs, s, a) = (|g: u64, f: Filter| mk(layer::L6, Op::GrantStatic, g, 0, 0, f), Filter::SELF, Filter::ATTACHED);
        Some(match (r, i) {
            (EQ_BUFF, 0) => gs(100, a), (ANTHEM, 0) => gs(101, a), (HUSH, 0) => mk(layer::L6, Op::RemoveAll, 0, 0, 0, a), (RULE, 0) => gs(102, a),
            (TURN, 0) => gs(103, a), (UNTAP, 0) => gs(104, a), (FLY_COND, 0) => gs(105, a), (CTRL, 0) => gs(106, a), (EARLY, 0) => gs(107, a),
            (FLY, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, a), (STEAL, 0) => mk(layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0, a),
            (SELF_7C, 0) => gs(109, a), (GRANT_FLY, 0) => gs(110, a), (MULTI, 0) => gs(108, ALL_CR), (ALL_HUSH, 0) => mk(layer::L6, Op::RemoveAll, 0, 0, 0, ALL_CR),
            (LORD_FLY, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, ALL_CR), (SET_1, 0) => mk(layer::L7B, Op::SetPt, 0, 1, 1, ALL_CR),
            (SET_5, 0) => gs(111, ALL_CR), (SHIELD, 0) => mk(layer::L6, Op::AddKeywords, kw::INDESTRUCTIBLE, 0, 0, OTHER_YOUR_CR),
            (EQ_FLY, 0) => gs(112, a), (LOSE_FLY_AURA, 0) => gs(113, s), (STRIKE_LORD, 0) => mk(layer::L6, Op::AddKeywords, kw::DOUBLE_STRIKE, 0, 0, YOUR_CR),
            (SIZE_READ, 0) => mk(layer::L7C, Op::ModPt, 0, 0, 1, ALL_CR), (LOOP_TRAMPLE, 0) => mk(layer::L6, Op::RemoveKeywords, kw::TRAMPLE, 0, 0, ALL_CR),
            (LOOP_GRANT_FLY, 0) => gs(114, a), (FLY_TRAMPLE, 0) => mk(layer::L6, Op::AddKeywords, kw::TRAMPLE, 0, 0, YOUR_CR),
            (LOSE_TRAMPLE, 0) => mk(layer::L6, Op::RemoveKeywords, kw::TRAMPLE, 0, 0, ALL_CR),
            (NEST2, 0) => gs(115, a), (NEST3, 0) => gs(116, a), (NEST4, 0) => gs(117, a),
            (REC_ANTHEM, 0) => gs(101, s), (REC_TURN_FS, 0) => gs(118, s),
            (100, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, a),
            (100, 1) => mk(layer::L7C, Op::ModPt, 0, 2, 2, a), (101, 0) => mk(layer::L7C, Op::ModPt, 0, 1, 1, YOUR_CR),
            (102, 0) => mk(layer::RULES, Op::Rule, u64::from(ch_flag::CANT_ATTACK >> 4), 0, 0, s), (103, 0) => mk(layer::L7C, Op::ModPt, 0, 3, 0, s),
            (104, 0) => mk(layer::L7C, Op::ModPt, 0, 0, 4, s), (105, 0) => mk(layer::L7C, Op::ModPt, 0, 2, 0, s), (106, 0) => mk(layer::L7C, Op::ModPt, 0, 1, 1, s),
            (107, 0) => mk(layer::L4, Op::AddTypes, u64::from(ARTIFACT), 0, 0, s), (108, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, s),
            (108, 1) => mk(layer::L7C, Op::ModPt, 0, 1, 1, s), (109, 0) => mk(layer::L7C, Op::ModPt, 0, 2, 2, s),
            (110, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, s), (111, 0) => mk(layer::L7B, Op::SetPt, 0, 5, 5, s),
            (112, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, a),
            (113, 0) => mk(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, a),
            (114, 0) => mk(layer::L6, Op::RemoveKeywords, kw::FLYING, 0, 0, ALL_CR),
            (115, 0) => gs(110, s), (116, 0) => gs(115, s), (117, 0) => gs(116, s),
            (118, 0) => mk(layer::L6, Op::AddKeywords, kw::FIRST_STRIKE, 0, 0, s),
            _ => return None,
        })
    }
    fn part_filter(&self, r: u16, i: u8) -> Option<&ProgFilter> {
        match (r, i) {
            (SHIELD | LOOP_TRAMPLE | FLY_TRAMPLE, 0) => Some(&FLY_F),
            (STRIKE_LORD, 0) => Some(&FS_F),
            (SIZE_READ, 0) => Some(&POW3_F),
            (114, 0) => Some(&TRAMPLE_F),
            _ => None,
        }
    }
}

struct World { g: Box<St>, d: Box<Dv>, w: Box<Scratch>, next_slot: u32, next_ce: u32 }
#[rustfmt::skip]
impl World {
    fn new() -> Self { Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), w: Box::new(Scratch::ZERO), next_slot: 0, next_ce: 0 } }
    fn em_j<J: Journal>(&mut self, ev: Event, p: &[u16]) { emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, p).unwrap(); }
    fn em(&mut self, ev: Event, p: &[u16]) { self.em_j::<NoJournal>(ev, p); }
    fn spawn(&mut self, card: u16, o: u8) -> usize {
        let si = self.next_slot; self.next_slot += 1;
        self.em(Event::zone_move(0, si, pack_dest(zone::battlefield(N), Pos::Bottom), Cause::Create).with_b(u32::from(card) | u32::from(o) << 24), &[]);
        si as usize
    }
    fn obj(&self, si: usize) -> u32 { self.g.obj(si as u16).unwrap().to_u32() }
    fn attach(&mut self, a: usize, h: usize) { self.em(Event::new(K::Attach, 0).with_a(self.obj(a)).with_b(self.obj(h)), &[]); }
    fn destroy(&mut self, si: usize, o: u8) { self.em(Event::zone_move(0, self.obj(si), pack_dest(zone::graveyard(usize::from(o)), Pos::Bottom), Cause::Destroy), &[]); }
    fn tap(&mut self, si: usize, t: bool) { self.em(Event::new(if t { K::Tap } else { K::Untap }, 0).with_a(self.obj(si)), &[]); }
    fn turn(&mut self, s: u8) { self.em(Event::new(K::TurnBegin, 0).with_seat(s), &[]); }
    fn add_rec(&mut self, src: usize, scope: u32, routine: u16, ctl: u8) {
        let mut r = CeRecord::ZERO; (r.src, r.scope, r.routine, r.layer) = (self.obj(src), scope, routine, layer::L6); r.set_controller(ctl);
        let mut p = [0u16; RECORD_WORDS]; assert!(record_to_words(&r, &mut p));
        let k = self.next_ce; self.next_ce += 1; self.em(Event::new(K::CeAdd, 0).with_c(k), &p);
    }
    fn pull(&mut self) -> Result<(), DeriveError> { chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).map(|_| ()) }
    fn sync(&mut self) {
        self.pull().unwrap();
        let (mut fresh, mut sw) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        chars::pull(&*self.g, &mut *fresh, &Prog, &mut *sw).unwrap();
        for si in 0..self.next_slot as usize {
            let (i, f) = (chars::get(&self.d.view(), si).unwrap(), chars::get(&fresh.view(), si).unwrap());
            assert_eq!((i.power, i.toughness, i.flags, i.signature, i.granted), (f.power, f.toughness, f.flags, f.signature, f.granted), "slot {si}");
        }
    }
    /// Touches `slot` incrementally (destroy + rollback) and verifies incremental == rebuild at both ends.
    fn sync_rollback(&mut self, slot: usize, owner: u8) {
        self.sync();
        let mark = open_mark::<Undo, (), St>(&mut self.g, &()).unwrap();
        let ev = Event::zone_move(0, self.obj(slot), pack_dest(zone::graveyard(usize::from(owner)), Pos::Bottom), Cause::Destroy);
        self.em_j::<Undo>(ev, &[]);
        self.sync();
        rollback::<Undo, (), St>(&mut self.g, &mut self.d, &mut (), mark, &mut [], &[]).unwrap();
        self.sync();
    }
    fn pt(&self, si: usize) -> (i16, i16) { let v = self.d.view(); (chars::power(&v, si).unwrap(), chars::toughness(&v, si).unwrap()) }
    fn kw(&self, si: usize, bit: u64) -> bool { chars::keywords(&chars::get(&self.d.view(), si).unwrap()) & bit != 0 }
    fn flying(&self, si: usize) -> bool { self.kw(si, kw::FLYING) }
}

#[test] #[rustfmt::skip]
fn aura_on_equipment_controller_and_removal() {
    let mut w = World::new(); let (bear, equip, aura) = (w.spawn(BEAR, 0), w.spawn(EQUIP, 0), w.spawn(EQ_BUFF, 0));
    w.attach(equip, bear); w.attach(aura, equip); w.sync(); assert_eq!((w.pt(bear), w.flying(bear)), ((4, 4), true));
    let bear2 = w.spawn(BEAR, 0); w.attach(equip, bear2); w.sync(); assert_eq!((w.pt(bear), w.flying(bear), w.pt(bear2), w.flying(bear2)), ((2, 2), false, (4, 4), true));
    w.destroy(aura, 0); w.sync(); assert_eq!((w.pt(bear2), w.flying(bear2)), ((2, 2), false));
    let aura2 = w.spawn(EQ_BUFF, 0); w.attach(aura2, equip);
    let (mut d, mut sw) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO)); trig_index::pull(&*w.g, &mut *d, &Prog, &mut *sw).unwrap();
    assert_eq!(act_sets::granted_abilities(&Prog, &d.view(), equip).count(), 0);
    let mut w2 = World::new(); let (p0, p1, p1b, a) = (w2.spawn(BEAR, 0), w2.spawn(BEAR, 1), w2.spawn(BEAR, 1), w2.spawn(ANTHEM, 0));
    w2.attach(a, p1); w2.sync(); assert_eq!((w2.pt(p0), w2.pt(p1), w2.pt(p1b)), ((2, 2), (3, 3), (3, 3)));
    let steal = w2.spawn(STEAL, 0); w2.attach(steal, p1); w2.sync(); assert_eq!((w2.pt(p0), w2.pt(p1), w2.pt(p1b)), ((3, 3), (3, 3), (2, 2)));
    let mut w3 = World::new(); let (b, g1, hush) = (w3.spawn(BEAR, 0), w3.spawn(SELF_7C, 0), w3.spawn(HUSH, 0));
    w3.attach(g1, b); w3.attach(hush, b); w3.sync(); assert_eq!(w3.pt(b), (2, 2)); // CR 113.10b
    let g2 = w3.spawn(SELF_7C, 0); w3.attach(g2, b); w3.sync(); assert_eq!(w3.pt(b), (4, 4)); // CR 113.10c
    w3.destroy(hush, 0); w3.sync(); assert_eq!(w3.pt(b), (6, 6)); // two instances apply twice
    let mut w4 = World::new(); let (b, eq, a, h) = (w4.spawn(BEAR, 0), w4.spawn(EQUIP, 0), w4.spawn(EQ_BUFF, 0), w4.spawn(HUSH, 0));
    w4.attach(eq, b); w4.attach(a, eq); w4.attach(h, eq); w4.sync_rollback(h, 0);
    assert_eq!((w4.pt(b), w4.flying(b)), ((2, 2), false)); // CR 613.8a, 113.10b
    let a2 = w4.spawn(EQ_BUFF, 0); w4.attach(a2, eq); w4.sync_rollback(a2, 0);
    assert_eq!((w4.pt(b), w4.flying(b)), ((4, 4), true)); // CR 113.10c (later grant)
}

#[test] #[rustfmt::skip]
fn conditions_rules_record_timestamp_capacity_and_unbuilt() {
    let mut w = World::new(); let bear = w.spawn(BEAR, 0); let rule = w.spawn(RULE, 0); w.attach(rule, bear); w.sync();
    assert_ne!(chars::get(&w.d.view(), bear).unwrap().flags & ch_flag::CANT_ATTACK, 0);
    w.turn(0); let turn = w.spawn(TURN, 0); w.attach(turn, bear); w.sync(); assert_eq!(w.pt(bear), (5, 2));
    w.turn(1); w.sync(); assert_eq!(w.pt(bear), (2, 2));
    let untap = w.spawn(UNTAP, 0); w.attach(untap, bear); w.sync(); assert_eq!(w.pt(bear), (2, 6));
    w.tap(bear, true); w.sync(); assert_eq!(w.pt(bear), (2, 2)); w.tap(bear, false); w.sync(); assert_eq!(w.pt(bear), (2, 6));
    let m = w.spawn(FLY_COND, 0); w.attach(m, bear); w.sync(); assert_eq!(w.pt(bear), (2, 6));
    let fly = w.spawn(FLY, 0); w.attach(fly, bear); w.sync(); assert_eq!(w.pt(bear), (4, 6));
    let ctrl = w.spawn(CTRL, 0); w.attach(ctrl, bear); w.sync(); assert_eq!(w.pt(bear), (4, 6));
    let ally = w.spawn(BEAR, 0); w.sync(); assert_eq!((w.pt(bear), w.pt(ally)), ((5, 7), (2, 2)));
    let scope = w.obj(ally); w.add_rec(ally, scope, REC_ANTHEM, 0); w.sync(); assert_eq!((w.pt(bear), w.pt(ally)), ((6, 8), (3, 3)));
    let fwd: &dyn Program = &&Prog; assert_eq!((fwd.granted_static(105), fwd.granted_static(999)), (Prog.granted_static(105), None));
    let mut wt = World::new(); let (old, _b, _s1, new) = (wt.spawn(BEAR, 0), wt.spawn(SET_5, 0), wt.spawn(SET_1, 0), wt.spawn(BEAR, 0));
    wt.sync(); assert_eq!((wt.pt(old), wt.pt(new)), ((1, 1), (5, 5))); // CR 613.7a
    // CR 113.10a: each of 40 creatures has both parts of the one grant, and of a second one.
    let mut wc = World::new(); let _bm = wc.spawn(MULTI, 0); let bears: Vec<usize> = (0..40).map(|_| wc.spawn(BEAR, 0)).collect(); wc.sync();
    for &b in &bears { assert_eq!((wc.pt(b), wc.flying(b)), ((3, 3), true)); }
    wc.spawn(MULTI, 0); wc.sync();
    for &b in &bears { assert_eq!((wc.pt(b), wc.flying(b)), ((4, 4), true)); }
    let mut we = World::new(); let (be, early) = (we.spawn(BEAR, 0), we.spawn(EARLY, 0)); we.attach(early, be);
    assert_eq!(we.pull(), Err(DeriveError::NotBuilt(ViewId::Chars)));
    let mut wd = World::new(); let (bd, l, _h, fl) = (wd.spawn(BEAR, 0), wd.spawn(LORD_FLY, 0), wd.spawn(ALL_HUSH, 0), wd.spawn(GRANT_FLY, 0));
    wd.attach(fl, bd); wd.sync_rollback(fl, 0);
    assert_eq!((wd.flying(bd), wd.flying(l)), (true, false)); // CR 613.8a, 613.7: fl > _h > l
    let h2 = wd.spawn(ALL_HUSH, 0); wd.sync_rollback(h2, 0);
    assert!(!wd.flying(bd)); // later RemoveAll strips granted static
}

/// CR 613.8: a layer ordered by dependency looks at each object's ability by itself: layer 7 beside a
/// static that reads power, layer 6 beside a removal of all abilities. 30 creatures with two such
/// grants play; 40 of them have more effects than one order holds: a counted stall, never a wrong size.
#[test]
fn two_grants_to_many_creatures_in_dependency_order() {
    for (beside, size, flying) in [(SIZE_READ, (4, 5), true), (ALL_HUSH, (2, 2), false)] {
        for (n, plays) in [(30, true), (40, false)] {
            let mut w = World::new();
            let bears: Vec<usize> = (0..n).map(|_| w.spawn(BEAR, 0)).collect();
            for c in [MULTI, MULTI, beside] {
                w.spawn(c, 0);
            }
            if !plays {
                assert_eq!(w.pull(), Err(DeriveError::Capacity(ViewId::Chars)));
                continue;
            }
            w.sync();
            for &b in &bears {
                assert_eq!((w.pt(b), w.flying(b)), (size, flying), "beside {beside}");
            }
        }
    }
}

/// Boards 2a and 2d (CR 613.8a, 613.8c, 613.7a): an older flying-filtered
/// static waits for a newer Aura that grants an Equipment "equipped creature
/// has flying", both alone (2a) and beside an unrelated `RemoveAll` (2d), and
/// with the timestamps reversed.
#[test]
fn board_2a_and_2d_granted_flying_on_equipment_orders_with_older_static() {
    for (reverse, with_hush) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut w = World::new();
        let (bear, equip) = (w.spawn(BEAR, 0), w.spawn(EQUIP, 0));
        w.attach(equip, bear);
        let aura = if reverse {
            let a = w.spawn(EQ_FLY, 0);
            w.attach(a, equip);
            let _shield = w.spawn(SHIELD, 0);
            a
        } else {
            let _shield = w.spawn(SHIELD, 0);
            let a = w.spawn(EQ_FLY, 0);
            w.attach(a, equip);
            a
        };
        if with_hush {
            let other = w.spawn(BEAR, 1);
            let h = w.spawn(HUSH, 1);
            w.attach(h, other);
        }
        w.sync_rollback(aura, 0);
        assert!(w.kw(bear, kw::FLYING), "rev={reverse} hush={with_hush}: flying");
        assert!(
            w.kw(bear, kw::INDESTRUCTIBLE),
            "rev={reverse} hush={with_hush}: indestructible"
        );
    }
}

/// Board 2b (CR 613.8a, 113.10b): an older flying-filtered static waits for a
/// newer Aura that grants itself "enchanted creature loses flying", in both
/// timestamp orders.
#[test]
fn board_2b_granted_lose_flying_orders_with_older_static() {
    for reverse in [false, true] {
        let mut w = World::new();
        let flyer = w.spawn(FLYER, 0);
        let aura = if reverse {
            let a = w.spawn(LOSE_FLY_AURA, 1);
            w.attach(a, flyer);
            let _shield = w.spawn(SHIELD, 0);
            a
        } else {
            let _shield = w.spawn(SHIELD, 0);
            let a = w.spawn(LOSE_FLY_AURA, 1);
            w.attach(a, flyer);
            a
        };
        w.sync_rollback(aura, 1);
        assert!(!w.kw(flyer, kw::FLYING), "rev={reverse}: lost flying");
        assert!(
            !w.kw(flyer, kw::INDESTRUCTIBLE),
            "rev={reverse}: lost indestructible"
        );
    }
}

/// Board 2c (CR 613.8a, 611.3a): an older first-strike-filtered static waits
/// for a newer resolved effect granting "during your turn, this creature has
/// first strike", on your turn and off your turn, in both timestamp orders.
#[test]
fn board_2c_resolved_grant_during_your_turn_orders_with_older_static() {
    for reverse in [false, true] {
        let mut w = World::new();
        w.turn(0);
        let bear = w.spawn(BEAR, 0);
        let scope = w.obj(bear);
        let lord = if reverse {
            w.add_rec(bear, scope, REC_TURN_FS, 0);
            w.spawn(STRIKE_LORD, 0)
        } else {
            let l = w.spawn(STRIKE_LORD, 0);
            w.add_rec(bear, scope, REC_TURN_FS, 0);
            l
        };
        w.sync_rollback(lord, 0);
        assert!(w.kw(bear, kw::FIRST_STRIKE), "rev={reverse}: first strike on own turn");
        assert!(w.kw(bear, kw::DOUBLE_STRIKE), "rev={reverse}: double strike on own turn");
        w.turn(1);
        w.sync();
        assert!(!w.kw(bear, kw::FIRST_STRIKE), "rev={reverse}: no first strike on opp turn");
        assert!(!w.kw(bear, kw::DOUBLE_STRIKE), "rev={reverse}: no double strike on opp turn");
    }
}

/// Board `size` (CR 613.8a, 613.4c): an older L7c static reading power waits
/// for a newer L6 grant whose L7c static pumps power into range, in both
/// timestamp orders.
#[test]
fn board_size_layer7c_power_filter_waits_for_granted_pump() {
    for reverse in [false, true] {
        let mut w = World::new();
        let bear = w.spawn(BEAR, 0);
        let aura = if reverse {
            let a = w.spawn(SELF_7C, 0);
            w.attach(a, bear);
            let _reader = w.spawn(SIZE_READ, 0);
            a
        } else {
            let _reader = w.spawn(SIZE_READ, 0);
            let a = w.spawn(SELF_7C, 0);
            w.attach(a, bear);
            a
        };
        w.sync_rollback(aura, 0);
        assert_eq!(w.pt(bear), (4, 5), "rev={reverse}: 2/2 + 2/2 + 0/1 = 4/5");
    }
}

/// CR 613.8b: a dependency loop between a printed static ("creatures with
/// flying lose trample") and a granted static ("creatures with trample lose
/// flying") falls back to timestamp order: the older one applies first and
/// keeps the other keyword alive.
#[test]
fn granted_static_dependency_loop_falls_back_to_timestamp() {
    for grant_first in [true, false] {
        let mut w = World::new();
        let both = w.spawn(TRAMPLER, 0); // 2/2 flying, trample
        let host = w.spawn(BEAR, 0);
        let aura = if grant_first {
            let a = w.spawn(LOOP_GRANT_FLY, 0);
            w.attach(a, host);
            let _lt = w.spawn(LOOP_TRAMPLE, 0);
            a
        } else {
            let _lt = w.spawn(LOOP_TRAMPLE, 0);
            let a = w.spawn(LOOP_GRANT_FLY, 0);
            w.attach(a, host);
            a
        };
        w.sync_rollback(aura, 0);
        assert_eq!(
            (w.kw(both, kw::FLYING), w.kw(both, kw::TRAMPLE)),
            (!grant_first, grant_first),
            "grant_first={grant_first}"
        );
    }
}

/// CR 613.8a: a static ("creatures you control with flying have trample"), a
/// newer effect that removes trample from all creatures, and a still newer
/// grant whose static gives flying only to an opponent's creature (which the
/// first static cannot reach): the first static must NOT wait for the grant,
/// so your flyer loses trample.
#[test]
fn static_does_not_wait_for_newer_grant_outside_its_reach() {
    let mut w = World::new();
    let my_flyer = w.spawn(FLYER, 0);
    let opp_bear = w.spawn(BEAR, 1);
    let _ft = w.spawn(FLY_TRAMPLE, 0); // ts older: your flyers have trample
    let _lt = w.spawn(LOSE_TRAMPLE, 1); // ts middle: creatures lose trample
    let aura = w.spawn(GRANT_FLY, 1); // ts newer: opponent's bear has flying
    w.attach(aura, opp_bear);
    w.sync_rollback(aura, 1);
    assert!(w.kw(opp_bear, kw::FLYING), "opponent bear gets flying");
    assert!(
        !w.kw(my_flyer, kw::TRAMPLE),
        "FLY_TRAMPLE must not wait past LOSE_TRAMPLE for an unreachable grant"
    );
}

/// CR 613.8a: a nested `Op::GrantStatic` (depth >= 2; real cards are depth 1)
/// is refused uniformly with a counted capacity stall.
#[test]
fn nested_grants_refused_with_capacity() {
    for card in [NEST2, NEST3, NEST4] {
        let mut w = World::new();
        let bear = w.spawn(BEAR, 0);
        let _shield = w.spawn(SHIELD, 0);
        let aura = w.spawn(card, 0);
        w.attach(aura, bear);
        assert_eq!(w.pull(), Err(DeriveError::Capacity(ViewId::Chars)), "card {card}");
    }
}

/// CR 113.10b, 613.8a: an older Aura granting a flying-reading static to a host
/// beside a middle RemoveAll on that host and a newer flying giver: the Aura
/// must not be delayed past RemoveAll, so RemoveAll strips the granted static.
#[test]
fn grant_before_hush_and_newer_keyword_giver_is_still_stripped() {
    let mut w = World::new();
    let host = w.spawn(BEAR, 0);
    let other = w.spawn(BEAR, 0);
    let aura = w.spawn(LOOP_GRANT_FLY, 0); // ts1: grants host a keyword-filtered static
    w.attach(aura, host);
    let hush = w.spawn(HUSH, 1); // ts2: host loses all abilities
    w.attach(hush, host);
    let _fly = w.spawn(LORD_FLY, 0); // ts3: creatures have flying
    let _t = w.spawn(TRAMPLER, 0);
    w.sync_rollback(hush, 1);
    assert!(w.kw(_t, kw::FLYING), "ts2 hush stripped host's ts1 granted static");
    let _ = other;
}
