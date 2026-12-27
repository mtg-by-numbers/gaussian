//! The census's field tally (#3536 part 2, `gx-front::fields::tallied`): a face
//! the census judges is lowered under the field ledger, and a member present in
//! its card IR and never read by the lowering is named. The case is the drop
//! #4242 fixed: a battle's printed defense was never read, so a compiled battle
//! entered with no defense counters (CR 310.4b, 704.5v).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_front::{fields, toggle};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// A battle face as the release writes one (a stand-in, no abilities).
fn battle() -> FaceRec {
    let card = json(
        r#"{"abilities":[],"characteristics":{"card_types":["Battle"],"color_indicator":[],
        "defense":4,"loyalty":null,"mana_cost":[{"Generic":2},{"Color":"Red"}],"power_toughness":null,
        "subtypes":["Siege"],"supertypes":[]},"name":"Standin Siege","schema_version":240}"#,
    );
    FaceRec {
        oracle_id: "test-battle".into(),
        face_index: 0,
        name: "Standin Siege".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Absent".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// The unread paths the census keeps for `f`, judged with `mutant` on.
fn census_unread(f: &FaceRec, mutant: Option<&'static str>) -> Vec<String> {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    let (verdict, tally) =
        fields::tallied(|| toggle::with(mutant, || lower::judge(&schema, f).map(|_| ())));
    verdict.expect("the battle lowers");
    tally[&(f.oracle_id.clone(), f.face_index)].clone()
}

/// CR 310.4b: the lowering reads a battle's printed defense, so the census
/// names no unread member of the face.
#[test]
fn every_member_of_a_battle_face_is_read() {
    assert_eq!(census_unread(&battle(), None), Vec::<String>::new());
}

/// #4242's drop, put back by the `printed-defense-dropped` wrong lowering: the
/// battle still lowers, and the census names `characteristics.defense`.
#[test]
fn a_dropped_printed_defense_is_named() {
    assert_eq!(
        census_unread(&battle(), Some("printed-defense-dropped")),
        ["characteristics.defense"]
    );
}

/// Outside a tally, judging a face arms nothing and keeps nothing.
#[test]
fn judging_outside_the_census_keeps_nothing() {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    lower::judge(&schema, &battle()).expect("the battle lowers");
    assert!(!fields::is_tallying() && !fields::is_armed());
}

/// An invented artifact face with one `{1}, {Q}: gain 1 life` ability under a
/// reminder-text wrapper (CR 207.2c), its untap part written as the symbol
/// when `symbol`, else in words.
fn untapper(symbol: bool) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
          {{"kind":"Activated","args":{{"origin":"Ordinary","announcement":{{"modes":null,"targets":[]}},
            "cost":{{"parts":[{{"Mana":[{{"Generic":1}}]}},{{"ChangeTapState":{{"selections":[{{"choose":null,
              "objects":{{"kind":"One","args":{{"kind":"Source"}}}}}}],"symbol":{symbol},"tapped":false}}}}]}},
            "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
              "once_each_turn":false,"sorcery":false}},
            "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{
              "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},
              "result":4294967295}}}}]}}}}}}}}}}],
        "characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
        "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
        "name":"Standin Untapper","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-untapper".into(),
        face_index: 0,
        name: "Standin Untapper".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Absent".into(),
        meld: None,
        pool: true,
        card,
    }
}

/// CR 107.6, 302.6 (#6229): a wrapped `{Q}` cost lowers to the untap part,
/// whose leg keeps the summoning-sickness rule the symbol brings, so the
/// census names no unread member: the `symbol` flag is read.
#[test]
fn a_wrapped_untap_symbol_cost_is_read() {
    assert_eq!(census_unread(&untapper(true), None), Vec::<String>::new());
}

/// CR 107.6, 302.6 (#6229): "untap this" in words is not held to the
/// summoning-sickness rule, which the untap part's leg applies, so the card
/// refuses by name instead of compiling with a limit it does not have.
#[test]
fn an_untap_cost_in_words_refuses() {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    let err = lower::judge(&schema, &untapper(false))
        .map(|_| ())
        .expect_err("the untap in words refuses");
    assert!(err.iter().any(|r| r == "shape:untap cost"), "{err:?}");
}

