//! The census's field tally (#3536, #6229) over the long tail of members a
//! lowering decided with but never credited: a player named again by a target,
//! a set taken again, a rewritten copy a lane lowered in the release's place,
//! and kinds and flags a lane held at one value without reading. Every face
//! here is invented; each test fails on the lowering before this change.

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

/// An invented face with `abilities` (a JSON list), card types `types` and `pt`.
fn standin(types: &str, abilities: &str, pt: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":{abilities},"characteristics":{{"card_types":{types},"color_indicator":[],
        "defense":null,"loyalty":null,"mana_cost":[{{"Generic":3}}],"power_toughness":{pt},
        "subtypes":[],"supertypes":[]}},"name":"Standin Tail","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-tail".into(),
        face_index: 0,
        name: "Standin Tail".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: if pt == "null" { "Absent" } else { "Known" }.into(),
        meld: None,
        pool: true,
        card,
    }
}

/// Whether `f` lowers, as the census judges it.
fn lowers(f: &FaceRec) -> bool {
    lower::judge(&Schema::new(&schema_json()).expect("schema"), f).is_ok()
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

/// No result.
const NONE: u32 = u32::MAX;
const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const ME: &str = r#"{"kind":"AbilityController"}"#;
const T0: &str = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
const NO_LIMITS: &str = r#"{"activators":null,"condition":null,"keyword":null,"modifiers":[],
  "once":false,"once_each_turn":false,"sorcery":false}"#;
const ENTERS: &str = r#"{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Battlefield"}}"#;
const TOP_ONE: &str = r#"{"kind":"Take","args":{"count":{"kind":"Constant","args":1},"from":"Top",
  "objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
    "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}"#;
const HAND: &str = r#"{"OwnersHand":{"counters":[],"states":[]}}"#;

/// A spell of `targets` and `instructions`.
fn spell(targets: &str, instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        instructions.join(",")
    )
}

/// A trigger on `event` with `targets` and `instructions`.
fn trigger(event: &str, targets: &str, instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
        "body":{{"instructions":[{}]}},"event":{event},"intervening_if":null,
        "limits":{{"per_turn":null,"total":null}}}}}}"#,
        instructions.join(",")
    )
}

/// An activated ability costing {2} with `targets` and `instructions`.
fn activated(targets: &str, instructions: &[String]) -> String {
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[{targets}]}},
        "body":{{"instructions":[{}]}},"cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},
        "limits":{NO_LIMITS},"origin":"Ordinary"}}}}"#,
        instructions.join(",")
    )
}

/// "You may pay {2}; if you do, `then`": the payment (result 0) and its `If`.
fn may_pay(then: &[String]) -> [String; 2] {
    let pay = eff(
        &format!(r#"{{"kind":"PayCost","args":{{"cost":{{"parts":[{{"Mana":[{{"Generic":2}}]}}]}},"optional":true,"player":{ME}}}}}"#),
        0,
    );
    let iff = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}}}}"#,
        then.join(",")
    );
    [pay, iff]
}

/// The target spec of one opponent at slot 0.
const OPPONENT: &str = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
  "distribute":null,"filter":{"kind":"Any"},"kind":"Player",
  "players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},"slot":0}"#;

/// The target spec of one creature at slot `slot`.
fn creature_target(slot: u8) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"kind":"Constant","args":1}}}},
        "distribute":null,"filter":{{"kind":"CardType","args":"Creature"}},
        "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":{slot}}}"#
    )
}

