//! Tests for `SeatView` completeness (`§3` observation contract).

gx_alloc::install!();

use gx_core::control::combat::require::SKIP_UNTAP_BIT;
use gx_core::control::{DecisionKind, Topic};
use gx_core::marks::link;
use gx_encode::facts::CardFacts;
use gx_encode::kit::{permute, restore};
use gx_prog::chosen::kind;
use gx_encode::view::{ActiveCe, Board, CeScope, ChosenMarks, GrantedAbility, LinkedObject, Named, ObjectMark, Pending, SeatView};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, combat_at, dur, face_change, record_to_words, with_protector};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived, N, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, copy_val, face_down, layer, layout, zone_bit};
use gx_view::chars::{self, LANDWALK_ARG, PROTECTION_ARG, PROTECTION_FILTERED, PROTECTION_ID_ARG, ch_flag, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

const BEAR: u16 = 1;
const DFC: u16 = 2;
const ANTHEM: u16 = 3;
const CDA_CARD: u16 = 4;
const SECRET: u16 = 5;
const ST_ANTHEM: [Static; 1] = [Static { routine: 100, parts: 1, zones: 0 }];
const ST_CDA: [Static; 1] = [Static { routine: 101, parts: 1, zones: zone_bit::ALL }];

struct Prog;
impl Program for Prog {
    fn layout(&self, card: u16) -> u8 { if card == DFC { layout::MODAL } else { layout::NORMAL } }
    fn face(&self, card: u16, face: u8) -> Face {
        let mut f = Face { types: ty::CREATURE, power: 2, toughness: 2, mana_value: 2, name: u32::from(card), ..Face::default() };
        match (card, face) {
            (DFC, 1) => (f.power, f.toughness, f.name) = (4, 5, 21),
            (ANTHEM, _) => (f.types, f.power, f.toughness, f.mana_value) = (ty::ENCHANTMENT, 0, 0, 3),
            (SECRET, _) => (f.power, f.toughness, f.mana_value) = (7, 7, 7),
            _ => {}
        }
        f
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] { match card { ANTHEM => &ST_ANTHEM, CDA_CARD => &ST_CDA, _ => &[] } }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 { return None; }
        let p = |l, op, arg, pt, cda, filter| Part { ext: 0, layer: l, op, arg, p: pt, t: pt, from_regs: false, cda, filter };
        let d = Filter::default();
        let prot = kw::PROTECTION | (u64::from(PROTECTION_FILTERED | 0x05) << PROTECTION_ARG) | (9 << PROTECTION_ID_ARG);
        let no_untap = u64::from(ch_flag::spare::CANT_UNTAP) << ch_flag::RULE_SPARE_SHIFT;
        Some(match routine {
            100 => p(layer::L7C, Op::ModPt, 0, 1, false, Filter { types_any: ty::CREATURE, ..d }),
            101 => p(layer::L7A, Op::SetPt, 0, 6, true, Filter { self_only: true, ..d }),
            102 => p(layer::L7C, Op::ModPt, 0, 3, false, d),
            103 => p(layer::L6, Op::GrantTrigger, 701, 0, false, d),
            104 => p(layer::L6, Op::GrantActivated, 702, 0, false, d),
            105 => p(layer::L6, Op::AddKeywords, prot, 0, false, d),
            106 => p(layer::L6, Op::AddKeywords, kw::LANDWALK | (0x04 << LANDWALK_ARG), 0, false, d),
            107 => p(layer::L6, Op::RemoveAll, 0, 0, false, d),
            108 => p(layer::L6, Op::Rule, no_untap, 0, false, d),
            109 => p(layer::L1A, Op::Copy, 0, 0, false, d),
            _ => return None,
        })
    }
}

