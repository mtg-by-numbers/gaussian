//! A `Conditional` static ability (CR 604.1, 611.3a) lowers to the one
//! condition the engine reads, and every other arrangement keeps its refusal.
//! A `then` of several statics is one static per item, each carrying that same
//! condition (CR 611.3a: its effect applies while the condition holds).
//! Invented JSON only (no card text, no card names).

gx_alloc::install!();

use gx_front::json;
use gx_front::lower::{self, ability, statics};
use gx_front::ogram::FaceRec;
use gx_ir::ability::Ability;
use gx_ir::arith::History;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// The affected subject: the ability's own source.
const SCOPE_SELF: &str = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
/// The affected subject: creatures the ability's controller controls.
const SCOPE_YOUR_CREATURES: &str = r#"{"Objects":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}"#;
/// A grant of vigilance (layer 6, CR 613.1f).
const VIGILANCE: &str = r#"{"kind":"GrantKeyword","args":{"kind":"Vigilance"}}"#;
/// "As long as you control a commander you own" (CR 903.3).
const COMMANDER_YOU_OWN: &str = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"State","args":"Commander"},{"kind":"OwnedBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;
/// A pump by 1/1 (CR 613.4c).
const PUMP: &str = r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":1},"toughness":{"kind":"Constant","args":1}}}"#;
/// "This creature can't attack" (CR 508.1c).
const CANT_ATTACK: &str = r#"{"kind":"Rule","args":{"Prohibit":{"Attack":"Any"}}}"#;
/// "This creature can't block" (CR 509.1b).
const CANT_BLOCK: &str = r#"{"kind":"Rule","args":{"Prohibit":{"Block":{"kind":"Any"}}}}"#;
/// The one card type a count names.
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const ARTIFACT: &str = r#"{"kind":"CardType","args":"Artifact"}"#;

/// `text` with `token` replaced: braces stay literal, so the JSON reads as it is.
fn fill(text: &str, token: &str, with: &str) -> String {
    text.replace(token, with)
}

/// One `Static` over `scope` whose changes are `text`.
fn static_over(scope: &str, text: &str) -> String {
    let s = fill(
        r#"{"kind":"Static","args":{"kind":"Ordinary","affected":@SCOPE@,"changes":[@CHANGES@]}}"#,
        "@SCOPE@",
        scope,
    );
    fill(&s, "@CHANGES@", text)
}

/// One `Static` of this card, over its own source, whose changes are `text`.
fn ordinary(text: &str) -> String {
    static_over(SCOPE_SELF, text)
}

/// A pump by `n`/`n` (CR 613.4c).
fn pump(n: i32) -> String {
    fill(
        r#"{"kind":"Pump","args":{"power":{"kind":"Constant","args":@N@},"toughness":{"kind":"Constant","args":@N@}}}"#,
        "@N@",
        &n.to_string(),
    )
}

/// An invented 1/1 creature whose abilities are `abilities`, for the
/// whole-card path.
fn face(abilities: &[String]) -> FaceRec {
    let card = format!(
        r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
            "color_indicator":[],"mana_cost":[{{"Generic":1}}],
            "power_toughness":[1,1]}},
            "abilities":[{}]}}"#,
        abilities.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-4000-8000-000000000000".into(),
        name: "Stub Conditional".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&card),
    }
}

/// The static abilities a face's whole card lowers to.
fn card_statics(abilities: &[String]) -> Vec<StaticAbility> {
    let card = lower::lower(&face(abilities)).expect("the card lowers");
    card.abilities
        .into_iter()
        .filter_map(|a| match a {
            Ability::Static(s) => Some(s),
            _ => None,
        })
        .collect()
}

/// The `WithPresentation` wrapper around a `Conditional` whose `then` is
/// `then` and whose `otherwise` is `otherwise`.
fn wrapped(condition: &str, then: &[String], otherwise: &str) -> String {
    let s = fill(
        r#"{"kind":"WithPresentation","args":{"ability":{"kind":"Conditional","args":{"condition":@COND@,"then":[@THEN@],"otherwise":@ELSE@}}}}"#,
        "@COND@",
        condition,
    );
    fill(&fill(&s, "@THEN@", &then.join(",")), "@ELSE@", otherwise)
}

fn parse(text: &str) -> json::Value {
    json::parse(text.as_bytes()).expect("valid json")
}

