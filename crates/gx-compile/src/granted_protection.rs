//! `gx-compile::granted_protection`: a layer-6 grant of protection from a
//! quality that is not a colour (CR 702.16a, 702.16j, 613.1f).
//!
//! A granted colour rides in the part's colours byte (`layout::granted_bits`).
//! A quality a mask cannot hold is compiled to a filter in the program's
//! table ([`Subtypes::granted_protection`], `Program::granted_protection_filter`)
//! and its id rides in the part's `arg` bits 56 to 63, with the filtered flag
//! in the colours byte. Layer 6 records the id for each object the part
//! reaches; `chars::protect` tests it on the cold path.
//!
//! The id byte is the one ward and toxic grants use. A static or an effect
//! makes one `AddKeywords` part for each keyword it grants, so a part never
//! grants protection from a quality and another valued keyword; the reader
//! (`chars::granted_filter_id`) takes an id only from a part that grants
//! protection and carries the filtered flag.
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) "Granted abilities";
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes, compile_with, fills};
use crate::layout::keyword_bit;
use crate::mech::{PROTECTED_BY_FILTER, PROTECTED_FROM_EVERYTHING, contextual};
use gx_ir::filter::Filter;
use gx_ir::keyword::Keyword;

/// Where the filter id rides: `gx_view::chars::PROTECTION_ID_ARG`.
pub const ID_ARG: u32 = 56;

/// The `AddKeywords` argument that grants protection from quality `q`
/// (CR 702.16a). A quality that matches every object is protection from
/// everything (CR 702.16j, no filter). One whose atoms read the source, an
/// attachment or the event group, or the entry choice of the granting object
/// (a granted quality is read in the protected permanent's own context), refuses
/// `engine:granted protection quality`.
pub fn bits(q: &Filter, st: &Subtypes) -> Result<u64, Refusal> {
    let compiled = compile_with(q, Site::Other, st, fills::CHOICE)?;
    let base = keyword_bit(Keyword::ProtectionFrom(Box::new(q.clone())));
    let at = crate::layout::PROTECTION_ARG;
    if compiled == gx_prog::filter::Filter::ANY {
        return Ok(base | u64::from(PROTECTED_FROM_EVERYTHING) << at);
    }
    if contextual(&compiled) || compiled.reads_chosen() {
        return Err("engine:granted protection quality".to_owned());
    }
    let id = st.granted_protection(compiled)?;
    Ok(base | u64::from(PROTECTED_BY_FILTER) << at | u64::from(id) << ID_ARG)
}
