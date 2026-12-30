//! Fixed multi-target counts (`Exactly(Constant(n))`, `2 <= n <= 4`, CR 115.1,
//! 115.3, 601.2c, 608.2c): `total_word` spreads a plain object target spec into `n`
//! required distinct target slots with pairwise `Not(WordPlace(k))` filters (the
//! word's own exclusions, #6522), rewrites `Targets(s)` into a union, and shifts
//! later target slots.
//!
//! Hand-written parser-shape samples only: no card names or card data.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Body, Effect, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn exactly(n: i64) -> String {
    format!(r#"{{"Exactly":{{"args":{n},"kind":"Constant"}}}}"#)
}

fn up_to(n: i64) -> String {
    format!(r#"{{"UpTo":{{"args":{n},"kind":"Constant"}}}}"#)
}

fn perm_spec(slot: usize, count: &str, filter: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,
        "filter":{filter},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},
        "players":null,"slot":{slot}}}"#
    )
}

fn card_spec(slot: usize, count: &str, zone: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,
        "filter":{{"kind":"Any"}},"kind":{{"Object":{{"kind":"Card","zones":["{zone}"]}}}},
        "players":null,"slot":{slot}}}"#
    )
}

fn spell_spec(slot: usize, count: &str) -> String {
    format!(
        r#"{{"chooser":null,"constraints":[],"count":{count},"distribute":null,
        "filter":{{"kind":"Any"}},"kind":{{"Object":{{"kind":"Spell","zones":["Stack"]}}}},
        "players":null,"slot":{slot}}}"#
    )
}

fn destroy(objects: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{objects},"regeneration":true}},
        "kind":"Destroy"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn regenerate(objects: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"objects":{objects}}},
        "kind":"CreateRegenerationShields"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn targets(slot: usize) -> String {
    format!(r#"{{"args":{slot},"kind":"Targets"}}"#)
}

fn target_ref(slot: usize, index: usize) -> String {
    format!(r#"{{"args":{{"args":{{"index":{index},"slot":{slot}}},"kind":"Target"}},"kind":"One"}}"#)
}

fn spell(specs: &[String], ins: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}}}}}}"#,
        specs.join(","),
        ins.join(","),
    ))
}

fn activated(specs: &[String], ins: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}},
        "cost":{{"parts":["TapSymbol"]}},
        "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],
        "once":false,"once_each_turn":false,"sorcery":false}},
        "origin":"Ordinary"}}}}"#,
        specs.join(","),
        ins.join(","),
    ))
}

fn triggered(specs: &[String], ins: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}},
        "event":{{"ZoneChange":{{"from":null,"objects":{{"args":{{"kind":"Source"}},
        "kind":"SameObject"}},"to":"Battlefield"}}}},
        "intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#,
        specs.join(","),
        ins.join(","),
    ))
}

fn lowered_body(a: &Value) -> Body {
    match ability::ability(a) {
        Ok(
            Ability::Spell(b)
            | Ability::Activated { body: b, .. }
            | Ability::Triggered { body: b, .. },
        ) => b,
        other => panic!("expected lowered body, got: {other:?}"),
    }
}

fn refusal(a: &Value) -> String {
    ability::ability(a).err().unwrap_or_default()
}

fn not_target(k: u8) -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(k))))
}

/// A later place of a fixed word: not the object an earlier place of its word names (#6522).
fn word_place(k: u8) -> Filter {
    Filter::Not(Box::new(Filter::WordPlace(k)))
}

const ENCHANTMENT: &str = r#"{"args":"Enchantment","kind":"CardType"}"#;
const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// CR 115.1, 115.3, 601.2c: `Exactly(2)` spreads into two required distinct
/// target slots, not `UpTo`, with slot 1 excluding `Target(0)` and `Targets(0)`
/// rewritten across both slots.
#[test]
fn exactly_two_spreads_into_two_required_distinct_targets() {
    let a = spell(&[perm_spec(0, &exactly(2), ENCHANTMENT)], &[destroy(&targets(0))]);
    let b = lowered_body(&a);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(b.targets[0].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[1].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[0].filter, Filter::Type(CardType::Enchantment));
    assert_eq!(
        b.targets[1].filter,
        Filter::AllOf(vec![Filter::Type(CardType::Enchantment), word_place(0)])
    );
    let text = format!("{:?}", b.effects);
    assert!(
        text.contains("Target(0)") && text.contains("Target(1)"),
        "{text}"
    );
}

