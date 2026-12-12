//! The `GET` of `prop::PARTY` (CR 700.8): the size of a seat's party, 0 to 4,
//! read through `gx_view::chars::party::size`, the one reader the layer path
//! shares. The operand is a seat, as `LIFE`'s is; a seat that does not exist or
//! has left the game reads nothing (CR 800.4a).

use super::{Exec, ExecError, derive_err, seats};
use gx_state::event::EmitStore;
use gx_view::derive::{Buffer, Source, ViewId};

impl Exec<'_> {
    /// `GET` of `PARTY` for the seat `v` names (CR 700.8a-c).
    pub(super) fn party_of<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        v: u32,
        pc: u16,
    ) -> Result<Option<u32>, ExecError>
    where
        G::Derived: Buffer,
    {
        let Some(seat) = usize::try_from(v)
            .ok()
            .filter(|&s| s < seats(g))
            .and_then(|s| u8::try_from(s).ok())
        else {
            return Ok(None);
        };
        self.work
            .derive
            .pull(&*g, d, ViewId::Chars)
            .map_err(derive_err(pc))?;
        let (prog, facts) = (self.work.derive.prog, g.facts());
        Ok(Some(u32::from(gx_view::chars::party::size(
            prog,
            &facts,
            &d.view(),
            seat,
        ))))
    }
}
