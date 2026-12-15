//! Integration tests for `gx-encode::templates`.

gx_alloc::install!();

use gx_encode::facts::CardFacts;
use gx_encode::templates::{
    CardTemplates, TemplateKey, TemplateKind, faces_of_layout, hash_feature, tag,
};
use gx_encode::view::{Board, SeatView};
use gx_prog::casting::{Casting, flag as cast_flag};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Ability, Leg, On, Pips, Spell, Target, Timing, Trigger, leg};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::store::n4::{Derived, N, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter as CeFilter, Op as CeOp, Part, Program, Rel, Static, layer, layout, zone_bit,
};

struct ToyProg;

static DMG: [ProgOp; 1] = [ProgOp { opcode: Opcode::DealDamage as u8, modes: 0, a: 0, b: 0, c: 3 }];
static TGTS: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, ty::CREATURE, true)];
static ALTS: [Casting; 1] = [Casting {
    flags: cast_flag::FLASHBACK | cast_flag::ALTERNATIVE,
    pips: [0, 0, 0, 2, 0, 0, 0, 1],
    ..Casting::NONE
}];
static LEGS: [Leg; 1] = [Leg { kind: leg::LIFE, n: 2, filter: ProgFilter::ANY }];
static STATICS: [Static; 1] = [Static { routine: 99, parts: 2, zones: zone_bit::BATTLEFIELD }];

impl Program for ToyProg {
    fn layout(&self, c: u16) -> u8 {
        [layout::NORMAL, layout::NORMAL, layout::NORMAL, layout::SPLIT, layout::MODAL, layout::TRANSFORMING, layout::ROOM]
            .get(usize::from(c)).copied().unwrap_or(layout::NORMAL)
    }
    fn face(&self, c: u16, f: u8) -> Face {
        match (c, f) {
            (1, 0) => Face { types: ty::INSTANT, mana_value: 1, ..Face::default() },
            (2, 0) | (5, _) => Face { types: ty::CREATURE, mana_value: 2, power: 2, toughness: 2, ..Face::default() },
            _ => Face { types: ty::SORCERY, mana_value: 1, ..Face::default() },
        }
    }
    fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
        match (c, f) {
            (1, 0) => Some(Spell { cost: [0, 0, 0, 1, 0, 0, 0, 0], targets: &TGTS, ops: &DMG, routine: 11, ..Spell::EMPTY }),
            (2, 0) => Some(Spell { cost: [0, 0, 0, 0, 1, 0, 0, 1], timing: Timing::Sorcery, routine: 12, ..Spell::EMPTY }),
            (3..=6, _) => Some(Spell { cost: [0, 0, 0, 0, 0, 0, 0, 1], routine: 20 + u16::from(f), ..Spell::EMPTY }),
            _ => None,
        }
    }
    fn casting(&self, c: u16, f: u8) -> &[Casting] { if c == 1 && f == 0 { &ALTS } else { &[] } }
    fn suspend(&self, c: u16) -> Option<(u8, Pips)> { (c == 1).then_some((3, [0, 0, 0, 1, 0, 0, 0, 0])) }
    fn foretell_cost(&self, c: u16) -> Option<Pips> { (c == 1).then_some([0, 1, 0, 0, 0, 0, 0, 1]) }
    fn plot_cost(&self, c: u16) -> Option<Pips> { (c == 1).then_some([0, 0, 0, 0, 1, 0, 0, 1]) }
    fn morph_cost(&self, c: u16) -> Option<Pips> { (c == 1).then_some([0, 0, 1, 0, 0, 0, 0, 2]) }
    fn has_face_down_cast(&self, c: u16) -> bool { c == 4 }
    fn madness_cost(&self, c: u16, f: u8) -> Option<Pips> { (c == 1 && f == 0).then_some([0, 0, 0, 1, 0, 0, 0, 0]) }
    fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
        match (c, f, i) {
            (2, 0, 0) => Some(Ability { tap: true, mana: true, effect: Spell { routine: 50, ..Spell::EMPTY }, ..Ability::default() }),
            (2, 0, 1) => Some(Ability { costs: &LEGS, effect: Spell { routine: 51, ops: &DMG, ..Spell::EMPTY }, ..Ability::default() }),
            _ => None,
        }
    }
    fn trigger(&self, c: u16, f: u8, i: u8) -> Option<Trigger<'_>> {
        (c == 2 && f == 0 && i == 0).then_some(Trigger { on: On::Step(1), seat: 0, this: 1, filter: ProgFilter::ANY, effect: Spell { routine: 60, ..Spell::EMPTY } })
    }
    fn statics(&self, c: u16, f: u8) -> &[Static] { if c == 2 && f == 0 { &STATICS } else { &[] } }
    fn part(&self, r: u16, p: u8) -> Option<Part> {
        let base = Part { layer: layer::L6, op: CeOp::AddKeywords, arg: 0b101, ext: 0, p: 0, t: 0, from_regs: false, cda: false, filter: CeFilter::SELF };
        match (r, p) {
            (99, 0) => Some(Part { layer: layer::L7C, op: CeOp::ModPt, arg: 0, p: 1, t: 1, filter: CeFilter { types_any: ty::CREATURE, ctl: Rel::You, other: true, ..CeFilter::default() }, ..base }),
            (99, 1) => Some(base),
            _ => None,
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 700).then_some(Ability { tap: true, effect: Spell { routine: 700, ops: &DMG, ..Spell::EMPTY }, ..Ability::default() })
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == 701).then_some(Trigger { on: On::Enter, seat: 0, this: 1, filter: ProgFilter::ANY, effect: Spell { routine: 701, ..Spell::EMPTY } })
    }
}

