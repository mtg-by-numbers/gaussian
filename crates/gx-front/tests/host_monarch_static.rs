//! A static gated on whether its host's controller is the monarch, through the
//! census (`lower::judge`, the path the probe and the bench take): "enchanted
//! creature doesn't untap during its controller's untap step unless that
//! player is the monarch" (CR 726, 502.3, 611.3a). The shape is the release's
//! own JSON; any other player, state or `otherwise` branch still refuses.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::statics::StaticCond;

/// The release's conditional static, with `condition` and `otherwise` open.
fn conditional(condition: &str, otherwise: &str) -> String {
    format!(
        r#"{{"args":{{"condition":{condition},"otherwise":{otherwise},"then":[{{"args":{{"affected":{{"Objects":{{"args":{{"args":{{"kind":"Source"}},"kind":"AttachedTo"}},"kind":"One"}}}},"changes":[{{"args":{{"UntapStep":{{"behavior":"Skip","players":{{"args":{{"args":{{"kind":"Affected"}},"kind":"ControllerOf"}},"kind":"One"}}}}}},"kind":"Rule"}}],"kind":"Ordinary"}},"kind":"Static"}}]}},"kind":"Conditional"}}"#
    )
}

/// `PlayerState` of `player` in `state`.
fn state(player: &str, st: &str) -> String {
    format!(r#"{{"args":{{"player":{player},"state":"{st}"}},"kind":"PlayerState"}}"#)
}

const HOST_CONTROLLER: &str =
    r#"{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"ControllerOf"}"#;

fn not(c: &str) -> String {
    format!(r#"{{"args":{c},"kind":"Not"}}"#)
}

fn face_rec(ability: &str) -> FaceRec {
    let card = format!(
        r#"{{"abilities":[{ability}],"characteristics":{{"card_types":["Enchantment"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":["Aura"],"supertypes":[]}}}}"#
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Binding".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the face, or `None` with no release.
fn judge(ability: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("host_monarch_static: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(ability)))
}

fn cond_of(l: &lower::Lowered) -> Option<StaticCond> {
    match l.card.abilities.last() {
        Some(Ability::Static(s)) => s.cond.clone(),
        other => panic!("not a static: {other:?}"),
    }
}

/// CR 726.2, 611.3a: "unless that player is the monarch" lowers to the
/// host-controller-not-monarch condition; the bare test lowers to the other.
#[test]
fn the_hosts_controller_monarch_static_judges() {
    let neg = conditional(&not(&state(HOST_CONTROLLER, "Monarch")), "[]");
    let Some(r) = judge(&neg) else {
        return;
    };
    let l = r.expect("the host-monarch static lowers through the census");
    assert_eq!(cond_of(&l), Some(StaticCond::HostControllerNotMonarch));
    let pos = conditional(&state(HOST_CONTROLLER, "Monarch"), "[]");
    let l = judge(&pos).expect("release").expect("lowers");
    assert_eq!(cond_of(&l), Some(StaticCond::HostControllerIsMonarch));
}

/// CR 611.3a: "as long as you're the monarch" asks the static's own controller, not the host's.
#[test]
fn the_controllers_monarch_static_judges() {
    let yours = state(r#"{"kind":"AbilityController"}"#, "Monarch");
    let Some(r) = judge(&conditional(&yours, "[]")) else {
        return;
    };
    let l = r.expect("the monarch static lowers through the census");
    assert_eq!(cond_of(&l), Some(StaticCond::YouAreMonarch));
    let l = judge(&conditional(&not(&yours), "[]")).expect("release").expect("lowers");
    assert_eq!(cond_of(&l), Some(StaticCond::Not(Box::new(StaticCond::YouAreMonarch))));
}

/// Another state and an `otherwise` branch each still refuse.
#[test]
fn other_player_state_shapes_still_refuse() {
    let cases = [
        conditional(&state(HOST_CONTROLLER, "CitysBlessing"), "[]"),
        conditional(&state(HOST_CONTROLLER, "Monarch"), r#"[{"kind":"Static"}]"#),
    ];
    for c in cases {
        let Some(r) = judge(&c) else {
            return;
        };
        assert!(r.is_err(), "{c}");
    }
}
