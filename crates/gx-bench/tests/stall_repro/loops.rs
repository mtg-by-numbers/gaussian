//! A game that looped, replayed: a cast whose payment failed was rolled back
//! and offered again unchanged, for ever, until the cost order was fixed.

/// The real Commander decks' driver `gx-policy`'s `fixed` test plays with.
#[path = "../../../gx-policy/tests/fixed/harness.rs"]
#[allow(dead_code)]
mod fixed;

use gx_bench::real::Missing;
use gx_policy::Fixed;

/// Before a required cost's sacrifice was paid after the mana (CR 601.2g,
/// 601.2h), seed 5 of the `fixed` policy over the real Commander decks
/// sacrificed the only source of a spell's red mana, the cast was rolled back
/// as illegal, and the same cast was offered and chosen again for 400000
/// decisions. That seed, with and without automatic payment, must now end its
/// game or reach the turn cap; `play` panics on a game that does neither.
#[test]
fn a_cast_the_mana_cannot_pay_is_not_offered_again_forever() {
    let c = match gx_bench::real_cmdr::load() {
        Ok(c) => c,
        Err(Missing::Absent) => {
            println!("stall_repro: SKIP: card data is absent");
            return;
        }
        Err(e) => panic!("{e:?}"),
    };
    for commander in [true, false] {
        for autopay in [false, true] {
            let mut pols: [Fixed; fixed::N] = core::array::from_fn(|_| {
                if commander {
                    Fixed::commander()
                } else {
                    Fixed::plain()
                }
            });
            let p = fixed::play(&c, 5, autopay, &mut pols, &mut |_, _, _| {});
            println!(
                "commander={commander} autopay={autopay} seed 5: turn {}, capped {}",
                p.turn, p.capped
            );
            assert!(p.turn > 1, "the game played its turns");
        }
    }
}
