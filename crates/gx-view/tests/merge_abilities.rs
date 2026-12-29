//! A merged permanent (CR 731.2, 702.140e): its characteristics are the top
//! component's (CR 731.2a) and it has the keywords, triggered abilities,
//! replacement definitions and static abilities of every component.
//! Every pull is armed: zero allocations.

gx_alloc::install!();

use gx_prog::spell::{Ability, On, Spell, Trigger, seat, this};
use gx_state::event::emit::pile::{COMP_FACE_DOWN, MERGE_OVER, pack_comp};
use gx_state::event::emit::face_change;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::act_sets;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond};
use gx_view::chars::{self, kw};
use gx_view::derive::{self, Buffer, ViewId};
use gx_view::repl_index::{self, ReplDef, class, filter, flags, qual, routine};
use gx_view::trig_index;

/// A 2/2 with flying and a prevention definition.
const LOW: u16 = 1;
/// A 3/3 with lifelink and a draw trigger.
const MID: u16 = 2;
/// A 5/5 with a static ability and an upkeep trigger.
const HIGH: u16 = 3;
/// A 1/1 that gets +2/+2 while it is untapped and +2/+2 while its controller has 10 or more life.
const GATED: u16 = 4;
const NIL: u16 = 0xFFFF;

const PREVENT: ReplDef = ReplDef {
    kind: K::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::SELF,
    source: filter::ANY,
};
const DEFS: [ReplDef; 1] = [PREVENT];
const STATICS: [Static; 1] = [Static { routine: 7, parts: 1, zones: 0 }];
const GATES: [Static; 2] = [STATICS[0]; 2];

/// Activated ability `i` of `card`, whose routine is `40 + 4 * card + i`.
fn ability(card: u16, i: u8) -> Option<Ability<'static>> {
    let n = [0, 1, 0, 2, 0][usize::from(card)];
    (i < n).then_some(Ability {
        cost: [0; 8],
        tap: false,
        mana: false,
        effect: Spell { routine: 40 + 4 * card + u16::from(i), ..Spell::EMPTY },
        costs: &[],
        identity: 0,
        zone: 0,
        any_player: false,
    })
}

struct Prog;
impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face { types: 8, name: u32::from(card) + 100, ..Face::default() };
        match card {
            LOW => (f.power, f.toughness, f.keywords) = (2, 2, kw::FLYING),
            MID => (f.power, f.toughness, f.keywords) = (3, 3, kw::LIFELINK),
            GATED => (f.power, f.toughness) = (1, 1),
            _ => (f.power, f.toughness) = (5, 5),
        }
        f
    }
    fn features(&self) -> Features {
        Features { triggers: true, ..Features::NONE }
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        let (on, routine) = match card {
            MID => (On::Draw, 31),
            HIGH => (On::Enter, 32),
            _ => return None,
        };
        (face == 0 && i == 0).then_some(Trigger {
            on,
            seat: seat::YOU,
            this: this::ANY,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell { routine, ..Spell::EMPTY },
        })
    }
    fn has_mutate(&self) -> bool {
        true
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        ability(card, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = routine.checked_sub(40)?;
        ability(k / 4, (k % 4) as u8)
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, _face: u8, i: u8) -> u8 {
        match (card, i) {
            (GATED, 0) => static_cond::SOURCE_UNTAPPED,
            (GATED, _) => static_cond::LIFE_AT_LEAST,
            _ => static_cond::NONE,
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, i: u8) -> (u16, u8) {
        (0, if (card, i) == (GATED, 1) { 10 } else { 0 })
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        if card == LOW { &DEFS } else { &[] }
    }
    fn has_statics(&self) -> bool {
        true
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            HIGH => &STATICS,
            GATED => &GATES,
            _ => &[],
        }
    }
    fn part(&self, rt: u16, part: u8) -> Option<Part> {
        (rt == 7 && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}
impl World {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        Self { g, d: Box::new(Dv::ZERO), w: Box::new(Scratch::ZERO) }
    }
    fn em(&mut self, ev: Event) -> gx_state::store::ObjRef {
        emit::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, &[]).expect("emit")
    }
    /// A permanent of `card` on the battlefield.
    fn create(&mut self, slot: u32, card: u16) -> u32 {
        let dst = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, dst, Cause::Create).with_b(u32::from(card))).to_u32()
    }
    /// Merges `card` over or under the permanent `obj` (CR 731.2a).
    fn merge(&mut self, obj: u32, card: u16, over: bool) {
        let ev = Event::new(K::SetFace, 1)
            .with_a(obj)
            .with_b(pack_comp(card, 0, 0, 0))
            .with_c(if over { MERGE_OVER } else { 0 })
            .with_cause(face_change::MERGE);
        self.em(ev);
    }
    fn pull_all(&mut self) {
        let armed = gx_alloc::check::arm();
        for v in [ViewId::Chars, ViewId::TrigIndex, ViewId::ReplIndex] {
            derive::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w, v).expect("built");
        }
        assert_eq!(armed.disarm(), 0, "a pull allocated");
    }
    fn entry(&mut self, si: usize) -> gx_state::store::d06_layers::ChEntry {
        self.pull_all();
        chars::get(&self.d.view(), si).expect("chars")
    }
    /// The routines of the triggers the slot lists.
    fn triggers(&mut self, si: usize) -> Vec<u16> {
        self.pull_all();
        let idx = trig_index::read(&*self.d).expect("current");
        let (mut at, mut out) = (idx.by_object(si), Vec::new());
        while at != NIL {
            out.push(idx.entry(usize::from(at)).ability);
            at = idx.next(usize::from(at));
        }
        out.sort_unstable();
        out
    }
    /// The routines of the activated abilities the permanent `card` in slot `si` has, in their order.
    fn activated(&mut self, si: usize, card: u16) -> Vec<u16> {
        self.pull_all();
        let v = self.d.view();
        let at = |i| act_sets::ability_at(&Prog, &v, Some((card, 0)), si, i);
        (0..8).map_while(at).map(|a| a.effect.routine).collect()
    }
    fn repl_entries(&mut self) -> usize {
        self.pull_all();
        let idx = repl_index::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("repl");
        repl_index::count(&idx.live()) as usize
    }
}

