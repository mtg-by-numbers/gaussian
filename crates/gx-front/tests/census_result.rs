//! The census's field tally (#3536, #6229) over the `result` members and the
//! last of the tail: an instruction's own result a lane folds away, a player
//! or a filter matched equal to one the lowering read, and rewritten copies a
//! lane lowered in the release's place (a gift's or a spree mode's branch, a
//! card type's arms, folded instruction lists). Every face here is invented;
//! each test fails on the lowering before this change.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_front::{fields, toggle};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn schema_json() -> Value {
    json(r#"{"schema":{"types":{}}}"#)
}

/// An invented face with `abilities` (a JSON list), card types `types`, mana
/// cost `cost` and `pt`.
fn standin_cost(types: &str, cost: &str, abilities: &str, pt: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":{abilities},"characteristics":{{"card_types":{types},"color_indicator":[],
        "defense":null,"loyalty":null,"mana_cost":{cost},"power_toughness":{pt},
        "subtypes":[],"supertypes":[]}},"name":"Standin Result","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-result".into(),
        face_index: 0,
        name: "Standin Result".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: if pt == "null" { "Absent" } else { "Known" }.into(),
        meld: None,
        pool: true,
        card,
    }
}

/// [`standin_cost`] costing {3}.
fn standin(types: &str, abilities: &str, pt: &str) -> FaceRec {
    standin_cost(types, r#"[{"Generic":3}]"#, abilities, pt)
}

/// The refusals of `f`, as the census judges it; empty when it lowers.
fn refusals(f: &FaceRec) -> Vec<String> {
    lower::judge(&Schema::new(&schema_json()).expect("schema"), f).err().unwrap_or_default()
}

/// The unread paths the census keeps for `f`, which must lower.
fn census_unread(f: &FaceRec) -> Vec<String> {
    let s = schema_json();
    let schema = Schema::new(&s).expect("schema");
    let (verdict, tally) =
        fields::tallied(|| toggle::with(None, || lower::judge(&schema, f).map(|_| ())));
    verdict.expect("the face lowers");
    tally[&(f.oracle_id.clone(), f.face_index)].clone()
}

/// An `Effect` instruction of `operation` with result `r`.
fn eff(operation: &str, r: u32) -> String {
    format!(r#"{{"kind":"Effect","args":{{"operation":{operation},"result":{r}}}}}"#)
}

/// No result: an id at `0x8000_0000` and above is read by no instruction.
const NONE: u32 = u32::MAX;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const ME: &str = r#"{"kind":"AbilityController"}"#;
const T0: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Battlefield"}}"#;
const ATTACKS: &str = r#"{"Object":{"event":"Attacks","objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
const TOP_ONE: &str = r#"{"kind":"Take","args":{"count":{"kind":"Constant","args":1},"from":"Top",
  "objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
    "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;
const FACE_UP: &str = r#"{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}}"#;
const DRAW: &str = r#"{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#;

/// A battlefield arrival under `controller` (a `Player` node or a string).
fn arrival(controller: &str, tapped: bool) -> String {
    format!(
        r#"{{"Battlefield":{{"arrival":{{"controller":null,"counters":[],"states":[],"tapped":{tapped}}},
        "controller":{controller}}}}}"#
    )
}

/// A spell of `targets` and `instructions`.
fn spell(targets: &str, instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        instructions.join(",")
    )
}

/// A trigger on `event` with `instructions`.
fn trigger(event: &str, instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{}]}},"event":{event},"intervening_if":null,
        "limits":{{"per_turn":null,"total":null}}}}}}"#,
        instructions.join(",")
    )
}

/// The target spec of one `filter` object of `kind` at slot 0.
fn object_target(filter: &str, kind: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},
        "distribute":null,"filter":{filter},"kind":{{"Object":{kind}}},"players":null,"slot":0}}"#
    )
}

/// A creature permanent as a target's kind.
const PERMANENT: &str = r#"{"kind":"Permanent","zones":["Battlefield"]}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;