/// The condition one `Conditional` around a pump lowers to.
fn lower_cond(condition: &str) -> Result<StaticCond, String> {
    let v = parse(&wrapped(condition, &[ordinary(PUMP)], "[]"));
    match ability::ability(&v) {
        Ok(Ability::Static(s)) => Ok(s.cond.expect("the conditional carries a condition")),
        Ok(other) => panic!("expected a static ability, got {other:?}"),
        Err(e) => Err(e),
    }
}

/// The refusal one `Conditional` around a pump gives.
fn refused(condition: &str) -> String {
    lower_cond(condition).expect_err("the shape is refused")
}

/// A battlefield count of one card type you control, in the `Compare` shape.
fn count_compare(filter: &str, n: i32) -> String {
    let s = fill(
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Shared":"Battlefield"},"kind":"Permanent","filter":@FILTER@}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":@N@}}}}}"#,
        "@FILTER@",
        filter,
    );
    fill(&s, "@N@", &n.to_string())
}

/// The type-and-controller filter of a counted battlefield set.
const CONTROLLED_BY_YOU: &str =
    r#"{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}"#;

/// CR 110.5: "as long as this is untapped".
#[test]
fn source_untapped() {
    let c = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"Not","args":{"kind":"Tapped"}}}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::SourceUntapped));
}

/// CR 506.4, 611.3a: "as long as this is attacking".
#[test]
fn source_attacking() {
    let c = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"Attacking"}}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::SourceAttacking));
}

/// CR 506.5, 611.3a: "as long as it's attacking alone".
#[test]
fn source_attacking_alone() {
    let c = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"State","args":"AttackingAlone"}}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::SourceAttackingAlone));
}

/// CR 506.5, 303.4, 611.3a: "as long as enchanted creature is attacking alone".
#[test]
fn host_attacking_alone() {
    let c = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"AttachedTo","args":{"kind":"Source"}},"filter":{"kind":"State","args":"AttackingAlone"}}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::HostAttackingAlone));
}

/// CR 102.1, 500.1, 611.3a: "during your turn" is the controller being the
/// active player; another player's turn keeps the kind refusal.
#[test]
fn during_your_turn() {
    let c = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::DuringYourTurn));
    let other = r#"{"kind":"PlayerIsActive","args":{"kind":"EventSubject"}}"#;
    assert_eq!(refused(other), "Condition::PlayerIsActive");
}

/// CR 611.3a: "as long as you control N or more creatures".
#[test]
fn controls_at_least_one_card_type() {
    let c = fill(
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[@TYPE@]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":3}}}}}"#,
        "@TYPE@",
        CREATURE,
    );
    assert_eq!(
        lower_cond(&c),
        Ok(StaticCond::ControlsAtLeast(CardType::Creature, 3))
    );
}

/// CR 611.3a: a counted battlefield set of one card type you control
/// (`CountObjects`), the same condition in the `Compare` shape.
#[test]
fn controls_at_least_from_a_count() {
    let filter = fill(
        r#"{"kind":"AllOf","args":[@TYPE@,@CTL@]}"#,
        "@TYPE@",
        ARTIFACT,
    );
    let filter = fill(&filter, "@CTL@", CONTROLLED_BY_YOU);
    assert_eq!(
        lower_cond(&count_compare(&filter, 4)),
        Ok(StaticCond::ControlsAtLeast(CardType::Artifact, 4))
    );
}

/// CR 903.3: "as long as you control a commander you own".
#[test]
fn controls_a_commander() {
    assert_eq!(
        lower_cond(COMMANDER_YOU_OWN),
        Ok(StaticCond::ControlsCommander)
    );
}

/// CR 119.1: "as long as you have at least N life".
#[test]
fn life_at_least() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":25}}}}}"#;
    assert_eq!(lower_cond(c), Ok(StaticCond::LifeAtLeast(25)));
}

/// The controller's life against their recorded start (CR 119.1, 103.4): the
/// `Compare` shape of "at least `k` more life than your starting life total".
fn over_start_compare(value: &str) -> String {
    fill(
        r#"{"kind":"Compare","args":{"left":{"kind":"PlayerNumber","args":{"number":"Life","player":{"kind":"AbilityController"}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":@VALUE@}}}}"#,
        "@VALUE@",
        value,
    )
}

