//! `gx-compile::routine::m1p_dmgrepl_any`: the general arm of the static damage
//! replacements (CR 614.1a, 615.1; issue 2726), tried after every fixed code of
//! [`m1p_dmgrepl`](super::dmgrepl) refused: the sources and recipients name rows
//! of the card's compiled replacement filters (`ProgFilters`). The objects and
//! the players of one effect are one row ([`one_row`]): damage redirected from a
//! player to a permanent meets the same entry again (CR 614.5). "Any
//! object" with the players restricted is the permanent filter, which no seat
//! passes. A source that has left is tested from its last-known characteristics
//! (CR 113.7a, 608.2h, 609.7), with its counters, whether it attacked or blocked and
//! whether it entered this turn; no tapped or attachment state, what blocked it or other
//! history of this turn, so a source filter that reads one
//! refuses by name ([`left_source`]), but for combat damage alone, whose source is in the
//! combat as it is dealt (CR 510.2); recipients are live and fill them all.

use crate::filter::Refusal;
use crate::replace::less::LESS;
use crate::replace::{ProgFilters, ReplDef, filter, flags, routine};
use gx_ir::ability::{DamageClass, Repl};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::shield::DamageHow;

/// The refusal of a source filter that reads what a departed source no longer holds.
const LEFT: &str = "engine:damage source reads state of a source that has left";

/// A variant's sources, objects (`None`: no object row), players (`None`: no
/// player row), and its row with no filter codes yet.
type Parts<'a> = (
    &'a Filter,
    Option<&'a Filter>,
    Option<&'a PlayerSet>,
    ReplDef,
);

/// A damage row of qualifier `dk`, `flags` and `routine`, its codes still 0.
pub(crate) fn template(dk: DamageClass, flags: u8, routine: u16) -> ReplDef {
    ReplDef {
        kind: crate::replace::kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: super::dmgrepl::qual_of(dk),
        class: crate::replace::class::OTHER,
        flags,
        routine,
        affected: 0,
        source: 0,
    }
}

/// The row of the change `how`, for a printed effect and for one an effect makes
/// (CR 614.1a, 615.1).
pub(crate) fn edit(dk: DamageClass, how: DamageHow) -> Result<ReplDef, Refusal> {
    let prevent = |n| template(dk, flags::PREVENTION, routine::code(routine::PREVENT, n));
    let set = |form, n| template(dk, 0, routine::code(form, n));
    Ok(match how {
        DamageHow::Times(n) => set(routine::MULTIPLY, u16::from(n)),
        DamageHow::PreventHalfUp => prevent(routine::HALF_UP),
        DamageHow::PreventHalfDown => prevent(routine::HALF_DOWN),
        DamageHow::PreventAllBut(n) if n > 0 => prevent(routine::ALL_BUT | u16::from(n)),
        DamageHow::Plus(0) | DamageHow::Minus(0) | DamageHow::PreventAllBut(_) => {
            return Err("engine:damage changed by 0".into());
        }
        DamageHow::Plus(n) => set(routine::ADD, u16::from(n)),
        DamageHow::Minus(n) => set(routine::ADD, LESS | u16::from(n)),
        DamageHow::CantBePrevented => {
            // Wrong compile (`UnpreventedAsUndealt`): it is the dealing that can't happen.
            let undealt = crate::toggle::on("unprevented-as-undealt");
            let what = if undealt { 0 } else { routine::NOT_PREVENTED };
            ReplDef {
                class: crate::replace::class::CANT,
                ..set(routine::NONE, what)
            }
        }
        DamageHow::HalfDown => set(routine::MULTIPLY, LESS | 2),
    })
}

