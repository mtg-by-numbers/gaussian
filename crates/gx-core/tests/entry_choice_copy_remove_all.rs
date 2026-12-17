//! Static ability removal (`CeOp::RemoveAll`) on entering permanents and
//! token-copy (`Cause::Create`) entry staging (#1427 items 20, 21; #1458 item 27;
//! CR 614.1c, 614.12, 707.2, 708.2a, 719.3b):
//!
//! 1. An active battlefield static with `Op::RemoveAll` suppresses an entering
//!    matching permanent's own `Entry` modifiers (`CHOOSE_TYPE`,
//!    `CHOOSE_COLOUR`, `TAPPED`, own counters), while leaving non-matching
//!    permanents and entry grants from other permanents intact.
//! 2. `CREATE_TOKEN_COPY` copying a permanent whose face has `CHOOSE_TYPE`,
//!    `CHOOSE_COLOUR`, `TAPPED`, `TAPPED_IF`, or prototype face 0 entry
//!    modifiers stages and applies them under the token's controller (tested
//!    with Seat 1 != Seat 0); copying a face-down permanent (`copy_val::PROFILE`)
//!    poses no choice.
//!
//! Four seats; every engine call runs armed and allocates nothing.

gx_alloc::install!();

mod entry_choice_copy_support;

use entry_choice_copy_support::*;
use gx_core::act::Acted;
use gx_core::chosen::{chosen_colour, chosen_type, colour};
use gx_core::control::DecisionKind;
use gx_core::legal::{class, code};
use gx_state::event::{Event, EventKind as K};
use gx_state::zone::{self, status};
use gx_view::ce::part::face_down;
use gx_view::sba_cand::counter;

/// #1427 item 20 (CR 614.12): an active battlefield static with `Op::RemoveAll`
/// scoped to creatures suppresses entering creatures' `CHOOSE_TYPE` and
/// `CHOOSE_COLOUR` entry choices, while a non-creature artifact still poses its
/// choice.
#[test]
fn static_remove_all_suppresses_entering_creature_choice() {
    let mut w = W::new(7, Book::new(0, false));
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _hush = w.card(HUSH_AURA, 0, bf);

    // Creature with CHOOSE_TYPE enters under "creatures lose all abilities":
    // no Choose decision is posed and chosen_type is None.
    let type_c = w.card(TYPE_BEAST, 0, lib);
    let acted = w.move_to_bf(type_c);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "RemoveAll must suppress entering creature CHOOSE_TYPE (got {acted:?})"
    );
    assert_eq!(w.g.slots[type_c.slot as usize].zone, bf);
    assert_eq!(chosen_type(&mut *w.g, type_c.slot as usize), None);

    // Creature with CHOOSE_COLOUR enters under "creatures lose all abilities":
    // no Choose decision is posed and chosen_colour is None.
    let tint_c = w.card(TINT_BEAST, 0, lib);
    let acted = w.move_to_bf(tint_c);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "RemoveAll must suppress entering creature CHOOSE_COLOUR (got {acted:?})"
    );
    assert_eq!(w.g.slots[tint_c.slot as usize].zone, bf);
    assert_eq!(chosen_colour(&mut *w.g, tint_c.slot as usize), None);

    // Negative guard: a non-creature artifact with CHOOSE_TYPE entering under
    // "creatures lose all abilities" STILL poses Choose(TYPE).
    let relic = w.card(TYPE_RELIC, 0, lib);
    let acted = w.move_to_bf(relic);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "non-creature artifact must still prompt under creature RemoveAll"
    );
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin offered");
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, relic.slot as usize), Some(GOBLIN));
}

