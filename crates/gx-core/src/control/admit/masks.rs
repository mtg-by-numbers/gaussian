//! The payment masks of a spell and of an ability, without a context: the one rule
//! of the listing ([`super::cast_mask`], [`super::source_mask`]) and of a harness
//! that plans a payment (CR 106.6, 702.73a, 708.2a).

use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::ChEntry;
use gx_view::derive::Program;

use super::{StepError, mask_for, mask_with, prop, typed_bits, typed_source};

/// The mask an ability of the object whose `chars` entry is `e` pays
/// ([`source_mask`] without the context): the harness reads it too.
pub fn ability_mask(prog: &dyn Program, e: &ChEntry, on_bf: bool) -> Result<u128, StepError> {
    let all_creature = e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0;
    let subs = gx_view::chars::subtypes(prog, e);
    let types = gx_view::chars::types(e);
    let typed = typed_source(prog, types, &subs, all_creature, on_bf)?;
    Ok(typed
        | mask_with(
            None,
            Some(types),
            on_bf,
            &subs,
            prog.mana_subtypes(),
            all_creature,
            Some(prog),
        ))
}

/// The mask the spell in slot row `s` pays ([`cast_mask`] without the context,
/// `entry` its `chars` entry if it has one): the harness reads it too.
pub fn spell_mask(
    prog: &dyn Program,
    s: &Slot,
    entry: Option<&ChEntry>,
) -> Result<u128, StepError> {
    if s.status & gx_state::zone::status::FACE_DOWN != 0
        || s.cast_as == gx_state::event::emit::cast_as::FACE_DOWN
    {
        return Ok(
            mask_for(Some(prog.face_down(s.down).types), None, &[], false, prog)
                | prop::bits(prog.mana_subtypes(), prop::Props::DOWN),
        );
    }
    let printed = prog.face(s.card, s.face);
    let subs = prog.subtypes(s.card, s.face);
    let all_creature = if let Some(e) = entry {
        e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0
    } else {
        printed.keywords & gx_view::chars::kw::CHANGELING != 0
    };
    Ok(typed_bits(prog, printed.types, &subs, all_creature, false)?
        | mask_for(Some(printed.types), None, &subs, all_creature, prog)
        | prop::spell_bits(prog.mana_subtypes(), entry, &printed))
}
