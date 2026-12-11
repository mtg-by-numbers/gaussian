//! Layer 2 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.1b, 613.7):
//! a control Aura's static, whose "you" is its source's controller as the
//! layers stand, waits for every control effect that would give its source
//! to another seat, whatever the timestamps. A loop of such waits falls
//! back to timestamp order. The walk over R gives what a rebuild gives, and
//! more than `chars::dep::MAX` layer-2 entries is a counted capacity stall.

gx_alloc::install!();

use gx_prog::filter::{Clause, Filter as ProgFilter, patch};
use gx_state::event::emit::{RECORD_WORDS, ce_scope, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer, static_cond};
use gx_view::derive::{self, Buffer, ViewId};

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};

/// `ce_orders` header `SPECIAL` offset and `CONTROL_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_CONTROL_REACHED: u32 = 16;

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

/// Cards:
/// - 1: a bear (1/1 creature)
/// - 6: an Equipment (+1/+0 to the equipped creature)
/// - 14: a control Aura (613.1b)
/// - 15: a Creature Enchantment giving all creatures to literal seat 2
/// - 16: an Enchantment stealing creatures opponents control (`Rel::Opponent`)
/// - 18: card 15 gated on the city's blessing (CR 702.131c)
///
/// Routines:
/// - 101: a control record on its source
/// - 102: an un-locked control record (`Rel::Opponent`, all creatures)
struct Prog;

const EQUIP: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const CTL_AURA: [Static; 1] = [Static {
    routine: 14,
    parts: 1,
    zones: 0,
}];
const CTL_LITERAL_2: [Static; 1] = [Static {
    routine: 15,
    parts: 1,
    zones: 0,
}];
const CTL_OPP_CREATURES: [Static; 1] = [Static {
    routine: 16,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            6 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name,
                ..Face::default()
            },
            14 => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            15 | 18 => Face {
                types: CREATURE | ENCHANTMENT,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            16 => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                name,
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            6 => &EQUIP,
            14 => &CTL_AURA,
            15 | 18 => &CTL_LITERAL_2,
            16 => &CTL_OPP_CREATURES,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (11, 0) => part(layer::L7C, Op::ModPt, 1, Filter::ATTACHED),
            (14, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::ATTACHED)
            },
            (15, 0) => Part {
                arg: 2,
                ..part(
                    layer::L2,
                    Op::Control,
                    0,
                    Filter {
                        self_only: false,
                        types_any: CREATURE,
                        ctl: Rel::Any,
                        other: false,
                        attached: false,
                    },
                )
            },
            (16, 0) | (102, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(
                    layer::L2,
                    Op::Control,
                    0,
                    Filter {
                        self_only: false,
                        types_any: CREATURE,
                        ctl: Rel::Opponent,
                        other: false,
                        attached: false,
                    },
                )
            },
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == 18 && face == 0 && i == 0 {
            static_cond::CITYS_BLESSING
        } else {
            static_cond::NONE
        }
    }
}

/// Program where card 17 is an Enchantment whose static `Op::Control` uses a
/// program `part_filter` with `patch::CTRL_NE` (opponent-controlled) while its
/// coarse `Part::filter.ctl` is `Rel::Any`.
struct FilterProg;

const CTL_PF_OPP: [Static; 1] = [Static {
    routine: 17,
    parts: 1,
    zones: 0,
}];

const PF_OPPONENT: ProgFilter = ProgFilter {
    clauses: [
        Clause {
            mask: 0,
            want: 0,
            patch: patch::CTRL_NE,
        },
        Clause {
            mask: 0,
            want: 0,
            patch: patch::NONE,
        },
        Clause {
            mask: 0,
            want: 0,
            patch: patch::NONE,
        },
        Clause {
            mask: 0,
            want: 0,
            patch: patch::NONE,
        },
    ],
    n: 1,
    ..ProgFilter::ANY
};

