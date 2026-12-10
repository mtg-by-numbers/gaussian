//! Layer 4 in dependency order (CR 613.8a, 613.8b, 613.8c, 613.1d, 613.7):
//! a layer-4 effect whose scope reads types or subtypes waits for every
//! layer-4 effect that would change its membership, whatever the timestamps.
//! A loop of waits falls back to timestamp order; a game with no dependent
//! pair keeps the plain loop and runs no trial; more than 32 layer-4 entries
//! is a counted capacity stall, more than 32 trial copies run in windows (#1994).

gx_alloc::install!();

#[path = "layer4_dependency/prog.rs"]
mod prog;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_prog::filter::OBJECT_SUBTYPE_CELLS as CELLS;
use gx_state::event::{Event, EventKind as K, SEAT_NONE};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{self, DeriveError, ViewId};
use prog::*;

/// CR 613.8a, 613.1d: an older "creatures are also artifacts" waits for a
/// newer "lands are also creatures"; nothing allocates, rebuild matches.
#[test]
fn older_creature_artifact_waits_for_newer_land_creature() {
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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

/// #1994 (CR 613.8a): a candidate provider over more than 32 members is tried
/// window by window, never stalled and never a silent fallback: with 70 lands
/// the older Spine still waits for the newer Field on every land.
#[test]
fn more_than_thirty_two_trial_copies_are_tried_in_windows() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    // 70 lands (> 32 trial copies, past two window edges) plus Spine and Field.
    for i in 0..70u32 {
        create(&mut g, &mut d, i, CARD_MEADOW, 0);
    }
    create(&mut g, &mut d, 70, CARD_SPINE, 0);
    create(&mut g, &mut d, 71, CARD_FIELD, 0);
    let armed = gx_alloc::check::arm();
    let r = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r.err(), None);
    for si in [0, 31, 32, 63, 64, 69] {
        let t = chars::types(&entry(&d, si));
        assert_eq!(t, LAND | CREATURE | ARTIFACT, "613.8a: land {si}");
    }
    pull_all(&g, &mut d, &prog, &mut w);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8c: waits are re-evaluated after each application. Field (oldest:
/// lands -> creature), Shimmer (middle: artifacts -> enchantment), Spine
/// (newest: creatures -> artifact). At step 1 neither Shimmer nor Field waits,
/// so Field applies first; after Field turns the land into a creature, Spine
/// now reaches it and Shimmer waits for Spine, so the land becomes an
/// enchantment too.
#[test]
fn waits_are_reevaluated_after_each_application() {
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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
    gx_alloc::alone!();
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

/// CR 613.8a, 613.7: a multi-part layer-4 effect (`AddTypes(ARTIFACT)` +
/// `SetSubtypes(CLUE)`) is one atomic dependency node: an older dependent
/// effect (`of_type(ARTIFACT) -> SetSubtypes(TREASURE)`) waits for BOTH parts,
/// so `TREASURE` replaces `CLUE` rather than `CLUE` overwriting `TREASURE`.
#[test]
fn multipart_layer4_effect_applies_atomically_before_dependent_effect() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0); // Land
    create(&mut g, &mut d, 1, CARD_TREASURE_LOOM, 0); // older: artifacts -> SetSubtypes(TREASURE)
    create(&mut g, &mut d, 2, CARD_CLUE_FORGE, 0); // newer 2-part: lands -> AddTypes(ARTIFACT) + SetSubtypes(CLUE)
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED);
    let e = entry(&d, 0);
    assert_eq!(chars::types(&e), LAND | ARTIFACT);
    assert!(
        chars::has_subtype(&prog, &e, SUB_TREASURE),
        "613.8a: older Treasure Loom runs after both parts of Clue Forge"
    );
    assert!(
        !chars::has_subtype(&prog, &e, SUB_CLUE),
        "613.8a: Clue Forge part 1 must not run after Treasure Loom and overwrite Treasure"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a: a multi-part layer-4 effect (`AddTypes(CREATURE)` +
/// `AddSubtypes(ELF)`) is trial-applied as one whole effect, so an older
/// "Elf creatures are also artifacts" static sees both changes together and
/// waits for it.
#[test]
fn joint_layer4_multipart_dependency_applies_provider_first() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_MEADOW, 0); // Land
    create(&mut g, &mut d, 1, CARD_ELF_FORGE, 0); // older: Elf creatures gain ARTIFACT
    create(&mut g, &mut d, 2, CARD_ELF_AWAKEN, 0); // newer 2-part: lands gain CREATURE + ELF
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(special(&d) & SP_TYPES_REACHED, SP_TYPES_REACHED);
    let e = entry(&d, 0);
    assert!(chars::has_subtype(&prog, &e, SUB_ELF));
    assert_eq!(
        chars::types(&e),
        LAND | CREATURE | ARTIFACT,
        "613.8a: joint trial sees CREATURE + ELF satisfies Elf creature filter"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 205.3d: a 4-subtype Land Creature with older `RemoveTypes(LAND)`
/// and newer `AddSubtypes(ZOMBIE)` must not stall with `DeriveError::Capacity`
/// during speculative dependency probing: `RemoveTypes(LAND)` strips the 4 land
/// subtypes first, then `AddSubtypes(ZOMBIE)` adds Zombie into an empty set.
#[test]
fn four_subtype_land_creature_remove_land_and_add_zombie_does_not_stall() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_QUAD_MOOR, 0); // Land Creature with 4 land subtypes
    create(&mut g, &mut d, 1, CARD_SCOUR_BELL, 0); // older: RemoveTypes(LAND)
    create(&mut g, &mut d, 2, CARD_CRYPT_BELL, 0); // newer: AddSubtypes(ZOMBIE)
    let armed = gx_alloc::check::arm();
    let res = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert!(
        res.is_ok(),
        "speculative probing must not stall on 4-subtype permanent: {res:?}"
    );
    let e = entry(&d, 0);
    assert_eq!(chars::types(&e), CREATURE);
    let mut subs = chars::subtypes(&prog, &e);
    subs.sort_unstable();
    assert_eq!(subs, [0, 0, 0, 0, 0, 0, 0, SUB_ZOMBIE]);
    pull_all(&g, &mut d, &prog, &mut w);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 205.3d: a 4-subtype Land Creature with older `AddSubtypes(ZOMBIE)`
/// and newer `SetTypes(ARTIFACT)` must not stall with `DeriveError::Capacity`
/// during speculative dependency probing: `AddSubtypes(ZOMBIE)` depends on
/// `SetTypes(ARTIFACT)` (`output_differs`), so `SetTypes(ARTIFACT)` runs first
/// (stripping the 4 land subtypes) and `AddSubtypes(ZOMBIE)` is then a no-op.
#[test]
fn four_subtype_land_creature_older_add_zombie_newer_set_artifact_does_not_stall() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_QUAD_MOOR, 0); // Land Creature with 4 land subtypes
    create(&mut g, &mut d, 1, CARD_CRYPT_BELL, 0); // older: AddSubtypes(ZOMBIE)
    create(&mut g, &mut d, 2, CARD_FORGE_LOOM, 0); // newer: creatures become artifacts
    let armed = gx_alloc::check::arm();
    let res = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert!(
        res.is_ok(),
        "speculative probing must not stall on 4-subtype permanent: {res:?}"
    );
    let e = entry(&d, 0);
    assert_eq!(chars::types(&e), ARTIFACT);
    assert_eq!(chars::subtypes(&prog, &e), [0; CELLS]);
    pull_all(&g, &mut d, &prog, &mut w);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a: when a subtype-filtered `RemoveTypes(LAND)` (older) pairs with
