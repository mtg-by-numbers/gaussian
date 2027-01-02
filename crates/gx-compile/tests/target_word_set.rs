//! A target word read as a whole (`Targets(s)` of a fixed word of five to eight
//! targets, CR 115.1, 601.2c) compiles: the routine gathers the word into one
//! set register at its top, so the eight scalar registers are not all held by
//! the targets while the body runs.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::FaceRec;

fn face_rec(card_json: &str) -> FaceRec {
    let v = json::parse(card_json.as_bytes()).expect("valid json");
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: v,
    }
}

fn spec(slot: u8, n: u8) -> String {
    format!(
        r#"{{"chooser": null, "constraints": [], "count": {{"Exactly": {{"args": {n}, "kind": "Constant"}}}},
            "distribute": null, "filter": {{"args": "Artifact", "kind": "CardType"}},
            "kind": {{"Object": {{"kind": "Permanent", "zones": ["Battlefield"]}}}},
            "players": null, "slot": {slot}}}"#
    )
}

fn targets(slot: u8) -> String {
    format!(r#"{{"args": {slot}, "kind": "Targets"}}"#)
}

fn exile(objects: &str) -> String {
    format!(
        r#"{{"kind": "Effect", "args": {{"result": 4294967295, "operation": {{"kind": "Move",
            "args": {{"destination": {{"Exile": {{"arrival": {{"counters": [], "states": []}},
            "visibility": "FaceUp"}}}}, "objects": {objects}, "qualifiers": []}}}}}}}}"#
    )
}

fn destroy(objects: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"Destroy","args":{{"objects":{objects},"regeneration":true}}}}}}}}"#
    )
}

fn sorcery(specs: &[String], body: &[String]) -> String {
    format!(
        r#"{{"characteristics": {{"card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
            "mana_cost": [{{"Generic": 1}}], "power_toughness": null, "loyalty": null}},
            "abilities": [{{"kind": "Spell", "args": {{
                "announcement": {{"modes": null, "targets": [{}]}},
                "body": {{"instructions": [{}]}}}}}}]}}"#,
        specs.join(","),
        body.join(",")
    )
}

fn compile(face: &str) -> Result<layout::Row, String> {
    let card = lower::lower(&face_rec(face))?;
    layout::compile(&card, &Subtypes::default())
}

/// A word of `n` targets read twice as a whole, after one more target.
#[test]
fn a_fixed_word_of_five_to_eight_read_as_a_set_compiles() {
    for n in 5..=8u8 {
        let body = [exile(&targets(0)), destroy(&targets(0))];
        let row = compile(&sorcery(&[spec(0, n)], &body))
            .unwrap_or_else(|e| panic!("word of {n}: {e}"));
        assert_eq!(row.targets.len(), usize::from(n));
    }
}

/// The body of a spell with a word of `n` permanent targets: `effects`.
fn body(n: u8, effects: Vec<Effect>) -> Body {
    let t = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Permanent,
        players: Players::All,
    };
    Body {
        targets: vec![t; usize::from(n)],
        effects,
        ..Body::default()
    }
}

fn word(n: u8) -> ObjSet {
    ObjSet::Union((0..n).map(|i| ObjSet::One(ObjRef::Target(i))).collect())
}

/// Every permanent: a loop that needs a register of its own.
fn tap_all() -> Effect {
    Effect::Tap(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Permanent,
    })
}

/// Whether the routine holds op `code` (`SET_OP` is 0x1E, `FOR_EACH_IN` 0x0C).
fn has(c: &routine::Compiled, code: u8) -> bool {
    c.ops.iter().any(|o| o.opcode == code)
}

/// CR 601.2c, 608.2f: a word of five to eight targets, then an instruction
/// that needs a register, compiles; the word is one set and one loop.
#[test]
fn a_word_of_up_to_eight_then_a_loop_compiles() {
    let st = Subtypes::default();
    for n in 5..=8u8 {
        let b = body(n, vec![Effect::Destroy(word(n)), tap_all()]);
        let c = routine::compile(&b, &st).unwrap_or_else(|e| panic!("word of {n}: {e}"));
        assert_eq!(c.targets, n, "the body still names {n} targets");
    }
}

