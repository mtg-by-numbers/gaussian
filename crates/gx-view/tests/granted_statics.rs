//! Granted static abilities as walk-made entries (CR 113.10, 113.10b, 113.10c,
//! 613.1f, 613.6, 613.7a, 613.11). Red first: names `Op::GrantStatic` & `Program::granted_static`.

gx_alloc::install!();

#[rustfmt::skip]
use {
    gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT},
    gx_prog::filter::{Clause, Filter as ProgFilter, patch},
    gx_state::event::{Event, EventKind as K, emit, emit::{RECORD_WORDS, record_to_words}},
    gx_state::{journal::NoJournal, scratch::n4::Scratch, store::{d06_layers::CeRecord, n4::{Derived as Dv, N, Store as St}}},
    gx_state::zone::{self, Cause, Pos, pack_dest},
    gx_view::{act_sets, ce::part::{Face, Filter, GrantedStatic, Op, Part, Program, Rel, Static, attach, layer, static_cond}},
    gx_view::{chars::{self, ch_flag, kw}, derive::{Buffer, DeriveError, ViewId}, trig_index},
};

// 1 Bear, 2 Equip, 3..=15 Auras (routine = card), 16..=20 Globals/Lord, 30 CeRecord.
#[rustfmt::skip]
mod id {
    pub const BEAR: u16 = 1; pub const EQUIP: u16 = 2; pub const EQ_BUFF: u16 = 3; pub const ANTHEM: u16 = 4; pub const HUSH: u16 = 5;
    pub const RULE: u16 = 6; pub const TURN: u16 = 7; pub const UNTAP: u16 = 8; pub const FLY_COND: u16 = 9; pub const CTRL: u16 = 10;
    pub const FLY: u16 = 11; pub const EARLY: u16 = 12; pub const STEAL: u16 = 13; pub const SELF_7C: u16 = 14; pub const GRANT_FLY: u16 = 15;
    pub const MULTI: u16 = 16; pub const ALL_HUSH: u16 = 17; pub const LORD_FLY: u16 = 18; pub const SET_1: u16 = 19; pub const SET_5: u16 = 20;
    pub const REC_ANTHEM: u16 = 30;
}
use id::*;

