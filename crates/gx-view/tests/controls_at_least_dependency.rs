//! CR 613.8a, 613.8b, 611.3a: a `CONTROLS_AT_LEAST` static's existence
//! depends on the layer-4 type changes that decide its count, and a layer-2
//! control effect gated on the count depends on the layer-2 control change
//! that moves it. A gated effect waits for every effect that would make the
//! count hold, whatever the timestamps; once it starts, its later-layer parts
//! apply (613.6); a multi-part effect whose first part failed the count never
//! applies a later part; a loop of such waits falls back to timestamp order
//! (613.8b).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_state::event::emit::{CE_ADD_KEEP_TS, RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond};
use gx_view::chars;
use gx_view::derive::Buffer;

/// `ce_orders` offset of `SPECIAL` and its `TYPES_REACHED` and
/// `CONTROL_REACHED` bits (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_TYPES_REACHED: u16 = 128;
const SP_CONTROL_REACHED: u16 = 16;

/// Cards (named without card-type words).
const STONE: u16 = 1; // land: 2+ artifacts -> also a creature
const FOUNDRY: u16 = 2; // land: also an artifact
const RELIC: u16 = 3; // printed artifact
const BULWARK: u16 = 4; // land: 2+ artifacts -> artifact creature, +1/+1
const WEAVER: u16 = 5; // land: 2+ artifacts -> also a creature
const SHUTTLE: u16 = 6; // land: 2+ creatures -> also an artifact
const BIPED: u16 = 7; // printed creature
const SHIMMER: u16 = 8; // artifacts are also enchantments
const SMELTER: u16 = 9; // land: every land is also an artifact
const PLAIN: u16 = 30; // land, no ability
const TYCOON: u16 = 20; // land: 2+ artifacts -> you control all creatures
const TYRANT: u16 = 21; // land: 2+ artifacts -> all creatures go to seat 1
const HOARDER: u16 = 22; // land: 2+ creatures -> all artifacts go to seat 1

const ROUTINE_STONE: u16 = 10;
const ROUTINE_FOUNDRY: u16 = 11;
const ROUTINE_BULWARK: u16 = 12;
const ROUTINE_WEAVER: u16 = 13;
const ROUTINE_SHUTTLE: u16 = 14;
const ROUTINE_SHIMMER: u16 = 15;
const ROUTINE_SMELTER: u16 = 16;
const ROUTINE_TYCOON: u16 = 20;
const ROUTINE_TYRANT: u16 = 21;
const ROUTINE_HOARDER: u16 = 22;
/// The control effect a resolved "gain control of target permanent" record
/// carries (CR 611.2).
const ROUTINE_STEAL: u16 = 23;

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
const S_SMELTER: [Static; 1] = one(ROUTINE_SMELTER);
const S_TYCOON: [Static; 1] = one(ROUTINE_TYCOON);
const S_TYRANT: [Static; 1] = one(ROUTINE_TYRANT);
const S_HOARDER: [Static; 1] = one(ROUTINE_HOARDER);

const fn of_type(types_any: u16) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl: Rel::Any,
        other: false,
        attached: false,
    }
}

