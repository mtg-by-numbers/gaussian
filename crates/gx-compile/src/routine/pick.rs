//! `gx-compile::routine::pick`: `Effect::Pick`, objects picked out of a set by a player or at
//! random and kept for the instructions after it (CR 608.2c, 608.2d, 609.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | the objects offered | `SET_OP sP, sP, #0`; one `SET_ADD sP` for each (`mill_this_way::collect_into`) | 608.2c |
//! | a player picks | `CHOOSE_HAND rP, #0, rK` in the mode `AMONG`: one pick list over `sP`; the picks replace it | 608.2d, 609.3 |
//! | picked at random | `CHOOSE_RANDOM rP, #0, rK` in the mode `AMONG`: one draw for each pick, among those left | 608.2d, 701.9b |
//! | `rule` | `CHOOSE_HAND`'s second operand (`choose_hand::rule`), a limit the game gives in a register | 608.2d |
//! | `pile` | the mode `PILE`: any number of them are one pile, `sR` the other; `routine::pile` has the choice | 700.3 |
//! | `also` | for each: its objects into `sN` without the picks (`#3`), the same pick over `sN`, and `SET_OP sP, sN, #2` | 608.2d |
//! | `share` | `Again`: `sN` keeps the picks; `Most`: each set without what can't be sacrificed ([`gives`]), and when `sN` has one object alone, the first pick is made without it if it leaves another ([`leave_one`]) | 608.2d, 609.3, 614.17b |
//! | `rest` | `SET_OP sR, sP, #2` before the pick and `#3` after it: what was offered and not picked | 608.2c |
//! | `each` | `SET_OP` empties `sK` (and `sR`); `FOR_EACH_SEAT rS`: the offered set for the seat in `rS` (`bound_count::set`), its pick, `SET_OP sK, sP, #2`; `NEXT` | 101.4, 608.2d |
//! | `each` with `rest` | after every pick, a second `FOR_EACH_SEAT` adds to `sR` what each seat has then, and `sK` is taken out of it | 608.2e, 608.2h |
//! | `votes` | each pick adds one to its object's number (`counters_on::shared::Numbers`) and `sK` is the objects with the greatest | 701.38a |
//! | a later read of `Moved(keep)` | the ops of a move's set (`mill_this_way::each_moved`): `FOR_EACH_IN`, `COUNT_SET` | 608.2c |
//!
//! `rK` is `CHOOSE_HAND`'s word: the seat, the least and the most, computed when the count is
//! (`discard::picked::counted`). Refused: a pick in a mana ability (`engine:pick in a mana
//! ability`) or in a batch, where a choice cannot wait, one in the body of a loop over
//! players (`engine:each player picks`, CR 101.4), and one whose number two branches share
//! ([`shared`]).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::counters_on::shared::Numbers;
use super::results::{self, Place, fact};
use super::{
    Compiled, Text, amount, bound_count, discard, emit_choose_hand_word, mill_this_way,
    pick_together, player, players, sacrifice, seats,
};
use crate::filter::Refusal;
use crate::toggle::on;
use gx_ir::effect::{Destination, Effect, KEPT, Pick, PickRule, Share};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Prop, Relation};
use gx_ir::library::{Chosen, Dest, Library, Turned};
use gx_ir::players::Seats;
use gx_ir::value::Value;
use gx_prog::filter::prop;
use gx_prog::op::choose_hand::{self, rule};

/// `SET_OP`'s codes of the union and of the difference of two sets.
const UNION: u8 = 2;
const DIFFERENCE: u8 = 3;

/// Whether `Moved(k)` names a set a [`Pick`] kept.
pub(super) fn kept(k: u8) -> bool {
    k >= KEPT
}

/// The operand of a `TAP` of `s` that says who taps it (CR 701.26a), empty for the ability's
/// controller: what another player picked among the permanents they control, they tap.
pub(super) fn tapper(s: &ObjSet, t: &Text<'_>) -> Result<String, Refusal> {
    let (ObjSet::Moved(k) | ObjSet::MovedWhere(k, _)) = s else {
        return Ok(String::new());
    };
    let picks = crate::walk::all(t.effects);
    let made = picks.iter().find_map(|e| match e {
        Effect::Pick(x) if x.keep == *k => Some(x),
        _ => None,
    });
    let Some(x) = made.filter(|x| x.by != PlayerRef::You && !x.at_random) else {
        return Ok(String::new());
    };
    let theirs = match x.by {
        PlayerRef::EventSubject => Relation::EventSubject,
        PlayerRef::Target(p) => Relation::TargetPlayer(p),
        _ => return Err("engine:tap by another player".into()),
    };
    let all_theirs = std::iter::once(&x.from).chain(&x.also).all(|set| {
        matches!(set, ObjSet::Zone { filter, .. } if asks(filter, &Filter::Controller(theirs)))
    });
    match all_theirs {
        true => Ok(format!(", #{}", gx_prog::op::TAPPED_BY_ITS_CONTROLLER)),
        false => Err("engine:tap by another player".into()),
    }
}

