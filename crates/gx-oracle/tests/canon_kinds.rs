//! The three sequence kinds of the canonical contract (`ARRANGE`, `DIVISION`,
//! `UNLESS`): each test builds the option list the contract specifies for one
//! decision, encodes it, and decodes the chosen action back to the decision an
//! adapter makes, so the byte layout and its inverse are pinned together.
//!
//! Design: [26 policies](../../../docs/hld/26-policies.md#canonical-decisions);
//! the contract itself is the module docs of `gx_oracle::canon`.

gx_alloc::install!();

use gx_oracle::canon::{
    REF_NONE, act, flag_owner, kind, owner_flag, pack, sort_options, target_ability_action, unpack,
};

/// Ref of the first object created during play in these tests.
const CARD_A: u16 = 0x4000;
/// Ref of the second object created during play.
const CARD_B: u16 = 0x4001;
/// Ref of the third object created during play.
const CARD_C: u16 = 0x4002;

/// Encodes one arranged card's destination the way an adapter does: the card
/// in `a`, its owner in `flags`, nothing else.
fn destination(card: u16, act: u8, owner: u8) -> u64 {
    pack(act, card, 0, 0, owner_flag(Some(owner)))
}

/// Decodes an `ARRANGE` option back to `(card, act)`.
fn decode_destination(code: u64) -> (u16, u8) {
    let u = unpack(code);
    assert_eq!(
        (u.b, u.x),
        (0, 0),
        "a destination names one card and no ordinal"
    );
    (u.a, u.act)
}

/// Encodes one point of damage the way an adapter does: the recipient in `b`,
/// its owner in `flags`, as `TARGET` does.
fn assign(recipient: u16, owner: u8) -> u64 {
    pack(act::ASSIGN, 0, recipient, 0, owner_flag(Some(owner)))
}

/// Decodes a `DIVISION` pick back to the recipient it names.
fn decode_assign(code: u64) -> u16 {
    let u = unpack(code);
    assert_eq!((u.act, u.a, u.x), (act::ASSIGN, 0, 0));
    u.b
}

/// A scry 3 (CR 701.22) that bottoms its first card and puts the two kept cards
/// back in swapped order: a destination per card in ascending ref order, then
/// one `NEXT_ON_TOP` pick per position but the last, and the decode recovers
/// both the destinations and the kept order.
#[test]
fn an_arrange_is_a_destination_per_card_then_the_kept_order() {
    assert_eq!(kind::ARRANGE, 6, "kind::ARRANGE's byte");

    // Phase one, ascending ref: card A may stay or go to the bottom; card B is
    // the last card that may stay, so both destinations are offered; card C
    // must stay (the ask's minimum of two on top), so its one option elides.
    let mut a = [
        destination(CARD_A, act::TOP, 1),
        destination(CARD_A, act::BOTTOM, 1),
    ];
    sort_options(&mut a);
    let b = [
        destination(CARD_B, act::TOP, 1),
        destination(CARD_B, act::BOTTOM, 1),
    ];
    let c = [destination(CARD_C, act::TOP, 1)];
    assert_eq!(a.len(), 2);
    assert_eq!(c.len(), 1, "the forced destination's decision is elided");

    // The answer: TOP sorts before BOTTOM, so the bottomed card A is option 1.
    assert_eq!(decode_destination(a[0]), (CARD_A, act::TOP));
    assert_eq!(decode_destination(a[1]), (CARD_A, act::BOTTOM));
    assert_eq!(unpack(a[1]).flags, owner_flag(Some(1)));
    assert_eq!(decode_destination(b[0]), (CARD_B, act::TOP));

    // Phase two: the kept cards, one decision per position but the last -- the
    // first pick is the next card drawn, and the card left is the last.
    let mut first = [
        destination(CARD_B, act::NEXT_ON_TOP, 1),
        destination(CARD_C, act::NEXT_ON_TOP, 1),
    ];
    sort_options(&mut first);
    assert_eq!(first.len(), 2);
    let picks: [(u16, u8); 2] = [decode_destination(first[0]), decode_destination(first[1])];
    assert_eq!(
        picks,
        [(CARD_B, act::NEXT_ON_TOP), (CARD_C, act::NEXT_ON_TOP)],
        "the position's options are the cards still unplaced, ascending by ref"
    );
    // The policy takes the second option, so CARD_C is next and CARD_B is left.
    let kept_order = [picks[1].0, picks[0].0];
    assert_eq!(kept_order, [CARD_C, CARD_B], "the decode is the kept order");
}

