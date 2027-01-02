//! The engine-mark registry: the id ranges, no overlap, and the source scan
//! that keeps an engine link id or inherent routine id in one home (D-ARCH1,
//! the placement rule's row 3). Design:
//! docs/hld/01-store-identity-zones.md#facts-word and
//! docs/hld/05-cast-resolve.md#linked-ability-record.

gx_alloc::install!();

use std::path::{Path, PathBuf};

use gx_core::marks::{link, routine, used_rows};

/// Literals a source scan may find outside the registry, each with a reason
/// that says why it is not an id. A line the tree no longer has is stale.
const ALLOWED: &[(&str, &str, &str)] = &[
    (
        "gx-view/src/seat_view.rs",
        "0x7F5B",
        "mirror of link::FORETOLD (gx-view has no gx-core edge), pinned by public_links_are_the_registry_ids",
    ),
    (
        "gx-view/src/seat_view.rs",
        "0x7F5A",
        "mirror of link::PLOTTED (gx-view has no gx-core edge), pinned by public_links_are_the_registry_ids",
    ),
    (
        "gx-view/src/seat_view.rs",
        "0x7F6E",
        "mirror of link::WARPED (gx-view has no gx-core edge), pinned by public_links_are_the_registry_ids",
    ),
    (
        "gx-view/src/seat_view.rs",
        "0x7F58",
        "mirror of link::PLAY_PERMIT (gx-view has no gx-core edge), pinned by public_links_are_the_registry_ids",
    ),
    (
        "gx-view/src/seat_view.rs",
        "0x7F69",
        "mirror of link::HELD (gx-view has no gx-core edge), pinned by public_links_are_the_registry_ids",
    ),
    (
        "gx-blob/src/redact.rs",
        "0x7F5B",
        "mirror of link::FORETOLD (gx-blob cannot import gx-core), equal to gx-view's list by the_blob_and_the_view_keep_the_same_public_links",
    ),
    (
        "gx-blob/src/redact.rs",
        "0x7F5A",
        "mirror of link::PLOTTED (gx-blob cannot import gx-core), equal to gx-view's list by the_blob_and_the_view_keep_the_same_public_links",
    ),
    (
        "gx-blob/src/redact.rs",
        "0x7F6E",
        "mirror of link::WARPED (gx-blob cannot import gx-core), equal to gx-view's list by the_blob_and_the_view_keep_the_same_public_links",
    ),
    (
        "gx-blob/src/redact.rs",
        "0x7F58",
        "mirror of link::PLAY_PERMIT (gx-blob cannot import gx-core), equal to gx-view's list by the_blob_and_the_view_keep_the_same_public_links",
    ),
    (
        "gx-blob/src/redact.rs",
        "0x7F69",
        "mirror of link::HELD (gx-blob cannot import gx-core), equal to gx-view's list by the_blob_and_the_view_keep_the_same_public_links",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7EA0",
        "a mirror of `marks::link::DAMAGE_SUM`, held equal by a constant check in gx-core's `act::tally::sums`",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7EA3",
        "a mirror of `marks::link::DAMAGE_SUM` + 3, held equal by a constant check in gx-core's `act::tally::sums`",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F58",
        "mirror of link::PLAY_PERMIT (gx-state is below gx-core), pinned by the_permission_link_of_a_gone_source_is_the_registrys",
    ),
    (
        "gx-prog/src/spell/cond_row.rs",
        "0x7E07",
        "mirror of link::ATTACKS_TURN (gx-compile has no gx-core edge), pinned by the test below",
    ),
    (
        "gx-prog/src/spell/cond_row.rs",
        "0x7E91",
        "mirror of link::TARGETED_TURN (gx-compile has no gx-core edge), pinned by the test below",
    ),
    (
        "gx-prog/src/spell/cond_row.rs",
        "0x7E93",
        "mirror of link::DONE_THIS_TURN (gx-compile has no gx-core edge), pinned by the test below",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7FC4",
        "mirror of link::CREATED_WITH (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F70",
        "mirror of link::PREPARED_COPY (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F7F",
        "mirror of link::TAP_PAID (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7FC1",
        "link::SECRET_CHOICE is this constant itself (gx-view, gx-blob and gx-search read it below gx-core)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F82",
        "mirror of link::PAID_OBJECT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F5B",
        "mirror of link::FORETOLD (gx-state cannot import gx-core), pinned by the_link_of_a_foretold_card_is_the_registrys",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F88",
        "mirror of link::LATER_OBJECT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F8F",
        "mirror of link::LATER_OBJECT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E40",
        "mirror of link::ONCE_TAKEN (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E7F",
        "mirror of link::ONCE_TAKEN_LAST, pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E30",
        "mirror of link::RESOLVED (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E37",
        "mirror of the last id of link::RESOLVED's eight, pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F73",
        "mirror of link::ACT_ONCE_GRANT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E0E",
        "mirror of link::TRIG_ONCE_GRANT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E0F",
        "mirror of link::ACT_ONCE_TURN_GRANT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E28",
        "mirror of link::ACT_COUNT_GRANT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E2F",
        "mirror of the last id of link::ACT_COUNT_GRANT's eight, pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7EB0",
        "mirror of link::ACT_TALLY_GRANT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7EC0",
        "mirror of link::ACT_TALLY_OF, the id after its sixteen, pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E0B",
        "mirror of link::DAMAGE_PAIR (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F77",
        "mirror of link::CONVOKED (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-core/src/control/activate/costs/loyalty.rs",
        "0x7FFF",
        "mask of the routine field in a once-each-turn key, not an id",
    ),
    (
        "gx-core/src/control/activate/costs/loyalty.rs",
        "0x7FFE",
        "the once-each-turn key's value for the reserved 0x7FFF routine, not an id",
    ),
    (
        "gx-compile/src/routine/validate.rs",
        "0x7fff",
        "mask of TAKE_TOP's packed card count (as gx-core exec/sets.rs reads it), not a link id",
    ),
    (
        "gx-core/src/exec/sets.rs",
        "0x7fff",
        "mask of a packed count, not a link id",
    ),
    (
        "gx-server/src/posed.rs",
        "0x7fff",
        "mask of a posed operand, not a link id",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F82",
        "a mirror of `marks::link::PAID_OBJECT`, held equal by a test below",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F83",
        "a mirror of `marks::link::GONE_CARD`, held equal by a test below",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F84",
        "a mirror of `marks::link::GONE_LOOKS`, held equal by a test below",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7F85",
        "mirror of marks::link::PILE_FIRST: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F46",
        "a mirror of `marks::link::CHOSEN_TYPE`, held equal by a constant check in gx-core's `chosen`",
    ),
    (
        "gx-state/src/event/emit/link.rs",
        "0x7F00",
        "the lowest engine-mark id: a range boundary, not an id",
    ),
    (
        "gx-compile/src/mech/myriad.rs",
        "0x7F44",
        "mirror of marks::routine::MYRIAD_EXILE: gx-compile is below gx-core \
         (gx-scenario tests/until_return_id.rs holds them equal)",
    ),
    (
        "gx-compile/src/mech/encore.rs",
        "0x7F4A",
        "mirror of marks::routine::ENCORE_SAC: gx-compile is below gx-core \
         (gx-scenario tests/until_return_id.rs holds them equal)",
    ),
    (
        "gx-compile/src/routine/until.rs",
        "0x7F3C",
        "mirror of marks::routine::UNTIL_RETURN: gx-compile is below gx-core \
         (gx-scenario tests/until_return_id.rs holds them equal)",
    ),
    (
        "gx-compile/src/routine/until.rs",
        "0x7F3F",
        "mirror of marks::routine::UNTIL_RETURN_HAND: gx-compile is below gx-core \
         (gx-scenario tests/until_return_id.rs holds them equal)",
    ),
    (
        "gx-compile/src/routine/until.rs",
        "0x7F51",
        "mirror of marks::routine::UNTIL_PHASE_IN_TAPPED: gx-compile is below gx-core \
         (gx-scenario tests/until_return_id.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E0D",
        "mirror of marks::link::ENLISTED_BY: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E80",
        "mirror of marks::link::BLOCKED_PAIR.0: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E8F",
        "mirror of marks::link::BLOCKED_PAIR.1: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E98",
        "mirror of marks::link::CREWED: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E99",
        "mirror of marks::link::SADDLED: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-prog/src/spell.rs",
        "0x7FBD",
        "the link id of the card a gained ability is of, which marks::link::LINK_ORIGIN reads \
         (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7FCA",
        "the row of the object a source chose and keeps, which marks::link::CHOSEN_OBJECT reads",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7FCA",
        "mirror of link::CHOSEN_OBJECT (gx-blob cannot import gx-core), pinned by blob_link_tag",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7FC8",
        "the views read what a permanent chose under a copy effect (GIVEN_CHOICE)",
    ),
    (
        "gx-prog/src/spell.rs",
        "0x7F4E",
        "the views read whose copy an ability is of (MADE_UNLINKED)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7FBD",
        "mirror of marks::link::LINK_ORIGIN: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7E9A",
        "mirror of marks::link::RESOLVED_ORIGIN: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FA8",
        "the link id of a pair, which marks::link::PAIRED reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FC4",
        "the link id of what created a token, which marks::link::CREATED_WITH reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FC3",
        "the link id of the damage a permanent has dealt, which marks::link::HAS_DEALT reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FC0",
        "the link id of the last turns' attackers, which marks::link::LAST_ATTACKS reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-blob/src/canon/rewrite.rs",
        "0x7FA8",
        "mirror of marks::link::PAIRED: gx-blob is below gx-core \
         (gx-scenario tests/blob_link_tag.rs holds them equal)",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FB2",
        "the table of counters a spell is given to enter with, which marks::link::ENTERS_WITH_PLUS reads",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FB3",
        "the table of counters a spell is given to enter with, which marks::link::ENTERS_WITH_LOYALTY reads",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FB4",
        "the table of counters a spell is given to enter with, which marks::link::ENTERS_WITH_CHARGE reads",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FBB",
        "the table of counters a spell is given to enter with, which marks::link::ENTERS_WITH_FINALITY reads",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FC7",
        "the table of counters a spell is given to enter with, which marks::link::ENTERS_WITH_UNDER reads",
    ),
    (
        "gx-prog/src/enter.rs",
        "0x7FBC",
        "the mark of a spell that enters tapped, which marks::link::ENTERS_TAPPED reads",
    ),
    (
        "gx-prog/src/spell/tally.rs",
        "0x7E92",
        "the layout of the mark, which marks::link::OWN_ENTRY reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/spell/tally.rs",
        "0x7E96",
        "the layout of the mark, which marks::link::COUNTERS_PUT reads (gx-view has no gx-core edge)",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F46",
        "the table of kept choices, which marks::link::CHOSEN_TYPE reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F47",
        "the table of kept choices, which marks::link::CHOSEN_COLOUR reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F48",
        "the table of kept choices, which marks::link::CHOSEN_WORD reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F49",
        "the table of kept choices, which marks::link::CHOSEN_SIZE reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F90",
        "the table of kept choices, which marks::link::CHOSEN_PLAYER reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7FB5",
        "the table of kept choices, which marks::link::CHOSEN_NAME reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7F93",
        "the table of kept choices, which marks::link::CHOSEN_NUMBER reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7FBE",
        "the table of kept choices, which marks::link::CHOSEN_CARD_TYPE reads",
    ),
    (
        "gx-prog/src/chosen.rs",
        "0x7FBF",
        "the table of kept choices, which marks::link::CHOSEN_PARITY reads",
    ),
    (
        "gx-view/src/ce/riot.rs",
        "0x7F5C",
        "mirror of marks::link::RIOT: gx-view is below gx-core",
    ),
    (
        "gx-view/src/ce/riot.rs",
        "0x7F5D",
        "mirror of marks::link::ALT_HASTE: gx-view is below gx-core",
    ),
    (
        "gx-view/src/ce/riot.rs",
        "0x7FB7",
        "mirror of marks::link::ENTERED_KEYWORD: gx-view is below gx-core",
    ),
];