/// A word that fits beside the body keeps its routine: no set, one arm each.
#[test]
fn a_word_of_four_keeps_its_arms() {
    let b = body(4, vec![Effect::Destroy(word(4)), tap_all()]);
    let c = routine::compile(&b, &Subtypes::default()).expect("four");
    assert!(!has(&c, 0x1E) && !has(&c, 0x0C));
}

/// A word read any other way keeps its refusal (here, as a count).
#[test]
fn a_word_read_another_way_still_refuses_registers() {
    let b = body(8, vec![Effect::Destroy(ObjSet::Union(vec![word(8)])), tap_all()]);
    assert!(routine::compile(&b, &Subtypes::default()).is_err());
}

/// CR 702.33g, 601.2c: kicked branch extending a required target into an
/// any-number word marks slots 1..8 both `kicked_only` and optional-continuing.
#[test]
fn kicked_branch_any_number_keeps_up_to_mask_and_kicked_only() {
    use gx_ir::{ability::Ability, card::Card, casting::Casting, effect::TargetBase, filter::CardType, flow::Cond};

    let f = Filter::Type(CardType::Creature);
    let mk = |kind| Target { kind, filter: f.clone(), players: Players::All };
    let mut targets = vec![mk(TargetKind::Object(Zone::Battlefield))];
    targets.extend((1..8u8).map(|k| mk(TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), k))));
    let eff = Effect::If {
        cond: Cond::Kicked,
        then: vec![Effect::Tap(word(8))],
        otherwise: vec![Effect::Tap(ObjSet::One(ObjRef::Target(0)))],
    };
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::Kicker(vec![(None, 2)]))),
            Ability::Spell(Body { targets, effects: vec![eff], ..Default::default() }),
        ],
        ..Default::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).unwrap();
    assert!(!row.targets[0].kicked_only && row.targets[1..8].iter().all(|t| t.kicked_only));
    assert_eq!(row.up_to, 0xFEFE);
}

