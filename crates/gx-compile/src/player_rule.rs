//! `gx-compile::player_rule`: rules whose subject is a player, as player rules
//! (CR 402.2, 305.2, 601.3e, 702.11c).
//!
//! A static whose subject is a seat is not a layer part: it is one
//! [`PlayerRule`] of the face's [`Row::player_rules`](crate::layout::Row::player_rules),
//! which a program serves through `Program::player_rules` and the readers
//! collect from the battlefield (`gx-core` `control::player_rules`).
//!
//! | Change | Rule | CR | State |
//! |---|---|---|---|
//! | `Rule::NoMaxHandSize` | [`kind::NO_MAX_HAND`] | 402.2 | built |
//! | `Rule::ExtraLands(n)` | [`kind::EXTRA_LANDS`], `n` more | 305.2 | built (zero refuses `engine:extra lands`) |
//! | `Change::FlashFor(f)` | [`kind::FLASH_FOR`], filter `f` | 601.3e, 702.8a | built; the filter's own `engine:filter ...` reason passes through |
//! | `Rule::Hexproof` | [`kind::HEXPROOF`] | 702.11c | built |
//! | `Rule::MayStayTapped`, of the permanent itself | [`kind::KEEP_TAPPED`] | 502.3 | built (a condition refuses `engine:player rule scope`) |
//! | `Change::RetainMana(c)` | [`kind::RETAIN_MANA`], `n` the colour's mana type | 500.5, 106.4 | built |
//! | `Change::BoastCostLess { generic, each }` | [`kind::REDUCE_BOAST`] or [`kind::REDUCE_BOAST_EACH`] (the filter counts), `n` the generic mana | 702.142a, 601.2f, 118.7a | built |
//! | `PlayFromTop`, `CastFromHandFree`, `PlayFromGraveyardPerType` | the play permissions of [`crate::routine::m1p::permit`] | 601.3, 118.9 | built |
//! | `Change::PlayRevealed { hand, alone }`, for you, your opponents or every player | [`kind::SHOWN`], `n` the players and the cards | 401.5, 402.3, 701.20 | built; any other player set refuses `engine:revealed players` |
//! | [`Repl::CantCast`](gx_ir::ability::Repl::CantCast) | [`kind::CANT_CAST`], `n` the players it binds, the filter the spells | 101.2, 601.3 | built ([`ban`]); any other player set refuses `engine:cast ban players` |
//!
//! But for a cast ban and revealed cards the subject must be the source's controller ("you"): the reader walks the
//! permanents a seat controls, so a rule for another seat or for every seat
//! has no home and refuses as `engine:player rule scope`. A player rule under
//! an object scope refuses there too (`engine:player rule scope`).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes};
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::rule::Rule;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::filter::needs;
use gx_prog::player_rule::MAX_PER_FACE;
use gx_prog::player_rule::{PlayerRule, kind};

/// Whether the static's subject is its controller ("you"), the one subject a
/// player rule serves: the reader walks the permanents a seat controls.
fn seat_scope(sc: &IrScope) -> bool {
    matches!(sc, IrScope::Players(PlayerSet::One(PlayerRef::You)))
}

/// The player rule a seat rule or a flash grant compiles to (CR 402.2, 305.2,
/// 601.3e, 702.11c).
fn one(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    Ok(match c {
        Change::Rule(x) => match &**x {
            Rule::NoMaxHandSize => PlayerRule {
                kind: if crate::toggle::on("no-max-hand-grants-nothing") {
                    kind::NONE
                } else {
                    kind::NO_MAX_HAND
                },
                ..PlayerRule::NONE
            },
            Rule::ExtraLands(n) if *n > 0 => PlayerRule {
                kind: kind::EXTRA_LANDS,
                n: *n,
                ..PlayerRule::NONE
            },
            // Zero more lands is no rule: the compile refuses rather than
            // serve a row the reader would count.
            Rule::ExtraLands(_) => return Err("engine:extra lands".to_owned()),
            Rule::Hexproof => PlayerRule {
                kind: kind::HEXPROOF,
                ..PlayerRule::NONE
            },
            Rule::UntapEachOtherStep => PlayerRule {
                kind: kind::UNTAP_OTHERS,
                ..PlayerRule::NONE
            },
            Rule::MayStayTapped => PlayerRule {
                kind: kind::KEEP_TAPPED,
                ..PlayerRule::NONE
            },
            _ => return Err("engine:player rule scope".to_owned()),
        },
        Change::FlashFor(f) => PlayerRule {
            kind: kind::FLASH_FOR,
            n: 0,
            filter: crate::filter::refuse_face_down_spell(crate::filter::compile(
                f,
                Site::Other,
                st,
            )?)?,
        },
        // CR 500.5, 106.4: the mana type is the colour's pip order (W U B R G).
        Change::RetainMana(c) => PlayerRule {
            kind: kind::RETAIN_MANA,
            n: *c as u8,
            ..PlayerRule::NONE
        },
        // CR 702.142a, 601.2f, 118.7a: boast abilities cost generic mana less.
        Change::BoastCostLess { generic, each } => {
            if *generic == 0 {
                return Err("engine:boast reduction amount".to_owned());
            }
            match each {
                None => PlayerRule {
                    kind: kind::REDUCE_BOAST,
                    n: *generic,
                    ..PlayerRule::NONE
                },
                Some(f) => PlayerRule {
                    kind: kind::REDUCE_BOAST_EACH,
                    n: *generic,
                    filter: crate::filter::compile(f, Site::Other, st)?,
                },
            }
        }
        Change::PlayRevealed { .. } => shown_rule(c, gx_prog::player_rule::ban::YOU),
        // CR 601.3: the three play permissions (M1P-4).
        c if crate::routine::m1p::permit::is_permit(c) => crate::routine::m1p::permit::rule(c, st)?,
        _ => return Err("engine:player rule scope".to_owned()),
    })
}