fn in_range(id: u16, range: (u16, u16)) -> bool {
    id >= range.0 && id <= range.1
}

fn overlaps(a: (u16, u16), b: (u16, u16)) -> bool {
    a.0 <= b.1 && b.0 <= a.1
}

/// Every link id lies in its namespace's range, and no two ranges or ids
/// overlap (D-ARCH1: an id is picked from the registry, never by grep).
#[test]
fn link_ids_sit_in_their_ranges_and_never_overlap() {
    assert!(!overlaps(link::CARD, link::PER_TURN));
    assert!(!overlaps(link::CARD, link::ENGINE));
    assert!(!overlaps(link::PER_TURN, link::ENGINE));
    assert!(!overlaps(link::GAME, link::CARD));
    assert!(!overlaps(link::GAME, link::PER_TURN));
    assert!(!overlaps(link::GAME, link::ENGINE));
    assert!(
        link::ACT_LIMIT_BIT > link::ENGINE.1,
        "the once-each-turn bit sits above every engine id"
    );

    let mut ids: Vec<u16> = link::ALL.iter().map(|&(id, _)| id).collect();
    let mut names: Vec<&str> = link::ALL.iter().map(|&(_, name)| name).collect();
    let n = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), n, "two link ids are the same number");
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n, "two link ids share a name");

    for &(id, name) in link::ALL {
        assert!(
            in_range(id, link::ENGINE)
                || in_range(id, link::PER_TURN)
                || in_range(id, link::GAME)
                || id == link::LOYALTY,
            "link id {name} ({id:#06X}) is in no link range"
        );
        assert!(
            id == link::LOYALTY || id & link::ACT_LIMIT_BIT == 0,
            "link id {name} ({id:#06X}) has the once-each-turn bit"
        );
    }

    for id in 0..=u16::MAX {
        assert_eq!(
            link::is_per_turn(id),
            in_range(id, link::PER_TURN),
            "is_per_turn({id:#06X})"
        );
    }
}