/// `AddSubtypes(ZOMBIE)` (newer) on a 4-subtype Land Creature, speculative
/// probing of `(y = AddSubtypes(ZOMBIE), x = RemoveTypes(LAND) on Swamps)`
/// runs `trial::applies_group` on the pre-removal 4-subtype entry and must not
/// stall; a genuine fifth subtype at apply time fits the eight cells (#1994).
#[test]
fn four_subtype_swamp_filtered_remove_land_and_add_zombie_does_not_stall() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_QUAD_MOOR, 0); // Land Creature with 4 land subtypes (incl. Swamp)
    create(&mut g, &mut d, 1, CARD_SWAMP_SCOUR, 0); // older: Swamps lose LAND
    create(&mut g, &mut d, 2, CARD_CRYPT_BELL, 0); // newer: AddSubtypes(ZOMBIE)
    let armed = gx_alloc::check::arm();
    let res = derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert!(
        res.is_ok(),
        "speculative AddSubtypes probe must not stall on 4-subtype permanent: {res:?}"
    );
    let e = entry(&d, 0);
    assert_eq!(chars::types(&e), CREATURE);
    let mut subs = chars::subtypes(&prog, &e);
    subs.sort_unstable();
    assert_eq!(subs, [0, 0, 0, 0, 0, 0, 0, SUB_ZOMBIE]);
    pull_all(&g, &mut d, &prog, &mut w);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));

    // A genuine fifth subtype at apply time fits the eight cells (#1994).
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_QUAD_MOOR, 0);
    create(&mut g2, &mut d2, 1, CARD_CRYPT_BELL, 0);
    let r2 = derive::pull(&*g2, &mut *d2, &prog, &mut *w, ViewId::Chars);
    assert_eq!(r2.err(), None);
    let subs = chars::subtypes(&prog, &entry(&d2, 0));
    assert_eq!(subs.iter().filter(|&&s| s != 0).count(), 5);
    assert!(subs.contains(&SUB_ZOMBIE));
}