/// One `Add` term: the term's JSON.
fn add(terms: &[&str]) -> String {
    fill(
        r#"{"kind":"Add","args":[@TERMS@]}"#,
        "@TERMS@",
        &terms.join(","),
    )
}

/// The controller's starting life total (`StartingLife`).
const STARTED: &str = r#"{"kind":"StartingLife","args":{"kind":"AbilityController"}}"#;

/// `k` as a `Constant`.
fn constant(k: i32) -> String {
    fill(r#"{"kind":"Constant","args":@K@}"#, "@K@", &k.to_string())
}

/// CR 611.3a, 119.1, 103.4: "as long as you have at least seven more life
/// than your starting life total" reads the constant over the recorded start.
#[test]
fn life_over_start() {
    let c = over_start_compare(&add(&[STARTED, &constant(7)]));
    assert_eq!(lower_cond(&c), Ok(StaticCond::LifeOverStart(7)));
}

/// Red on origin/main. CR 611.3a, 119.1, 103.4: "as long as your life total
/// is greater than or equal to your starting life total" is zero over the
/// start, and a strict "greater than" asks one more (life is an integer).
#[test]
fn life_against_the_start_itself() {
    let c = over_start_compare(STARTED);
    assert_eq!(lower_cond(&c), Ok(StaticCond::LifeOverStart(0)));
    let strict = c.replace("GreaterOrEqual", "Greater");
    assert_eq!(lower_cond(&strict), Ok(StaticCond::LifeOverStart(1)));
    let strict_more =
        over_start_compare(&add(&[STARTED, &constant(7)])).replace("GreaterOrEqual", "Greater");
    assert_eq!(lower_cond(&strict_more), Ok(StaticCond::LifeOverStart(8)));
    let less = c.replace("GreaterOrEqual", "Less");
    assert_eq!(refused(&less), "Condition::Compare");
    let other = over_start_compare(&fill(STARTED, "AbilityController", "OpponentOfYou"));
    assert_eq!(refused(&other), "Expr::StartingLife");
}

/// CR 611.3a, 601.2g: "as long as there are five or more mana values among cards in your graveyard" is
/// off by its own name, until the judge of a payment knows what could change it.
#[test]
fn mana_values_in_the_graveyard_are_refused_by_name() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountDistinct","args":{"objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}},"property":"ManaValues"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":5}}}}}"#;
    assert_eq!(refused(c), "shape:static mana values");
}

/// CR 119.1: a bare constant is still the plain life condition, not a
/// threshold over the start.
#[test]
fn a_bare_constant_stays_life_at_least() {
    let c = over_start_compare(&constant(4));
    assert_eq!(lower_cond(&c), Ok(StaticCond::LifeAtLeast(4)));
}

/// CR 611.3a, 119.1: a start for another player, a difference, a second term
/// and a constant on the left are all refused, never read as a guess.
#[test]
fn life_over_start_refuses_every_other_shape() {
    let opponent = fill(STARTED, "AbilityController", "OpponentOfYou");
    assert_eq!(
        refused(&over_start_compare(&add(&[&opponent, &constant(7)]))),
        "Expr::StartingLife"
    );
    assert_eq!(
        refused(&over_start_compare(&add(&[
            STARTED,
            &constant(7),
            &constant(1)
        ]))),
        "shape:operands"
    );
    assert_eq!(
        refused(&over_start_compare(&add(&[&constant(7), STARTED]))),
        "Condition::Compare"
    );
    let difference = fill(
        r#"{"kind":"Sub","args":[@TERMS@]}"#,
        "@TERMS@",
        &[STARTED, &constant(7)].join(","),
    );
    assert_eq!(
        refused(&over_start_compare(&difference)),
        "Expr::Sub"
    );
}

/// CR 508.1c, 509.1b: "can't attack or block unless you control another
/// creature with power 4 or greater" is a declaration-time lift of the
/// static's own restrictions, not a layer condition.
#[test]
fn unless_other_power() {
    let c = r#"{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}},{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}}"#;
    let then = fill(
        r#"{"kind":"Static","args":{"kind":"Ordinary","affected":@SCOPE@,"changes":[@A@,@B@]}}"#,
        "@SCOPE@",
        SCOPE_SELF,
    );
    let then = fill(&then, "@A@", CANT_ATTACK);
    let then = fill(&then, "@B@", CANT_BLOCK);
    let v = parse(&wrapped(c, &[then], "[]"));
    let Ok(Ability::Static(s)) = ability::ability(&v) else {
        panic!("the shape lowers");
    };
    assert_eq!(s.cond, Some(StaticCond::NoOtherPower(4)));
    assert_eq!(s.changes.len(), 2, "both restrictions are kept");
}

