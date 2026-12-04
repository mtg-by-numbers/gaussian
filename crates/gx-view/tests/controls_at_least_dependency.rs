//! CR 613.8a, 613.8b, 611.3a: a `CONTROLS_AT_LEAST` static's existence
//! depends on the layer-4 type changes that decide its count. A layer-4
//! effect gated on the count waits for every layer-4 effect that would make
//! the count hold, whatever the timestamps; once it starts, its later-layer
//! parts apply (613.6); a multi-part effect whose first part failed the count
//! never applies a later part; a loop of such waits falls back to timestamp
//! order (613.8b).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// `ce_orders` offset of `SPECIAL` and its `TYPES_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_TYPES_REACHED: u16 = 128;

/// Cards (named without card-type words).
const STONE: u16 = 1; // land: 2+ artifacts -> also a creature
const FOUNDRY: u16 = 2; // land: also an artifact
const RELIC: u16 = 3; // printed artifact
const BULWARK: u16 = 4; // land: 2+ artifacts -> artifact creature, +1/+1
const WEAVER: u16 = 5; // land: 2+ artifacts -> also a creature
const SHUTTLE: u16 = 6; // land: 2+ creatures -> also an artifact
const BIPED: u16 = 7; // printed creature
const SHIMMER: u16 = 8; // artifacts are also enchantments

const ROUTINE_STONE: u16 = 10;
const ROUTINE_FOUNDRY: u16 = 11;
const ROUTINE_BULWARK: u16 = 12;
const ROUTINE_WEAVER: u16 = 13;
const ROUTINE_SHUTTLE: u16 = 14;
const ROUTINE_SHIMMER: u16 = 15;

const fn one(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_STONE: [Static; 1] = one(ROUTINE_STONE);
const S_FOUNDRY: [Static; 1] = one(ROUTINE_FOUNDRY);
const S_BULWARK: [Static; 1] = [Static {
    routine: ROUTINE_BULWARK,
    parts: 2,
    zones: 0,
}];
const S_WEAVER: [Static; 1] = one(ROUTINE_WEAVER);
const S_SHUTTLE: [Static; 1] = one(ROUTINE_SHUTTLE);
const S_SHIMMER: [Static; 1] = one(ROUTINE_SHIMMER);

const fn of_type(types_any: u16) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl: Rel::Any,
        other: false,
        attached: false,
    }
}

const fn l4(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        layer: layer::L4,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            RELIC => Face {
                types: types::ARTIFACT,
                name,
                ..Face::default()
            },
            BIPED => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            SHIMMER => Face {
                types: types::ENCHANTMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: types::LAND,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            STONE => &S_STONE,
            FOUNDRY => &S_FOUNDRY,
            BULWARK => &S_BULWARK,
            WEAVER => &S_WEAVER,
            SHUTTLE => &S_SHUTTLE,
            SHIMMER => &S_SHIMMER,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match (routine, i) {
            (ROUTINE_STONE, 0) => Some(l4(Op::AddTypes, u64::from(types::CREATURE), Filter::SELF)),
            (ROUTINE_FOUNDRY, 0) => {
                Some(l4(Op::AddTypes, u64::from(types::ARTIFACT), Filter::SELF))
            }
            (ROUTINE_BULWARK, 0) => Some(l4(
                Op::AddTypes,
                u64::from(types::ARTIFACT | types::CREATURE),
                Filter::SELF,
            )),
            (ROUTINE_BULWARK, 1) => Some(Part {
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            (ROUTINE_WEAVER, 0) => Some(l4(Op::AddTypes, u64::from(types::CREATURE), Filter::SELF)),
            (ROUTINE_SHUTTLE, 0) => {
                Some(l4(Op::AddTypes, u64::from(types::ARTIFACT), Filter::SELF))
            }
            (ROUTINE_SHIMMER, 0) => Some(l4(
                Op::AddTypes,
                u64::from(types::ENCHANTMENT),
                of_type(types::ARTIFACT),
            )),
            _ => None,
        }
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn has_dynamic_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, _face: u8, _i: u8) -> u8 {
        match card {
            STONE | BULWARK | WEAVER | SHUTTLE => static_cond::CONTROLS_AT_LEAST,
            _ => static_cond::NONE,
        }
    }

    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        match card {
            STONE | BULWARK | WEAVER => (types::ARTIFACT, 2),
            SHUTTLE => (types::CREATURE, 2),
            _ => (0, 0),
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            w: Box::new(Scratch::ZERO),
        }
    }

    fn emit(&mut self, ev: &Event) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), ev, &[]).expect("emit");
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev);
    }

    /// Pulls `chars` (and `ce` with it) and reads slot `slot`'s entry.
    fn pull(&mut self, slot: usize) -> gx_state::store::d06_layers::ChEntry {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).expect("chars");
        assert_eq!(armed.disarm(), 0);
        chars::get(&self.d.view(), slot).expect("slot")
    }

    fn special(&self) -> u16 {
        u16::from_le_bytes([
            self.d.ce_orders[SPECIAL_AT],
            self.d.ce_orders[SPECIAL_AT + 1],
        ])
    }
}

/// CR 613.8a, 613.8b, 611.3a: B ("as long as you control two or more
/// artifacts, this land is also a creature", earlier) depends on A ("this
/// land is also an artifact", later), so A applies first and B is a creature.
#[test]
fn a_condition_counts_a_type_an_earlier_effect_adds() {
    let mut w = World::new();
    w.create(0, 0, STONE); // B: earlier
    w.create(0, 1, FOUNDRY); // A: later
    w.create(0, 2, RELIC); // one printed artifact
    let e = w.pull(0);
    assert_ne!(
        chars::types(&e) & types::CREATURE,
        0,
        "613.8a: B waits for A, so the count of two artifacts holds"
    );
    assert_eq!(w.special() & SP_TYPES_REACHED, SP_TYPES_REACHED);
}