#[test]
fn templates_cover_all_kinds_layouts_and_granted_routines() {
    assert_eq!([layout::NORMAL, layout::SPLIT, layout::ROOM, layout::MODAL, layout::TRANSFORMING].map(faces_of_layout), [1, 3, 3, 2, 2]);
    let facts = CardFacts::build(&ToyProg, 6);
    let (t, t2) = (CardTemplates::build(&ToyProg, 6, &facts), CardTemplates::build(&ToyProg, 6, &facts));
    assert_eq!((t.cards(), t.face_count()), (6, 12));

    let c1 = t.get(1, 0);
    assert_eq!((c1.len(), c1[0].kind), (7, TemplateKind::SpellCast));
    assert!(c1[1..].iter().enumerate().all(|(i, x)| x.kind == TemplateKind::AltCast && x.index == i as u8));
    assert_eq!((t.get(4, 0).len(), t.get(4, 0)[1].kind), (2, TemplateKind::AltCast));

    let kinds: Vec<_> = t.get(2, 0).iter().map(|x| x.kind).collect();
    assert_eq!(kinds, vec![TemplateKind::SpellCast, TemplateKind::ManaAbility, TemplateKind::ActivatedAbility, TemplateKind::TriggeredAbility, TemplateKind::StaticAbility]);
    assert_eq!((t.find_activated(2, 0, 0), t.find_activated(2, 0, 1)), (Some(1), Some(2)));
    assert_eq!((t.find_by_routine(2, 0, 60), t.find_by_routine(2, 0, 0)), (Some(3), None));
    assert_eq!(t.get_key(TemplateKey { card: 2, face: 0, kind: TemplateKind::ActivatedAbility, ordinal: 1 }).map(|x| x.routine), Some(51));

    for card in 1..=6u16 {
        for face in 0..faces_of_layout(ToyProg.layout(card)) {
            assert_eq!(t.get(card, face), t2.get(card, face));
            assert!(t.get(card, face).iter().flat_map(|x| &x.leaves).all(|&(id, _)| id >= 2));
        }
    }

    assert!(CardTemplates::build_granted_routine(&ToyProg, 0).is_none());
    assert!(CardTemplates::build_granted_routine(&ToyProg, 999).is_none());
    let (ga, gt) = (CardTemplates::build_granted_routine(&ToyProg, 700).unwrap(), CardTemplates::build_granted_routine(&ToyProg, 701).unwrap());
    assert_eq!((ga.kind, ga.routine, gt.kind, gt.routine), (TemplateKind::ActivatedAbility, 700, TemplateKind::TriggeredAbility, 701));
}

#[test]
fn hash_feature_matches_splitmix64_reference_and_avoids_reserved() {
    assert_eq!(
        [hash_feature(0, 0, 0), hash_feature(tag::TEMPLATE_KIND, 0, 0), hash_feature(tag::MANA_VALUE, 1, 0), hash_feature(1, 2, 3)],
        [2, 1_072_202_480, 1_150_175_277, 832_661_377]
    );
    assert!((100..=142u64).all(|t| (0..16u64).all(|a| hash_feature(t, a, 0) >= 2)));
}

#[test]
fn lookups_and_seat_view_templates_of_are_zero_alloc_and_redacted() {
    let facts = CardFacts::build(&ToyProg, 6);
    let templates = CardTemplates::build(&ToyProg, 6, &facts);
    let (mut store, mut derived) = (Box::new(Store::EMPTY), Box::new(Derived::ZERO));
    let em = |s: &mut Store, d: &mut Derived, ev| emit::<NoJournal, (), Store>(s, d, &mut (), &ev, &[]).unwrap();
    em(&mut store, &mut derived, Event::zone_move(0, 0, pack_dest(zone::battlefield(N), Pos::Bottom), Cause::Create).with_b(2));
    em(&mut store, &mut derived, Event::zone_move(0, 1, pack_dest(zone::battlefield(N), Pos::Bottom), Cause::Create).with_b(2 | (1 << 24)));
    let obj1 = store.obj(1).unwrap().to_u32();
    em(&mut store, &mut derived, Event::new(K::TurnFaceDown, 0).with_a(obj1));

    let v0 = SeatView::new(Board::new(&mut *store, None), 0);
    let (known, hidden) = (v0.object_at(0).unwrap(), v0.object_at(1).unwrap());
    assert!(known.known && known.card == 2 && !hidden.known);

    let key = TemplateKey { card: 2, face: 0, kind: TemplateKind::ManaAbility, ordinal: 0 };
    let armed = gx_alloc::check::arm();
    let res = (
        templates.get(2, 0).len(),
        templates.get_key(key).is_some(),
        templates.find_activated(2, 0, 1),
        templates.find_by_routine(2, 0, 60),
        v0.templates_of(&known, 0, &templates).len(),
        v0.templates_of(&hidden, 0, &templates).len(),
    );
    assert_eq!(armed.disarm(), 0, "template lookups must not allocate");
    assert_eq!(res, (5, true, Some(2), Some(3), 5, 0));
}