/// CR 611.3a: "another artifact you control" counts the same while the source
/// is not an artifact, so the exclusion is ignored there.
#[test]
fn another_is_ignored_when_the_source_is_not_of_the_type() {
    let filter = fill(
        r#"{"kind":"AllOf","args":[@TYPE@,{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}"#,
        "@TYPE@",
        ARTIFACT,
    );
    let c = fill(
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":@FILTER@}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#,
        "@FILTER@",
        &filter,
    );
    let got = statics::with_self_types(vec![CardType::Enchantment], || lower_cond(&c));
    assert_eq!(got, Ok(StaticCond::ControlsAtLeast(CardType::Artifact, 1)));
}

/// CR 611.3a: "another artifact you control" with the source itself an
/// artifact counts the source too if the exclusion is dropped, so it is no
/// card-type count: the whole filter, exclusion included, is the gate.
#[test]
fn another_keeps_its_exclusion_when_the_source_is_of_the_type() {
    let filter = fill(
        r#"{"kind":"AllOf","args":[@TYPE@,{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]}"#,
        "@TYPE@",
        ARTIFACT,
    );
    let c = fill(
        r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":@FILTER@}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#,
        "@FILTER@",
        &filter,
    );
    let got = statics::with_self_types(vec![CardType::Artifact], || lower_cond(&c));
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
        Filter::Controller(Relation::You),
    ]);
    assert_eq!(
        got,
        Ok(StaticCond::ControlsWhere {
            filter: Box::new(want),
            n: 1
        })
    );
}

/// CR 611.3a: one printed sentence with two static effects under one
/// condition is two statics, each carrying that condition; the card path
/// splits the list ([`statics::conditional_list`]).
#[test]
fn a_list_of_two_statics_splits_into_one_static_each() {
    let then = [
        static_over(SCOPE_SELF, &pump(2)),
        static_over(SCOPE_YOUR_CREATURES, VIGILANCE),
    ];
    let statics = card_statics(&[wrapped(COMMANDER_YOU_OWN, &then, "[]")]);
    let [pump_static, grant_static] = statics.as_slice() else {
        panic!("expected two statics, got {statics:?}");
    };
    assert_eq!(pump_static.scope, Scope::This);
    assert_eq!(pump_static.cond, Some(StaticCond::ControlsCommander));
    assert_eq!(
        pump_static.changes,
        vec![Change::Pump {
            power: Amount::Fixed(2),
            toughness: Amount::Fixed(2),
        }]
    );
    assert_eq!(grant_static.cond, Some(StaticCond::ControlsCommander));
    assert_eq!(
        grant_static.changes,
        vec![Change::GrantKeyword(Keyword::Vigilance)]
    );
}

/// A `then` of one static is still the one static [`lower_cond`] reads, the
/// path `statics::conditional` keeps.
#[test]
fn a_list_of_one_static_still_lowers_alone() {
    let statics = card_statics(&[wrapped(COMMANDER_YOU_OWN, &[ordinary(PUMP)], "[]")]);
    let [one] = statics.as_slice() else {
        panic!("expected one static, got {statics:?}");
    };
    assert_eq!(one.cond, Some(StaticCond::ControlsCommander));
}