/// CR 608.2d (#6229): "target opponent chooses a creature they control, then
/// destroy it": the choice offers the chooser's own permanents, so the
/// controller the set names is the chooser, read where the chooser lowers.
#[test]
fn a_target_players_own_pick_reads_whose_permanents() {
    let choose = eff(
        &format!(
            r#"{{"kind":"ChooseObjects","args":{{"constraints":[],"count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},
            "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},
              {{"kind":"ControlledBy","args":{{"kind":"One","args":{T0}}}}}]}},"kind":"Permanent",
              "scope":{{"Shared":"Battlefield"}}}}}},"player":{T0}}}}}"#
        ),
        0,
    );
    let destroy = eff(r#"{"kind":"Destroy","args":{"objects":{"kind":"Selected","args":0},"regeneration":true}}"#, NONE);
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell(OPPONENT, &[choose, destroy])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 611.2b, 122.1 (#6229): "put a counter on target creature; it is a Spirit
/// for as long as it has one": the duration's object is the affected target,
/// read where that target lowers.
#[test]
fn a_counter_duration_reads_the_target_it_names() {
    let one = format!(r#"{{"kind":"One","args":{T0}}}"#);
    let counter = r#"{"Named":"ShadowCounter"}"#;
    let put = eff(
        &format!(
            r#"{{"kind":"PutCounters","args":{{"placements":[{{"amount":{{"kind":"Constant","args":1}},
            "kind":{counter},"recipients":{{"kind":"Objects","args":{one}}},"selection":null}}]}}}}"#
        ),
        NONE,
    );
    let becomes = eff(
        &format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{one}}},
            "changes":[{{"kind":"Subtypes","args":{{"Add":["Spirit"]}}}}],
            "duration":{{"WhileMatches":{{"filter":{{"kind":"Counters","args":{{"comparison":"Greater",
              "kind":{counter},"value":{{"kind":"Constant","args":0}}}}}},"object":{T0}}}}},
            "evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}"#
        ),
        NONE,
    );
    let f = standin(r#"["Creature"]"#, &format!("[{}]", activated(&creature_target(0), &[put, becomes])), "[2,2]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 118.12 (#6229): "target opponent may have you give them control of
/// target permanent; if they do, draw a card": the doer and the new controller
/// are the payer, read where the payer lowers.
#[test]
fn a_control_payment_reads_its_payer() {
    let give = eff(
        &format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One",
              "args":{{"kind":"Target","args":{{"index":0,"slot":1}}}}}}}},
            "changes":[{{"kind":"SetController","args":{T0}}}],"duration":"Indefinite",
            "evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}"#
        ),
        NONE,
    );
    let pay = eff(
        &format!(
            r#"{{"kind":"PayCost","args":{{"cost":{{"parts":[{{"PlayerAction":{{"body":{{"instructions":[{give}]}},
            "player":{T0}}}}}]}},"optional":false,"player":{T0}}}}}"#
        ),
        0,
    );
    let draw = eff(&format!(r#"{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{YOU}}}}}"#), NONE);
    let iff = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},
        "otherwise":{{"instructions":[]}},"then":{{"instructions":[{draw}]}}}}}}"#
    );
    let permanent = r#"{"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
      "distribute":null,"filter":{"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
      "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":1}"#;
    let ability = activated(&format!("{OPPONENT},{permanent}"), &[pay, iff]);
    let f = standin(r#"["Artifact"]"#, &format!("[{ability}]"), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 701.20b (#6229): "reveal the top card of your library, put it into your
/// hand, gain life equal to its mana value": the move right after the reveal
/// takes the top card again, so what the reveal read of it is the move's.
#[test]
fn the_top_card_moved_again_reads_its_take() {
    let reveal = eff(&format!(r#"{{"kind":"Reveal","args":{{"objects":{TOP_ONE}}}}}"#), 0);
    let take = eff(
        &format!(r#"{{"kind":"Move","args":{{"destination":{HAND},"objects":{TOP_ONE},"qualifiers":[]}}}}"#),
        NONE,
    );
    let gain = eff(
        &format!(
            r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"ObjectProperty","args":{{
              "information":"CurrentOrLastKnown","object":{{"kind":"Query","args":{{"index":0,
              "objects":{{"kind":"Observed","args":0}}}}}},"property":"ManaValue"}}}},"players":{YOU}}}}}"#
        ),
        NONE,
    );
    let upkeep = r#"{"Turn":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"point":"UpkeepBegins"}}"#;
    let f = standin(r#"["Enchantment"]"#, &format!("[{}]", trigger(upkeep, "", &[reveal, take, gain])), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 111.4 (#6229): a token the effect names keeps that name; a trigger on
/// "attacks or enters" lowers each half from a copy, which reads the name.
#[test]
fn a_split_trigger_reads_its_token_name() {
    let make = eff(
        &format!(
            r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},
            "players":{YOU},"tokens":[{{"amount":{{"kind":"Constant","args":1}},"recipe":{{"Defined":{{
              "abilities":[{{"kind":"Keyword","args":{{"kind":"Defender"}}}}],"abilities_of":null,
              "card_types":["Artifact","Creature"],"chosen_color":false,"chosen_creature_type":false,
              "colors":[],"name":{{"Explicit":"Standin Golem"}},"power_toughness":[{{"kind":"Constant","args":2}},
              {{"kind":"Constant","args":2}}],"subtypes":["Golem"],"supertypes":[]}}}},"words":"CreatingEffect"}}]}}}}"#
        ),
        NONE,
    );
    let event = format!(
        r#"{{"AnyOf":[{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},{ENTERS}]}}"#
    );
    let f = standin(r#"["Creature"]"#, &format!("[{}]", trigger(&event, "", &[make])), "[2,2]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// An invented artifact: tap for one colorless mana, spent only to activate
/// abilities, of sources anywhere (`permanents_only` false) or of permanents.
fn ability_mana(permanents_only: bool) -> FaceRec {
    let add = eff(
        &format!(
            r#"{{"kind":"AddMana","args":{{"mana":{{"Amount":{{"amount":{{"kind":"Constant","args":1}},"color":"Colorless"}}}},
            "players":{YOU},"restriction":{{"ActivateAbility":{{"permanents_only":{permanents_only},"sources":{{"kind":"Any"}}}}}}}}}}"#
        ),
        NONE,
    );
    let ability = format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{add}]}},"cost":{{"parts":["TapSymbol"]}},"limits":{NO_LIMITS},"origin":"Ordinary"}}}}"#
    );
    standin(r#"["Artifact"]"#, &format!("[{ability}]"), "null")
}