/// CR 731.2a, 702.140e: over or under, the permanent shows the top's name
/// and size and has the keywords of both; under, the top is the old one.
#[test]
fn over_and_under_differ_in_size_and_name_and_agree_in_keywords() {
    for (over, name, power) in [(true, 102, 3), (false, 101, 2)] {
        let mut w = World::new();
        let a = w.create(0, LOW);
        w.merge(a, MID, over);
        let e = w.entry(0);
        assert_eq!((e.name, e.power, e.toughness), (name, power, power), "over: {over}");
        assert_eq!(chars::keywords(&e), kw::FLYING | kw::LIFELINK, "over: {over}");
    }
}

/// CR 702.140e: the triggers of every component are listed for the one
/// permanent, and a third merge adds the third's.
#[test]
fn a_merged_permanent_lists_every_components_triggers() {
    let mut w = World::new();
    let a = w.create(0, LOW);
    assert_eq!(w.triggers(0), Vec::<u16>::new());
    w.merge(a, MID, true);
    assert_eq!(w.triggers(0), [31]);
    w.merge(a, HIGH, false);
    assert_eq!(w.triggers(0), [31, 32]);
}

/// CR 702.140e: a replacement definition of the component under the top still
/// applies to the merged permanent.
#[test]
fn a_definition_of_a_lower_component_is_listed() {
    let mut w = World::new();
    let a = w.create(0, LOW);
    assert_eq!(w.repl_entries(), 1);
    w.merge(a, MID, true);
    assert_eq!(w.repl_entries(), 1, "LOW is under MID now");
    w.merge(a, HIGH, true);
    assert_eq!(w.repl_entries(), 1, "LOW is two under");
}

/// CR 702.140e, 604.1: a static ability of a component under the top works
/// for the merged permanent: +2/+2 to itself from the lowest component.
#[test]
fn a_static_of_a_lower_component_works() {
    let mut w = World::new();
    let a = w.create(0, LOW);
    w.merge(a, HIGH, false);
    let e = w.entry(0);
    assert_eq!((e.name, e.power, e.toughness), (101, 4, 4));
}

/// CR 702.140e: the activated abilities of every component, the top's first and the others' in pile
/// order.
#[test]
fn a_merged_permanent_has_every_components_activated_abilities() {
    let mut w = World::new();
    let a = w.create(0, LOW);
    assert_eq!(w.activated(0, LOW), [44]);
    w.merge(a, MID, true);
    assert_eq!(w.activated(0, MID), [44]);
    w.merge(a, HIGH, true);
    assert_eq!(w.activated(0, HIGH), [52, 53, 44]);
    w.merge(a, HIGH, false);
    assert_eq!(w.activated(0, HIGH), [52, 53, 44, 52, 53], "one card twice: each has its own");
}

/// CR 611.3a, 702.140e: the condition of a static ability of a lower component is that component's
/// own, whichever of its statics it is and whatever lies above it.
#[test]
fn a_lower_components_condition_is_its_own() {
    for (over, base) in [(true, 1), (false, 2)] {
        let mut w = World::new();
        let low = if over { LOW } else { GATED };
        let a = w.create(0, low);
        w.g.seats[0].life = 9;
        w.merge(a, if over { GATED } else { LOW }, true);
        assert_eq!(w.entry(0).power, base + 2, "untapped, 9 life");
        w.g.seats[0].life = 10;
        w.em(Event::new(K::Tap, 2).with_a(a));
        assert_eq!(w.entry(0).power, base + 2, "tapped, 10 life");
        w.em(Event::new(K::Untap, 3).with_a(a));
        assert_eq!(w.entry(0).power, base + 4, "untapped, 10 life");
    }
}

/// CR 731.2e, 708.2a: a face-up card over a face-down permanent is a face-up one, and the face-down
/// card under it gives nothing.
#[test]
fn a_face_down_component_gives_nothing() {
    use gx_state::zone::status;
    let mut w = World::new();
    let a = w.create(0, LOW);
    w.g.slots[0].status |= status::FACE_DOWN;
    w.merge(a, MID, true);
    assert_eq!(w.g.slots[0].status & status::FACE_DOWN, 0);
    let pile = &w.g.piles[usize::from(w.g.slots[0].pile) - 1];
    let under = gx_state::event::emit::pile::pile_comp(pile, 1);
    assert_ne!(gx_state::event::emit::pile::comp_flags(under) & COMP_FACE_DOWN, 0);
    assert_eq!(chars::keywords(&w.entry(0)), kw::LIFELINK);
    assert_eq!(w.activated(0, MID), Vec::<u16>::new());
    assert_eq!(w.repl_entries(), 0);
}