/// Bits for the cause operand of the move of `Moved(k)` into a library or a hand: every player sees which card it is
/// when the cards were revealed to them, or it was picked out of such cards (CR 701.20a, 401.2). Of several
/// that go together the engine tells nobody but their owner the order (401.4).
pub(super) fn shown(k: u8, d: Destination, t: &Text<'_>) -> u16 {
    let asks = matches!(
        d,
        Destination::Hand
            | Destination::LibraryTop
            | Destination::LibraryBottom
            | Destination::LibraryBottomRandom
            | Destination::LibraryFromTop(_)
            | Destination::LibraryBeneath(_)
    );
    if !asks {
        return 0;
    }
    u16::from(open(k, t.effects)) * gx_prog::op::SHOWN_MOVE
}

/// Whether every player saw the cards of `Moved(k)` before any instruction of the body `list` moves them:
/// the effect that made the set revealed them; or, for a set kept under an id, it was picked out of such
/// cards (or is what that pick left), or an instruction that no branch can skip reveals it first.
fn open(k: u8, list: &[Effect]) -> bool {
    if !kept(k) {
        let made = list.get(usize::from(k)).map(core::slice::from_ref);
        let made = crate::walk::all(made.unwrap_or(&[]));
        return made.iter().any(|e| reveals(e)) && !made.iter().any(|e| looks(e));
    }
    let picked = crate::walk::all(list).into_iter().find_map(|e| match e {
        Effect::Pick(x) if x.keep == k || x.rest == Some(k) => Some(x),
        _ => None,
    });
    picked.is_some_and(|x| out_of_shown(x, k, list)) || revealed(k, list)
}

/// Whether the pick `x`, a part of which is kept as `k`, is made among cards that every player saw.
fn out_of_shown(x: &Pick, k: u8, list: &[Effect]) -> bool {
    let seen = |s: &ObjSet| match s {
        ObjSet::Moved(i) | ObjSet::MovedWhere(i, _) => *i != k && open(*i, list),
        _ => false,
    };
    seen(&x.from) && x.also.iter().all(seen)
}

/// Whether an instruction of `list` itself, which no branch can skip, reveals `Moved(k)`, a set kept under an
/// id, before anything may move it.
fn revealed(k: u8, list: &[Effect]) -> bool {
    let named = |s: &ObjSet| matches!(s, ObjSet::Moved(i) if *i == k);
    let mut found = false;
    for e in list {
        match e {
            Effect::Reveal(s) if named(s) => return true,
            Effect::Kept(id, x) if matches!(&**x, Effect::Library(_)) => found = *id == k,
            Effect::Library(x) => match &**x {
                Library::RevealFound(_) if found => return true,
                Library::Search { .. }
                | Library::SearchUpTo { .. }
                | Library::SearchPair { .. } => {
                    found = false;
                }
                _ => {}
            },
            _ => {}
        }
        // It is moved, or a branch may move it, before it is shown.
        let moves = |e: &&Effect| match e {
            Effect::Move(ObjSet::Moved(i) | ObjSet::MovedWhere(i, _), _) => *i == k,
            _ => false,
        };
        if crate::walk::all(core::slice::from_ref(e)).iter().any(moves) {
            return false;
        }
    }
    false
}

/// Whether `Moved(k)` is one of two piles of which every player saw one alone, so that only the choice of a
/// pile says whether they know its cards (CR 700.3, 701.20a).
pub(super) fn one_pile_shown(k: u8, list: &[Effect]) -> bool {
    let cut = |e: &Effect| match e {
        Effect::Pick(x) if x.pile && (x.keep == k || x.rest == Some(k)) => {
            !out_of_shown(x, k, list) && revealed(x.keep, list)
        }
        _ => false,
    };
    kept(k) && crate::walk::all(list).into_iter().any(cut)
}

/// Whether `e` lets some player look at cards the others do not see.
fn looks(e: &Effect) -> bool {
    match e {
        Effect::LookAtTop { .. } => true,
        Effect::Library(x) => matches!(
            &**x,
            Library::Search { .. }
                | Library::SearchUpTo { .. }
                | Library::SearchPair { .. }
                | Library::LookArrange { .. }
                | Library::LookTake { .. }
                | Library::LookOther { .. }
                | Library::Hideaway { .. }
        ),
        _ => false,
    }
}

