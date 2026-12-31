//! A "tapped for mana" trigger compiles as a triggered mana ability
//! (`TriggerEvent::TappedForMana`, CR 106.12a, 605.1b, 605.4a): its row is an
//! `On::Tapped` one marked `this::FOR_MANA`, and the shapes that could not be
//! such an ability — a target, a limit, a routine that adds other than one
//! colourless mana — refuse by their engine reason.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;
use gx_prog::spell::{On, this};

/// A 2/2 artifact whose one ability is the trigger below; `body` and `limits`
/// are spliced in.
fn card(body: &str, limits: &str, targets: &str) -> String {
    format!(
        r#"{{
    "characteristics": {{
        "card_types": ["Artifact"],
        "supertypes": [],
        "subtypes": [],
        "mana_cost": [{{"Generic": 2}}]
    }},
    "abilities": [
        {{"kind": "Triggered", "args": {{
            "intervening_if": null,
            "limits": {limits},
            "event": {{"TappedForManaOf": {{
                "by": {{"kind": "One", "args": {{"kind": "AbilityController"}}}},
                "mana": {{"kind": "Term", "args": {{
                    "family": "ManaProduce", "form": "ManaProduceC", "operands": []}}}},
                "objects": {{"kind": "Any"}}}}}},
            "announcement": {{"modes": null, "targets": {targets}}},
            "body": {{"instructions": [
                {{"kind": "Effect", "args": {{"operation": {body}}}}}
            ]}}
        }}}}
    ]
}}"#
    )
}

/// One `AddMana` effect of `n` colourless mana.
fn add_colourless(n: u32) -> String {
    format!(
        r#"{{"kind":"AddMana","args":{{
        "players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},
        "restriction":null,
        "mana":{{"Amount":{{"amount":{{"kind":"Constant","args":{n}}},"color":"Colorless"}}}}}}}}"#
    )
}

/// One `AddMana` effect of one green mana.
const ADD_GREEN: &str = r#"{"kind":"AddMana","args":{
    "players":{"kind":"One","args":{"kind":"AbilityController"}},
    "restriction":null,
    "mana":{"Amount":{"amount":{"kind":"Constant","args":1},"color":"Green"}}}}"#;

fn face_rec(card_json: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000060513".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card_json.as_bytes()).expect("valid json"),
    }
}

fn compile(text: &str) -> Result<gx_compile::layout::Row, String> {
    let card = lower::lower(&face_rec(text))?;
    layout::compile(&card, &Subtypes::default())
}

/// CR 106.12a, 605.1b: the release's shape compiles to one `Tap` row, marked
/// for the at-once engine, whose routine adds one colourless unit.
#[test]
fn the_release_compiles_to_a_marked_tap_row() {
    let row = compile(&card(
        &add_colourless(1),
        r#"{"per_turn":null,"total":null}"#,
        "[]",
    ))
    .expect("the trigger compiles");
    assert_eq!(row.triggers.len(), 1, "one trigger row");
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Tapped, "a tap row");
    assert_eq!(
        t.this & this::FOR_MANA,
        this::FOR_MANA,
        "marked for the at-once engine (CR 605.4a)"
    );
    assert_eq!(t.adds, vec![(5, 1)], "one colourless unit");
    assert!(
        t.targets.is_empty(),
        "a triggered mana ability has no target"
    );
}

/// CR 605.1b: a routine that adds another type is not this shape; the
/// potential counts one unit of the type the trigger hears.
#[test]
fn a_routine_that_adds_another_type_refuses() {
    assert_eq!(
        compile(&card(ADD_GREEN, r#"{"per_turn":null,"total":null}"#, "[]"))
            .err()
            .as_deref(),
        Some("engine:tapped for mana shape")
    );
}

/// CR 605.1b: two units are not the one unit the potential counts.
#[test]
fn a_routine_that_adds_two_units_refuses() {
    assert_eq!(
        compile(&card(
            &add_colourless(2),
            r#"{"per_turn":null,"total":null}"#,
            "[]"
        ))
        .err()
        .as_deref(),
        Some("engine:tapped for mana shape")
    );
}

/// CR 605.1b: an ability with a target is not a mana ability.
#[test]
fn a_trigger_with_a_target_refuses() {
    let target = r#"[{
        "slot": 0,
        "count": {"Exactly": {"kind": "Constant", "args": 1}},
        "kind": "DamageRecipient",
        "filter": {"kind": "Any"},
        "chooser": null,
        "constraints": [],
        "distribute": null,
        "players": null
    }]"#;
    assert_eq!(
        compile(&card(
            &add_colourless(1),
            r#"{"per_turn":null,"total":null}"#,
            target
        ))
        .err()
        .as_deref(),
        Some("engine:tapped for mana shape")
    );
}