/// CR 613.8a, 613.7: reverse timestamp order gives the same answer; the
/// provider already applied, so the condition holds when B comes up.
#[test]
fn a_condition_counts_a_type_a_later_effect_adds() {
    let mut w = World::new();
    w.create(0, 0, FOUNDRY); // A: earlier
    w.create(0, 1, STONE); // B: later
    w.create(0, 2, RELIC);
    let e = w.pull(1);
    assert_ne!(
        chars::types(&e) & types::CREATURE,
        0,
        "613.8a: the provider already applied, so B is a creature"
    );
}

/// CR 611.3a: without the second artifact the count does not hold, and B
/// stays a land.
#[test]
fn one_artifact_does_not_hold_the_condition() {
    let mut w = World::new();
    w.create(0, 0, STONE);
    w.create(0, 1, RELIC);
    let e = w.pull(0);
    assert_eq!(
        chars::types(&e) & types::CREATURE,
        0,
        "611.3a: one artifact is below the count of two"
    );
}

/// CR 613.8a, 613.6: a two-part static (layer 4 "is an artifact creature",
/// layer 7 "+1/+1") gated by the count waits for the layer-4 effect that adds
/// the second artifact, so both parts apply.
#[test]
fn a_multi_part_condition_applies_both_parts_after_its_provider() {
    let mut w = World::new();
    w.create(0, 0, BULWARK); // earlier
    w.create(0, 1, FOUNDRY); // later: the second artifact
    w.create(0, 2, RELIC);
    let e = w.pull(0);
    assert_eq!(
        chars::types(&e) & (types::ARTIFACT | types::CREATURE),
        types::ARTIFACT | types::CREATURE,
        "613.8a: the layer-4 part waited for FOUNDRY"
    );
    assert_eq!(
        (e.power, e.toughness),
        (1, 1),
        "613.6: the layer-7 part applies"
    );
}

/// CR 611.3a: without the second artifact neither part applies, so the
/// layer-7 part never lands alone.
#[test]
fn a_multi_part_condition_applies_neither_part_without_its_provider() {
    let mut w = World::new();
    w.create(0, 0, BULWARK);
    w.create(0, 1, RELIC);
    let e = w.pull(0);
    assert_eq!(
        chars::types(&e) & (types::ARTIFACT | types::CREATURE),
        0,
        "611.3a: the layer-4 part did not start"
    );
    assert_eq!((e.power, e.toughness), (0, 0), "613.6: no layer-7 part");
}

/// CR 613.6: a multi-part conditional effect that already started keeps its
/// later-layer part; the guard records only a part that never started.
#[test]
fn a_condition_that_held_when_the_effect_started_keeps_its_later_part() {
    let mut w = World::new();
    w.create(0, 0, BULWARK);
    w.create(0, 1, RELIC);
    w.create(0, 2, RELIC);
    let e = w.pull(0);
    assert_eq!(
        chars::types(&e) & (types::ARTIFACT | types::CREATURE),
        types::ARTIFACT | types::CREATURE,
        "613.6: the layer-4 part started"
    );
    assert_eq!(
        (e.power, e.toughness),
        (1, 1),
        "613.6: its layer-7 part follows"
    );
}

/// CR 613.8b: two gated effects each make the other's count, so they form a
/// dependency loop; the walk falls back to timestamp order and neither starts.
#[test]
fn a_condition_loop_falls_back_to_timestamp_order() {
    let mut w = World::new();
    w.create(0, 0, WEAVER); // older: needs an artifact, adds a creature
    w.create(0, 1, SHUTTLE); // newer: needs a creature, adds an artifact
    w.create(0, 2, RELIC);
    w.create(0, 3, BIPED);
    let weaver = w.pull(0);
    let shuttle = chars::get(&w.d.view(), 1).expect("shuttle");
    assert_eq!(
        chars::types(&weaver) & types::CREATURE,
        0,
        "613.8b: the older effect waits on the newer, so neither starts"
    );
    assert_eq!(chars::types(&shuttle) & types::ARTIFACT, 0);
    assert_eq!(
        w.special() & SP_TYPES_REACHED,
        SP_TYPES_REACHED,
        "613.8a: the pair is found"
    );
}

/// CR 613.8a: a board with no conditional static keeps `TYPES_REACHED` as the
/// type reads and writes alone decide it.
#[test]
fn a_board_with_no_condition_keeps_the_types_reached_bit() {
    let mut w = World::new();
    w.create(0, 0, FOUNDRY);
    w.create(0, 1, SHIMMER);
    w.pull(0);
    assert_eq!(
        w.special() & SP_TYPES_REACHED,
        SP_TYPES_REACHED,
        "a reader of card types and a writer are a pair"
    );

    let mut lone = World::new();
    lone.create(0, 0, FOUNDRY);
    lone.pull(0);
    assert_eq!(
        lone.special() & SP_TYPES_REACHED,
        0,
        "a writer alone is not a pair"
    );

    let mut gated = World::new();
    gated.create(0, 0, STONE);
    gated.create(0, 1, RELIC);
    gated.pull(0);
    assert_eq!(
        gated.special() & SP_TYPES_REACHED,
        0,
        "a condition's type read alone is not a pair"
    );
}