/// Every registered link id is classified as tag-valued or not, so
/// `gx-blob::canon` never misses an object tag held in `LinkedAbilityRecord.value`
/// and never rewrites a non-tag value (CR 607.2a, 400.7).
#[test]
fn every_link_id_is_classified_tag_valued_or_not() {
    for &(lo, hi) in link::TAG_VALUED {
        assert!(lo <= hi, "empty TAG_VALUED range {lo:#06X}..={hi:#06X}");
        assert!(
            lo & link::ACT_LIMIT_BIT == 0 && hi & link::ACT_LIMIT_BIT == 0,
            "TAG_VALUED range {lo:#06X}..={hi:#06X} overlaps ACT_LIMIT_BIT"
        );
    }
    let mut non_tag = link::NON_TAG_VALUED.to_vec();
    non_tag.sort_unstable();
    non_tag.dedup();
    assert_eq!(
        non_tag.len(),
        link::NON_TAG_VALUED.len(),
        "duplicate id in link::NON_TAG_VALUED"
    );
    for &id in link::NON_TAG_VALUED {
        assert!(
            link::ALL.iter().any(|&(all_id, _)| all_id == id),
            "NON_TAG_VALUED id {id:#06X} is not in link::ALL"
        );
        assert!(
            !link::is_tag_valued(id),
            "link id {id:#06X} is in both TAG_VALUED and NON_TAG_VALUED"
        );
    }
    for &(id, name) in link::ALL {
        let tag = link::is_tag_valued(id);
        let non = link::NON_TAG_VALUED.contains(&id);
        assert!(
            tag ^ non,
            "link id {name} ({id:#06X}) must be in exactly one of TAG_VALUED or NON_TAG_VALUED"
        );
    }
    for id in link::CARD.0..=link::CARD.1 {
        assert!(
            link::is_tag_valued(id),
            "CR 607 card-link id {id:#06X} must be tag-valued"
        );
    }
}