/// "Draw a card; then if you control a creature, exile the top card of your
/// library and you may play it this turn", the
/// permission's own result `own`.
fn impulse(own: u32) -> FaceRec {
    let exile = eff(&format!(r#"{{"kind":"Move","args":{{"destination":{FACE_UP},"objects":{TOP_ONE},"qualifiers":[]}}}}"#), 0);
    let permit = eff(
        &format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Players":{YOU}}},
            "changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"Either",
              "cards":{{"kind":"One","args":{{"kind":"Result","args":{{"index":0,"phase":"After","result":0}}}}}},
              "cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["Exile"],"terms":null}}}}}}],
            "duration":"EndOfTurn","evaluation":"LiveObjects","source":{{"kind":"Source"}}}}}}"#
        ),
        own,
    );
    let iff = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{
          "kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},
          {{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}},"kind":"Permanent",
          "scope":{{"Shared":"Battlefield"}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual",
          "value":{{"kind":"Constant","args":1}}}}}}}}}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{exile},{permit}]}}}}}}"#
    );
    standin(r#"["Sorcery"]"#, &format!("[{}]", spell("", &[eff(DRAW, NONE), iff])), "null")
}

/// CR 608.2c (#6229): the impulse pair folds into one effect with no result
/// of its own, so the permission's result is read by nothing. With an id that
/// something may read they are an exile and a permission of its cards.
#[test]
fn an_impulse_permission_reads_its_own_result() {
    assert_eq!(census_unread(&impulse(NONE - 1)), Vec::<String>::new());
    assert_eq!(refusals(&impulse(3)), Vec::<String>::new());
}

/// "Kicker {1}. Prevent the next 3 damage that would be dealt to any target
/// this turn" (paid or not),
/// the shield's own instruction's result `inner`.
fn shield(inner: u32) -> FaceRec {
    let prevent = eff(r#"{"kind":"ModifyEvent","args":{"change":{"PreventDamage":"All"}}}"#, inner);
    let create = eff(
        &format!(
            r#"{{"kind":"CreateReplacement","args":{{"body":{{"instructions":[{prevent}]}},"duration":"EndOfTurn",
            "event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any","recipients":{{"Target":{{"index":0,"slot":0}}}},
              "source_kind":"Any","sources":{{"kind":"Any"}},"subject":"Recipient"}}}},
            "limit":{{"TotalDamage":{{"kind":"Constant","args":3}}}}}}}}"#
        ),
        NONE - 1,
    );
    let target = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
      "distribute":null,"filter":{"kind":"Any"},"kind":"DamageRecipient","players":null,"slot":0}"#;
    let unpaid = spell(target, std::slice::from_ref(&create));
    let paid = spell(target, &[create]);
    let kicker = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"CostBranch","args":{{"cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}}]}},
        "keyword":"Kicker","paid":{paid},"unpaid":{unpaid}}}}},"label":null,"reminder":true}}}}"#
    );
    standin(r#"["Instant"]"#, &format!("[{kicker}]"), "null")
}

/// CR 615.5 (#6229): what a shield prevented, read by a later instruction, has
/// no place in the shield row, so its result is read by nothing; an id
/// something reads refuses.
#[test]
fn a_prevention_shield_reads_its_inner_result() {
    assert_eq!(census_unread(&shield(NONE)), Vec::<String>::new());
    assert!(refusals(&shield(2)).contains(&"shape:prevention result".to_owned()));
}

