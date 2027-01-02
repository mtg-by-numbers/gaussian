//! `gx-scenario::run::engine::seatview`: seat-view agreement check on every
//! scenario transition (docs/hld/12-state-blob.md, "Invariants and verify").
//!
//! For every seat in the game, `gx_blob::redact::cover` on the encoded store
//! must match the encoding of a store copy redacted through
//! `gx_view::seat_view::{redact_slots, redact_links, redact_left, redact_frames, redact_counts, redact_drawn}`. Buffers live on
//! [`Game`] so checking allocates nothing after setup.

use super::{Game, Layout};
use gx_blob::redact::cover;
use gx_state::journal::MarkOps;
use gx_view::seat_view;

/// The first byte offset where `a` and `b` differ, if any.
fn first_diff(a: &[u8], b: &[u8]) -> Option<usize> {
    if a == b {
        return None;
    }
    a.iter()
        .zip(b.iter())
        .position(|(x, y)| x != y)
        .or_else(|| Some(a.len().min(b.len())))
}

/// Compares `redacted` against `viewed` for `seat`, naming the first differing byte.
fn verdict(seat: u8, redacted: &[u8], viewed: &[u8]) -> Result<(), String> {
    match first_diff(redacted, viewed) {
        Some(i) => Err(format!(
            "seat {seat}: redact and seat_view disagree at byte {i}"
        )),
        None => Ok(()),
    }
}

/// Checks that `gx-blob::redact` and `gx-view::seat_view` agree for every seat
/// of `g` at the current state.
pub(super) fn check<G: Layout>(g: &mut Game<G>) -> Result<(), String> {
    let has_marks = g.g.regions().mb.open_marks() > 0;
    let end = if has_marks {
        *g.copy = *g.g;
        g.copy.clear_marks();
        g.copy.encode(&mut g.whole)
    } else {
        g.g.encode(&mut g.whole)
    }
    .map_err(|e| format!("encode store: {e:?}"))?;
    let seats = g.seats;
    for seat in 0..seats {
        let k = cover(&G::BLOB, &g.whole[..end], seat, &mut g.redacted)
            .map_err(|e| format!("seat {seat}: redact failed: {e:?}"))?;
        if k != end {
            return Err(format!("seat {seat}: redact length {k} != {end}"));
        }
        *g.copy = *g.g;
        if has_marks {
            g.copy.clear_marks();
        }
        {
            let (r, (piles, _)) = g.copy.regions_piles();
            seat_view::redact_piles(piles, r.slots, seat, r.n);
            seat_view::redact_slots(r.slots, seat, r.n);
            seat_view::redact_links(r.links, (r.slots, r.seat_facts), seat, r.n);
            seat_view::redact_left(r.combatants, r.slots, seat, r.n);
            seat_view::redact_frames(r.frames, r.control, r.slots, seat, r.n);
            seat_view::redact_counts(r.frames, r.control, seat);
            seat_view::redact_drawn(r.frames, r.control, seat);
            seat_view::redact_rows(r.frames, r.control, r.slots, seat, r.n);
            seat_view::redact_hidden(r.slots, r.facts, r.order, r.zones, r.lki, seat, r.n);
        }
        let e2 = g
            .copy
            .encode(&mut g.viewed)
            .map_err(|e| format!("seat {seat}: encode seat_view: {e:?}"))?;
        if e2 != end {
            return Err(format!("seat {seat}: seat_view length {e2} != {end}"));
        }
        verdict(seat, &g.redacted[..end], &g.viewed[..end])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl;
    use crate::ledger::{self, Pin};
    use crate::run::{CoreEngine, Outcome, run_traced};

    /// `gx-blob` has no `gx-view` edge, so it restates the public link kinds:
    /// the two lists are one rule and must stay equal.
    #[test]
    fn the_blob_and_the_view_keep_the_same_public_links() {
        let mut blob = gx_blob::redact::PUBLIC_LINKS.to_vec();
        let mut view = seat_view::PUBLIC_LINKS.to_vec();
        blob.sort_unstable();
        view.sort_unstable();
        assert_eq!(blob, view);
    }

    #[test]
    fn a_corrupted_redaction_is_named_by_seat_and_byte() {
        let viewed = vec![0xAAu8; 64];
        let mut redacted = viewed.clone();
        redacted[19] ^= 0x01;
        assert_eq!(first_diff(&redacted, &viewed), Some(19));
        let err = verdict(2, &redacted, &viewed).unwrap_err();
        assert!(err.contains("seat 2"), "got: {err}");
        assert!(err.contains("19"), "got: {err}");
    }

    #[test]
    fn four_and_eight_seat_scenarios_pass_seatview_check() {
        let root = ledger::root().expect("repo root with tools/spike/cr-ids.txt");
        let ids =
            std::fs::read_to_string(root.join("tools/spike/cr-ids.txt")).expect("read cr-ids.txt");
        let pin = Pin::parse(&ids);

        // Existing four-seat scenario exercising hidden hands, libraries and
        // multi-step stack/delayed-return transitions on `n4::Store`.
        let text4 = std::fs::read_to_string(
            root.join("scenarios/610/exile-until-source-leaves-returns-the-card.scn"),
        )
        .expect("read 4-seat scenario");
        let sc4 = dsl::parse(&text4).expect("parse 4-seat scenario");
        let mut e4 = CoreEngine::new();
        assert_eq!(run_traced(&sc4, &pin, &mut e4), (Outcome::Pass, None));
        assert_eq!(e4.seats(), 4);

        // Eight-seat scenario (no 8-seat `.scn` exists in `scenarios/` yet)
        // exercising hidden hands, libraries, a face-down permanent and zone
        // transitions on `n8::Store`.
        let text8 = "\
scenario seatview-eight-seats
cites 400.2 708.5
source cr-rule 400.2
seats 8
def \"Field Hound\" creature 2/2
def \"Filler Card\" creature 1/1
[setup]
card p1 hand \"Filler Card\"
card p2 library \"Filler Card\" x 3
card p5 battlefield \"Field Hound\" as @b face-down
card p8 hand \"Filler Card\"
turn p1 main1
priority p1
[actions]
p1 op LOSE_LIFE p8 3
p1 op MOVE @b exile
[expect]
life p8 17
zone @b exile
count p5 battlefield 0
";
        let sc8 = dsl::parse(text8).expect("parse 8-seat scenario");
        let mut e8 = CoreEngine::new();
        assert_eq!(run_traced(&sc8, &pin, &mut e8), (Outcome::Pass, None));
        assert_eq!(e8.seats(), 8);
    }
}