/// Every routine id and block lies in the engine's routine region, and no two
/// blocks overlap.
#[test]
fn routine_ids_sit_in_their_region_and_never_overlap() {
    for (i, &(first, last, name)) in routine::ALL.iter().enumerate() {
        assert!(first <= last, "routine block {name} is empty");
        assert!(
            in_range(first, routine::REGION) && in_range(last, routine::REGION),
            "routine {name} ({first:#06X}..={last:#06X}) is outside {:#06X}..={:#06X}",
            routine::REGION.0,
            routine::REGION.1
        );
        for &(f2, l2, name2) in &routine::ALL[i + 1..] {
            assert!(
                !overlaps((first, last), (f2, l2)),
                "routines {name} and {name2} overlap"
            );
        }
    }
    let mut names: Vec<&str> = routine::ALL.iter().map(|&(_, _, name)| name).collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n, "two routines share a name");
}

/// A pool finder walks the used rows by trailing zeros: only the rows the mask
/// says are live, lowest first, and never a row past the mask's end.
#[test]
fn used_rows_walks_the_live_rows_only() {
    let mut free = [u32::MAX; 3];
    for i in [0usize, 5, 31, 32, 40, 70] {
        free[i / 32] &= !(1 << (i % 32));
    }
    let got: Vec<usize> = used_rows(&free, 96).collect();
    assert_eq!(got, vec![0, 5, 31, 32, 40, 70]);
    // A pool shorter than its mask stops at its own row count.
    let got: Vec<usize> = used_rows(&free, 33).collect();
    assert_eq!(got, vec![0, 5, 31, 32]);
    // A mask shorter than the row count leaves the rows past it unused.
    assert_eq!(used_rows(&[u32::MAX; 2], 96).count(), 0);
    assert_eq!(used_rows(&[], 8).count(), 0);
}

