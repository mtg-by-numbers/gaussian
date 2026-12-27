//! The player-rule family (`gx_front::lower::player_rule`): a static whose
//! subject is its controller lowers to the four player rules of CR 402.2,
//! 305.2, 601.3e and 702.11c, and to nothing else. The samples are written by
//! hand in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::change::Change;
use gx_front::ir::filter::{Filter as IrFilter, PlayerRef, PlayerSet};
use gx_front::ir::rule::Rule;
use gx_front::ir::statics::Scope;
use gx_front::json::{Value, parse};
use gx_front::lower::{families, player_rule};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The arguments of a player-subject static: the subject, then its changes.
fn statics(affected: &str, changes: &[&str]) -> Value {
    json(&format!(
        r#"{{"kind":"Ordinary","affected":{affected},"changes":[{}]}}"#,
        changes.join(",")
    ))
}

/// "You", the static's controller.
const YOU: &str = r#"{"Players":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

/// "Your opponents".
const OPPONENTS: &str = r#"{"Players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}"#;

fn player_rule_change(rule: &str) -> String {
    format!(r#"{{"kind":"PlayerRule","args":{rule}}}"#)
}

fn lower(v: &Value) -> Result<Ability, String> {
    match player_rule::ability(v) {
        Some(r) => r,
        None => panic!("the family does not claim {v:?}"),
    }
}

/// The one static's changes, and its subject.
fn lowered(v: &Value) -> (Scope, Vec<Change>) {
    match lower(v) {
        Ok(Ability::Static(s)) => (s.scope, s.changes),
        other => panic!("not a static: {other:?}"),
    }
}

fn changes(v: &Value) -> Vec<Change> {
    lowered(v).1
}

fn refused(v: &Value) -> String {
    lower(v).err().unwrap_or_default()
}

fn seat_rule(rule: Rule) -> Change {
    Change::Rule(Box::new(rule))
}

#[test]
fn the_family_registers_its_kinds() {
    for k in [
        "Change::PlayerRule",
        "EffectSubjects::Players",
        "PlayerRule::HandSize",
        "PlayerRule::AdditionalLandPlays",
        "PlayerRule::SpellTiming",
        "PlayerRule::GrantKeyword",
    ] {
        assert!(gx_front::lower::LOWERED.contains(&k), "{k}");
    }
    let f = families::ALL
        .iter()
        .find(|f| f.name == "player_rule")
        .expect("registered");
    assert_eq!(f.version, player_rule::VERSION);
}

/// CR 402.2: "you have no maximum hand size".
#[test]
fn unlimited_hand_size_lowers_to_the_seat() {
    let v = statics(YOU, &[&player_rule_change(r#"{"HandSize":"Unlimited"}"#)]);
    let (scope, changes) = lowered(&v);
    assert_eq!(scope, Scope::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(changes, vec![seat_rule(Rule::NoMaxHandSize)]);
}

/// CR 305.2: one more land each turn.
#[test]
fn an_additional_land_lowers_to_its_count() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"AdditionalLandPlays":{"Exactly":{"kind":"Constant","args":2}}}"#,
        )],
    );
    assert_eq!(changes(&v), vec![seat_rule(Rule::ExtraLands(2))]);
}

/// CR 601.3e, 702.8a: "you may cast creature spells as though they had flash"
/// carries the spell filter the timing test reads.
#[test]
fn a_flash_grant_carries_its_spell_filter() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"SpellTiming":{"spells":{"kind":"CardType","args":"Creature"},"timing":"Flash"}}"#,
        )],
    );
    match changes(&v).as_slice() {
        [Change::FlashFor(f)] => assert_eq!(
            **f,
            IrFilter::Type(gx_front::ir::filter::CardType::Creature)
        ),
        other => panic!("not a flash grant: {other:?}"),
    }
}

