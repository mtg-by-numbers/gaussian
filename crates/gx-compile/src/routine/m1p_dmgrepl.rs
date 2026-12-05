//! `gx-compile::routine::m1p_dmgrepl`: the M1P-8a lane's compile path (CR 614.1a,
//! 615.1a, 616.1). The two damage `Repl` variants compile to `DAMAGE_DEALT`
//! rows:
//!
//! - [`Repl::DamageMultiply`] by `n`: routine `MULTIPLY` with argument `n`,
//!   a modified event of the other class (CR 616.1e). Two shapes have codes:
//!   sources you control onto an opponent or their permanents (`YOU` source,
//!   `OPPONENT` affected), and creatures you control onto anything
//!   (`CREATURE_YOU` source, `ANY` affected).
//! - [`Repl::PreventDamage`]: a prevention row (routine `PREVENT` all).
//!   Noncombat damage to other creatures you control is `OTHER_CREATURE_YOU`
//!   with the `NONCOMBAT` qualifier; "to and by this" (the lowering's one
//!   `PreventDamage` whose sources and objects are both the source) is two
//!   `COMBAT` rows, one affected `SELF`, one sourced `SELF`.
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
    match (sources, objects, players) {
        (s, Filter::Controller(Relation::Opponent), PlayerSet::Opponents(PlayerRef::You))
            if *s == you =>
        {
            Ok((filter::YOU, filter::OPPONENT))
        }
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
    if *sources == me && *objects == me && players == Some(&PlayerSet::All) {
        if dk != DamageClass::Combat {
            return Err("engine:damage prevention to and by".into());
        }
        out.push(row(qual::COMBAT, filter::SELF, filter::ANY));
        out.push(row(qual::COMBAT, filter::ANY, filter::SELF));
        return Ok(());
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