/// An invented creature face whose one ability is a characteristic-defining
/// static of the source with `changes`, its `keyword` member `keyword`, printed
/// with `pt` (`printed` its kind).
fn cda_face(keyword: &str, changes: &str, (pt, printed): (&str, &str)) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":[{{"kind":"Static","args":{{
          "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
          "changes":[{changes}],
          "kind":{{"CharacteristicDefining":{{"contributes_to_color_identity":true,"keyword":{keyword}}}}}}}}}],
        "characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,
        "mana_cost":[{{"Generic":1}},{{"Color":"Blue"}}],"power_toughness":{pt},"subtypes":[],"supertypes":[]}},
        "name":"Standin Definer","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: "test-definer".into(),
        face_index: 0,
        name: "Standin Definer".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: printed.into(),
        meld: None,
        pool: true,
        card,
    }
}

/// A printed 1/1.
const ONE: (&str, &str) = ("[1,1]", "Known");

/// A keyword member as the release writes one under its reminder text.
fn reminded(word: &str) -> String {
    format!(r#"{{"kind":"WithReminder","args":{{"keyword":{{"kind":"{word}"}},"reminder":true}}}}"#)
}

/// CR 903.4, 604.3 (#6229): a characteristic-defining static that sets no
/// colour adds nothing to its card's colour identity, so each one the front end
/// lowers reads its `contributes_to_color_identity` flag and the census names
/// no member of it unread: changeling's every creature type (CR 702.73a),
/// devoid's empty colour list (CR 702.114a) and a size counted from the lands
/// its controller controls (CR 604.3a).
#[test]
fn a_cda_reads_its_colour_identity_flag() {
    let lands = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{"kind":"Permanent",
        "scope":{"Shared":"Battlefield"},"filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Land"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]}}}}"#;
    let star = r#"{"Star":{"offset":0,"subtract":false}}"#;
    let faces = [
        cda_face(&reminded("Changeling"), r#"{"kind":"AllCreatureTypes"}"#, ONE),
        cda_face(
            &reminded("Devoid"),
            r#"{"kind":"Colors","args":{"colors":[],"mode":"Set"}}"#,
            ONE,
        ),
        cda_face(
            "null",
            &format!(
                r#"{{"kind":"SetBasePowerToughness","args":{{"power":{lands},"toughness":{lands}}}}}"#
            ),
            (&format!("[{star},{star}]"), "Variable"),
        ),
    ];
    for f in &faces {
        assert_eq!(census_unread(f, None), Vec::<String>::new());
    }
}

/// An invented face named `name` with `abilities` (a JSON list) and the given card types.
fn standin(name: &str, types: &str, abilities: &str, pt: &str) -> FaceRec {
    let card = json(&format!(
        r#"{{"abilities":{abilities},
        "characteristics":{{"card_types":{types},"color_indicator":[],"defense":null,"loyalty":null,
        "mana_cost":[{{"Generic":2}},{{"Color":"Red"}}],"power_toughness":{pt},"subtypes":[],"supertypes":[]}},
        "name":"{name}","schema_version":240}}"#
    ));
    FaceRec {
        oracle_id: format!("test-{name}"),
        face_index: 0,
        name: name.into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: if pt == "null" { "Absent" } else { "Known" }.into(),
        meld: None,
        pool: true,
        card,
    }
}

/// Why `f` refuses (it must).
fn refusals(f: &FaceRec) -> Vec<String> {
    let s = json(r#"{"schema":{"types":{}}}"#);
    let schema = Schema::new(&s).expect("schema");
    lower::judge(&schema, f)
        .map(|_| ())
        .expect_err("the face refuses")
}

/// One mode of a modal spell: destroy one target permanent of card type `of`.
fn destroy_mode(of: &str, result: u32) -> String {
    format!(
        r#"{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],
          "count":{{"Exactly":{{"kind":"Constant","args":1}}}},"distribute":null,
          "filter":{{"kind":"CardType","args":"{of}"}},
          "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Destroy","args":{{
          "objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}},
          "regeneration":true}}}},"result":{result}}}}}]}},"requires":null,"weight":1}}"#
    )
}