/// CR 611.3a: an item of the list that is not a static keeps its kind
/// refusal, never silently dropped.
#[test]
fn a_list_item_that_is_not_a_static_refuses_by_its_kind() {
    let v = parse(&wrapped(
        COMMANDER_YOU_OWN,
        &[ordinary(PUMP), r#"{"kind":"Triggered"}"#.to_owned()],
        "[]",
    ));
    let err = statics::conditional_list(&v)
        .expect("the list is this family's")
        .expect_err("the list is refused");
    assert_eq!(err, "Ability::Triggered");
}

/// The direct ability path still takes one static: a list of two is the card
/// path's ([`a_list_of_two_statics_splits_into_one_static_each`]).
#[test]
fn two_statics_refuse() {
    let c = r#"{"kind":"ObjectMatches","args":{"object":{"kind":"Source"},"filter":{"kind":"Not","args":{"kind":"Tapped"}}}}"#;
    let v = parse(&wrapped(c, &[ordinary(PUMP), ordinary(PUMP)], "[]"));
    assert_eq!(
        ability::ability(&v).expect_err("refused"),
        "shape:conditional list"
    );
}

/// Non-array `otherwise` refuses; an `otherwise` list of statics lowers on the
/// card path with the negated condition (CR 611.3a, 102.1).
#[test]
fn otherwise_lowers_with_negated_condition() {
    let your_turn = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    let bad = parse(&wrapped(
        your_turn,
        &[ordinary(PUMP)],
        r#"{"kind":"Constant","args":1}"#,
    ));
    assert_eq!(
        ability::ability(&bad).expect_err("refused"),
        "shape:conditional otherwise"
    );
    assert_eq!(
        statics::conditional_list(&bad)
            .expect("card path")
            .expect_err("refused"),
        "shape:conditional otherwise"
    );
    let att = r#"{"Objects":{"kind":"One","args":{"kind":"AttachedTo","args":{"kind":"Source"}}}}"#;
    let dt = r#"{"kind":"GrantKeyword","args":{"kind":"Deathtouch"}}"#;
    let rch = r#"{"kind":"GrantKeyword","args":{"kind":"Reach"}}"#;
    let ab = wrapped(
        your_turn,
        &[static_over(att, dt)],
        &format!("[{}]", static_over(att, rch)),
    );
    let list = card_statics(&[ab]);
    let [a, b] = list.as_slice() else {
        panic!("expected two statics, got {list:?}")
    };
    assert_eq!(
        (&a.scope, &a.cond),
        (&Scope::Attached, &Some(StaticCond::DuringYourTurn))
    );
    assert_eq!(a.changes, vec![Change::GrantKeyword(Keyword::Deathtouch)]);
    assert_eq!(b.scope, Scope::Attached);
    assert_eq!(b.changes, vec![Change::GrantKeyword(Keyword::Reach)]);
    assert_eq!(
        b.cond,
        Some(StaticCond::Not(Box::new(StaticCond::DuringYourTurn)))
    );
}

/// CR 611.3a: a condition this lowering does not read keeps its kind refusal;
/// a word-anchored ability is the CORE-3 lane's (`shape:anchor word unknown`
/// outside a face that offers the word, CR 607.2m).
#[test]
fn an_unlisted_condition_refuses_by_its_kind() {
    assert_eq!(
        refused(r#"{"kind":"ChosenWord","args":"Any"}"#),
        "shape:anchor word unknown"
    );
    assert_eq!(
        refused(r#"{"kind":"PlayerIsActive","args":{"kind":"EventSubject"}}"#),
        "Condition::PlayerIsActive"
    );
}

/// CR 611.3a, 109.4: a `Controls` of a filter past one card type (a subtype)
/// is the gate over that filter, among the permanents its controller controls.
#[test]
fn controls_of_another_filter_is_a_gate_over_it() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"Subtype","args":"Aura"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":2}}}}}"#;
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Subtype("Aura".to_owned()),
        Filter::Controller(Relation::You),
    ]);
    assert_eq!(
        lower_cond(c),
        Ok(StaticCond::ControlsWhere {
            filter: Box::new(want),
            n: 2
        })
    );
}

/// A gate whose filter part the shared filter lowering does not read keeps
/// that part's refusal.
#[test]
fn a_gate_over_an_unread_filter_refuses_by_its_part() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"NoSuchFilter","args":null}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}"#;
    assert!(refused(c).contains("NoSuchFilter"), "{}", refused(c));
}

