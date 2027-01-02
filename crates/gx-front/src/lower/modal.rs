//! `gx-front::lower::modal`: the modal lowering family: a modal spell or
//! "choose one" triggered ability, its mode(s) chosen as it is cast or put on
//! the stack (CR 700.2, 700.2a, 700.2d, 702.120a, 601.2b, 603.3c), and each
//! mode's own targets (CR 700.2c, 601.2c, 603.3d).
//!
//! A spell or triggered ability whose `modes` asks exactly one (minimum and
//! maximum both constant 1, no surcharge), its chooser the controller,
//! availability any, repetition once each, acceptance required, lowers to a
//! body of one [`Effect::Modal`]. A spell or triggered ability with constant
//! `min <= max <= modes` where `max > 1` or `min != 1`, repetition once each, lowers to one
//! [`Effect::ModalPick`], carrying an optional single-mana-part per-extra-mode
//! surcharge (CR 702.120a escalate, when `min == 1`). The modes' targets are
//! concatenated in mode order into the body's one target list, and each mode's
//! `Target(i)` is renumbered by the number of targets before it, so the
//! compiled routine reads a mode's targets from the same registers whichever
//! modes are chosen. A mode's targets are its announcement, not its body, so
//! they lower outside the trigger's body: `EventAmount` in a mode target filter
//! refuses by its kind (`Expr::EventAmount`) while a mode body still reads it
//! (CR 603.2, 700.2c).
//!
//! Refused by name: invalid or non-constant counts (`shape:modes count`:
//! `min > max`, `max > modes`, a count that is neither a constant nor one of two by a
//! condition ([`PickWhen`])), an unsupported surcharge (`shape:modes surcharge`:
//! non-mana or multi-part surcharge, `{X}`/flex pips, or surcharge with
//! `min != 1`), another shape (`shape:modes rules`, `shape:modes budget`: not a constant, or a mode that fits no copy,
//! `shape:modes outer`, `shape:mode requires`), more than [`MAX_MODES`] modes
//! (`engine:modes`) and more than [`MAX_TARGETS`] targets in all
//! (`engine:mode targets`). A mode's "up to N target" (`1 <= N <= 8`) and fixed
//! multi-target (`2 <= N <= 8`) words spread as in [`total_word`] (CR 601.2c); so does
//! a modal spell's "X target" or "up to X target" word, which takes the places the
//! other modes' targets leave of five and keeps its count entry in the body (CR 107.3a),
//! unless it is the spell's one such word and its mode reads it as a run word: then it is
//! one place whose picks follow the body's places (#6639; `modeword::run_mode`). A word of objects that
//! spreads with no total over its picks would be cut short there and is refused (`total_word::CUT`, #4344).
//! A pick with a budget (CR 107.18, 700.2i; `min` may be 0) or with repetition
//! `MayRepeat` (CR 700.2d; `max > 1`) lowers to one [`Effect::ModalWeighted`]: each
//! mode is written as copies next to each other (as many as its weight fits in the
//! budget, else `max`), every copy with its own targets and marked as the same as
//! the one before; more than [`MAX_MODES`] copies refuse by name. A weight other
//! than 1 needs a budget.
//! A spell whose one mode is chosen by "an opponent" (the grammar's `OneOf` of the controller's opponents) lowers to the same body with
//! `Body::modes_by_other` set (CR 700.2e); a triggered or activated ability with another chooser, or a pick of several modes, refuses as before.
//! A triggered ability's modes may be drawn ("choose one at random") or declined together ("you may
//! choose two") ([`PickBy`]), and "each mode must target a different player" makes the modes' targets
//! one word ([`apart`]). "Choose one that hasn't been chosen [this turn]" of a triggered or activated
//! ability leads the body with [`Effect::ModesUnchosen`] (CR 700.2a, 700.2b, 603.3c).
//! An activated ability whose cost is paid first and whose modes are chosen as it is activated lowers like a triggered one (CR 602.2b, 700.2).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, body, mana_cost};
use super::each_object::OF_MODES;
use super::filter::number;
use super::lanes;
use super::{Refusal, args, constant, empty, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{
    Body, Effect, Target, TargetCount, TargetForm, TargetKind, TargetRead, TargetTotal,
};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::flow::Cond;
use gx_ir::modal::{MAX_MODES, MAX_TARGETS, Modal, ModalPick, ModalWeighted, PickBy, PickWhen};
use gx_ir::value::Value as Num;

/// The ability a `Spell` ability's arguments `x` whose announcement has
/// modes lower to, or `None` for today's `ModeSelection` refusal
/// (`super::ability::ability`): a spell with modes lowers here, and `None`
/// is for arguments that have none.
pub fn spell(x: &Value) -> Option<Result<Ability, Refusal>> {
    let modes = x.get("announcement")?.get("modes")?;
    if modes.is_null() {
        return None;
    }
    Some(lower(x, modes, true).map(Ability::Spell))
}

/// The body a `Triggered` or `Activated` ability's arguments `x` whose announcement has
/// "choose one" modes lower to (CR 603.3c), or `None` when the announcement
/// has no modes (`super::ability::triggered`).
pub fn trigger(x: &Value) -> Option<Result<Body, Refusal>> {
    let modes = x.get("announcement")?.get("modes")?;
    if modes.is_null() {
        return None;
    }
    Some(lower(x, modes, false))
}

/// The fewest and most modes `count` names (CR 700.2), with the counts a condition decides
/// ("choose one; if ..., choose both instead"): then the two are the least and most of both.
/// "Up to X" of `all` modes is up to all of them, and X.
fn counts(count: Option<&Value>, all: usize) -> Result<Counts, Refusal> {
    let at = |k: &str| {
        by_condition(number(
            count.and_then(|c| c.get(k)).unwrap_or(&Value::Null),
        )?)
        .ok_or_else(|| shape("modes count"))
    };
    let min = at("minimum")?;
    let most = number(count.and_then(|c| c.get("maximum")).unwrap_or(&Value::Null))?;
    let max = match by_condition(most.clone()) {
        Some(max) => max,
        None if min == (None, 0, 0) => {
            let all = u8::try_from(all).map_err(|_| shape("modes count"))?;
            return Ok((0, all, None, Some(most)));
        }
        None => return Err(shape("modes count")),
    };
    let cond = match (min.0, max.0) {
        (Some(a), Some(b)) if a != b => return Err(shape("modes count")),
        (a, b) => a.or(b),
    };
    let (then, otherwise) = ((min.1, max.1), (min.2, max.2));
    Ok((
        then.0.min(otherwise.0),
        then.1.max(otherwise.1),
        cond.map(|cond| PickWhen {
            cond,
            then,
            otherwise,
            by: Default::default(),
        }),
        None,
    ))
}

/// What [`counts`] reads: the fewest and most modes, the counts a condition decides, and X.
type Counts = (u8, u8, Option<PickWhen>, Option<Num>);

/// `n` as a number while a condition holds and another while it does not; the same twice
/// for a constant.
fn by_condition(n: Num) -> Option<(Option<Cond>, u8, u8)> {
    let few = |n: i32| u8::try_from(n).ok();
    match n {
        Num::Fixed(n) => Some((None, few(n)?, few(n)?)),
        Num::Expr(e) => match *e {
            Expr::Add(Num::Fixed(least), Num::When(c, more)) => match *more {
                Num::Fixed(more) => Some((Some(*c), few(least + more)?, few(least)?)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// The budget `v` names (CR 107.18, 700.2i), 0 for none; a budget that is not a
/// constant of 1 to 255 refuses by shape.
fn budget(v: Option<&Value>) -> Result<u8, Refusal> {
    if null(v) {
        return Ok(0);
    }
    v.and_then(constant)
        .and_then(|n| u8::try_from(n).ok())
        .filter(|&n| n > 0)
        .ok_or_else(|| shape("modes budget"))
}

/// Whether member `k` of `v` is the string `want`.
fn is(v: &Value, k: &str, want: &str) -> bool {
    v.get(k).and_then(Value::str) == Some(want)
}

/// A per-extra-mode surcharge of one plain mana part (CR 702.120a escalate);
/// any other cost part, `{X}`, or hybrid/Phyrexian pip refuses by shape.
fn surcharge(v: Option<&Value>) -> Result<Option<ManaCost>, Refusal> {
    let Some(v) = v.filter(|v| !v.is_null()) else {
        return Ok(None);
    };
    let Some([part]) = v.get("parts").and_then(Value::arr) else {
        return Err(shape("modes surcharge"));
    };
    let Some(syms) = part.get("Mana") else {
        return Err(shape("modes surcharge"));
    };
    let m = mana_cost(syms)?;
    if m.x > 0 || !m.flex.is_empty() {
        return Err(shape("modes surcharge"));
    }
    Ok(Some(m))
}

/// Whether the ability has instructions or targets beside its modes, which
/// are the modes' alone; a `shared` instruction said before them must be there.
fn has_outer(x: &Value, shared: bool) -> bool {
    let some = |a: &str, b: &str| {
        x.get(a)
            .and_then(|a| a.get(b))
            .is_some_and(|i| !empty(Some(i)))
    };
    some("body", "instructions") != shared || some("announcement", "targets")
}

/// What a modal announcement says beside its counts and its modes.
struct Ruled {
    by: PickBy,
    /// An opponent chooses the mode (CR 700.2e).
    other: bool,
    /// What the modes named before are kept against ("choose one that hasn't been chosen").
    memory: Option<Effect>,
    /// Each mode must target a different player.
    distinct: bool,
    /// The modes are targets alone: the one instruction said before them acts on those chosen.
    shared: bool,
}

/// Reads who decides the modes and by what rules (CR 700.2), `count` of them; `allow_pick` for a
/// spell.
fn ruled(modes: &Value, allow_pick: bool, (min, max): (u8, u8)) -> Result<Ruled, Refusal> {
    let mechanism = modes.get("mechanism");
    let shared = mechanism.and_then(|m| m.get("AnnouncedShared").filter(|_| allow_pick));
    let announced = shared.or_else(|| mechanism.and_then(|m| m.get("Announced")));
    let other = announced.is_some_and(|a| allow_pick && opponent_chooser(a.get("chooser")));
    let rules = modes.get("rules");
    let rule = |k: &str, want: &str| rules.is_some_and(|r| is(r, k, want));
    let by = announced
        .filter(|a| other || is(a, "chooser", "Controller"))
        .and_then(|a| decided_by(a, rules, (min, max)))
        .filter(|by| !allow_pick || *by == PickBy::Choice);
    let memory = match rules.and_then(|r| r.get("availability")) {
        Some(a) if a.str() == Some("Any") => None,
        Some(a) if !allow_pick && (min, max, by) == (1, 1, Some(PickBy::Choice)) => {
            Some(unchosen(a)?)
        }
        _ => return Err(shape("modes rules")),
    };
    let distinct = !allow_pick && rule("targets", "Distinct");
    let Some(by) = by.filter(|_| {
        (rule("repetition", "OnceEach")
            || (allow_pick && max > 1 && rule("repetition", "MayRepeat")))
            && (distinct || rule("targets", "MayShare"))
    }) else {
        return Err(shape("modes rules"));
    };
    Ok(Ruled {
        by,
        other,
        memory,
        distinct,
        shared: shared.is_some(),
    })
}

/// The one instruction that spell `x` says before its modes, whose `targets` it acts on and which say
/// nothing of their own (CR 700.2, 700.2c). It is done once, for the targets of all the modes chosen together
/// (CR 608.2c); the place of a mode not chosen holds nothing. A second instruction would name what the first
/// did by its place, which the pick before it moves: `shape:modes outer`.
fn said_before(x: &Value, options: &[Value], targets: &[Target]) -> Result<Vec<Effect>, Refusal> {
    let bare = |o: &Value| empty(o.get("body").and_then(|b| b.get("instructions")));
    let object = |t: &Target| matches!(t.kind, TargetKind::Object(_));
    let names = |v: &Value| super::kind(v) == Some("ChosenModeTargets");
    if !(x.get("body")).is_some_and(|b| super::any_node(b, &names)) {
        return Err(shape("modes outer"));
    }
    if !options.iter().all(bare) || !targets.iter().all(object) || targets.len() < 2 {
        return Err(shape("modes outer"));
    }
    // Scoped wrong lowering (CR 700.2c): the first target stands for those of the other modes.
    let other = u8::from(!crate::toggle::on("shared-text-first-target-only"));
    let arms = (0u8..)
        .zip(targets)
        .map(|(i, _)| ObjSet::One(ObjRef::Target(i * other)));
    let outside = OF_MODES.replace(Some(ObjSet::Union(arms.collect())));
    let read = body(x.get("body"), Vec::new());
    OF_MODES.set(outside);
    match read?.effects {
        // Scoped wrong lowering (CR 700.2): what is said before the modes is left out.
        _ if crate::toggle::on("shared-text-dropped") => Ok(Vec::new()),
        one if one.len() == 1 => Ok(one),
        _ => Err(shape("modes outer")),
    }
}

/// One modal spell (`allow_pick: true`) or modal triggered or activated ability
/// (`allow_pick: false`: no budget, no surcharge, no mode twice): its `modes` checked and each mode lowered.
fn lower(x: &Value, modes: &Value, allow_pick: bool) -> Result<Body, Refusal> {
    let options = modes.get("options").and_then(Value::arr).unwrap_or(&[]);
    let (min, max, when, most) = counts(modes.get("count"), options.len())?;
    // A spell's X is announced after its modes (CR 601.2b).
    if most.is_some() && allow_pick {
        return Err(shape("modes count"));
    }
    let budget = budget(modes.get("budget"))?;
    if min > max || max < 1 {
        return Err(shape("modes count"));
    }
    let Ruled {
        by,
        other,
        memory,
        distinct,
        shared,
    } = ruled(modes, allow_pick, (min, max))?;
    let rules = modes.get("rules");
    let repeat = rules.is_some_and(|r| is(r, "repetition", "MayRepeat"));
    if budget > 0 && !allow_pick {
        return Err(shape("modes rules"));
    }
    let surcharge = surcharge(rules.and_then(|r| r.get("surcharge")))?;
    if when.is_some() && (budget > 0 || repeat || surcharge.is_some()) {
        return Err(shape("modes count"));
    }
    if surcharge.is_some() && (!allow_pick || min != 1 || max == 1 || budget > 0 || repeat) {
        return Err(shape("modes surcharge"));
    }
    if has_outer(x, shared) {
        return Err(shape("modes outer"));
    }
    if options.len() > MAX_MODES {
        return Err("engine:modes".into());
    }
    let shape_of = Copies {
        budget,
        repeat,
        max,
        room: None,
        any_only: !allow_pick,
        run: false,
        shared,
    };
    let mut f = shape_of.fill_flat(options)?;
    if f.list.len() < 2 || usize::from(max) > f.list.len() || (most.is_some() && f.read.is_some()) {
        return Err(shape("modes count"));
    }
    if other && (budget > 0 || repeat || min != 1 || max != 1) {
        return Err(shape("modes rules"));
    }
    if distinct {
        apart(&mut f.targets, &f.list)?;
    }
    // The modes do nothing, so the pick may lead: `gx-compile::layout::parts` looks for a spell's modes there.
    let said = (shared.then(|| said_before(x, options, &f.targets))).transpose()?;
    let effect = modal_effect(
        Modal { modes: f.list },
        (min, max, by),
        (budget, repeat),
        (surcharge, when),
        (f.weights, f.same),
    );
    let effects = memory.into_iter().chain([effect]);
    Ok(Body {
        targets: f.targets,
        effects: effects.chain(said.unwrap_or_default()).collect(),
        counts: f.counts,
        totals: f.totals,
        divided: f.divided,
        modes_by_other: other && !crate::toggle::on("modes-by-other-forgotten"),
        read: most
            .map(|max| TargetRead {
                start: 0,
                places: 0,
                max,
            })
            .or(f.read),
        ..Default::default()
    })
}

/// The one ability of two that differ by `cond` as the ability is put on the stack or cast:
/// `then` while it holds, `otherwise` while it does not. Two triggers with the same modes, one of
/// which chance decides (CR 603.3c, 700.2b); or two spells with the same targets, each of one
/// effect, one of which happens (CR 601.2i). `None` for any other two.
pub(super) fn either(cond: Cond, then: Ability, otherwise: Ability) -> Option<Ability> {
    let pick = |modal, (min, max), by, when| {
        Effect::ModalPick(Box::new(ModalPick {
            modal,
            min,
            max,
            by,
            surcharge: Default::default(),
            when: Some(Box::new(when)),
        }))
    };
    let when = |cond, by| PickWhen {
        cond,
        then: (1, 1),
        otherwise: (1, 1),
        by,
    };
    match (then, otherwise) {
        (
            Ability::Triggered { event, mut body },
            Ability::Triggered {
                event: other,
                body: mut second,
            },
        ) => {
            let (m, x) = one_of(core::mem::take(&mut body.effects))?;
            let (n, y) = one_of(core::mem::take(&mut second.effects))?;
            if event != other || body != second || m != n {
                return None;
            }
            // Scoped wrong lowering (CR 700.2b): the condition does not say who decides.
            let by = if crate::toggle::on("mode-decider-ignores-condition") {
                (y, y)
            } else {
                (x, y)
            };
            body.effects = vec![pick(m, (1, 1), PickBy::Choice, when(cond, by))];
            Some(Ability::Triggered { event, body })
        }
        (Ability::Spell(mut a), Ability::Spell(mut b)) => {
            let ways = (
                core::mem::take(&mut a.effects),
                core::mem::take(&mut b.effects),
            );
            // One effect each: neither names what another did.
            if a != b || ways.0.len() != 1 || ways.1.len() != 1 {
                return None;
            }
            // Scoped wrong lowering (CR 601.2i): asked as the spell resolves.
            if crate::toggle::on("as-cast-asked-as-it-resolves") {
                a.effects = vec![Effect::If {
                    cond,
                    then: ways.0,
                    otherwise: ways.1,
                }];
                return Some(Ability::Spell(a));
            }
            let modes = vec![(0, ways.0), (0, ways.1)];
            let by = (PickBy::AsCast, PickBy::AsCast);
            a.effects = vec![pick(
                Modal { modes },
                (1, 1),
                PickBy::AsCast,
                when(cond, by),
            )];
            Some(Ability::Spell(a))
        }
        _ => None,
    }
}

/// The text of two `Spell`s with modes that say the same but for how many are chosen, as many as `paid` says
/// while `cond` holds as they are chosen ("choose one. If this spell was kicked, choose both instead"; CR 601.2b,
/// 700.2). `None` when neither has modes.
pub(super) fn counted(paid: &Value, unpaid: &Value, cond: Cond) -> Option<Result<Body, Refusal>> {
    if kind(paid) != Some("Spell") || kind(unpaid) != Some("Spell") {
        return None;
    }
    let (then, otherwise) = (spell(args(paid)), spell(args(unpaid)));
    if then.is_none() && otherwise.is_none() {
        return None;
    }
    let one = |a: Option<Result<Ability, Refusal>>| match a {
        Some(Ok(Ability::Spell(mut b))) => {
            let picked =
                count_of(core::mem::take(&mut b.effects)).ok_or_else(|| shape("modes count"))?;
            Ok((b, picked))
        }
        Some(Err(e)) => Err(e),
        _ => Err(shape("modes count")),
    };
    Some(one(then).and_then(|(mut body, (modal, then))| {
        let (other, (same, otherwise)) = one(otherwise)?;
        if body != other || modal != same {
            return Err(shape("modes count"));
        }
        body.effects = vec![Effect::ModalPick(Box::new(ModalPick {
            modal,
            min: then.0.min(otherwise.0),
            max: then.1.max(otherwise.1),
            by: PickBy::Choice,
            surcharge: Default::default(),
            when: Some(Box::new(PickWhen {
                cond,
                then,
                otherwise,
                by: Default::default(),
            })),
        }))];
        Ok(body)
    }))
}

/// The modes of effects that are a choice of some of them and no more, and the fewest and most chosen.
fn count_of(mut effects: Vec<Effect>) -> Option<(Modal, (u8, u8))> {
    match (effects.pop()?, effects.is_empty()) {
        (Effect::Modal(m), true) => Some((*m, (1, 1))),
        (Effect::ModalPick(p), true)
            if p.by == PickBy::Choice && p.when.is_none() && p.surcharge == Default::default() =>
        {
            Some((p.modal, (p.min, p.max)))
        }
        _ => None,
    }
}

/// The modes of effects that are "choose one" of them and no more, and who decides.
fn one_of(mut effects: Vec<Effect>) -> Option<(Modal, PickBy)> {
    match (effects.pop()?, effects.is_empty()) {
        (Effect::Modal(m), true) => Some((*m, PickBy::Choice)),
        (Effect::ModalPick(p), true) if (p.min, p.max) == (1, 1) && p.when.is_none() => {
            Some((p.modal, p.by))
        }
        _ => None,
    }
}

/// How the modes that `announced` asks for are decided under `rules` (CR 700.2a, 700.2b): named
/// by a player, who may decline them all, or one of them drawn.
fn decided_by(announced: &Value, rules: Option<&Value>, count: (u8, u8)) -> Option<PickBy> {
    let required = match rules?.get("acceptance")?.str()? {
        "Required" => true,
        "MayDecline" => false,
        _ => return None,
    };
    match announced.get("method")?.str()? {
        "PlayerChoice" if required => Some(PickBy::Choice),
        "PlayerChoice" => Some(PickBy::MayDecline),
        "Random" if required && count == (1, 1) => Some(PickBy::Random),
        _ => None,
    }
}

/// "That hasn't been chosen [this turn]" (CR 700.2a, 700.2b): the memory that leads the modes.
fn unchosen(availability: &Value) -> Result<Effect, Refusal> {
    let this_turn = match availability.get("Unchosen").and_then(Value::str) {
        Some("ThisTurn") => true,
        Some("ThisGame") => false,
        _ => return Err(shape("modes rules")),
    };
    Ok(Effect::ModesUnchosen { this_turn })
}

/// "Each mode must target a different player" (CR 700.2c, 115.3): the modes' targets, one each
/// and all of one kind, are the places of one word, each another than the ones before. Modes
/// with another number of targets, or with targets that differ, refuse `shape:modes rules`.
fn apart(targets: &mut [gx_ir::effect::Target], list: &[(u8, Vec<Effect>)]) -> Result<(), Refusal> {
    use gx_ir::filter::{Filter, ObjRef};
    let one_each = targets.len() == list.len()
        && (0u8..).zip(list).all(|(i, (first, _))| *first == i)
        && targets.windows(2).all(|w| w[0] == w[1])
        && targets
            .iter()
            .all(|t| t.kind == gx_ir::effect::TargetKind::Player);
    if !one_each {
        return Err(shape("modes rules"));
    }
    // Scoped wrong lowering (CR 700.2c): two modes may target one player.
    if crate::toggle::on("modes-may-share-a-player") {
        return Ok(());
    }
    for (i, t) in (0u8..).zip(targets) {
        let own = core::mem::replace(&mut t.filter, Filter::Any);
        let others = (0..i).map(|k| Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(k)))));
        t.filter = match i {
            0 => own,
            _ => Filter::AllOf(core::iter::once(own).chain(others).collect()),
        };
    }
    Ok(())
}

fn modal_effect(
    modal: Modal,
    (min, max, by): (u8, u8, PickBy),
    (budget, repeat): (u8, bool),
    (surcharge, when): (Option<ManaCost>, Option<PickWhen>),
    (weights, same): (Vec<u8>, Vec<bool>),
) -> Effect {
    if budget > 0 || repeat {
        Effect::ModalWeighted(Box::new(ModalWeighted {
            pick: ModalPick {
                modal,
                min,
                max,
                by,
                surcharge: Default::default(),
                when: None,
            },
            budget,
            weights: if budget > 0 { weights } else { Vec::new() },
            same,
            costs: Vec::new(),
        }))
    } else if min == 1 && max == 1 && by == PickBy::Choice {
        Effect::Modal(Box::new(modal))
    } else {
        Effect::ModalPick(Box::new(ModalPick {
            modal,
            min,
            max,
            by,
            surcharge: surcharge.unwrap_or_default(),
            when: when.map(Box::new),
        }))
    }
}

/// Whether `chooser` is "an opponent": one of the opponents of the ability's
/// controller, who picks which when there are several (CR 700.2e).
fn opponent_chooser(chooser: Option<&Value>) -> bool {
    let Some(of) = chooser.and_then(|c| c.get("OneOf")) else {
        return false;
    };
    is(of, "kind", "OpponentsOf")
        && of
            .get("args")
            .is_some_and(|a| is(a, "kind", "AbilityController"))
}

/// The target list, the modes' effects, count entries, total caps, read count, and division a modal body fills.
type Lists<'a> = (
    &'a mut Vec<gx_ir::effect::Target>,
    &'a mut Vec<(u8, Vec<Effect>)>,
    &'a mut Vec<TargetCount>,
    &'a mut Vec<TargetTotal>,
    &'a mut Option<TargetRead>,
    &'a mut Option<TargetForm>,
);

/// The targets of a modal spell that has a variable word: its routine keeps two
/// scalar registers for the mode word beside the target registers (of eight).
const WORD_ROOM: usize = 5;

/// How a mode's copies are counted (CR 700.2d, 107.18, 700.2i): the budget (0:
/// none), whether a mode may repeat, and the most modes chosen.
struct Copies {
    budget: u8,
    repeat: bool,
    max: u8,
    /// The targets the modes' fixed words take in all, when a mode may carry a
    /// variable word (see [`lower`]).
    room: Option<usize>,
    any_only: bool,
    /// Whether the spell's one variable word is tried as a run word ([`Copies::fill`]).
    run: bool,
    /// Whether the modes are targets alone ([`Ruled::shared`]).
    shared: bool,
}

/// How a mode's variable word lowers ([`one_mode_in`]).
struct Word<'a> {
    /// The most targets the mode may have when the word spreads.
    room: usize,
    any_only: bool,
    /// Where the word's count entry goes (CR 601.2c, 107.3a).
    counts: &'a mut Vec<TargetCount>,
    /// Where any total-property cap goes (CR 601.2c).
    totals: &'a mut Vec<TargetTotal>,
    /// Where a read-count run word's count goes (CR 601.2c, 603.3d).
    read: &'a mut Option<TargetRead>,
    /// Lower the word as one place and a run word, or not at all (`modeword::run_mode`).
    run: bool,
}

/// What a modal body's options lower to, in mode order.
#[derive(Default)]
struct Filled {
    targets: Vec<gx_ir::effect::Target>,
    list: Vec<(u8, Vec<Effect>)>,
    counts: Vec<TargetCount>,
    totals: Vec<TargetTotal>,
    read: Option<TargetRead>,
    divided: Option<TargetForm>,
    weights: Vec<u8>,
    same: Vec<bool>,
}

impl Copies {
    /// [`Copies::fill`], an option of implied modes written as one of one target first
    /// (CR 115.1; `lanes::m1p_implied`).
    fn fill_flat(self, options: &[Value]) -> Result<Filled, Refusal> {
        use lanes::m1p_implied::{credit, flat};
        let copies: Vec<Option<Value>> = options
            .iter()
            .map(|o| flat(o).transpose())
            .collect::<Result<_, _>>()?;
        let whole: Vec<&Value> = options
            .iter()
            .zip(&copies)
            .map(|(o, c)| c.as_ref().unwrap_or(o))
            .collect();
        let since = crate::fields::mark();
        let filled = self.fill(&whole)?;
        for (o, c) in options.iter().zip(&copies) {
            if let Some(c) = c {
                credit(since, o, c);
            }
        }
        Ok(filled)
    }

    /// Lowers every option. A spell's mode may carry a word whose number X
    /// sets (CR 601.2c, 107.3a), taking what the other modes leave of the
    /// targets in all.
    fn fill(mut self, options: &[&Value]) -> Result<Filled, Refusal> {
        let fixed: Vec<usize> = options
            .iter()
            .map(|o| {
                o.get("announcement")
                    .map_or(0, |a| super::modeword::mode_places(a, self.any_only))
            })
            .collect();
        self.room = (!self.repeat && self.budget == 0).then(|| fixed.iter().sum());
        // CR 601.2c, 107.3a, 700.2c (#6639): a spell's one word X bounds is one place and
        // a run word where its mode's effects are read from one (`modeword::run_mode`), so X
        // is not held to the places the other modes leave. Two such words keep the spread:
        // a body has one run.
        let words = options.iter().filter(|o| {
            o.get("announcement")
                .is_some_and(|a| super::modeword::mode_has_word(a, self.any_only))
        });
        // Scoped wrong lowering (CR 601.2c, 107.3a): the word keeps the places the other
        // modes leave, so X past them is never offered.
        self.run = self.room.is_some()
            && words.count() == 1
            && !crate::toggle::on("modal-x-word-keeps-places");
        let mut f = Filled::default();
        for (&o, own) in options.iter().zip(fixed) {
            self.add(
                (o, own),
                (
                    &mut f.targets,
                    &mut f.list,
                    &mut f.counts,
                    &mut f.totals,
                    &mut f.read,
                    &mut f.divided,
                ),
                (&mut f.weights, &mut f.same),
            )?;
        }
        Ok(f)
    }

    /// Lowers option `o` as its copies, each with its own targets, onto
    /// `(targets, list)`, with each copy's weight and same-as-before mark.
    fn add(
        &self,
        (o, own): (&Value, usize),
        (targets, list, counts, totals, read, divided): Lists<'_>,
        (weights, same): (&mut Vec<u8>, &mut Vec<bool>),
    ) -> Result<(), Refusal> {
        let weight = o
            .get("weight")
            .and_then(Value::int)
            .and_then(|w| u8::try_from(w).ok());
        let w = weight.filter(|&w| w == 1 || (self.budget > 0 && w > 1));
        if !null(o.get("requires")) || w.is_none() {
            return Err(shape("mode requires"));
        }
        let w = w.unwrap_or(1);
        let copies = match (self.repeat, self.budget) {
            (false, _) => 1,
            (true, 0) => self.max,
            (true, b) => (b / w).min(self.max),
        };
        if copies == 0 || (self.budget > 0 && w > self.budget) {
            return Err(shape("modes budget"));
        }
        for c in 0..copies {
            // The mode's word takes the places the other modes' targets leave
            // of the six a modal routine can read beside its two mode registers.
            let room = self
                .room
                .filter(|_| {
                    o.get("announcement")
                        .is_some_and(|a| super::modeword::mode_has_word(a, self.any_only))
                })
                .and_then(|all| (WORD_ROOM + own).checked_sub(all));
            let parts = (o.get("announcement"), o.get("body"));
            let any_only = self.any_only;
            // A mode that is not the run word's shape, or refuses as one, spreads.
            let run = room.filter(|_| self.run).and_then(|room| {
                let word = Word {
                    room,
                    any_only,
                    counts: &mut *counts,
                    totals: &mut *totals,
                    read: &mut *read,
                    run: true,
                };
                one_mode_in(parts, targets, Some(word), None, self.shared)
                    .ok()
                    .flatten()
            });
            let mode = match run {
                Some(mode) => mode,
                None => {
                    let word = room.map(|room| Word {
                        room,
                        any_only,
                        counts: &mut *counts,
                        totals: &mut *totals,
                        read: &mut *read,
                        run: false,
                    });
                    let div = (!self.repeat && self.budget == 0).then_some(&mut *divided);
                    one_mode_in(parts, targets, word, div, self.shared)?
                        .ok_or_else(|| shape("mode word"))?
                }
            };
            list.push(mode);
            weights.push(w);
            same.push(c > 0);
        }
        if list.len() > MAX_MODES {
            return Err("engine:modes".into());
        }
        Ok(())
    }
}

/// One mode (CR 700.2c): its targets join `targets`; its effects, shifted past
/// the earlier modes' targets, come back with its first target's index.
pub(super) fn one_mode(
    ann: Option<&Value>,
    mode_body: Option<&Value>,
    targets: &mut Vec<gx_ir::effect::Target>,
) -> Result<(u8, Vec<Effect>), Refusal> {
    one_mode_in((ann, mode_body), targets, None, None, false)?.ok_or_else(|| shape("mode word"))
}

/// [`one_mode`] of a spell of which one mode is chosen (CR 702.183a), one of whose modes may carry a
/// word of any number: it takes the places that the targets of the modes, `all` of them, leave. Its count
/// and its rule about the targets together go to `counts` and `totals`.
pub(super) fn one_mode_any(
    (ann, mode_body): (Option<&Value>, Option<&Value>),
    all: usize,
    targets: &mut Vec<gx_ir::effect::Target>,
    (counts, totals): (&mut Vec<TargetCount>, &mut Vec<TargetTotal>),
) -> Result<(u8, Vec<Effect>), Refusal> {
    let has = ann.is_some_and(|a| super::modeword::mode_has_word(a, true));
    let own = ann.map_or(0, |a| super::modeword::mode_places(a, true));
    let word = (MAX_TARGETS + own).checked_sub(all).filter(|_| has);
    let mut no_read = None;
    let word = word.map(|room| Word {
        room,
        any_only: true,
        counts,
        totals,
        read: &mut no_read,
        run: false,
    });
    one_mode_in((ann, mode_body), targets, word, None, false)?.ok_or_else(|| shape("mode word"))
}

/// A single divided mode of a modal spell (`lanes::m1_t5::part_at`, CR 700.2c, 601.2d).
fn divided_mode(
    (ann, mode_body): (Option<&Value>, Option<&Value>),
    targets: &mut Vec<gx_ir::effect::Target>,
    divided: Option<&mut Option<TargetForm>>,
) -> Result<Option<(u8, Vec<Effect>)>, Refusal> {
    let (Some(a), Some(b), Some(div)) = (ann, mode_body, divided) else {
        return Ok(None);
    };
    if div.is_some() {
        return Ok(None);
    }
    let first = u8::try_from(targets.len()).map_err(|_| "engine:mode targets".to_owned())?;
    let Some(res) = lanes::m1_t5::part_at(a, b, first) else {
        return Ok(None);
    };
    let b = res?;
    if !b.counts.is_empty() || !b.totals.is_empty() || b.read.is_some() {
        return Err(shape("divided target"));
    }
    if targets.len() + b.targets.len() > MAX_TARGETS {
        return Err("engine:mode targets".into());
    }
    *div = b.divided;
    targets.extend(b.targets);
    Ok(Some((first, b.effects)))
}

/// [`one_mode`] with a variable word ([`Word`]). `None`, with nothing written: the word
/// was to be a run word and the mode is not that shape (`xrun::gathers`). A `bare` mode is targets alone.
fn one_mode_in(
    (ann, mode_body): (Option<&Value>, Option<&Value>),
    targets: &mut Vec<gx_ir::effect::Target>,
    word: Option<Word<'_>>,
    divided: Option<&mut Option<TargetForm>>,
    bare: bool,
) -> Result<Option<(u8, Vec<Effect>)>, Refusal> {
    let run = word.as_ref().is_some_and(|w| w.run);
    if !run && let Some(mode) = divided_mode((ann, mode_body), targets, divided)? {
        return Ok(Some(mode));
    }
    let spread = ann.zip(mode_body).and_then(|(a, b)| match &word {
        Some(w) if w.run => super::modeword::run_mode(a, b, w.any_only),
        w => super::modeword::spread_mode(
            a,
            b,
            w.as_ref().map(|w| w.room),
            w.as_ref().is_some_and(|w| w.any_only),
            false,
            w.is_some(),
        ),
    });
    if run && spread.is_none() {
        return Ok(None);
    }
    let (release_ann, release_body, spread_since) = (ann, mode_body, crate::fields::mark());
    let (ann, mode_body, places, distinct) = match &spread {
        Some(s) => (
            Some(&s.ann),
            Some(&s.body),
            Some(&s.places),
            Some(&s.distinct),
        ),
        None => (ann, mode_body, None, None),
    };
    let first = u8::try_from(targets.len()).map_err(|_| "engine:mode targets".to_owned())?;
    let shifted_ann = (first > 0).then(|| ann.map(|a| shift_ann(a, i64::from(first))));
    let orig_ann = ann;
    let ann = shifted_ann.as_ref().map_or(ann, Option::as_ref);
    let since = crate::fields::mark();
    let mut own = super::dmgtrig::outside(|| announcement(ann))?;
    // #3536: each shifted copy lowered in its original's place: the slots it moved
    // and the lowering read are the original's, read.
    if let (Some(o), Some(c)) = (orig_ann, ann) {
        crate::fields::read_rewritten(since, o, c);
    }
    if let Some(p) = places {
        super::total_word::mark(&mut own, p)?;
    }
    if targets.len() + own.len() > MAX_TARGETS {
        return Err("engine:mode targets".into());
    }
    if let Some(d) = distinct {
        super::total_word::apply_distinct(&mut own, d, first);
    }
    let shifted = mode_body.map(|b| shift(b, i64::from(first)));
    let since = crate::fields::mark();
    let effects = match bare {
        true => Vec::new(),
        false => body(shifted.as_ref(), Vec::new())?.effects,
    };
    if let (Some(o), Some(c)) = (mode_body, &shifted) {
        crate::fields::read_rewritten(since, o, c);
    }
    // #3536: a spread word's `Targets` became the union of its places (CR 601.2c,
    // 608.2c); what the mode read in that copy is the release body's, read.
    if let (Some(o), Some(s)) = (release_body, &spread) {
        crate::fields::read_rewritten(spread_since, o, &s.body);
    }
    if run {
        // The word is the mode's last target: every effect is one read from a run word,
        // or stands beside it. Its count became one target in the copy lowered above.
        let last = (usize::from(first) + own.len()).checked_sub(1);
        let Some(place) = last.and_then(|p| u8::try_from(p).ok()) else {
            return Ok(None);
        };
        if !super::xrun::gathers(&effects, own.last(), place) {
            return Ok(None);
        }
        if let (Some(o), Some(s)) = (release_ann, &spread) {
            crate::fields::read_rewritten(spread_since, o, &s.ann);
        }
    }
    if spread.as_ref().is_some_and(|s| s.cut) && !crate::toggle::on("modal-x-word-keeps-places") {
        return Err(shape(super::total_word::CUT));
    }
    if let (Some(s), Some(w)) = (&spread, word) {
        record_word(w, s, first);
    }
    targets.extend(own);
    Ok(Some((first, effects)))
}

fn record_word(w: Word<'_>, s: &super::modeword::ModeSpread, first: u8) {
    if let Some(c) = s.word {
        w.counts.push(TargetCount {
            start: first + c.start,
            ..c
        });
    }
    if !crate::toggle::on("total-dropped") {
        for t in &s.totals {
            w.totals.push(TargetTotal {
                start: first + t.start,
                ..*t
            });
        }
    }
    if let Some(r) = &s.read {
        *w.read = Some(TargetRead {
            start: first + r.start,
            ..r.clone()
        });
    }
}

/// Shifts target references inside each target spec's `filter` of a mode
/// announcement `ann` by `by`, leaving each spec's own `slot` mode-local.
pub(in crate::lower) fn shift_ann(ann: &Value, by: i64) -> Value {
    let mut out = ann.clone();
    if let Value::Obj(m) = &mut out
        && let Some((_, Value::Arr(ts))) = m.iter_mut().find(|(n, _)| n == "targets")
    {
        for t in ts {
            if let Value::Obj(tm) = t
                && let Some((_, f)) = tm.iter_mut().find(|(k, _)| k == "filter")
            {
                *f = shift(f, by);
            }
        }
    }
    out
}

/// Whether `v` is an ability or a trigger that announces targets of its own (CR 601.2c, 603.3d):
/// the slots its text names are those, not the ones of the body around it (the ability a mode's
/// token has, "when you do, ... target").
pub(super) fn own_targets(v: &Value) -> bool {
    v.get("announcement")
        .and_then(|a| a.get("targets"))
        .and_then(Value::arr)
        .is_some_and(|t| !t.is_empty())
}

/// `v` with every target slot it names moved up by `by`: a mode's body is
/// written for its own targets from 0, and the body's list holds the modes'
/// in order (`Target { slot, index }` and `Targets(slot)`, both adjacently
/// tagged and externally tagged as in `DamageRecipients`). An ability inside it with targets of
/// its own ([`own_targets`]) keeps its numbers.
pub(in crate::lower) fn shift(v: &Value, by: i64) -> Value {
    if own_targets(v) {
        return v.clone();
    }
    // Wrong lowering (scenario mutant `ModalShiftSkipsExternalTarget`): skips
    // externally-tagged `DamageRecipients::Target` / `Targets` when shifting a
    // mode's target slots, leaving mode 2+ prevention shields on slot 0
    // (CR 601.2b, 601.2c, 615.7, 700.2a).
    let skip_ext = crate::toggle::on("modal-shift-skips-external-target");
    match v {
        Value::Arr(a) => Value::Arr(a.iter().map(|x| shift(x, by)).collect()),
        Value::Obj(m) => {
            let k = kind(v);
            Value::Obj(
                m.iter()
                    .map(|(n, x)| {
                        let moved = match (n.as_str(), k) {
                            ("args", Some("Target")) => slot(x, by),
                            ("Target", _) if !skip_ext => slot(x, by),
                            ("args", Some("Targets" | "DistributedShare")) => match x.int() {
                                Some(s) => Value::Int(s + by),
                                None => shift(x, by),
                            },
                            ("Targets", _) if !skip_ext => match x.int() {
                                Some(s) => Value::Int(s + by),
                                None => shift(x, by),
                            },
                            _ => shift(x, by),
                        };
                        (n.clone(), moved)
                    })
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

/// A `Target`'s arguments with `slot` moved up by `by`.
fn slot(a: &Value, by: i64) -> Value {
    match a {
        Value::Obj(m) => Value::Obj(
            m.iter()
                .map(|(n, x)| match (n.as_str(), x.int()) {
                    ("slot", Some(s)) => (n.clone(), Value::Int(s + by)),
                    _ => (n.clone(), shift(x, by)),
                })
                .collect(),
        ),
        other => shift(other, by),
    }
}