/// Whether `e` reveals to every player the cards a later `Moved` of it names (CR 701.20a).
fn reveals(e: &Effect) -> bool {
    match e {
        Effect::Reveal(_) => true,
        Effect::Library(x) => matches!(
            &**x,
            Library::RevealTops { .. }
                | Library::RevealMatching { .. }
                | Library::RevealAtRandom { .. }
        ),
        _ => false,
    }
}

/// Whether each object `f` passes passes `one` as well: `one` is `f` or a part of it.
fn asks(f: &Filter, one: &Filter) -> bool {
    f == one || matches!(f, Filter::AllOf(v) if v.iter().any(|f| asks(f, one)))
}

/// Whether a total over `Moved(k)` is a loop over its register: cards milled or revealed this way,
/// or picks.
pub(super) fn folds(k: u8, t: &Text<'_>) -> bool {
    kept(k)
        || results::facts(k, t) & fact::MILLED != 0
        || t.effects
            .get(usize::from(k))
            .is_some_and(super::look_back::reveals)
}

/// Whether [`line`] compiles `e`.
pub(super) fn takes(e: &Effect) -> bool {
    matches!(
        e,
        Effect::ChooseCardsTogether(_) | Effect::Pick(_) | Effect::ChoosePile(_)
    )
}

/// Compiles a pick into `t`: `Effect::Pick` (module docs), or the cards several players choose
/// together (`pick_together`), or the choice of one of two piles (`pile`).
pub(super) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ChooseCardsTogether(picks) => pick_together::line(picks, c, t),
        Effect::Pick(x) => kept_set(x, c, t),
        Effect::ChoosePile(x) => super::pile::line(x, c, t),
        _ => Ok(()),
    }
}

/// Compiles `Effect::Pick(x)`.
fn kept_set(x: &Pick, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:pick in a mana ability".into());
    }
    // CR 101.4, 608.2e: the picks of every player are made before anything is done with them, and
    // the body of a loop over players would use one player's before the next has picked.
    if x.votes && (x.each.is_none() || x.rest.is_some()) {
        return Err("engine:votes for objects".into());
    }
    if !t.bound.is_empty() {
        return Err("engine:each player picks".into());
    }
    if t.batched {
        return Err("engine:pick in a batch".into());
    }
    if shared(x, t) {
        return Err("engine:pick in two branches".into());
    }
    // CR 608.2h, 707.2: picking one object of a trigger's event group keeps departed members
    // (by slot) and recovers the chosen member's exact event-time `ObjRef` (with its old
    // incarnation for LKI) into a pinned scalar register, when what the body does with it is
    // read it (a copy of the card). An instruction that acts on the picked card itself moves or
    // changes it and needs it still there (CR 608.2b, 608.2d, 400.7), so that pick offers only
    // the live members.
    let group = matches!(x.from, ObjSet::EventGroup | ObjSet::EventGroupWhere(_));
    if group
        && matches!(x.n, Some(gx_ir::value::Value::Fixed(1)))
        && x.each.is_none()
        && x.rest.is_none()
        && x.also.is_empty()
        && !x.pile
        && !x.votes
        && (!super::targets::acts_on_kept(t.effects, x.keep)
            || crate::toggle::on("event-group-pick-kept-when-acted"))
    {
        let reg = event_group_one(x, c, t)?;
        results::leave(t, usize::from(x.keep), Place::Card(reg));
        return Ok(());
    }
    c.picks_group |= matches!(x.from, ObjSet::EventGroup);
    let enter = one_instruction_put(x, t.effects);
    let (set, rest) = match x.each {
        Some(seats) => by_each(x, seats, enter, c, t)?,
        None => {
            let set = empty(t)?;
            let rest = offered(x, &x.from, (set, enter, &|mode| mode), None, c, t)?;
            (set, rest)
        }
    };
    // CR 700.3: which objects are the chosen pile is known once it is chosen (`pile::line`).
    if !x.pile {
        results::capture_at(usize::from(x.keep), set, true, t)?;
    }
    results::leave(t, usize::from(x.keep), Place::Set(set));
    if let Some((id, r)) = x.rest.zip(rest) {
        results::leave(t, usize::from(id), Place::Set(r));
    }
    Ok(())
}