struct World(Box<Store>, Box<Derived>, Box<Scratch>, u32);
impl World {
    fn new() -> Self { Self(Box::new(Store::EMPTY), Box::new(Derived::ZERO), Box::new(Scratch::ZERO), 0) }
    fn em(&mut self, ev: Event, p: &[u16]) { emit::<NoJournal, (), Store>(&mut self.0, &mut self.1, &mut (), &ev, p).unwrap(); }
    fn mk(&mut self, slot: u32, z: u8, owner: u8, card: u16) -> u32 {
        self.em(Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create).with_b(u32::from(card) | u32::from(owner) << 24), &[]);
        self.0.obj(slot as u16).unwrap().to_u32()
    }
    fn ce(&mut self, rec: CeRecord, locked: &[usize]) {
        const SW: usize = gx_state::store::n4::S / 32;
        let mut p = [0u16; RECORD_WORDS + 2 * SW];
        assert!(record_to_words(&rec, &mut p));
        let len = if locked.is_empty() { RECORD_WORDS } else {
            let mut w = [0u32; SW];
            for &s in locked { w[s / 32] |= 1u32 << (s % 32); }
            for (i, x) in w.into_iter().enumerate() { (p[RECORD_WORDS + 2 * i], p[RECORD_WORDS + 2 * i + 1]) = (x as u16, (x >> 16) as u16); }
            RECORD_WORDS + 2 * SW
        };
        let k = self.3;
        self.3 += 1;
        self.em(Event::new(K::CeAdd, 0).with_c(k), &p[..len]);
    }
    fn link(&mut self, o: u32, id: u16, v: u16) { self.em(Event::new(K::LinkSet, 0).with_a(o).with_b(u32::from(id) | u32::from(v) << 16), &[]); }
    fn pull(&mut self) { chars::pull(&*self.0, &mut *self.1, &Prog, &mut *self.2).unwrap(); }
    fn rebuild(&mut self) { *self.1 = Derived::ZERO; self.pull(); }
    fn rec(src: u32, scope: u32, routine: u16, layer: u8, ctl: u8, dur_kind: u8) -> CeRecord {
        let mut r = CeRecord::ZERO;
        (r.src, r.scope, r.routine, r.layer, r.dur_kind) = (src, scope, routine, layer, dur_kind);
        r.set_controller(ctl);
        r
    }
}

