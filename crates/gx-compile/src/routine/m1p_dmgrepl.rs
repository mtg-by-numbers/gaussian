//! `gx-compile::routine::m1p_dmgrepl`: the M1P-8a lane's compile path (CR 614.1a,
//! 615.1a, 616.1). The two damage `Repl` variants compile to `DAMAGE_DEALT`
//! rows:
//!
//! - [`Repl::DamageMultiply`] by `n`: routine `MULTIPLY` with argument `n`,
//!   a modified event of the other class (CR 616.1e). Four shapes have codes:
//!   sources you control onto an opponent or their permanents (`YOU` source,
//!   `OPPONENT` affected), sources you control onto any permanent or player
//!   (`YOU` source, `ANY` affected), any source onto any permanent or player
//!   (`ANY` source, `ANY` affected), and creatures you control onto anything
//!   (`CREATURE_YOU` source, `ANY` affected).
//! - [`Repl::PreventDamage`]: a prevention row (routine `PREVENT` all).
//!   Noncombat damage to other creatures you control is `OTHER_CREATURE_YOU`
//!   with the `NONCOMBAT` qualifier; "to and by this" (the lowering's one
//!   `PreventDamage` whose sources and objects are both the source) is two
//!   `COMBAT` rows, one affected `SELF`, one sourced `SELF`; the same pair
//!   over the object the source is attached to ("to and by enchanted
//!   creature", combat or all damage) is a `HOST` row on each side. All damage to
//!   this (kind `Any`) is one `SELF` row, its source `ANY` or, "by
//!   creatures", [`filter::CREATURE`].
//! - [`Repl::PreventDamageAmount`]: "prevent `n` of that damage" to you
//!   (`YOU`) or to the object the source is attached to (`HOST`), from any
//!   source or from a colour, an opponent's source, a creature or an
//!   artifact: one row, routine `PREVENT` with `n` (CR 615.10).
//!
//! Any other shape refuses by a precise `engine:` name.

use crate::filter::Refusal;
use crate::replace::{ReplDef, class, filter, flags, kind, qual, routine};
use gx_ir::ability::{DamageClass, Repl};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// The M1P-8a lane's compile path for `r`, pushing its definitions onto
/// `out`; any other variant refuses.
pub(crate) fn row(r: &Repl, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
    match r {
        Repl::DamageMultiply {
            sources,
            objects,
            players,
            factor,
        } => {
            let (source, affected) = multiply(sources, objects, players)?;
            out.push(def(
                qual::ANY,
                0,
                routine::code(routine::MULTIPLY, u16::from(*factor)),
                affected,
                source,
            ));
            Ok(())
        }
        Repl::PreventDamage {
            sources,
            objects,
            players,
            kind: dk,
        } => prevent(sources, objects, players.as_ref(), *dk, out),
        Repl::PreventDamageAmount {
            sources,
            objects,
            players,
            kind: dk,
            amount,
        } => {
            out.push(prevent_amount(
                sources,
                objects.as_ref(),
                players.as_ref(),
                *dk,
                *amount,
            )?);
            Ok(())
        }
        _ => Err("engine:m1p dmgrepl not built".into()),
    }
}

/// One damage definition; `prevention` is the flag byte.
fn def(qualifier: u8, flags: u8, routine: u16, affected: u16, source: u16) -> ReplDef {
    ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier,
        class: class::OTHER,
        flags,
        routine,
        affected,
        source,
    }
}

/// The source and affected codes of a doubler's filters.
fn multiply(
    sources: &Filter,
    objects: &Filter,
    players: &PlayerSet,
) -> Result<(u16, u16), Refusal> {
    let you = Filter::Controller(Relation::You);
    let creature_you = [Filter::Type(CardType::Creature), you.clone()];
    // Wrong compile (scenario mutant `DamageMultiplyRecipientsRestricted`):
    // narrows "any permanent or player" to opponents and "any source" to yours.
    let restricted = crate::toggle::on("damage-multiply-recipients-restricted");
    match (sources, objects, players) {
        (s, Filter::Controller(Relation::Opponent), PlayerSet::Opponents(PlayerRef::You))
            if *s == you =>
        {
            Ok((filter::YOU, filter::OPPONENT))
        }
        (s, Filter::Any, PlayerSet::All) if *s == you => Ok((
            filter::YOU,
            if restricted {
                filter::OPPONENT
            } else {
                filter::ANY
            },
        )),
        (Filter::Any, Filter::Any, PlayerSet::All) => Ok((
            if restricted { filter::YOU } else { filter::ANY },
            filter::ANY,
        )),
        (Filter::AllOf(s), Filter::Any, PlayerSet::All) if s.as_slice() == creature_you => {
            Ok((filter::CREATURE_YOU, filter::ANY))
        }
        _ => Err("engine:damage multiply recipients".into()),
    }
}