/// Combat damage of three (CR 510.1c) split two to one blocker and one to the
/// other: one `ASSIGN` decision per point whose recipients ascend by ref, and
/// the decode counts the picks per recipient.
#[test]
fn a_division_is_one_assign_per_point() {
    assert_eq!(kind::DIVISION, 7, "kind::DIVISION's byte");

    // The two live blockers, offered ascending on all three decisions, so the
    // recipients come in canonical ref order on every pick.
    let mut options = [assign(CARD_A, 0), assign(CARD_B, 1)];
    sort_options(&mut options);
    assert_eq!(options.len(), 2);
    assert_eq!(
        (decode_assign(options[0]), decode_assign(options[1])),
        (CARD_A, CARD_B),
        "the option list is the recipients in ascending ref order"
    );
    assert_eq!(unpack(options[1]).flags, owner_flag(Some(1)));

    // The answer: two points to the first sorted option and one to the second.
    let mut shares = [0u8; 2];
    for i in [0usize, 0, 1] {
        shares[usize::from(decode_assign(options[i]) - CARD_A)] += 1;
    }
    assert_eq!(shares, [2, 1]);
}

/// An "unless you pay" election (CR 118.12) is the PAY/DECLINE pair; a PAY
/// then leads to the ordinary payment decisions, which are not this kind's.
#[test]
fn an_unless_is_a_pay_or_decline_pair() {
    assert_eq!(kind::UNLESS, 8, "kind::UNLESS's byte");

    let mut options = [pack(act::PAY, 0, 0, 0, 0), pack(act::DECLINE, 0, 0, 0, 0)];
    sort_options(&mut options);
    assert_eq!(unpack(options[0]).act, act::PAY, "PAY sorts before DECLINE");
    assert_eq!(unpack(options[1]).act, act::DECLINE);
    for o in options {
        let u = unpack(o);
        assert_eq!(
            (u.a, u.b, u.x, u.flags),
            (0, 0, 0, 0),
            "the election has no operand"
        );
    }
}

/// An optional replacement decision (CR 614.1, 616.1, 702.52a) carries one
/// `REPLACE` per optional effect in ascending source ref and one `DONE` after
/// them to decline every optional effect.
#[test]
fn an_optional_replacement_sorts_done_after_replace() {
    assert_eq!(kind::REPLACE, 9, "kind::REPLACE's byte");

    let mut options = [
        pack(act::DONE, 0, 0, 0, 0),
        pack(act::REPLACE, CARD_B, 0, 0, owner_flag(Some(0))),
        pack(act::REPLACE, CARD_A, 0, 0, owner_flag(Some(0))),
    ];
    sort_options(&mut options);
    assert_eq!(unpack(options[0]).act, act::REPLACE);
    assert_eq!(unpack(options[0]).a, CARD_A);
    assert_eq!(unpack(options[1]).act, act::REPLACE);
    assert_eq!(unpack(options[1]).a, CARD_B);
    let done = unpack(options[2]);
    assert_eq!(
        (done.act, done.a, done.b, done.x, done.flags),
        (act::DONE, 0, 0, 0, 0),
        "DONE sorts after every REPLACE and carries no operands"
    );
}

/// Stack ability targets (CR 113, #7878) share `b = REF_NONE` and are told
/// apart by `x`, their 0-based position from the bottom over all abilities on
/// the stack, so two abilities of one player, one of each player, and an
/// ability alongside a spell all pack to distinct ascending codes.
#[test]
fn stack_ability_targets_are_distinguished_by_position() {
    let mut same_player = [
        target_ability_action(1, Some(0)),
        target_ability_action(0, Some(0)),
    ];
    sort_options(&mut same_player);
    assert_ne!(same_player[0], same_player[1]);
    let (a0, a1) = (unpack(same_player[0]), unpack(same_player[1]));
    assert_eq!(
        (a0.act, a0.b, a0.x, flag_owner(a0.flags)),
        (act::TARGET, REF_NONE, 0, Some(0))
    );
    assert_eq!(
        (a1.act, a1.b, a1.x, flag_owner(a1.flags)),
        (act::TARGET, REF_NONE, 1, Some(0))
    );

    let mut both_players = [
        target_ability_action(1, Some(1)),
        target_ability_action(0, Some(0)),
    ];
    sort_options(&mut both_players);
    let (p0, p1) = (unpack(both_players[0]), unpack(both_players[1]));
    assert_eq!(
        (p0.b, p0.x, flag_owner(p0.flags)),
        (REF_NONE, 0, Some(0))
    );
    assert_eq!(
        (p1.b, p1.x, flag_owner(p1.flags)),
        (REF_NONE, 1, Some(1))
    );

    let spell = pack(act::TARGET, 0, CARD_A, 0, owner_flag(Some(0)));
    let mut mixed = [target_ability_action(0, Some(0)), spell];
    sort_options(&mut mixed);
    assert_eq!(mixed, [spell, target_ability_action(0, Some(0))]);
}