/// One branch of an entwine `CostBranch`: the two destroy modes (the second of
/// card type `second`), `n` of them chosen.
fn entwine_branch(n: u8, second: &str) -> String {
    format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"targets":[],"modes":{{"budget":null,
          "count":{{"maximum":{{"kind":"Constant","args":{n}}},"minimum":{{"kind":"Constant","args":{n}}}}},
          "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
          "options":[{},{}],
          "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
            "surcharge":null,"targets":"MayShare"}}}}}},"body":{{"instructions":[]}}}}}}"#,
        destroy_mode("Artifact", u32::MAX),
        destroy_mode(second, u32::MAX - 1)
    )
}

/// An invented instant with two destroy modes and entwine: its `paid` branch
/// chooses both, its second mode of card type `paid_second`.
fn entwiner(paid_second: &str) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":{{
          "kind":"CostBranch","args":{{"keyword":"Entwine",
          "cost":{{"parts":[{{"Mana":[{{"Generic":3}}]}}]}},
          "paid":{},"unpaid":{}}}}}}}}}]"#,
        entwine_branch(2, paid_second),
        entwine_branch(1, "Land")
    );
    standin("Standin Entwiner", r#"["Instant"]"#, &ability, "null")
}

/// CR 702.42a, 702.42b (#6229): entwine's `paid` branch is its `unpaid` branch
/// with every mode chosen. The lowering checks the two equal member by member
/// and lowers the unpaid modes, which the entwined cast then all follows, so a
/// member of `paid` is read where that lowering read its equal: the census
/// names none of them.
#[test]
fn an_entwine_paid_branch_is_read_through_its_unpaid_twin() {
    assert_eq!(census_unread(&entwiner("Land"), None), Vec::<String>::new());
}

/// CR 702.42b (#6229): a `paid` branch whose modes differ from the unpaid ones
/// is not "all the modes", so the card refuses rather than lowering the unpaid
/// modes for both.
#[test]
fn an_entwine_paid_branch_unlike_its_twin_refuses() {
    let err = refusals(&entwiner("Creature"));
    assert!(err.iter().any(|r| r == "shape:entwine modes"), "{err:?}");
}

/// An invented creature that, as it enters, creates one 2/2 creature token
/// the effect names.
fn token_namer() -> FaceRec {
    let ability = r#"[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"CreateTokens","args":{
        "entry":{"controller":null,"counters":[],"states":[],"tapped":false},
        "players":{"kind":"One","args":{"kind":"AbilityController"}},
        "tokens":[{"amount":{"kind":"Constant","args":1},"words":"CreatingEffect","recipe":{"Defined":{
          "abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,
          "chosen_creature_type":false,"colors":[],"name":{"Explicit":"Standin Cadet"},
          "power_toughness":[{"kind":"Constant","args":2},{"kind":"Constant","args":2}],
          "subtypes":["Soldier"],"supertypes":[]}}}]}},"result":4294967295}}]},
      "event":{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},
        "to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}}}]"#;
    standin("Standin Namer", r#"["Creature"]"#, ability, "[1,1]")
}

/// The token name's path in [`token_namer`].
const TOKEN_NAME: &str =
    "abilities[0].args.body.instructions[0].args.operation.args.tokens[0].recipe.Defined.name.Explicit";

/// CR 111.4 (#6229): a token the effect names keeps that name, so the name is
/// read; the wrong lowering that names it by its subtypes
/// (`token-name-from-subtypes`) drops it, and the census names the member.
#[test]
fn a_token_name_is_read_where_the_token_keeps_it() {
    assert!(!census_unread(&token_namer(), None).contains(&TOKEN_NAME.to_owned()));
    assert!(
        census_unread(&token_namer(), Some("token-name-from-subtypes"))
            .contains(&TOKEN_NAME.to_owned())
    );
}

/// An invented creature that explores as it enters, the instruction performed
/// by `actor`.
fn explorer(actor: &str) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":{{
          "kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},
          "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Keyword","args":{{
            "action":{{"Explore":{{"object":{{"kind":"Source"}},"times":null}}}},"actor":{actor}}}}},
            "result":4294967295}}}}]}},
          "event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
            "to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}}}}}]"#
    );
    standin("Standin Explorer", r#"["Creature"]"#, &ability, "[1,2]")
}