/// The parts of the four damage variants.
fn parts(r: &Repl) -> Result<Parts<'_>, Refusal> {
    let prevent = |dk, n| template(dk, flags::PREVENTION, routine::code(routine::PREVENT, n));
    Ok(match r {
        Repl::PreventDamage {
            sources,
            objects,
            players,
            kind,
        } => (
            sources,
            Some(objects),
            players.as_ref(),
            prevent(*kind, routine::ALL),
        ),
        Repl::PreventDamageAmount {
            sources,
            objects,
            players,
            kind,
            amount,
        } if *amount > 0 => (
            sources,
            objects.as_ref(),
            players.as_ref(),
            prevent(*kind, u16::from(*amount)),
        ),
        Repl::DamagePlus {
            sources,
            objects,
            players,
            kind,
            amount,
        } if *amount > 0 => {
            let add = routine::code(routine::ADD, u16::from(*amount));
            (
                sources,
                Some(objects),
                Some(players),
                template(*kind, 0, add),
            )
        }
        Repl::DamageMultiply {
            sources,
            objects,
            players,
            factor,
        } => {
            let times = routine::code(routine::MULTIPLY, u16::from(*factor));
            let t = template(DamageClass::Any, 0, times);
            (sources, Some(objects), Some(players), t)
        }
        Repl::DamageEdit(e) => {
            // Wrong compile (scenario mutant `DamageEditKindDropped`): the class is dropped.
            let dk = if crate::toggle::on("damage-edit-kind-dropped") {
                DamageClass::Any
            } else {
                e.kind
            };
            let t = edit(dk, e.how)?;
            (&e.sources, e.objects.as_ref(), e.players.as_ref(), t)
        }
        Repl::PreventDamageAmount { .. } => return Err("engine:damage prevention amount 0".into()),
        Repl::DamagePlus { .. } => return Err("engine:damage plus amount 0".into()),
        _ => return Err("engine:m1p dmgrepl not built".into()),
    })
}

fn redirect_parts(r: &Repl) -> Result<Parts<'_>, Refusal> {
    use gx_ir::shield::RedirectTo as To;
    use gx_prog::repl::permanent as p;
    let Repl::RedirectDamage {
        sources,
        objects,
        players,
        kind,
        to,
    } = r
    else {
        return Err("engine:m1p dmgrepl not built".into());
    };
    let sub = match to {
        To::Source => p::DAMAGE_TO_SOURCE,
        To::Controller => p::DAMAGE_TO_CONTROLLER,
        To::AttachedHost => p::DAMAGE_TO_HOST,
        To::SourceController => p::DAMAGE_TO_DEALER,
        To::HostController => p::DAMAGE_TO_HOST_CONTROLLER,
        To::Target(_) | To::Object(_) => return Err("engine:static redirect to target".into()),
    };
    Ok((
        sources,
        Some(objects),
        players.as_ref(),
        template(*kind, 0, p::damage_to(sub)),
    ))
}

/// Compiles `r` (one of the four damage variants) over program filters.
pub(crate) fn row(
    r: &Repl,
    out: &mut Vec<ReplDef>,
    pf: &mut ProgFilters<'_>,
) -> Result<(), Refusal> {
    // "To and by" the source or its host is the pair of fixed rows, never this arm.
    if let Repl::PreventDamage {
        sources, objects, ..
    } = r
        && sources == objects
        && matches!(
            sources,
            Filter::SameObject(ObjRef::Source | ObjRef::AttachedToSource)
        )
    {
        return Err(super::dmgrepl::LEFT_SHAPE.into());
    }
    let (sources, objects, players, def) = if matches!(r, Repl::RedirectDamage { .. }) {
        redirect_parts(r)?
    } else {
        parts(r)?
    };
    let combat_only = def.qualifier == super::dmgrepl::qual_of(DamageClass::Combat);
    let source = source_code(sources, combat_only, pf)?;
    for affected in recipients(objects, players, |f| pf.code(f))? {
        out.push(ReplDef {
            affected,
            source,
            ..def
        });
    }
    Ok(())
}

/// The code of a damage source filter, "another" kept (CR 609.7); `combat_only`: of combat
/// damage alone.
pub(crate) fn source_code(
    sources: &Filter,
    combat_only: bool,
    pf: &mut ProgFilters<'_>,
) -> Result<u16, Refusal> {
    // Wrong compile (scenario mutant `ReplAnotherForgotten`): "another" is dropped,
    // so the source's own damage is changed too.
    if crate::toggle::on("repl-another-forgotten") {
        return pf.source(&without_another(sources), combat_only);
    }
    pf.source(sources, combat_only)
}

/// `f` without its `Not(SameObject(Source))` parts.
fn without_another(f: &Filter) -> Filter {
    let another =
        |p: &Filter| matches!(p, Filter::Not(i) if **i == Filter::SameObject(ObjRef::Source));
    match f {
        Filter::AllOf(ps) => Filter::AllOf(ps.iter().filter(|p| !another(p)).cloned().collect()),
        _ => f.clone(),
    }
}

