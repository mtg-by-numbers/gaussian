//! A resolving ability whose one change lets its controller cast one target
//! card from the graveyard this turn lowers to `Effect::PlayGrant`
//! (CR 601.3, 611.2a): the affected player is the ability's controller and
//! the permission names exactly one target card, so the permission has one
//! designated object and both readings of the effect name it (CR 611.2c).
//! A permission for another action, another set of cards or another origin zone is refused.
//! Invented shapes only.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::effect::{Effect, GrantCount, GrantPrice, GrantUntil, PlayGrant};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef};
use gx_ir::rule::Rule;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The permission's arguments: the controller may cast target slot 0 from
/// the graveyard until end of turn.
const PERMISSION: &str = r#"{
    "affected": {"Players": {"args": {"kind": "AbilityController"}, "kind": "One"}},
    "changes": [{
        "args": {"PlayPermission": {
            "action": "CastSpell",
            "cards": {"args": {"args": {"index": 0, "slot": 0}, "kind": "Target"}, "kind": "One"},
            "filter": {"kind": "Any"},
            "origins": ["Graveyard"]
        }},
        "kind": "PlayerRule"
    }],
    "duration": "EndOfTurn",
    "evaluation": "LiveObjects",
    "source": {"kind": "Source"}
}"#;

/// One target: a creature card in the controller's graveyard (CR 601.2c).
const ZOMBIE_CARD: &str = r#"{
    "chooser": null,
    "constraints": [],
    "count": {"Exactly": {"args": 1, "kind": "Constant"}},
    "distribute": null,
    "filter": {
        "args": [
            {"args": "Creature", "kind": "CardType"},
            {"args": "Zombie", "kind": "Subtype"},
            {
                "args": {"Players": {"players": {"args": {"kind": "AbilityController"}, "kind": "One"}, "zone": "Graveyard"}},
                "kind": "InZone"
            }
        ],
        "kind": "AllOf"
    },
    "kind": {"Object": {"kind": "Card", "zones": ["Graveyard"]}},
    "players": null,
    "slot": 0
}"#;

/// A creature with one activated ability: `{T}: <the effect>`.
fn tapper(effect: &str) -> String {
    format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": ["Zombie"],
                "mana_cost": [{{"Generic": 1}}, {{"Color": "Black"}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [{{
                "kind": "Activated",
                "args": {{
                    "announcement": {{"modes": null, "targets": [{ZOMBIE_CARD}]}},
                    "body": {{"instructions": [{{
                        "kind": "Effect",
                        "args": {{"operation": {effect}, "result": 4294967295}}
                    }}]}},
                    "cost": {{"parts": ["TapSymbol"]}},
                    "limits": {{
                        "activators": null,
                        "condition": null,
                        "keyword": null,
                        "modifiers": [],
                        "once": false,
                        "once_each_turn": false,
                        "sorcery": false
                    }},
                    "origin": "Ordinary"
                }}
            }}]
        }}"#
    )
}

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Ossuary Warden".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(card_json),
    }
}

/// The ability's one effect, from the card that holds it.
fn effect_of(card_json: &str) -> Result<Vec<Effect>, String> {
    let card = lower::lower(&face_rec(card_json))?;
    let Ability::Activated { body, .. } = &card.abilities[0] else {
        panic!("the card's one ability is activated");
    };
    Ok(body.effects.clone())
}

