//! The `GET` of `prop::MORE_VOTES` (CR 701.38d): the votes that a seat has beyond the first in one vote, the
//! sum of the [`ADDITIONAL_VOTE`] rules about its player, however many there are.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Exec, ExecError, derive_err, seats};
use crate::control::player_rules::each_of;
use gx_prog::op::Opcode;
use gx_prog::player_rule::kind::ADDITIONAL_VOTE;
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source, ViewId};

/// The most votes that all players together cast for one object: what `gx-compile`'s count of the votes for
/// objects has room for.
const MOST: usize = 31;

impl Exec<'_> {
    /// `GET` of `MORE_VOTES` for the seat `v`: all of them, or with `must` those it has to cast.
    pub(super) fn more_votes<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (v, must): (u32, bool),
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        // Engine point (CR 701.38d): wrong, each player votes once.
        if gx_state::mutant::on("additional-vote-unread") {
            return Ok(Some(0));
        }
        let chars = ViewId::Chars;
        (self.work.derive.pull(&*g, d, chars)).map_err(derive_err(pc))?;
        let (prog, view) = (self.work.derive.prog, d.view());
        let (mut n, mut all) = (0u32, 0usize);
        for seat in 0..seats(g) {
            each_of(prog, g, &view, (seat as u8, ADDITIONAL_VOTE), |r| {
                all += 1;
                // Engine points (CR 701.38d): wrong, every further vote is one the player has to cast, or may
                // leave uncast; one such rule counts, however many there are.
                let optional = (r.n != 0 && !gx_state::mutant::on("additional-vote-is-forced"))
                    || gx_state::mutant::on("additional-vote-is-optional");
                let once = gx_state::mutant::on("additional-vote-counts-once") && n != 0;
                if seat as u32 == v && !(optional && must) && !once {
                    n += 1;
                }
            });
        }
        // A count of more votes than there is room for would start again from none.
        if all != 0 && all + seats(g) > MOST {
            return Err(ExecError::Unsupported(Opcode::Get));
        }
        Ok(Some(n))
    }
}