/// Whether `s` is a rule of the seat although its subject is an object: [`untap_others`], or
/// "you may choose not to untap this" ([`Rule::MayStayTapped`]), which the untap step asks the
/// permanent's controller (CR 502.3).
pub fn of_the_seat(s: &StaticAbility) -> bool {
    untap_others(s) || stays_tapped(s)
}

fn stays_tapped(s: &StaticAbility) -> bool {
    s.scope == IrScope::This
        && matches!(s.changes.as_slice(), [Change::Rule(r)] if **r == Rule::MayStayTapped)
}

/// Whether `s` is "untap these during each other player's untap step" (CR 502.3), said of the
/// permanent itself or of permanents its controller controls ([`untapped_by`]): a rule of the
/// seat rather than of the layer walk.
pub fn untap_others(s: &StaticAbility) -> bool {
    untapped_by(s).is_some()
}

/// Which permanents of its controller a static of [`untap_others`] untaps; the controller is the
/// seat whose rule it is, so the filter does not ask for it.
fn untapped_by(s: &StaticAbility) -> Option<gx_ir::filter::Filter> {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation, Zone};
    let [Change::Rule(r)] = s.changes.as_slice() else {
        return None;
    };
    if **r != Rule::UntapEachOtherStep {
        return None;
    }
    let f = match &s.scope {
        IrScope::This => return Some(Filter::SameObject(ObjRef::Source)),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => filter,
        _ => return None,
    };
    let mut parts = Vec::new();
    conjuncts(f, &mut parts);
    let yours = &Filter::Controller(Relation::You);
    let all = parts.len();
    parts.retain(|p| *p != yours);
    (parts.len() < all).then(|| Filter::AllOf(parts.into_iter().cloned().collect()))
}

/// The conjuncts of `f`, nested `AllOf`s flattened and the plain permanent test left out.
fn conjuncts<'a>(f: &'a gx_ir::filter::Filter, out: &mut Vec<&'a gx_ir::filter::Filter>) {
    match f {
        gx_ir::filter::Filter::AllOf(xs) => xs.iter().for_each(|x| conjuncts(x, out)),
        gx_ir::filter::Filter::Permanent => {}
        x => out.push(x),
    }
}

/// Compiles a static ability whose subject is a seat into `row`: a game-end
/// prohibition is a replacement row ([`crate::replace::game_end`], CR 101.2,
/// 104.3a, 104.2b), so is "can't gain life" or "can't draw cards"
/// ([`crate::replace::cant::seat_event`], CR 119.7, 121.3), and everything else a player rule.
pub fn seat_static(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    if !crate::replace::game_end(s, &mut face.repl)?
        && !crate::replace::cant::seat_event(s, &mut face.repl)?
    {
        if of_the_seat(s) {
            return untap_rule(s, st, face);
        }
        if s.cond.is_some() {
            return permit_while(s, st, face);
        }
        row(s, st, &mut face.player_rules)?;
    }
    Ok(())
}

