//! The costred family (`gx_front::lower::costred`): a static ability that makes
//! spells cost more or less lowers to `Ability::CostMod` (CR 601.2f, 118.7,
//! 118.7a, 118.7c). Its hook runs first on every `Static`, so the last test
//! holds it to `None` for every static of every face that lowers today. The
//! costred family edits this file alone.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, costred, statics};
use gx_ir::ability::Ability;
use gx_ir::continuous::Duration;
use gx_ir::costred::{CostMod, Scale, Who};
use gx_ir::effect::{Counter, Effect, Mana};
use gx_ir::filter::{CardType, Filter, PlayerRef};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

const YOU: &str = r#"{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}"#;
const OPPONENTS: &str = r#"{"Players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}}"#;
const ALL: &str = r#"{"Players":{"kind":"All"}}"#;
const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// A static whose one change is a spell cost rule.
fn cost(affected: &str, modifier: &str, spells: &str) -> String {
    format!(
        r#"{{"affected":{affected},"changes":[{{"args":{{"SpellCost":{{"modifier":{modifier},"spells":{spells}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}}"#
    )
}

fn reduce(amount: &str, colour: &str, spill: bool) -> String {
    format!(
        r#"{{"Reduce":{{"reductions":[{{"amount":{amount},"color":{colour}}}],"spill_into_generic":{spill}}}}}"#
    )
}

fn constant(n: u8) -> String {
    format!(r#"{{"args":{n},"kind":"Constant"}}"#)
}

fn lowered(x: &str) -> CostMod {
    match costred::ability(&json(x)) {
        Some(Ok(Ability::CostMod(m))) => *m,
        other => panic!("not a cost modifier: {other:?}"),
    }
}

/// "Creature spells you cast cost {1} less" (CR 601.2f, 118.7).
#[test]
fn a_generic_reduction_for_you_lowers() {
    let x = cost(YOU, &reduce(&constant(1), "null", true), CREATURE);
    assert_eq!(
        lowered(&x),
        CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: Who::You,
            spells: Filter::Type(CardType::Creature),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::Fixed,
            coloured_only: false,
            cond: None,
        }
    );
}