/// CR 702.11c: "you have hexproof".
#[test]
fn player_hexproof_lowers_to_the_seat() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"GrantKeyword":"Hexproof"}"#)],
    );
    assert_eq!(changes(&v), vec![seat_rule(Rule::Hexproof)]);
}

/// Two rules on one static word are two rules.
#[test]
fn a_static_may_carry_several_rules() {
    let v = statics(
        YOU,
        &[
            &player_rule_change(r#"{"HandSize":"Unlimited"}"#),
            &player_rule_change(r#"{"GrantKeyword":"Hexproof"}"#),
        ],
    );
    assert_eq!(
        changes(&v),
        vec![seat_rule(Rule::NoMaxHandSize), seat_rule(Rule::Hexproof)]
    );
}

/// A hand size that is not "unlimited" is a seat record's field (a count),
/// not a player rule: it refuses rather than drop the difference.
#[test]
fn another_hand_size_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"HandSize":{"Set":{"kind":"Constant","args":20}}}"#,
        )],
    );
    assert_eq!(refused(&v), "shape:hand size");
}

/// A land-play count that is not a positive constant is no rule.
#[test]
fn another_land_play_count_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"AdditionalLandPlays":"Any"}"#)],
    );
    assert_eq!(refused(&v), "shape:additional land plays");
}

/// A timing other than flash is not this family's (CR 601.3e).
#[test]
fn another_timing_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"SpellTiming":{"spells":{"kind":"Any"},"timing":"Sorcery"}}"#,
        )],
    );
    assert_eq!(refused(&v), "shape:spell timing");
}

/// A keyword granted to a seat other than hexproof has no reader.
#[test]
fn another_player_keyword_refuses() {
    let v = statics(
        YOU,
        &[&player_rule_change(r#"{"GrantKeyword":"Protection"}"#)],
    );
    assert_eq!(refused(&v), "shape:player keyword");
}

/// The reader walks the permanents a seat controls, so a rule for another
/// seat or for every seat has no home.
#[test]
fn a_rule_for_another_seat_refuses() {
    let v = statics(
        OPPONENTS,
        &[&player_rule_change(r#"{"HandSize":"Unlimited"}"#)],
    );
    assert_eq!(refused(&v), "shape:player rule players");
}

/// A player rule the family does not lower keeps today's refusal
/// (`super::statics`), so the family never claims the static.
#[test]
fn an_unread_player_rule_is_not_claimed() {
    let v = statics(
        YOU,
        &[&player_rule_change(
            r#"{"Prohibit":{"CastSpell":{"filter":{"kind":"Any"},"from":null}}}"#,
        )],
    );
    assert!(player_rule::ability(&v).is_none());
}

/// A static with no change is no rule at all.
#[test]
fn a_static_with_no_change_is_not_claimed() {
    let v = statics(YOU, &[]);
    assert!(player_rule::ability(&v).is_none());
}

/// CR 101.2, 119.7, 121.3: "players can't draw cards" and "can't gain life", every change a bare
/// ban; a limit beside the action, or a change that is no ban, refuses.
#[test]
fn players_cannot_gain_life_or_draw() {
    let cant = |action: &str| format!(r#"{{"kind":"PlayerRule","args":{{"Prohibit":{action}}}}}"#);
    let (draw, gain) = (cant(r#""Draw""#), cant(r#""GainLife""#));
    let all = r#"{"Players":{"kind":"All"}}"#;
    assert!(gx_front::lower::statics::ability(&statics(all, &[&draw, &gain])).is_ok());
    assert!(gx_front::lower::statics::ability(&statics(all, &[&gain])).is_ok());
    let limited = cant(r#"{"Draw":{"over":1}}"#);
    assert!(gx_front::lower::statics::ability(&statics(all, &[&limited])).is_err());
    let control = r#"{"kind":"SetController"}"#;
    assert!(gx_front::lower::statics::ability(&statics(all, &[&draw, control])).is_err());
}