/// Compiles play permissions that hold under a condition ("as long as this attacked this turn, you
/// may play the top card of your library"; CR 611.3a, 601.3) into `face`, each with the place of the
/// condition in `repl_conds` ([`gx_prog::player_rule::gate`]).
fn permit_while(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_ir::statics::StaticCond;
    let refused = || Err("engine:player rule scope".to_owned());
    let mut free = StaticAbility {
        cond: None,
        ..s.clone()
    };
    if !free
        .changes
        .iter()
        .all(crate::routine::m1p::permit::is_permit)
    {
        return refused();
    }
    // "Once during each of your turns" is a bit of the limited permission.
    if s.cond == Some(StaticCond::DuringYourTurn)
        && let [Change::PlayLimited { your_turn, .. }] = free.changes.as_mut_slice()
    {
        *your_turn = true;
        row(&free, st, &mut face.player_rules)?;
        return Ok(());
    }
    let Some(c) = s.cond.as_ref().map(|c| seat_cond(c, st)).transpose()? else {
        return refused();
    };
    let from = face.player_rules.len();
    row(&free, st, &mut face.player_rules)?;
    for r in face.player_rules.iter_mut().skip(from) {
        r.n = gx_prog::player_rule::gate::with(r.n, face.repl_conds.len())
            .ok_or("engine:conditional replacement rows")?;
    }
    face.repl_conds.push((c, crate::replace::filter::YOU));
    Ok(())
}

/// The condition of a player rule as a row `gx-core` reads outside a trigger (CR 611.3a): the state
/// of the static's source, or whose turn it is.
fn seat_cond(
    c: &gx_ir::statics::StaticCond,
    st: &Subtypes,
) -> Result<gx_prog::spell::Cond, Refusal> {
    use gx_ir::flow::Cond as IrCond;
    use gx_ir::statics::StaticCond;
    use gx_prog::spell::{Cond, cond};
    match c {
        // `holds_view` reads the source's state and counters (CR 122.1).
        StaticCond::SourceMatches(f) => Ok(Cond {
            kind: cond::SOURCE,
            filter: crate::filter::compile_with(f, Site::Other, st, crate::filter::fills::STATE)?,
            ..Cond::NONE
        }),
        StaticCond::DuringYourTurn => {
            crate::replace::turn::repl_cond(&IrCond::ActivePlayerIs(PlayerRef::You), st, false)
        }
        _ => Err("engine:player rule scope".to_owned()),
    }
}

/// Compiles the rule of [`of_the_seat`] into `face`: `n` is 0, or 1 plus the
/// place in `repl_conds` of the condition on the static's source that it holds under
/// (CR 611.3a, "as long as there are four or more counters on this").
fn untap_rule(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    let mut rule = unconditional(s, st)?;
    match &s.cond {
        None => {}
        // The untap step reads no condition of "may stay tapped".
        Some(_) if rule.kind == kind::KEEP_TAPPED => {
            return Err("engine:player rule scope".to_owned());
        }
        Some(c @ gx_ir::statics::StaticCond::SourceMatches(_)) => {
            let c = seat_cond(c, st)?;
            face.repl_conds.push((c, crate::replace::filter::YOU));
            rule.n = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&n| n <= 8)
                .ok_or("engine:conditional replacement rows")?;
        }
        Some(_) => return Err("engine:player rule scope".to_owned()),
    }
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    face.player_rules.push(rule);
    Ok(())
}

/// The rule of [`of_the_seat`], its condition aside.
fn unconditional(s: &StaticAbility, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let mut rule = one(&s.changes[0], st)?;
    if let Some(f) = untapped_by(s) {
        rule.filter =
            crate::filter::compile_with(&f, Site::Other, st, crate::filter::fills::STATE)?;
        // The untap step fills no operand of a filter and no attachment of its source.
        if rule.filter.needs & (needs::OPERANDS | needs::ATTACHED) != 0 {
            return Err("engine:player rule scope".to_owned());
        }
    }
    Ok(rule)
}

/// The code of the players `who` in a rule that binds players relative to its controller
/// ([`gx_prog::player_rule::ban`]).
fn bound(who: PlayerSet) -> Option<u8> {
    use gx_prog::player_rule::ban;
    match who {
        PlayerSet::One(PlayerRef::You) => Some(ban::YOU),
        PlayerSet::Opponents(PlayerRef::You) => Some(ban::OPPONENTS),
        PlayerSet::All => Some(ban::EACH),
        _ => None,
    }
}

/// The rules of a static that says only that players play with cards revealed (CR 401.5, 402.3), or
/// `None` for any other.
fn shown(s: &StaticAbility) -> Option<Result<Vec<PlayerRule>, Refusal>> {
    let IrScope::Players(who) = &s.scope else {
        return None;
    };
    let all = |c: &Change| matches!(c, Change::PlayRevealed { .. });
    if s.changes.is_empty() || !s.changes.iter().all(all) {
        return None;
    }
    let Some(who) = bound(*who) else {
        return Some(Err("engine:revealed players".to_owned()));
    };
    Some(Ok(s.changes.iter().map(|c| shown_rule(c, who)).collect()))
}