/// CR 613.8a: a 4-subtype speculative overflow on slot 0 during `trial::applies`
/// of `AddSubtypes(ZOMBIE)` must not hide the dependency `AddSubtypes(ZOMBIE)`
/// establishes on another slot (slot 1, a 0-subtype Creature).
#[test]
fn four_subtype_speculative_overflow_on_one_slot_does_not_hide_dependency_on_other_slot() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_QUAD_MOOR, 0); // Land Creature, 4 land subtypes
    create(&mut g, &mut d, 1, CARD_HOUND, 0); // Creature, 0 subtypes
    create(&mut g, &mut d, 2, CARD_ZOMBIE_MARK, 0); // oldest: Zombies gain ENCHANTMENT
    create(&mut g, &mut d, 3, CARD_CREATURE_CRYPT, 0); // middle: Creatures gain ZOMBIE
    create(&mut g, &mut d, 4, CARD_LAND_FORGE, 0); // newest: Lands become ARTIFACT
    let armed = gx_alloc::check::arm();
    pull_all(&g, &mut d, &prog, &mut w);
    assert_eq!(armed.disarm(), 0);
    // Order: Land Forge (slot 0 -> ARTIFACT []) -> Creature Crypt (slot 1 -> ZOMBIE) -> Zombie Mark (slot 1 -> ENCHANTMENT).
    assert_eq!(chars::types(&entry(&d, 0)), ARTIFACT);
    assert_eq!(chars::subtypes(&prog, &entry(&d, 0)), [0; CELLS]);
    let hound = entry(&d, 1);
    assert!(chars::has_subtype(&prog, &hound, SUB_ZOMBIE));
    assert_eq!(chars::types(&hound), CREATURE | ENCHANTMENT);
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}

/// CR 613.8a, 205.1a, 205.3d: a later part of a multi-part layer-4 effect
/// works on the types and subtypes its earlier parts produced. The older
/// two-part effect first sets every permanent to a land (dropping the creature
/// subtype), then clears subtypes; the newer "everything becomes an artifact"
/// changes nothing that second part does, so there is no dependency and the
/// timestamp order holds: the permanent ends as an artifact.
#[test]
fn later_part_of_a_multipart_effect_sees_the_types_its_earlier_part_set() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let prog = Prog::new();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create(&mut g, &mut d, 0, CARD_GOBLIN_HOUND, 0); // creature, Goblin
    create(&mut g, &mut d, 1, CARD_WIPE_FORGE, 0); // older 2-part
    create(&mut g, &mut d, 2, CARD_ARTIFACT_FIAT, 0); // newer
    pull_all(&g, &mut d, &prog, &mut w);
    let e = entry(&d, 0);
    assert_eq!(
        chars::types(&e),
        ARTIFACT,
        "613.8a: no false dependency, the newer effect applies last"
    );
    assert!(rebuilt_same(&g, &d, &prog, &mut w));
}