/// Direct `filter::set` consumers (such as `Regenerate`) receive an
/// `ObjSet::Union` naming every spread slot.
#[test]
fn targets_reference_lowers_to_obj_set_union() {
    let a = spell(&[perm_spec(0, &exactly(3), CREATURE)], &[regenerate(&targets(0))]);
    let b = lowered_body(&a);
    assert_eq!(b.targets.len(), 3);
    assert_eq!(
        b.effects,
        vec![Effect::Regenerate(ObjSet::Union(vec![
            ObjSet::One(ObjRef::Target(0)),
            ObjSet::One(ObjRef::Target(1)),
            ObjSet::One(ObjRef::Target(2)),
        ]))]
    );
}

/// CR 115.3: `Exactly(3)` and `Exactly(4)` attach pairwise `Not(SameObject(Target(k)))`
/// exclusions for every earlier slot in the same word, dropping `Filter::Any`.
#[test]
fn exactly_three_and_four_attach_pairwise_distinctness() {
    let a = spell(&[perm_spec(0, &exactly(4), ANY)], &[destroy(&targets(0))]);
    let b = lowered_body(&a);
    assert_eq!(b.targets.len(), 4);
    for t in &b.targets {
        assert_eq!(t.kind, TargetKind::Object(Zone::Battlefield));
    }
    assert_eq!(b.targets[0].filter, Filter::Any);
    assert_eq!(b.targets[1].filter, word_place(0));
    assert_eq!(
        b.targets[2].filter,
        Filter::AllOf(vec![word_place(0), word_place(1)])
    );
    assert_eq!(
        b.targets[3].filter,
        Filter::AllOf(vec![word_place(0), word_place(1), word_place(2)])
    );
}

/// Activated and triggered abilities (and graveyard/stack object targets)
/// spread `Exactly(2..=4)` the same way as spells.
#[test]
fn activated_triggered_and_non_battlefield_object_targets_spread() {
    let act = activated(&[card_spec(0, &exactly(2), "Graveyard")], &[regenerate(&targets(0))]);
    let b = lowered_body(&act);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(b.targets[0].kind, TargetKind::Object(Zone::Graveyard));
    assert_eq!(b.targets[1].kind, TargetKind::Object(Zone::Graveyard));
    assert_eq!(b.targets[1].filter, word_place(0));

    let trig = triggered(&[spell_spec(0, &exactly(2))], &[regenerate(&targets(0))]);
    let b = lowered_body(&trig);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(b.targets[0].kind, TargetKind::Object(Zone::Stack));
    assert_eq!(b.targets[1].kind, TargetKind::Object(Zone::Stack));
    assert_eq!(b.targets[0].filter, Filter::Spell);
    assert_eq!(
        b.targets[1].filter,
        Filter::AllOf(vec![Filter::Spell, word_place(0)])
    );

    // Presentation wrapper (CR 207.2c) around a fixed multi-target ability.
    let wrapped = json(&format!(
        r#"{{"args":{{"ability":{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{}]}},
        "body":{{"instructions":[{}]}}}}}},"presentation":{{"AbilityWord":"Test"}}}},"kind":"WithPresentation"}}"#,
        perm_spec(0, &exactly(2), ENCHANTMENT),
        destroy(&targets(0)),
    ));
    let b = lowered_body(&wrapped);
    assert_eq!(b.targets.len(), 2);
    assert_eq!(
        b.targets[1].filter,
        Filter::AllOf(vec![Filter::Type(CardType::Enchantment), word_place(0)])
    );
}