#[test]
fn granted_abilities_and_continuous_effects() {
    // Part 1: Layer-6 granted trigger/activated/protection/landwalk, RemoveAll, face-down BF vs exile.
    let mut w = World::new();
    let (bf, fd_bf, fd_ex) = (w.mk(0, zone::battlefield(N), 0, BEAR), w.mk(1, zone::battlefield(N), 1, SECRET), w.mk(2, zone::exile(N), 1, SECRET));
    w.em(Event::new(K::TurnFaceDown, 0).with_a(fd_bf), &[]);
    (w.0.slots[2].status, w.0.slots[2].known) = (w.0.slots[2].status | status::FACE_DOWN, 1 << 1);
    for r in [103, 104, 105, 106] { for sc in [bf, fd_bf, fd_ex] { w.ce(World::rec(bf, sc, r, layer::L6, 0, dur::END_OF_TURN), &[]); } }
    w.pull();
    let want = vec![GrantedAbility::Routine(701), GrantedAbility::Routine(702), GrantedAbility::Protection(9), GrantedAbility::Landwalk(0x04)];
    let get = |w: &mut World, seat, at| { let mut out = Vec::new(); SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat).granted_abilities(at, |g| out.push(g)); out };
    assert_eq!((get(&mut w, 0, 0), get(&mut w, 0, 1), get(&mut w, 0, 2), get(&mut w, 1, 2)), (want.clone(), want.clone(), vec![], want.clone()));
    w.ce(World::rec(bf, bf, 107, layer::L6, 0, dur::END_OF_TURN), &[]);
    w.pull();
    assert_eq!((get(&mut w, 0, 0), get(&mut w, 0, 1)), (vec![], want));

    // Part 2: Active `ce` + negative CDA redaction proof + face-down CopyVal + kit::permute.
    let build = |hidden_cdas: bool| {
        let mut w = World::new();
        let (tgt, ant, anc) = (w.mk(0, zone::battlefield(N), 0, BEAR), w.mk(1, zone::battlefield(N), 0, ANTHEM), w.mk(2, zone::battlefield(N), 1, BEAR));
        w.mk(3, zone::library(1), 1, BEAR);
        if hidden_cdas { w.mk(4, zone::library(1), 1, CDA_CARD); w.mk(5, zone::hand(1), 1, CDA_CARD); }
        let mut pump = World::rec(ant, ce_scope::SET, 102, layer::L7C, 1, dur::UNTIL_STEP);
        (pump.until, pump.regs) = (42, [3, 3, 0]);
        w.ce(pump, &[0, 3]);
        let mut watch = World::rec(anc, tgt, 108, layer::L6, 2, dur::WHILE_ON_BATTLEFIELD);
        watch.until = anc;
        w.ce(watch, &[]);
        let mut fdc = World::rec(anc, tgt, 109, layer::L1A, 1, dur::INDEFINITE);
        fdc.set_flags(ce_flag::COPY);
        fdc.regs = copy_val::to_regs(copy_val::pack(SECRET, copy_val::PROFILE | face_down::CLOAK, 0));
        w.ce(fdc, &[]);
        w.pull();
        w
    };
    let (mut plain, mut hid) = (build(false), build(true));
    assert_eq!(gx_view::ce::count(&hid.1.view()), gx_view::ce::count(&plain.1.view()) + 2);
    let snap = |w: &mut World, seat| -> (Vec<ActiveCe>, Vec<u16>) {
        let v = SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat);
        let (mut ces, mut locked) = (Vec::new(), Vec::new());
        v.continuous_effects(|c| ces.push(c));
        v.ce_locked_targets(0, |p| locked.push(p));
        (ces, locked)
    };
    let (p0, l0) = snap(&mut plain, 0);
    assert_eq!((p0.clone(), l0.clone()), snap(&mut hid, 0));
    assert_eq!(l0, vec![0]);
    let (s1, _) = snap(&mut hid, 1);
    assert_eq!((s1.len(), s1.iter().any(|c| c.is_static && c.routine == 101)), (p0.len() + 1, true));
    let find = |r| p0.iter().find(|c| c.routine == r).unwrap();
    assert_eq!((find(109).regs[0], find(109).controller), (0, Some(1)));
    assert_eq!((find(102).scope, find(102).value, find(102).until_num), (CeScope::LockedSet(0), 0, 42));
    assert_eq!((find(108).controller, find(108).until_object), (Some(2), Named::Object(2)));
    for seed in 1..=4u64 {
        let u = permute(&mut *hid.0, 0, seed * 0x9e37_79b9);
        hid.rebuild();
        let after = snap(&mut hid, 0);
        restore(&mut *hid.0, &u);
        hid.rebuild();
        assert_eq!(after, (p0.clone(), l0.clone()));
    }
}

/// CR 611.2a: of an effect "until the end of your next turn" a seat sees whether it was made this turn, so
/// that this turn does not end it, and never the number of a turn.
#[test]
fn an_effect_until_the_end_of_your_next_turn_shows_whether_it_was_made_this_turn() {
    let mut w = World::new();
    let o = w.mk(0, zone::battlefield(N), 0, BEAR);
    w.em(Event::new(K::TurnBegin, 1).with_seat(0), &[]);
    let now = w.0.turn_plan.turn_no;
    assert!(now > 0);
    for until in [now, now - 1] {
        let mut r = World::rec(o, o, 105, layer::L6, 0, dur::END_OF_YOUR_NEXT_TURN);
        r.until = until;
        w.ce(r, &[]);
    }
    w.pull();
    for seat in 0..2 {
        let mut seen = Vec::new();
        SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat)
            .continuous_effects(|c| seen.push((c.dur_kind, c.until_num, c.until_object)));
        let row = |n| (dur::END_OF_YOUR_NEXT_TURN, n, Named::None);
        assert_eq!(seen, [row(1), row(0)]);
    }
}