/// CR 611.3a, 109.2: a counted set with no "you control" clause is not the
/// controller's count but every player's.
#[test]
fn a_count_without_control_counts_every_players() {
    let filter = fill(r#"{"kind":"AllOf","args":[@TYPE@]}"#, "@TYPE@", ARTIFACT);
    let Ok(StaticCond::ControlsWhere { filter, n: 4 }) = lower_cond(&count_compare(&filter, 4))
    else {
        panic!("a count of permanents");
    };
    let either = Filter::AnyOf(vec![
        Filter::Controller(Relation::You),
        Filter::Controller(Relation::Opponent),
    ]);
    assert!(matches!(&*filter, Filter::AllOf(v) if v.contains(&either)), "{filter:?}");
}

/// CR 508.1c, 509.1b: the "unless" is a lift of the static's own attack and
/// block restrictions only.
#[test]
fn an_unless_over_another_change_refuses() {
    let c = r#"{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}},{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}}}}}"#;
    let v = parse(&wrapped(c, &[ordinary(PUMP)], "[]"));
    assert_eq!(
        ability::ability(&v).expect_err("refused"),
        "shape:unless static"
    );
}

/// A key on a condition this lowering does not read is refused, never dropped
/// (TC1-I363: no silent drops).
#[test]
fn an_unread_condition_key_refuses() {
    let c = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"CardType","args":"Creature"}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}},"controller":"Any"}}"#;
    assert_eq!(refused(c), "shape:condition with an unread key: controller");
}

/// The "unless" count reads only its own keys too: anything else keeps the
/// `Not`'s kind refusal rather than lowering the count it does not read.
#[test]
fn an_unless_with_an_unread_key_refuses_by_its_kind() {
    let c = r#"{"kind":"Not","args":{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"AbilityController"}}}},"kind":"Permanent","filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}},{"kind":"Property","args":{"property":"Power","test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":4}}}}}]}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}},"controller":"Any"}}}"#;
    assert_eq!(refused(c), "Condition::Not");
}

