//! `gx-compile::cda`: type, colour, size and ability changes (CR 604.3, 613.1d, 613.1e, 613.1f, 613.4a, 613.4b) as layer parts.
//!
//! The walk has a part for each change (`gx-view` `ce::part::Op`: `AddTypes`,
//! `SetTypes`, `AddSubtypes`, `SetSubtypes`, `AddColors`, `SetColors`,
//! `RemoveAll`, `SetPt`), but this crate's [`crate::statics::Op`] has none
//! and [`part`] has no subtype table, so every change refuses, by the part
//! it would be, to size each missing piece in the census:
//!
//! | Change | Refusal | Layer it lowers to |
//! |---|---|---|
//! | add or set card types | `engine:cda types` | 4 |
//! | creature types | `engine:cda creature types` | 4 (needs the subtype table) |
//! | colours | `engine:cda colours` | 5 |
//! | base size | `engine:cda size` | 7b, or 7a for a CDA (CR 613.4a, 613.4b) |
//! | lose all abilities | `engine:cda abilities` | 6 |
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use crate::statics::{PartRow, Scope};
use gx_ir::cda::{Cda, CdaChange};

/// Compiles a change `x` of a static or an effect whose scope is `sc` into
/// one part row; refused by the part it would be (see the module's table).
pub fn part(x: &Cda, sc: &Scope) -> Result<PartRow, Refusal> {
    let _ = sc;
    Err(match x.change {
        CdaChange::AddTypes(_) | CdaChange::SetTypes(_) => "engine:cda types",
        CdaChange::CreatureTypes { .. } => "engine:cda creature types",
        CdaChange::Colors { .. } => "engine:cda colours",
        CdaChange::SetBasePt(..) | CdaChange::SetPower(_) | CdaChange::SetToughness(_) => {
            "engine:cda size"
        }
        CdaChange::LoseAllAbilities => "engine:cda abilities",
    }
    .into())
}
