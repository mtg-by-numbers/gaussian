//! `gx-prog::filter::cx`: the empty [`FilterCx`] and its `Default`.
//! Its own file so `filter.rs` keeps room (under 750 lines).

use super::{
    FilterCx, MAX_TARGET_REFS, NO_CHOSEN_COLOUR, NO_CHOSEN_PLAYER, NO_CHOSEN_QUALITY, NO_DEFENDING,
    NO_EVENT_PLAYER, NO_PROTECTOR, NO_TARGET_SEAT,
};

impl FilterCx {
    /// The context with no controller, no source and no choice: what a filter
    /// with only signature tests needs.
    pub const EMPTY: Self = Self {
        controller: 0,
        source: 0,
        origin: 0,
        attached: 0,
        source_card: 0,
        chosen_type: 0,
        chosen_colour: NO_CHOSEN_COLOUR,
        chosen_card_type: NO_CHOSEN_QUALITY,
        chosen_parity: NO_CHOSEN_QUALITY,
        chosen_object: None,
        chosen_player: NO_CHOSEN_PLAYER,
        chosen_name: 0,
        protector: NO_PROTECTOR,
        x: 0,
        x1: 0,
        targets: [0; MAX_TARGET_REFS],
        names: [0; MAX_TARGET_REFS],
        sigs: [0; MAX_TARGET_REFS],
        target_seats: [NO_TARGET_SEAT; MAX_TARGET_REFS],
        target_hosts: [0; MAX_TARGET_REFS],
        mark: 0,
        defending: NO_DEFENDING,
        event_player: NO_EVENT_PLAYER,
        seats: 0,
        meld_name: 0,
        source_name: 0,
        event_object: 0,
        host: super::host_ref::HostRef::EMPTY,
        event_ref: super::host_ref::HostRef::EMPTY,
        source_ref: super::host_ref::HostRef::EMPTY,
        common_colours: 0,
        proposed_spell: false,
        target_battlefield: false,
    };
}

impl Default for FilterCx {
    fn default() -> Self {
        Self::EMPTY
    }
}