/// A layer-2 control part giving its members to `arg` when it is a seat.
const fn l2(arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L2,
        op: Op::Control,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

const fn l4(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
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
            SMELTER => &S_SMELTER,
            TYCOON => &S_TYCOON,
            TYRANT => &S_TYRANT,
            HOARDER => &S_HOARDER,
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
                ext: 0,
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
            (ROUTINE_SMELTER, 0) => Some(l4(
                Op::AddTypes,
                u64::from(types::ARTIFACT),
                of_type(types::LAND),
            )),
            (ROUTINE_TYCOON, 0) => Some(l2(0, of_type(types::CREATURE))),
            (ROUTINE_TYRANT, 0) => Some(l2(1, of_type(types::CREATURE))),
            (ROUTINE_HOARDER, 0) => Some(l2(1, of_type(types::ARTIFACT))),
            (ROUTINE_STEAL, 0) => Some(l2(Part::EFFECT_CONTROLLER, Filter::SELF)),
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
            STONE | BULWARK | WEAVER | SHUTTLE | TYCOON | TYRANT | HOARDER => {
                static_cond::CONTROLS_AT_LEAST
            }
            _ => static_cond::NONE,
        }
    }

    fn static_cond_arg(&self, card: u16, _face: u8, _i: u8) -> (u16, u8) {
        match card {
            STONE | BULWARK | WEAVER | TYCOON | TYRANT => (types::ARTIFACT, 2),
            SHUTTLE | HOARDER => (types::CREATURE, 2),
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

    fn emit(&mut self, ev: &Event) -> ObjRef {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), ev, &[]).expect("emit")
    }

    fn create(&mut self, seat: u8, slot: u32, card: u16) -> ObjRef {
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | (u32::from(seat) << 24));
        self.emit(&ev)
    }

    /// Adds a resolved "gain control of target permanent" effect (CR 611.2,
    /// 613.1b): `target` goes to `seat` at timestamp `ts`.
    fn steal(&mut self, target: ObjRef, seat: u8, ts: u32) {
        let mut rec = CeRecord {
            src: target.to_u32(),
            scope: target.to_u32(),
            ts,
            routine: ROUTINE_STEAL,
            layer: layer::L2,
            ..CeRecord::ZERO
        };
        rec.set_controller(seat);
        let mut payload = [0u16; 192];
        assert!(record_to_words(&rec, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_c(0).with_flags(CE_ADD_KEEP_TS);
        emit::<NoJournal, (), St>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &ev,
            &payload[..RECORD_WORDS],
        )
        .expect("record");
    }

    fn controller(&mut self, slot: usize) -> u8 {
        self.pull(slot).controller()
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

/// #1994 (CR 613.8a, 611.3a): a provider over more than 32 objects ("every
/// land is also an artifact", later, over 41 lands) decides the earlier
/// gated effect's count window by window, never a stall: the count of two
/// artifacts holds and the gated land is a creature.
#[test]
fn a_condition_counts_a_type_a_provider_adds_to_more_than_thirty_two() {
    let mut w = World::new();
    w.create(0, 0, STONE); // gated: earlier
    for slot in 1..40 {
        w.create(0, slot, PLAIN);
    }
    w.create(0, 40, SMELTER); // provider: later
    let e = w.pull(0);
    assert_ne!(
        chars::types(&e) & types::CREATURE,
        0,
        "613.8a: the gated land waits for the provider, so its count holds"
    );
    assert_ne!(chars::types(&w.pull(39)) & types::ARTIFACT, 0);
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

/// CR 613.8a, 611.3a: a layer-2 control effect gated on "two or more
/// artifacts" (earlier timestamp) counts the artifacts its controller
/// controls; a later land's "gain control of target artifact" record (the
/// effect resolved before the walk) gives it the second artifact. The gated
/// effect must wait for that record even though the record reaches neither
/// its source nor any of its own members.
#[test]
fn a_gated_control_effect_waits_for_the_control_change_its_count_needs() {
    let mut w = World::new();
    w.create(0, 0, TYCOON); // x: earlier, gated on two artifacts
    w.create(0, 1, RELIC); // seat 0's artifact
    let art = w.create(1, 2, RELIC); // seat 1's artifact: y moves it
    w.create(1, 3, BIPED); // seat 1's creature: x takes it once the count holds
    w.steal(art, 0, 9); // y: later, gives `art` to seat 0
    w.pull(0);
    assert_eq!(
        w.controller(2),
        0,
        "613.8a: y applies, so seat 0 controls two artifacts"
    );
    assert_eq!(
        w.controller(3),
        0,
        "613.8a: the gated effect waits for y and then takes all creatures"
    );
    assert_eq!(
        w.special() & SP_CONTROL_REACHED,
        SP_CONTROL_REACHED,
        "613.8a: the gated control entry and the record are a pair"
    );
}

/// CR 613.8a, 613.7: reverse timestamp order gives the same answer; the
/// record already applied, so the count holds when the gated effect comes up.
#[test]
fn a_gated_control_effect_takes_what_an_earlier_control_change_unlocks() {
    let mut w = World::new();
    let art = w.create(1, 0, RELIC); // seat 1's artifact: y moves it
    w.create(0, 1, RELIC);
    w.create(0, 2, TYCOON); // x: later, gated on two artifacts
    w.create(1, 3, BIPED);
    w.steal(art, 0, 0); // y: earlier
    w.pull(2);
    assert_eq!(w.controller(0), 0, "613.7: y applies first");
    assert_eq!(
        w.controller(3),
        0,
        "613.8a: the count already holds, so x takes all creatures"
    );
}

/// CR 611.3a: a control change that does not move the count leaves the gated
/// effect off, so it takes nothing beyond the record's own target.
#[test]
fn a_control_change_that_leaves_the_count_short_does_not_start_the_gate() {
    let mut w = World::new();
    w.create(0, 0, TYCOON); // x: gated on two artifacts
    w.create(0, 1, RELIC); // the only artifact seat 0 controls
    let host = w.create(1, 2, BIPED); // y's target: a creature does not count
    w.create(1, 3, BIPED); // only x could take this one
    w.steal(host, 0, 9);
    w.pull(0);
    assert_eq!(w.controller(2), 0, "613.8a: y gives its target to seat 0");
    assert_eq!(
        w.controller(3),
        1,
        "611.3a: one artifact is short of the count, so x never applies"
    );
}

/// CR 613.8b: two gated control effects that are both live each move the
/// other's count away, so each depends on the other and neither can go first;
/// the walk falls back to timestamp order and the later one never starts.
#[test]
fn a_gated_control_effect_loop_falls_back_to_timestamp_order() {
    let mut w = World::new();
    w.create(0, 0, TYRANT); // older: 2+ artifacts -> all creatures to seat 1
    w.create(0, 1, HOARDER); // newer: 2+ creatures -> all artifacts to seat 1
    w.create(0, 2, RELIC);
    w.create(0, 3, RELIC); // the count TYRANT needs
    w.create(0, 4, BIPED);
    w.create(0, 5, BIPED); // the count HOARDER needs
    w.create(1, 6, RELIC);
    w.create(1, 7, BIPED);
    w.pull(0);
    assert_eq!(
        w.special() & SP_CONTROL_REACHED,
        SP_CONTROL_REACHED,
        "613.8a: each gated effect depends on the other"
    );
    assert_eq!(
        w.controller(4),
        1,
        "613.8b: the older effect applies first and gives its own creatures away"
    );
    assert_eq!(w.controller(5), 1, "613.8b: its whole board goes with it");
    assert_eq!(
        w.controller(2),
        0,
        "613.8b: the newer effect's count is gone by the time it is reached"
    );
    assert_eq!(w.controller(3), 0, "613.8b: so no artifact moves");
}