/// CR 701.44a (#6229): the explore instruction is performed by the ability's
/// controller, the only actor the lowering takes, so the `actor` member is
/// read; another actor refuses by name.
#[test]
fn explore_reads_its_actor() {
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    assert_eq!(census_unread(&explorer(you), None), Vec::<String>::new());
    let them = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let err = refusals(&explorer(them));
    assert!(err.iter().any(|r| r == "shape:explore actor"), "{err:?}");
}

/// An invented creature that can't be blocked by more than one creature, the
/// count over only the other blockers when `others_only`.
fn lone_blocked(others_only: bool) -> FaceRec {
    let ability = format!(
        r#"[{{"kind":"Static","args":{{"kind":"Ordinary",
          "affected":{{"Objects":{{"kind":"One","args":{{"kind":"Source"}}}}}},
          "changes":[{{"kind":"Rule","args":{{"CombatGroup":{{"amount":{{"kind":"Constant","args":1}},
            "comparison":"LessOrEqual","others_only":{others_only},"participants":{{"kind":"Any"}},
            "role":"BlockedAttacker"}}}}}}]}}}}]"#
    );
    standin("Standin Loner", r#"["Creature"]"#, &ability, "[3,3]")
}

/// CR 509.1b (#6229): a blocker count over every blocker lowers to its limit
/// and reads `others_only`; a count over only the others is another group and
/// refuses.
#[test]
fn a_blocker_count_reads_whose_blockers_it_counts() {
    assert_eq!(census_unread(&lone_blocked(false), None), Vec::<String>::new());
    let err = refusals(&lone_blocked(true));
    assert!(err.iter().any(|r| r == "shape:combat group"), "{err:?}");
}

/// Whether the census names an unread member of `f` whose path ends in `tail`.
fn names(f: &FaceRec, tail: &str) -> bool {
    census_unread(f, None).iter().any(|p| p.ends_with(tail))
}

/// An invented enchantment: whenever a Mountain is tapped for mana, its
/// controller adds one more red.
fn mana_echo() -> FaceRec {
    let ability = r#"[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"AddMana","args":{
        "mana":{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Red"}},
        "players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}},
        "restriction":null}},"result":4294967295}}]},
      "event":{"Object":{"event":"TappedForMana","objects":{"kind":"Subtype","args":"Mountain"}}},
      "intervening_if":null,"limits":{"per_turn":null,"total":null}}}]"#;
    standin("Standin Echo", r#"["Enchantment"]"#, ability, "null")
}

/// CR 106.12a, 605.4a (#6229): "its controller" of a tapped-for-mana trigger
/// lowers as the tapper, from a rewritten copy; the original's `players` is read
/// where the copy's was, so the census names nothing.
#[test]
fn a_mana_trigger_reads_its_controller_through_the_tapper() {
    assert_eq!(census_unread(&mana_echo(), None), Vec::<String>::new());
}

/// An invented sorcery: look at the top two cards of your library, then put
/// them back in any order, the put-back's set held in `zone`.
fn put_back(zone: &str) -> FaceRec {
    let ability = r#"[{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[
        {"kind":"Effect","args":{"operation":{"kind":"LookAt","args":{"objects":{"kind":"Take","args":{
          "count":{"kind":"Constant","args":2},"from":"Top","objects":{"kind":"Zone","args":{
            "filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{
              "players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}},
          "player":{"kind":"AbilityController"}}},"result":0}},
        {"kind":"Effect","args":{"operation":{"kind":"ReorderLibrary","args":{
          "chooser":{"kind":"AbilityController"},"end":"Top",
          "library_owner":{"kind":"AbilityController"},
          "objects":{"kind":"InZone","args":{"objects":{"kind":"Observed","args":0},"zone":"ZONE"}},
          "order":"Chosen"}},"result":4294967295}}]}}}]"#
        .replace("ZONE", zone);
    standin("Standin Sorter", r#"["Sorcery"]"#, &ability, "null")
}

/// CR 401.4 (#6229): the put-back orders the looked-at cards still in the
/// library, so its `zone` is read; a set in another zone is no put-back.
#[test]
fn a_put_back_reads_the_zone_of_its_cards() {
    assert_eq!(census_unread(&put_back("Library"), None), Vec::<String>::new());
    assert!(!refusals(&put_back("Graveyard")).is_empty());
}

