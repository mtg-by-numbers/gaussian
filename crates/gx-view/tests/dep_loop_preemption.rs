//! Dependency loop preemption and sink-SCC ordering (CR 613.8b):
//! an independent effect and a sink dependency loop are both ready when
//! neither depends on any other unapplied effect; among all ready unapplied
//! effects, the one with the earliest timestamp applies next. A loop that
//! transitively depends on an outside effect is not a sink loop and waits for
//! that outside effect first.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{self, Buffer, ViewId};

/// Card ids (named without card-type words).
const CARD_HOUND: u16 = 1; // Creature 2/2
const CARD_RELIC: u16 = 2; // Artifact
const CARD_GOLEM: u16 = 3; // Artifact Creature 2/2
const CARD_HUSHER_A: u16 = 10; // Creature 2/2 first strike; L6 RemoveAll on other creatures
const CARD_HUSHER_B: u16 = 11; // Creature 2/2 trample; L6 RemoveAll on other creatures
const CARD_WIND_CHIME: u16 = 12; // Enchantment; L6 AddKeywords(FLYING) on all creatures
const CARD_SILENCE_CHARM: u16 = 13; // Aura; L6 RemoveAll on attached permanent
const CARD_FORGE_LOOM: u16 = 20; // Enchantment; L4 SetTypes(ARTIFACT) on creatures
const CARD_FLESH_LOOM: u16 = 21; // Enchantment; L4 SetTypes(CREATURE) on artifacts
const CARD_TERRA_LOOM: u16 = 22; // Enchantment; L4 AddTypes(LAND) on creatures
const CARD_PRUNE_CHARM: u16 = 23; // Aura; L4 RemoveTypes(LAND) on attached permanent
const CARD_VEIL_CHARM: u16 = 24; // Aura; L4 SetTypes(CREATURE | ENCHANTMENT) on attached permanent

const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_HUSHER_A: [Static; 1] = st1(10);
const S_HUSHER_B: [Static; 1] = st1(11);
const S_WIND_CHIME: [Static; 1] = st1(12);
const S_SILENCE_CHARM: [Static; 1] = st1(13);
const S_FORGE_LOOM: [Static; 1] = st1(20);
const S_FLESH_LOOM: [Static; 1] = st1(21);
const S_TERRA_LOOM: [Static; 1] = st1(22);
const S_PRUNE_CHARM: [Static; 1] = st1(23);
const S_VEIL_CHARM: [Static; 1] = st1(24);

const OTHER_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: true,
    attached: false,
};

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const ALL_ARTIFACTS: Filter = Filter {
    self_only: false,
    types_any: ARTIFACT,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn part(lay: u8, op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: lay,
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
            CARD_HOUND => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            CARD_RELIC => Face {
                types: ARTIFACT,
                name,
                ..Face::default()
            },
            CARD_GOLEM => Face {
                types: ARTIFACT | CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            CARD_HUSHER_A => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::FIRST_STRIKE,
                name,
                ..Face::default()
            },
            CARD_HUSHER_B => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::TRAMPLE,
                name,
                ..Face::default()
            },
            CARD_SILENCE_CHARM | CARD_PRUNE_CHARM | CARD_VEIL_CHARM => Face {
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

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_HUSHER_A => &S_HUSHER_A,
            CARD_HUSHER_B => &S_HUSHER_B,
            CARD_WIND_CHIME => &S_WIND_CHIME,
            CARD_SILENCE_CHARM => &S_SILENCE_CHARM,
            CARD_FORGE_LOOM => &S_FORGE_LOOM,
            CARD_FLESH_LOOM => &S_FLESH_LOOM,
            CARD_TERRA_LOOM => &S_TERRA_LOOM,
            CARD_PRUNE_CHARM => &S_PRUNE_CHARM,
            CARD_VEIL_CHARM => &S_VEIL_CHARM,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            10 | 11 => part(layer::L6, Op::RemoveAll, 0, OTHER_CREATURES),
            12 => part(layer::L6, Op::AddKeywords, kw::FLYING, ALL_CREATURES),
            13 => part(layer::L6, Op::RemoveAll, 0, Filter::ATTACHED),
            20 => part(layer::L4, Op::SetTypes, u64::from(ARTIFACT), ALL_CREATURES),
            21 => part(layer::L4, Op::SetTypes, u64::from(CREATURE), ALL_ARTIFACTS),
            22 => part(layer::L4, Op::AddTypes, u64::from(LAND), ALL_CREATURES),
            23 => part(
                layer::L4,
                Op::RemoveTypes,
                u64::from(LAND),
                Filter::ATTACHED,
            ),
            24 => part(
                layer::L4,
                Op::SetTypes,
                u64::from(CREATURE | ENCHANTMENT),
                Filter::ATTACHED,
            ),
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, &Prog, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) -> u32 {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[]).to_u32()
}

fn attach_to(g: &mut St, d: &mut Dv, a: u32, b: u32) {
    let ev = Event::new(K::Attach, 0).with_a(a).with_b(b);
    em::<NoJournal>(g, d, ev, &[]);
}

fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = ChEntry::ZERO;
        let (mut x, mut y) = (
            chars::get(&d.view(), s).unwrap_or(z),
            chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

fn rebuilt_same(g: &St, d: &Dv, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, w);
    same(d, &full)
}