/// CR 110.2a, 608.2d (#6229): "exile target creature an opponent controls;
/// that player may put a land card from their hand onto the battlefield": the
/// arrival's controller is the chooser, read where the chooser lowers.
#[test]
fn an_arrival_under_the_chooser_reads_the_chooser() {
    let theirs = format!(r#"{{"kind":"ControllerOf","args":{T0}}}"#);
    let exile = eff(&format!(r#"{{"kind":"Move","args":{{"destination":{FACE_UP},"objects":{{"kind":"One","args":{T0}}},"qualifiers":[]}}}}"#), NONE);
    let choose = eff(
        &format!(
            r#"{{"kind":"ChooseObjects","args":{{"constraints":[],"count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},
            "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"CardType","args":"Land"}},"kind":"Card",
              "scope":{{"Players":{{"players":{{"kind":"One","args":{theirs}}},"zone":"Hand"}}}}}}}},"player":{theirs}}}}}"#
        ),
        0,
    );
    let put = eff(
        &format!(
            r#"{{"kind":"Move","args":{{"destination":{},"objects":{{"kind":"Selected","args":0}},"qualifiers":[]}}}}"#,
            arrival(&format!(r#"{{"Player":{theirs}}}"#), false)
        ),
        NONE - 1,
    );
    let may = format!(
        r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{choose},{put}]}},"decider":{theirs}}}}}"#
    );
    let theirs_only = r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
      {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]}"#;
    let target = object_target(theirs_only, PERMANENT);
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell(&target, &[exile, may])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 701.20a (#6229): "reveal cards from the top of your library until you
/// reveal one that shares a card type with target creature; put it into your
/// hand and the rest on the bottom in a random order": the card put away is the
/// one revealed, its filter matched equal to the reveal's.
#[test]
fn a_card_revealed_until_reads_its_filter() {
    let shares = format!(r#"{{"kind":"Shares","args":{{"property":"CardTypes","with":{T0}}}}}"#);
    let until = eff(
        &format!(r#"{{"kind":"RevealUntil","args":{{"at_most":null,"count":{{"kind":"Constant","args":1}},"filter":{shares},"library":{ME}}}}}"#),
        0,
    );
    let put = eff(
        &format!(
            r#"{{"kind":"Move","args":{{"destination":{HAND},"objects":{{"kind":"Matching","args":{{"filter":{shares},
            "objects":{{"kind":"Observed","args":0}}}}}},"qualifiers":[]}}}}"#
        ),
        1,
    );
    let rest = eff(
        r#"{"kind":"ReorderLibrary","args":{"chooser":{"kind":"AbilityController"},"end":"Bottom",
          "library_owner":{"kind":"AbilityController"},"objects":{"kind":"InZone","args":{"objects":{"kind":"Difference",
            "args":{"excluding":{"kind":"Union","args":[{"kind":"Transition","args":{"phase":"Before","result":1}}]},
            "objects":{"kind":"Observed","args":0}}},"zone":"Library"}},"order":"Random"}}"#,
        NONE,
    );
    let target = object_target(CREATURE, PERMANENT);
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell(&target, &[until, put, rest])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// A gift branch: return target creature card from your graveyard to the
/// battlefield, and when `reads` you gain 3 life if it is not legendary.
fn gift_branch(reads: bool) -> String {
    let target = object_target(
        r#"{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},{"kind":"InZone","args":{"Players":{
          "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Graveyard"}}}]}"#,
        r#"{"kind":"Card","zones":["Graveyard"]}"#,
    );
    let back = eff(
        &format!(
            r#"{{"kind":"Move","args":{{"destination":{},"objects":{{"kind":"One","args":{T0}}},"qualifiers":[]}}}}"#,
            arrival(&format!(r#"{{"Player":{ME}}}"#), false)
        ),
        if reads { 0 } else { NONE },
    );
    let mut ins = vec![back];
    if reads {
        let gain = eff(r#"{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":3},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#, NONE);
        ins.push(format!(
            r#"{{"kind":"If","args":{{"condition":{{"kind":"ObjectMatches","args":{{"filter":{{"kind":"Not",
              "args":{{"kind":"Supertype","args":"Legendary"}}}},"object":{{"kind":"Result","args":{{"index":0,"phase":"After","result":0}}}}}}}},
            "otherwise":{{"instructions":[]}},"then":{{"instructions":[{gain}]}}}}}}"#
        ));
    }
    spell(&target, &ins)
}

