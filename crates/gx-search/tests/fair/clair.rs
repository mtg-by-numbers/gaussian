//! The clairvoyant sights (`gx_search::clair`) over the fair roots: the
//! masked sight is the honest redeal byte for byte, `Hands` keeps every hand
//! and redeals the rest, `Peek` deals nothing.

use gx_search::clair::{Sight, redeal};
use gx_search::determinise::{Redeal, world_seed};
use gx_state::play::fork as fk;
use gx_state::zone::{self, ZoneKind};

use super::roots::{Dv, Fixture, N, St};

/// Every root and seat: (worlds, hidden non-hand slots that changed card
/// under `Hands`).
pub fn sights(fx: &Fixture) -> (u32, u32) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut h, mut hd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut honest = Redeal::new();
    let (mut masked, mut hands, mut peek) = (
        redeal(Sight::Masked),
        redeal(Sight::Hands),
        redeal(Sight::Peek),
    );
    let (mut worlds, mut moved) = (0, 0);
    for r in &fx.roots {
        for s in 0..N as u8 {
            let ws = world_seed(0xc1a1_5eed, u32::from(s));
            let a = honest.world(&r.g, &r.d, &mut g, &mut d, s, ws);
            let b = masked.world(&r.g, &r.d, &mut h, &mut hd, s, ws);
            assert_eq!(a, b, "{} s={s}: the masked sight's deal", r.label);
            if a.is_ok() {
                assert!(fk::live_eq(&g, &h), "{} s={s}: masked world", r.label);
            }
            // Peek: every slot is the root's; only the generator moved.
            peek.world(&r.g, &r.d, &mut g, &mut d, s, ws)
                .expect("peek deals nothing, so refuses nothing");
            assert_eq!(&g.slots[..], &r.g.slots[..], "{} s={s}: peek", r.label);
            assert!(
                g.links
                    .iter()
                    .zip(r.g.links.iter())
                    .all(|(a, b)| a.value == b.value),
                "{} s={s}: peek links",
                r.label
            );
            // Hands: hands keep their cards, other hidden slots keep their
            // owner's multiset.
            if hands.world(&r.g, &r.d, &mut g, &mut d, s, ws).is_err() {
                continue;
            }
            worlds += 1;
            let mut was: Vec<(u8, u16)> = Vec::new();
            let mut now: Vec<(u8, u16)> = Vec::new();
            for (i, (x, y)) in r.g.slots.iter().zip(g.slots.iter()).enumerate() {
                if matches!(zone::kind(x.zone, N), ZoneKind::Hand) {
                    assert_eq!(x, y, "{} s={s}: hand slot {i}", r.label);
                } else if gx_view::seat_view::hidden(x, s, N) {
                    was.push((x.owner(), x.card));
                    now.push((y.owner(), y.card));
                    moved += u32::from(x.card != y.card);
                } else {
                    assert_eq!(x, y, "{} s={s}: seen slot {i}", r.label);
                }
            }
            was.sort_unstable();
            now.sort_unstable();
            assert_eq!(was, now, "{} s={s}: hidden multiset", r.label);
        }
    }
    (worlds, moved)
}
