//! One seat's public numbers ([`SeatView::seat_facts`]).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("The seat
//! view an encoder reads"): life, counters, mana pool and zone sizes are
//! public to every seat; commander numbers come from the store rows.

use gx_state::event::emit::commander as cmd;
use gx_state::event::mana;
use gx_state::zone;

use super::{SeatFacts, SeatView};

impl SeatView<'_> {
    /// The public numbers of the seat at relative position `r`.
    pub fn seat_facts(&self, r: u8) -> SeatFacts {
        let s = usize::from(self.abs(r));
        let n = self.b.n;
        let len = |z: u8| self.b.zone(z).len() as u16;
        let mut f = SeatFacts {
            rel: r,
            left: self.b.seat_fields[4] & (1 << (s & 7)) != 0,
            hand: len(zone::hand(s)),
            library: len(zone::library(s)),
            graveyard: len(zone::graveyard(s)),
            ..SeatFacts::default()
        };
        if let Some(x) = self.b.seat(s) {
            f.life = x.life;
            f.poison = x.poison;
            f.rad = x.rad;
            f.energy = x.energy;
            f.designations = x.designations;
            f.lands_played = x.lands_played;
            for i in 0..mana::CELLS {
                let c = mana::cell(&x.mana_pool, i);
                let k = mana::count(c);
                match f.mana.get_mut(usize::from(mana::ty(mana::key_of(c)))) {
                    Some(m) => *m = m.saturating_add(k),
                    None => f.mana_other = f.mana_other.saturating_add(k),
                }
            }
        }
        let n2 = 2 * n;
        f.commander_damage = self
            .b
            .cmd_damage
            .get(s * n2..(s + 1) * n2)
            .and_then(|c| c.iter().copied().max())
            .unwrap_or(0);
        f.commander_casts = self
            .b
            .seat(s)
            .map(|x| (0..2).map(|k| cmd::casts(x, k)).max().unwrap_or(0))
            .unwrap_or(0);
        f
    }
}
