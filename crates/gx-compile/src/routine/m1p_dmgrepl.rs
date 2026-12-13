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
use crate::replace::{ProgFilters, ReplDef, class, filter, flags, kind, qual, routine};
use gx_ir::ability::{DamageClass, Repl};
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, PlayerSet, Relation};

/// The M1P-8a lane's compile path for `r`, pushing its definitions onto
/// `out`: the fixed codes first, and where every one of them refuses, the
/// general arm over program filters ([`super::dmgrepl_any`]); any other variant
/// refuses.
pub(crate) fn row(
    r: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    let n = out.len();
    match fixed(r, out) {
        Err(e) => {
            out.truncate(n);
            super::dmgrepl_any::row(r, out, pf).map_err(|g| if g == LEFT_SHAPE { e } else { g })
        }
        done => done,
    }
}

/// The refusal the general arm answers for a shape the fixed rows own.
pub(super) const LEFT_SHAPE: &str = "engine:damage fixed shape";

/// The fixed codes of the lane's four variants.
fn fixed(r: &Repl, out: &mut Vec<ReplDef>) -> Result<(), Refusal> {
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
        Repl::DamagePlus {
            sources,
            objects,
            players,
            kind: dk,
            amount,
        } => {
            if *amount == 0 {
                return Err("engine:damage plus amount 0".into());
            }
            let (source, affected) = plus(sources, objects, players)?;
            out.push(def(
                qual_of(*dk),
                0,
                routine::code(routine::ADD, u16::from(*amount)),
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

/// The source and affected codes of an additive damage replacement (CR 614.1a).
fn plus(sources: &Filter, objects: &Filter, players: &PlayerSet) -> Result<(u16, u16), Refusal> {
    if *objects != Filter::Any || *players != PlayerSet::All {
        return Err("engine:damage plus recipients".into());
    }
    let red_spell_you = Filter::AllOf(vec![
        Filter::Colour(Colour::R),
        Filter::AnyOf(vec![
            Filter::Type(CardType::Instant),
            Filter::Type(CardType::Sorcery),
        ]),
        Filter::Controller(Relation::You),
    ]);
    let red_pw_you = Filter::AllOf(vec![
        Filter::Type(CardType::Planeswalker),
        Filter::Colour(Colour::R),
        Filter::Controller(Relation::You),
    ]);
    if *sources == red_spell_you {
        Ok((filter::RED_SPELL_YOU, filter::ANY))
    } else if *sources == red_pw_you {
        Ok((filter::RED_PLANESWALKER_YOU, filter::ANY))
    } else {
        Err("engine:damage plus sources".into())
    }
}

/// Qualifier code of a damage class (CR 120.2, 510.2).
pub(super) const fn qual_of(dk: DamageClass) -> u8 {
    match dk {
        DamageClass::Any => qual::ANY,
        DamageClass::Combat => qual::COMBAT,
        DamageClass::Noncombat => qual::NONCOMBAT,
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
    let host = Filter::SameObject(ObjRef::AttachedToSource);
    let creature_you = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let all = routine::code(routine::PREVENT, routine::ALL);
    let row = |q, affected, source| def(q, flags::PREVENTION, all, affected, source);
    // "To and by" or "by" an object (CR 615.1a): the source itself or its host.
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
        if sources == obj && *objects == Filter::Any && players == Some(&PlayerSet::All) {
            out.push(row(qual_of(dk), filter::ANY, code));
            return Ok(());
        }
    }
    if *sources == creature_you && *objects == Filter::Any && players == Some(&PlayerSet::All) {
        out.push(row(qual_of(dk), filter::ANY, filter::CREATURE_YOU));
        return Ok(());
    }
    if *objects == Filter::Not(Box::new(Filter::Any))
        && players == Some(&PlayerSet::One(PlayerRef::You))
    {
        out.push(row(qual_of(dk), filter::YOU, prevent_source(sources)?));
        return Ok(());
    }
    if (*objects == me || *objects == host) && players.is_none() {
        let affected = if *objects == me {
            filter::SELF
        } else {
            filter::HOST
        };
        out.push(row(qual_of(dk), affected, prevent_source(sources)?));
        return Ok(());
    }
    if *sources == Filter::Any && *objects == creature_you && players.is_none() {
        out.push(row(qual_of(dk), filter::CREATURE_YOU, filter::ANY));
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

/// Source filter code of a static all-damage prevention (CR 615.1, 609.7c).
fn prevent_source(sources: &Filter) -> Result<u16, Refusal> {
    // Wrong compile (scenario mutant `PreventionSourceClauseDropped`):
    // the creature clause is dropped, so every source's damage is prevented.
    if *sources == Filter::Type(CardType::Creature)
        && crate::toggle::on("prevention-source-clause-dropped")
    {
        return Ok(filter::ANY);
    }
    source_code(sources).ok_or_else(|| "engine:damage prevention sources".into())
}

/// Maps a supported damage source clause to its `repl_index::filter` code.
fn source_code(sources: &Filter) -> Option<u16> {
    use gx_ir::filter::Colour;
    Some(match sources {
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
        _ => return None,
    })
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
    // Wrong compile (scenario mutant `PreventAmountSourceDropped`): the
    // source clause is dropped, so every source's damage is prevented.
    if crate::toggle::on("prevent-amount-source-dropped") {
        return Ok(filter::ANY);
    }
    source_code(sources).ok_or_else(|| "engine:damage prevention amount sources".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::filter::Colour;

    fn compile(r: Repl) -> Result<Vec<(u8, u16, u16, u8)>, Refusal> {
        let mut out = Vec::new();
        fixed(&r, &mut out)?;
        Ok(out
            .into_iter()
            .map(|d| (d.qualifier, d.affected, d.source, d.flags))
            .collect())
    }

    #[test]
    fn static_prevent_all_shapes_compile() {
        let host = Filter::SameObject(ObjRef::AttachedToSource);
        let me = Filter::SameObject(ObjRef::Source);
        let none = Filter::Not(Box::new(Filter::Any));
        // Prevent all damage to you.
        assert_eq!(
            compile(Repl::PreventDamage {
                sources: Filter::Any,
                objects: none.clone(),
                players: Some(PlayerSet::One(PlayerRef::You)),
                kind: DamageClass::Any,
            }),
            Ok(vec![(
                qual::ANY,
                filter::YOU,
                filter::ANY,
                flags::PREVENTION
            )])
        );
        // Prevent all or combat damage dealt by host.
        assert_eq!(
            compile(Repl::PreventDamage {
                sources: host.clone(),
                objects: Filter::Any,
                players: Some(PlayerSet::All),
                kind: DamageClass::Combat,
            }),
            Ok(vec![(
                qual::COMBAT,
                filter::ANY,
                filter::HOST,
                flags::PREVENTION
            )])
        );
        // Prevent all damage dealt to host.
        assert_eq!(
            compile(Repl::PreventDamage {
                sources: Filter::Any,
                objects: host,
                players: None,
                kind: DamageClass::Any,
            }),
            Ok(vec![(
                qual::ANY,
                filter::HOST,
                filter::ANY,
                flags::PREVENTION
            )])
        );
        // Prevent all damage dealt to self by a colour or artifact.
        assert_eq!(
            compile(Repl::PreventDamage {
                sources: Filter::Colour(Colour::R),
                objects: me,
                players: None,
                kind: DamageClass::Any,
            }),
            Ok(vec![(
                qual::ANY,
                filter::SELF,
                filter::COLOUR_W + 3,
                flags::PREVENTION
            )])
        );
    }

    #[test]
    fn damage_plus_shapes_compile_and_unknown_refuse() {
        let red_spell = Filter::AllOf(vec![
            Filter::Colour(Colour::R),
            Filter::AnyOf(vec![
                Filter::Type(CardType::Instant),
                Filter::Type(CardType::Sorcery),
            ]),
            Filter::Controller(Relation::You),
        ]);
        let red_pw = Filter::AllOf(vec![
            Filter::Type(CardType::Planeswalker),
            Filter::Colour(Colour::R),
            Filter::Controller(Relation::You),
        ]);
        let mut out = Vec::new();
        fixed(
            &Repl::DamagePlus {
                sources: red_spell.clone(),
                objects: Filter::Any,
                players: PlayerSet::All,
                kind: DamageClass::Any,
                amount: 2,
            },
            &mut out,
        )
        .expect("red spell compiles");
        fixed(
            &Repl::DamagePlus {
                sources: red_pw,
                objects: Filter::Any,
                players: PlayerSet::All,
                kind: DamageClass::Any,
                amount: 2,
            },
            &mut out,
        )
        .expect("red planeswalker compiles");
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].routine, routine::code(routine::ADD, 2));
        assert_eq!(
            (out[0].source, out[0].affected),
            (filter::RED_SPELL_YOU, filter::ANY)
        );
        assert_eq!(out[1].routine, routine::code(routine::ADD, 2));
        assert_eq!(
            (out[1].source, out[1].affected),
            (filter::RED_PLANESWALKER_YOU, filter::ANY)
        );
        assert_eq!(
            compile(Repl::DamagePlus {
                sources: red_spell,
                objects: Filter::Any,
                players: PlayerSet::All,
                kind: DamageClass::Any,
                amount: 0,
            }),
            Err("engine:damage plus amount 0".into())
        );
        assert_eq!(
            compile(Repl::DamagePlus {
                sources: Filter::Any,
                objects: Filter::Any,
                players: PlayerSet::All,
                kind: DamageClass::Any,
                amount: 2,
            }),
            Err("engine:damage plus sources".into())
        );
    }
}