/// Refuses a source filter that reads a fact a departed source does not keep.
pub(crate) fn left_source(f: &Filter) -> Result<(), Refusal> {
    let bad = match f {
        Filter::Tapped
        | Filter::Unblocked
        | Filter::HadToAttack
        | Filter::Blocked
        | Filter::BlockedBy(_)
        | Filter::BlockingObject(_)
        | Filter::Goaded
        | Filter::Alone
        | Filter::Designated(_)
        | Filter::AttackingPlayer(_)
        | Filter::AttackingPlayerOrWalker(_)
        | Filter::AttackedControllerThisCombat
        | Filter::DealtDamageToControllerBySource
        | Filter::ConvokedSource
        | Filter::WasDealtDamageThisTurn
        | Filter::AttackedThisTurn
        | Filter::ThisTurn(_)
        | Filter::CombatHistory(_)
        | Filter::DealtDamageThisTurn
        | Filter::ActivatedThisTurn
        | Filter::ArrivedThisTurn(_)
        | Filter::WasDealtDamageBy(_)
        | Filter::DealtDamageTo(_)
        | Filter::Crewed(..)
        | Filter::CrewedBy(..)
        | Filter::AttachedTo(_)
        | Filter::Modified
        | Filter::Equipped
        | Filter::Enchanted
        | Filter::HasAttached(_)
        | Filter::ExiledWith { .. } => true,
        Filter::AllOf(ps) | Filter::AnyOf(ps) => {
            return ps.iter().try_for_each(left_source);
        }
        Filter::Not(p) => return left_source(p),
        _ => false,
    };
    if bad { Err(LEFT.into()) } else { Ok(()) }
}

/// The single code of an object code and a player code, when both fit it.
fn one_row(rows: &[u16]) -> Option<u16> {
    let [object, player] = *rows else { return None };
    // Wrong compile (scenario mutant `ReplRecipientsSplit`): the two halves are
    // two entries, each with its own place in the applied set.
    if crate::toggle::on("repl-recipients-split") {
        return None;
    }
    let program = object & filter::PROGRAM != 0;
    let k = object & !filter::PROGRAM;
    if k >= 0x200 || object & filter::PLAYER_BIT != 0 {
        return None;
    }
    let player = match player {
        filter::PLAYER_CHOSEN => 3,
        p => p.checked_sub(filter::PLAYER_YOU).filter(|p| *p < 3)?,
    };
    Some(filter::UNION_BASE | (player << 10) | (u16::from(program) << 9) | k)
}

/// The affected codes of the recipients: one code for both kinds, else the
/// objects' row or the players' row; `code` names an object filter.
pub(crate) fn recipients(
    objects: Option<&Filter>,
    players: Option<&PlayerSet>,
    mut code: impl FnMut(&Filter) -> Result<u16, Refusal>,
) -> Result<Vec<u16>, Refusal> {
    let none = Filter::Not(Box::new(Filter::Any));
    let objects = objects.filter(|o| **o != none);
    if objects == Some(&Filter::Any) && players == Some(&PlayerSet::All) {
        return Ok(vec![filter::ANY]);
    }
    let mut rows = Vec::new();
    if let Some(o) = objects {
        // "Any permanent" must not pass a seat, which `ANY` does.
        rows.push(if *o == Filter::Any {
            code(&Filter::Permanent)?
        } else {
            code(o)?
        });
    }
    if let Some(p) = players {
        rows.push(match p {
            PlayerSet::All => filter::PLAYER_ANY,
            PlayerSet::One(PlayerRef::You) => filter::PLAYER_YOU,
            PlayerSet::Opponents(PlayerRef::You) => filter::PLAYER_OPPONENT,
            // CR 607.2d: the source's choice, which only a printed effect has.
            PlayerSet::One(PlayerRef::Chosen) => filter::PLAYER_CHOSEN,
            _ => return Err("engine:damage recipients players".into()),
        });
    }
    if rows.is_empty() {
        return Err("engine:damage recipients none".into());
    }
    if let Some(one) = one_row(&rows) {
        return Ok(vec![one]);
    }
    Ok(rows)
}