/// CR 702.174a, 608.2c (#6229): a promised branch that reads what its own move
/// made is lowered from a copy with that read marked; what lowering the copy
/// read is the branch's.
#[test]
fn a_promised_branch_reads_its_rewritten_body() {
    let gift = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Gift","args":{{"gift":[{{"instructions":[{}]}}],
        "promised":{},"unpromised":{}}}}},"label":null,"reminder":true}}}}"#,
        eff(r#"{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"GiftedPlayer"}}}}"#, NONE),
        gift_branch(true),
        gift_branch(false)
    );
    let f = standin(r#"["Sorcery"]"#, &format!("[{gift}]"), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 207.2c (#6229): "{2}: this creature gains 'Standin — whenever this
/// creature attacks, you gain 1 life' until end of turn": the ability word of a
/// granted ability carries no rule, read as the wrapper is peeled.
#[test]
fn a_granted_ability_word_is_read() {
    let gain = eff(r#"{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#, NONE);
    let given = format!(
        r#"{{"kind":"GrantAbility","args":{{"kind":"WithPresentation","args":{{"ability":{},"label":"Standin","reminder":false}}}}}}"#,
        trigger(ATTACKS, &[gain])
    );
    let gains = eff(
        &format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
            "changes":[{given}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}"#
        ),
        NONE,
    );
    let ability = format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{gains}]}},
        "cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},"limits":{{"activators":null,"condition":null,"keyword":null,
          "modifiers":[],"once":false,"once_each_turn":false,"sorcery":false}},"origin":"Ordinary"}}}}"#
    );
    let f = standin(r#"["Creature"]"#, &format!("[{ability}]"), "[2,2]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 702.172a, 608.2c (#6229): a spree mode "choose a creature you control; it
/// gains indestructible until end of turn" reads its own choice, lowered from
/// a copy with that read marked; what lowering the copy read is the mode's.
#[test]
fn a_spree_mode_reads_what_it_chose() {
    let mode = |body: &[String], generic: u8| {
        format!(r#"{{"ability":{},"cost":{{"parts":[{{"Mana":[{{"Generic":{generic}}}]}}]}}}}"#, spell("", body))
    };
    let choose = eff(
        r#"{"kind":"ChooseObjects","args":{"constraints":[],"count":{"AsManyAsCan":{"kind":"Constant","args":1}},
          "objects":{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},"kind":"Permanent",
            "scope":{"Shared":"Battlefield"}}},"player":{"kind":"AbilityController"}}}"#,
        0,
    );
    let keep = eff(
        r#"{"kind":"CreateContinuousEffect","args":{"affected":{"Objects":{"kind":"One","args":{"kind":"Result",
          "args":{"index":0,"phase":"After","result":0}}}},"changes":[{"kind":"GrantKeyword","args":{"kind":"Indestructible"}}],
          "duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}}"#,
        NONE,
    );
    let spree = format!(
        r#"{{"kind":"WithPresentation","args":{{"ability":{{"kind":"Spree","args":{{"modes":[{},{}]}}}},
        "label":null,"reminder":true}}}}"#,
        mode(&[eff(DRAW, NONE)], 1),
        mode(&[choose, keep], 2)
    );
    let f = standin(r#"["Instant"]"#, &format!("[{spree}]"), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// "If a creature an opponent controls would die, exile it instead; when you
/// do, create a 1/1 green Insect token": the reflexive trigger's `performed`
/// and its targets `targets`.
fn exile_instead(performed: u32, targets: &str) -> FaceRec {
    let exile = eff(
        &format!(r#"{{"kind":"Move","args":{{"destination":{FACE_UP},"objects":{{"kind":"One","args":{{"kind":"EventSubject"}}}},"qualifiers":[]}}}}"#),
        0,
    );
    let insect = eff(
        &format!(
            r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},
            "players":{YOU},"tokens":[{{"amount":{{"kind":"Constant","args":1}},"recipe":{{"Defined":{{"abilities":[],
              "abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,
              "colors":["Green"],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":1}},
              {{"kind":"Constant","args":1}}],"subtypes":["Insect"],"supertypes":[]}}}},"words":"CreatingEffect"}}]}}}}"#
        ),
        NONE,
    );
    let when = eff(
        &format!(
            r#"{{"kind":"ReflexiveTrigger","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
            "body":{{"instructions":[{insect}]}},"condition":null,"performed":{performed}}}}}"#
        ),
        NONE - 1,
    );
    let ability = format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield","body":{{"instructions":[{exile},{when}]}},
        "event":{{"ZoneChange":{{"from":"Battlefield","objects":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},
          {{"kind":"ControlledBy","args":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}}}}]}},"to":"Graveyard"}}}}}}}}"#
    );
    standin(r#"["Enchantment"]"#, &format!("[{ability}]"), "null")
}

/// CR 603.12 (#6229): "when you do" is the exile just made and its trigger
/// targets nothing; a trigger on another result, or one with a target, is not
/// that rider and keeps its refusal.
#[test]
fn a_reflexive_rider_reads_the_move_it_follows() {
    assert_eq!(census_unread(&exile_instead(0, "")), Vec::<String>::new());
    assert!(!refusals(&exile_instead(5, "")).is_empty());
    assert!(!refusals(&exile_instead(0, &object_target(CREATURE, PERMANENT))).is_empty());
}

