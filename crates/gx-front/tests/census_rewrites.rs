//! The census's field tally (#3536, #6229) over members a lowering decides with
//! through a rewritten copy or a judgement it never read: a mode's or a kicked
//! branch's spread or shifted targets, the default terms of a cast, the place a
//! pick must be able to reach, the object a conniver's controller is named by,
//! and the conditions read with a bound player as someone else. Every face here
//! is invented; each test fails on the lowering before this change.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_front::{fields, toggle};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// `f` judged as the census judges it, outside a tally.
fn judge(f: &FaceRec) -> Result<lower::Lowered, Vec<String>> {
    let s = json(r#"{"schema":{"types":{}}}"#);
    lower::judge(&Schema::new(&s).expect("schema"), f)
}

/// An invented face with `abilities` (a JSON list), card types `types` and `pt`.
fn standin(types: &str, abilities: &str, pt: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":{abilities},"characteristics":{{"card_types":{types},"color_indicator":[],
        "defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":{pt},
        "subtypes":[],"supertypes":[]}},"name":"Standin Rewrite","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-rewrite".into(),
        face_index: 0,
        name: "Standin Rewrite".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: if pt == "null" { "Absent" } else { "Known" }.into(),
        meld: None,
        pool: true,
        card,
    }
}

/// The unread paths the census keeps for `f`, which must lower.
fn census_unread(f: &FaceRec) -> Vec<String> {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    let (verdict, tally) =
        fields::tallied(|| toggle::with(None, || lower::judge(&schema, f).map(|_| ())));
    verdict.expect("the face lowers");
    tally[&(f.oracle_id.clone(), f.face_index)].clone()
}

/// One instruction: `operation` with no result.
fn effect(operation: &str) -> String {
    format!(r#"{{"kind":"Effect","args":{{"operation":{operation},"result":4294967295}}}}"#)
}

/// One target spec at `slot` counted by `count`, of permanents passing `filter`.
fn target(slot: u8, count: &str, filter: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,"filter":{filter},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":{slot}}}"#
    )
}

const ONE: &str = r#"{"Exactly":{"kind":"Constant","args":1}}"#;
const CREATURE: &str = r#"{"kind":"CardType","args":"Creature"}"#;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const MANA: &str = r#"{"parts":[{"Mana":[{"Generic":2}]}]}"#;

/// A spell or kicked branch's `Spell` with `targets` and `instructions`.
fn spell(targets: &[String], instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        targets.join(","),
        instructions.join(",")
    )
}

/// An invented instant: choose one, you gain 2 life, or tap up to two target
/// creatures.
fn tapper_modes() -> FaceRec {
    let gain = effect(&format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":2}},"players":{YOU}}}}}"#
    ));
    let tap = effect(r#"{"kind":"SetTapped","args":{"objects":{"kind":"Targets","args":0},"tapped":true}}"#);
    let up_to_two = target(0, r#"{"UpTo":{"kind":"Constant","args":2}}"#, CREATURE);
    let option = |targets: &str, body: &str| {
        format!(
            r#"{{"announcement":{{"modes":null,"targets":[{targets}]}},"body":{{"instructions":[{body}]}},
            "requires":null,"weight":1}}"#
        )
    };
    let ability = format!(
        r#"[{{"kind":"Spell","args":{{"announcement":{{"targets":[],"modes":{{"budget":null,
        "count":{{"maximum":{{"kind":"Constant","args":1}},"minimum":{{"kind":"Constant","args":1}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[{},{}],"rules":{{"acceptance":"Required","availability":"Any",
        "repetition":"OnceEach","surcharge":null,"targets":"MayShare"}}}}}},
        "body":{{"instructions":[]}}}}}}]"#,
        option("", &gain),
        option(&up_to_two, &tap)
    );
    standin(r#"["Instant"]"#, &ability, "null")
}

/// CR 700.2c, 601.2c (#6229): a mode's "up to two targets" spreads to two places
/// and its `Targets` becomes their union; the mode reads that copy, so the
/// census credits the release's `objects`.
#[test]
fn a_spread_mode_word_reads_its_targets() {
    assert_eq!(census_unread(&tapper_modes()), Vec::<String>::new());
}