/// An invented creature: as it enters, tap target creature an opponent
/// controls; it doesn't untap during its controller's next untap step, the
/// effect's evaluation `eval`.
fn freezer(eval: &str) -> FaceRec {
    let ability = r#"[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[
        {"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
         "distribute":null,"filter":{"kind":"AllOf","args":[{"kind":"CardType","args":"Creature"},
           {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]},
         "kind":{"Object":{"kind":"Permanent","zones":["Battlefield"]}},"players":null,"slot":0}]},
      "body":{"instructions":[
        {"kind":"Effect","args":{"operation":{"kind":"SetTapped","args":{
          "objects":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}},"tapped":true}},
          "result":4294967295}},
        {"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{
          "affected":{"Objects":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}},
          "changes":[{"kind":"Rule","args":{"UntapStep":{"behavior":"Skip",
            "players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Affected"}}}}}}],
          "duration":"DuringControllersNextUntapStep","evaluation":"EVAL","source":{"kind":"Source"}}},
          "result":4294967294}}]},
      "event":{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},
        "to":"Battlefield"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}}}]"#
        .replace("EVAL", eval);
    standin("Standin Freezer", r#"["Creature"]"#, &ability, "[2,2]")
}

/// CR 611.2c (#6229): on one target a snapshot and a live effect name the same
/// creature, so "doesn't untap during its controller's next untap step" lowers
/// either and reads `evaluation`; a fully live effect refuses by name.
#[test]
fn an_untap_skip_reads_its_evaluation() {
    for eval in ["Snapshot", "LiveObjects"] {
        assert_eq!(census_unread(&freezer(eval), None), Vec::<String>::new(), "{eval}");
    }
    let err = refusals(&freezer("Live"));
    assert!(err.iter().any(|r| r == "EffectEvaluation::Live"), "{err:?}");
}

/// An invented creature: `{T}`: during target opponent's next turn, creatures
/// that player controls attack this creature if able, the effect's
/// evaluation `eval`.
fn taunter(eval: &str) -> FaceRec {
    let ability = r#"[{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[
        {"chooser":null,"constraints":[],"count":{"Exactly":{"kind":"Constant","args":1}},
         "distribute":null,"filter":{"kind":"Any"},"kind":"Player",
         "players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},"slot":0}]},
      "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{
        "affected":{"Players":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}},
        "changes":[{"kind":"PlayerRule","args":{"MustAttack":{
          "attackers":{"kind":"CardType","args":"Creature"},"count":null,
          "defenders":{"Objects":{"kind":"SameObject","args":{"kind":"Source"}}}}}}],
        "duration":{"DuringNextTurn":{"kind":"Target","args":{"index":0,"slot":0}}},
        "evaluation":"EVAL","source":{"kind":"Source"}}},"result":4294967295}}]},
      "cost":{"parts":["TapSymbol"]},
      "limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
        "once_each_turn":false,"sorcery":true},"origin":"Ordinary"}}]"#
        .replace("EVAL", eval);
    standin("Standin Taunter", r#"["Creature"]"#, &ability, "[1,4]")
}

/// CR 508.1d, 611.2c (#6229): the attack requirement reads the creatures that
/// player controls as their turn goes on, so it lowers a live effect from the
/// ability's source and reads `evaluation` and `source`; a snapshot of them
/// refuses by name.
#[test]
fn an_attack_next_turn_reads_its_evaluation() {
    assert_eq!(census_unread(&taunter("LiveObjects"), None), Vec::<String>::new());
    let err = refusals(&taunter("Snapshot"));
    assert!(err.iter().any(|r| r == "shape:attack next turn evaluation"), "{err:?}");
}

/// An invented artifact: sacrifice it: creatures your opponents control get
/// -1/-1 until end of turn; those creatures attack this turn if able, the
/// second effect's evaluation `eval`.
fn charger(eval: &str) -> FaceRec {
    let ability = r#"[{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[
        {"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{
          "affected":{"Objects":{"kind":"Zone","args":{"filter":{"kind":"AllOf","args":[
            {"kind":"CardType","args":"Creature"},
            {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]},
            "kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
          "changes":[{"kind":"Pump","args":{"power":{"kind":"Constant","args":-1},
            "toughness":{"kind":"Constant","args":-1}}}],
          "duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}}},"result":0}},
        {"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{
          "affected":{"Objects":{"kind":"Affected","args":0}},
          "changes":[{"kind":"Rule","args":{"RequireCombat":{"action":{"Attack":"Any"},
            "amount":{"AtLeast":{"kind":"Constant","args":1}}}}}],
          "duration":"EndOfTurn","evaluation":"EVAL","source":{"kind":"Source"}}},
          "result":4294967295}}]},
      "cost":{"parts":[{"Sacrifice":{"choose":null,"objects":{"kind":"One","args":{"kind":"Source"}}}}]},
      "limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
        "once_each_turn":false,"sorcery":false},"origin":"Ordinary"}}]"#
        .replace("EVAL", eval);
    standin("Standin Charger", r#"["Artifact"]"#, &ability, "null")
}