/// "`who` play with cards revealed" as a rule.
fn shown_rule(c: &Change, who: u8) -> PlayerRule {
    use gx_prog::player_rule::shown;
    let (hand, alone) = match c {
        Change::PlayRevealed { hand, alone } => (*hand, *alone),
        _ => (false, false),
    };
    let cards = if hand { shown::HAND } else { 0 };
    PlayerRule {
        kind: kind::SHOWN,
        n: who | cards | if alone { shown::ALONE } else { 0 },
        ..PlayerRule::NONE
    }
}

/// Compiles "`who` can't cast `spells`" (CR 101.2, 601.3), optionally gated on
/// a `Program::repl_cond` condition (`Repl::When`), into `face`.
pub fn ban(
    (who, spells): (PlayerSet, &gx_ir::filter::Filter),
    cond: Option<&gx_ir::flow::Cond>,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_prog::player_rule::ban;
    let who_code = bound(who).ok_or("engine:cast ban players")?;
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    let filter = crate::filter::refuse_face_down_spell(crate::filter::compile(
        spells,
        Site::SpellCost,
        st,
    )?)?;
    let n = match cond {
        None => who_code,
        Some(ir_cond) => {
            let c = crate::replace::turn::repl_cond(ir_cond, st, true)?;
            let k = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&k| k < 8)
                .ok_or("engine:conditional replacement rows")?;
            face.repl_conds.push((c, crate::replace::filter::ANY));
            ban::encode_cond(who_code, k)
        }
    };
    face.player_rules.push(PlayerRule {
        kind: kind::CANT_CAST,
        n,
        filter,
    });
    Ok(())
}

/// Compiles "`who` skips their `step` step" (CR 614.10), optionally gated on a
/// pure game-state condition (`Repl::When`), into `face.player_rules` (and
/// `face.repl_conds` when conditional).
pub fn skip_step(
    (who, step): (PlayerSet, gx_ir::ability::Step),
    cond: Option<&gx_ir::flow::Cond>,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use crate::replace::filter as rf;
    use gx_ir::ability::Step;
    use gx_prog::player_rule::{ban, skip};

    if !matches!(step, Step::Untap | Step::Upkeep | Step::Draw) {
        return Err("engine:skip step section".to_owned());
    }
    let step_id = crate::layout::parts::step_id(step);
    let (who_code, affected) = match who {
        PlayerSet::One(PlayerRef::You) => (ban::YOU, rf::YOU),
        PlayerSet::Opponents(PlayerRef::You) => (ban::OPPONENTS, rf::OPPONENT),
        PlayerSet::All => (ban::EACH, rf::ANY),
        _ => return Err("engine:skip step players".to_owned()),
    };
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    let n = match cond {
        None => skip::encode(who_code, step_id),
        Some(ir_cond) => {
            let c = crate::replace::turn::repl_cond(ir_cond, st, false)?;
            let k = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&k| k < 8)
                .ok_or("engine:conditional replacement rows")?;
            face.repl_conds.push((c, affected));
            skip::encode_cond(k, step_id)
        }
    };
    face.player_rules.push(PlayerRule {
        kind: kind::SKIP_STEP,
        n,
        ..PlayerRule::NONE
    });
    Ok(())
}

/// Compiles a static ability whose subject is a player into `out`: `Ok(true)`
/// when it is one (every change a player rule), `Ok(false)` when its subject
/// is an object and it belongs to the layer walk.
pub fn row(s: &StaticAbility, st: &Subtypes, out: &mut Vec<PlayerRule>) -> Result<bool, Refusal> {
    let untaps = untap_others(s);
    if !untaps && !matches!(s.scope, IrScope::Players(_)) {
        return Ok(false);
    }
    if s.cond.is_some() {
        return Err("engine:player rule scope".to_owned());
    }
    if untaps {
        out.push(unconditional(s, st)?);
        return Ok(true);
    }
    if let Some(rules) = shown(s) {
        out.extend(rules?);
        return if out.len() > MAX_PER_FACE {
            Err("engine:player rules".to_owned())
        } else {
            Ok(true)
        };
    }
    if !seat_scope(&s.scope) {
        return Err("engine:player rule scope".to_owned());
    }
    if s.changes.is_empty() {
        return Err("engine:player rule scope".to_owned());
    }
    for c in &s.changes {
        out.push(one(c, st)?);
    }
    if out.len() > MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    Ok(true)
}