/// An invented creature: once each of your turns, you may cast a creature
/// spell from your graveyard, its `flash` term `flash`.
fn yard_caster(flash: bool) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"Static","args":{{"kind":"Ordinary","affected":{{"Players":{YOU}}},
        "changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"CastSpell",
        "cards":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{
          "players":{{"kind":"One","args":{{"kind":"Affected"}}}},"zone":"Graveyard"}}}}}}}},
        "cast_effects":null,"counter_payment":null,"filter":{CREATURE},"origins":["Graveyard"],
        "terms":{{"cast_filter":null,"condition":null,"cost":"Normal","during":{YOU},"effects":[],
          "face_down":null,"flash":{flash},"into_exile":false,"limit":{{"EachTurn":1}},
          "may_look":false,"spend_as":null,"then":null}}}}}}}}]}}}}]"#
    );
    standin(r#"["Creature"]"#, &ability, "[2,2]")
}

/// CR 601.3, 118.9 (#6229): the permission holds each other term at its
/// default, so it reads them; a flash permission is not that rule and refuses.
#[test]
fn a_permission_reads_the_terms_it_holds_at_their_defaults() {
    assert_eq!(census_unread(&yard_caster(false)), Vec::<String>::new());
    assert!(judge(&yard_caster(true)).is_err());
}

/// An invented sorcery: exile the top card of your library; you may cast it,
/// and if you don't, each opponent loses 1 life.
fn cast_or_drain() -> FaceRec {
    let exile = r#"{"kind":"Effect","args":{"operation":{"kind":"Move","args":{
      "destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
      "objects":{"kind":"Take","args":{"count":{"kind":"Constant","args":1},"from":"Top",
        "objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
          "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}},
      "qualifiers":[]}},"result":0}}"#;
    let cast = effect(&format!(
        r#"{{"kind":"PlayCards","args":{{"action":"CastSpell","actor":{YOU},
        "cards":{{"kind":"One","args":{{"kind":"Result","args":{{"index":0,"phase":"After","result":0}}}}}},
        "count":{ONE},"group":null,"terms":{{"cast_filter":null,"condition":null,"cost":"Normal",
        "during":null,"effects":[],"face_down":null,"flash":false,"into_exile":false,"limit":null,
        "may_look":false,"spend_as":null,"then":null}}}}}}"#
    ));
    let pay = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"PayCost","args":{{"cost":{{"parts":[
        {{"PlayerAction":{{"body":{{"instructions":[{cast}]}},"player":{{"kind":"AbilityController"}}}}}}]}},
        "optional":true,"player":{{"kind":"AbilityController"}}}}}},"result":1}}}}"#
    );
    let drain = effect(
        r#"{"kind":"LoseLife","args":{"amount":{"kind":"Constant","args":1},
        "players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}}"#,
    );
    let declined = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Not","args":{{"kind":"PaymentChosen","args":1}}}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{drain}]}}}}}}"#
    );
    standin(r#"["Sorcery"]"#, &format!("[{}]", spell(&[], &[exile.into(), pay, declined])), "null")
}

/// CR 118.9, 608.2g (#6229): the cast offered as a payment holds its other
/// terms at their defaults, so it reads them.
#[test]
fn a_cast_paid_for_by_an_action_reads_its_terms() {
    assert_eq!(census_unread(&cast_or_drain()), Vec::<String>::new());
}

/// An invented creature: when it enters, reveal the top four cards of your
/// library; put a land card from among them onto the battlefield, the rest into
/// your graveyard.
fn land_finder() -> FaceRec {
    let bf = r#"{"Battlefield":{"arrival":{"controller":null,"counters":[],"states":[],"tapped":false},
      "controller":{"Player":{"kind":"AbilityController"}}}}"#;
    let reveal = r#"{"kind":"Effect","args":{"operation":{"kind":"Reveal","args":{"objects":{
      "kind":"Take","args":{"count":{"kind":"Constant","args":4},"from":"Top","objects":{"kind":"Zone",
      "args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
        "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}}},"result":0}}"#;
    let choose = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"ChooseObjects","args":{{
        "constraints":[{{"CanMoveTo":{{"destination":{bf}}}}}],"count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},
        "objects":{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Land"}},
          "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Observed","args":0}},"zone":"Library"}}}}}}}},
        "player":{{"kind":"AbilityController"}}}}}},"result":1}}}}"#
    );
    let put = format!(
        r#"{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{"destination":{bf},
        "objects":{{"kind":"Selected","args":1}},"qualifiers":[]}}}},"result":2}}}}"#
    );
    let rest = effect(
        r#"{"kind":"Move","args":{"destination":{"OwnersGraveyard":{"counters":[],"states":[]}},
        "objects":{"kind":"InZone","args":{"zone":"Library","objects":{"kind":"Difference","args":{
          "excluding":{"kind":"Union","args":[{"kind":"Transition","args":{"phase":"Before","result":2}}]},
          "objects":{"kind":"Observed","args":0}}}}},"qualifiers":[]}}"#,
    );
    let ability = format!(
        r#"[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{reveal},{choose},{put},{rest}]}},
        "event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
          "to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}]"#
    );
    standin(r#"["Creature"]"#, &ability, "[3,3]")
}