/// CR 611.2c (#6229): "those creatures" is the group the first effect changed
/// whether the card writes the second as a snapshot or live on its objects, so
/// the reading takes either and reads `evaluation`; a fully live one refuses.
#[test]
fn those_creatures_read_the_evaluation_they_fix() {
    for eval in ["Snapshot", "LiveObjects"] {
        assert_eq!(census_unread(&charger(eval), None), Vec::<String>::new(), "{eval}");
    }
    assert!(!refusals(&charger("Live")).is_empty());
}

/// An invented artifact: `{T}`: mill a card; you may play that card this
/// turn, the permission's evaluation `eval`.
fn miller(eval: &str) -> FaceRec {
    let ability = r#"[{"kind":"Activated","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[
        {"kind":"Effect","args":{"operation":{"kind":"Mill","args":{"amount":{"kind":"Constant","args":1},
          "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":0}},
        {"kind":"Effect","args":{"operation":{"kind":"CreateContinuousEffect","args":{
          "affected":{"Players":{"kind":"One","args":{"kind":"AbilityController"}}},
          "changes":[{"kind":"PlayerRule","args":{"PlayPermission":{"action":"Either",
            "cards":{"kind":"One","args":{"kind":"Result","args":{"index":0,"phase":"After","result":0}}},
            "cast_effects":null,"counter_payment":null,"filter":{"kind":"Any"},
            "origins":["Exile","Graveyard"],"terms":null}}}],
          "duration":"EndOfTurn","evaluation":"EVAL","source":{"kind":"Source"}}},
          "result":4294967295}}]},
      "cost":{"parts":["TapSymbol"]},
      "limits":{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,
        "once_each_turn":false,"sorcery":false},"origin":"Ordinary"}}]"#
        .replace("EVAL", eval);
    standin("Standin Miller", r#"["Artifact"]"#, &ability, "null")
}

/// CR 611.2c, 701.17a (#6229): the permission names the one milled card,
/// a snapshot or live, so the lane reads `evaluation`.
#[test]
fn a_permission_over_a_milled_card_reads_its_evaluation() {
    for eval in ["Snapshot", "LiveObjects"] {
        assert!(!names(&miller(eval), ".evaluation"), "{eval}");
    }
}

/// An invented creature: whenever a land you control enters, put a +1/+1
/// counter on this creature; if that land is a Forest, two instead.
fn landfaller() -> FaceRec {
    let counters = |n: u8, r: u32| {
        r#"{"kind":"Effect","args":{"operation":{"kind":"PutCounters","args":{"placements":[
          {"amount":{"kind":"Constant","args":N},"kind":{"PowerToughness":[1,1]},
           "recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}},
           "selection":null}]}},"result":R}}"#
            .replace('N', &n.to_string())
            .replace('R', &r.to_string())
    };
    let ability = r#"[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[{"kind":"If","args":{
        "condition":{"kind":"ObjectMatches","args":{"filter":{"kind":"Subtype","args":"Forest"},
          "object":{"kind":"EventSubject"}}},
        "otherwise":{"instructions":[ONE]},"then":{"instructions":[TWO]}}}]},
      "event":{"Player":{"event":"EntersUnderControl","objects":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Land"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}]},
        "players":{"kind":"All"}}},
      "intervening_if":null,"limits":{"per_turn":null,"total":null}}}]"#
        .replace("ONE", &counters(1, 4_294_967_294))
        .replace("TWO", &counters(2, 4_294_967_295));
    standin("Standin Landfaller", r#"["Creature"]"#, &ability, "[2,2]")
}

