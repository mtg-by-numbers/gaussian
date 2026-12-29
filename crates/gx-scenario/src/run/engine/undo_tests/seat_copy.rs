//! A game played on from the copy one seat gets of it (docs/hld/12-state-blob.md, "Redact"): the
//! cards hidden from the seat are renumbered there, and what names an object that is gone must
//! find none of them.

use super::*;

/// The copy of the saved game `whole` that `seat` gets.
pub(super) fn copy_of(whole: &[u8], seat: u8) -> Vec<u8> {
    let mut room = Box::new(gx_blob::redact::Room::<n4::Store>::ZERO);
    let mut copy = vec![0; <n4::Store as gx_blob::StoreCodec>::MAX_BYTES];
    let n = gx_blob::redact::redact(whole, seat, &mut room, &mut copy);
    copy.truncate(n.expect("a copy"));
    copy
}

/// Each creature left the battlefield with its trigger on the stack, and is shuffled into its owner's
/// library. The last pass is played from the copy that the passing seat gets, in which that library is
/// of hidden cards alone: the damage still goes to whom each was attacking as it left (CR 608.2h,
/// 400.7).
#[test]
fn an_object_that_left_is_no_hidden_card_of_a_seats_copy() {
    const NAME: &str = "attackers-that-left-damage-what-each-was-attacking-as-it-left";
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/608/{NAME}.scn")));
    let mut text = text.expect("the scenario file");
    for (hand, library) in [
        ("p1 op MOVE @m1 hand", "p1 op MOVE @m1 library"),
        ("p1 op MOVE @m2 hand", "p1 op MOVE @m2 library"),
        (
            "p1 op MOVE @m3 hand",
            "p1 op MOVE @m3 library\np1 op SHUFFLE p1",
        ),
        (
            "turn p1 begin",
            "tape shuffle p1 1 2 3 4 5 6 7 8\nturn p1 begin",
        ),
    ] {
        assert!(text.contains(hand), "{hand}");
        text = text.replace(hand, library);
    }
    let sc = dsl::parse(&text).expect("the scenario parses");
    let (mut e, acts, wants) = game(&sc).expect("a game of stub cards");
    let (last, before) = acts.split_last().expect("actions");
    for a in before {
        e.apply(a).expect("the action");
    }
    let whole = save(&mut e);
    let seat = four(&mut e).g.regions().control.answerer;
    assert_eq!(seat, 3, "p4 passes last");
    let copy = copy_of(&whole, seat);
    load(&mut e, &copy);
    e.apply(last).expect("the last pass");
    let life = wants.iter().filter(|x| matches!(x, dsl::Expect::Life(..)));
    let mut seen = 0;
    for x in life {
        assert!(matches!(e.observe(x), Observed::Holds), "{x:?}");
        seen += 1;
    }
    assert_eq!(seen, 3, "the life of p2, p3 and p4");
}

/// A player chooses which of two effects prevents the damage, and the cards the first one mills are
/// named in the question's frame while they are still in the library. No seat's copy tells which cards
/// those are, and none is played on from (CR 400.2, 401.2).
#[test]
fn the_cards_about_to_be_milled_are_in_no_seats_copy() {
    use gx_blob::{CodecError, Invalid, StoreCodec};
    const NAME: &str = "a-chosen-prevention-for-each-of-two-attackers";
    let root = crate::ledger::root().expect("the repository's files");
    let text = std::fs::read_to_string(root.join(format!("scenarios/615/{NAME}.scn")));
    let text = (text.expect("the scenario file"))
        .replace("seats 2\nformat duel", "seats 4")
        .replace("p2 pass\n", "p2 pass\np3 pass\np4 pass\n");
    let sc = dsl::parse(&text).expect("the scenario parses");
    let (mut e, acts, _) = game(&sc).expect("a game");
    let (_, before) = acts.split_last().expect("actions");
    for a in before {
        e.apply(a).expect("the action");
    }
    let whole = save(&mut e);
    let g = &four(&mut e).g;
    let library = gx_state::zone::library(1);
    let refs: Vec<[u8; 4]> = (g.slots.iter().enumerate())
        .filter(|(_, s)| s.zone == library)
        .map(|(i, s)| (u32::from(s.incarnation) << 16 | i as u32).to_le_bytes())
        .collect();
    let named = |f: &[u8]| {
        f.as_chunks::<4>()
            .0
            .iter()
            .filter(|w| refs.contains(w))
            .count()
    };
    assert_eq!(named(&g.frames), 5, "the cards about to be milled");
    let mut back = Box::new(n4::Store::EMPTY);
    for seat in 0..4 {
        let copy = copy_of(&whole, seat);
        let refused = Err(CodecError::Invalid(Invalid::RedactedResolve));
        assert_eq!(back.decode(&copy), refused, "p{}", seat + 1);
        back.decode_view(&copy).expect("a copy to look at");
        assert_eq!(named(&back.frames), 0, "p{}", seat + 1);
    }
}

/// The player is asked which permission they use before the card moves. No other seat's copy names
/// the card then: not its slot, nor its face (CR 400.2, 401.2, 402.3, 601.2a).
#[test]
fn a_card_still_in_hand_or_library_is_named_in_no_other_seats_copy() {
    use core::mem::offset_of;
    use gx_blob::{CodecError, Invalid, StoreCodec};
    use gx_state::store::d05_cast_resolve::CastFrame;
    let mut back = Box::new(n4::Store::EMPTY);
    for name in [
        "a-real-permission-is-named-before-a-free-cast-from-the-hand",
        "a-real-permission-is-named-before-a-cast-from-the-top",
    ] {
        let root = crate::ledger::root().expect("the repository's files");
        let text = std::fs::read_to_string(root.join(format!("scenarios/601/{name}.scn")));
        let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
        let (mut e, acts, _) = game(&sc).expect("a game");
        e.apply(acts.first().expect("the cast")).expect("the cast");
        let whole = save(&mut e);
        // The card and face the cast frame of a game names.
        let named = |g: &mut n4::Store| {
            let r = g.regions();
            let at = usize::from(r.control.top);
            let obj = at + offset_of!(CastFrame, obj);
            let slot = r.frames.get(obj..obj + 4).expect("the frame");
            (
                slot.to_vec(),
                r.frames.get(at + offset_of!(CastFrame, face)).copied(),
            )
        };
        load(&mut e, &whole);
        let (slot, _) = named(&mut four(&mut e).g);
        assert_ne!(slot, [0; 4], "{name}: the card is named");
        load(&mut e, &copy_of(&whole, 0));
        assert_eq!(
            named(&mut four(&mut e).g).0,
            slot,
            "{name}: the caster is asked about it"
        );
        for seat in 1..4 {
            let copy = copy_of(&whole, seat);
            let refused = Err(CodecError::Invalid(Invalid::RedactedResolve));
            assert_eq!(back.decode(&copy), refused, "{name}: seat {seat}");
            back.decode_view(&copy).expect("a copy to look at");
            assert_eq!(
                named(&mut back),
                (vec![0; 4], Some(0)),
                "{name}: seat {seat}"
            );
        }
    }
}
