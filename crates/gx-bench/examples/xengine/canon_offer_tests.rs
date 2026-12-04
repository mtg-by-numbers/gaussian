//! XPAY5: the `offer` set's grammar and its difference (design §2 option (c),
//! §6). Report-only data, so every helper is total: a value it cannot read is
//! skipped, never a reason to stop a game.

use super::*;

fn offer(obj: u16, ty: u8) -> Offer {
    Offer { obj, ty }
}

#[test]
fn a_set_spells_itself_sorted_and_round_trips() {
    let set = vec![offer(0x0114, 1), offer(0x0119, 1), offer(0x0119, 3)];
    let text = set_text(&set);
    assert_eq!(text, "0114:U,0119:U,0119:R");
    assert_eq!(parse_set(&text), set);
    assert_eq!(set_text(&[]), "-", "an empty set is not an empty field");
    assert_eq!(parse_set("-"), Vec::new());
}

#[test]
fn a_value_the_grammar_let_through_but_this_cannot_read_is_skipped() {
    // A type letter outside WUBRGC, a short ref and a missing colon: the set
    // loses the entry and keeps the rest, because it is report data.
    assert_eq!(
        parse_set("0114:U,9999:X,114:R,0114/1,0119:R"),
        vec![offer(0x0114, 1), offer(0x0119, 3)]
    );
}

#[test]
fn the_usability_filter_follows_the_locked_pips() {
    // No cost at all: every type. A generic pip: every type. Typed pips: only
    // those types (CR 106.6, 107.4b).
    assert_eq!(usable(None), 0b111111);
    assert_eq!(usable(Some([0, 0, 0, 0, 0, 0, 0, 1])), 0b111111);
    assert_eq!(usable(Some([0, 1, 0, 0, 1, 0, 0, 0])), 0b010010);
    assert_eq!(usable(Some([0, 0, 0, 0, 0, 0, 0, 0])), 0, "a {{0}} cast");
}

#[test]
fn the_difference_names_each_side_alone() {
    let follower = vec![offer(0x0114, 1), offer(0x0117, 1)];
    let leader = vec![offer(0x0114, 1), offer(0x0119, 3)];
    let (only_leader, only_follower) = diff(&follower, &leader);
    assert_eq!(only_leader, "0119:R");
    assert_eq!(only_follower, "0117:U");
    let same = vec![offer(0x0114, 1)];
    assert_eq!(diff(&same, &same), ("-".to_owned(), "-".to_owned()));
}
