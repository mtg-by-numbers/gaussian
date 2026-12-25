//! `gx-front::lower::keyword_act::empower`: `KeywordAction::EmpowerJace`
//! (CR 701.71a), from the effects a card's text could spell out.
//!
//! | Instruction | Lowers to |
//! |---|---|
//! | `Keyword { EmpowerJace { amount: N }, actor: you }` | `If` you control no such token, `CreateTokens` of one ([`face`]); then `KeywordAct::CountersOnChosen` of N loyalty counters among the such tokens you control |
//!
//! State-based actions are not checked between the steps of one resolution, so
//! the new token, which has 0 loyalty until the counters are put on it, is not
//! lost (CR 704.3, 704.5i). An actor other than the ability's controller refuses
//! `shape:empower actor`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{field, is_you};
use crate::json::Value;
use crate::lower::filter::number;
use crate::lower::{Refusal, shape};
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Counter, Effect, KeywordAct};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value as Num};

/// The planeswalker type the rule names (CR 205.3j, 701.71a).
const SUBTYPE: &str = "Jace";

/// The token of CR 701.71a: a blue planeswalker with no loyalty of its own and
/// two loyalty abilities. Its name comes from its subtype (CR 111.4).
fn face() -> TokenFace {
    let loyalty = |n, effect| Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Loyalty(n)],
        },
        limits: Limits::default(),
        body: Body {
            effects: vec![effect],
            ..Default::default()
        },
    };
    // Mutant: the token has no abilities.
    let abilities = if crate::toggle::on("empower-token-has-no-abilities") {
        Vec::new()
    } else {
        vec![
            loyalty(
                -1,
                Effect::Library(Box::new(Library::Surveil(PlayerRef::You, Num::Fixed(1)))),
            ),
            loyalty(
                -3,
                Effect::Draw(PlayerSet::One(PlayerRef::You), Num::Fixed(1)),
            ),
        ]
    };
    TokenFace {
        types: vec![CardType::Planeswalker],
        subtypes: vec![SUBTYPE.to_owned()],
        colours: vec![Colour::U],
        abilities,
        ..TokenFace::default()
    }
}

/// The such tokens you control on the battlefield (CR 701.71a): control at that
/// moment, whoever made them; a nontoken permanent of the type is none of them.
fn mine() -> ObjSet {
    let mut parts = vec![
        Filter::Type(CardType::Planeswalker),
        Filter::Controller(Relation::You),
    ];
    // Mutant: any planeswalker you control counts and may be chosen.
    if !crate::toggle::on("empower-chooses-any-planeswalker") {
        parts.push(Filter::Subtype(SUBTYPE.to_owned()));
        parts.push(Filter::Token);
    }
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(parts),
    }
}

/// Lowers the action (module docs).
pub(in crate::lower) fn lower(a: &Value, x: &Value) -> Result<Vec<Effect>, Refusal> {
    crate::lower::statics::check_keys(x, &["amount"]).map_err(|_| shape("empower"))?;
    if !is_you(field(a, "actor")) {
        return Err(shape("empower actor"));
    }
    let n = number(field(x, "amount"))?;
    // Mutant: one counter, whatever the number.
    let n = if crate::toggle::on("empower-one-counter") {
        Num::Fixed(1)
    } else {
        n
    };
    let mut token = face();
    // Mutant: the token enters with the counters; none are put on it.
    let enters_with = crate::toggle::on("empower-token-enters-with-its-counters");
    if enters_with {
        token.abilities.push(Ability::Enter(Box::new(Entry {
            counters: vec![(Counter::Loyalty, n.clone())],
            ..Entry::default()
        })));
    }
    let make = Effect::CreateTokens(Box::new(CreateTokens {
        count: Num::Fixed(1),
        who: PlayerRef::You,
        face: token,
    }));
    let grow = Effect::KeywordAct(Box::new(KeywordAct::CountersOnChosen {
        set: mine(),
        counter: Counter::Loyalty,
        n,
    }));
    let none = Cond::Compare(Num::Count(Box::new(mine())), Cmp::Eq, Num::Fixed(0));
    // Mutant: a token is made though you control one already.
    if crate::toggle::on("empower-always-makes-a-token") {
        return Ok(vec![make, grow]);
    }
    // Mutant: state-based actions are checked between the two steps, so a new
    // token is lost before any counter is put on it.
    if enters_with || crate::toggle::on("empower-token-lost-before-its-counters") {
        return Ok(vec![Effect::If {
            cond: none,
            then: vec![make],
            otherwise: vec![grow],
        }]);
    }
    Ok(vec![
        Effect::If {
            cond: none,
            then: vec![make],
            otherwise: Vec::new(),
        },
        grow,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn action(actor: &str, amount: &str) -> Result<Vec<Effect>, Refusal> {
        let v = crate::json::parse(
            format!(r#"{{"action":{{"EmpowerJace":{{"amount":{amount}}}}},"actor":{actor}}}"#)
                .as_bytes(),
        )
        .expect("json");
        lower(&v, field(field(&v, "action"), "EmpowerJace"))
    }

    const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    const FOUR: &str = r#"{"args":4,"kind":"Constant"}"#;

    /// CR 701.71a: the token when you control none, then N loyalty counters on
    /// one of yours.
    #[test]
    fn it_makes_the_token_if_there_is_none_then_puts_n_counters_on_one() {
        let v = action(YOU, FOUR).expect("lowers");
        let [
            Effect::If {
                then, otherwise, ..
            },
            Effect::KeywordAct(grow),
        ] = v.as_slice()
        else {
            panic!("a test and a choice: {v:?}");
        };
        let [Effect::CreateTokens(t)] = then.as_slice() else {
            panic!("one token: {then:?}");
        };
        assert!(otherwise.is_empty());
        assert_eq!(t.count, Num::Fixed(1));
        assert_eq!(t.face.colours, vec![Colour::U]);
        let costs: Vec<_> = t
            .face
            .abilities
            .iter()
            .map(|a| match a {
                Ability::Activated { cost, .. } => cost.parts.clone(),
                _ => Vec::new(),
            })
            .collect();
        assert_eq!(
            costs,
            [vec![CostPart::Loyalty(-1)], vec![CostPart::Loyalty(-3)]]
        );
        assert!(matches!(
            &**grow,
            KeywordAct::CountersOnChosen {
                counter: Counter::Loyalty,
                n: Num::Fixed(4),
                ..
            }
        ));
    }

    /// Another player as the actor is refused by name.
    #[test]
    fn another_actor_refuses() {
        let other = r#"{"args":{"kind":"EventPlayer"},"kind":"One"}"#;
        assert_eq!(action(other, FOUR), Err(shape("empower actor")));
    }
}