/// A count of the cards in the ability controller's graveyard (`players`,
/// `zone`) that pass `filter`, at least `n`, in the `Compare` shape.
fn yard_compare(players: &str, zone: &str, filter: &str, n: i32) -> String {
    let s = r#"{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"filter":@FILTER@,"kind":"Card","scope":{"Players":{"players":@PLAYERS@,"zone":"@ZONE@"}}}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":@N@}}}}}"#;
    let s = fill(&fill(s, "@FILTER@", filter), "@PLAYERS@", players);
    fill(&fill(&s, "@ZONE@", zone), "@N@", &n.to_string())
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

/// CR 611.3a, 404.1: "as long as there are seven or more cards in your
/// graveyard" (threshold) is the graveyard count over every card; "two or
/// more instant and/or sorcery cards" keeps its filter.
#[test]
fn a_count_of_your_graveyard_is_a_yard_condition() {
    assert_eq!(
        lower_cond(&yard_compare(YOU, "Graveyard", r#"{"kind":"Any"}"#, 7)),
        Ok(StaticCond::YardAtLeast {
            filter: Box::new(Filter::Any),
            n: 7
        })
    );
    let spells = r#"{"kind":"AnyOf","args":[{"kind":"CardType","args":"Instant"},{"kind":"CardType","args":"Sorcery"}]}"#;
    let want = Filter::AnyOf(vec![
        Filter::Type(CardType::Instant),
        Filter::Type(CardType::Sorcery),
    ]);
    assert_eq!(
        lower_cond(&yard_compare(YOU, "Graveyard", spells, 2)),
        Ok(StaticCond::YardAtLeast {
            filter: Box::new(want),
            n: 2
        })
    );
}

/// Another player's graveyard is not "your graveyard" (CR 404.1), nor is
/// another player's hand your hand (CR 402.1); your own hand is a hand
/// condition, no graveyard one.
#[test]
fn another_players_graveyard_or_a_hand_is_no_yard_condition() {
    let them = r#"{"kind":"One","args":{"kind":"TargetPlayer"}}"#;
    assert_eq!(
        refused(&yard_compare(them, "Graveyard", r#"{"kind":"Any"}"#, 7)),
        "PlayerRef::TargetPlayer"
    );
    assert_eq!(
        refused(&yard_compare(them, "Hand", r#"{"kind":"Any"}"#, 7)),
        "PlayerRef::TargetPlayer"
    );
    assert_eq!(
        lower_cond(&yard_compare(YOU, "Hand", r#"{"kind":"Any"}"#, 7)),
        Ok(StaticCond::HandAtLeast(7))
    );
}

/// "Nonland permanents entered the battlefield under your control this turn",
/// at least `n` (celebration), in the `Compare` shape; `measure` and `window`
/// are the history's.
fn entered_compare(measure: &str, window: &str, who: &str, n: i32) -> String {
    let s = r#"{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"ZoneChange":{"from":null,"to":"Battlefield","objects":{"kind":"AllOf","args":[{"kind":"Not","args":{"kind":"CardType","args":"Land"}},{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"@WHO@"}}}]}}},"measure":"@MEASURE@","window":"@WINDOW@"}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":@N@}}}}}"#;
    let s = fill(&fill(s, "@MEASURE@", measure), "@WINDOW@", window);
    fill(&fill(&s, "@WHO@", who), "@N@", &n.to_string())
}

/// CR 611.3a, 500.4, 110.1: "as long as two or more nonland permanents
/// entered the battlefield under your control this turn" is the controller's
/// own nonland-entered tally, at least two.
#[test]
fn a_count_of_this_turns_nonland_entries_is_a_turn_history_condition() {
    let c = entered_compare("Occurrences", "ThisTurn", "AbilityController", 2);
    assert_eq!(
        lower_cond(&c),
        Ok(StaticCond::TurnHistory(History::NonlandEntered, 2))
    );
}

/// Another measure, window or player refuses by name, never read as the
/// controller's own count (CR 611.3a).
#[test]
fn another_measure_window_or_player_is_no_turn_history_condition() {
    let c = entered_compare("TotalAmount", "ThisTurn", "AbilityController", 2);
    assert_eq!(refused(&c), "shape:history measure");
    // The game's window is asked only as "at all" (CR 608.2h).
    let c = entered_compare("Occurrences", "ThisGame", "AbilityController", 2);
    assert_eq!(refused(&c), "shape:history count");
    let c = entered_compare("Occurrences", "ThisTurn", "TargetPlayer", 2);
    assert_eq!(refused(&c), "shape:history zone change");
}

/// "As long as `players` has a player controlling `n` or more of `filter`":
/// an `ExistsPlayer` over `players` whose bound player's battlefield is counted.
fn exists_controls(players: &str, filter: &str, n: i32) -> String {
    let s = fill(
        r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":@PLAYERS@,"condition":{"kind":"Compare","args":{"left":{"kind":"CountObjects","args":{"kind":"Zone","args":{"scope":{"Players":{"zone":"Battlefield","players":{"kind":"One","args":{"kind":"Bound","args":0}}}},"kind":"Permanent","filter":@FILTER@}}},"test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":@N@}}}}}}}"#,
        "@PLAYERS@",
        players,
    );
    fill(&fill(&s, "@FILTER@", filter), "@N@", &n.to_string())
}

const ALL_PLAYERS: &str = r#"{"kind":"All"}"#;
const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// CR 611.3a, 109.4: "an opponent controls a [filter]" counts the filter's
/// permanents under an opponent's control and never the source's own.
#[test]
fn an_opponent_controlling_one_is_a_gate_over_their_permanents() {
    let c = exists_controls(OPPONENTS, ARTIFACT, 1);
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Artifact),
        Filter::Controller(Relation::Opponent),
    ]);
    assert_eq!(
        lower_cond(&c),
        Ok(StaticCond::ControlsWhere {
            filter: Box::new(want),
            n: 1
        })
    );
}

/// CR 611.3a, 109.4: "any player controls" is a count over every
/// controller: a permanent under your control or an opponent's.
#[test]
fn any_player_controlling_one_counts_every_controller() {
    let c = exists_controls(ALL_PLAYERS, ARTIFACT, 1);
    let want = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Artifact),
        Filter::AnyOf(vec![
            Filter::Controller(Relation::You),
            Filter::Controller(Relation::Opponent),
        ]),
    ]);
    assert_eq!(
        lower_cond(&c),
        Ok(StaticCond::ControlsWhere {
            filter: Box::new(want),
            n: 1
        })
    );
}

/// Two or more must share one controller, which one count cannot say: the count is asked of each
/// player of the group (CR 109.4). A filter that names the static's own controller beside that
/// player is refused.
#[test]
fn two_or_more_is_asked_of_each_player() {
    let two = Box::new(StaticCond::ControlsAtLeast(CardType::Artifact, 2));
    let opponents = PlayerSet::Opponents(PlayerRef::You);
    for (players, set) in [(OPPONENTS, opponents), (ALL_PLAYERS, PlayerSet::All)] {
        assert_eq!(
            lower_cond(&exists_controls(players, ARTIFACT, 2)),
            Ok(StaticCond::SomePlayer(set, two.clone()))
        );
    }
    let named = exists_controls(ALL_PLAYERS, CONTROLLED_BY_YOU, 1);
    assert_eq!(refused(&named), "Condition::ExistsPlayer");
}

/// `c`, a comparison "at least 1", with another sign and number.
fn compared(c: &str, sign: &str, n: i32) -> String {
    let test = r#""comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}"#;
    let to = format!(r#""comparison":"{sign}","value":{{"kind":"Constant","args":{n}}}"#);
    assert_eq!(c.matches(test).count(), 1);
    c.replace(test, &to)
}

/// CR 611.3a: "and" and "or" keep their conditions in order, and one that does not lower refuses
/// the whole by its own name.
#[test]
fn a_list_of_conditions_keeps_each() {
    let turn = r#"{"kind":"PlayerIsActive","args":{"kind":"AbilityController"}}"#;
    let hand = yard_compare(YOU, "Hand", r#"{"kind":"Any"}"#, 1);
    let of = vec![StaticCond::DuringYourTurn, StaticCond::HandAtLeast(1)];
    let list = |kind: &str, x: &str| format!(r#"{{"kind":"{kind}","args":[{turn},{x}]}}"#);
    assert_eq!(lower_cond(&list("AllOf", &hand)), Ok(StaticCond::All(of.clone())));
    assert_eq!(lower_cond(&list("AnyOf", &hand)), Ok(StaticCond::Any(of)));
    let other = r#"{"kind":"PlayerIsActive","args":{"kind":"EventSubject"}}"#;
    assert_eq!(refused(&list("AnyOf", other)), "Condition::PlayerIsActive");
}

/// CR 611.3a: every comparison is said by "at least": exactly two is two or more and not three.
#[test]
fn every_sign_is_said_by_at_least() {
    let hand = yard_compare(YOU, "Hand", r#"{"kind":"Any"}"#, 1);
    let least = StaticCond::HandAtLeast;
    let not = |n| StaticCond::Not(Box::new(least(n)));
    for (sign, n, want) in [
        ("Greater", 2, least(3)),
        ("Less", 2, not(2)),
        ("LessOrEqual", 2, not(3)),
        ("Equal", 0, not(1)),
        ("Equal", 2, StaticCond::All(vec![least(2), not(3)])),
    ] {
        assert_eq!(lower_cond(&compared(&hand, sign, n)), Ok(want), "{sign} {n}");
    }
}

/// CR 102.2: no opponent, or every opponent, meets a condition: the negation of some opponent who
/// meets it, or fails it.
#[test]
fn a_number_of_opponents_is_none_some_or_all() {
    let bound = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;
    let one = yard_compare(bound, "Hand", r#"{"kind":"Any"}"#, 1);
    let count = |test: &str| {
        format!(
            r#"{{"kind":"Compare","args":{{"left":{{"kind":"CountPlayers","args":{{"kind":"Intersection","args":[{OPPONENTS},{{"kind":"Matching","args":{{"binding":0,"condition":{one}}}}}]}}}},"test":{{"kind":"Compare","args":{test}}}}}}}"#
        )
    };
    let some = |c| StaticCond::SomePlayer(PlayerSet::Opponents(PlayerRef::You), Box::new(c));
    let not = |c| StaticCond::Not(Box::new(c));
    let hand = || StaticCond::HandAtLeast(1);
    let none = r#"{"comparison":"Equal","value":{"kind":"Constant","args":0}}"#;
    assert_eq!(lower_cond(&count(none)), Ok(not(some(hand()))));
    let least = r#"{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":1}}"#;
    assert_eq!(lower_cond(&count(least)), Ok(some(hand())));
    let all = format!(
        r#"{{"comparison":"Equal","value":{{"kind":"CountPlayers","args":{OPPONENTS}}}}}"#
    );
    assert_eq!(lower_cond(&count(&all)), Ok(not(some(not(hand())))));
    let two = r#"{"comparison":"GreaterOrEqual","value":{"kind":"Constant","args":2}}"#;
    assert_eq!(refused(&count(two)), "Condition::Compare");
}