#[rustfmt::skip]
const ST: [[Static; 1]; 21] = {
    let (mut a, mut i) = ([[Static { routine: 0, parts: 1, zones: 0 }]; 21], 0);
    while i < 21 { a[i][0].routine = i as u16; i += 1; } a
};
#[rustfmt::skip]
const FLY_F: ProgFilter = {
    let (mut f, b) = (ProgFilter::ANY, (kw::FLYING as u128) << gx_prog::filter::sig::KEYWORDS);
    f.clauses[0] = Clause { mask: b, want: b, patch: patch::NONE }; f.n = 1; f
};
#[rustfmt::skip]
const ALL_CR: Filter = Filter { self_only: false, types_any: CREATURE, ctl: Rel::Any, other: false, attached: false };
const YOUR_CR: Filter = Filter { ctl: Rel::You, ..ALL_CR };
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
            EQ_BUFF..=GRANT_FLY => Face { types: ENCHANTMENT, attach: attach::AURA, enchant: CREATURE | ARTIFACT, name, ..Face::default() },
            MULTI | ALL_HUSH | SET_1 | SET_5 => Face { types: ENCHANTMENT, name, ..Face::default() },
            _ => Face { types: CREATURE, power: 2, toughness: 2, name, ..Face::default() },
        }
    }
    fn has_rules(&self) -> bool { true }
    fn has_static_conds(&self) -> bool { true }
    fn has_dynamic_static_conds(&self) -> bool { true }
    fn statics(&self, c: u16, _: u8) -> &[Static] { if c >= EQ_BUFF && (c as usize) < ST.len() { &ST[c as usize] } else { &[] } }
    fn granted_static(&self, r: u16) -> Option<GrantedStatic<'_>> {
        Some(match r {
            100 | 108 => GrantedStatic::new(2, static_cond::NONE), 101 | 102 | 107 | 109 | 110 | 111 => GrantedStatic::new(1, static_cond::NONE),
            103 => GrantedStatic::new(1, static_cond::DURING_YOUR_TURN), 104 => GrantedStatic::new(1, static_cond::SOURCE_UNTAPPED),
            105 => GrantedStatic { parts: 1, cond: static_cond::SOURCE_MATCHES, cond_arg: (0, 0), cond_filter: Some(&FLY_F) },
            106 => GrantedStatic { parts: 1, cond: static_cond::CONTROLS_AT_LEAST, cond_arg: (CREATURE, 2), cond_filter: None }, _ => return None,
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
            (SET_5, 0) => gs(111, ALL_CR), (REC_ANTHEM, 0) => gs(101, s), (100, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, a),
            (100, 1) => mk(layer::L7C, Op::ModPt, 0, 2, 2, a), (101, 0) => mk(layer::L7C, Op::ModPt, 0, 1, 1, YOUR_CR),
            (102, 0) => mk(layer::RULES, Op::Rule, u64::from(ch_flag::CANT_ATTACK >> 4), 0, 0, s), (103, 0) => mk(layer::L7C, Op::ModPt, 0, 3, 0, s),
            (104, 0) => mk(layer::L7C, Op::ModPt, 0, 0, 4, s), (105, 0) => mk(layer::L7C, Op::ModPt, 0, 2, 0, s), (106, 0) => mk(layer::L7C, Op::ModPt, 0, 1, 1, s),
            (107, 0) => mk(layer::L4, Op::AddTypes, u64::from(ARTIFACT), 0, 0, s), (108, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, s),
            (108, 1) => mk(layer::L7C, Op::ModPt, 0, 1, 1, s), (109, 0) => mk(layer::L7C, Op::ModPt, 0, 2, 2, s),
            (110, 0) => mk(layer::L6, Op::AddKeywords, kw::FLYING, 0, 0, s), (111, 0) => mk(layer::L7B, Op::SetPt, 0, 5, 5, s), _ => return None,
        })
    }
}

struct World { g: Box<St>, d: Box<Dv>, w: Box<Scratch>, next_slot: u32, next_ce: u32 }
#[rustfmt::skip]
impl World {
    fn new() -> Self { Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), w: Box::new(Scratch::ZERO), next_slot: 0, next_ce: 0 } }
    fn em(&mut self, ev: Event, p: &[u16]) { emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, p).unwrap(); }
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
    fn pt(&self, si: usize) -> (i16, i16) { let v = self.d.view(); (chars::power(&v, si).unwrap(), chars::toughness(&v, si).unwrap()) }
    fn flying(&self, si: usize) -> bool { chars::keywords(&chars::get(&self.d.view(), si).unwrap()) & kw::FLYING != 0 }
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
    w4.attach(eq, b); w4.attach(a, eq); w4.attach(h, eq); w4.sync(); assert_eq!((w4.pt(b), w4.flying(b)), ((4, 4), true)); // CR 613.6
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
    let mut wc = World::new(); let _bm = wc.spawn(MULTI, 0); for _ in 0..33 { wc.spawn(BEAR, 0); }
    assert_eq!(wc.pull(), Err(DeriveError::Capacity(ViewId::Chars)));
    let mut we = World::new(); let (be, early) = (we.spawn(BEAR, 0), we.spawn(EARLY, 0)); we.attach(early, be);
    assert_eq!(we.pull(), Err(DeriveError::NotBuilt(ViewId::Chars)));
    let mut wd = World::new(); let (bd, _l, _h, fl) = (wd.spawn(BEAR, 0), wd.spawn(LORD_FLY, 0), wd.spawn(ALL_HUSH, 0), wd.spawn(GRANT_FLY, 0));
    wd.attach(fl, bd); assert_eq!(wd.pull(), Err(DeriveError::NotBuilt(ViewId::Chars)));
}
