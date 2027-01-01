//! A resolving ability that gives its controller a rule for the turn lowers to
//! `Effect::TurnRule` (CR 611.2a, 305.2): the affected player is the ability's
//! controller, and a rule of a player applies to whatever concerns it when it
//! is checked (CR 611.2c). Any other player, rule or duration keeps the shared
//! refusals. Invented shapes only, in the form the release writes.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::change::Change;
use gx_ir::continuous::Duration;
use gx_ir::effect::Effect;
use gx_ir::filter::PlayerRef;
use gx_ir::rule::Rule;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The controller has `plays` more land plays this turn.
fn land_plays(plays: u32, evaluation: &str) -> String {
    format!(
        r#"{{
    "affected": {{"Players": {{"args": {{"kind": "AbilityController"}}, "kind": "One"}}}},
    "changes": [{{
        "args": {{"AdditionalLandPlays": {{"Exactly": {{"args": {plays}, "kind": "Constant"}}}}}},
        "kind": "PlayerRule"
    }}],
    "duration": "EndOfTurn",
    "evaluation": "{evaluation}",
    "source": {{"kind": "Source"}}
}}"#
    )
}

/// A creature with one activated ability: `{T}: <the operation>`.
fn tapper(operation: &str) -> String {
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
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [{{
                        "kind": "Effect",
                        "args": {{"operation": {operation}, "result": 4294967295}}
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

/// What `{T}: <the continuous effect>` lowers to.
fn effect_of(effect: &str) -> Result<Vec<Effect>, String> {
    operation(&format!(
        r#"{{"kind": "CreateContinuousEffect", "args": {effect}}}"#
    ))
}

fn operation(operation: &str) -> Result<Vec<Effect>, String> {
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Ossuary Warden".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&tapper(operation)),
    };
    let card = lower::lower(&rec)?;
    let Ability::Activated { body, .. } = &card.abilities[0] else {
        panic!("the card's one ability is activated");
    };
    Ok(body.effects.clone())
}

/// "You may play an additional land this turn" lowers to the rule for the turn
/// (CR 305.2, 611.2a); this was `EffectEvaluation::LiveObjects`.
#[test]
fn an_additional_land_play_for_the_turn_lowers() {
    assert_eq!(
        effect_of(&land_plays(1, "LiveObjects")),
        Ok(vec![Effect::TurnRule(Rule::ExtraLands(1))])
    );
}

/// "You gain hexproof until end of turn" lowers to the hexproof rule for the
/// turn (CR 702.11c, 611.2a); this was `EffectSubjects::Players`.
#[test]
fn hexproof_for_the_turn_lowers() {
    let hexproof = land_plays(1, "LiveObjects").replace(
        r#"{"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}}"#,
        r#"{"GrantKeyword": "Hexproof"}"#,
    );
    assert_eq!(
        effect_of(&hexproof),
        Ok(vec![Effect::TurnRule(Rule::Hexproof)])
    );
}

/// The number is read: two more plays are two.
#[test]
fn the_number_of_plays_is_kept() {
    assert_eq!(
        effect_of(&land_plays(2, "LiveObjects")),
        Ok(vec![Effect::TurnRule(Rule::ExtraLands(2))])
    );
}

/// A rule for another player than the controller keeps the shared refusal.
#[test]
fn another_player_still_refuses() {
    let each = land_plays(1, "LiveObjects").replace(
        r#"{"args": {"kind": "AbilityController"}, "kind": "One"}"#,
        r#"{"kind": "Each"}"#,
    );
    assert!(effect_of(&each).is_err());
}

/// The rule an effect gives its controller as an ability, and for how long (CR 611.2a).
fn given(json: &str) -> Option<(Rule, Duration)> {
    let effects = effect_of(json).ok()?;
    let [Effect::SeatAbility(x)] = effects.as_slice() else {
        return None;
    };
    let Ability::Static(s) = &x.ability else {
        return None;
    };
    match (x.seat, s.changes.as_slice()) {
        (PlayerRef::You, [Change::Rule(r)]) => Some(((**r).clone(), x.until)),
        _ => None,
    }
}

/// Another duration makes a static ability the player has for that time (CR 611.2a, 305.2).
#[test]
fn another_duration_is_an_ability_the_player_has() {
    let game = land_plays(1, "LiveObjects").replace("EndOfTurn", "Indefinite");
    assert_eq!(given(&game), Some((Rule::ExtraLands(1), Duration::Indefinite)));
}

/// The duration "until your next turn" of the controller (CR 611.2a, 500.1).
const UNTIL_YOURS: &str = r#"{"UntilNextTurn": {"kind": "AbilityController"}}"#;

fn hexproof_until(d: &str) -> String {
    land_plays(1, "LiveObjects")
        .replace(
            r#"{"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}}"#,
            r#"{"GrantKeyword": "Hexproof"}"#,
        )
        .replace(r#""EndOfTurn""#, d)
}

/// "You gain hexproof until your next turn" lowers to the rule that outlasts the
/// turn (CR 611.2a, 500.1); this was `EffectEvaluation::LiveObjects`.
#[test]
fn hexproof_until_your_next_turn_lowers() {
    assert_eq!(
        effect_of(&hexproof_until(UNTIL_YOURS)),
        Ok(vec![Effect::TurnRuleUntilYourNextTurn(Rule::Hexproof)])
    );
}

/// Another player's turn keeps the refusal; a land-play rule with this duration is an ability the
/// player has until then (CR 611.2a, 305.2).
#[test]
fn the_duration_for_other_rules_and_players() {
    let other = r#"{"UntilNextTurn": {"kind": "Each"}}"#;
    assert!(effect_of(&hexproof_until(other)).is_err());
    let lands = land_plays(1, "LiveObjects").replace(r#""EndOfTurn""#, UNTIL_YOURS);
    let until = Duration::UntilYourNextTurn;
    assert_eq!(given(&lands), Some((Rule::ExtraLands(1), until)));
}

/// The controller casts spells of a filter as though they had flash this turn.
fn flash(spells: &str) -> String {
    land_plays(1, "LiveObjects").replace(
        r#"{"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}}"#,
        &format!(r#"{{"SpellTiming": {{"spells": {spells}, "timing": "Flash"}}}}"#),
    )
}

/// "You may cast spells as though they had flash this turn" lowers to the
/// flash rule with the spell filter kept (CR 601.3e, 611.2a); this was
/// `EffectEvaluation::LiveObjects`.
#[test]
fn flash_for_the_turn_lowers_with_its_filter() {
    use gx_ir::filter::{CardType, Filter};
    assert_eq!(
        effect_of(&flash(r#"{"kind": "Any"}"#)),
        Ok(vec![Effect::TurnRule(Rule::FlashSpells(Filter::Any))])
    );
    assert_eq!(
        effect_of(&flash(r#"{"args": "Creature", "kind": "CardType"}"#)),
        Ok(vec![Effect::TurnRule(Rule::FlashSpells(Filter::Type(CardType::Creature)))])
    );
}

/// Another timing than flash is not this lane's.
#[test]
fn another_timing_still_refuses() {
    let only = flash(r#"{"kind": "Any"}"#).replace("\"Flash\"", "\"SorceryOnly\"");
    assert!(effect_of(&only).is_err());
}

/// "You have no maximum hand size for the rest of the game" is an ability the
/// player has that never ends (CR 402.2, 611.2a); for the turn alone it is one until then.
#[test]
fn no_maximum_hand_size_lasts_the_game() {
    let hand = land_plays(1, "LiveObjects")
        .replace(
            r#"{"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}}"#,
            r#"{"HandSize": "Unlimited"}"#,
        )
        .replace("EndOfTurn", "Indefinite");
    assert_eq!(given(&hand), Some((Rule::NoMaxHandSize, Duration::Indefinite)));
    let turn = hand.replace("Indefinite", "EndOfTurn");
    assert_eq!(given(&turn), Some((Rule::NoMaxHandSize, Duration::EndOfTurn)));
}

/// Two bans of one instruction are two effects, each for the same players and time (CR 101.2, 611.2a), and
/// a ban on attacking the controller is about the creatures of those players (CR 508.1c, 611.2c).
#[test]
fn two_bans_of_one_instruction_are_two_effects() {
    let bans = |second: &str| {
        let first = r#"{"args": {"Prohibit": {"CastSpell": {"filter": {"kind": "Any"}, "from": null}}}, "kind": "PlayerRule"}"#;
        let one = r#"{
        "args": {"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}},
        "kind": "PlayerRule"
    }"#;
        let json = land_plays(1, "LiveObjects")
            .replace(one, &format!("{first}, {second}"))
            .replace(r#""kind": "One"}},"#, r#""kind": "OpponentsOf"}},"#);
        assert!(json.contains("OpponentsOf"), "it is about the opponents");
        assert!(json.contains("Prohibit"), "the sample's change is replaced");
        json
    };
    let activate = r#"{"args": {"Prohibit": {"Activate": {"Not": "Mana"}}}, "kind": "PlayerRule"}"#;
    let made = effect_of(&bans(activate)).expect("lowers");
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(|e| matches!(e, Effect::SeatAbility(x) if x.until == Duration::EndOfTurn)));

    let into = r#"{"args": {"Prohibit": {"AttackInto": {"args": {"args": {"kind": "AbilityController"}, "kind": "One"}, "kind": "Players"}}}, "kind": "PlayerRule"}"#;
    let made = effect_of(&bans(into)).expect("lowers");
    let [Effect::SeatAbility(_), Effect::Continuous(x)] = made.as_slice() else {
        panic!("a ban on casting and one on attacks: {made:?}");
    };
    let rule = Rule::CantAttackYou {
        what: gx_ir::rule::Attacked::Player,
        owner: false,
    };
    assert_eq!(x.changes, vec![Change::Rule(Box::new(rule))]);
    assert!(matches!(x.on, gx_ir::effect::Recipient::Live(_)));

    // A second change that is no ban keeps the instruction whole, and refused.
    let land = r#"{"args": {"HandSize": "Unlimited"}, "kind": "PlayerRule"}"#;
    assert!(effect_of(&bans(land)).is_err());
}

/// "Spells with that spell's mana value" names the spell of a cast trigger (CR 603.2): with no such spell the
/// ban is refused, and so is one about another shared quality.
#[test]
fn a_ban_on_a_shared_mana_value_needs_the_spell_cast() {
    let ban = |property: &str| {
        let one = r#"{"AdditionalLandPlays": {"Exactly": {"args": 1, "kind": "Constant"}}}"#;
        let shares = format!(
            r#"{{"args": {{"property": "{property}", "with": {{"kind": "EventSubject"}}}}, "kind": "Shares"}}"#
        );
        let cast = format!(r#"{{"Prohibit": {{"CastSpell": {{"filter": {shares}, "from": null}}}}}}"#);
        let json = land_plays(1, "LiveObjects").replace(one, &cast);
        assert!(json.contains("Shares"), "the sample's change is replaced");
        effect_of(&json)
    };
    assert!(ban("ManaValues").is_err());
    assert!(ban("Colors").is_err());
}

/// The next sorcery spell may be cast as though it had flash (CR 601.3e, 611.2a). The next sorcery CARD
/// PLAYED is another rule: a land of a kind is played too and would use it up (CR 701.18b), so it refuses
/// by name.
#[test]
fn the_next_spell_takes_flash_and_the_next_card_played_refuses() {
    use gx_ir::filter::{CardType, Filter};
    let next = |form: &str| {
        let term = format!(
            r#"{{"kind": "Term", "args": {{"family": "FuturePlayerEffect", "form": "{form}",
                "operands": [{{"kind": "Filter", "args": {{"kind": "CardType", "args": "Sorcery"}}}}]}}}}"#
        );
        operation(&format!(
            r#"{{"kind": "EffectOn", "args": {{"effects": [{term}], "until": null, "subject":
                {{"Players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}}}}}"#
        ))
    };
    assert_eq!(
        next("MayCastTheirNextSpellThisTurnAsThoughItHadFlash"),
        Ok(vec![Effect::TurnRule(Rule::NextSpellFlash(Filter::Type(CardType::Sorcery)))])
    );
    let played = next("NextCardPlayedThisCanCanBePlayedAsThoughItHadFlash");
    assert!(played.is_err_and(|e| e.contains("next card played with flash")));
}

/// "You can't lose life this turn and you can't lose the game this turn, and your opponents can't win the
/// game this turn" (CR 101.2, 104.2b, 104.3a, 119.8, 611.2a): each is a change of a static about the player.
/// A loss for a reason is another rule (CR 704.5a).
#[test]
fn what_cannot_happen_to_a_player_for_a_turn_is_an_ability_of_events() {
    let changes = |players: &str, list: &[&str]| {
        let list: Vec<_> = list
            .iter()
            .map(|a| format!(r#"{{"kind": "PlayerRule", "args": {{"Prohibit": {a}}}}}"#))
            .collect();
        let json = format!(
            r#"{{"affected": {{"Players": {players}}}, "changes": [{}], "duration": "EndOfTurn",
                "evaluation": "LiveObjects", "source": {{"kind": "Source"}}}}"#,
            list.join(", ")
        );
        let of = |e: &Effect| match e {
            Effect::SeatAbility(x) => match (x.seat, &x.ability) {
                (PlayerRef::You, Ability::Static(s)) => s.changes.clone(),
                other => panic!("not the player's static: {other:?}"),
            },
            other => panic!("not an ability: {other:?}"),
        };
        effect_of(&json).map(|e| e.iter().flat_map(of).collect::<Vec<_>>())
    };
    let you = r#"{"kind": "One", "args": {"kind": "AbilityController"}}"#;
    let others = r#"{"kind": "OpponentsOf", "args": {"kind": "AbilityController"}}"#;
    let lose = r#"{"LoseGame": {"reason": null}}"#;
    assert_eq!(
        changes(you, &[r#""LoseLife""#, lose]),
        Ok(vec![Change::NoLifeLoss, Change::ProhibitGameEnd { win: false }])
    );
    assert_eq!(
        changes(others, &[r#""WinGame""#]),
        Ok(vec![Change::ProhibitGameEnd { win: true }])
    );
    assert!(changes(you, &[r#"{"LoseGame": {"reason": "Poison"}}"#]).is_err());
}