/// The hexadecimal id-shaped literals of one source line, as written, with a
/// trailing `//` comment dropped (a comment is prose, not a literal).
fn id_literals(line: &str) -> Vec<String> {
    let code = line.split("//").next().unwrap_or("");
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 <= b.len() {
        if &b[i..i + 2] != b"0x" {
            i += 1;
            continue;
        }
        let mut j = i + 2;
        while j < b.len() && b[j].is_ascii_hexdigit() {
            j += 1;
        }
        let hex = &code[i + 2..j];
        let suffix = b.get(j).is_some_and(|&c| c == b'_');
        if hex.len() == 4 && !suffix {
            let h = hex.as_bytes();
            if h[0] == b'7' && matches!(h[1], b'e' | b'E' | b'f' | b'F') {
                out.push(format!("0x{hex}"));
            }
        }
        i = j.max(i + 2);
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.map(|e| e.expect("dir entry").path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// The directory of the crates. Cargo reads the tree; Bazel gets every crate's `src_files` as data
/// (crates/gx-core/BUILD.bazel), found under its runfiles, so a scan runs in both.
fn crates_dir() -> PathBuf {
    match (
        std::env::var_os("TEST_SRCDIR"),
        std::env::var_os("TEST_WORKSPACE"),
    ) {
        (Some(dir), Some(ws)) => Path::new(&dir).join(ws).join("crates"),
        _ => Path::new(env!("CARGO_MANIFEST_DIR")).join(".."),
    }
}

/// No engine link id or inherent routine id is written as a number outside
/// the registry (D-ARCH1: an id picked by grep is how two namespaces came to
/// share one pool with nothing separating them).
#[test]
fn no_engine_id_is_written_outside_the_registry() {
    let crates = crates_dir();
    let mut files = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&crates)
        .expect("crates dir")
        .map(|e| e.expect("dir entry").path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for d in dirs {
        rust_files(&d.join("src"), &mut files);
    }
    assert!(
        !files.is_empty(),
        "found no crate sources under {}",
        crates.display()
    );

    let mut offenders = Vec::new();
    let mut seen = vec![false; ALLOWED.len()];
    for path in &files {
        let rel = path
            .strip_prefix(&crates)
            .expect("under crates")
            .to_string_lossy()
            .replace('\\', "/");
        if rel == "gx-core/src/marks.rs" {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("read source");
        for (n, line) in text.lines().enumerate() {
            for lit in id_literals(line) {
                match ALLOWED
                    .iter()
                    .position(|&(file, allowed, _)| file == rel && allowed == lit)
                {
                    Some(k) => seen[k] = true,
                    None => offenders.push(format!("{rel}:{}: {lit}", n + 1)),
                }
            }
        }
    }
    let stale: Vec<&str> = ALLOWED
        .iter()
        .zip(&seen)
        .filter(|&(_, &s)| !s)
        .map(|(&(file, lit, _), _)| {
            eprintln!("stale allowance: {file} {lit} is no longer in the source, remove it");
            file
        })
        .collect();
    assert!(
        offenders.is_empty(),
        "these id-shaped literals are outside crates/gx-core/src/marks.rs; add the id to \
         the registry and import it there:\n  {}",
        offenders.join("\n  ")
    );
    assert!(stale.is_empty(), "{} stale allowance(s)", stale.len());
}

/// The attack count's id gx-prog restates for the compile (`spell::
/// ATTACKS_TURN`, read by `cond::OBJ_TURN_NTH`) is the registry's.
#[test]
fn the_attack_count_id_gx_prog_restates_is_the_registry_id() {
    assert_eq!(
        gx_prog::spell::ATTACKS_TURN,
        gx_core::marks::link::ATTACKS_TURN
    );
    assert_eq!(
        gx_prog::spell::TARGETED_TURN,
        gx_core::marks::link::TARGETED_TURN
    );
    assert_eq!(
        gx_prog::spell::DONE_THIS_TURN,
        gx_core::marks::link::DONE_THIS_TURN
    );
}

/// Engine ids the turn sweep frees with their object without being in
/// `OBJECT_MARKS`: `chosen::is_mark_record`'s.
const CHOSEN_SWEPT: [u16; 17] = [
    link::CHOSEN_PLAYER,
    link::CHOSEN_NAME,
    link::CHOSEN_NUMBER,
    link::CHOSEN_CARD_TYPE,
    link::CHOSEN_PARITY,
    link::CHOSEN_SIZE,
    link::CHOSEN_TYPE,
    link::CHOSEN_COLOUR,
    link::CHOSEN_WORD,
    link::RIOT,
    link::UNLEASH,
    link::DEVOUR,
    link::AMPLIFY,
    link::TRIBUTE,
    link::MADE_UNLINKED,
    link::GIVEN_CHOICE,
    link::CHOSEN_OBJECT,
];

/// Engine ids not freed by the turn sweep's object rule, each with the reason
/// it is not. A new engine mark is in the sweep, or here with its reason.
const NOT_SWEPT: &[(u16, &str)] = &[
    (link::UNEARTHED, "retired, never written"),
    (link::ECHO, "retired, never written"),
    (link::RING_LEVEL, "retired, never written"),
    (link::ENTRY_COPY, "staged, taken out by the entry stage"),
    (link::ENTER_PRICE, "staged, taken out by the entry stage"),
    (link::COUNTER_CHOICE, "staged, taken out by the entry stage"),
    (link::ENTERS_UNDER, "staged, taken out by the entry stage"),
    (
        link::ENTERS_WHEN,
        "staged, taken out as the object's entry is settled",
    ),
    (link::HELD, "its delayed record frees it (trigger::held)"),
    (link::PLAY_PERMIT, "the exile permit sweep frees it"),
    (link::EXERT, "the untap step frees it"),
    (link::PAIRED, "control::pairs frees it as the pair ends"),
    (
        link::SPLICE.0,
        "owned by the spell, cleared as its part starts",
    ),
    (link::SPLICE.0 + 1, "as SPLICE_0"),
    (link::SPLICE.0 + 2, "as SPLICE_0"),
    (link::SPLICE.0 + 3, "as SPLICE_0"),
    (link::SPLICE.0 + 4, "as SPLICE_0"),
    (link::SPLICE.1, "as SPLICE_0"),
    (
        link::FORETOLD,
        "the exile permit sweep frees it when its card leaves exile",
    ),
    (
        link::PLOTTED,
        "the exile permit sweep frees it when its card leaves exile",
    ),
    (
        link::WARPED,
        "the exile permit sweep frees it when its card leaves exile",
    ),
];

/// A mark that lasts as long as its object is freed by the turn sweep or
/// named, with its reason, in `NOT_SWEPT`: the next mark cannot leak silently.
#[test]
fn every_engine_mark_is_swept_or_says_why_not() {
    use gx_core::control::activate::OBJECT_MARKS;
    for &(id, name) in link::ALL {
        if !in_range(id, link::ENGINE) {
            continue;
        }
        let swept = OBJECT_MARKS.contains(&id) || CHOSEN_SWEPT.contains(&id);
        let listed = NOT_SWEPT.iter().any(|&(n, _)| n == id);
        assert!(
            swept != listed,
            "{name} ({id:#06X}): in the sweep or in NOT_SWEPT, exactly one"
        );
    }
    for &(id, _) in NOT_SWEPT {
        assert!(link::ALL.iter().any(|&(a, _)| a == id), "{id:#06X} unknown");
    }
}

/// The rows `gx-state` gives up first when the links pool is full are a paid object's and those of
/// a token that is gone.
#[test]
fn the_link_a_full_pool_gives_up_is_the_registrys() {
    use gx_core::marks::link;
    assert_eq!(gx_state::event::emit::PAID_OBJECT_LINK, link::PAID_OBJECT);
    assert_eq!(
        gx_state::event::emit::GONE_LINKS,
        (link::GONE_CARD, link::GONE_LOOKS)
    );
}

/// The link whose owner may be gone as it is written, for a permission over the cards that object exiled.
#[test]
fn the_permission_link_of_a_gone_source_is_the_registrys() {
    assert_eq!(
        gx_state::event::emit::PLAY_PERMIT_LINK,
        gx_core::marks::link::PLAY_PERMIT
    );
}

/// The link of the cards that the end of the game reveals in exile (CR 702.143f).
#[test]
fn the_link_of_a_foretold_card_is_the_registrys() {
    assert_eq!(gx_state::event::emit::FORETOLD_LINK, gx_core::marks::link::FORETOLD);
}

/// The ids `gx_view::seat_view::PUBLIC_LINKS` restates are the registry's, and
/// every kind that gives a play permission when its blank value (seat 0, turn
/// 0) is read is among them: a blanked permit would offer a card to seat 0 and
/// not to its player (CR 702.143a, 406.3). A kind not listed is blanked.
#[test]
fn public_links_are_the_registry_ids() {
    use gx_view::seat_view::{PUBLIC_LINKS, link_is_public};
    let mut want = vec![
        link::FORETOLD,
        link::PLOTTED,
        link::WARPED,
        link::PLAY_PERMIT,
        link::HELD,
    ];
    let mut got = PUBLIC_LINKS.to_vec();
    want.sort_unstable();
    got.sort_unstable();
    assert_eq!(got, want);
    for &(id, name) in link::ALL {
        let public = link_is_public(id);
        let permits = [
            link::FORETOLD,
            link::PLOTTED,
            link::WARPED,
            link::PLAY_PERMIT,
        ]
        .contains(&id);
        assert!(public || !permits, "{name} gives a permission blank");
    }
    // A named card (CR 702.106b), a chosen word and a hideaway tag are blanked.
    for id in [
        link::CHOSEN_WORD,
        link::CHOSEN_TYPE,
        link::CHOSEN_COLOUR,
        link::CARD.0,
    ] {
        assert!(!link_is_public(id), "{id:#x}");
    }
}

/// The places of `gx-core` that make an `AddCounters` row: how many each file has, and how many of them say
/// that no effect puts the counters (CR 614.16). A new place adds its line here and answers the question.
/// `costs/counters.rs` has a probe beside the row that says it, and `costs/loyalty.rs` a probe beside a row
/// that is named there.
const PUTS_COUNTERS: &[(&str, usize, usize)] = &[
    ("act/entering.rs", 1, 0),
    ("act/entering/turn.rs", 1, 0),
    ("act/points.rs", 1, 1),
    ("act/toxic.rs", 2, 2),
    ("control/activate/costs/counters.rs", 2, 1),
    ("control/activate/costs/energy.rs", 1, 1),
    ("control/activate/costs/event.rs", 1, 1),
    ("control/activate/costs/loyalty.rs", 2, 0),
    ("control/choose/object.rs", 1, 0),
    ("control/resolve/levels.rs", 1, 0),
    ("control/step/lore.rs", 1, 1),
    ("exec/counters.rs", 1, 0),
    ("exec/library.rs", 1, 0),
    ("exec/seat_ops.rs", 3, 0),
    ("replace/body.rs", 3, 0),
    ("replace/counters.rs", 1, 0),
];

/// Whether `line` names `AddCounters` as the kind of a row it makes, and not as one it compares with.
fn makes_counters(line: &str) -> bool {
    let code = line.split("//").next().unwrap_or("").trim();
    let kind = code.trim_end_matches(',').rsplit(' ').next();
    let alone = code.split(' ').count() == 1 || code.contains("=> ");
    (alone && matches!(kind, Some("K::AddCounters" | "EventKind::AddCounters")))
        || code.split("Event::new(").skip(1).any(|rest| {
            rest.split(',').next().is_some_and(|k| k.ends_with("AddCounters"))
        })
}

/// CR 614.16: "if an effect would put counters" is not about a cost, a turn-based action or damage, and
/// a row that says nothing reads as an effect's. So every place that makes one is counted.
#[test]
fn every_place_that_puts_counters_says_whether_an_effect_does() {
    let root = crates_dir().join("gx-core/src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut got = Vec::new();
    for p in &files {
        let name = p.strip_prefix(&root).expect("under src").to_string_lossy().into_owned();
        let src = std::fs::read_to_string(p).expect("source file");
        let places = src.lines().filter(|l| makes_counters(l)).count();
        let said = src.matches("with_cause(NOT_BY_EFFECT)").count();
        if (places, said) != (0, 0) && !name.ends_with("tests.rs") {
            got.push((name, places, said));
        }
    }
    got.sort();
    let mut want: Vec<_> = PUTS_COUNTERS.iter().map(|&(n, a, b)| (n.to_string(), a, b)).collect();
    want.sort();
    assert_eq!(got, want);
}