/// Later target slots shift past the spread word, indexed `Target { slot, index }`
/// references rewrite to their spread slot, and a separate word does not inherit
/// distinctness from an earlier word (CR 115.3).
#[test]
fn later_slots_shift_and_separate_words_stay_independent() {
    let a = spell(
        &[
            perm_spec(0, &exactly(2), CREATURE),
            perm_spec(1, &exactly(1), ENCHANTMENT),
        ],
        &[
            destroy(&target_ref(0, 0)),
            destroy(&target_ref(0, 1)),
            destroy(&targets(1)),
        ],
    );
    let b = lowered_body(&a);
    assert_eq!(b.targets.len(), 3);
    assert_eq!(b.targets[0].filter, Filter::Type(CardType::Creature));
    assert_eq!(
        b.targets[1].filter,
        Filter::AllOf(vec![Filter::Type(CardType::Creature), word_place(0)])
    );
    assert_eq!(b.targets[2].filter, Filter::Type(CardType::Enchantment));
    assert_eq!(
        b.effects,
        vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::Destroy(ObjSet::One(ObjRef::Target(1))),
            Effect::Destroy(ObjSet::One(ObjRef::Target(2))),
        ]
    );
}

/// A later target spec's filter referencing a shifted slot is rewritten, and an
/// `Exactly(2)` after an `UpTo(2)` keeps its own required distinctness on slots
/// 2 and 3 without marking them optional.
#[test]
fn shifted_filter_refs_and_mixed_up_to_with_fixed_word() {
    let not_slot_1 = r#"{"args":[{"args":"Creature","kind":"CardType"},
        {"args":{"args":{"args":{"index":0,"slot":1},"kind":"Target"},
        "kind":"SameObject"},"kind":"Not"}],"kind":"AllOf"}"#;
    let a = spell(
        &[
            perm_spec(0, &exactly(2), ENCHANTMENT),
            perm_spec(1, &exactly(1), CREATURE),
            perm_spec(2, &exactly(1), not_slot_1),
        ],
        &[destroy(&targets(0)), destroy(&targets(1)), destroy(&targets(2))],
    );
    let b = lowered_body(&a);
    assert_eq!(b.targets.len(), 4);
    assert_eq!(
        b.targets[3].filter,
        Filter::AllOf(vec![Filter::Type(CardType::Creature), not_target(2)])
    );

    let mixed = spell(
        &[
            perm_spec(0, &up_to(2), ENCHANTMENT),
            perm_spec(1, &exactly(2), CREATURE),
        ],
        &[destroy(&targets(0)), destroy(&targets(1))],
    );
    let b = lowered_body(&mixed);
    assert_eq!(b.targets.len(), 4);
    assert!(matches!(b.targets[0].kind, TargetKind::UpTo(_, 0)));
    assert!(matches!(b.targets[1].kind, TargetKind::UpTo(_, 1)));
    assert_eq!(b.targets[2].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[3].kind, TargetKind::Object(Zone::Battlefield));
    assert_eq!(b.targets[2].filter, Filter::Type(CardType::Creature));
    assert_eq!(
        b.targets[3].filter,
        Filter::AllOf(vec![Filter::Type(CardType::Creature), word_place(2)])
    );
}