/// "Black spells cost {1}{B} less": a coloured amount (CR 118.7c).
#[test]
fn a_coloured_reduction_lowers_with_its_colour() {
    let x = cost(ALL, &reduce(&constant(2), r#""Black""#, true), ANY);
    let m = lowered(&x);
    assert_eq!(
        (m.who, m.pips, m.spells),
        (Who::All, vec![(Some(Mana::B), 2)], Filter::Any)
    );
}

/// "Spells your opponents cast cost {2} more" and a coloured symbol.
#[test]
fn an_increase_for_opponents_lowers() {
    let up = r#"{"Increase":{"parts":[{"Mana":[{"Generic":2},{"Color":"Black"}]}]}}"#;
    let m = lowered(&cost(OPPONENTS, up, ANY));
    assert_eq!(m.who, Who::Opponents);
    assert!(m.increase);
    assert_eq!(m.pips, vec![(None, 2), (Some(Mana::B), 1)]);
}

#[test]
fn a_cost_that_counts_refuses_by_shape() {
    let amount = r#"{"args":{"property":"ManaValue"},"kind":"ObjectProperty"}"#;
    let x = cost(YOU, &reduce(amount, "null", true), ANY);
    assert_eq!(
        refusal(costred::ability(&json(&x)).unwrap()),
        "Expr::ObjectProperty"
    );
    let life = r#"{"Increase":{"parts":[{"Life":{"args":3,"kind":"Constant"}}]}}"#;
    let x = cost(YOU, life, ANY);
    assert_eq!(
        refusal(costred::ability(&json(&x)).unwrap()),
        "shape:cost increase"
    );
}

/// A coloured reduction that does not spill lowers coloured mana only (CR 118.7,
/// 601.2f); the same amount that spills does not carry the mark.
#[test]
fn a_coloured_reduction_that_does_not_spill_is_coloured_only() {
    let x = cost(YOU, &reduce(&constant(1), r#""Red""#, false), ANY);
    let m = lowered(&x);
    assert!(m.coloured_only);
    assert_eq!(m.pips, vec![(Some(Mana::R), 1)]);
    let x = cost(YOU, &reduce(&constant(1), r#""Red""#, true), ANY);
    assert!(!lowered(&x).coloured_only);
    // A generic reduction that does not spill is the ordinary reduction.
    let x = cost(YOU, &reduce(&constant(1), "null", false), ANY);
    assert!(!lowered(&x).coloured_only);
}

/// One `Reduce` of both kinds stays refused: `spill_into_generic` is one flag
/// for the whole modifier.
#[test]
fn a_reduction_mixing_coloured_only_and_generic_refuses() {
    let m = r#"{"Reduce":{"reductions":[{"amount":{"args":1,"kind":"Constant"},"color":"Red"},{"amount":{"args":1,"kind":"Constant"},"color":null}],"spill_into_generic":false}}"#;
    let x = cost(YOU, m, ANY);
    assert_eq!(
        refusal(costred::ability(&json(&x)).unwrap()),
        "shape:cost spill"
    );
}

/// "Angel spells and Human spells you cast cost {1} less for each +1/+1 counter
/// on this" lowers with `Scale::PerSourceCounter(Counter::PlusOne)` (CR 601.2f);
/// other counter kinds or recipients stay refused by shape.
#[test]
fn a_reduction_per_plus_one_counter_on_source_lowers() {
    let cc = r#"{"args":{"information":"CurrentOrLastKnown","kind":{"PowerToughness":[1,1]},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}},"kind":"CountCounters"}"#;
    let spells = r#"{"args":[{"args":"Angel","kind":"Subtype"},{"args":"Human","kind":"Subtype"}],"kind":"AnyOf"}"#;
    let x = cost(YOU, &reduce(cc, "null", true), spells);
    assert_eq!(
        lowered(&x),
        CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: Who::You,
            spells: Filter::AnyOf(vec![
                Filter::Subtype("Angel".to_owned()),
                Filter::Subtype("Human".to_owned()),
            ]),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::PerSourceCounter(Counter::PlusOne),
            coloured_only: false,
            cond: None,
        }
    );
    // Named object counters (e.g. oil counters) also lower to `PerSourceCounter`.
    let named = r#"{"args":{"information":"CurrentOrLastKnown","kind":{"Named":"OilCounter"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}},"kind":"CountCounters"}"#;
    let oil = lowered(&cost(YOU, &reduce(named, "null", true), ANY));
    assert!(matches!(oil.scale, Scale::PerSourceCounter(Counter::Plain(_))));
    // Player-only counter kinds or non-source recipients still refuse.
    let player_counter = r#"{"args":{"information":"CurrentOrLastKnown","kind":{"Named":"PoisonCounter"},"recipients":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"}},"kind":"CountCounters"}"#;
    let bad = cost(YOU, &reduce(player_counter, "null", true), ANY);
    assert_eq!(
        refusal(costred::ability(&json(&bad)).unwrap()),
        "shape:poison counter on object"
    );
}

#[test]
fn other_players_and_two_changes_refuse() {
    let x = cost(
        r#"{"Players":{"args":{"kind":"Active"},"kind":"OthersThan"}}"#,
        &reduce(&constant(1), "null", true),
        ANY,
    );
    assert!(costred::ability(&json(&x)).unwrap().is_err());
    let one = r#"{"args":{"SpellCost":{"modifier":{"Reduce":{"reductions":[{"amount":{"args":1,"kind":"Constant"},"color":null}],"spill_into_generic":true}},"spells":{"kind":"Any"}}},"kind":"PlayerRule"}"#;
    let x = format!(r#"{{"affected":{YOU},"changes":[{one},{one}],"kind":"Ordinary"}}"#);
    assert_eq!(
        refusal(costred::ability(&json(&x)).unwrap()),
        "shape:cost changes"
    );
}

/// A static that is not a spell cost reduction or increase is not this
/// family's: `None`, so today's path and refusal stand.
#[test]
fn everything_else_keeps_the_static_path() {
    // A cost in place of the mana cost is a player's rule (CR 118.9), which `lower::player_rule` reads.
    let alt = r#"{"Alternate":{"cost":"Free","limit":null}}"#;
    assert!(costred::ability(&json(&cost(YOU, alt, ANY))).is_none());
    for x in [
        r#"{"changes":[]}"#.to_owned(),
        r#"{"affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},"changes":[{"args":{"Prohibit":{}},"kind":"PlayerRule"}],"kind":"Ordinary"}"#.to_owned(),
    ] {
        assert!(costred::ability(&json(&x)).is_none());
        let a = json(&format!(r#"{{"kind":"Static","args":{x}}}"#));
        assert_eq!(
            refusal(ability::ability(&a)),
            refusal(statics::ability(&json(&x)))
        );
    }
}

/// The hook's site: `Static` lowers a cost modifier through
/// `ability::ability`.
#[test]
fn the_static_site_lowers_a_cost_modifier() {
    let x = cost(YOU, &reduce(&constant(1), "null", true), CREATURE);
    let a = json(&format!(r#"{{"kind":"Static","args":{x}}}"#));
    assert!(matches!(ability::ability(&a), Ok(Ability::CostMod(_))));
}

/// The kinds a cost modifier's static is made of.
const READ: [&str; 12] = [
    "Change::PlayerRule",
    "EffectSubjects::Players",
    "PlayerRule::SpellCost",
    "SpellCostModifier::Reduce",
    "SpellCostModifier::Increase",
    "CostPart::Mana",
    "ManaSymbol::Generic",
    "ManaSymbol::Color",
    "Expr::CountCounters",
    "Mechanic::Affinity",
    "Mechanic::Convoke",
    "Mechanic::Improvise",
];

/// Every static ability of every face that lowers today and uses none of this
/// family's kinds goes through `costred::ability` untouched (`None`), so the hook,
/// which runs first, never takes a face from today's lowering (review
/// #660 R9). Card data: the pinned release (skips, saying so, when absent).
#[test]
fn costred_takes_nothing_that_lowers_today() {
    use gx_front::census::Schema;
    use gx_front::{lower, ogram};
    use std::collections::BTreeSet;
    let Some(dir) = ogram::default_dir() else {
        println!("w10_costred: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("the schema's types");
    let lowers: BTreeSet<String> = lower::cached_shared(&rel)
        .expect("the faces decode")
        .iter()
        .map(|l| l.oracle_id.clone())
        .collect();
    let mut seen = 0usize;
    rel.faces(|f, _| {
        if !f.pool || !lowers.contains(&f.oracle_id) {
            return;
        }
        for a in f.card.get("abilities").and_then(Value::arr).unwrap_or(&[]) {
            let mut kinds = BTreeSet::new();
            schema.ability(a, &mut kinds);
            if kinds.iter().any(|k| READ.contains(&k.as_str())) {
                continue;
            }
            let mut x = a;
            while x.get("kind").and_then(Value::str) == Some("WithPresentation") {
                x = x
                    .get("args")
                    .and_then(|v| v.get("ability"))
                    .unwrap_or(&Value::Null);
            }
            if x.get("kind").and_then(Value::str) != Some("Static") {
                continue;
            }
            let args = x.get("args").unwrap_or(&Value::Null);
            assert!(
                costred::ability(args).is_none(),
                "costred takes a static of {}",
                f.oracle_id
            );
            seen += 1;
        }
    })
    .expect("the faces decode");
    assert!(seen > 0, "no static ability checked");
}

/// TC1-I363 (no silent drops, review #1339 item 11): a spell-cost static
/// with a key the costred family does not read refuses by shape through the
/// `Static` dispatch (CR 601.2f, 604.1), naming the key, where it used to
/// lower to an unconditional `CostMod`. Inert extras still lower.
#[test]
fn a_cost_static_with_an_unread_key_is_refused() {
    let base = cost(YOU, &reduce(&constant(1), "null", true), CREATURE);
    let with = |extra: &str| {
        let x = format!("{},{extra}}}", base.strip_suffix('}').expect("an object"));
        json(&format!(r#"{{"kind":"Static","args":{x}}}"#))
    };
    for (key, val) in [
        ("condition", r#"{"kind":"SomeCondition"}"#),
        ("zone", r#""Graveyard""#),
    ] {
        let a = with(&format!(r#""{key}":{val}"#));
        let e = refusal(ability::ability(&a));
        assert!(
            e.starts_with("shape:") && e.contains(key),
            "{key}: expected a shape refusal naming the key, got {:?}",
            ability::ability(&a)
        );
    }
    let want = ability::ability(&json(&format!(r#"{{"kind":"Static","args":{base}}}"#)));
    assert!(matches!(want, Ok(Ability::CostMod(_))));
    for extra in [
        r#""condition":null"#,
        r#""condition":{}"#,
        r#""zones":[]"#,
        r#""flag":false"#,
        r#""count":0"#,
    ] {
        assert_eq!(ability::ability(&with(extra)), want, "extra={extra}");
    }
}

/// "Spells you cast cost {1} less for each creature you control with power 4 or
/// greater" (CR 601.2f, 118.7a): one reduction counted by a battlefield set
/// scales by it, and only for "you".
#[test]
fn a_reduction_counted_by_permanents_scales_by_the_set() {
    let set = r#"{"args":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"},"kind":"CountObjects"}"#;
    let m = lowered(&cost(YOU, &reduce(set, "null", true), ANY));
    assert_eq!(m.pips, vec![(None, 1)]);
    assert!(matches!(m.scale, Scale::PerCounted(_)), "{:?}", m.scale);
    assert!(!m.increase);
    // The count reads the controller's own battlefield: another player's spells refuse.
    let x = cost(OPPONENTS, &reduce(set, "null", true), ANY);
    assert_eq!(refusal(costred::ability(&json(&x)).unwrap()), "shape:cost players");
}

/// The next spell of `subject` made cheaper by `change`, under the key the release says it with.
fn next_spell(this_turn: bool, spells: &str, change: &str) -> Result<Effect, String> {
    let you = r#"{"kind":"AbilityController"}"#;
    let next = format!(
        r#"{{"Next":{{"from_hand":false,"player":{you},"spells":{spells},"this_turn":{this_turn}}}}}"#
    );
    let x = format!(
        r#"{{"args":{{"changes":[{{"args":{change},"kind":"SpellCost"}}],"subject":{next}}},"kind":"ChangeSpell"}}"#
    );
    gx_front::lower::ability::effect(&json(&x)).map_err(|e| format!("{e:?}"))
}

/// "The next spell you cast this turn costs {1} less" is given to its player until that cast (CR 601.2f,
/// 611.2a); with no end named it is refused by name.
#[test]
fn a_reduction_of_the_next_spell_is_given_to_the_player_until_that_cast() {
    let less = reduce(&constant(1), "null", true);
    let Ok(Effect::SeatAbility(x)) = next_spell(true, CREATURE, &less) else {
        panic!("not given to a player");
    };
    assert!(x.next_spell && x.until == Duration::EndOfTurn && x.seat == PlayerRef::You);
    let Ability::CostMod(m) = &x.ability else {
        panic!("not a cost modifier");
    };
    assert_eq!(m.spells, Filter::Type(CardType::Creature));
    assert_eq!((&m.pips[..], &m.scale), (&[(None, 1)][..], &Scale::Fixed));
    assert!(next_spell(false, CREATURE, &less).is_err());
}

/// A static whose one change is a rule on what abilities cost.
fn activation(abilities: &str, change: &str, floor: &str) -> String {
    format!(
        r#"{{"affected":{YOU},"changes":[{{"args":{{"ActivationCost":{{"abilities":{abilities},"change":{change},"floor":{floor}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}}"#
    )
}

/// What activated abilities cost is a cost modifier too (CR 602.2b, 118.7): its sort, whether a mana ability is among
/// them, and the source or the target that a filter reads. A floor lowers to a floored scale; a source beside a
/// target is refused.
#[test]
fn a_change_of_what_abilities_cost_lowers_to_a_cost_modifier() {
    use gx_ir::ability::AbilitySort;
    use gx_ir::costred::Priced;
    let less = r#"{"Reduce":{"args":[{"args":{"family":"CostReductionSymbol","form":"CostReduceGeneric","operands":[{"args":2,"kind":"Integer"}]},"kind":"Term"}],"kind":"List"}}"#;
    let equip = r#"{"args":{"Keyword":"Equip"},"kind":"OnStack"}"#;
    let creature = r#"{"args":{"args":"Creature","kind":"CardType"},"kind":"AbilityOf"}"#;
    let source = r#"{"args":{"args":{"args":{"kind":"Source"},"kind":"One"},"kind":"Objects"},"kind":"TargetsAny"}"#;
    let no_mana = r#"{"args":{"args":"Mana","kind":"OnStack"},"kind":"Not"}"#;
    let all = |xs: &[&str]| format!(r#"{{"args":[{}],"kind":"AllOf"}}"#, xs.join(","));
    let of = |sort, mana| Priced::Abilities { sort, mana };

    let m = lowered(&activation(equip, less, "null"));
    assert_eq!((m.of, m.who), (of(Some(AbilitySort::Equip), false), Who::You));
    assert_eq!((m.pips, m.increase, m.spells), (vec![(None, 2)], false, Filter::Any));
    let m = lowered(&activation(creature, less, "null"));
    assert_eq!((m.of, m.spells), (of(None, true), Filter::Type(CardType::Creature)));
    let m = lowered(&activation(&all(&[creature, no_mana]), less, "null"));
    assert_eq!(m.of, of(None, false));
    let m = lowered(&activation(&all(&[equip, source]), less, "null"));
    assert!(matches!(m.spells, Filter::HasTargetMatching(_)));

    let m = lowered(&activation(equip, less, "1"));
    assert_eq!(m.scale, Scale::Floored(Box::new(Scale::Fixed), 1));
    let refused = |x: &str| refusal(costred::ability(&json(x)).unwrap());
    let both = all(&[creature, source]);
    assert_eq!(refused(&activation(&both, less, "null")), "shape:ability cost source and target");
}