/// Puts into the set `set` the members of the event group that the pick `x` offers, each with the
/// code `add` of `SET_ADD`. CR 400.7, 608.2d: "a creature card from among them" is asked of the card
/// where it is now, not of the permanent the event moved: the members still there are gathered
/// first, then tested.
fn offer_group(
    x: &Pick,
    (set, add): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (from, test) = match &x.from {
        ObjSet::EventGroupWhere(f) if x.up_to => (&ObjSet::EventGroup, Some(f)),
        from => (from, None),
    };
    let all = if test.is_some() { empty(t)? } else { set };
    super::each_obj(from, true, false, t, c, |o| {
        format!("SET_ADD s{all}, {o}, #{add}")
    })?;
    let Some(f) = test else { return Ok(()) };
    mill_this_way::each_in(all, Some(f), false, c, t, |o, lines| {
        lines.push(format!("SET_ADD s{set}, {o}, #0"));
    })
}

/// Picks one member of a trigger's event group (`ObjSet::EventGroup`), keeping departed members by
/// slot (`SET_ADD` code 2) and recovering the chosen member's exact event-time `ObjRef` (with its
/// old incarnation for last-known-information reads, CR 608.2h, 707.2) into a pinned scalar
/// register.
fn event_group_one(x: &Pick, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let out = t.reg()?;
    let mark = t.next;
    let set = empty(t)?;
    // CR 608.2c, 608.2h, 707.2: "a card from among them" (an optional pick) chooses an object that
    // is still there, or the look-back member the event moved to its public zone, while "one of
    // them" copied by a mandatory pick keeps a departed member for its last known information.
    // Scoped wrong compile (CR 608.2h): only live members of the event group are offered.
    let add_code = if x.up_to || crate::toggle::on("event-group-pick-live-only") {
        3
    } else {
        2
    };
    offer_group(x, (set, add_code), c, t)?;
    t.release(mark, c);
    let one = t.reg()?;
    t.lines.push(format!("COUNT_SET r{one}, s{set}, #0"));
    // CR 608.2d: an optional pick must be asked even with one candidate, so the player may
    // decline; a mandatory pick of the one candidate takes it unasked.
    let skip_choose = if x.up_to {
        None
    } else {
        t.lines.push(format!("EQ r{one}, r{one}, #1"));
        Some(t.pc())
    };
    if skip_choose.is_some() {
        t.lines.push(String::new());
    }
    let rule = rule_of(x, c, t)?;
    let k = word(x, false, &|mode| mode, c, t)?;
    let op = if x.at_random {
        "CHOOSE_RANDOM"
    } else {
        "CHOOSE_HAND"
    };
    t.lines.push(format!("{op} r{set}, #{rule}, r{k}"));
    let after_choose = t.pc();
    if let Some(at) = skip_choose
        && let Some(l) = t.lines.get_mut(at)
    {
        *l = format!("JUMP_IF r{one}, #{after_choose}");
    }
    t.release(mark, c);
    t.lines.push(format!("LOAD r{out}, #0"));
    let (picked, member, diff, aligned) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    let head_in = t.pc();
    t.lines.push(String::new());
    let group = super::event_group_filter_ref(c);
    let head_ev = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("SUB r{diff}, r{picked}, r{member}"));
    t.lines.push(format!("DIV r{aligned}, r{diff}, #256"));
    t.lines.push(format!("DIV r{aligned}, r{aligned}, #256"));
    t.lines.push(format!("MUL r{aligned}, r{aligned}, #256"));
    t.lines.push(format!("MUL r{aligned}, r{aligned}, #256"));
    t.lines.push(format!("EQ r{aligned}, r{diff}, r{aligned}"));
    let next_ev = t.pc() + 3;
    t.lines.push(format!("JUMP_IF_NOT r{aligned}, #{next_ev}"));
    t.lines.push(format!("LOAD r{out}, r{member}"));
    let jump_done = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("NEXT #{head_ev}"));
    let done = t.pc();
    if let Some(l) = t.lines.get_mut(head_in) {
        *l = format!("FOR_EACH_IN r{picked}, s{set}, #{done}");
    }
    if let Some(l) = t.lines.get_mut(head_ev) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{done}");
    }
    if let Some(l) = t.lines.get_mut(jump_done) {
        *l = format!("JUMP #{done}");
    }
    t.release(mark, c);
    Ok(out)
}

/// A set register no line names yet, emptied.
pub(super) fn empty(t: &mut Text<'_>) -> Result<u8, Refusal> {
    let set = sacrifice::free_set(t, "pick")?;
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    Ok(set)
}