/// CR 611.2a, 511.3: of an effect "until the next combat phase of that player ends" a seat sees whose combat
/// phase it is, counted from itself, and whether the one it was made in goes on, which does not end it.
#[test]
fn an_effect_until_a_players_next_combat_ends_shows_whose_and_whether_this_one_counts() {
    let mut w = World::new();
    let o = w.mk(0, zone::battlefield(N), 0, BEAR);
    w.em(Event::new(K::TurnBegin, 1).with_seat(1), &[]);
    let (turn, phase) = (w.0.turn_plan.turn_no, w.0.combat[combat_at::PHASE_IX]);
    let active = w.0.turn_plan.active;
    for until in [
        dur::combat_phase(active, phase, turn),
        dur::OF_ITS_CONTROLLER,
    ] {
        let mut r = World::rec(o, o, 105, layer::L6, 0, dur::END_OF_COMBAT_OF);
        r.until = until;
        w.ce(r, &[]);
    }
    w.pull();
    for seat in [0, 1] {
        let mut seen = Vec::new();
        SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat)
            .continuous_effects(|c| seen.push((c.dur_kind, c.until_num, c.until_object)));
        let row = |n| (dur::END_OF_COMBAT_OF, n, Named::None);
        assert_eq!(seen, [row(1), row(0)]);
    }
}

/// CR 611.2a: of an effect that waits for the next turn of a player a seat sees whose turn, counted from itself.
#[test]
fn an_effect_for_a_players_next_turn_shows_whose() {
    let mut w = World::new();
    let o = w.mk(0, zone::battlefield(N), 0, BEAR);
    let mut r = World::rec(o, o, 105, layer::L6, 0, dur::DURING_NEXT_TURN_OF);
    r.until = 1;
    w.ce(r, &[]);
    w.pull();
    for (seat, whose) in [(0, 1), (1, 0)] {
        let mut seen = Vec::new();
        SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat)
            .continuous_effects(|c| seen.push((c.dur_kind, c.until_num, c.until_object)));
        assert_eq!(seen, [(dur::DURING_NEXT_TURN_OF, whose, Named::None)]);
    }
    // Of its object's controller, whoever that is by then: each seat sees that.
    let mut w = World::new();
    let o = w.mk(0, zone::battlefield(N), 0, BEAR);
    r = World::rec(o, o, 105, layer::L6, 0, dur::DURING_NEXT_TURN_OF);
    r.until = dur::OF_ITS_CONTROLLER;
    w.ce(r, &[]);
    w.pull();
    for seat in [0, 1] {
        let mut seen = Vec::new();
        SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat)
            .continuous_effects(|c| seen.push((c.dur_kind, c.until_num)));
        assert_eq!(seen, [(dur::DURING_NEXT_TURN_OF, dur::OF_ITS_CONTROLLER)]);
    }
}

/// CR 607.2d, 614.12a, 708.2: every kind of choice that a permanent keeps is shown to each seat, a player as the
/// viewer counts them, and of a face-down permanent to the seat alone that may look at it.
#[test]
fn every_kind_of_choice_a_permanent_keeps_is_shown() {
    for (i, row) in gx_prog::chosen::ROWS.iter().enumerate() {
        let k = i as u8 + 1;
        assert_eq!(gx_prog::chosen::row(k).map(|r| r.link), Some(row.link));
        let mut w = World::new();
        let (open, down) = (w.mk(0, zone::battlefield(N), 1, BEAR), w.mk(1, zone::battlefield(N), 1, SECRET));
        w.em(Event::new(K::TurnFaceDown, 0).with_a(down).with_cause(face_down::PLAIN), &[]);
        for o in [open, down] {
            w.link(o, row.link, 1);
        }
        w.pull();
        for seat in 0..N as u8 {
            let v = SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat);
            // Seat 1 is so many seats after the viewer.
            let player = (1 + N as u16 - u16::from(seat)) % N as u16;
            let value = match k {
                kind::PLAYER => Some(player),
                // Tag 1 is the object in slot 1, before its first zone change: it is not there.
                kind::OBJECT => None,
                _ => Some(1),
            };
            assert_eq!(v.chosen_marks(0).of(k), value, "kind {k}, seat {seat}");
            assert_eq!(v.chosen_marks(1).of(k), value.filter(|_| seat == 1), "kind {k} face down, seat {seat}");
        }
    }
}

