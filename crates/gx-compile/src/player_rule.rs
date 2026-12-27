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
//! | [`Repl::CantCast`](gx_ir::ability::Repl::CantCast) | [`kind::CANT_CAST`], `n` the players it binds, the filter the spells | 101.2, 601.3 | built ([`ban`]); any other player set refuses `engine:cast ban players` |
//!
//! But for a cast ban the subject must be the source's controller ("you"): the reader walks the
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

/// Whether `s` is "untap all creatures you control during each other player's untap step"
/// (CR 502.3): that rule over exactly the creatures its controller controls, which is a rule
/// of the seat rather than of the layer walk.
pub fn untap_others(s: &StaticAbility) -> bool {
    use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
    let [Change::Rule(r)] = s.changes.as_slice() else {
        return false;
    };
    let IrScope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(fs),
    }) = &s.scope
    else {
        return false;
    };
    let mut parts = Vec::new();
    fs.iter().for_each(|f| conjuncts(f, &mut parts));
    **r == Rule::UntapEachOtherStep
        && parts.len() == 2
        && parts.contains(&&Filter::Type(CardType::Creature))
        && parts.contains(&&Filter::Controller(Relation::You))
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
        row(s, st, &mut face.player_rules)?;
    }
    Ok(())
}

/// Compiles the rule of [`of_the_seat`] into `face`: `n` is 0, or 1 plus the
/// place in `repl_conds` of the condition on the static's source that it holds under
/// (CR 611.3a, "as long as there are four or more counters on this").
fn untap_rule(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_prog::spell::{Cond, cond};
    let mut rule = one(&s.changes[0], st)?;
    match &s.cond {
        None => {}
        // The untap step reads no condition of "may stay tapped".
        Some(_) if rule.kind == kind::KEEP_TAPPED => {
            return Err("engine:player rule scope".to_owned());
        }
        Some(gx_ir::statics::StaticCond::SourceMatches(f)) => {
            // `holds_view` counts the source's counters (CR 122.1).
            let filter =
                crate::filter::compile_with(f, Site::Other, st, crate::filter::fills::STATE)?;
            let c = Cond {
                kind: cond::SOURCE,
                filter,
                ..Cond::NONE
            };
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

/// Compiles "`who` can't cast `spells`" (CR 101.2, 601.3), optionally gated on
/// a `Program::repl_cond` condition (`Repl::When`), into `face`.
pub fn ban(
    (who, spells): (PlayerSet, &gx_ir::filter::Filter),
    cond: Option<&gx_ir::flow::Cond>,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_prog::player_rule::ban;
    let who_code = match who {
        PlayerSet::One(PlayerRef::You) => ban::YOU,
        PlayerSet::Opponents(PlayerRef::You) => ban::OPPONENTS,
        PlayerSet::All => ban::EACH,
        _ => return Err("engine:cast ban players".to_owned()),
    };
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
    let IrScope::Players(_) = &s.scope else {
        return Ok(false);
    };
    if !seat_scope(&s.scope) || s.cond.is_some() {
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