/// CR 608.2d (#6229): the pick must be able to go where the take puts it, the
/// place the take lowers; what the take read of it is the constraint's.
#[test]
fn a_pick_that_must_reach_the_battlefield_reads_that_place() {
    assert_eq!(census_unread(&land_finder()), Vec::<String>::new());
}

/// An invented creature: when it enters, target creature you control connives.
fn conniver() -> FaceRec {
    let you_control = format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"ControlledBy","args":{YOU}}}]}}"#
    );
    let it = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let connive = effect(&format!(
        r#"{{"kind":"Keyword","args":{{"action":{{"Connive":{{"amount":null,"object":{it}}}}},
        "actor":{{"kind":"One","args":{{"kind":"ControllerOf","args":{it}}}}}}}}}"#
    ));
    let ability = format!(
        r#"[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{connive}]}},
        "event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
          "to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}]"#,
        target(0, ONE, &you_control)
    );
    standin(r#"["Creature"]"#, &ability, "[1,3]")
}

/// CR 701.50a (#6229): the conniver's controller is named by the same target;
/// what the lowering read of that target is the actor's.
#[test]
fn a_conniving_target_reads_its_controller() {
    assert_eq!(census_unread(&conniver()), Vec::<String>::new());
}

/// A spell's `CostBranch` of `keyword` over `paid` and `unpaid` (`Spell`s).
fn branched(keyword: &str, paid: &str, unpaid: &str) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"CostBranch","args":{{"cost":{MANA},"keyword":"{keyword}","paid":{paid},
        "unpaid":{unpaid}}}}}]"#
    );
    standin(r#"["Sorcery"]"#, &ability, "null")
}

/// Return `objects` to its owner's hand.
fn bounce(objects: &str) -> String {
    effect(&format!(
        r#"{{"kind":"Move","args":{{"destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},
        "objects":{objects},"qualifiers":[]}}}}"#
    ))
}

const TARGET0: &str = r#"{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}"#;

/// CR 702.33d, 601.2c (#6229): a kicked branch's "two targets" spread to two
/// places, its `Targets` their union; the branch reads that copy, so the census
/// credits the release's operation.
#[test]
fn a_kicked_word_reads_its_spread_targets() {
    let two = target(0, r#"{"Exactly":{"kind":"Constant","args":2}}"#, CREATURE);
    let paid = spell(&[two], &[bounce(r#"{"kind":"Targets","args":0}"#)]);
    let unpaid = spell(&[target(0, ONE, CREATURE)], &[bounce(TARGET0)]);
    assert_eq!(
        census_unread(&branched("Kicker", &paid, &unpaid)),
        Vec::<String>::new()
    );
}

/// CR 702.148a (#6229): the cleaved branch's own target comes after the
/// unpaid branch's, so its body lowers with its slot moved; the census credits
/// the release's body from that copy.
#[test]
fn a_cleaved_body_reads_its_moved_slots() {
    let yours = format!(
        r#"{{"kind":"AllOf","args":[{CREATURE},{{"kind":"ControlledBy","args":{YOU}}}]}}"#
    );
    let paid = spell(&[target(0, ONE, CREATURE)], &[bounce(TARGET0)]);
    let unpaid = spell(&[target(0, ONE, &yours)], &[bounce(TARGET0)]);
    assert_eq!(
        census_unread(&branched("Cleave", &paid, &unpaid)),
        Vec::<String>::new()
    );
}

/// An invented creature: as long as you control a commander `owner` owns, it
/// gets +1/+1.
fn lieutenant(owner: &str) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"Conditional","args":{{"condition":{{"kind":"Compare","args":{{
        "left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"kind":"Permanent",
          "filter":{{"kind":"AllOf","args":[{{"kind":"State","args":"Commander"}},
            {{"kind":"OwnedBy","args":{{"kind":"{owner}","args":{{"kind":"AbilityController"}}}}}}]}},
          "scope":{{"Players":{{"players":{YOU},"zone":"Battlefield"}}}}}}}}}},
        "test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":1}}}}}}}}}},
        "otherwise":[],"then":[{{"kind":"Static","args":{{"kind":"Ordinary",
          "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
          "changes":[{{"kind":"Pump","args":{{"power":{{"kind":"Constant","args":1}},
            "toughness":{{"kind":"Constant","args":1}}}}}}]}}}}]}}}}]"#
    );
    standin(r#"["Creature"]"#, &ability, "[2,2]")
}

