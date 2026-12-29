//! "Enchant creature you control", "enchant artifact an opponent controls"
//! (`Keyword::Enchant` with a controller, CR 702.5a, 303.4a): the Aura
//! compiles, its spell target carries the controller test, and the row
//! carries who must control its host (`Mech::enchant_controller`), which
//! the attachment check reads (CR 704.5m). A relation to a target player has
//! no host test and keeps `engine:enchant filter`.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::layout::types::CREATURE;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::filter::{CardType, Relation};
use gx_ir::keyword::{Hosts, Keyword};
use gx_prog::filter::patch;
use gx_prog::spell::enchant;

fn aura(controller: Option<Relation>) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        subtypes: vec!["Aura".into()],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Keyword(Keyword::Enchant(Hosts {
            types: CREATURE,
            controller,
        }))],
        ..Card::default()
    }
}

#[test]
fn enchant_creature_you_control_compiles_with_its_host_test() {
    let row = layout::compile(&aura(Some(Relation::You)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant, CREATURE);
    assert_eq!(row.mech.enchant_controller, enchant::YOU);
    let t = &row.targets[0];
    assert_eq!(t.types, CREATURE);
    assert_eq!(t.filter.clauses[0].patch, patch::CTRL_EQ);
}

#[test]
fn enchant_a_creature_an_opponent_controls_compiles() {
    let row =
        layout::compile(&aura(Some(Relation::Opponent)), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::OPPONENT);
    assert_eq!(row.targets[0].filter.clauses[0].patch, patch::CTRL_NE);
}

#[test]
fn enchant_creature_has_no_host_controller() {
    let row = layout::compile(&aura(None), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::ANY);
}

#[test]
fn enchant_a_target_players_creature_still_refuses() {
    assert_eq!(
        layout::compile(&aura(Some(Relation::TargetPlayer(0))), &Subtypes::default()).err(),
        Some("engine:enchant filter".to_owned())
    );
}

fn player_aura(r: Option<Relation>) -> Card {
    Card {
        abilities: vec![Ability::Keyword(Keyword::EnchantPlayer(r))],
        ..aura(None)
    }
}

/// CR 702.5d, 303.4a: "enchant player" is an Aura whose one spell target is any
/// player and which may be attached only to a player.
#[test]
fn enchant_player_targets_any_player_and_marks_the_row() {
    let row = layout::compile(&player_aura(None), &Subtypes::default()).expect("compiles");
    assert_eq!(row.mech.enchant, 0x8000, "ENCHANT_PLAYER");
    assert_eq!(row.mech.enchant_controller, enchant::ANY);
    let [t] = row.targets.as_slice() else {
        panic!("one target");
    };
    assert!(t.players);
    assert_eq!(t.zones, 0, "a player-only target names no zone");
    assert_eq!(t.types & gx_prog::spell::Target::OPPONENTS, 0);
}

/// CR 303.4a: "enchant opponent" may not target its own controller.
#[test]
fn enchant_opponent_targets_only_opponents() {
    let row = layout::compile(&player_aura(Some(Relation::Opponent)), &Subtypes::default())
        .expect("compiles");
    assert_eq!(row.mech.enchant_controller, enchant::OPPONENT);
    assert_ne!(row.targets[0].types & gx_prog::spell::Target::OPPONENTS, 0);
    assert_eq!(row.targets[0].seats(0b1111, 1), 0b1101);
}

#[test]
fn enchant_player_on_a_non_aura_refuses() {
    let mut c = player_aura(None);
    c.subtypes.clear();
    assert_eq!(
        layout::compile(&c, &Subtypes::default()).err(),
        Some("engine:enchant filter".to_owned())
    );
}

/// "A creature enchanted player controls" (CR 303.4, 701.3a, 109.5): the
/// controller test is the seat the source is attached to, read from a player
/// host, and nothing matches an object host or none.
#[test]
fn enchanted_player_controls_compiles_to_the_hosts_seat() {
    use gx_compile::filter::{Site, compile_with, fills};
    use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, sig};
    let f = compile_with(
        &gx_ir::filter::Filter::Controller(Relation::EnchantedPlayer),
        Site::TriggerSubject,
        &Subtypes::default(),
        fills::TRIGGER,
    )
    .expect("compiles");
    assert!(f.reads_attached());
    assert!(f.atoms.iter().any(|a| a.kind == atom::ENCHANTED_PLAYER));
    let by = |seat: u32| Candidate {
        sig: 1u128 << (sig::CTL + seat),
        ..Candidate::default()
    };
    // `PLAYER_HOST | seat`, incarnation 0 (`gx_state::event::emit::player_host`).
    let on = |attached: u32| FilterCx { attached, ..FilterCx::default() };
    assert!(pf::test(&f, &by(2), &on(0x8002)));
    assert!(!pf::test(&f, &by(1), &on(0x8002)));
    assert!(!pf::test(&f, &by(2), &on(0)));
    // An object host (slot 5, incarnation 1) is no player.
    assert!(!pf::test(&f, &by(2), &on(0x0001_0005)));
}

/// An owner relation to the enchanted player is read only where the site knows the host (CR 303.4, 108.3).
#[test]
fn owned_by_the_enchanted_player_refuses_where_no_host_is_known() {
    use gx_compile::filter::{Site, compile};
    assert_eq!(
        compile(
            &gx_ir::filter::Filter::Owner(Relation::EnchantedPlayer),
            Site::TriggerSubject,
            &Subtypes::default()
        )
        .err(),
        Some("engine:attachment site".to_owned())
    );
}