/// CR 106.6 (#6229): mana for the abilities of any source is spent on an
/// ability from any zone; the restriction says so, and one only for
/// permanents' abilities is not that use and refuses.
#[test]
fn a_mana_restriction_of_any_source_reads_its_zone() {
    assert_eq!(census_unread(&ability_mana(false)), Vec::<String>::new());
    assert!(!lowers(&ability_mana(true)));
}

/// An invented creature: as it enters, choose sun or moon, on `event`.
fn word_chooser(event: &str) -> FaceRec {
    let choose = eff(
        &format!(
            r#"{{"kind":"ChooseValue","args":{{"choosers":{YOU},"kind":"Word","terms":{{
              "count":{{"Exactly":{{"kind":"Constant","args":1}}}},"except":[],"options":[{{"kind":"Text","args":"Sun"}},
              {{"kind":"Text","args":"Moon"}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}"#
        ),
        NONE,
    );
    let ability = format!(
        r#"{{"kind":"Replacement","args":{{"active":"SourceEntering","body":{{"instructions":[{choose}]}},"event":{event}}}}}"#
    );
    standin(r#"["Creature"]"#, &format!("[{ability}]"), "[2,2]")
}

/// CR 614.12b (#6229): the word is chosen as the source itself enters; another
/// event is not that choice and refuses. (The choice's `result` id is one of
/// the census's `result` members, left to their own slice.)
#[test]
fn a_word_choice_reads_its_entering_event() {
    let own = r#"{"Enter":{"objects":{"kind":"SameObject","args":{"kind":"Source"}}}}"#;
    let result = "abilities[0].args.body.instructions[0].args.result";
    assert_eq!(census_unread(&word_chooser(own)), vec![result.to_owned()]);
    let other = r#"{"Enter":{"objects":{"kind":"SameObject","args":{"kind":"EventSubject"}}}}"#;
    assert!(!lowers(&word_chooser(other)));
}

/// A static of `changes` that `affected` names.
fn ordinary(affected: &str, changes: &str) -> String {
    format!(r#"{{"kind":"Static","args":{{"affected":{affected},"changes":[{changes}],"kind":"Ordinary"}}}}"#)
}

/// CR 702.85a (#6229): cascade given to the spells you cast from your hand is
/// a list of cascade terms, read as one.
#[test]
fn cascade_given_to_spells_reads_its_list() {
    let rule = r#"{"kind":"PlayerRule","args":{"SpellsHaveAbilities":{"abilities":{"kind":"List","args":[
      {"kind":"Term","args":{"family":"SpellEffect","form":"Cascade","operands":[]}}]},"from":"Hand",
      "nth_each_turn":null,"spells":{"kind":"CardType","args":"Instant"}}}}"#;
    let f = standin(r#"["Enchantment"]"#, &format!("[{}]", ordinary(&format!(r#"{{"Players":{YOU}}}"#), rule)), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 702.40a (#6229): storm given to the spells you cast is a mechanic.
#[test]
fn storm_given_to_spells_reads_its_kind() {
    let spells = format!(
        r#"{{"Objects":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Sorcery"}},
        {{"kind":"Cast","args":{{"by":{YOU},"from":null}}}}]}},"kind":"Spell","scope":{{"Shared":"Stack"}}}}}}}}"#
    );
    let grant = r#"{"kind":"GrantAbility","args":{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,
      "mechanic":"Storm"}}}"#;
    let f = standin(r#"["Enchantment"]"#, &format!("[{}]", ordinary(&spells, grant)), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 603.7c (#6229): "you may pay {2}; if you do, create a token and exile it
/// at the beginning of the next end step": the delayed trigger holds the token,
/// lowered from a copy whose members stay where the release has them.
#[test]
fn a_held_token_exile_reads_its_delayed_body() {
    let make = eff(
        &format!(
            r#"{{"kind":"CreateTokens","args":{{"entry":{{"controller":null,"counters":[],"states":[],"tapped":false}},
            "players":{YOU},"tokens":[{{"amount":{{"kind":"Constant","args":1}},"recipe":{{"Defined":{{
              "abilities":[{{"kind":"Keyword","args":{{"kind":"Haste"}}}}],"abilities_of":null,"card_types":["Creature"],
              "chosen_color":false,"chosen_creature_type":false,"colors":["Red"],"name":"FromSubtypes",
              "power_toughness":[{{"kind":"Constant","args":3}},{{"kind":"Constant","args":1}}],"subtypes":["Elemental"],
              "supertypes":[]}}}},"words":"CreatingEffect"}}]}}}}"#
        ),
        2,
    );
    let exile = eff(
        r#"{"kind":"Move","args":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},
        "objects":{"kind":"Created","args":2},"qualifiers":[]}}"#,
        NONE,
    );
    let later = eff(
        &format!(
            r#"{{"kind":"CreateDelayedTrigger","args":{{"body":{{"instructions":[{exile}]}},
            "event":{{"Turn":{{"players":{{"kind":"All"}},"point":"EndStepBegins"}}}},"expires":null,
            "intervening_if":null,"start":"Immediately"}}}}"#
        ),
        NONE - 1,
    );
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell("", &may_pay(&[make, later]))), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 603.12, 107.1b (#6229): "pay any amount of energy; when you do, deal that
/// much damage to each other creature": the trigger lowers from a copy whose
/// "that much" names the payment, read where the copy lowers.
#[test]
fn a_reflexive_trigger_of_a_payment_reads_its_body() {
    let gain = eff(
        &format!(r#"{{"kind":"Keyword","args":{{"action":{{"GainEnergy":{{"amount":{{"kind":"Constant","args":3}}}}}},"actor":{YOU}}}}}"#),
        NONE,
    );
    let pay = eff(&format!(r#"{{"kind":"PayCost","args":{{"cost":{{"parts":["EnergyOneOrMore"]}},"optional":true,"player":{ME}}}}}"#), 0);
    let hit = eff(
        r#"{"kind":"DealDamage","args":{"additional":[],"amount":{"kind":"Performed","args":0},"preventable":true,
        "recipients":{"kind":"Objects","args":{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[
          {"kind":"CardType","args":"Creature"},{"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}]},
          "kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"rider":null,"source":{"kind":"Source"}}}"#,
        NONE - 1,
    );
    let when = eff(
        &format!(
            r#"{{"kind":"ReflexiveTrigger","args":{{"announcement":{{"modes":null,"targets":[]}},
            "body":{{"instructions":[{hit}]}},"condition":null,"performed":0}}}}"#
        ),
        NONE - 2,
    );
    let f = standin(r#"["Creature"]"#, &format!("[{}]", trigger(ENTERS, "", &[gain, pay, when])), "[2,2]");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// CR 701.57a (#6229): "you may pay {2}; if you do, discover 4": the discover
/// lowers from a copy whose operation is the lane's own, read where it lowers.
#[test]
fn a_discover_reads_its_body() {
    let discover = eff(
        &format!(r#"{{"kind":"Keyword","args":{{"action":{{"Discover":{{"amount":{{"kind":"Constant","args":4}}}}}},"actor":{YOU}}}}}"#),
        NONE,
    );
    let f = standin(r#"["Sorcery"]"#, &format!("[{}]", spell("", &may_pay(&[discover]))), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// An invented sorcery: look at the top three cards of your library, put one
/// into your hand from among them (the looked-at cards in `zone`), the rest on
/// the bottom in any order.
fn looker(zone: &str) -> FaceRec {
    let three = TOP_ONE.replacen(r#""args":1"#, r#""args":3"#, 1);
    let look = eff(&format!(r#"{{"kind":"LookAt","args":{{"objects":{three},"player":{ME}}}}}"#), 0);
    let pick = eff(
        &format!(
            r#"{{"kind":"ChooseObjects","args":{{"constraints":[{{"CanMoveTo":{{"destination":{HAND}}}}}],
            "count":{{"AsManyAsCan":{{"kind":"Constant","args":1}}}},"objects":{{"kind":"InZone","args":{{
              "objects":{{"kind":"Observed","args":0}},"zone":"{zone}"}}}},"player":{ME}}}}}"#
        ),
        1,
    );
    let put = eff(
        &format!(r#"{{"kind":"Move","args":{{"destination":{HAND},"objects":{{"kind":"Selected","args":1}},"qualifiers":[]}}}}"#),
        2,
    );
    let rest = eff(
        &format!(
            r#"{{"kind":"ReorderLibrary","args":{{"chooser":{ME},"end":"Bottom","library_owner":{ME},
            "objects":{{"kind":"InZone","args":{{"objects":{{"kind":"Difference","args":{{"excluding":{{"kind":"Union",
              "args":[{{"kind":"Transition","args":{{"phase":"Before","result":2}}}}]}},
              "objects":{{"kind":"Observed","args":0}}}}}},"zone":"Library"}}}},"order":"Chosen"}}}}"#
        ),
        NONE,
    );
    standin(r#"["Sorcery"]"#, &format!("[{}]", spell("", &[look, pick, put, rest])), "null")
}

/// CR 608.2c, 608.2d (#6229): the look lowers from a copy, read where it
/// lowers; its pick is among the looked-at cards in the library, and a pick
/// named in another zone is not that pick and refuses.
#[test]
fn a_look_at_the_top_reads_its_chain() {
    assert_eq!(census_unread(&looker("Library")), Vec::<String>::new());
    assert!(!lowers(&looker("Graveyard")));
}

/// CR 608.2c (#6229): "draw a card and reveal it; unless it is a land, discard
/// it": the test of the drawn card lowers from a copy, read where it lowers.
#[test]
fn a_drawn_card_test_reads_its_condition() {
    let drawn = r#"{"kind":"Transition","args":{"phase":"After","result":0}}"#;
    let draw = eff(&format!(r#"{{"kind":"Draw","args":{{"amount":{{"kind":"Constant","args":1}},"players":{YOU}}}}}"#), 0);
    let reveal = eff(&format!(r#"{{"kind":"Reveal","args":{{"objects":{drawn}}}}}"#), NONE);
    let discard = eff(&format!(r#"{{"kind":"DiscardObjects","args":{{"objects":{drawn}}}}}"#), NONE - 1);
    let unless_land = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"Not","args":{{"kind":"Compare","args":{{
          "left":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Land"}},
            "objects":{drawn}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual",
            "value":{{"kind":"Constant","args":1}}}}}}}}}}}},"otherwise":{{"instructions":[]}},
        "then":{{"instructions":[{discard}]}}}}}}"#
    );
    let ability = format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{draw},{reveal},{unless_land}]}},"cost":{{"parts":["TapSymbol"]}},
        "limits":{NO_LIMITS},"origin":"Ordinary"}}}}"#
    );
    let f = standin(r#"["Artifact"]"#, &format!("[{ability}]"), "null");
    assert_eq!(census_unread(&f), Vec::<String>::new());
}

