//! The `Sba` pass's staging walk (docs/hld/09-sba.md "Algorithms"; CR 704.3, 704.5j, 704.5m,
//! 903.9a). Invented cards only. Every engine call runs armed with zero allocations.
//!
//! - The staged batch of a board wipe and of a mixed pass (lethal damage, zero toughness, an Aura
//!   with no host, a legend pair, 704.5q counters and a commander return), at four and eight seats,
//!   equals row for row what the full scan of every slot for every check stages ([`reference`],
//!   the pass before the word walk; issue 351).

#![allow(dead_code)]
gx_alloc::install!();

include!("w9_sba_support/world.rs");

macro_rules! board_wipe {
    ($name:ident, $m:ident, $format:expr) => {
        /// Issue 351: a board wipe's batch (704.5f, 704.5g, 704.5h, 704.5q
        /// on every seat's side) is staged row for row as the full scan.
        #[test]
        fn $name() {
            let mut w = $m::W::new(31, $format);
            w.board(false);
            let Outcome::Decision(d) = w.step() else {
                panic!("no decision");
            };
            let want = reference(&w.snap_gather());
            assert_rich(&want, $m::N);
            w.clear_staged();
            let armed = gx_alloc::check::arm();
            w.apply(&d, 0);
            assert_eq!(armed.disarm(), 0);
            w.assert_staged(&want);
        }
    };
}

board_wipe!(board_wipe_stages_as_the_full_scan_at_four_seats, n4, 0);
board_wipe!(board_wipe_stages_as_the_full_scan_at_eight_seats, n8, 1);

macro_rules! mixed_batch {
    ($name:ident, $m:ident, $format:expr) => {
        /// Issue 351: a mixed pass (the board wipe, an Aura with no host
        /// (704.5m), seat 1's legend pair (704.5j: the kept one has lethal
        /// damage too) and seat 3's commander return (903.9a)), read from
        /// the frame at its last choice, is staged row for row as the full
        /// scan. Eight seats play Brawl (format row 1): Commander is four seats.
        #[test]
        fn $name() {
            let mut w = $m::W::new(32, $format);
            let (a, b) = w.board(true).unwrap();
            let cmdr = w.dead_commander(3);
            let armed = gx_alloc::check::arm();
            let legend = w.to_sba_choice();
            assert_eq!((legend.seat, legend.count), (1, 2), "704.5j");
            let offer = w.apply(&legend, 1);
            let Outcome::Decision(offer) = offer else {
                panic!("{offer:?}");
            };
            assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
            assert_eq!((offer.seat, offer.count), (3, 2), "903.9a");
            assert_eq!(armed.disarm(), 0);
            let mut snap = w.snap(offer.frame);
            // CHOOSE | 1: it goes to the command zone (decided, bit kept).
            snap.decided |= 1 << (2 * 3);
            let want = reference(&snap);
            assert_rich(&want, $m::N);
            w.clear_staged();
            let armed = gx_alloc::check::arm();
            w.apply(&offer, 1);
            assert_eq!(armed.disarm(), 0);
            w.assert_staged(&want);
            assert_eq!(w.zone(a), zone::graveyard(1), "not kept");
            assert_eq!(w.zone(b), zone::graveyard(1), "kept, then 704.5g");
            assert_eq!(w.zone(cmdr), zone::command($m::N), "903.9a");
        }
    };
}

mixed_batch!(mixed_pass_stages_as_the_full_scan_at_four_seats, n4, 0);
mixed_batch!(mixed_pass_stages_as_the_full_scan_at_eight_seats, n8, 1);