/// #1427 item 20 (CR 614.12): `RemoveAll` also suppresses entering tapped and
/// own entry counters while preserving entry grants from other permanents, and
/// respects controller relation and phased-out static sources.
#[test]
fn static_remove_all_suppresses_tapped_and_own_counters_keeps_grants() {
    let mut w = W::new(11, Book::new(0, true));
    let bf = zone::battlefield(4);
    let lib0 = zone::library(0);
    let lib1 = zone::library(1);
    let foe_hush = w.card(FOE_HUSH, 0, bf);
    let _granter = w.card(GRANTER_FLAG, 1, bf);

    // Seat 1 is an opponent of Seat 0 (FOE_HUSH controller): Seat 1's entering
    // SLEEPY_BEAST loses its own TAPPED and +1/+1 counter, but keeps the 2
    // granted +1/+1 counters from Seat 1's GRANTER_FLAG.
    let c1 = w.card(SLEEPY_BEAST, 1, lib1);
    assert!(matches!(w.move_to_bf(c1), Acted::Done { .. }));
    let s1 = &w.g.slots[c1.slot as usize];
    assert_eq!(s1.zone, bf);
    assert_eq!(s1.status & status::TAPPED, 0, "own TAPPED suppressed");
    assert_eq!(
        w.counters(c1.slot as usize, counter::PLUS_ONE),
        2,
        "own counter suppressed, grant of 2 kept"
    );

    // Seat 0's own entering creature is NOT affected by FOE_HUSH ("opponents").
    let c0 = w.card(TYPE_BEAST, 0, lib0);
    assert!(
        matches!(w.move_to_bf(c0), Acted::Suspended { .. }),
        "controller's own creature unaffected by opponent-only RemoveAll"
    );
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(MERFOLK)))
        .unwrap();
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, c0.slot as usize), Some(MERFOLK));

    // Phasing out FOE_HUSH restores Seat 1's entering creature's own entry choice.
    w.with(|cx| {
        cx.emit(&Event::new(K::PhaseOut, 0).with_a(foe_hush.to_u32()))
            .unwrap()
    });
    let c1b = w.card(TYPE_BEAST, 1, lib1);
    assert!(
        matches!(w.move_to_bf(c1b), Acted::Suspended { .. }),
        "phased-out RemoveAll static must not suppress entry"
    );
}

/// #1427 item 21 (CR 707.2, 614.1c, 614.12): Seat 1 executing
/// `CREATE_TOKEN_COPY` on a battlefield creature with `CHOOSE_TYPE` prompts
/// Seat 1 (not Seat 0, and not skipped) and records Seat 1's choice on the
/// entering token.
#[test]
fn token_copy_of_choose_type_permanent_prompts_its_controller_and_records_choice() {
    let mut w = W::new(19, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let d = w
        .cast_and_resolve_until_choose(1)
        .expect("token copy of CHOOSE_TYPE permanent must pose Choose(TYPE)");
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 1, "token's controller (Seat 1) must choose");
    assert_eq!(d.count, 2, "two creature subtypes offered");
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin offered");
    let _ = w.apply(&d, i);

    let tok = w.token_slot(1);
    assert_eq!(
        chosen_type(&mut *w.g, tok),
        Some(GOBLIN),
        "token records Seat 1's chosen creature type"
    );
}

/// #1427 item 21 (CR 707.2, 614.1c, 614.12, 105.1): Seat 1 executing
/// `CREATE_TOKEN_COPY` on a battlefield creature with `CHOOSE_COLOUR` prompts
/// Seat 1 with the five colours and records Seat 1's choice on the token.
#[test]
fn token_copy_of_choose_colour_permanent_prompts_its_controller_and_records_choice() {
    let mut w = W::new(23, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TINT_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let d = w
        .cast_and_resolve_until_choose(1)
        .expect("token copy of CHOOSE_COLOUR permanent must pose Choose(COLOUR)");
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 1, "token's controller (Seat 1) must choose");
    assert_eq!(d.count, 5, "W U B R G");
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(colour::BLUE)))
        .expect("Blue offered");
    let _ = w.apply(&d, i);

    let tok = w.token_slot(1);
    assert_eq!(
        chosen_colour(&mut *w.g, tok),
        Some(colour::BLUE),
        "token records Seat 1's chosen colour"
    );
}