/// Out-of-scope fixed counts keep refusing: `0`, `5`, `6`, non-constant,
/// non-null chooser/distribute, constraints, player/damage-recipient targets,
/// more than `MAX_TARGETS = 8` total targets, and modal modes (PR 2).
#[test]
fn out_of_scope_fixed_counts_keep_their_refusal() {
    for count in [exactly(0), exactly(9)] {
        let a = spell(&[perm_spec(0, &count, CREATURE)], &[destroy(&targets(0))]);
        assert_eq!(refusal(&a), "shape:target count", "count {count}");
    }
    for n in [5usize, 6, 8] {
        let b = lowered_body(&spell(
            &[perm_spec(0, &exactly(n as i64), CREATURE)],
            &[destroy(&targets(0))],
        ));
        assert_eq!(b.targets.len(), n);
        let mut want = vec![Filter::Type(CardType::Creature)];
        want.extend((0..(n - 1) as u8).map(word_place));
        assert_eq!(b.targets[n - 1].filter, Filter::AllOf(want));
    }
    let var = spell(
        &[perm_spec(0, r#"{"Exactly":{"kind":"CountPlayers"}}"#, CREATURE)],
        &[destroy(&targets(0))],
    );
    assert_eq!(refusal(&var), "shape:target count");

    let with_chooser = perm_spec(0, &exactly(2), CREATURE)
        .replace(r#""chooser":null"#, r#""chooser":{"kind":"Opponent"}"#);
    assert_eq!(
        refusal(&spell(&[with_chooser], &[destroy(&targets(0))])),
        "PlayerRef::Opponent"
    );

    let with_distribute = perm_spec(0, &exactly(2), CREATURE).replace(
        r#""distribute":null"#,
        r#""distribute":{"args":2,"kind":"Constant"}"#,
    );
    assert_eq!(
        refusal(&spell(&[with_distribute], &[destroy(&targets(0))])),
        "shape:target count"
    );

    let with_other = perm_spec(1, &exactly(2), CREATURE).replace(
        r#""constraints":[]"#,
        r#""constraints":[{"DifferentFromTarget":0}]"#,
    );
    assert_eq!(
        refusal(&spell(
            &[perm_spec(0, &exactly(1), CREATURE), with_other],
            &[destroy(&targets(0)), destroy(&targets(1))],
        )),
        "SelectionConstraint::DifferentFromTarget"
    );

    // Player and DamageRecipient fixed multi-target specs spread into distinct slots.
    let player_two = format!(
        r#"{{"chooser":null,"constraints":[],"count":{},"distribute":null,
        "filter":{{"kind":"Any"}},"kind":"Player","players":null,"slot":0}}"#,
        exactly(2)
    );
    let draw = r#"{"args":{"operation":{"args":{"amount":{"args":1,"kind":"Constant"},
        "players":{"args":0,"kind":"Targets"}},"kind":"Draw"},"result":4294967295},"kind":"Effect"}"#;
    let pb = lowered_body(&spell(&[player_two], &[draw.to_owned()]));
    assert_eq!((pb.targets.len(), pb.targets[0].kind, &pb.targets[1].filter), (2, TargetKind::Player, &word_place(0)));

    let dmg_two = format!(
        r#"{{"chooser":null,"constraints":[],"count":{},"distribute":null,
        "filter":{{"kind":"Any"}},"kind":"DamageRecipient","players":null,"slot":0}}"#,
        exactly(2)
    );
    let deal = r#"{"args":{"operation":{"args":{"additional":[],"amount":{"args":2,"kind":"Constant"},
        "preventable":true,"recipients":{"args":0,"kind":"Targets"},"rider":null,
        "source":{"kind":"Source"}},"kind":"DealDamage"},"result":4294967295},"kind":"Effect"}"#;
    let db = lowered_body(&spell(&[dmg_two], &[deal.to_owned()]));
    assert_eq!((db.targets.len(), db.targets[0].kind, &db.targets[1].filter), (2, TargetKind::Any, &word_place(0)));

    // Over MAX_TARGETS = 8 total targets stays refused.
    let nine = spell(
        &[
            perm_spec(0, &exactly(4), CREATURE),
            perm_spec(1, &exactly(4), CREATURE),
            perm_spec(2, &exactly(1), CREATURE),
        ],
        &[destroy(&targets(0)), destroy(&targets(1)), destroy(&targets(2))],
    );
    assert_eq!(refusal(&nine), "shape:target count");

    // Modal mode with Exactly(2) spreads and shifts exclusions by mode offset.
    let modal = json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":{{"budget":null,
        "count":{{"maximum":{{"args":1,"kind":"Constant"}},"minimum":{{"args":1,"kind":"Constant"}}}},
        "mechanism":{{"Announced":{{"chooser":"Controller","method":"PlayerChoice"}}}},
        "options":[
            {{"announcement":{{"modes":null,"targets":[{}]}},
              "body":{{"instructions":[{}]}},"requires":null,"weight":1}},
            {{"announcement":{{"modes":null,"targets":[{}]}},
              "body":{{"instructions":[{}]}},"requires":null,"weight":1}}
        ],
        "rules":{{"acceptance":"Required","availability":"Any","repetition":"OnceEach",
        "surcharge":null,"targets":"MayShare"}}}},"targets":[]}},"body":{{"instructions":[]}}}}}}"#,
        perm_spec(0, &exactly(1), ENCHANTMENT),
        destroy(&targets(0)),
        perm_spec(0, &exactly(2), CREATURE),
        destroy(&targets(0)),
    ));
    let mb = lowered_body(&modal);
    assert_eq!(mb.targets.len(), 3);
    assert_eq!(mb.targets[2].filter, Filter::AllOf(vec![Filter::Type(CardType::Creature), word_place(1)]));
}