impl Program for FilterProg {
    fn face(&self, card: u16, face: u8) -> Face {
        match card {
            17 => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Prog.face(card, face),
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match card {
            17 => &CTL_PF_OPP,
            _ => Prog.statics(card, face),
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match (routine, i) {
            (17, 0) => Some(Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(
                    layer::L2,
                    Op::Control,
                    0,
                    Filter {
                        self_only: false,
                        types_any: CREATURE,
                        ctl: Rel::Any,
                        other: false,
                        attached: false,
                    },
                )
            }),
            _ => Prog.part(routine, i),
        }
    }
    fn has_part_filters(&self) -> bool {
        true
    }
    fn part_filter(&self, routine: u16, part: u8) -> Option<&ProgFilter> {
        match (routine, part) {
            (17, 0) => Some(&PF_OPPONENT),
            _ => None,
        }
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all_with<P: Program>(g: &St, d: &mut Dv, p: &P, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, p, w, v).expect("pull");
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    pull_all_with(g, d, &Prog, w);
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u32, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) -> Event {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em::<NoJournal>(g, d, ev, &[]);
    ev
}

/// Slot `si`'s chars entry in `d`, `gen` and `changed` aside.
fn entry(d: &Dv, si: usize) -> gx_state::store::d06_layers::ChEntry {
    let mut e = gx_view::chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

/// Every slot's chars entry equal to a rebuild's, and the other views.
fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = gx_state::store::d06_layers::ChEntry::ZERO;
        let (mut x, mut y) = (
            gx_view::chars::get(&d.view(), s).unwrap_or(z),
            gx_view::chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

/// A rebuild of `g`'s views in `full`, equal to `d`'s.
fn rebuilt_same_with<P: Program>(g: &St, d: &Dv, p: &P, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all_with(g, &mut full, p, w);
    same(d, &full)
}

fn rebuilt_same(g: &St, d: &Dv, w: &mut Scratch) -> bool {
    rebuilt_same_with(g, d, &Prog, w)
}

/// CR 613.8a: seat 1's control Aura enchants seat 0's creature; a newer
/// control Aura of seat 2 enchants the first. The first waits for the
/// second, so seat 2 controls both.
#[test]
fn a_newer_control_aura_on_an_older_one_moves_its_creature() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let creature = create(&mut g, &mut d, 0, 1, 0);
    let older = create(&mut g, &mut d, 1, 14, 1);
    let newer = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, older, creature);
    attach_to(&mut g, &mut d, newer, older);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        entry(&d, 1).controller(),
        2,
        "the newer Aura steals the older"
    );
    assert_eq!(entry(&d, 0).controller(), 2, "613.8a: the older Aura waits");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a, 613.7: the same pair with the provider older (the first Aura
/// attached to the creature after the second enchants it, a new timestamp,
/// 613.7e): timestamp order and dependency order agree.
#[test]
fn an_older_provider_gives_the_same_answer() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let creature = create(&mut g, &mut d, 0, 1, 0);
    let first = create(&mut g, &mut d, 1, 14, 1);
    let stealer = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, stealer, first);
    attach_to(&mut g, &mut d, first, creature);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 1).controller(), 2);
    assert_eq!(entry(&d, 0).controller(), 2);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8c: after each application the waits are decided again. An
/// independent control Aura of seat 3 (oldest) applies first; then the
/// stealing Aura; then the Aura that waited for it. A change that re-walks
/// one creature gives what a rebuild gives.
#[test]
fn the_waits_are_decided_again_after_each_application() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let a = create(&mut g, &mut d, 0, 1, 0);
    let b = create(&mut g, &mut d, 1, 1, 0);
    let free = create(&mut g, &mut d, 2, 14, 3);
    let older = create(&mut g, &mut d, 3, 14, 1);
    let newer = create(&mut g, &mut d, 4, 14, 2);
    attach_to(&mut g, &mut d, free, b);
    attach_to(&mut g, &mut d, older, a);
    attach_to(&mut g, &mut d, newer, older);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 1).controller(), 3, "the independent Aura");
    assert_eq!(entry(&d, 0).controller(), 2, "the waiting Aura");
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(a)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 0).controller(), 2, "the walk over R");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: two control Auras enchanting each other each wait for the
/// other; the earliest on the loop applies first, as timestamp order says.
#[test]
fn a_loop_falls_back_to_timestamp_order() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let x = create(&mut g, &mut d, 0, 14, 1);
    let y = create(&mut g, &mut d, 1, 14, 2);
    attach_to(&mut g, &mut d, x, y);
    attach_to(&mut g, &mut d, y, x);
    pull_all(&g, &mut d, &mut w);
    // x (older) gives y to seat 1; y then applies for seat 1 and gives x to
    // seat 1.
    assert_eq!(entry(&d, 1).controller(), 1);
    assert_eq!(entry(&d, 0).controller(), 1);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// More layer-2 entries than the dependency order holds is a counted