/// CR 701.20a (#6229): "reveal the top card of your library; if it is a land
/// card, put it onto the battlefield": the move's own reveal flag changes
/// nothing once the card is revealed, read as such.
#[test]
fn a_revealed_top_card_reads_its_move_reveal_flag() {
    let reveal = eff(&format!(r#"{{"kind":"Reveal","args":{{"objects":{TOP_ONE}}}}}"#), NONE - 1);
    let put = eff(
        &format!(
            r#"{{"kind":"MoveTopCard","args":{{"actor":{YOU},"cards":{{"kind":"CardType","args":"Land"}},
            "destination":{},"reveal":false}}}}"#,
            arrival(r#""Owner""#, false)
        ),
        NONE,
    );
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell("", &[reveal, put])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 107.3m, 701.20a (#6229): "when this creature enters, reveal the top X
/// cards of your library; put any number of artifact cards with mana value X or
/// less from among them onto the battlefield, the rest on the bottom in a
/// random order": the pick reads the cast X as X, a rewrite whose read is the
/// pick's.
#[test]
fn a_revealed_pick_reads_its_cast_x_test() {
    let x = r#"{"kind":"CastX","args":{"kind":"Source"}}"#;
    let reveal = eff(
        &format!(
            r#"{{"kind":"Reveal","args":{{"objects":{{"kind":"Take","args":{{"count":{x},"from":"Top",
            "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{
              "players":{YOU},"zone":"Library"}}}}}}}}}}}}}}}}"#
        ),
        0,
    );
    let onto = arrival(&format!(r#"{{"Player":{ME}}}"#), false);
    let pick = eff(
        &format!(
            r#"{{"kind":"ChooseObjects","args":{{"constraints":[{{"CanMoveTo":{{"destination":{onto}}}}}],
            "count":"AnyNumber","objects":{{"kind":"Matching","args":{{"filter":{{"kind":"AllOf","args":[
              {{"kind":"CardType","args":"Artifact"}},{{"kind":"Property","args":{{"property":"ManaValue",
              "test":{{"kind":"Compare","args":{{"comparison":"LessOrEqual","value":{x}}}}}}}}}]}},
            "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}}}}},
            "player":{ME}}}}}"#
        ),
        1,
    );
    let put = eff(
        &format!(r#"{{"kind":"Move","args":{{"destination":{onto},"objects":{{"kind":"Selected","args":1}},"qualifiers":[]}}}}"#),
        2,
    );
    let rest = eff(
        r#"{"kind":"ReorderLibrary","args":{"chooser":{"kind":"AbilityController"},"end":"Bottom",
          "library_owner":{"kind":"AbilityController"},"objects":{"kind":"InZone","args":{"objects":{"kind":"Difference",
            "args":{"excluding":{"kind":"Union","args":[{"kind":"Transition","args":{"phase":"Before","result":2}}]},
            "objects":{"kind":"Observed","args":0}}},"zone":"Library"}},"order":"Random"}}"#,
        NONE,
    );
    let ability = trigger(ENTERS, &[reveal, pick, put, rest]);
    let cost = r#"["X",{"Color":"Green"}]"#;
    let f = standin_cost(r#"["Creature"]"#, cost, &format!("[{ability}]"), "[1,1]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 701.20b, 608.2d (#6229): "when this creature enters, reveal the top card
/// of your library and gain 1 life; you may put it onto the battlefield tapped
/// if it is a land card; if it is still on top, draw a card": the pick folds into one
/// instruction, and the test after it reads the top card again.
#[test]
fn a_still_on_top_test_reads_its_condition() {
    let reveal = eff(&format!(r#"{{"kind":"Reveal","args":{{"objects":{TOP_ONE}}}}}"#), 0);
    let onto = arrival(&format!(r#"{{"Player":{ME}}}"#), true);
    let pick = eff(
        &format!(
            r#"{{"kind":"ChooseObjects","args":{{"constraints":[{{"CanMoveTo":{{"destination":{onto}}}}}],
            "count":{{"UpTo":{{"kind":"Constant","args":1}}}},"objects":{{"kind":"Matching","args":{{
              "filter":{{"kind":"CardType","args":"Land"}},"objects":{{"kind":"InZone","args":{{
              "objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}}}}},"player":{ME}}}}}"#
        ),
        1,
    );
    let put = eff(
        &format!(r#"{{"kind":"Move","args":{{"destination":{onto},"objects":{{"kind":"Selected","args":1}},"qualifiers":[]}}}}"#),
        NONE - 1,
    );
    let still = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{
          "kind":"Matching","args":{{"filter":{{"kind":"InSet","args":{TOP_ONE}}},"objects":{{"kind":"Observed","args":0}}}}}}}},
          "test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}}}}"#,
        eff(DRAW, NONE - 2)
    );
    let gain = eff(r#"{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}"#, NONE - 3);
    let ins = [reveal, gain, pick, put, still];
    let f = standin(r#"["Creature"]"#, &format!("[{}]", trigger(ENTERS, &ins)), "[2,2]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 608.2d, 205.2a (#6229): "choose artifact or land; tap all untapped
/// permanents of that type target player controls, or untap all tapped ones":
/// each card type's arm is the choice after it with that type named, so what
/// lowering each arm read is the choice's.
#[test]
fn a_chosen_card_type_reads_each_arm() {
    let choose = eff(
        &format!(
            r#"{{"kind":"ChooseValue","args":{{"choosers":{YOU},"kind":"CardType","terms":{{
              "count":{{"Exactly":{{"kind":"Constant","args":1}}}},"except":[],"options":[
              {{"kind":"Vocabulary","args":{{"family":"CardType","form":"Artifact"}}}},
              {{"kind":"Vocabulary","args":{{"family":"CardType","form":"Land"}}}}],
              "ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}"#
        ),
        NONE,
    );
    let set = |state: &str, tapped: bool, r: u32| {
        eff(
            &format!(
                r#"{{"kind":"SetTapped","args":{{"objects":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[
                  {{"kind":"Chosen","args":"CardType"}},{{"kind":"ControlledBy","args":{{"kind":"One","args":{T0}}}}},{state}]}},
                  "kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}},"tapped":{tapped}}}}}"#
            ),
            r,
        )
    };
    let either = format!(
        r#"{{"kind":"ChooseOne","args":{{"decider":{ME},"offered":null,"options":[{{"instructions":[{}]}},
        {{"instructions":[{}]}}]}}}}"#,
        set(r#"{"kind":"Not","args":{"kind":"Tapped"}}"#, true, NONE - 1),
        set(r#"{"kind":"Tapped"}"#, false, NONE - 2)
    );
    let player = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
      "distribute":null,"filter":{"kind":"Any"},"kind":"Player","players":{"kind":"All"},"slot":0}"#;
    let f = standin(r#"["Instant"]"#, &format!("[{}]", spell(player, &[choose, either])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 603.7c, 611.2a (#6229): "whenever this creature attacks or enters,
/// exile the top two cards of your library; you may play them until your next
/// end step; at the beginning of that end step, it deals 1 damage to each
/// opponent for each card exiled this way": the pair folds into one
/// instruction and the delayed trigger holds the cards, so the lists are lined
/// up again to credit the trigger's body.
#[test]
fn a_held_exile_reads_its_delayed_body() {
    let two = r#"{"kind":"Take","args":{"count":{"kind":"Constant","args":2},"from":"Top",
      "objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
        "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}"#;
    let exile = eff(&format!(r#"{{"kind":"Move","args":{{"destination":{FACE_UP},"objects":{two},"qualifiers":[]}}}}"#), 0);
    let them = r#"{"kind":"Transition","args":{"phase":"After","result":0}}"#;
    let end_step = format!(r#"{{"players":{YOU},"point":"EndStepBegins"}}"#);
    let permit = eff(
        &format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Players":{YOU}}},
            "changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"Either",
              "cards":{{"kind":"Zone","args":{{"filter":{{"kind":"InSet","args":{them}}},"kind":"Card","scope":{{"Shared":"Exile"}}}}}},
              "cast_effects":null,"counter_payment":null,"filter":{{"kind":"Any"}},"origins":["Exile"],"terms":null}}}}}}],
            "duration":{{"UntilNext":{end_step}}},"evaluation":"LiveObjects","source":{{"kind":"Source"}}}}}}"#
        ),
        NONE,
    );
    let damage = eff(
        &format!(
            r#"{{"kind":"DealDamage","args":{{"additional":[],"amount":{{"kind":"CountObjects","args":{them}}},
            "preventable":true,"recipients":{{"kind":"Players","args":{{"kind":"OpponentsOf","args":{ME}}}}},
            "rider":null,"source":{{"kind":"Source"}}}}}}"#
        ),
        NONE - 1,
    );
    let later = eff(
        &format!(
            r#"{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{damage}]}},"event":{{"Turn":{end_step}}},
            "expires":null,"intervening_if":null,"start":"Immediately"}}}}"#
        ),
        NONE - 2,
    );
    let event = format!(r#"{{"AnyOf":[{ATTACKS},{ENTERS}]}}"#);
    let f = standin(r#"["Creature"]"#, &format!("[{}]", trigger(&event, &[exile, permit, later])), "[4,4]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}