/// `CreateContinuousEffect` over `permission`.
fn continuous(permission: &str) -> String {
    format!(r#"{{"kind": "CreateContinuousEffect", "args": {permission}}}"#)
}

/// The permission for this turn to cast the card `card` names at its own cost.
fn grant(card: ObjRef) -> Effect {
    Effect::PlayGrant(Box::new(PlayGrant {
        cards: ObjSet::One(card),
        player: PlayerRef::You,
        until: GrantUntil::EndOfTurn,
        cast_only: true,
        price: GrantPrice::Own,
        spells: Filter::Any,
        cond: None,
        into_exile: false,
        look: false,
        count: GrantCount::Each,
    }))
}

/// `{T}: You may cast target Zombie creature card from your graveyard this
/// turn` lowers to the one permission for the target card (CR 601.3).
#[test]
fn a_cast_permission_for_one_target_lowers() {
    assert_eq!(
        effect_of(&tapper(&continuous(PERMISSION))),
        Ok(vec![grant(ObjRef::Target(0))])
    );
}

/// The same permission read as a snapshot names the same card: one
/// designated object either way (CR 611.2c).
#[test]
fn a_snapshot_reading_of_the_same_permission_lowers_the_same() {
    let snapshot = PERMISSION.replace(r#""LiveObjects""#, r#""Snapshot""#);
    assert_eq!(
        effect_of(&tapper(&continuous(&snapshot))),
        Ok(vec![grant(ObjRef::Target(0))])
    );
}

/// A permission to play the card as a land alone covers land plays and no spell, for no land is
/// cast (CR 305.1, 305.9, 601.3); of some lands only, it is refused.
#[test]
fn a_permission_to_play_lands_covers_no_spell() {
    let play = PERMISSION.replace(r#""action": "CastSpell""#, r#""action": "PlayLand""#);
    let got = effect_of(&tapper(&continuous(&play))).expect("lowers");
    let [Effect::PlayGrant(g)] = got.as_slice() else {
        panic!("one permission: {got:?}");
    };
    assert_eq!((g.cast_only, &g.spells), (false, &Filter::Type(CardType::Land)));
    let some = play.replace(
        r#""filter": {"kind": "Any"},
            "origins""#,
        r#""filter": {"args": "Desert", "kind": "Subtype"},
            "origins""#,
    );
    assert_ne!(some, play);
    let why = effect_of(&tapper(&continuous(&some))).err();
    assert_eq!(why.as_deref(), Some("shape:permission to play named cards"));
}

/// A permission to cast spells from the controller's graveyard this turn
/// lowers to `Effect::TurnRule(Rule::CastFromGraveyard)` with its filter
/// (CR 601.3, 611.2a, 611.2c); another player's graveyard still refuses.
#[test]
fn a_permission_for_the_controllers_graveyard_set_lowers() {
    let any = PERMISSION.replace(
        r#""cards": {"args": {"args": {"index": 0, "slot": 0}, "kind": "Target"}, "kind": "One"}"#,
        r#""cards": {"args": {"filter": {"kind": "Any"}, "kind": "Card", "scope": {"Players": {"players": {"args": {"kind": "Affected"}, "kind": "One"}, "zone": "Graveyard"}}}, "kind": "Zone"}"#,
    );
    assert_eq!(
        effect_of(&tapper(&continuous(&any))),
        Ok(vec![Effect::TurnRule(Rule::CastFromGraveyard(Filter::Any))])
    );
    let subtype = any.replace(
        r#""filter": {"kind": "Any"},
            "origins""#,
        r#""filter": {"args": "Zombie", "kind": "Subtype"},
            "origins""#,
    );
    assert_eq!(
        effect_of(&tapper(&continuous(&subtype))),
        Ok(vec![Effect::TurnRule(Rule::CastFromGraveyard(
            Filter::Subtype("Zombie".into())
        ))])
    );
    let all = any.replace(
        r#"{"args": {"kind": "Affected"}, "kind": "One"}"#,
        r#"{"kind": "All"}"#,
    );
    assert_eq!(
        effect_of(&tapper(&continuous(&all))).err().as_deref(),
        Some("EffectEvaluation::LiveObjects")
    );
}

/// Another origin zone is a permission this lane does not lower (CR 601.3).
#[test]
fn another_origin_still_refuses() {
    let exile = PERMISSION.replace(r#"["Graveyard"]"#, r#"["Exile"]"#);
    assert_eq!(
        effect_of(&tapper(&continuous(&exile))).err().as_deref(),
        Some("EffectEvaluation::LiveObjects")
    );
}

/// "You may cast this card from your graveyard this turn": the card the
/// permission names is the ability's own source (CR 601.3, 113.6b).
#[test]
fn a_permission_for_the_source_card_lowers() {
    let own = PERMISSION.replace(
        r#""cards": {"args": {"args": {"index": 0, "slot": 0}, "kind": "Target"}, "kind": "One"}"#,
        r#""cards": {"args": {"kind": "Source"}, "kind": "One"}"#,
    );
    assert_eq!(
        effect_of(&tapper(&continuous(&own))),
        Ok(vec![grant(ObjRef::Source)])
    );
}
