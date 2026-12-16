//! `gx-core::target::source_face`: the characteristics a card about to be cast
//! is judged by as the source of its own targets (CR 406.3a, 601.2c, 708.4).
//!
//! Design: [05-cast-resolve.md, "Cast during resolution"](../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d06_layers::ChEntry;
use gx_view::chars;
use gx_view::derive::Buffer;

use crate::control::{Ctx, GameStore};

/// The `chars` entry of slot `si` as a spell's source: `None` for a card
/// exiled face down that is played face up, whose face-down entry (colourless,
/// no types) is not the spell it becomes as it is cast (CR 406.3a), so the
/// caller reads the printed face, as the target stage reads the spell on the
/// stack. A card cast face down (CR 708.4) keeps its entry.
pub(super) fn entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> Option<ChEntry> {
    use gx_state::event::emit::cast_as;
    use gx_state::zone::{self, status};
    let n = cx.g.regions().n;
    let up = cx.g.regions().slots.get(si).is_some_and(|s| {
        s.status & status::FACE_DOWN != 0
            && s.zone == zone::exile(n)
            && s.cast_as != cast_as::FACE_DOWN
    }) && !gx_state::mutant::on("cast-source-reads-face-down");
    if up {
        return None;
    }
    chars::get(&cx.d.view(), si)
}
