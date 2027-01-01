//! `gx-blob::canon` mirrors `gx-core`'s 12+4 bit link-tag codec and its
//! tag-valued link-id predicate (`gx-blob` sits below `gx-core` in the crate
//! graph). This test pins both equal across all link ids and sample `ObjRef`s
//! (CR 607.2a, 400.7).

gx_alloc::install!();

use gx_state::store::ObjRef;

#[test]
fn blob_link_tag_codec_matches_core() {
    assert_eq!(
        gx_blob::canon::link_tag(0),
        gx_core::marks::link::tag(0),
        "zero ObjRef encodes to zero"
    );
    let slots = [0u16, 1, 7, 42, 639, 1279, 4095, 4096, u16::MAX];
    let incs = [0u16, 1, 2, 15, 16, 17, 31, 0x00F0, u16::MAX];
    for slot in slots {
        for incarnation in incs {
            let obj = ObjRef { slot, incarnation }.to_u32();
            assert_eq!(
                gx_blob::canon::link_tag(obj),
                gx_core::marks::link::tag(obj),
                "slot={slot} inc={incarnation}"
            );
        }
    }
}

#[test]
fn blob_tag_valued_link_ids_match_core_marks() {
    for id in 0..=u16::MAX {
        assert_eq!(
            gx_blob::canon::is_tag_valued_link(id),
            gx_core::marks::link::is_tag_valued(id),
            "link id {id:#06X}"
        );
    }
}

#[test]
fn blob_ts_valued_link_ids_match_core_marks() {
    for id in 0..=u16::MAX {
        assert_eq!(
            gx_blob::canon::is_ts_valued_link(id),
            gx_core::marks::link::is_ts_valued(id),
            "link id {id:#06X}"
        );
    }
}

/// The rows whose owner canonical order leaves out are those that say something of a seat (CR 611.2a). A
/// choice made once a game has its owner's own history, so it is none of them.
#[test]
fn blob_seat_rule_link_ids_match_core_marks() {
    use gx_core::marks::link::UNTAP_SKIP;
    for id in 0..=u16::MAX {
        assert_eq!(
            gx_blob::canon::is_seat_rule_link(id),
            id == UNTAP_SKIP,
            "link id {id:#06X}"
        );
    }
}

/// `gx-blob::canon::frames` mirrors the frame kind bytes and frame-layout
/// constants of `gx-core::control` (`gx-blob` sits below `gx-core` in the crate
/// graph). Pin every one of the 16 `FrameKind`s and the activation/miracle
/// constants equal so a change in `gx-core` breaks this test immediately.
#[test]
fn blob_frame_kinds_match_core_control() {
    use gx_blob::canon::frames as b;
    use gx_core::control::FrameKind as F;
    use gx_state::event::emit as e;

    let expected: [(F, u8); 16] = [
        (F::Game, e::GAME_KIND),
        (F::Turn, e::TURN_KIND),
        (F::Step, e::STEP_KIND),
        (F::Priority, e::PRIORITY_KIND),
        (F::Cast, e::CAST_KIND),
        (F::Activate, e::ACTIVATE_KIND),
        (F::Resolve, e::RESOLVE_KIND),
        (F::Choose, e::CHOOSE_KIND),
        (F::TriggerOrder, b::TRIGGER_ORDER_KIND),
        (F::Sba, b::SBA_KIND),
        (F::Replace, e::REPLACE_KIND),
        (F::DeclareAttackers, b::ATTACKERS_KIND),
        (F::DeclareBlockers, b::BLOCKERS_KIND),
        (F::CombatDamage, b::DAMAGE_KIND),
        (F::Subgame, b::SUBGAME_KIND),
        (F::Melee, b::MELEE_KIND),
    ];
    assert_eq!(expected.len(), F::ALL.len());
    for (kind, got) in expected {
        assert_eq!(kind as u8, got, "{kind:?}");
    }
    assert_eq!(
        b::ACTIVATE_NO_STACK,
        gx_core::control::activate::flag::NO_STACK
    );
    assert_eq!(
        b::MIRACLE_CARD_OFFSET,
        gx_state::store::d04_control_stack::FrameChoose::SIZE + 4
    );
    assert_eq!(
        gx_blob::canon::SNEAK_ALT_COST,
        u64::from(gx_prog::casting::alt::SNEAK)
    );
}