/// The pick `x` made once for each seat (CR 101.4, 608.2d): the register of everybody's picks, and of
/// what was offered to anybody and picked by nobody when a later instruction reads it.
fn by_each(
    x: &Pick,
    (loops, k): (Seats, u8),
    enter: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u8, Option<u8>), Refusal> {
    let all = empty(t)?;
    let rest = x.rest.map(|_| empty(t)).transpose()?;
    let (set, votes) = if x.votes {
        (all, Some(Numbers::votes(t)?))
    } else {
        (empty(t)?, None)
    };
    // CR 101.4, 800.4a: who left while others chose puts no counter on a pick that is its owner's again.
    let lent = super::counter::put_by_each(&ObjSet::Moved(x.keep), t);
    let lent = lent.map(|_| empty(t)).transpose()?;
    let mark = t.next;
    let who = seats::kept(seats::code(loops), t)?;
    let s = t.reg()?;
    let head = players::open(t);
    t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
    let theirs = |set: &ObjSet| bound_count::set(set, k, s);
    let one = Pick {
        rest: None,
        also: x.also.iter().map(theirs).collect(),
        ..x.clone()
    };
    t.bound.push((k, s));
    let from = theirs(&x.from);
    // CR 608.2c: "the rest" is of what the whole names, the objects offered when it names nothing.
    // Wrong compile (scenario mutant `RestOfTheKindsAlone`): the objects of the kinds alone.
    let whole = x
        .whole
        .as_ref()
        .filter(|_| !on("rest-of-the-kinds-alone"))
        .map(theirs);
    let whole = whole.as_ref().unwrap_or(&from);
    // Wrong compile (scenario mutant `EachPickRestBeforeTheChoices`): what was there when the
    // player was asked, not what is there after every choice.
    let early = on("each-pick-rest-before-the-choices");
    if let Some(r) = rest.filter(|_| early) {
        add_theirs(whole, r, c, t)?;
    }
    let told = |mode| match &votes {
        Some(votes) => votes.told(mode),
        None => choose_hand::after(mode, all),
    };
    let done = match &votes {
        Some(votes) => players::votes::each((s, Some(set)), c, t, |c, t| {
            t.lines.push(format!("SET_OP s{set}, s{set}, #0"));
            offered(&one, &from, (set, enter, &told), Some(all), c, t)?;
            votes.vote(set, c, t)
        }),
        None => offered(&one, &from, (set, enter, &told), Some(all), c, t).map(|_| ()),
    };
    t.bound.pop();
    done?;
    if votes.is_none() {
        // Wrong compile (scenario mutant `EachPickKeepsTheLast`): only the last player's pick is kept.
        if on("each-pick-keeps-the-last") {
            t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
        }
        t.lines.push(format!("SET_OP s{all}, s{set}, #{UNION}"));
    }
    if let Some(lent) = lent {
        by_owner(set, ("JUMP_IF", lent, 0), c, t)?;
    }
    players::close(head, |end| format!("FOR_EACH_SEAT r{s}, {who}, #{end}"), t);
    // Wrong compile (scenario mutant `LeaversPickIsKept`): who is there puts the counter of who left.
    if let Some(lent) = lent.filter(|_| !on("leavers-pick-is-kept")) {
        by_owner(lent, ("JUMP_IF_NOT", all, 1), c, t)?;
    }
    if let Some(r) = rest.filter(|_| !early) {
        rest_after((who, s, k), (whole, r), c, t)?;
    }
    t.release(mark, c);
    if let Some(votes) = &votes {
        votes.most_votes(all, c, t)?;
    }
    if let Some(r) = rest {
        apart(x, r, all, t);
    }
    Ok((all, rest))
}

