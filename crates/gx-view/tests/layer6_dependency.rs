//! Layer 6 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.6, 613.1f, 613.7c):
//! an unstarted layer-6 static entry waits for any layer-6 `RemoveAll` entry of
//! the same CDA class that reaches its source, whatever the timestamps. A static
//! that already started in an earlier layer keeps applying (613.6); a loop of
//! waits falls back to timestamp order (613.8b); waits re-evaluate after each
//! pick (613.8c); keyword counters follow each applied entry's own timestamp
//! (613.7c); without `ABILITY_REACHED` the plain loop runs zero trials; more
//! than 32 layer-6 entries is a counted capacity stall.

gx_alloc::install!();

use std::sync::RwLock;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, counter, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `ABILITY_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_ABILITY_REACHED: u32 = 1 << 16;

/// Card ids (named without card-type words).
const CARD_BEAR: u16 = 1;
const CARD_CAPTAIN: u16 = 2; // 2/2, static: other creatures you control have flying
const CARD_CHARM: u16 = 3; // Aura, static: enchanted permanent loses all abilities
const CARD_STARTED_LORD: u16 = 4; // 2/2, 2-part static: L4 add Artifact + L6 grant flying
const CARD_HUSHER_A: u16 = 5; // 2/2 first strike, static: other creatures lose all abilities
const CARD_HUSHER_B: u16 = 6; // 2/2 trample, static: other creatures lose all abilities
const CARD_WIDE_HUSH: u16 = 7; // static: all creatures lose all abilities
const CARD_WATCHER: u16 = 8; // 2/2, static: other creatures you control have vigilance

/// Serialises the trial-count test against concurrent tests in this binary.
static TRIAL_LOCK: RwLock<()> = RwLock::new(());

const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_CAPTAIN: [Static; 1] = st1(10);
const S_CHARM: [Static; 1] = st1(11);
const S_STARTED: [Static; 1] = [Static {
    routine: 12,
    parts: 2,
    zones: 0,
}];
const S_HUSHER_A: [Static; 1] = st1(13);
const S_HUSHER_B: [Static; 1] = st1(14);
const S_WIDE_HUSH: [Static; 1] = st1(15);
const S_WATCHER: [Static; 1] = st1(16);

const OTHER_YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};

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
            CARD_CHARM => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            CARD_WIDE_HUSH => Face {
                types: ENCHANTMENT,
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
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_CAPTAIN => &S_CAPTAIN,
            CARD_CHARM => &S_CHARM,
            CARD_STARTED_LORD => &S_STARTED,
            CARD_HUSHER_A => &S_HUSHER_A,
            CARD_HUSHER_B => &S_HUSHER_B,
            CARD_WIDE_HUSH => &S_WIDE_HUSH,
            CARD_WATCHER => &S_WATCHER,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (10, 0) => part(layer::L6, Op::AddKeywords, kw::FLYING, OTHER_YOURS),
            (11, 0) => part(layer::L6, Op::RemoveAll, 0, Filter::ATTACHED),
            (12, 0) => part(layer::L4, Op::AddTypes, u64::from(ARTIFACT), OTHER_YOURS),
            (12, 1) => part(layer::L6, Op::AddKeywords, kw::FLYING, OTHER_YOURS),
            (13, 0) => part(layer::L6, Op::RemoveAll, 0, OTHER_CREATURES),
            (14, 0) => part(layer::L6, Op::RemoveAll, 0, OTHER_CREATURES),
            (15, 0) => part(layer::L6, Op::RemoveAll, 0, ALL_CREATURES),
            (16, 0) => part(layer::L6, Op::AddKeywords, kw::VIGILANCE, OTHER_YOURS),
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

fn unattach(g: &mut St, d: &mut Dv, a: u32) {
    let ev = Event::new(K::Unattach, 0).with_a(a);
    em::<NoJournal>(g, d, ev, &[]);
}

fn add_kw_counter(g: &mut St, d: &mut Dv, obj: u32, kw_mask: u64) {
    let id = u32::from(counter::KEYWORD_FROM) + kw_mask.trailing_zeros();
    let ev = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(obj)
        .with_c(id | (1 << 8));
    em::<NoJournal>(g, d, ev, &[]);
}

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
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

/// CR 613.8a, 613.1f: an older lord granting flying waits for a newer Aura
/// removing all abilities from the lord; nothing allocates, rebuild matches.
/// Reverse timestamp order (older removal) gives the same result.
#[test]
fn older_lord_waits_for_newer_ability_removal_on_source() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let captain = create(&mut g, &mut d, 1, CARD_CAPTAIN, 0); // older
    let charm = create(&mut g, &mut d, 2, CARD_CHARM, 0); // newer
    attach_to(&mut g, &mut d, charm, captain);
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, SP_ABILITY_REACHED);
    assert!(
        !chars::has(&entry(&d, 0), kw::FLYING),
        "613.8a: older lord waits for newer removal on its source"
    );
    assert_ne!(entry(&d, 1).flags & ch_flag::LOST_ALL, 0);
    assert!(rebuilt_same(&g, &d, &mut w));

    // Reverse timestamp order: wide removal enters before the lord.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR, 0);
    create(&mut g2, &mut d2, 1, CARD_WIDE_HUSH, 0); // older
    create(&mut g2, &mut d2, 2, CARD_CAPTAIN, 0); // newer
    pull_all(&g2, &mut d2, &mut w);
    assert!(!chars::has(&entry(&d2, 0), kw::FLYING));
    assert!(rebuilt_same(&g2, &d2, &mut w));
}

/// CR 613.8a: a newer ability removal on the bear (not the lord's source) is
/// not a provider of the lord: the enchanted bear loses flying by timestamp
/// while another bear still flies, and `ABILITY_REACHED` stays clear.
#[test]
fn removal_on_bear_not_lord_does_not_suppress_lord() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear1 = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    create(&mut g, &mut d, 1, CARD_BEAR, 0);
    create(&mut g, &mut d, 2, CARD_CAPTAIN, 0);
    let charm = create(&mut g, &mut d, 3, CARD_CHARM, 0);
    attach_to(&mut g, &mut d, charm, bear1);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    assert!(!chars::has(&entry(&d, 0), kw::FLYING));
    assert!(chars::has(&entry(&d, 1), kw::FLYING));
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.6: a multi-part static that already started in layer 4 (add Artifact)
/// keeps applying its layer-6 part (grant flying) even when a layer-6
/// `RemoveAll` removes all abilities from its source.
#[test]
fn a_started_static_keeps_applying_613_6() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let lord = create(&mut g, &mut d, 1, CARD_STARTED_LORD, 0);
    let charm = create(&mut g, &mut d, 2, CARD_CHARM, 0);
    attach_to(&mut g, &mut d, charm, lord);
    pull_all(&g, &mut d, &mut w);
    let bear = entry(&d, 0);
    assert_eq!(chars::types(&bear), CREATURE | ARTIFACT);
    assert!(
        chars::has(&bear, kw::FLYING),
        "613.6: static started in layer 4 keeps applying in layer 6"
    );
    assert_ne!(entry(&d, 1).flags & ch_flag::LOST_ALL, 0);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.8b: two lords each removing other creatures' abilities form a
/// dependency loop and fall back to timestamp order in both timestamp orders.
#[test]
fn a_layer_six_removal_loop_falls_back_to_timestamp_order() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut w = Box::new(Scratch::ZERO);

    // Order 1: Husher A (older) applies first -> B loses all abilities; A keeps first strike.
    let mut g1 = Box::new(St::EMPTY);
    let mut d1 = Box::new(Dv::ZERO);
    create(&mut g1, &mut d1, 0, CARD_HUSHER_A, 0); // older
    create(&mut g1, &mut d1, 1, CARD_HUSHER_B, 0); // newer
    pull_all(&g1, &mut d1, &mut w);
    assert_eq!(entry(&d1, 0).flags & ch_flag::LOST_ALL, 0);
    assert!(chars::has(&entry(&d1, 0), kw::FIRST_STRIKE));
    assert_ne!(entry(&d1, 1).flags & ch_flag::LOST_ALL, 0);
    assert!(!chars::has(&entry(&d1, 1), kw::TRAMPLE));
    assert!(rebuilt_same(&g1, &d1, &mut w));

    // Order 2: Husher B (older) applies first -> A loses all abilities; B keeps trample.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_HUSHER_B, 0); // older
    create(&mut g2, &mut d2, 1, CARD_HUSHER_A, 0); // newer
    pull_all(&g2, &mut d2, &mut w);
    assert_eq!(entry(&d2, 0).flags & ch_flag::LOST_ALL, 0);
    assert!(chars::has(&entry(&d2, 0), kw::TRAMPLE));
    assert_ne!(entry(&d2, 1).flags & ch_flag::LOST_ALL, 0);
    assert!(!chars::has(&entry(&d2, 1), kw::FIRST_STRIKE));
    assert!(rebuilt_same(&g2, &d2, &mut w));
}

/// CR 613.8c: waits re-evaluate after each application. Captain (oldest:
/// others gain flying), Husher (middle: others lose all abilities), Charm
/// (newest: attached to Husher, loses all abilities). Charm applies first and
/// silences Husher, so Captain no longer waits and grants flying to Bear.
#[test]
fn waits_are_reevaluated_after_each_application_613_8c() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR, 0);
    create(&mut g, &mut d, 1, CARD_CAPTAIN, 0); // oldest
    let husher = create(&mut g, &mut d, 2, CARD_HUSHER_A, 0); // middle
    let charm = create(&mut g, &mut d, 3, CARD_CHARM, 0); // newest
    attach_to(&mut g, &mut d, charm, husher);
    pull_all(&g, &mut d, &mut w);
    assert!(
        chars::has(&entry(&d, 0), kw::FLYING),
        "613.8c: Charm silenced Husher before Husher could silence Captain"
    );
    assert_eq!(entry(&d, 1).flags & ch_flag::LOST_ALL, 0);
    assert_ne!(entry(&d, 2).flags & ch_flag::LOST_ALL, 0);
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// Without `ABILITY_REACHED`, `walk_layers` takes the plain loop and runs zero
/// trials. Attaching the Aura to the lord sets `ABILITY_REACHED` and runs
/// trials; unattaching it clears `ABILITY_REACHED` and stays equal to rebuild.
#[test]
fn a_game_without_ability_reach_takes_the_plain_loop() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    let captain = create(&mut g, &mut d, 1, CARD_CAPTAIN, 0);
    let charm = create(&mut g, &mut d, 2, CARD_CHARM, 0);
    attach_to(&mut g, &mut d, charm, bear);
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g, &mut d, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "plain loop must run no trial when ABILITY_REACHED is clear"
    );
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);

    // Move Charm onto Captain: ABILITY_REACHED turns on and runs trials.
    attach_to(&mut g, &mut d, charm, captain);
    #[cfg(debug_assertions)]
    let before_dep = chars::trial_count();
    pull_all(&g, &mut d, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, SP_ABILITY_REACHED);
    #[cfg(debug_assertions)]
    assert!(
        chars::trial_count() > before_dep,
        "dependent pair must run trial"
    );
    assert!(!chars::has(&entry(&d, 0), kw::FLYING));
    assert!(rebuilt_same(&g, &d, &mut w));

    // Unattach Charm: ABILITY_REACHED clears incrementally and matches rebuild.
    unattach(&mut g, &mut d, charm);
    pull_all(&g, &mut d, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    assert!(chars::has(&entry(&d, 0), kw::FLYING));
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// CR 613.7c under dependency order: keyword counters still respect each
/// applied entry's own timestamp window (an older flying counter is stripped by
/// `RemoveAll`, while a newer trample counter survives).
#[test]
fn keyword_counters_follow_timestamps_under_dependency_order() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bear = create(&mut g, &mut d, 0, CARD_BEAR, 0);
    create(&mut g, &mut d, 1, CARD_WATCHER, 0); // oldest: grants vigilance
    add_kw_counter(&mut g, &mut d, bear, kw::FLYING); // older than Wide Hush
    create(&mut g, &mut d, 2, CARD_WIDE_HUSH, 0); // removes all abilities from creatures
    add_kw_counter(&mut g, &mut d, bear, kw::TRAMPLE); // newer than Wide Hush
    pull_all(&g, &mut d, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, SP_ABILITY_REACHED);
    let b = entry(&d, 0);
    assert!(!chars::has(&b, kw::VIGILANCE), "Watcher was silenced");
    assert!(!chars::has(&b, kw::FLYING), "older flying counter stripped");
    assert!(chars::has(&b, kw::TRAMPLE), "newer trample counter kept");
    assert!(rebuilt_same(&g, &d, &mut w));
}

/// More than 32 layer-6 entries in one dependency run returns a counted
/// capacity stall (`DeriveError::Capacity(ViewId::Chars)`).
#[test]
fn more_than_thirty_two_layer_six_entries_returns_capacity_error() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_WIDE_HUSH, 0);
    for i in 0..64u32 {
        create(&mut g, &mut d, 1 + i, CARD_CAPTAIN, 0);
    }
    let r = derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}