/// capacity stall, never a silent timestamp order.
#[test]
fn more_than_the_cap_of_layer_two_entries_is_a_capacity_stall() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let mut host = create(&mut g, &mut d, 0, 1, 0);
    let n = 65; // one over `chars::dep::MAX_GROUPS`
    for i in 0..n {
        let aura = create(&mut g, &mut d, 1 + i as u32, 14, 1 + (i % 3) as u8);
        attach_to(&mut g, &mut d, aura, host);
        host = aura;
    }
    let r = derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(derive::DeriveError::Capacity(ViewId::Chars)));
}

/// CR 613.7, 613.8a: a literal-seat control static (`arg = 2`, `Rel::Any`, no
/// controller-reading filter) does not read its source's controller, so a newer
/// Aura changing its source's controller is NOT a provider; timestamp order
/// applies (`x` then `y`), leaving `x` under seat 3.
#[test]
fn literal_seat_static_does_not_depend_on_aura_changing_its_controller() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let x = create(&mut g, &mut d, 0, 15, 0);
    let y = create(&mut g, &mut d, 1, 14, 3);
    attach_to(&mut g, &mut d, y, x);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        entry(&d, 0).controller(),
        3,
        "CR 613.7/613.8a: literal-seat static does not wait for newer Aura; y applies last"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a: a controller-filtered static (`Rel::Opponent`, ts 1, seat 1)
/// depends on a newer Aura (`y`, ts 2, seat 2) that gives seat 1's creature `C`
/// to seat 2 (changing what `x` applies to): `y` applies first, then `x` steals
/// `C` back to seat 1.
#[test]
fn controller_filtered_control_static_depends_on_effect_changing_creature_controller() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let c = create(&mut g, &mut d, 0, 1, 1);
    let _x = create(&mut g, &mut d, 1, 16, 1);
    let y = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, y, c);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "controller-filtered pair sets CONTROL_REACHED"
    );
    assert_eq!(
        entry(&d, 0).controller(),
        1,
        "CR 613.8a: y makes C opponent-controlled, then x steals C to seat 1"
    );
    assert!(rebuilt_same(&g, &d, &mut w));

    // Incremental walk when an unrelated creature is dirtied must agree with rebuild.
    let other = create(&mut g, &mut d, 3, 1, 0);
    pull_all(&g, &mut d, &mut w);
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(other)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 0).controller(), 1, "incremental walk agrees");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a: same membership-change dependency when `x` filters opponents via
/// a program `part_filter` (`patch::CTRL_NE`) rather than `Part::filter.ctl`.
#[test]
fn part_filter_opponent_control_static_depends_on_effect_changing_creature_controller() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let c = create(&mut g, &mut d, 0, 1, 1);
    let _x = create(&mut g, &mut d, 1, 17, 1);
    let y = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, y, c);
    let armed = gx_alloc::check::arm();
    pull_all_with(&g, &mut d, &FilterProg, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "part_filter CTRL_NE pair sets CONTROL_REACHED"
    );
    assert_eq!(
        entry(&d, 0).controller(),
        1,
        "CR 613.8a: y makes C opponent-controlled for part_filter CTRL_NE, then x steals C"
    );
    assert!(rebuilt_same_with(&g, &d, &FilterProg, &mut w));
}

