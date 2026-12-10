//! The compliance-corpus observation writer (docs/compliance.md): every
//! required fact printed, absent facts left out.

gx_alloc::install!();

use gx_oracle::vizier::obs::{ManaUnit, Object, Obs, Player};

fn tiny() -> Obs {
    Obs {
        labels: vec!["A".into()],
        players: vec![Player {
            life: 20,
            participation: "playing",
            hand: vec!["z".into(), "y".into()],
            ..Player::default()
        }],
        objects: vec![Object {
            alias: "y".into(),
            zone: "A.hand".into(),
            role: "zone_card",
            controlled_since: -1,
            ..Object::default()
        }],
        phase: "precombat_main",
        step: "none",
        active: Some(0),
        actions: vec!["committed"],
        ..Obs::default()
    }
}

#[test]
fn an_observation_prints_every_required_fact() {
    let text = tiny().render();
    assert!(text.starts_with("observation = 1;\nlegal;\n"));
    for path in [
        "topology.players = [A]",
        "topology.teams = []",
        "A.life = 20",
        "A.participation = playing",
        "A.decision_authority = A",
        "A.outside_game = []",
        "A.attacks_declared = 0",
        "A.library.order = bottom_to_top",
        "A.hand.visibility = owner_only",
        "A.hand.objects = [$y, $z]",
        "battlefield.identity_epoch = 0",
        "ante.objects = []",
        "stack.order = bottom_to_top",
        "$y.owner = A",
        "$y.role = zone_card",
        "$y.components = []",
        "turn.active_player = A",
        "turn.cleanup_iteration = 0",
        "priority.passed = []",
        "stack.pending_triggers = []",
        "combat.present = false",
        "result.ended = false",
        "action[0].result = committed",
    ] {
        assert!(
            text.contains(&format!("{path};\n")),
            "{path} missing from\n{text}"
        );
    }
    assert!(
        !text.contains("stack.objects = [];\nexile"),
        "the stack zone lists no objects of its own"
    );
    assert!(
        !text.contains("$y.controller"),
        "an absent fact is not printed"
    );
    assert!(!text.contains("$y.name"), "an absent name is not printed");
    assert!(!text.contains("priority.holder"));
}

#[test]
fn object_name_prints_when_present_and_quotes_json() {
    let mut obs = tiny();
    obs.objects[0].name = Some("Name \"A\" \\ B".into());
    let text = obs.render();
    assert!(
        text.contains("$y.name = \"Name \\\"A\\\" \\\\ B\";\n"),
        "{text}"
    );
}

#[test]
fn player_mana_units_and_combat_stage_render_when_present() {
    let mut obs = tiny();
    obs.stage = Some("attackers_declared");
    obs.players[0].mana = vec![
        ManaUnit {
            kind: "red",
            amount: 2,
            snow: false,
            restrictions: Vec::new(),
            riders: Vec::new(),
            expires: "step",
            source: None,
        },
        ManaUnit {
            kind: "colorless",
            amount: 1,
            snow: true,
            restrictions: vec!["spell:b".into(), "spell:a".into()],
            riders: vec!["rider:z".into(), "rider:a".into()],
            expires: "never",
            source: Some("y".into()),
        },
    ];
    let text = obs.render();
    for line in [
        "A.mana[0].kind = red",
        "A.mana[0].amount = 2",
        "A.mana[0].snow = false",
        "A.mana[0].restrictions = []",
        "A.mana[0].riders = []",
        "A.mana[0].expires = step",
        "A.mana[1].kind = colorless",
        "A.mana[1].amount = 1",
        "A.mana[1].snow = true",
        "A.mana[1].restrictions = [\"spell:a\", \"spell:b\"]",
        "A.mana[1].riders = [\"rider:a\", \"rider:z\"]",
        "A.mana[1].expires = never",
        "A.mana[1].source = $y",
        "combat.stage = attackers_declared",
    ] {
        assert!(
            text.contains(&format!("{line};\n")),
            "{line} missing from\n{text}"
        );
    }
    assert!(!text.contains("A.mana[0].source"));
}

#[test]
fn optional_object_and_priority_facts_render_when_present() {
    let mut obs = tiny();
    (obs.active, obs.priority, obs.priority_started_with) = (None, Some(0), Some(0));
    let ob = &mut obs.objects[0];
    ob.definition = Some("portable:token:Sample Token".into());
    ob.face_group = Some(("back", true, "normal"));
    (
        ob.can_be_commander,
        ob.unlimited_copies,
        ob.phased_out,
        ob.loyalty,
    ) = (Some(true), Some(false), true, Some(4));
    let text = obs.render();
    for line in [
        "$y.definition = \"portable:token:Sample Token\"",
        "$y.face = \"back\"",
        "$y.face_down = true",
        "$y.orientation = \"normal\"",
        "$y.can_be_commander = true",
        "$y.unlimited_copies = false",
        "$y.phased_out = true",
        "$y.loyalty = 4",
        "priority.holder = A",
        "priority.started_with = A",
    ] {
        assert!(
            text.contains(&format!("{line};\n")),
            "{line} missing:\n{text}"
        );
    }
    assert!(!text.contains("turn.active_player"));
}