/// CR 603.2, 608.2h (#6229): "if that land is a Forest" lowers through a copy
/// that reads the test as the source's, then turns it into the event
/// subject's; the original condition is read where the copy's was.
#[test]
fn an_event_subject_test_is_read_through_its_copy() {
    assert_eq!(census_unread(&landfaller(), None), Vec::<String>::new());
}

/// An invented creature: whenever it attacks, create a 1/1 red Goblin creature
/// token tapped and attacking.
fn raider() -> FaceRec {
    let ability = r#"[{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},
      "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"CreateTokens","args":{
        "entry":{"controller":null,"counters":[],
          "states":[{"Attacking":{"or_planeswalker":false,"player":null}}],"tapped":true},
        "players":{"kind":"One","args":{"kind":"AbilityController"}},
        "tokens":[{"amount":{"kind":"Constant","args":1},"words":"CreatingEffect","recipe":{"Defined":{
          "abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,
          "chosen_creature_type":false,"colors":["Red"],"name":"FromSubtypes",
          "power_toughness":[{"kind":"Constant","args":1},{"kind":"Constant","args":1}],
          "subtypes":["Goblin"],"supertypes":[]}}}]}},"result":4294967295}}]},
      "event":{"Object":{"event":"Attacks","objects":{"kind":"SameObject","args":{"kind":"Source"}}}},
      "intervening_if":null,"limits":{"per_turn":null,"total":null}}}]"#;
    standin("Standin Raider", r#"["Creature"]"#, ability, "[2,2]")
}

/// CR 111.10, 508.4 (#6229): a token made attacking completes its face from
/// its `words`, as every other made token does, so `words` is read.
#[test]
fn an_attacking_token_reads_its_words() {
    assert_eq!(census_unread(&raider(), None), Vec::<String>::new());
}

/// An invented enchantment: if tokens would be created under your control
/// (by an effect, when `effect_only`), twice that many are created instead.
fn doubler(effect_only: bool) -> FaceRec {
    let ability = r#"[{"kind":"Replacement","args":{"active":"Battlefield",
      "body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"ModifyEvent","args":{
        "change":{"ReplaceTokens":{"copies":2,"tokens":[]}}}},"result":4294967295}}]},
      "event":{"Tokens":{"controllers":{"kind":"One","args":{"kind":"AbilityController"}},
        "creators":null,"each":false,"effect_only":ONLY,"tokens":{"kind":"Any"}}}}}]"#
        .replace("ONLY", &effect_only.to_string());
    standin("Standin Doubler", r#"["Enchantment"]"#, &ability, "null")
}

/// CR 111.1, 614.1a (#6229): every token is made by an effect, so a token
/// replacement limited to effects hears the same events; either way it reads
/// `effect_only`.
#[test]
fn a_token_replacement_reads_whether_effects_alone_make_its_tokens() {
    for only in [false, true] {
        assert_eq!(census_unread(&doubler(only), None), Vec::<String>::new(), "{only}");
    }
}

/// An invented creature that enters with a +1/+1 counter if you attacked this
/// turn.
fn raid_entry() -> FaceRec {
    let ability = r#"[{"kind":"Replacement","args":{"active":"SourceEntering",
      "body":{"instructions":[{"kind":"If","args":{"condition":{"kind":"Compare","args":{
        "left":{"kind":"EventHistory","args":{"event":{"Player":{"event":"Attacks","objects":null,
          "players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"EventSubject"}}}}},
          "measure":"Occurrences","window":"ThisTurn"}},
        "test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual",
          "value":{"kind":"Constant","args":1}}}}},
        "otherwise":{"instructions":[]},
        "then":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"ModifyEvent","args":{
          "change":{"AddCounters":{"amount":{"kind":"Constant","args":1},
            "kind":{"PowerToughness":[1,1]}}}}},"result":4294967295}}]}}}]},
      "event":{"Enter":{"objects":{"kind":"SameObject","args":{"kind":"Source"}}}}}}]"#;
    standin("Standin Raid", r#"["Creature"]"#, ability, "[3,2]")
}

/// CR 614.1c, 614.12 (#6229): the entering creature's controller is the
/// entry's "you", read from a rewritten copy; the original condition is read
/// where the copy's was.
#[test]
fn an_entry_condition_is_read_through_its_copy() {
    assert_eq!(census_unread(&raid_entry(), None), Vec::<String>::new());
}