/// CR 700.2c, 603.12, 603.3d, 601.2c: modal and reflexive triggers compile
/// "any number of target" words and still refuse "X target"; in a mode, where a word is spread over
/// the eight places, one that its text lets pass them is refused, not cut short (#4344).
#[test]
fn modal_and_reflexive_triggers_any_number_compile_and_x_refuses() {
    let trig = |ann: &str, ins: &str| {
        format!(
            r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"power_toughness":[2,2],"loyalty":null}},"abilities":[{{"kind":"Triggered","args":{{"event":{{"Object":{{"event":"Attacks","objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}},"announcement":{ann},"body":{{"instructions":[{ins}]}}}}}}]}}"#
        )
    };
    let tgt = |c: &str| {
        format!(
            r#"{{"chooser":null,"constraints":[],"count":{c},"distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}"#
        )
    };
    let tap = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"SetTapped","args":{"objects":{"kind":"Targets","args":0},"tapped":true}}}}"#;
    let gain = r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"GainLife","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}"#;
    let modal = |c: &str| {
        let ann = format!(
            r#"{{"targets":[],"modes":{{"budget":null,"count":{{"minimum":{{"kind":"Constant","args":1}},"maximum":{{"kind":"Constant","args":1}}}},"mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},"rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach","surcharge":null,"targets":"MayShare"}},"options":[{{"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{tap}]}},"requires":null,"weight":1}},{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{gain}]}},"requires":null,"weight":1}}]}}}}"#,
            tgt(c)
        );
        trig(&ann, "")
    };
    let row = compile(&modal(r#""AnyNumber""#)).expect("modal trigger");
    // One run of targets, not eight places, in a mode too (CR 601.2c, 603.3d, 700.2c).
    assert!(row.triggers.iter().any(|t| t.run_word != 0 && t.targets.len() < 8));
    assert!(compile(&modal(r#"{"Exactly":{"kind":"AnnouncedX","args":null}}"#)).is_err());

    let refl = |c: &str| {
        let pay = r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"PayCost","args":{"cost":{"parts":[{"Mana":[{"Generic":1}]}]},"optional":false,"player":{"kind":"AbilityController"}}}}}"#;
        let t = format!(
            r#"{{"kind":"Effect","args":{{"result":1,"operation":{{"kind":"ReflexiveTrigger","args":{{"performed":0,"condition":null,"announcement":{{"modes":null,"targets":[{}]}},"body":{{"instructions":[{tap}]}}}}}}}}}}"#,
            tgt(c)
        );
        let opt = format!(r#"{{"kind":"Optional","args":{{"decider":{{"kind":"AbilityController"}},"body":{{"instructions":[{pay},{t}]}}}}}}"#);
        trig(r#"{"modes":null,"targets":[]}"#, &opt)
    };
    let row = compile(&refl(r#""AnyNumber""#)).expect("reflexive trigger");
    // One run of targets, not eight places (CR 601.2c, 115.1d).
    assert!(row.triggers.iter().any(|t| t.run_word != 0 && t.targets.len() < 8));
    assert!(compile(&refl(r#"{"Exactly":{"kind":"AnnouncedX","args":null}}"#)).is_err());
}

/// CR 601.2c: a word's total cap becomes the row's `Program::target_totals`
/// entry, its mask the word's targets; a cap over targets that are not all
/// optional places of one word is refused, never dropped.
#[test]
fn a_word_total_cap_compiles_to_a_totals_row() {
    use gx_ir::{card::Card, effect::{TargetBase, TargetTotal, TotalCap, TotalProp}, filter::CardType};
    use gx_prog::spell as sp;

    let f = Filter::Type(CardType::Creature);
    let mk = |kind| Target { kind, filter: f.clone(), players: Players::All };
    let spread: Vec<_> = (0..8u8)
        .map(|k| mk(TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), k)))
        .collect();
    let cap = TargetTotal { start: 0, places: 8, prop: TotalProp::Power, cap: TotalCap::Fixed(10) };
    let card = |targets: Vec<Target>, totals| Card {
        types: vec![CardType::Sorcery],
        abilities: vec![gx_ir::ability::Ability::Spell(Body {
            effects: vec![Effect::Tap(word(targets.len() as u8))],
            targets,
            totals,
            ..Default::default()
        })],
        ..Default::default()
    };
    let row = layout::compile(&card(spread.clone(), vec![cap]), &Subtypes::default()).unwrap();
    assert_eq!(
        row.totals,
        [sp::TargetTotal { mask: 0xFF, prop: sp::TotalProp::Power, cap: sp::TotalCap::Fixed(10) }]
    );
    let x = TargetTotal { cap: TotalCap::X, prop: TotalProp::ManaValue, ..cap };
    let row = layout::compile(&card(spread.clone(), vec![x]), &Subtypes::default()).unwrap();
    assert_eq!(row.totals[0].cap, sp::TotalCap::CastX);
    // Any number of targets that compare: a ninth legal one would have no place (#4344).
    let of = |prop, cap, places| {
        let word = spread[..usize::from(places)].to_vec();
        let row = TargetTotal { start: 0, places, prop, cap };
        layout::compile(&card(word, vec![row]), &Subtypes::default()).map(|_| ())
    };
    let full = Err("compile:registers".to_owned());
    assert_eq!(of(TotalProp::Toughness, TotalCap::Alike, 8), full);
    assert_eq!(of(TotalProp::ManaValue, TotalCap::Apart, 8), full);
    assert_eq!(of(TotalProp::Name, TotalCap::Apart, 6), Ok(()));
    assert_eq!(of(TotalProp::Controller, TotalCap::Apart, 8), Ok(()));
    let plain = vec![mk(TargetKind::Object(Zone::Battlefield)); 8];
    assert!(layout::compile(&card(plain, vec![cap]), &Subtypes::default()).is_err());
}