/// CR 603.2h: a once-each-turn triggered mana ability is a later shape; the
/// row refuses the limit rather than carry an unread mark.
#[test]
fn a_trigger_with_a_limit_refuses() {
    assert_eq!(
        compile(&card(
            &add_colourless(1),
            r#"{"per_turn":1,"total":null}"#,
            "[]"
        ))
        .err()
        .as_deref(),
        Some("engine:tapped for mana trigger limit")
    );
}

/// CR 106.12a, 605.1b, 607.2d: a "whenever enchanted Forest is tapped for mana,
/// its controller adds an additional one mana of the chosen color" trigger
/// (00d8efa6) compiles as a `FOR_MANA | FOR_MANA_TAPPER` tap row adding
/// one unit of `Mana::Chosen`.
#[test]
fn chosen_colour_tapped_for_mana_compiles() {
    let text = r#"{
        "characteristics": {
            "card_types": ["Enchantment"],
            "supertypes": [],
            "subtypes": ["Aura"],
            "mana_cost": [{"Color": "Green"}]
        },
        "abilities": [
            {"kind": "Enchant", "args": {"hosts": {"Permanents": {"kind": "Subtype", "args": "Forest"}}}},
            {"kind": "Triggered", "args": {
                "intervening_if": null,
                "limits": {"per_turn": null, "total": null},
                "event": {"Object": {
                    "event": "TappedForMana",
                    "objects": {"kind": "SameObject", "args": {"kind": "AttachedTo", "args": {"kind": "Source"}}}
                }},
                "announcement": {"modes": null, "targets": []},
                "body": {"instructions": [
                    {"kind": "Effect", "args": {"operation": {
                        "kind": "AddMana",
                        "args": {
                            "players": {"kind": "One", "args": {"kind": "ControllerOf", "args": {"kind": "EventSubject"}}},
                            "restriction": null,
                            "mana": {"Amount": {"amount": {"kind": "Constant", "args": 1}, "color": "Chosen"}}
                        }
                    }}}
                ]}
            }}
        ]
    }"#;
    let row = compile(text).expect("chosen-colour tapped-for-mana trigger compiles");
    assert_eq!(row.triggers.len(), 1);
    let t = &row.triggers[0];
    assert_eq!(t.on, On::Tapped);
    assert_eq!(
        t.this & (this::FOR_MANA | this::FOR_MANA_TAPPER),
        this::FOR_MANA | this::FOR_MANA_TAPPER
    );
    assert_eq!(t.adds, vec![(gx_ir::effect::Mana::Chosen as u8, 1)]);
}

/// CR 106.12a: "add one mana of any type that land produced" reads the types that the tap made and picks among them,
/// for a tap of any type; the row that hears one type adds that type, never this.
#[test]
fn one_more_of_a_type_that_the_tap_made_reads_those_types() {
    let made = r#"{"kind":"AddMana","args":{"players":{"kind":"One","args":{"kind":"AbilityController"}},
        "restriction":null,"mana":"SameTypeAsProduced"}}"#;
    let none = r#"{"per_turn":null,"total":null}"#;
    let hears = card(made, none, "[]");
    assert_eq!(
        compile(&hears).err().as_deref(),
        Some("engine:tapped for mana shape")
    );
    let from = hears.find(r#"{"TappedForManaOf""#).expect("the event");
    let to = hears.find(r#""announcement""#).expect("what follows it");
    let event = r#"{"Player":{"event":"TapsForMana","objects":{"kind":"Any"},
        "players":{"kind":"One","args":{"kind":"AbilityController"}}}},"#;
    let row = compile(&format!("{}{event}{}", &hears[..from], &hears[to..])).expect("it compiles");
    let t = &row.triggers[0];
    assert!(gx_prog::op::adds_of_tap(&t.ops));
    assert_ne!(t.this & this::FOR_MANA_TAPPER, 0, "for whoever taps");
}