/// CR 613.8b: Layer 6 mutual loop `{A(ts=10), B(ts=20)}` + newer independent
/// `C(ts=30)` (Enchantment granting flying to all creatures). Neither `A` nor
/// `B` depends on `C`, and `C` depends on neither. `A` (ts=10) applies before
/// `C` (ts=30), silencing `B` first; then `C` grants flying to both `A` and `B`.
#[test]
fn layer6_newer_independent_does_not_preempt_earlier_loop() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_HUSHER_A, 0); // ts=10
    create(&mut g, &mut d, 1, CARD_HUSHER_B, 0); // ts=20
    create(&mut g, &mut d, 2, CARD_WIND_CHIME, 0); // ts=30 (independent)
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    let a = entry(&d, 0);
    let b = entry(&d, 1);
    assert_eq!(a.flags & ch_flag::LOST_ALL, 0);
    assert!(chars::has(&a, kw::FIRST_STRIKE));
    assert!(chars::has(&a, kw::FLYING));
    assert_ne!(b.flags & ch_flag::LOST_ALL, 0);
    assert!(!chars::has(&b, kw::TRAMPLE));
    assert!(
        chars::has(&b, kw::FLYING),
        "613.8b: A(ts=10) must apply before C(ts=30) so C's flying stays on B"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: Layer 6 loop `A(ts=10) <-> B(ts=20)` where `A` also depends on
/// newer independent Aura `C(ts=30)` attached to `A`. `{A, B}` is not a sink
/// SCC, so `C` must apply first (silencing `A`), letting `B` survive with
/// trample.
#[test]
fn layer6_loop_depending_on_independent_waits_for_it() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let ha = create(&mut g, &mut d, 0, CARD_HUSHER_A, 0); // ts=10
    create(&mut g, &mut d, 1, CARD_HUSHER_B, 0); // ts=20
    let charm = create(&mut g, &mut d, 2, CARD_SILENCE_CHARM, 0); // ts=30
    attach_to(&mut g, &mut d, charm, ha);
    pull_all(&g, &mut d, &mut w);
    let a = entry(&d, 0);
    let b = entry(&d, 1);
    assert_ne!(a.flags & ch_flag::LOST_ALL, 0);
    assert!(!chars::has(&a, kw::FIRST_STRIKE));
    assert_eq!(
        b.flags & ch_flag::LOST_ALL,
        0,
        "613.8b: C(ts=30) silences A before A can silence B"
    );
    assert!(chars::has(&b, kw::TRAMPLE));
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: Layer 4 loop `A(ts=10) <-> B(ts=20)` where ONLY `B` depends on
/// newer independent `C(ts=30)` (`A` reaches `C` transitively via `A -> B -> C`,
/// not directly). `{A, B}` is not a sink SCC, so `C` applies first (Golem ->
/// Creature Enchantment), then `A` (Golem -> Artifact, overwriting Enchantment),
/// then `B` (Golem -> Creature, without Enchantment).
#[test]
fn layer4_loop_with_transitive_dep_on_independent_waits_for_it() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let golem = create(&mut g, &mut d, 0, CARD_GOLEM, 0); // Artifact Creature
    create(&mut g, &mut d, 1, CARD_HOUND, 0); // Creature
    create(&mut g, &mut d, 2, CARD_RELIC, 0); // Artifact
    create(&mut g, &mut d, 3, CARD_FORGE_LOOM, 0); // A (ts=10): Creature -> Artifact
    create(&mut g, &mut d, 4, CARD_FLESH_LOOM, 0); // B (ts=20): Artifact -> Creature
    let veil = create(&mut g, &mut d, 5, CARD_VEIL_CHARM, 0); // C (ts=30): attached -> Creature Enchantment
    attach_to(&mut g, &mut d, veil, golem);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        chars::types(&entry(&d, 0)),
        CREATURE,
        "613.8b: C must apply before A so A overwrites Enchantment and B turns Golem into Creature"
    );
    assert_eq!(chars::types(&entry(&d, 1)), CREATURE);
    assert_eq!(chars::types(&entry(&d, 2)), CREATURE);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: Layer 4 `A(ts=10)` depends on sink loop `{B(ts=20), C(ts=30)}`,
/// plus newer independent Aura `D(ts=40)` (`RemoveTypes(LAND)` on Hound).
/// `{B, C}` is a sink SCC earlier than `D`, so `B` runs, then `C`, then `A`
/// (ts=10 < ts=40, adding Land to Hound and Relic), then `D` (removing Land
/// from Hound). If `D` preempted `{B, C}`, Hound would wrongly retain Land.
#[test]
fn layer4_dependent_on_loop_plus_newer_independent() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let hound = create(&mut g, &mut d, 0, CARD_HOUND, 0); // Creature
    create(&mut g, &mut d, 1, CARD_RELIC, 0); // Artifact
    create(&mut g, &mut d, 2, CARD_TERRA_LOOM, 0); // A (ts=10): Creatures gain Land
    create(&mut g, &mut d, 3, CARD_FORGE_LOOM, 0); // B (ts=20): Creature -> Artifact
    create(&mut g, &mut d, 4, CARD_FLESH_LOOM, 0); // C (ts=30): Artifact -> Creature
    let prune = create(&mut g, &mut d, 5, CARD_PRUNE_CHARM, 0); // D (ts=40): attached loses Land
    attach_to(&mut g, &mut d, prune, hound);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(
        chars::types(&entry(&d, 0)),
        CREATURE,
        "613.8b: B -> C -> A -> D removes Land from Hound"
    );
    assert_eq!(
        chars::types(&entry(&d, 1)),
        CREATURE | LAND,
        "Relic receives Land from A after B -> C"
    );
    assert!(rebuilt_same(&g, &d, &mut w));
}
