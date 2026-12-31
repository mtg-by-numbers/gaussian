//! `gx-compile::routine::flow::may`: a plain "you may" (CR 608.2d) and the
//! tests that skip its question when the action cannot be done: an "up to" target not
//! chosen, a permanent with indestructible to destroy, a search that found nothing, or no
//! card left in exile under a link.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md) "Routine compile".

use super::{fill, hole, try_may_pick};

mod needs;
mod pick;
pub(super) mod required;
pub(super) mod signal;
use crate::filter::Refusal;
use crate::routine::{Compiled, Text};
use gx_ir::discard::Discard;
use gx_ir::effect::{Effect, Recipient, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::library::{Chosen, Library};
use gx_ir::value::{Cmp, Value};
pub(in crate::routine) use needs::source_there;
pub(in crate::routine) use needs::{can, can_be_impossible};
use needs::{found, no_target};

/// Compiles a plain `May(steps)`: the controller chooses; no, and the steps are
/// skipped (CR 608.2d).
pub(super) fn line(steps: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    line_once(steps, None, None, c, t)
}

/// `MayElse([steps, otherwise])` (CR 608.2d, 608.2c): the question of a plain
/// "you may", and `otherwise` when the answer is no, or when the steps cannot
/// be chosen (nothing to act on, 608.2d): "if you don't" holds for a player who
/// could not. A "may" that is one pick list (no yes or no) has no answer to
/// read and keeps the refusal. `MayByElse(who, ..)` is the same with `who`
/// asked in the controller's place; a player who cannot decide takes no.
pub(super) fn line_else(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if matches!(e, Effect::MayCast(_)) {
        return signal::line(e, c, t);
    }
    let (who, [steps, otherwise]) = match e {
        Effect::MayElse(arms) => (None, &**arms),
        Effect::MayByElse(who, arms) => (Some(who), &**arms),
        _ => return Err("engine:flow".into()),
    };
    // A suspension inside an open batch would split it (CR 101.4, D4).
    if who.is_some() && t.batched {
        return Err("compile:optional decider in a batch".into());
    }
    // Wrong compile (rule-wide scenario mutant `MayForced`): never asked.
    if who.is_some() && crate::toggle::on("split-found-choice-skipped") {
        return crate::routine::created::lines(steps, c, t);
    }
    line_with(steps, None, Some(otherwise), who, c, t)
}

/// `May([PlayCards])` (CR 608.2d): "you may cast a spell from your hand without paying its mana
/// cost" is one `CAST` that offers its cards, one pick list with none on it and no yes or no before
/// it, so nothing is asked when no card can be cast as any of its faces; `None` otherwise.
fn may_cast(steps: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    let [Effect::PlayCards(x)] = steps else {
        return None;
    };
    let wrong =
        crate::toggle::on("may-set-yes-no") || crate::toggle::on("split-found-choice-skipped");
    if t.batched || wrong {
        return None;
    }
    // "You may cast any number of" them is the same list, asked again after each cast (CR 107.1c).
    if let Some(r) = crate::routine::results::read(&x.set) {
        return Some(crate::routine::play_shown::cast(r, x, true, c, t));
    }
    match x.set {
        ObjSet::Zone { .. } | ObjSet::Without(..) | ObjSet::Held => {
            Some(crate::effects::play_cards(x, true, c, t))
        }
        ObjSet::EventGroupWhere(ref f) if matches!(**f, Filter::Zone(Zone::Graveyard)) => {
            Some(crate::effects::play_cards(x, true, c, t))
        }
        ObjSet::Top(_) if x.count != u8::MAX => Some(crate::effects::play_cards(x, true, c, t)),
        ObjSet::One(
            ObjRef::Exiled(_) | ObjRef::Target(_) | ObjRef::Source | ObjRef::GrantingObject,
        ) if x.count == 1 || x.copies.is_some() => {
            Some(crate::routine::play_shown::may_cast(x, true, c, t))
        }
        ObjSet::One(ObjRef::TargetBecame(_)) if x.copies.is_some() => {
            Some(crate::routine::play_shown::may_cast(x, true, c, t))
        }
        _ => None,
    }
}

/// [`line`] for "you may do it, but only once each turn" (`once`, the ability
/// index; CR 603.2h): always the plain yes or no, and the mark of the action
/// is written as the answer is yes, before the steps (`flow::once`).
pub(super) fn line_once(
    steps: &[Effect],
    once: Option<u8>,
    otherwise: Option<&[Effect]>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    line_with(steps, once, otherwise, None, c, t)
}

/// Emits `CHOOSE_MAY r{d}, {seat}`, or `LOAD r{d}, #1` under `SearchMayForced` (CR 608.2d, 701.24a).
fn emit_may_ask(steps: &[Effect], d: u8, seat: &str, t: &mut Text<'_>) {
    if matches!(
        steps.first(),
        Some(Effect::Library(l)) if matches!(**l, gx_ir::library::Library::SearchZones(_))
    ) && crate::toggle::on("search-may-forced")
    {
        t.lines.push(format!("LOAD r{d}, #1"));
    } else {
        t.lines.push(format!("CHOOSE_MAY r{d}, {seat}"));
    }
}

/// Runs `steps` of an optional body. After a leading discard, move, top-card
/// look or reveal from the top whose result later steps read, the later steps are not read
/// themselves (CR 608.2c).
pub(super) fn run_steps(
    steps: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match steps {
        [first, rest @ ..]
            if !rest.is_empty()
                && matches!(
                    first,
                    Effect::ExchangeLife(_, gx_ir::effect::LifeFor::Life(_))
                )
                && t.performed.wants(t.this_way.at) =>
        {
            let at = t.this_way.at;
            let regs = crate::routine::arith::performed_open(first, c, t)?;
            crate::routine::created::lines(core::slice::from_ref(first), c, t)?;
            crate::routine::arith::performed_after(first, at, regs, c, t)?;
            crate::routine::created::lines(rest, c, t)
        }
        [first, rest @ ..] if !rest.is_empty() && t.this_way.read() && is_this_way_head(first) => {
            crate::routine::created::lines(core::slice::from_ref(first), c, t)?;
            crate::routine::reflexive::first_of_may(rest, c, t)?;
            t.this_way.quiet = true;
            let done = crate::routine::created::lines(rest, c, t);
            t.this_way.quiet = false;
            done
        }
        _ => crate::routine::created::lines(steps, c, t),
    }
}

/// [`line_once`] with `decider` asked in the controller's place.
fn line_with(
    steps: &[Effect],
    once: Option<u8>,
    otherwise: Option<&[Effect]>,
    decider: Option<&gx_ir::filter::PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if let Some(res) = shortcut(steps, once, otherwise, decider, c, t) {
        return res;
    }
    // A mana ability refuses a `May` in `layout` (CR 605.1a).
    // CR 608.2d: a player cannot choose an impossible option. When every
    // step acts on object targets and none was chosen (or none is legal),
    // nothing is asked: a dead register skips `JUMP_IF`, so the fall
    // through jumps past the question.
    // Wrong compile (rule-wide scenario mutant `MayForced`): the guard is
    // inverted, so a live target is never asked about and none is.
    let inverted = crate::toggle::on("split-found-choice-skipped");
    // The guards ask about the steps themselves; that a later one reads what a step did changes nothing (CR 608.2d).
    let asked_of: Vec<Effect> = steps.iter().map(|e| bare(e).clone()).collect();
    let asked_of = asked_of.as_slice();
    let hidden = hidden_link(asked_of).filter(|_| !crate::toggle::on("may-without-target-asks"));
    // CR 608.2d: "you may play the exiled card" with no card left in
    // exile is not asked: `LINKED_SET` and `COUNT_SET` read it, and
    // `JUMP_IF` takes the fall through past the question only on 0. The set
    // register is one no earlier line names (CR 608.2c).
    let none = match hidden {
        Some(link) => {
            let s = crate::routine::sacrifice::free_set(t, "may play")?;
            let mark = t.next;
            let n = t.reg()?;
            t.lines.push(format!("LINKED_SET s{s}, #{link}"));
            t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
            let at = t.pc() + 2 + usize::from(inverted);
            t.lines.push(format!("JUMP_IF r{n}, #{at}"));
            t.release(mark, c);
            (!inverted).then(|| hole(t))
        }
        None if asked_of.first().and_then(moved_first).is_some()
            && !crate::toggle::on("may-became-asks") =>
        {
            became_guard(asked_of, inverted, c, t)?
        }
        None if mill_first(asked_of) => mill_guard(asked_of, inverted, c, t)?,
        None => match can_begin(asked_of, once.is_some() || otherwise.is_some(), c, t)? {
            Some((can, mark)) => {
                let at = t.pc() + 2 + usize::from(inverted);
                t.lines.push(format!("JUMP_IF {can}, #{at}"));
                t.release(mark, c);
                (!inverted).then(|| hole(t))
            }
            None => live_guard(asked_of, inverted, t),
        },
    };
    let found_before = t.found_live;
    // CR 118.12, 603.2h, 608.2d: an action that begins with a payment is the
    // payment's own choice (yes or no, or one pick list), and is taken when the
    // payment is made: the mark follows it and reads whether it was.
    if let (Some(idx), [Effect::Pay(p) | Effect::PayMust(p), rest @ ..]) = (once, steps) {
        let n = u8::try_from(crate::routine::pay::ordinal(t))
            .map_err(|_| Refusal::from("compile:payment number"))?;
        crate::routine::created::lines(&[Effect::Pay(p.clone())], c, t)?;
        let m = t.next;
        let paid = crate::routine::pay::cond(n, c, t)?;
        let skip = hole(t);
        t.release(m, c);
        t.lines.push(format!("ONCE_MARK #{idx}"));
        let at = t.pc();
        fill(t, skip, format!("JUMP_IF_NOT {paid}, #{at}"));
        crate::routine::created::lines(rest, c, t)?;
        t.found_live |= found_before;
        if let Some(skip) = none {
            let end = t.pc();
            fill(t, skip, format!("JUMP #{end}"));
        }
        return Ok(());
    }
    let mark = t.next;
    let seat = asked(decider, t)?;
    let d = t.reg()?;
    emit_may_ask(steps, d, &seat, t);
    let jump = hole(t);
    t.release(mark, c);
    if let Some(idx) = once {
        t.lines.push(format!("ONCE_MARK #{idx}"));
    }
    let left = t.this_way.mark();
    run_steps(steps, c, t)?;
    close(
        Close {
            left,
            jump,
            d,
            none,
            found_before,
        },
        otherwise,
        c,
        t,
    )
}

/// The effect `e` itself, where what it did is kept for a later step (`Effect::Kept`).
fn bare(e: &Effect) -> &Effect {
    match e {
        // Wrong compile (scenario mutant `MayBecameAsks`): what is kept hides that it can't be done.
        Effect::Kept(_, e) if !crate::toggle::on("may-became-asks") => bare(e),
        e => e,
    }
}

/// The register that says whether the first step of a "you may" can be done, and the first register to free:
/// something to attach and to attach it to ([`attachable`]), what [`possible`] asks, and every target the body
/// can't do without still a legal one (CR 608.2b, 608.2d: [`required::of_steps`]). `None` when nothing of it can fail.
fn can_begin(
    steps: &[Effect],
    read: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(String, u8)>, Refusal> {
    let mark = t.next;
    let first = match attachable(steps, c, t)? {
        Some(x) => Some(x.0),
        None => possible(steps, read, c, t)?.map(|x| x.0),
    };
    let targets = required::of_steps(steps, t);
    let Some(reg) = required::emit_live(&targets, first, t)? else {
        return Ok(None);
    };
    Ok(Some((reg, mark)))
}

/// Whether `e` is a discard, move, look at the top card or reveal from the top of one library whose result
/// later steps read.
fn is_this_way_head(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Discard(_) | Effect::Move(..) | Effect::LookAtTop { .. }
    ) || matches!(e, Effect::Library(l) if crate::routine::reveal_set::is_tops_of_one(l))
}

/// The "may" forms that are one pick list and no yes or no, which have no
/// answer for an else arm to read (refused there); `None` for a plain "may".
fn shortcut(
    steps: &[Effect],
    once: Option<u8>,
    otherwise: Option<&[Effect]>,
    decider: Option<&gx_ir::filter::PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let who = decider.copied().unwrap_or(gx_ir::filter::PlayerRef::You);
    if let [put @ Effect::PutFromHand { upto: 1, .. }, rest @ ..] = steps
        && who == gx_ir::filter::PlayerRef::You
        && once.is_none()
        && pick::stands_alone(steps, otherwise, t)
    {
        return Some(pick::put(put, rest, otherwise, c, t));
    }
    if let Some(other) = otherwise {
        // CR 608.2d: one card chosen, the pick list is the question.
        if let Some(e @ Effect::ChooseCards(_)) =
            super::up_to_one(steps, who).filter(|_| !t.batched)
        {
            return Some(pick::line(&e, other, c, t));
        }
        let pick = may_cast_shape(steps) || super::up_to_one(steps, who).is_some();
        return (pick || super::may_pay(steps).is_some())
            .then(|| Err("compile:may else pick".into()));
    }
    if once.is_some() {
        return None;
    }
    may_cast(steps, c, t).or_else(|| try_may_pick(steps, c, t))
}

/// What the question of a "may" left open for [`close`]: the jump a no takes,
/// its answer register, the jump of a question not asked, and how many results were left and
/// `found_live` before the steps.
struct Close {
    left: usize,
    jump: usize,
    d: u8,
    none: Option<usize>,
    found_before: bool,
}

/// Ends a "may": a no (or a question not asked) goes to the end, or to
/// `otherwise` when it has one (CR 608.2c); a yes runs the steps alone.
fn close(
    x: Close,
    otherwise: Option<&[Effect]>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Close {
        left,
        jump,
        d,
        none,
        found_before,
    } = x;
    let Some(other) = otherwise else {
        t.found_live |= found_before;
        let end = t.pc();
        fill(t, jump, format!("JUMP_IF_NOT r{d}, #{end}"));
        if let Some(skip) = none {
            fill(t, skip, format!("JUMP #{end}"));
        }
        return Ok(());
    };
    let found_first = t.found_live;
    let past = hole(t);
    let at_else = t.pc();
    fill(t, jump, format!("JUMP_IF_NOT r{d}, #{at_else}"));
    if let Some(skip) = none {
        fill(t, skip, format!("JUMP #{at_else}"));
    }
    t.found_live = found_before;
    // CR 608.2c: what the steps moved is not there on a no.
    let moved = t.this_way.close_arm(left);
    crate::routine::created::lines(other, c, t)?;
    t.this_way.rejoin(left, moved);
    t.found_live |= found_first | found_before;
    let end = t.pc();
    fill(t, past, format!("JUMP #{end}"));
    Ok(())
}

/// Whether a "may" over `steps` is one `CAST` pick list (no yes or no).
fn may_cast_shape(steps: &[Effect]) -> bool {
    matches!(steps, [Effect::PlayCards(_)])
}

/// The skip of a "you may" that begins by moving one known object ([`moved_first`]; CR 400.7, 608.2d):
/// "you may exile it" is not asked once that object is no longer where the ability found it. The set
/// of what is still there is counted (and multiplied by the test of the step, if it has one), and the
/// question jumped past on 0; the hole it leaves is returned unless `inverted`.
fn became_guard(
    steps: &[Effect],
    inverted: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<usize>, Refusal> {
    let Some((test, set)) = steps.first().and_then(moved_first) else {
        return Err("compile:may became".into());
    };
    let mark = t.next;
    let test = test.map(|k| super::test(&k, c, t)).transpose()?;
    let n = found(set, c, t)?;
    if let Some(test) = test {
        t.lines.push(format!("MUL {n}, {n}, {test}"));
    }
    let at = t.pc() + 2 + usize::from(inverted);
    t.lines.push(format!("JUMP_IF {n}, #{at}"));
    t.release(mark, c);
    Ok((!inverted).then(|| hole(t)))
}

/// The register that says whether the act `e` can be done (`Cond::Can`; CR 118.3, 608.2d), by the one list
/// ([`needs`]) and what a move or a choice needs: something still there, and as many as are to be chosen.
pub(super) fn act(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    // Wrong compile (scenario mutant): what can't be done counts as done.
    let always = crate::toggle::on("act-always-possible");
    // An act on all of a set is done to however many there are, none too ([`needs`]).
    let all = matches!(
        e,
        Effect::Untap(ObjSet::Zone { .. }) | Effect::Move(ObjSet::Zone { .. }, _)
    );
    if !always && !all {
        if can_be_impossible(e, t) {
            return can(e, c, t);
        }
        if let Some((test, set)) = moved_first(e).or_else(|| moves(e).map(|set| (None, set))) {
            if crate::routine::results::any(set).is_some() {
                let have = Value::Count(Box::new(set.clone()));
                return super::test(&C::Compare(have, Cmp::Ge, Value::Fixed(1)), c, t);
            }
            let n = found(set, c, t)?;
            if let Some(k) = test {
                let own = super::test(&k, c, t)?;
                t.lines.push(format!("MUL {n}, {n}, {own}"));
            }
            return Ok(n);
        }
        match e {
            Effect::Pick(x) if !x.up_to && x.also.is_empty() => {
                let Some(n) = x.n.clone() else {
                    return Err("compile:act that can be impossible".into());
                };
                let have = Value::Count(Box::new(x.from.clone()));
                return super::test(&C::Compare(have, Cmp::Ge, n), c, t);
            }
            // CR 118.3: as many cards as are to be chosen have to be there.
            Effect::ChooseCards(x) if !x.upto && x.player == gx_ir::filter::PlayerRef::You => {
                let have = Value::Count(Box::new(x.set.clone()));
                let n = Value::Fixed(x.n.into());
                return super::test(&C::Compare(have, Cmp::Ge, n), c, t);
            }
            Effect::Draw(who, n) => return can_draw(who, n, t),
            Effect::If { .. } | Effect::Library(_) => {}
            _ => return Err("compile:act that can be impossible".into()),
        }
    }
    let d = t.reg()?;
    t.lines.push(format!("LOAD r{d}, #1"));
    Ok(format!("r{d}"))
}

/// The register that says whether the player `who` can draw `n` cards now (CR 121.2b, 121.3; an empty library stops
/// nobody): the choice of a number of cards to draw, which leaves out what an effect forbids, of which only `n` is
/// not left out already. Nobody is asked, one answer or none is left.
fn can_draw(who: &PlayerSet, n: &Value, t: &mut Text<'_>) -> Result<String, Refusal> {
    use gx_prog::op::{OPTION_BARRED, OPTION_BASE, OPTION_DRAWS, OPTION_LIVE, OPTION_MAX};
    let refused = || Refusal::from("compile:act that can be impossible");
    let (PlayerSet::One(p), Value::Fixed(n)) = (who, n) else {
        return Err(refused());
    };
    let n = u16::try_from(*n).map_err(|_| refused())?;
    if !(1..OPTION_MAX).contains(&n) || t.batched {
        return Err(refused());
    }
    let seat = crate::routine::player(p, t)?;
    let d = t.reg()?;
    let fewer = ((1u32 << n) - 1) << OPTION_BARRED;
    t.lines.push(format!("ADD r{d}, {seat}, #{fewer}"));
    let options = (OPTION_BASE + n + 1) | OPTION_LIVE | OPTION_DRAWS;
    t.lines.push(format!("CHOOSE_VALUE r{d}, #{options}, r{d}"));
    Ok(format!("r{d}"))
}

/// The one known object, or the event's, that the first step of a "you may" moves, with the test the
/// text makes of it first ("exile that card from your graveyard"): the ability's source, what it or the
/// event's subject became (CR 400.7e), or the object that gave the ability. Once it has gone the move is
/// impossible, whatever follows. What is sacrificed must be under the player's control too (CR
/// 701.21a). `None` for any other step; a target that is gone is
/// [`live_guard`]'s, and a pick asks for what is there.
fn moved_first(first: &Effect) -> Option<(Option<C>, &ObjSet)> {
    let known = |set: &ObjSet| {
        matches!(
            set,
            ObjSet::EventGroup
                | ObjSet::Held
                | ObjSet::One(ObjRef::Source | ObjRef::SourceBecame | ObjRef::EventDestination)
        )
    };
    match first {
        first if moves(first).is_some_and(known) => moves(first).map(|set| (None, set)),
        Effect::Sacrifice {
            players: PlayerSet::One(gx_ir::filter::PlayerRef::You),
            set: set @ ObjSet::One(o @ (ObjRef::Source | ObjRef::GrantingObject)),
            one: false,
        } => {
            let own = Filter::Controller(gx_ir::filter::Relation::You);
            Some((Some(C::Is(*o, own)), set))
        }
        Effect::If {
            cond,
            then,
            otherwise,
        } if otherwise.is_empty() => match then.as_slice() {
            [only] => (moves(only).filter(|set| **set == ObjSet::EventGroup))
                .map(|set| (Some(cond.clone()), set)),
            _ => None,
        },
        _ => None,
    }
}

/// The objects `e` moves to one place: a plain move, a put onto the battlefield or elsewhere, or one of two such
/// ("face up or face down").
fn moves(e: &Effect) -> Option<&ObjSet> {
    match e {
        Effect::Move(set, _) => Some(set),
        Effect::Library(l) => match &**l {
            Library::Put {
                from: Chosen::Set(set),
                ..
            } => Some(set),
            _ => None,
        },
        Effect::MayElse(arms) => {
            let [one, other] = arms.each_ref().map(|arm| arm.first().and_then(moves));
            one.filter(|_| one == other)
        }
        _ => None,
    }
}

/// Whether the first step of a "you may" is a mill of one player's library, which that player
/// can choose only when the library holds the cards (CR 701.17b), unless the wrong compile
/// `may-mill-asked-short` asks it anyway.
fn mill_first(steps: &[Effect]) -> bool {
    !crate::toggle::on("may-mill-asked-short")
        && matches!(steps.first(), Some(Effect::Mill(PlayerSet::One(_), _)))
}

/// The skip of a "you may" that begins with a mill (CR 701.17b, 608.2d): a player can't choose to
/// mill more cards than their library holds. `TAKE_TOP` takes what is there up to `n`, `LT` is 1
/// when that is short, and `JUMP_IF_NOT` takes the question only when it is not. The hole it
/// leaves is returned unless `inverted`.
fn mill_guard(
    steps: &[Effect],
    inverted: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<usize>, Refusal> {
    let Some(Effect::Mill(PlayerSet::One(who), n)) = steps.first() else {
        return Err("compile:may mill".into());
    };
    let s = crate::routine::sacrifice::free_set(t, "may mill")?;
    let mark = t.next;
    let (taken, short) = (t.reg()?, t.reg()?);
    let seat = crate::routine::player(who, t)?;
    let n = crate::routine::amount(n, c, t)?;
    t.lines.push(format!("TAKE_TOP s{s}, {seat}, {n}"));
    t.lines.push(format!("COUNT_SET r{taken}, s{s}, #0"));
    t.lines.push(format!("LT r{short}, r{taken}, {n}"));
    let at = t.pc() + 2 + usize::from(inverted);
    t.lines.push(format!("JUMP_IF_NOT r{short}, #{at}"));
    t.release(mark, c);
    Ok((!inverted).then(|| hole(t)))
}

/// The link of a "you may" whose one step plays the card exiled under it.
fn hidden_link(steps: &[Effect]) -> Option<u8> {
    match steps {
        [Effect::PlayHidden { link }] => Some(*link),
        _ => None,
    }
}

/// "Discard two cards" by one player: "their hand holds that many" (CR 701.9a). `None` for a discard
/// of one card or of a number the game gives, which is asked about whatever the hand holds.
fn several_from_hand(x: &Discard) -> Option<C> {
    match x {
        Discard::Cards {
            players: players @ PlayerSet::One(_),
            count: Value::Fixed(n @ 2..),
            ..
        } => {
            let hand = ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(*players),
                filter: Filter::Any,
            };
            let have = Value::Count(Box::new(hand));
            Some(C::Compare(have, Cmp::Ge, Value::Fixed(*n)))
        }
        _ => None,
    }
}
/// The one known object that `e` does something to for a time, its source or the event's object, when that is
/// all it does: a continuous effect on it, or a choice among such ("the colour or colours of your choice", "4/1
/// or 1/4").
fn on_one(e: &Effect) -> Option<&ObjSet> {
    match e {
        Effect::Continuous(x) => match &x.on {
            Recipient::Objects(o @ (ObjSet::One(ObjRef::Source) | ObjSet::EventGroup)) => Some(o),
            _ => None,
        },
        Effect::ChooseAmong(lists) | Effect::ChooseSubset(lists) => on_one_of(lists),
        Effect::ChooseOne(lists) => on_one_of(&lists[..]),
        _ => None,
    }
}

/// [`on_one`] of every step of every list, when it is the same object.
fn on_one_of(lists: &[Vec<Effect>]) -> Option<&ObjSet> {
    let mut each = lists
        .iter()
        .map(|l| l.first().filter(|e| goes_with(l, on_one(e))));
    let first = on_one(each.next()??)?;
    each.all(|e| e.and_then(on_one) == Some(first))
        .then_some(first)
}

/// Whether nothing in `steps` could be done without the object `one`: each does something to it, or waits to.
fn goes_with(steps: &[Effect], one: Option<&ObjSet>) -> bool {
    let with = |e: &Effect| on_one(e) == one || matches!(e, Effect::DelayedTrigger(_));
    one.is_some() && steps.iter().all(with)
}

/// The object of a "this becomes a copy of it", `None` for any other effect.
fn source_copies(e: &Effect) -> Option<ObjRef> {
    match e {
        Effect::Continuous(x) if on_one(e) == Some(&ObjSet::One(ObjRef::Source)) => {
            crate::layout::copy::one(x).ok()?.map(|(of, _)| of)
        }
        _ => None,
    }
}

/// The register that says whether the first step of a "you may" can be done, and the first
/// register to free, for a step the state of the game can make impossible (CR 608.2d): the
/// destruction of one permanent when something hangs on the answer (`read`, or a later step),
/// which none with indestructible allows (CR 702.12b), and putting the card a search found, when
/// it found none, a pick from a kept set that is empty, or an act on any number of targets
/// ([`super::super::word::picks`]). `None` for any other step. A destruction replaced after a yes was still chosen
/// (CR 118.12): the question alone is stopped, and what became of the permanent is not read.
pub(super) fn possible(
    steps: &[Effect],
    read: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(String, u8)>, Refusal> {
    use gx_ir::library::{Chosen, Library};
    let mark = t.next;
    let can = match steps {
        [
            Effect::Destroy(ObjSet::One(o)) | Effect::DestroyNoRegen(ObjSet::One(o)),
            rest @ ..,
        ] if (read || !rest.is_empty())
            && !crate::toggle::on("may-without-target-asks")
            && !crate::toggle::on("may-destroy-indestructible-asks") =>
        {
            let kw = Filter::Keyword(gx_ir::keyword::Keyword::Indestructible);
            super::is_cond(*o, &Filter::Not(Box::new(kw)), c, t)?
        }
        [Effect::Library(l), ..]
            if t.found_live
                && matches!(
                    &**l,
                    Library::Put {
                        from: Chosen::Selected(0),
                        ..
                    }
                )
                && !crate::toggle::on("may-put-nothing-asks") =>
        {
            let n = t.reg()?;
            t.lines.push(format!("COUNT_SET r{n}, s0, #0"));
            format!("r{n}")
        }
        [Effect::Pick(x), ..] if let Some(n) = pick_count(x, c, t)? => n,
        // A permanent that has left, or a player who has or isn't a legal target now, is no choice
        // when every step after it hangs on it.
        [
            Effect::GainControlThen(to, on @ (ObjRef::Target(_) | ObjRef::Source), _),
            rest @ ..,
        ] if rest.iter().all(required::hangs_on_earlier)
            && !crate::toggle::on("may-without-target-asks") =>
        {
            let there = crate::routine::seam::gain_control::there(*on);
            let f = crate::routine::filter_ref(c, &there, t)?;
            let who = crate::routine::player(to, t)?;
            let (n, seat) = (t.reg()?, t.reg()?);
            t.lines.push(format!("COUNT r{n}, {f}"));
            let seat_of = gx_prog::filter::prop::PLAYER_OR_CONTROLLER;
            t.lines.push(format!("GET r{seat}, {who}, #{seat_of}"));
            t.lines.push(format!("EQ r{seat}, r{seat}, r{seat}"));
            t.lines.push(format!("MUL r{n}, r{n}, r{seat}"));
            format!("r{n}")
        }
        // Any number of targets was none, or none is legal now.
        [e, ..]
            if !crate::toggle::on("may-without-target-asks")
                && let Some(n) = crate::routine::word::picks(e, t)? =>
        {
            n
        }
        _ => match first_can(steps, read, c, t)? {
            Some(can) => can,
            None => return Ok(None),
        },
    };
    Ok(Some((can, mark)))
}

/// [`possible`] of a pick that must take something: from a union of targets and other sets
/// ([`beside_count`]: "a nonland card from their hand or the chosen creature", asked while any of
/// them is there, with the target gone or none chosen too; CR 608.2b, 608.2d), else from the set
/// an earlier instruction left. `None` for any other pick.
fn pick_count(
    x: &gx_ir::effect::Pick,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    if x.up_to || !x.also.is_empty() {
        return Ok(None);
    }
    if needs::beside_target(&x.from) {
        return beside_count(&x.from, c, t).map(Some);
    }
    if crate::routine::results::read(&x.from).is_none() || crate::toggle::on("may-put-nothing-asks")
    {
        return Ok(None);
    }
    let n = gx_ir::value::Value::Count(Box::new(x.from.clone()));
    crate::routine::amount(&n, c, t).map(Some)
}

/// The register that is not 0 while the pick from `s`, a union of targets and other sets, has
/// something to take: the cards of the other sets counted, or 1 while a target is there (a target
/// that is gone, illegal or none leaves its register dead, which skips `JUMP_IF`).
fn beside_count(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    let ObjSet::Union(parts) = s else {
        return Err("compile:pick beside a target".into());
    };
    let n = t.reg()?;
    // Test-only wrong compile (CR 608.2d): the pick is asked with nothing to take.
    let start = u8::from(crate::toggle::on("pick-beside-target-asks-with-nothing"));
    t.lines.push(format!("LOAD r{n}, #{start}"));
    for part in parts {
        match part {
            // Test-only wrong compile (CR 608.2b): a target that is there does not count.
            ObjSet::One(ObjRef::Target(_))
                if crate::toggle::on("pick-beside-target-not-counted") => {}
            ObjSet::One(ObjRef::Target(i)) => {
                let o = t.copy(*i);
                let at = t.pc();
                t.lines.push(format!("JUMP_IF r{o}, #{}", at + 2));
                t.lines.push(format!("JUMP #{}", at + 3));
                t.lines.push(format!("LOAD r{n}, #1"));
            }
            other => {
                let count = gx_ir::value::Value::Count(Box::new(other.clone()));
                let more = crate::routine::amount(&count, c, t)?;
                t.lines.push(format!("MAX r{n}, r{n}, {more}"));
            }
        }
    }
    Ok(format!("r{n}"))
}

/// [`possible`] of a first step whose own act the game can make impossible ([`can_be_impossible`], and
/// the discard of more cards than the hand holds). A later step that could still be done keeps the question.
fn first_can(
    steps: &[Effect],
    read: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    match steps {
        [Effect::Discard(x), rest @ ..]
            if (read || !rest.is_empty())
                && !crate::toggle::on("impossible-option-offered")
                && let Some(held) = several_from_hand(x) =>
        {
            super::test(&held, c, t).map(Some)
        }
        // "You may have this become a creature" of an object that has left (CR 400.7, 608.2d).
        [e, rest @ ..]
            if let Some(one) = on_one(e)
                && source_copies(e).is_none()
                && !crate::toggle::on("impossible-option-offered") =>
        {
            // "And draw a card" could still be done: whether to ask then is not decided here.
            if !read && !goes_with(rest, Some(one)) {
                return Err("compile:may change what has left, and more".into());
            }
            if *one == ObjSet::One(ObjRef::Source) {
                return super::test(&source_there(), c, t).map(Some);
            }
            found(one, c, t).map(Some)
        }
        _ if crate::toggle::on("impossible-option-offered") => Ok(None),
        // "If you do", "when you do" and "if you don't" ask whether it was done: CR 118.12.
        [e, rest @ ..] if can_be_impossible(e, t) && (read || hangs_on(e, rest)) => {
            first_of(steps, c, t)
        }
        // "Untap it and remove it from combat": one that can be done is enough.
        [e, rest @ ..] if !rest.is_empty() && steps.iter().all(|e| no_target(e, t)) => {
            any_can(e, rest, c, t).map(Some)
        }
        _ => Ok(None),
    }
}

/// Whether a "you may" of `e` and then `rest` hangs on `e` alone: nothing follows, or what follows does only when it
/// was done or is done to what `e` puts there. Counters divided among targets don't hang on the first of them.
fn hangs_on(e: &Effect, rest: &[Effect]) -> bool {
    match rest {
        [] => !takes_counters(e),
        [Effect::Reflexive { .. }, ..] => true,
        _ => {
            // Wrong compile (scenario mutant): one that can't be done takes the question away.
            let any = crate::toggle::on("one-impossible-part-is-enough");
            let first = match e {
                Effect::AddCounters { on, .. } => any || *on == ObjSet::One(ObjRef::Source),
                Effect::Transform(_) | Effect::Convert(_) | Effect::Flip(_) => true,
                _ => matches!(e, Effect::Attach { .. }),
            };
            first || source_copies(e).is_some()
        }
    }
}

/// The register that says whether the action the "you may" begins with can be done, on one object at least of the
/// several it names one by one.
fn first_of(
    steps: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<String>, Refusal> {
    let same = &steps[..needs::run(steps, t)];
    match same {
        [e] => self::can(e, c, t).map(Some),
        [e, others @ ..] if same.iter().all(|e| no_target(e, t)) => {
            any_can(e, others, c, t).map(Some)
        }
        // Targets: asked while any is there ([`live_guard`]).
        _ => Ok(None),
    }
}

/// The register that says whether `e` or one of `rest` can be done.
fn any_can(
    e: &Effect,
    rest: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let any = self::can(e, c, t)?;
    // Wrong compile (scenario mutant): one that can't be done takes the question away.
    let all = crate::toggle::on("one-impossible-part-is-enough");
    for e in rest.iter().filter(|_| !all) {
        let r = self::can(e, c, t)?;
        t.lines.push(format!("MAX {any}, {any}, {r}"));
    }
    Ok(any)
}

/// Whether `e` alone is a removal of counters, which the engine doesn't ask about where there are none
/// (`gx_core::exec::counters`): a player's are read there too.
fn takes_counters(e: &Effect) -> bool {
    matches!(e, Effect::RemoveCounters(..) | Effect::PickedCounter(_))
}

/// [`possible`] of a "you may attach": there is something to attach and something to attach it
/// to (CR 701.3b): a pick among permanents, or the targets of the run word and the
/// source. `None` for any other first step.
fn attachable(
    steps: &[Effect],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(String, u8)>, Refusal> {
    if crate::toggle::on("may-attach-nothing-asks") {
        return Ok(None);
    }
    let mark = t.next;
    match steps {
        [Effect::Pick(x), Effect::ForEachObject(each)]
            if !x.up_to && x.also.is_empty() && attaches(&each.body).is_some() =>
        {
            let n = Value::Count(Box::new(x.from.clone()));
            crate::routine::amount(&n, c, t).map(|can| Some((can, mark)))
        }
        [Effect::ForEachObject(each)]
            if each.set == ObjSet::RunWord && attaches(&each.body) == Some(ObjRef::Source) =>
        {
            let Some(n) = crate::routine::word::picks(&steps[0], t)? else {
                return Ok(None);
            };
            let there = super::test(&source_there(), c, t)?;
            t.lines.push(format!("MUL {there}, {there}, {n}"));
            Ok(Some((there, mark)))
        }
        _ => Ok(None),
    }
}

/// What the body of a loop attaches the loop's object to, when it does that alone.
fn attaches(body: &[Effect]) -> Option<ObjRef> {
    match body {
        [
            Effect::Attach {
                what: ObjRef::Bound(_),
                to,
            },
        ] => Some(*to),
        _ => None,
    }
}

/// The skip of a "you may" none of whose "up to" targets is there ([`may_targets`]): a dead
/// register skips `JUMP_IF`, and the fall through jumps past the question. The hole it leaves is
/// returned unless `inverted`.
fn live_guard(steps: &[Effect], inverted: bool, t: &mut Text<'_>) -> Option<usize> {
    let regs = may_targets(steps, t)?;
    let at = t.pc() + regs.len() + 1 + usize::from(inverted);
    for r in &regs {
        t.lines.push(format!("JUMP_IF r{r}, #{at}"));
    }
    (!inverted).then(|| hole(t))
}

/// The registers of the "up to" object targets a "you may" acts on, when every
/// step reads at least one target and all of them are such (a required target
/// leaves the ability off the stack when none is legal; a seat is a number a
/// `JUMP_IF` cannot test); `None` for any other body.
fn may_targets(steps: &[Effect], t: &Text<'_>) -> Option<Vec<u8>> {
    if crate::toggle::on("may-without-target-asks") {
        return None;
    }
    // CR 118.3, 608.2d: the first step is what is chosen; when it acts on
    // targets that are gone, nothing is asked and no later step runs, whatever
    // it reads.
    let first = crate::routine::targets::mask(steps.get(..1)?);
    if first == 0 {
        return None;
    }
    let all = steps.iter().fold(0u8, |a, e| {
        a | crate::routine::targets::mask(core::slice::from_ref(e))
    });
    let mut regs = Vec::new();
    for i in 0..8u8 {
        if all >> i & 1 == 0 {
            continue;
        }
        if !up_to(i, t) {
            return None;
        }
        regs.push(i);
    }
    Some(regs)
}

/// Whether target `i` is an "up to" object target.
pub(in crate::routine) fn up_to(i: u8, t: &Text<'_>) -> bool {
    let kind = t.targets.get(usize::from(i)).map(|x| x.kind);
    matches!(kind, Some(TargetKind::UpTo(TargetBase::Object(_), _)))
}

/// The seat asked: the controller's, or `decider`'s (wrong compile, scenario
/// mutant `MayByControllerDecides`: the controller's).
fn asked(decider: Option<&gx_ir::filter::PlayerRef>, t: &mut Text<'_>) -> Result<String, Refusal> {
    match decider {
        Some(who) if !crate::toggle::on("may-by-controller-decides") => {
            crate::routine::player(who, t)
        }
        _ => Ok("ctx.controller".to_string()),
    }
}
