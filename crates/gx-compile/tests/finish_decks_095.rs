//! Cards that finish a deck list (#5152), by Oracle id from the release: each
//! lowers and compiles as a whole.

gx_alloc::install!();

use gx_front::{lower, ogram};

fn lowered(id: &str) -> gx_ir::card::Card {
    let dir = ogram::default_dir().expect(ogram::ABSENT);
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let (cards, verdicts) = lower::cached_with_verdicts_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == id)
        .unwrap_or_else(|| panic!("{id} lowers: {:?}", verdicts.get(id)));
    l.card.clone()
}

fn compiles(id: &str) -> Result<(), String> {
    gx_compile::layout::compile(&lowered(id), &gx_compile::filter::Subtypes::default()).map(drop)
}

/// CR 603.2: damage to a player who controls more lands than you, tested at the event.
#[test]
fn damage_to_a_player_with_more_lands_compiles() {
    assert_eq!(compiles("ac8cf699-f67b-44da-bb79-eb95cfc0026d"), Ok(()));
}

/// The test is the event player's count against the controller's, at the event.
#[test]
fn the_row_compares_the_players_lands_with_the_controllers() {
    use gx_ir::ability::Ability;
    use gx_prog::spell::cond;
    let st = gx_compile::filter::Subtypes::default();
    let card = lowered("ac8cf699-f67b-44da-bb79-eb95cfc0026d");
    let (event, body) = card
        .abilities
        .iter()
        .find_map(|a| match a {
            Ability::Triggered { event, body } => Some((event, body)),
            _ => None,
        })
        .expect("the trigger");
    let row = gx_compile::layout::trigger_row(event, body, &st).expect("the row compiles");
    assert_eq!((row.cond.kind, row.cond.cmp), (cond::COUNT_VS_EVENT, gx_prog::filter::cmp::GT));
}

/// CR 608.2h, 508.6: how many of the attackers attack, or attacked, you is no count over the
/// battlefield, which forgets an attacker that left before the ability resolved.
#[test]
fn attackers_of_you_counted_over_the_battlefield_refuse() {
    for id in [
        "2ef0961a-0543-4371-8c2a-333881b735e5",
        "ac675899-25bb-4f06-9c8c-bf188024495f",
        "c6639b52-b51d-46e7-a83c-c4621b1cecaa",
        "cbcb6d9a-6ae5-4bcd-8013-2b657553764a",
    ] {
        let got = compiles(id).expect_err(id);
        assert!(got.contains("attackers of you counted after they left"), "{id}: {got}");
    }
}

/// CR 615.1, 611.3a, 508.1k, 608.2g, 401.4: conditional prevention and exile-cast-bottom (list 098).
#[test]
fn conditional_prevention_and_exile_cast_bottom_compiles() {
    assert_eq!(compiles("4884ad6c-2290-44fc-ab9e-6e6b75b2d69a"), Ok(()));
}

/// CR 508.1d, 611.2a: a creature attack requirement on a target player's next turn.
#[test]
fn a_must_attack_on_the_targets_next_turn_compiles() {
    assert_eq!(compiles("7340dbcb-4b26-4038-be8c-a89e76294221"), Ok(()));
}