/// CR 601.2c, 108.4a: "two target creatures controlled by different players": the second is not
/// controlled by the controller of the first; "any number", over graveyards, is one place for each
/// player. Permanents of any number of players are compared with each other, for a place would be one
/// player's though the permanent changed hands (CR 608.2b).
#[test]
fn targets_of_different_players_compare_or_have_a_place_each() {
    let with = |spec: String, c: &str| spec.replace(r#""constraints":[]"#, c);
    let apart = |spec| with(spec, r#""constraints":["DifferentControllers"]"#);
    let owners = |spec| with(spec, r#""constraints":["DifferentOwners"]"#);
    let of_first = Filter::Controller(Relation::ControllerOf(ObjRef::Target(0)));
    let b = lowered_body(&spell(
        &[apart(perm_spec(0, &exactly(2), CREATURE))],
        &[destroy(&targets(0))],
    ));
    assert_eq!(b.targets.len(), 2);
    let text = format!("{:?}", b.targets[1].filter);
    assert!(text.contains(&format!("Not({of_first:?})")), "{text}");
    assert!(!format!("{:?}", b.targets[0].filter).contains("ControllerOf"));
    let any = r#""AnyNumber""#;
    let b = lowered_body(&spell(
        &[owners(card_spec(0, any, "Graveyard"))],
        &[regenerate(&targets(0))],
    ));
    assert_eq!(b.targets.len(), 8);
    assert_eq!(b.targets[0].filter, Filter::Controller(Relation::You));
    let last = Filter::Controller(Relation::OpponentSeat(6));
    assert_eq!(b.targets[7].filter, last);
    let b = lowered_body(&spell(
        &[apart(perm_spec(0, any, CREATURE))],
        &[destroy(&targets(0))],
    ));
    use gx_ir::effect::{TotalCap, TotalProp};
    let [row] = b.totals.as_slice() else {
        panic!("one rule about the targets together: {:?}", b.totals);
    };
    let rule = (row.start, row.places, row.prop, row.cap);
    assert_eq!(rule, (0, 8, TotalProp::Controller, TotalCap::Apart));
}

/// CR 115.3: "any other target" is a target of its own that is not the first one.
#[test]
fn any_other_target_is_not_the_first_target() {
    let other = perm_spec(1, &exactly(1), CREATURE).replace(
        r#""constraints":[]"#,
        r#""constraints":[{"DifferentFromTarget":0}]"#,
    );
    let first = perm_spec(0, &exactly(1), CREATURE);
    let ins = [destroy(&targets(0)), destroy(&targets(1))];
    let b = lowered_body(&spell(&[first, other.clone()], &ins));
    assert_eq!(b.targets.len(), 2);
    let text = format!("{:?}", b.targets[1].filter);
    assert!(text.contains(&format!("{:?}", not_target(0))), "{text}");
}
