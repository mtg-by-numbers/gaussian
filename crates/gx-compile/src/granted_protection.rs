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
use crate::mech::{
    PROTECTED_BY_CHOSEN, PROTECTED_BY_FILTER, PROTECTED_FROM_EVERYTHING, contextual,
};
use gx_ir::filter::Filter;
use gx_ir::keyword::{KeptAuras, Keyword};
use gx_prog::filter::keeps;

/// Where the filter id rides: `gx_view::chars::PROTECTION_ID_ARG`.
pub const ID_ARG: u32 = 56;

/// The `AddKeywords` argument that grants protection from quality `q` from a
/// resolving effect (CR 702.16a): a quality that reads an entry choice refuses,
/// because a resolving spell's choice does not stay live in `links`.
pub fn bits(q: &Filter, st: &Subtypes) -> Result<u64, Refusal> {
    bits_with(q, st, false, keeps::NONE)
}

/// The `AddKeywords` argument that grants protection from quality `q` from a
/// static ability (CR 702.16a, 607.2d, 613.1f): `Filter::ChosenColour` sets
/// `PROTECTED_BY_CHOSEN` inline (layer 6 resolves the granting permanent's
/// colour mark to a WUBRG bit), and a filtered quality reading the granting
/// permanent's entry choice sets both `PROTECTED_BY_FILTER` and
/// `PROTECTED_BY_CHOSEN` alongside its filter id.
pub fn static_bits(q: &Filter, st: &Subtypes) -> Result<u64, Refusal> {
    bits_with(q, st, true, keeps::NONE)
}

/// [`static_bits`] of an Aura's grant that does not remove the Auras `kept` (CR 702.16n). A colour
/// takes a filter id too, so the grant stays apart from any other protection from it.
pub fn keeping_bits(q: &Filter, kept: KeptAuras, st: &Subtypes) -> Result<u64, Refusal> {
    let kept = match kept {
        // Wrong compile (scenario mutant): the effect removes the Aura it comes from.
        _ if crate::toggle::on("protection-removes-its-own-aura") => keeps::NONE,
        KeptAuras::Granter => keeps::GRANTER,
        KeptAuras::All => keeps::AURAS,
    };
    bits_with(q, st, true, kept)
}

/// The `AddKeywords` argument that grants protection from each colour outside the colour identity of the
/// commanders of who controls the granting permanent (CR 702.16a, 903.4): the chosen flag with no filter and
/// the id [`keeps::OUTSIDE_IDENTITY`], for which layer 6 reads that identity.
pub fn outside_identity() -> u64 {
    let base = keyword_bit(Keyword::ProtectionOutsideIdentity);
    base | u64::from(PROTECTED_BY_CHOSEN) << crate::layout::PROTECTION_ARG
        | u64::from(keeps::OUTSIDE_IDENTITY) << ID_ARG
}

fn bits_with(q: &Filter, st: &Subtypes, allow_chosen: bool, kept: u8) -> Result<u64, Refusal> {
    let compiled = compile_with(q, Site::Other, st, fills::CHOICE)?;
    let base = keyword_bit(Keyword::ProtectionFrom(Box::new(q.clone())));
    let at = crate::layout::PROTECTION_ARG;
    if compiled == gx_prog::filter::Filter::ANY && kept == keeps::NONE {
        return Ok(base | u64::from(PROTECTED_FROM_EVERYTHING) << at);
    }
    // A chosen name (CR 201.4) is not among the marks a grant hands on.
    if contextual(&compiled)
        || compiled.reads_chosen_name()
        || (!allow_chosen && compiled.reads_chosen())
        || (compiled.reads_chosen() && compiled.is_of_opponents())
    {
        return Err("engine:granted protection quality".to_owned());
    }
    if matches!(q, Filter::ChosenColour) && kept == keeps::NONE {
        return Ok(base | u64::from(PROTECTED_BY_CHOSEN) << at);
    }
    let id = st.granted_protection(compiled, kept)?;
    let mut flags = PROTECTED_BY_FILTER;
    // CR 702.16k: "each of your opponents" are the players named as it is given, as a choice is.
    if compiled.reads_chosen() || compiled.is_of_opponents() {
        flags |= PROTECTED_BY_CHOSEN;
    }
    Ok(base | u64::from(flags) << at | u64::from(id) << ID_ARG)
}