/// #1427 item 21 negative guard (CR 707.2, 708.2a): copying a face-down
/// permanent (`copy_val::PROFILE`) poses no entry choice and records none.
#[test]
fn token_copy_of_face_down_permanent_poses_no_choice() {
    let mut w = W::new(29, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.with(|cx| {
        cx.emit(
            &Event::new(K::TurnFaceDown, 0)
                .with_a(src.to_u32())
                .with_cause(face_down::PLAIN),
        )
        .unwrap()
    });
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let got = w.cast_and_resolve_until_choose(1);
    assert!(
        got.is_none(),
        "copying a face-down permanent must pose no choice (got {got:?})"
    );
    let tok = w.token_slot(1);
    assert_eq!(chosen_type(&mut *w.g, tok), None);
}

/// #1427 items 20 + 21 (CR 614.12, 707.2): a token copy of a creature with
/// `CHOOSE_TYPE` entering under an active "creatures lose all abilities" static
/// poses no entry choice.
#[test]
fn token_copy_under_static_remove_all_poses_no_choice() {
    let mut w = W::new(31, Book::new(0, false));
    let bf = zone::battlefield(4);
    let _hush = w.card(HUSH_AURA, 0, bf);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let got = w.cast_and_resolve_until_choose(1);
    assert!(
        got.is_none(),
        "RemoveAll must also suppress token-copy entry choice (got {got:?})"
    );
    let tok = w.token_slot(1);
    assert_eq!(chosen_type(&mut *w.g, tok), None);
}

/// #1427 item 20 (CR 614.12, 702.73a, 613.6): a `RemoveAll` static with a
/// subtype `part_filter` suppresses Goblins and Changelings but not Merfolk,
/// and a `RemoveAll` static whose own source lost all abilities does nothing.
#[test]
fn static_remove_all_respects_part_filter_and_lost_all_source() {
    let mut w = W::new(37, Book::new(0, false));
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _goblin_hush = w.card(GOBLIN_HUSH, 0, bf);

    // Goblin creature is suppressed by GOBLIN_HUSH.
    let g = w.card(GOBLIN_TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(g), Acted::Done { .. }));
    assert_eq!(chosen_type(&mut *w.g, g.slot as usize), None);

    // Changeling creature is every creature type -> also suppressed.
    let ch = w.card(SHIFT_TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(ch), Acted::Done { .. }));
    assert_eq!(chosen_type(&mut *w.g, ch.slot as usize), None);

    // Merfolk creature is NOT a Goblin -> still prompts.
    let m = w.card(TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(m), Acted::Suspended { .. }));
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(MERFOLK)))
        .unwrap();
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, m.slot as usize), Some(MERFOLK));

    // ENCH_HUSH removes all abilities from enchantments, silencing GOBLIN_HUSH:
    // a Goblin entering now still prompts.
    let _ench_hush = w.card(ENCH_HUSH, 0, bf);
    let g2 = w.card(GOBLIN_TYPE_BEAST, 0, lib);
    assert!(
        matches!(w.move_to_bf(g2), Acted::Suspended { .. }),
        "silenced RemoveAll source must not suppress entering permanent"
    );
}

/// #1427 item 21 + #1458 item 27 (CR 707.2, 614.1c, 614.1d):
/// `CREATE_TOKEN_COPY` of a permanent with `flags::TAPPED` and an own entry
/// counter stages the counter and enters tapped without corrupting `ev.b`'s
/// packed `(card, face, owner)`.
#[test]
fn token_copy_stages_own_counters_without_corrupting_create_b() {
    let mut w = W::new(41, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(SLEEPY_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    assert!(w.cast_and_resolve_until_choose(1).is_none());
    let tok = w.token_slot(1);
    assert_eq!(w.g.slots[tok].card, SLEEPY_BEAST, "card id not corrupted");
    assert_eq!(w.counters(tok, counter::PLUS_ONE), 1, "own counter staged");
    assert_ne!(
        w.g.slots[tok].status & status::TAPPED,
        0,
        "token copy of TAPPED permanent enters tapped (CR 707.2, 614.1d)"
    );
}

/// #1458 item 27 (CR 707.2, 614.1c, 614.12, 719.3b):
/// (a) `CREATE_TOKEN_COPY` of a `flags::TAPPED_IF` permanent evaluates the
/// condition against the token's entering controller (`Seat 1`, not `Seat 0`)
/// and enters tapped iff the condition holds;
/// (b) `CREATE_TOKEN_COPY` of a prototyped permanent (`layout::PROTOTYPE`,
/// `face == 1`) normalizes through `printed_face` to apply face `0`'s entry
/// modifiers (tapped + counters).
#[test]
fn token_copy_of_tapped_if_and_prototype_applies_entry_modifiers() {
    let bf = zone::battlefield(4);

    // (a1) Seat 0 controls an artifact, Seat 1 does NOT: Seat 1's token copy
    // of CHECK_BEAST ("enters tapped unless you control an artifact") enters tapped.
    let mut w = W::new(43, Book::new(0, false));
    let _seat0_relic = w.card(PLAIN_RELIC, 0, bf);
    let src = w.card(CHECK_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));
    assert!(w.cast_and_resolve_until_choose(1).is_none());
    let tok = w.token_slot(1);
    assert_ne!(
        w.g.slots[tok].status & status::TAPPED,
        0,
        "Seat 1 controls no artifact -> TAPPED_IF holds -> token copy enters tapped"
    );

    // (a2) Seat 1 controls an artifact: Seat 1's token copy enters untapped.
    let mut w = W::new(47, Book::new(0, false));
    let _seat1_relic = w.card(PLAIN_RELIC, 1, bf);
    let src = w.card(CHECK_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));
    assert!(w.cast_and_resolve_until_choose(1).is_none());
    let tok = w.token_slot(1);
    assert_eq!(
        w.g.slots[tok].status & status::TAPPED,
        0,
        "Seat 1 controls an artifact -> TAPPED_IF false -> token copy enters untapped"
    );

    // (b) Prototyped permanent (layout::PROTOTYPE, face == 1): Entry lives on
    // printed face 0; copying it preserves face 1 while applying face 0's Entry.
    let mut w = W::new(53, Book::new(0, false));
    let proto = w.card_face(PROTO_WALKER, 1, 0, bf);
    w.book = Book::new(proto.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));
    assert!(w.cast_and_resolve_until_choose(1).is_none());
    let tok = w.token_slot(1);
    assert_eq!(w.g.slots[tok].card, PROTO_WALKER);
    assert_eq!(w.g.slots[tok].face, 1, "token copy keeps prototype face 1");
    assert_ne!(
        w.g.slots[tok].status & status::TAPPED,
        0,
        "prototype token copy applies printed face 0 TAPPED (CR 719.3b, 707.2)"
    );
    assert_eq!(
        w.counters(tok, counter::PLUS_ONE),
        2,
        "prototype token copy applies printed face 0 counters (CR 719.3b, 707.2)"
    );
}