/// The rows of a prevention static.
fn prevent(
    sources: &Filter,
    objects: &Filter,
    players: Option<&PlayerSet>,
    dk: DamageClass,
    out: &mut Vec<ReplDef>,
) -> Result<(), Refusal> {
    let me = Filter::SameObject(ObjRef::Source);
    let all = routine::code(routine::PREVENT, routine::ALL);
    let row = |q, affected, source| def(q, flags::PREVENTION, all, affected, source);
    // "To and by" an object (CR 615.1a): two rows, one affected the object,
    // one sourced by it. The object is the source itself ([`filter::SELF`]) or
    // the one it is attached to ([`filter::HOST`], on either side).
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    for (obj, code) in [(&me, filter::SELF), (&host, filter::HOST)] {
        if sources == obj && objects == obj && players == Some(&PlayerSet::All) {
            let q = match dk {
                DamageClass::Combat => qual::COMBAT,
                DamageClass::Any if code == filter::HOST => qual::ANY,
                _ => return Err("engine:damage prevention to and by".into()),
            };
            out.push(row(q, code, filter::ANY));
            out.push(row(q, filter::ANY, code));
            return Ok(());
        }
    }
    if *objects == me && players.is_none() && dk == DamageClass::Any {
        return to_self(sources, out);
    }
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(me)),
    ]);
    if *sources == Filter::Any && *objects == others && players.is_none() {
        let q = match dk {
            DamageClass::Noncombat => qual::NONCOMBAT,
            _ => return Err("engine:damage prevention kind".into()),
        };
        out.push(row(q, filter::OTHER_CREATURE_YOU, filter::ANY));
        return Ok(());
    }
    Err("engine:damage prevention recipients".into())
}

/// "Prevent all damage that would be dealt to this", from any source or "by
/// creatures" (CR 615.1, 609.7c): one row affected `SELF`, combat and
/// noncombat damage alike; the creature clause is [`filter::CREATURE`], read
/// on the damage source wherever it is.
fn to_self(sources: &Filter, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
    let source = match sources {
        Filter::Any => filter::ANY,
        // Wrong compile (scenario mutant `PreventionSourceClauseDropped`):
        // the creature clause is dropped, so every source's damage is prevented.
        Filter::Type(CardType::Creature)
            if crate::toggle::on("prevention-source-clause-dropped") =>
        {
            filter::ANY
        }
        Filter::Type(CardType::Creature) => filter::CREATURE,
        _ => return Err("engine:damage prevention sources".into()),
    };
    let all = routine::code(routine::PREVENT, routine::ALL);
    out.push(def(qual::ANY, flags::PREVENTION, all, filter::SELF, source));
    Ok(())
}

/// "If a source would deal damage to you, prevent `amount` of that damage"
/// (CR 615.10): one prevention row affected `YOU`, routine `PREVENT` with the
/// amount, from any source; the engine prevents that much of each damage
/// event on its own. Any other recipient, source or kind refuses by name.
fn prevent_amount(
    sources: &Filter,
    objects: Option<&Filter>,
    players: Option<&PlayerSet>,
    dk: DamageClass,
    amount: u8,
) -> Result<ReplDef, Refusal> {
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    let affected = match (objects, players) {
        (None, Some(PlayerSet::One(PlayerRef::You))) => filter::YOU,
        (Some(o), None) if *o == host => filter::HOST,
        _ => return Err("engine:damage prevention amount recipients".into()),
    };
    if dk != DamageClass::Any {
        return Err("engine:damage prevention amount kind".into());
    }
    let source = amount_source(sources)?;
    if amount == 0 {
        return Err("engine:damage prevention amount 0".into());
    }
    // Wrong compile (scenario mutant `PreventAmountDropped`): the amount is
    // dropped, so all of each event is prevented.
    let n = if crate::toggle::on("prevent-amount-dropped") {
        routine::ALL
    } else {
        u16::from(amount)
    };
    Ok(def(
        qual::ANY,
        flags::PREVENTION,
        routine::code(routine::PREVENT, n),
        affected,
        source,
    ))
}

/// The source code of a fixed-amount prevention's source clause (CR 615.10,
/// 609.7c): any source, a colour, an opponent's source, a creature or an
/// artifact; any other clause refuses by name.
fn amount_source(sources: &Filter) -> Result<u16, Refusal> {
    use gx_ir::filter::Colour;
    // Wrong compile (scenario mutant `PreventAmountSourceDropped`): the
    // source clause is dropped, so every source's damage is prevented.
    if crate::toggle::on("prevent-amount-source-dropped") {
        return Ok(filter::ANY);
    }
    Ok(match sources {
        Filter::Any => filter::ANY,
        Filter::Colour(c) => {
            let i = match c {
                Colour::W => 0,
                Colour::U => 1,
                Colour::B => 2,
                Colour::R => 3,
                Colour::G => 4,
            };
            filter::COLOUR_W + i
        }
        Filter::Controller(Relation::Opponent) => filter::OPPONENT,
        Filter::Type(CardType::Creature) => filter::CREATURE,
        Filter::Type(CardType::Artifact) => filter::ARTIFACT,
        _ => return Err("engine:damage prevention amount sources".into()),
    })
}