#[test]
fn links_marks_extra_faces_and_zero_alloc() {
    let mut w = World::new();
    let (perm, fd_p, fd_c) = (w.mk(0, zone::battlefield(N), 0, DFC), w.mk(1, zone::battlefield(N), 1, SECRET), w.mk(2, zone::battlefield(N), 1, SECRET));
    w.em(Event::new(K::TurnFaceDown, 0).with_a(fd_p).with_cause(face_down::PLAIN), &[]);
    w.em(Event::new(K::TurnFaceDown, 0).with_a(fd_c).with_cause(face_down::CLOAK), &[]);
    let (ex_pub, ex_hid) = (w.mk(3, zone::exile(N), 0, BEAR), w.mk(4, zone::exile(N), 1, SECRET));
    (w.0.slots[4].status, w.0.slots[4].known) = (w.0.slots[4].status | status::FACE_DOWN, 1 << 1);
    w.mk(5, zone::library(1), 1, BEAR);
    w.em(Event::new(K::SetFace, 0).with_a(perm).with_c(3).with_cause(face_change::CLASS_LEVEL), &[]);
    w.em(Event::new(K::SetFace, 0).with_a(perm).with_c(1).with_cause(face_change::SOLVE), &[]);
    w.0.slots[0].cmdr = with_protector(w.0.slots[0].cmdr, Some(2));
    let mut cp = World::rec(perm, perm, 109, layer::L1A, 0, dur::INDEFINITE);
    cp.set_flags(ce_flag::COPY);
    cp.regs = copy_val::to_regs(copy_val::pack(DFC, 1, 0));
    w.ce(cp, &[]);
    w.ce(World::rec(perm, perm, 105, layer::L6, 0, dur::END_OF_TURN), &[]);
    w.ce(World::rec(perm, perm, 108, layer::L6, 0, dur::END_OF_TURN), &[]);
    w.pull();
    for (o, k, v) in [
        (perm, link::CHOSEN_TYPE, 42), (perm, link::CHOSEN_COLOUR, 3), (perm, link::CHOSEN_WORD, 1),
        (perm, link::CHOSEN_SIZE, 1), (perm, link::CHOSEN_PLAYER, 2), (perm, link::EXERT, (1 << 1) | SKIP_UNTAP_BIT),
        (perm, link::DAMAGE_SEAT, 1 << 2), (perm, link::DAMAGE_SEAT_ANY, 1 << 2), (perm, link::FORETOLD, 1 | (5 << 3)),
        (perm, link::PLAY_PERMIT, 1 | (1 << 3) | (3 << 5)),
        (perm, link::HELD, 7), (perm, 3, link::tag(ex_pub)), (ex_pub, 4, link::tag(perm)),
        (ex_hid, 5, link::tag(perm)), (ex_hid, link::CHOSEN_TYPE, 99), (ex_hid, link::FORETOLD, 1 | (2 << 3)),
    ] { w.link(o, k, v); }
    let snap = |w: &mut World, seat| {
        let v = SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), seat);
        let (mut lo, mut ms) = (Vec::new(), Vec::new());
        v.linked_objects(0, |x| lo.push(x));
        v.object_marks(0, |m| ms.push(m));
        (v.chosen_marks(0), v.chosen_marks(4), lo, ms)
    };
    let (cm0, cm_h0, lo0, ms0) = snap(&mut w, 0);
    let of = |player| [(kind::TYPE, 42), (kind::COLOUR, 3), (kind::WORD, 1), (kind::SIZE, 1), (kind::PLAYER, player)].map(|(k, v)| (k, Some(v)));
    let chose = |cm: &ChosenMarks| of(0).map(|(k, _)| (k, cm.of(k)));
    assert_eq!((chose(&cm0), cm0.of(kind::NAME)), (of(2), None));
    assert_eq!(cm_h0, ChosenMarks::default());
    assert_eq!(lo0, vec![LinkedObject { source: Named::Object(0), linked: Named::Object(3), link_id: 3 }, LinkedObject { source: Named::Object(0), linked: Named::Object(3), link_id: 4 }]);
    let (cm1, cm_h1, lo1, ms1) = snap(&mut w, 1);
    assert_eq!(chose(&cm1), of(1));
    assert_eq!((cm_h1.of(kind::TYPE), lo1.len()), (Some(99), 3));
    assert!(ms0.iter().all(|m| m.kind > link::CARD.1 && m.kind != link::HELD));
    let mv = |ms: &[ObjectMark], k| ms.iter().find(|m| m.kind == k).unwrap().value;
    for (k, v0, v1) in [
        (link::EXERT, (1 << 1) | SKIP_UNTAP_BIT, 1 | SKIP_UNTAP_BIT), (link::DAMAGE_SEAT, 1 << 2, 1 << 1),
        (link::DAMAGE_SEAT_ANY, 1 << 2, 1 << 1),
        (link::FORETOLD, 1 | (5 << 3), 5 << 3),
        (link::PLAY_PERMIT, 1 | (1 << 3) | (3 << 5), (1 << 3) | (3 << 5)),
    ] { assert_eq!((mv(&ms0, k), mv(&ms1, k)), (v0, v1)); }
    for seed in 1..=4u64 {
        let u = permute(&mut *w.0, 0, seed * 0x517c_c1b7);
        w.rebuild(); let after = snap(&mut w, 0); restore(&mut *w.0, &u); w.rebuild();
        assert_eq!(after, (cm0, cm_h0, lo0.clone(), ms0.clone()));
    }
    let facts = CardFacts::build(&Prog, SECRET);
    let pend = Pending { kind: DecisionKind::Priority, topic: Topic::Plain, answerer: 0, frame: 0, codes: &[], names: &[], name_count: 0, facts: Some(&facts), wanted: None };
    let v0 = SeatView::new(Board::new(&mut *w.0, Some(w.1.view())), 0);
    let (o0, o1, o4) = (v0.object_at(0).unwrap(), v0.object_at(1).unwrap(), v0.object_at(4).unwrap());
    let armed = gx_alloc::check::arm();
    let (e0, e1, e2, e4) = (v0.object_extra(0).unwrap(), v0.object_extra(1).unwrap(), v0.object_extra(2).unwrap(), v0.object_extra(4).unwrap());
    let (f0, f1, fh, feh) = (v0.facts_of_face(&o0, 0, &pend), v0.facts_of_face(&o0, 1, &pend), v0.facts_of_face(&o1, 0, &pend), v0.facts_of_face(&o4, 1, &pend));
    let mut n = 0usize;
    v0.granted_abilities(0, |_| n += 1); v0.continuous_effects(|_| n += 1); v0.ce_locked_targets(0, |_| n += 1);
    let _ = v0.chosen_marks(0); v0.linked_objects(0, |_| n += 1); v0.object_marks(0, |_| n += 1); v0.object_marks(4, |_| n += 1);
    assert_eq!((armed.disarm(), n > 0), (0, true));
    assert_eq!((e0.copy_card, e0.copy_face, e0.down_profile, e0.class_level, e0.case_solved, e0.protector), (DFC, 1, 0, 3, true, Some(2)));
    assert!(e0.cant_untap && e0.protection & 0x05 == 0x05);
    assert_eq!((e1.down_profile, e1.copy_card, e1.copy_face, e2.down_profile, e2.copy_card, e2.copy_face), (face_down::PLAIN, 0, 0, face_down::CLOAK, 0, 0));
    assert_eq!((e4.down_profile, e4.copy_card, e4.protection, e4.cant_untap, f0.unwrap().power, f1.unwrap().power, fh.is_none(), feh.is_none()), (0, 0, 0, false, 2, 4, true, true));
}