/// CR 611.2e, 613.1f, 614.12: a layer-6 `Op::RemoveAll` `CeAdd` staged in the
/// same entry batch suppresses the entering permanent's own enters-tapped and
/// counters modifiers while leaving an explicit `enter_face::TAPPED` from the
/// putting effect itself intact.
#[test]
fn staged_remove_all_in_entry_batch_suppresses_own_entry_keeps_put_tapped() {
    use gx_core::act;
    use gx_log::log::FullRing;
    use gx_state::event::emit::{RECORD_WORDS, enter_face, record_to_words};
    use gx_state::store::ObjRef;
    use gx_state::store::d06_layers::CeRecord;
    use gx_state::zone::{Cause, Pos, pack_dest};
    use gx_view::ce::part::layer;
    use gx_view::derive::PullCx;

    let mut w = W::new(59, Book::new(0, false));
    let bf = zone::battlefield(4);
    let gy = zone::graveyard(0);

    // (a) Plain put + same-batch RemoveAll: SLEEPY_BEAST enters untapped with 0 counters.
    let c1 = w.card(SLEEPY_BEAST, 0, gy);
    let me1 = ObjRef {
        slot: c1.slot,
        incarnation: zone::next_incarnation(c1.incarnation),
    }
    .to_u32();
    let rec1 = CeRecord {
        scope: me1,
        routine: HUSH_ROUTINE,
        part: 0,
        layer: layer::L6,
        ..CeRecord::ZERO
    };
    let mut words1 = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec1, &mut words1));
    let rows1 = [
        Event::zone_move(0, c1.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect).with_seat(0),
        Event::new(K::CeAdd, 0).with_a(0).with_c(0),
    ];
    {
        let mut pcx = PullCx::new(&w.book, &mut *w.x);
        let armed = gx_alloc::check::arm();
        let acted = act::act::<J, FullRing, St>(
            &mut w.g, &mut w.d, &mut w.log, &mut pcx, &rows1, &[], &words1,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        assert!(matches!(acted, Acted::Done { .. }));
    }
    let s1 = &w.g.slots[c1.slot as usize];
    assert_eq!(s1.zone, bf);
    assert_eq!(s1.status & status::TAPPED, 0, "own TAPPED suppressed");
    assert_eq!(w.counters(c1.slot as usize, counter::PLUS_ONE), 0, "own counter suppressed");

    // (b) Put-tapped + same-batch RemoveAll: explicit enter_face::TAPPED from the
    // putting effect stays tapped while own counter is still suppressed.
    let c2 = w.card(SLEEPY_BEAST, 0, gy);
    let me2 = ObjRef {
        slot: c2.slot,
        incarnation: zone::next_incarnation(c2.incarnation),
    }
    .to_u32();
    let rec2 = CeRecord {
        scope: me2,
        routine: HUSH_ROUTINE,
        part: 0,
        layer: layer::L6,
        ..CeRecord::ZERO
    };
    let mut words2 = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec2, &mut words2));
    let rows2 = [
        Event::zone_move(0, c2.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect)
            .with_seat(0)
            .with_b(enter_face::TAPPED),
        Event::new(K::CeAdd, 0).with_a(0).with_c(1),
    ];
    {
        let mut pcx = PullCx::new(&w.book, &mut *w.x);
        let armed = gx_alloc::check::arm();
        let acted = act::act::<J, FullRing, St>(
            &mut w.g, &mut w.d, &mut w.log, &mut pcx, &rows2, &[], &words2,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        assert!(matches!(acted, Acted::Done { .. }));
    }
    let s2 = &w.g.slots[c2.slot as usize];
    assert_eq!(s2.zone, bf);
    assert_ne!(s2.status & status::TAPPED, 0, "putting effect's TAPPED kept");
    assert_eq!(w.counters(c2.slot as usize, counter::PLUS_ONE), 0, "own counter suppressed");
}
