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

/// The rows whose owner canonical order leaves out are the two that say something of a seat (CR 611.2a). A
/// choice made once a game has its owner's own history, so it is none of them.
#[test]
fn blob_seat_rule_link_ids_match_core_marks() {
    use gx_core::marks::link::{GAME_RULE, UNTAP_SKIP};
    for id in 0..=u16::MAX {
        assert_eq!(
            gx_blob::canon::is_seat_rule_link(id),
            id == GAME_RULE || id == UNTAP_SKIP,
            "link id {id:#06X}"
        );
    }
}
