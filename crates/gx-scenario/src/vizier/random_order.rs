//! `gx-scenario::vizier::random_order`: libraries a case's game shuffled or
//! put in a random order (CR 701.24a, 401.4;
//! [docs/compliance.md](../../../../docs/compliance.md#driving)).

/// The cases of the corpus whose expected result states the whole order of a
/// library after their game randomised it. The order is the one
/// `sha256_case_id_v1` drew, which the adapter cannot reproduce: a match is
/// luck and a mismatch is no fault. They are listed by id because the adapter
/// never sees an expected result. A case that states only the order of a
/// library no draw touched is comparable and does not belong here.
const PINNED: &[&str] = &[
    "foundation.effects.hideaway_inspect_four",
    "foundation.effects.hideaway_linked_return",
    "foundation.effects.inspected_library_hand_accept",
    "foundation.library_movement.observed_filter_optional_reveal",
    "foundation.library_movement.observed_window_random_bottom",
    "foundation.library_movement.spell_moves_two_tapped",
];

/// Whether case `id` states an order only the corpus's generator decides.
pub(super) fn pinned(id: &str) -> bool {
    PINNED.contains(&id)
}

/// An observation with its facts in sorted order and each library's object
/// list sorted too: most cases say only that a card is in the library, so the
/// order a draw gave it is not compared. The cases that do say are [`PINNED`].
pub(super) fn canon(obs: &str) -> Vec<String> {
    let mut lines: Vec<String> = obs
        .lines()
        .map(|l| match l.split_once(".library.objects = [") {
            Some((seat, rest)) => {
                let mut items: Vec<&str> = rest.trim_end_matches("];").split(", ").collect();
                items.sort_unstable();
                format!("{seat}.library.objects = [{}];", items.join(", "))
            }
            None => l.to_string(),
        })
        .collect();
    lines.sort_unstable();
    lines
}
