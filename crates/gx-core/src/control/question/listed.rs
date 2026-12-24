//! `gx-core::control::question::play`: a play that is not begun yet, read into a question for
//! the payment judge (CR 601.2f to 601.2h, 602.2b, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, activate, cast};
use super::{Asked, Skip, begin, finish, from_yard};
use crate::legal::operand::{Action, decode};

/// The payment of the cast or activation `code` as a question, its cost paid the `way`-th way
/// (a cost choice has two).
pub fn play<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    code: u32,
    way: u8,
) -> Result<Asked, Skip> {
    let mut a = Asked::new();
    begin(cx, seat, &mut a)?;
    let play = decode(code);
    a.fresh = !matches!(play, Action::Cast { slot, .. } if from_yard(cx, slot));
    match play {
        Action::Cast {
            slot,
            face,
            mode: 0,
        } => {
            cast::question::listed(cx, seat, (slot, face, way), &mut a)?;
            finish(cx, seat, None, &mut a)?;
            a.cast(slot);
        }
        Action::Cast { slot, face, mode } if way == 0 => {
            cast::question::other(cx, seat, (slot, face, mode), &mut a)?;
            finish(cx, seat, None, &mut a)?;
            a.cast(slot);
        }
        Action::Activate { slot, ability } if way == 0 => {
            activate::question_listed::listed(cx, seat, (slot, ability), &mut a)?;
            finish(cx, seat, None, &mut a)?;
        }
        _ => return Err(Skip::NoPlay),
    }
    Ok(a)
}

impl Asked {
    /// Sets the total, and the restricted mana it admits.
    pub(in crate::control) fn set_total(&mut self, total: gx_prog::spell::Pips, admit: u128) {
        (self.q.total, self.q.admit) = (total, admit);
    }

    /// The card in `slot` is on the stack while its cost is paid (CR 601.2a): it pays for nothing.
    fn cast(&mut self, slot: u16) {
        let Some(i) = self.slots().iter().position(|&s| s == slot) else {
            return;
        };
        let me = 1u32 << (i & 31);
        for u in &mut self.uses {
            u.takes.iter_mut().for_each(|t| t.from &= !me);
            if usize::from(u.obj) == i {
                u.most = 0;
            }
        }
        self.own.iter_mut().for_each(|t| t.from &= !me);
        self.q.delve &= !me;
    }
}