/// CR 903.3 (#6229): "your commander" is one an owner of exactly the controller
/// owns, so the test reads the owner set's kind; a commander an opponent owns
/// is not the controller's commander.
#[test]
fn a_commander_count_reads_whose_commander() {
    assert_eq!(census_unread(&lieutenant("One")), Vec::<String>::new());
    let ir = |owner| {
        judge(&lieutenant(owner))
            .map(|l| format!("{:?}", l.card))
            .unwrap_or_default()
    };
    assert!(ir("One").contains("ControlsCommander"));
    assert!(!ir("OpponentsOf").contains("ControlsCommander"));
}

/// Lands `player` controls: a count of the shared battlefield.
fn lands_of(player: &str) -> String {
    format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"kind":"Permanent",
        "scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf","args":[
          {{"kind":"CardType","args":"Land"}},{{"kind":"ControlledBy","args":{{"kind":"One","args":{player}}}}}]}}}}}}}}"#
    )
}

/// An invented creature: whenever it deals combat damage to a player who
/// controls more lands than you, you gain 1 life.
fn land_envy() -> FaceRec {
    let gain = effect(&format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":1}},"players":{YOU}}}}}"#
    ));
    let ability = format!(
        r#"[{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{gain}]}},"event":{{"Damage":{{"grouping":"SourceRecipient",
          "kind":"Combat","source_kind":"Permanent","subject":"Source",
          "sources":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
          "recipients":{{"Players":{{"kind":"Matching","args":{{"binding":0,"condition":{{
            "kind":"Compare","args":{{"left":{},"test":{{"kind":"Compare","args":{{
            "comparison":"Greater","value":{}}}}}}}}}}}}}}}}}}},
        "intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}]"#,
        lands_of(r#"{"kind":"Bound","args":0}"#),
        lands_of(r#"{"kind":"AbilityController"}"#)
    );
    standin(r#"["Creature"]"#, &ability, "[2,1]")
}

/// CR 603.2, 510.2 (#6229): the player the condition binds is the damaged
/// player, read from a copy; the census credits the release's condition.
#[test]
fn a_damaged_player_test_reads_its_condition() {
    assert_eq!(census_unread(&land_envy()), Vec::<String>::new());
}

/// An invented creature: `{4}`: you gain 1 life; this ability costs `{2}` less
/// to activate if an opponent controls three or more lands.
fn envious_discount() -> FaceRec {
    let gain = effect(&format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Constant","args":1}},"players":{YOU}}}}}"#
    ));
    let ability = format!(
        r#"[{{"kind":"Activated","args":{{"origin":"Ordinary","announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{gain}]}},"cost":{{"parts":[{{"Mana":[{{"Generic":4}}]}}]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"once":false,
          "once_each_turn":false,"sorcery":false,"modifiers":[{{"kind":"ActivationRule","args":{{"Cost":{{
          "condition":{{"kind":"ExistsPlayer","args":{{"binding":0,
            "players":{{"kind":"OpponentsOf","args":{{"kind":"AbilityController"}}}},
            "condition":{{"kind":"Compare","args":{{"left":{},"test":{{"kind":"Compare","args":{{
              "comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":3}}}}}}}}}}}}}},
          "modifier":{{"Reduce":{{"reductions":[{{"amount":{{"kind":"Constant","args":2}},"color":null}}],
            "spill_into_generic":true}}}}}}}}}}]}}}}}}]"#,
        lands_of(r#"{"kind":"Bound","args":0}"#)
    );
    standin(r#"["Creature"]"#, &ability, "[2,2]")
}

/// CR 602.2b, 102.2 (#6229): the opponent the reduction counts for is bound
/// and read as the controller of the count in a copy; the census credits the
/// release's condition.
#[test]
fn an_opponent_count_reduction_reads_its_condition() {
    assert_eq!(census_unread(&envious_discount()), Vec::<String>::new());
}
