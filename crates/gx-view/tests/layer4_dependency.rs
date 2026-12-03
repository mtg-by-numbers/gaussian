//! Layer 4 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.1d, 613.7):
//! a layer-4 effect whose scope reads types or subtypes waits for every
//! layer-4 effect that would change its membership, whatever the timestamps.
//! A loop of waits falls back to timestamp order; a game with no dependent
//! pair keeps the plain loop and runs no trial; more than 32 trial copies
//! (or layer-4 entries) is a counted capacity stall.

gx_alloc::install!();

use std::sync::RwLock;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::{self as pf, ALL_CREATURE_TYPES, Atom, SUBTYPE_CELLS, Subtypes, atom, cmp};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `TYPES_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_TYPES_REACHED: u16 = 128;

/// Subtype ids (non-zero; Forest/Swamp are land subtypes, Zombie/Goblin are creature subtypes).
const SUB_FOREST: u16 = 1;
const SUB_SWAMP: u16 = 2;
const SUB_ZOMBIE: u16 = 3;
const SUB_GOBLIN: u16 = 4;

/// Card ids (named without card-type words).
const CARD_MEADOW: u16 = 1;
const CARD_HOUND: u16 = 2;
const CARD_RELIC: u16 = 3;
const CARD_GROVE: u16 = 4; // land with subtype Forest
const CARD_BOG_BEAST: u16 = 5; // land creature
const CARD_BOG_GROVE: u16 = 6; // land creature with subtype Forest
const CARD_SPINE: u16 = 10; // creatures are also artifacts
const CARD_FIELD: u16 = 11; // lands are also creatures
const CARD_FORGE_LOOM: u16 = 12; // creatures become artifacts
const CARD_FLESH_LOOM: u16 = 13; // artifacts become creatures
const CARD_MOSS_LOOM: u16 = 14; // Forests are also Swamps (program filter)
const CARD_ROOT_LOOM: u16 = 15; // lands are also Forests
const CARD_BEAST_LOOM: u16 = 16; // lands become creatures (strips Forest)
const CARD_GROVE_MARK: u16 = 17; // Forests are also artifacts (program filter)
const CARD_SELF_A: u16 = 18; // self-only layer-4 AddTypes
const CARD_SELF_B: u16 = 19; // self-only layer-4 AddTypes
const CARD_SHIMMER: u16 = 20; // artifacts are also enchantments
const CARD_CRYPT_BELL: u16 = 21; // unconditional AddSubtypes(ZOMBIE)
const CARD_CRYPT_CHARM: u16 = 22; // attached Aura AddSubtypes(ZOMBIE)
const CARD_CRYPT_MOOR: u16 = 23; // land with self-only AddSubtypes(ZOMBIE)
const CARD_SHIFT_BELL: u16 = 24; // unconditional AddSubtypes(ALL_CREATURE_TYPES)
const CARD_WARREN_BELL: u16 = 25; // unconditional SetCreatureSubtypes(GOBLIN)
const CARD_ROT_BELL: u16 = 26; // unconditional RemoveSubtypes(ZOMBIE)
const CARD_SCOUR_BELL: u16 = 27; // unconditional RemoveTypes(LAND)
const CARD_FIXED_BELL: u16 = 29; // 2-part static: L2 Control + L4 AddSubtypes(ZOMBIE)
const CARD_SET_SUB_BELL: u16 = 30; // unconditional SetSubtypes(GOBLIN)
const ROUTINE_CRYPT_SPELL: u16 = 28; // resolving spell record AddSubtypes(ZOMBIE)

/// Serialises the trial-count test against concurrent tests in this binary.
static TRIAL_LOCK: RwLock<()> = RwLock::new(());

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const S_SPINE: [Static; 1] = st(10);
const S_FIELD: [Static; 1] = st(11);
const S_FORGE: [Static; 1] = st(12);
const S_FLESH: [Static; 1] = st(13);
const S_MOSS: [Static; 1] = st(14);
const S_ROOT: [Static; 1] = st(15);
const S_BEAST: [Static; 1] = st(16);
const S_GROVE_MARK: [Static; 1] = st(17);
const S_SELF_A: [Static; 1] = st(18);
const S_SELF_B: [Static; 1] = st(19);
const S_SHIMMER: [Static; 1] = st(20);
const S_CRYPT_BELL: [Static; 1] = st(21);
const S_CRYPT_CHARM: [Static; 1] = st(22);
const S_CRYPT_MOOR: [Static; 1] = st(23);
const S_SHIFT_BELL: [Static; 1] = st(24);
const S_WARREN_BELL: [Static; 1] = st(25);
const S_ROT_BELL: [Static; 1] = st(26);
const S_SCOUR_BELL: [Static; 1] = st(27);
const S_FIXED_BELL: [Static; 1] = [Static {
    routine: 29,
    parts: 2,
    zones: 0,
}];
const S_SET_SUB_BELL: [Static; 1] = st(30);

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

fn subtype_filter(id: u16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: id as i16,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_reads()
}

struct Prog {
    forest_filter: pf::Filter,
}

impl Prog {
    fn new() -> Self {
        Self {
            forest_filter: subtype_filter(SUB_FOREST),
        }
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        match card {
            CARD_MEADOW | CARD_GROVE | CARD_CRYPT_MOOR => Face {
                types: LAND,
                name,
                ..Face::default()
            },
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
            CARD_BOG_BEAST | CARD_BOG_GROVE => Face {
                types: LAND | CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            CARD_CRYPT_CHARM => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: LAND,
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

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        let mut s = [0; SUBTYPE_CELLS];
        if matches!(card, CARD_GROVE | CARD_BOG_GROVE) {
            s[0] = SUB_FOREST;
        }
        s
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            SUB_FOREST | SUB_SWAMP => LAND,
            SUB_ZOMBIE | SUB_GOBLIN => CREATURE,
            _ => 0,
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            CARD_SPINE => &S_SPINE,
            CARD_FIELD => &S_FIELD,
            CARD_FORGE_LOOM => &S_FORGE,
            CARD_FLESH_LOOM => &S_FLESH,
            CARD_MOSS_LOOM => &S_MOSS,
            CARD_ROOT_LOOM => &S_ROOT,
            CARD_BEAST_LOOM => &S_BEAST,
            CARD_GROVE_MARK => &S_GROVE_MARK,
            CARD_SELF_A => &S_SELF_A,
            CARD_SELF_B => &S_SELF_B,
            CARD_SHIMMER => &S_SHIMMER,
            CARD_CRYPT_BELL => &S_CRYPT_BELL,
            CARD_CRYPT_CHARM => &S_CRYPT_CHARM,
            CARD_CRYPT_MOOR => &S_CRYPT_MOOR,
            CARD_SHIFT_BELL => &S_SHIFT_BELL,
            CARD_WARREN_BELL => &S_WARREN_BELL,
            CARD_ROT_BELL => &S_ROT_BELL,
            CARD_SCOUR_BELL => &S_SCOUR_BELL,
            CARD_FIXED_BELL => &S_FIXED_BELL,
            CARD_SET_SUB_BELL => &S_SET_SUB_BELL,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == 29 {
            return Some(match i {
                0 => Part {
                    layer: layer::L2,
                    op: Op::Control,
                    arg: Part::EFFECT_CONTROLLER,
                    p: 0,
                    t: 0,
                    from_regs: false,
                    cda: false,
                    filter: of_type(LAND),
                },
                1 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), of_type(LAND)),
                _ => return None,
            });
        }
        if i != 0 {
            return None;
        }
        Some(match routine {
            10 => l4(Op::AddTypes, u64::from(ARTIFACT), of_type(CREATURE)),
            11 => l4(Op::AddTypes, u64::from(CREATURE), of_type(LAND)),
            12 => l4(Op::SetTypes, u64::from(ARTIFACT), of_type(CREATURE)),
            13 => l4(Op::SetTypes, u64::from(CREATURE), of_type(ARTIFACT)),
            14 => l4(Op::AddSubtypes, u64::from(SUB_SWAMP), Filter::default()),
            15 => l4(Op::AddSubtypes, u64::from(SUB_FOREST), of_type(LAND)),
            16 => l4(Op::SetTypes, u64::from(CREATURE), of_type(LAND)),
            17 => l4(Op::AddTypes, u64::from(ARTIFACT), Filter::default()),
            18 => l4(Op::AddTypes, u64::from(ARTIFACT), Filter::SELF),
            19 => l4(Op::AddTypes, u64::from(CREATURE), Filter::SELF),
            20 => l4(Op::AddTypes, u64::from(ENCHANTMENT), of_type(ARTIFACT)),
            21 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            22 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::ATTACHED),
            23 => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::SELF),
            24 => l4(Op::AddSubtypes, ALL_CREATURE_TYPES, Filter::default()),
            25 => l4(
                Op::SetCreatureSubtypes,
                u64::from(SUB_GOBLIN),
                Filter::default(),
            ),
            26 => l4(Op::RemoveSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            27 => l4(Op::RemoveTypes, u64::from(LAND), Filter::default()),
            30 => l4(Op::SetSubtypes, u64::from(SUB_GOBLIN), Filter::default()),
            ROUTINE_CRYPT_SPELL => l4(Op::AddSubtypes, u64::from(SUB_ZOMBIE), Filter::default()),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        (part == 0 && matches!(routine, 14 | 17)).then_some(&self.forest_filter)
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, p) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, prog: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, prog, w, v).expect("pull");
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

fn add_record(g: &mut St, d: &mut Dv, src: u32, scope: u32, routine: u16, ctl: u8) {
    let mut rec = CeRecord {
        src,
        scope,
        routine,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    let mut words = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut words));
    em::<NoJournal>(g, d, Event::new(K::CeAdd, 0), &words);
}

fn special(d: &Dv) -> u16 {
    u16::from_le_bytes([d.ce_orders[SPECIAL_AT], d.ce_orders[SPECIAL_AT + 1]])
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

fn rebuilt_same(g: &St, d: &Dv, prog: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, prog, w);
    same(d, &full)
}

/// CR 613.8a, 613.1d: an older "creatures are also artifacts" waits for a
/// newer "lands are also creatures"; nothing allocates, rebuild matches.
#[test]
fn older_creature_artifact_waits_for_newer_land_creature() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_SPINE, 0); // older
    create(&mut g, &mut d, 2, CARD_FIELD, 0); // newer
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED);
    assert_eq!(
        chars::types(&entry(&d, 0)),
        LAND | CREATURE | ARTIFACT,
        "613.8a: older Spine waits for newer Field"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 613.7: reverse timestamp order gives the same result.
#[test]
fn reverse_timestamp_order_gives_the_same_result() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_FIELD, 0); // older
    create(&mut g, &mut d, 2, CARD_SPINE, 0); // newer
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(chars::types(&entry(&d, 0)), LAND | CREATURE | ARTIFACT);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a with subtypes: an older "each Forest is also a Swamp" (program
/// filter reading subtype) waits for a newer "each land is also a Forest".
#[test]
fn older_subtype_filtered_effect_waits_for_newer_subtype_changer() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_MOSS_LOOM, 0); // older: Forests gain Swamp
    create(&mut g, &mut d, 2, CARD_ROOT_LOOM, 0); // newer: Lands gain Forest
    pull_all(&g, &mut d, &prog, &mut w);
    let e = entry(&d, 0);
    assert!(chars::has_subtype(&prog, &e, SUB_FOREST));
    assert!(
        chars::has_subtype(&prog, &e, SUB_SWAMP),
        "613.8a: Moss Loom waits for Root Loom"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 205.1a: a newer `SetTypes(CREATURE)` on lands strips the Forest
/// subtype, so an older Forest-filtered static depends on it and no longer
/// applies to the land.
#[test]
fn set_types_stripping_subtype_is_a_provider_of_subtype_filter() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_GROVE, 0); // Land - Forest
    create(&mut g, &mut d, 1, CARD_GROVE_MARK, 0); // older: Forests are also artifacts
    create(&mut g, &mut d, 2, CARD_BEAST_LOOM, 0); // newer: Lands become creatures (strips Forest)
    pull_all(&g, &mut d, &prog, &mut w);
    let e = entry(&d, 0);
    assert_eq!(
        chars::types(&e),
        CREATURE,
        "Forest was stripped, no artifact"
    );
    assert!(!chars::has_subtype(&prog, &e, SUB_FOREST));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8b: two layer-4 effects each filtered on the other's output type
/// form a dependency loop and fall back to timestamp order in both orders.
#[test]
fn a_type_loop_falls_back_to_timestamp_order() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();

    // Order 1: Forge Loom (older) then Flesh Loom (newer) -> both end up Creature.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_HOUND, 0);
    create(&mut g, &mut d, 1, CARD_RELIC, 0);
    create(&mut g, &mut d, 2, CARD_FORGE_LOOM, 0);
    create(&mut g, &mut d, 3, CARD_FLESH_LOOM, 0);
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(chars::types(&entry(&d, 0)), CREATURE);
    assert_eq!(chars::types(&entry(&d, 1)), CREATURE);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // Order 2: Flesh Loom (older) then Forge Loom (newer) -> both end up Artifact.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_HOUND, 0);
    create(&mut g2, &mut d2, 1, CARD_RELIC, 0);
    create(&mut g2, &mut d2, 2, CARD_FLESH_LOOM, 0);
    create(&mut g2, &mut d2, 3, CARD_FORGE_LOOM, 0);
    pull_all(&g2, &mut d2, &prog, &mut w);
    assert_eq!(chars::types(&entry(&d2, 0)), ARTIFACT);
    assert_eq!(chars::types(&entry(&d2, 1)), ARTIFACT);
    assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
}

/// An incremental refresh that dirties only a second permanent (a Land Creature)
/// still observes a dependency caused by another permanent (a Land) and matches
/// a full rebuild.
#[test]
fn incremental_refresh_matches_rebuild_across_cluster() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    let beast = create(&mut g, &mut d, 1, CARD_BOG_BEAST, 0);
    create(&mut g, &mut d, 2, CARD_SPINE, 0); // older: creatures are also artifacts
    create(&mut g, &mut d, 3, CARD_BEAST_LOOM, 0); // newer: lands become creatures
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(chars::types(&entry(&d, 1)), CREATURE | ARTIFACT);

    // Dirty only slot 1 with a +1/+1 counter.
    let counters = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(beast)
        .with_c(1 | 1 << 8);
    em::<NoJournal>(&mut g, &mut d, counters, &[]);
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(chars::types(&entry(&d, 1)), CREATURE | ARTIFACT);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// With no dependent pair (`TYPES_REACHED` clear), `walk_layers` takes the
/// plain loop and runs zero trials.
#[test]
fn a_game_without_a_dependent_pair_takes_the_plain_loop() {
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_SELF_A, 0);
    create(&mut g, &mut d, 2, CARD_SELF_B, 0);
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        0,
        "plain loop must run no trial when TYPES_REACHED is clear"
    );
    assert_eq!(special(&d) & SP_TYPES_REACHED, 0);
    assert_eq!(chars::types(&entry(&d, 1)), ENCHANTMENT | ARTIFACT);
    assert_eq!(chars::types(&entry(&d, 2)), ENCHANTMENT | CREATURE);

    // Contrast: adding a dependent pair sets TYPES_REACHED and runs trials.
    create(&mut g, &mut d, 3, CARD_SPINE, 0);
    create(&mut g, &mut d, 4, CARD_FIELD, 0);
    #[cfg(debug_assertions)]
    let before_dep = chars::trial_count();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED);
    #[cfg(debug_assertions)]
    assert!(
        chars::trial_count() > before_dep,
        "dependent pair must run trial"
    );
}

/// More than 32 members in a candidate provider's trial copy returns a counted
/// capacity stall (`DeriveError::Capacity(ViewId::Chars)`), never silent fallback.
#[test]
fn more_than_thirty_two_trial_copies_returns_capacity_error() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    // 33 lands (> 32 trial copies) plus Spine and Field.
    for i in 0..33u32 {
        create(&mut g, &mut d, i, CARD_MEADOW, 0);
    }
    create(&mut g, &mut d, 33, CARD_SPINE, 0);
    create(&mut g, &mut d, 34, CARD_FIELD, 0);
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}

/// CR 613.8c: waits are re-evaluated after each application. Field (oldest:
/// lands -> creature), Shimmer (middle: artifacts -> enchantment), Spine
/// (newest: creatures -> artifact). At step 1 neither Shimmer nor Field waits,
/// so Field applies first; after Field turns the land into a creature, Spine
/// now reaches it and Shimmer waits for Spine, so the land becomes an
/// enchantment too.
#[test]
fn waits_are_reevaluated_after_each_application() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_FIELD, 0); // oldest
    create(&mut g, &mut d, 2, CARD_SHIMMER, 0); // middle
    create(&mut g, &mut d, 3, CARD_SPINE, 0); // newest
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(
        chars::types(&entry(&d, 0)),
        LAND | CREATURE | ARTIFACT | ENCHANTMENT,
        "613.8c: after Field applies, Shimmer waits for Spine"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// More than 32 layer-4 entries in one dependency run returns a counted
/// capacity stall (`DeriveError::Capacity(ViewId::Chars)`).
#[test]
fn more_than_thirty_two_layer_four_entries_returns_capacity_error() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_SPINE, 0);
    for i in 0..32u32 {
        create(&mut g, &mut d, 2 + i, CARD_FIELD, 0);
    }
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
}

/// CR 613.8a, 205.3d, 205.3m: an older `AddSubtypes(ZOMBIE)` (unconditional,
/// attached aura, self-only, locked-scope resolving spell, or fixed-set
/// multi-part static) depends on a newer `AddTypes(CREATURE)` on lands.
#[test]
fn older_creature_subtype_waits_for_newer_add_creature_across_scopes() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);
    let mut check = |label: &str, setup: fn(&mut St, &mut Dv)| {
        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        setup(&mut g, &mut d);
        pull_all(&g, &mut d, &prog, &mut w);
        assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED, "{label}");
        assert!(
            chars::has_subtype(&prog, &entry(&d, 0), SUB_ZOMBIE),
            "{label}"
        );
        assert!(rebuilt_same(&g, &d, &prog, &mut w), "{label}");
    };
    check("unconditional", |g, d| {
        create(g, d, 0, CARD_MEADOW, 0);
        create(g, d, 1, CARD_CRYPT_BELL, 0);
        create(g, d, 2, CARD_FIELD, 0);
    });
    check("attached", |g, d| {
        let land = create(g, d, 0, CARD_MEADOW, 0);
        let charm = create(g, d, 1, CARD_CRYPT_CHARM, 0);
        attach_to(g, d, charm, land);
        create(g, d, 2, CARD_FIELD, 0);
    });
    check("self_only", |g, d| {
        create(g, d, 0, CARD_CRYPT_MOOR, 0);
        create(g, d, 1, CARD_FIELD, 0);
    });
    check("locked_scope", |g, d| {
        let land = create(g, d, 0, CARD_MEADOW, 0);
        add_record(g, d, land, land, ROUTINE_CRYPT_SPELL, 0);
        create(g, d, 1, CARD_FIELD, 0);
    });
    check("fixed_set_from_layer2", |g, d| {
        create(g, d, 0, CARD_MEADOW, 0);
        create(g, d, 1, CARD_FIXED_BELL, 0);
        create(g, d, 2, CARD_FIELD, 0);
    });
}

/// CR 613.8a, 205.3d, 205.3m: older `AddSubtypes(ALL_CREATURE_TYPES)`,
/// `SetCreatureSubtypes(GOBLIN)`, and `SetSubtypes(GOBLIN)` wait for `AddTypes(CREATURE)`.
#[test]
fn older_all_creature_types_and_set_creature_subtypes_wait_for_add_creature() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut w = Box::new(Scratch::ZERO);

    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    create(&mut g, &mut d, 0, CARD_MEADOW, 0);
    create(&mut g, &mut d, 1, CARD_SHIFT_BELL, 0);
    create(&mut g, &mut d, 2, CARD_FIELD, 0);
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED);
    let e = entry(&d, 0);
    assert_ne!(e.flags & ch_flag::ALL_CREATURE_TYPES, 0);
    assert!(chars::has_subtype(&prog, &e, SUB_ZOMBIE));
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    for card in [CARD_WARREN_BELL, CARD_SET_SUB_BELL] {
        let (mut g2, mut d2) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        create(&mut g2, &mut d2, 0, CARD_MEADOW, 0);
        create(&mut g2, &mut d2, 1, card, 0);
        create(&mut g2, &mut d2, 2, CARD_FIELD, 0);
        pull_all(&g2, &mut d2, &prog, &mut w);
        assert_eq!(special(&d2) & SP_TYPES_REACHED, SP_TYPES_REACHED);
        assert!(chars::has_subtype(&prog, &entry(&d2, 0), SUB_GOBLIN));
        assert!(rebuilt_same(&g2, &d2, &prog, &mut w));
    }
}

/// CR 613.8a negative case: removing an unrelated card type (`RemoveTypes(LAND)`
/// stripping Forest from a Land Creature - Forest) does not change the subtype
/// delta of `AddSubtypes(ZOMBIE)`, so `AddSubtypes(ZOMBIE)` does not falsely
/// depend on `RemoveTypes(LAND)` and stays before a middle `RemoveSubtypes(ZOMBIE)`.
#[test]
fn unrelated_type_removal_creates_no_false_subtype_dependency() {
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_BOG_GROVE, 0); // Land Creature - Forest
    create(&mut g, &mut d, 1, CARD_CRYPT_BELL, 0); // oldest: AddSubtypes(ZOMBIE)
    create(&mut g, &mut d, 2, CARD_ROT_BELL, 0); // middle: RemoveSubtypes(ZOMBIE)
    create(&mut g, &mut d, 3, CARD_SCOUR_BELL, 0); // newest: RemoveTypes(LAND)
    pull_all(&g, &mut d, &prog, &mut w);
    let e = entry(&d, 0);
    assert_eq!(chars::types(&e), CREATURE);
    assert!(!chars::has_subtype(&prog, &e, SUB_FOREST));
    assert!(
        !chars::has_subtype(&prog, &e, SUB_ZOMBIE),
        "no bogus dependency on RemoveTypes(LAND): Crypt Bell stays before Rot Bell"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}
