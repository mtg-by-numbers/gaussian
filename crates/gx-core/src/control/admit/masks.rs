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

/// The mask that the spell of face `face` of `card`, or of the face-down profile `down`, pays: what
/// it is by its entry, on the stack or as it would be there (CR 601.3e, 613.1), else by what is
/// printed (CR 708.2a, 712.8c, 716.3a, 702.73a).
pub(super) fn mask_of(
    prog: &dyn Program,
    (card, face): (u16, u8),
    down: Option<u8>,
    entry: Option<&ChEntry>,
) -> Result<u128, StepError> {
    let list = prog.mana_subtypes();
    if let Some(profile) = down.filter(|_| entry.is_none()) {
        let types = prog.face_down(profile).types;
        return Ok(
            mask_for(Some(types), None, &[], false, prog) | prop::bits(list, prop::Props::DOWN)
        );
    }
    let printed = prog.face(card, face);
    let (types, subs, all_creature) = match entry {
        Some(e) => (
            gx_view::chars::types(e),
            gx_view::chars::subtypes(prog, e),
            e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0,
        ),
        None => (
            printed.types,
            gx_prog::filter::object_subtypes(prog.subtypes(card, face)),
            printed.keywords & gx_view::chars::kw::CHANGELING != 0,
        ),
    };
    Ok(typed_bits(prog, types, &subs, all_creature, false)?
        | mask_for(Some(types), None, &subs, all_creature, prog)
        | prop::spell_bits(list, entry, &printed))
}

/// The mask the spell in slot row `s` pays ([`cast_mask`] without the context,
/// `entry` its `chars` entry if it has one): the harness reads it too.
pub fn spell_mask(
    prog: &dyn Program,
    s: &Slot,
    entry: Option<&ChEntry>,
) -> Result<u128, StepError> {
    let down = s.status & gx_state::zone::status::FACE_DOWN != 0
        || s.cast_as == gx_state::event::emit::cast_as::FACE_DOWN;
    mask_of(prog, (s.card, s.face), down.then_some(s.down), entry)
}
