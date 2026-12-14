//! A count of what each player controls inside a "for each player" loop
//! (`gx_front::lower::filter`, CR 608.2c, 109.5). The samples are
//! hand-written JSON literals in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjSet, Relation};
use gx_front::ir::value::Value;
use gx_front::json;
use gx_front::lower::ability;

/// The effects of a spell whose one instruction is a loop over all players
/// losing life by the number of creatures `who` controls.
fn lowered(who: &str) -> Result<Vec<Effect>, String> {
    let count = format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{who}}}]}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}}"#
    );
    let op = format!(
        r#"{{"kind":"LoseLife","args":{{"amount":{count},"players":{{"kind":"One","args":{{"kind":"Bound","args":0}}}}}}}}"#
    );
    let inner = format!(r#"{{"kind":"Effect","args":{{"operation":{op},"result":4294967295}}}}"#);
    let each = format!(
        r#"{{"kind":"ForEachPlayer","args":{{"binding":0,"body":{{"instructions":[{inner}]}},"in_chosen_direction":false,"players":{{"kind":"All"}},"starting_with":null}}}}"#
    );
    let spell = format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{each}]}}}}}}"#
    );
    let Ability::Spell(b) = ability::ability(&json::parse(spell.as_bytes()).expect("parses"))?
    else {
        panic!("not a spell");
    };
    Ok(b.effects)
}

const BOUND: &str = r#"{"kind":"One","args":{"kind":"Bound","args":0}}"#;

/// "They control" names the loop's seat: the count's filter holds
/// `Relation::Bound` of the loop's binding.
#[test]
fn what_they_control_names_the_loops_seat() {
    let got = lowered(BOUND).expect("lowers");
    let [Effect::ForEachPlayer(each)] = got.as_slice() else {
        panic!("not one loop: {got:?}");
    };
    let [Effect::LoseLife(_, Value::Count(set))] = each.body.as_slice() else {
        panic!("not one loss: {:?}", each.body);
    };
    let ObjSet::Zone { filter, .. } = &**set else {
        panic!("not a zone set: {set:?}");
    };
    assert_eq!(
        *filter,
        Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::Bound(0))
            ])
        ])
    );
}

/// Any other player set keeps the `relation` refusal.
#[test]
fn any_other_player_set_keeps_its_refusal() {
    let other = r#"{"kind":"All"}"#;
    assert!(lowered(other).is_err());
}