/// One `Program` option making `tokens` and keeping `copies` of the event's.
fn tokens_option(copies: u8, tokens: &str, r: u32) -> String {
    let change = eff(
        &format!(r#"{{"kind":"ModifyEvent","args":{{"change":{{"ReplaceTokens":{{"copies":{copies},"tokens":[{tokens}]}}}}}}}}"#),
        r,
    );
    format!(r#"{{"kind":"Program","args":{{"instructions":[{change}]}}}}"#)
}

/// An invented enchantment: if you would create tokens, you may create that
/// many 2/2 green Bears instead; `villainous` marks an opponent's choice.
fn token_swapper(villainous: bool) -> FaceRec {
    let bear = r#"{"amount":{"kind":"EventAmount"},"recipe":{"Defined":{"abilities":[],"abilities_of":null,
      "card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Green"],
      "name":"FromSubtypes","power_toughness":[{"kind":"Constant","args":2},{"kind":"Constant","args":2}],
      "subtypes":["Bear"],"supertypes":[]}},"words":"CreatingEffect"}"#;
    let choose = eff(
        &format!(
            r#"{{"kind":"ChooseAction","args":{{"actor":{YOU},"options":[{},{}],"villainous":{villainous}}}}}"#,
            tokens_option(0, bear, NONE),
            tokens_option(1, "", NONE - 1)
        ),
        NONE - 2,
    );
    let ability = format!(
        r#"{{"kind":"Replacement","args":{{"active":"Battlefield","body":{{"instructions":[{choose}]}},
        "event":{{"Tokens":{{"controllers":null,"creators":{YOU},"each":false,"effect_only":false,
          "tokens":{{"kind":"Any"}}}}}}}}}}"#
    );
    standin(r#"["Enchantment"]"#, &format!("[{ability}]"), "null")
}

/// CR 614.1a, 701.55a (#6229): the choice of tokens is the controller's; a
/// villainous choice is an opponent's and refuses.
#[test]
fn a_token_choice_reads_whose_choice_it_is() {
    assert_eq!(census_unread(&token_swapper(false)), Vec::<String>::new());
    assert!(!lowers(&token_swapper(true)));
}