/// CR 613.8a: same membership-change dependency when `x` is an un-locked
/// `CeRecord` (`scope == NONE`) with `Rel::Opponent`.
#[test]
fn unlocked_controller_filtered_record_depends_on_effect_changing_creature_controller() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let c = create(&mut g, &mut d, 0, 1, 1);
    let src = create(&mut g, &mut d, 1, 1, 1);
    let mut rec = CeRecord {
        src,
        scope: ce_scope::NONE,
        routine: 102,
        ..CeRecord::ZERO
    };
    rec.set_controller(1);
    let mut payload = [0u16; 192];
    assert!(record_to_words(&rec, &mut payload));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::CeAdd, 0).with_c(0),
        &payload[..RECORD_WORDS],
    );
    let y = create(&mut g, &mut d, 2, 14, 2);
    attach_to(&mut g, &mut d, y, c);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "un-locked Rel::Opponent CeRecord pair sets CONTROL_REACHED"
    );
    assert_eq!(
        entry(&d, 0).controller(),
        1,
        "CR 613.8a: y makes C opponent-controlled, then un-locked CeRecord steals C"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a: when `y` is a targeted `CeRecord` (`scope = C`, `record != NO_RECORD`)
/// giving `C` to seat 2, neither entry's source is reached by the other — only
/// `filters_by_controller` in `ce::delta::control_reached` sets `CONTROL_REACHED`
/// so Layer 2 enters dependency order and `x` steals `C` back to seat 1.
#[test]
fn controller_filtered_static_with_targeted_record_sets_control_reached() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let c = create(&mut g, &mut d, 0, 1, 1);
    let _x = create(&mut g, &mut d, 1, 16, 1);
    let mut rec = CeRecord {
        src: c,
        scope: c,
        routine: 101,
        ..CeRecord::ZERO
    };
    rec.set_controller(2);
    let mut payload = [0u16; 192];
    assert!(record_to_words(&rec, &mut payload));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::CeAdd, 0).with_c(0),
        &payload[..RECORD_WORDS],
    );
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_ne!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "ce::delta::control_reached must set CONTROL_REACHED for controller-filtered static + record"
    );
    assert_eq!(
        entry(&d, 0).controller(),
        1,
        "CR 613.8a: record y gives C to seat 2, then x steals C back to seat 1"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// Negative guard: a single Layer-2 control entry — even controller-filtered —
/// cannot have a Layer-2 dependency pair and must leave `CONTROL_REACHED` clear.
#[test]
fn single_controller_filtered_control_entry_leaves_control_reached_clear() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let _c = create(&mut g, &mut d, 0, 1, 0);
    let _x = create(&mut g, &mut d, 1, 16, 1);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "single Rel::Opponent Layer-2 control entry leaves CONTROL_REACHED clear"
    );

    (*g, *d) = (St::EMPTY, Dv::ZERO);
    let _c2 = create(&mut g, &mut d, 0, 1, 0);
    let _x2 = create(&mut g, &mut d, 1, 17, 1);
    pull_all_with(&g, &mut d, &FilterProg, &mut w);
    assert_eq!(
        special(&d) & SP_CONTROL_REACHED,
        0,
        "single part_filter CTRL_NE Layer-2 control entry leaves CONTROL_REACHED clear"
    );
}

/// CR 613.8a: a controller-filtered control static `x` depends on a static `y`
/// when `y` moves some object into `x`'s set; the walk must find the same
/// order when only a creature `y` leaves alone is dirty. Here `y` gives every
/// creature to seat 2, so it flips the seat-1 creature (not dirty) into the set
/// of `x`, which takes opponents' creatures for seat 1.
#[test]
fn control_dependency_sees_members_outside_the_dirty_set() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let quiet = create(&mut g, &mut d, 0, 1, 1);
    let dirty = create(&mut g, &mut d, 1, 1, 2);
    let _x = create(&mut g, &mut d, 2, 16, 1);
    let _y = create(&mut g, &mut d, 3, 15, 0);
    pull_all(&g, &mut d, &mut w);
    assert!(rebuilt_same(&g, &d, &mut w));
    assert_eq!(entry(&d, 0).controller(), 1, "x applies after y");
    let _ = quiet;
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(dirty)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(entry(&d, 0).controller(), 1, "incremental walk agrees");
    assert!(rebuilt_same(&g, &d, &mut w), "incremental equals rebuild");
}

/// Gives `seat` the city's blessing (CR 702.131c).
fn bless(g: &mut St, d: &mut Dv, seat: u8) {
    let ev = Event::new(K::Designate, 0)
        .with_seat(seat)
        .with_c(u32::from(gx_state::event::designation::CITYS_BLESSING));
    em::<NoJournal>(g, d, ev, &[]);
}

/// CR 613.8a: a blessing-gated literal-seat control static holds under both
/// the source's seat and the seat a newer Aura would give it to (both hold the
/// city's blessing), so the Aura changes neither its existence nor what it
/// does: no dependency, timestamp order, and the Aura applies last.
#[test]
fn blessing_gated_static_with_unchanged_blessing_does_not_depend_on_aura() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    bless(&mut g, &mut d, 0);
    bless(&mut g, &mut d, 3);
    let x = create(&mut g, &mut d, 0, 18, 0);
    let y = create(&mut g, &mut d, 1, 14, 3);
    attach_to(&mut g, &mut d, y, x);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        entry(&d, 0).controller(),
        3,
        "CR 613.8a: same blessing under both seats, y applies last"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8a guard: when the Aura's seat lacks the blessing, the static would
/// stop applying, so it does depend on the Aura and applies after it.
#[test]
fn blessing_gated_static_depends_on_aura_that_changes_the_blessing() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    bless(&mut g, &mut d, 0);
    let x = create(&mut g, &mut d, 0, 18, 0);
    let y = create(&mut g, &mut d, 1, 14, 3);
    attach_to(&mut g, &mut d, y, x);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        entry(&d, 0).controller(),
        3,
        "CR 613.8a: x is unblessed once y applies, so it stays under seat 3"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}