/// Adds to the set register `to` (`how` 0), or takes out of it (1), the objects of `of` on which `skip` does not jump:
/// it is told whether the owner controls the object.
fn by_owner(
    of: u8,
    (skip, to, how): (&str, u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let (own, ctl) = (t.reg()?, t.reg()?);
    mill_this_way::each_in(of, None, false, c, t, |o, lines| {
        lines.push(format!("GET r{own}, {o}, #{}", prop::OWNER));
        lines.push(format!("GET r{ctl}, {o}, #{}", prop::CONTROLLER));
        lines.push(format!("EQ r{own}, r{own}, r{ctl}"));
        lines.push(format!("{skip} r{own}, #{}", lines.len() + 2));
        lines.push(format!("SET_ADD s{to}, {o}, #{how}"));
    })?;
    t.release(mark, c);
    Ok(())
}

/// A second loop over the seats of `who`, binding `k` to the register `s`, that adds to `r` what
/// `whole` names for each: "the rest" is what is there when it is acted on, after every choice, for
/// a player may leave while the choices are made and a permanent come back (CR 608.2e, 608.2h,
/// 610.3c).
fn rest_after(
    (who, s, k): (String, u8, u8),
    (whole, r): (&ObjSet, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let head = players::open(t);
    t.bound.push((k, s));
    let done = add_theirs(whole, r, c, t);
    t.bound.pop();
    players::close(head, |end| format!("FOR_EACH_SEAT r{s}, {who}, #{end}"), t);
    done
}

/// Adds to the set register `r` what `of` names for the seat of a loop over seats.
fn add_theirs(of: &ObjSet, r: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant `EachPickRestOfTheLast`): what the players before left goes.
    if on("each-pick-rest-of-the-last") {
        t.lines.push(format!("SET_OP s{r}, s{r}, #0"));
    }
    mill_this_way::collect_into(of, r, c, t)?;
    c.regs = c.regs.max(t.next);
    Ok(())
}

/// The objects of `from` in the empty register `set`, replaced by the picks of `x` among them; the
/// register of what was not picked, when `x` keeps it. `told` adds to the mode of the question where the
/// picks or votes of the players before are, which a later one knows of (CR 101.4b).
fn offered(
    x: &Pick,
    from: &ObjSet,
    (set, enter, told): (u8, bool, &dyn Fn(u8) -> u8),
    picked: Option<u8>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<Option<u8>, Refusal> {
    let mark = t.next;
    mill_this_way::collect_into(from, set, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    drop_picked(x, set, picked, t);
    let rest = match x.rest {
        Some(_) => {
            let r = empty(t)?;
            match &x.whole {
                Some(whole) => {
                    mill_this_way::collect_into(whole, r, c, t)?;
                    c.regs = c.regs.max(t.next);
                    t.next = mark;
                }
                None => t.lines.push(format!("SET_OP s{r}, s{set}, #{UNION}")),
            }
            Some(r)
        }
        None => None,
    };
    if x.share == Share::Most {
        leave_one(x, from, set, c, t)?;
    }
    let rule = rule_of(x, c, t)?;
    let k = word(x, enter, told, c, t)?;
    let word = t.next;
    let op = if x.at_random {
        "CHOOSE_RANDOM"
    } else {
        "CHOOSE_HAND"
    };
    if x.share == Share::Most {
        gives(set, t);
    }
    t.lines.push(format!("{op} r{set}, #{rule}, r{k}"));
    if let Some((first, more)) = x.also.split_first() {
        // CR 608.2d: each object fills one place, so what is picked is offered no more, unless
        // it may be chosen for each kind it is of.
        let next = sacrifice::free_set(t, "pick")?;
        for from in std::iter::once(first).chain(more) {
            t.lines.push(format!("SET_OP s{next}, s{next}, #0"));
            mill_this_way::collect_into(from, next, c, t)?;
            c.regs = c.regs.max(t.next);
            t.next = word;
            if x.share != Share::Again {
                left_over(next, set, t);
            }
            if x.share == Share::Most {
                gives(next, t);
            }
            t.lines.push(format!("{op} r{next}, #0, r{k}"));
            // Scoped wrong compile (CR 608.2d): the later pick takes the place of the one before it.
            let op = if crate::toggle::on("two-kinds-move-one") {
                1
            } else {
                UNION
            };
            t.lines.push(format!("SET_OP s{set}, s{next}, #{op}"));
        }
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    if let Some(r) = rest {
        apart(x, r, set, t);
    }
    Ok(rest)
}

/// Of the objects `set` of the first of two kinds, takes away the only object of the second kind, when
/// that leaves one: an object of each kind is given up where that can be done (CR 609.3).
fn leave_one(
    x: &Pick,
    from: &ObjSet,
    set: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let [second] = &x.also[..] else {
        return Err("engine:pick of the most of several kinds".into());
    };
    // Wrong compile (scenario mutant): any object of the first kind may be picked.
    if on("kinds-given-up-may-be-one") {
        return Ok(());
    }
    let mark = t.next;
    let other = empty(t)?;
    mill_this_way::collect_into(second, other, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let n = t.reg()?;
    gives(set, t);
    gives(other, t);
    t.lines.push(format!("COUNT_SET r{n}, s{other}, #0"));
    t.lines.push(format!("EQ r{n}, r{n}, #1"));
    let several = super::flow::hole(t);
    left_over(set, other, t);
    t.lines.push(format!("COUNT_SET r{n}, s{set}, #0"));
    let left = super::flow::hole(t);
    c.regs = c.regs.max(t.next);
    t.next = mark;
    mill_this_way::collect_into(from, set, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let end = t.pc();
    super::flow::fill(t, several, format!("JUMP_IF_NOT r{n}, #{end}"));
    super::flow::fill(t, left, format!("JUMP_IF r{n}, #{end}"));
    Ok(())
}

/// Takes out of set register `s` what can't be sacrificed (`gx-core::exec::sets::set_op::GIVES`; CR 608.2d, 614.17b).
/// The pick that follows stands right behind it, and is not read ahead to its move.
fn gives(s: u8, t: &mut Text<'_>) {
    t.lines
        .push(format!("SET_OP s{s}, s{s}, #{}", super::attach::GIVES));
}

/// The offered objects `r` without the picks `set` of `x` (CR 700.3a).
fn apart(x: &Pick, r: u8, set: u8, t: &mut Text<'_>) {
    // Wrong compile (scenario mutant `PilesOverlap`): both piles hold every object.
    if x.pile && on("piles-overlap") {
        return t.lines.push(format!("SET_OP s{set}, s{r}, #1"));
    }
    left_over(r, set, t);
}

/// Whether the set offered, or the set kept, has the number of a set already recorded: the
/// effects of both branches of a condition take the number of the effect that holds them, and a
/// read by number finds the first, which the branch not taken leaves empty (CR 608.2c).
fn shared(x: &Pick, t: &Text<'_>) -> bool {
    let offered =
        results::read(&x.from).is_some_and(|r| results::set_count(usize::from(r.k), t) > 1);
    offered || results::has_set(usize::from(x.keep), t)
}

/// Takes the picks `set` out of the offered objects in `r`.
pub(super) fn left_over(r: u8, set: u8, t: &mut Text<'_>) {
    t.lines.push(format!("SET_OP s{r}, s{set}, #{DIFFERENCE}"));
}

/// Remove from the offered set `set` the cards picked before (`picked`), for a pick that must be of
/// an object not picked before (CR 608.2d). Wrong compile (`unpicked-not-dropped`): dropped none.
fn drop_picked(x: &Pick, set: u8, picked: Option<u8>, t: &mut Text<'_>) {
    if x.rule == Some(PickRule::Unpicked)
        && let Some(all) = picked
        && !crate::toggle::on("unpicked-not-dropped")
    {
        left_over(set, all, t);
    }
}

/// `CHOOSE_HAND`'s second operand: what the picks have in common or add up to (CR 608.2d).
fn rule_of(x: &Pick, c: &mut Compiled, t: &mut Text<'_>) -> Result<u16, Refusal> {
    let Some(r) = &x.rule else { return Ok(0) };
    if !x.also.is_empty() || x.at_random {
        return Err("engine:pick rule over several picks".into());
    }
    let of = |p: Prop, power: u16, value: u16| match p {
        Prop::Power => Ok(power),
        Prop::ManaValue => Ok(value),
        _ => Err(Refusal::from("engine:pick rule property")),
    };
    // One card of two names shuts out two others, and one of a high value two of low ones: with a
    // least number, a list could be begun that ends too short. One power shuts out only its equals.
    if !(x.up_to || x.n.is_none() || matches!(r, PickRule::Different(_) | PickRule::Unpicked)) {
        return Err("engine:pick rule with a least number".into());
    }
    Ok(match r {
        PickRule::DifferentNames => rule::DIFFERENT_NAME,
        PickRule::OneOfEachCardType => rule::EACH_CARD_TYPE,
        PickRule::OneOfEachPermanentType => rule::pack(rule::EACH_CARD_TYPE, 1),
        PickRule::Different(p) => of(*p, rule::DIFFERENT_POWER, rule::DIFFERENT_MANA_VALUE)?,
        PickRule::Unpicked => 0,
        PickRule::TotalAtMost(p, n) => {
            let kind = of(*p, rule::TOTAL_POWER, rule::TOTAL_MANA_VALUE)?;
            match n {
                Value::Fixed(n) => rule::pack(kind, *n),
                n => {
                    let (n, r) = (amount(n, c, t)?, t.reg()?);
                    t.lines.push(format!("MAX r{r}, {n}, #0"));
                    rule::pack(kind, i32::from(r)) | rule::REG
                }
            }
        }
    })
}

/// Whether `x` and the battlefield put immediately after it in `list` are one instruction putting
/// the picked cards onto the battlefield (CR 608.2d, 101.2, 614.17), rather than separate
/// "choose ... then put" instructions (CR 608.2c).
fn one_instruction_put(x: &Pick, list: &[Effect]) -> bool {
    if x.pile || x.votes || x.at_random {
        return false;
    }
    let is_pick = |e: &Effect| match e {
        Effect::Pick(p) => p.keep == x.keep,
        Effect::Kept(_, inner) => matches!(&**inner, Effect::Pick(p) if p.keep == x.keep),
        _ => false,
    };
    let Some(next) = crate::walk::next_after(list, &is_pick) else {
        return false;
    };
    let next = match next {
        Effect::Kept(_, inner) => inner,
        e => e,
    };
    put_of_kept(x, next)
}

/// Whether `next` puts the cards kept by `x` directly onto the battlefield under the chooser's
/// control (or each owner's, for a per-seat pick).
pub(super) fn put_of_kept(x: &Pick, next: &Effect) -> bool {
    let owner_each = super::put_counter::OWNER_EACH;
    let same_ctl = |ctl: &PlayerRef| match x.each {
        Some((_, b)) => {
            x.by == PlayerRef::Bound(b) && (*ctl == PlayerRef::Bound(b) || *ctl == owner_each)
        }
        None => x.up_to && (x.by == *ctl || (x.by == PlayerRef::You && *ctl == owner_each)),
    };
    match next {
        Effect::Library(lib) => library_put_of_kept(x, lib, &same_ctl),
        Effect::PutOntoBattlefieldWithCounters {
            set: ObjSet::Moved(k),
            controller,
            ..
        }
        | Effect::PutAttached {
            set: ObjSet::Moved(k),
            controller,
            ..
        } if *k == x.keep => same_ctl(controller),
        Effect::PutWithCounter {
            set: ObjSet::Moved(k),
            ..
        } if *k == x.keep => same_ctl(&owner_each),
        _ => false,
    }
}

/// [`put_of_kept`] for `Library::Put` and `Library::PutAttacking`.
fn library_put_of_kept(x: &Pick, lib: &Library, same_ctl: &dyn Fn(&PlayerRef) -> bool) -> bool {
    match lib {
        Library::Put {
            from: Chosen::Set(ObjSet::Moved(k)),
            to,
            controller,
            ..
        } if *k == x.keep => {
            if let Some((_, b)) = x.each {
                return x.by == PlayerRef::Bound(b) && *to == Dest::BattlefieldUnderOwner;
            }
            match to {
                Dest::BattlefieldTurned(Turned::FaceDown(_)) => x.by == *controller,
                Dest::Battlefield | Dest::BattlefieldTurned(_) | Dest::BattlefieldAttacking => {
                    x.up_to && x.by == *controller
                }
                Dest::BattlefieldUnderOwner => x.up_to && x.by == PlayerRef::You,
                _ => false,
            }
        }
        Library::PutAttacking {
            from: Chosen::Set(ObjSet::Moved(k)),
            controller,
            ..
        } if *k == x.keep => same_ctl(controller),
        _ => false,
    }
}

/// The register of the pick's seat word.
fn word(
    x: &Pick,
    enter: bool,
    told: &dyn Fn(u8) -> u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    // Test-only wrong compile (CR 608.2d): fewer may be picked, or may not.
    let forced = on("split-found-choice-skipped");
    let up_to = !forced && x.up_to != on("pick-up-to-swapped");
    let enter_bit = if enter { choose_hand::ENTER } else { 0 };
    let (least, most) = match &x.n {
        None if forced => (u8::MAX, u8::MAX),
        // Wrong compile (scenario mutant `PileNeedsAnObject`, CR 700.3d): a pile may not be empty.
        None => (u8::from(x.pile && on("pile-needs-an-object")), u8::MAX),
        Some(Value::Fixed(n)) => {
            let n = u8::try_from(*n)
                .ok()
                .filter(|&n| n < u8::MAX)
                .ok_or("engine:pick count")?;
            (if up_to { 0 } else { n }, n)
        }
        Some(n) => {
            return discard::picked::counted(
                (n, up_to),
                &x.by,
                told(choose_hand::AMONG | enter_bit),
                c,
                t,
            );
        }
    };
    // Wrong compile (scenario mutant `PilesYouSeparate`, CR 700.3): the controller separates them.
    let seat = if x.pile && on("piles-you-separate") {
        "ctx.controller".to_owned()
    } else {
        player(&x.by, t)?
    };
    let k = t.reg()?;
    let mode = if x.pile {
        choose_hand::PILE
    } else {
        choose_hand::AMONG | enter_bit
    };
    emit_choose_hand_word(k, &seat, least, most, told(mode), c, t);
    Ok(k)
}
