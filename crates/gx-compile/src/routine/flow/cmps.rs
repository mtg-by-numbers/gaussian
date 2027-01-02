//! `gx-compile::routine::flow::cmps`: the comparison helpers of the
//! trigger-row fold (swap, negate, the filter `cmp` code) and the refusal of
//! an intervening "if" the row cannot test (CR 603.4), the monarch's row test,
//! and the resolution re-test at the head of the routine (CR 608.2a).

use crate::filter::Refusal;
use gx_ir::filter::{Filter, ObjRef, SeatDesignation};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::cmp;

/// `cmp` with its operands swapped (`a < b` is `b > a`).
pub(super) fn swap(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Gt,
        Cmp::Le => Cmp::Ge,
        Cmp::Gt => Cmp::Lt,
        Cmp::Ge => Cmp::Le,
        x => x,
    }
}

/// The negation of `cmp` (`a < b` fails exactly when `a >= b`).
pub(super) fn negate(c: Cmp) -> Cmp {
    match c {
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
    }
}

/// The refusal for an intervening "if" of kind `k` the row cannot test.
pub(super) fn refuse<T>(k: &C) -> Result<T, Refusal> {
    let name = match k {
        C::Compare(..) => "Compare",
        C::Is(..) => "Is",
        C::Not(_) => "Not",
        C::All(_) => "All",
        C::Any(_) => "Any",
        C::OnEvent(_) => "OnEvent",
        C::Paid(_) => "Paid",
        C::Kicked => "Kicked",
        C::KickedWith(_) => "KickedWith",
        C::GiftPromised => "GiftPromised",
        C::OpponentHasMore(_) => "OpponentHasMore",
        C::Leads(..) => "Leads",
        C::Holds(SeatDesignation::Monarch, _) => "Monarch",
        C::Holds(SeatDesignation::Initiative, _) => "Initiative",
        C::Holds(SeatDesignation::CitysBlessing, _) => "CitysBlessing",
        C::Holds(SeatDesignation::EnduringStory, _) => "EnduringStory",
        C::LibrarySearched => "LibrarySearched",
        C::Can(_) => "Can",
        C::Kept(_) => "Kept",
        C::SomePlayer(_) => "SomePlayer",
        C::HighestAmong(..) => "HighestAmong",
        C::SubjectHadCounters => "SubjectHadCounters",
        C::SubjectCounters(..) => "SubjectCounters",
        C::EventSubjectIs(_) => "EventSubjectIs",
        C::DuringStep(_) => "DuringStep",
        C::DuringCombat => "DuringCombat",
        C::FirstTurns(_) => "FirstTurns",
        C::During(..) => "During",
        C::ActivePlayerIs(_) => "ActivePlayerIs",
        C::SamePlayer(..) => "SamePlayer",
        C::OpponentHistory(..) => "OpponentHistory",
        C::OpponentCounters(..) => "OpponentCounters",
        C::OpponentCount(..) => "OpponentCount",
        C::EchoDue => "EchoDue",
        C::AltCostPaid(_) => "AltCostPaid",
        C::SourceCast(_) => "SourceCast",
        C::SourceCastByYou(_) => "SourceCastByYou",
        C::SpellCastFrom(_) => "SpellCastFrom",
        C::SpellCastFromCaster(_) => "SpellCastFromCaster",
        C::Caused(..) => "Caused",
        C::FirstStepDraw => "FirstStepDraw",
        C::Crafting => "Crafting",
        C::PlayerAttackedYou { .. } => "PlayerAttackedYou",
        C::Renowned => "Renowned",
        C::DefenderHasMostLife => "DefenderHasMostLife",
        C::DefenderCount(..) => "DefenderCount",
        C::MaxSpeed(_) => "MaxSpeed",
        C::AttacksEnchanted(_) => "AttacksEnchanted",
        C::DayNight(_) => "DayNight",
        C::FlipWon => "FlipWon",
        C::FlipWonBy(_) => "FlipWonBy",
        C::TributeNotPaid => "TributeNotPaid",
        C::DeclaredAttacker => "DeclaredAttacker",
        C::Prime(_) => "Prime",
        C::SorceryTime(_) => "SorceryTime",
    };
    Err(format!("engine:intervening if {name}"))
}

/// The refusal of a condition no routine op reads yet (the subject's counters
/// as it last existed: only the trigger row tests them).
pub(super) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:condition not built".into())
}

/// The `gx_prog::filter::cmp` code of `c`.
pub(super) fn code(c: Cmp) -> u8 {
    match c {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}

/// The designation of one holder that `k` says player `who` has (CR 726.3, 727.3).
fn one_holder(k: &C, who: gx_ir::filter::PlayerRef) -> Option<SeatDesignation> {
    match k {
        C::Holds(d @ (SeatDesignation::Monarch | SeatDesignation::Initiative), p) => {
            (*p == who).then_some(*d)
        }
        _ => None,
    }
}

/// Whose monarchy or initiative `k` asks (`gx_prog::spell::cond::monarch`), and whether it must not
/// be: "if there is no monarch", "if an opponent is the monarch" (CR 726.2, 727.2).
fn monarchs(k: &C) -> Option<(i16, bool)> {
    use gx_ir::{arith::Expr, filter::PlayerRef, players::Seats, value::Value};
    use gx_prog::spell::cond::monarch;
    let who = |w: &gx_ir::players::Who| {
        let d = one_holder(&w.cond, PlayerRef::Bound(w.binding))?;
        Some(match w.seats {
            Seats::All | Seats::AllFromYou | Seats::Voters => monarch::of(monarch::ANY, d as u8),
            Seats::Opponents | Seats::OpponentsFromYou => monarch::of(monarch::OPPONENT, d as u8),
        })
    };
    match k {
        C::Holds(..) => {
            one_holder(k, PlayerRef::You).map(|d| (monarch::of(monarch::YOU, d as u8), false))
        }
        C::SomePlayer(w) => who(w).map(|v| (v, false)),
        C::Not(x) => monarchs(x).map(|(v, not)| (v, !not)),
        C::Compare(Value::Expr(e), Cmp::Eq, Value::Fixed(0)) => match &**e {
            Expr::PlayersWho(w) => who(w).map(|v| (v, true)),
            _ => None,
        },
        _ => None,
    }
}

/// The row of "if it's one of your first N turns of the game", and of its "unless" (CR 500.1, 102.1).
fn first_turns(k: &C) -> Option<gx_prog::spell::Cond> {
    let (n, how) = match k {
        C::FirstTurns(n) => (*n, Cmp::Eq),
        C::Not(x) => match **x {
            C::FirstTurns(n) => (n, Cmp::Ne),
            _ => return None,
        },
        _ => return None,
    };
    Some(gx_prog::spell::Cond {
        kind: gx_prog::spell::cond::FIRST_TURNS,
        cmp: code(how),
        value: n.into(),
        ..gx_prog::spell::Cond::NONE
    })
}

/// The row of "except the first one they draw in each of their draw steps", and of that one alone
/// (CR 504.1, 603.2); and that of "while you're activating a craft ability", whatever the event is
/// (CR 602.2, 702.167a).
fn as_it_occurs(k: &C, on: Option<gx_prog::spell::On>) -> Option<gx_prog::spell::Cond> {
    if *k == C::Crafting {
        return Some(gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::CRAFTING,
            ..gx_prog::spell::Cond::NONE
        });
    }
    let how = match k {
        _ if on != Some(gx_prog::spell::On::Draw) => return None,
        C::FirstStepDraw => Cmp::Ne,
        C::Not(x) if **x == C::FirstStepDraw => Cmp::Eq,
        _ => return None,
    };
    Some(gx_prog::spell::Cond {
        kind: gx_prog::spell::cond::LATER_DRAW,
        cmp: code(how),
        ..gx_prog::spell::Cond::NONE
    })
}

/// The row test of "if you're the monarch" (CR 603.4, 726.2): `cond::MONARCH`,
/// the designation bit of the players [`monarchs`] names, read when the event occurs; the routine
/// reads it again on resolution with a `GET` of `prop::MONARCH`. Another
/// player's monarchy refuses `engine:intervening if Monarch other`; the city's
/// blessing is read alike (`cond::CITYS_BLESSING`, CR 702.131d); raid is
/// the raid lane's row (`m1p_raid::row`); `None` for any other condition.
pub(super) fn monarch(k: &C) -> Result<Option<gx_prog::spell::Cond>, Refusal> {
    if let Some(row) = first_turns(k) {
        return Ok(Some(row));
    }
    if let Some((value, not)) = monarchs(k) {
        return Ok(Some(gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::MONARCH,
            cmp: u8::from(not),
            value,
            ..gx_prog::spell::Cond::NONE
        }));
    }
    match k {
        C::Holds(d @ (SeatDesignation::Monarch | SeatDesignation::Initiative), _) => {
            Err(format!("engine:intervening if {d:?} other"))
        }
        // CR 702.131d, 603.4: the same test of the city's blessing.
        C::Holds(SeatDesignation::CitysBlessing, gx_ir::filter::PlayerRef::You) => {
            Ok(Some(gx_prog::spell::Cond {
                kind: gx_prog::spell::cond::CITYS_BLESSING,
                ..gx_prog::spell::Cond::NONE
            }))
        }
        // CR 506.1: during the combat phase.
        C::DuringCombat => Ok(Some(gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::DURING_COMBAT,
            ..gx_prog::spell::Cond::NONE
        })),
        // CR 508.1, 508.4: "if you attacked this turn", the raid lane's row.
        _ => super::super::m1p::raid::row(k),
    }
}

/// The row tests built before the fold: the monarch's ([`monarch`]) and the
/// count of one kind of counter on the subject as it last existed
/// (`cond::SUBJECT_COUNTERS`, CR 603.10a, 603.4, 122.1), which only a
/// look-back event of the subject's own move may carry
/// (`engine:intervening if SubjectCounters`); `None` for any other condition.
pub(super) fn early(
    k: &C,
    on: Option<gx_prog::spell::On>,
    st: &crate::filter::Subtypes,
) -> Result<Option<gx_prog::spell::Cond>, Refusal> {
    // CR 601.2a, 603.2, 108.3: the zone the event's spell was cast from
    // (optionally requiring the caster to own the card, and/or negated).
    if let C::OnEvent(x) = k
        && let Some(cond) = super::row::cast::event_row_of(x).or_else(|| as_it_occurs(x, on))
    {
        return Ok(Some(cond));
    }
    let moved = super::super::players::greatest_moved(k, on, st)?;
    if let Some(cond) = moved.or(super::row::defended(k, on)?) {
        return Ok(Some(cond));
    }
    if let C::OnEvent(x) = k
        && let C::Caused(by, f) = &**x
    {
        return super::row::caused(*by, f.as_deref(), on, st).map(Some);
    }
    // CR 603.2, 726.2: "while you're the monarch" is a condition of the event
    // itself: the monarch row test, with no re-test on resolution.
    if let C::OnEvent(x) = k
        && matches!(
            &**x,
            C::Holds(SeatDesignation::Monarch | SeatDesignation::Initiative, _)
        )
    {
        return monarch(x);
    }
    // CR 701.54a, 701.54d: which creature was chosen as the Ring tempted the player. It is the
    // Ring-bearer as the trigger's event occurs, and what was chosen does not change later.
    if let C::OnEvent(x) = k
        && let C::Is(ObjRef::RingBearer, Filter::AllOf(tests)) = &**x
        && let [
            Filter::Type(gx_ir::filter::CardType::Creature),
            Filter::Not(other),
        ] = &tests[..]
        && **other == Filter::SameObject(ObjRef::Source)
    {
        return match on {
            Some(gx_prog::spell::On::RingTempts) => Ok(Some(gx_prog::spell::Cond {
                kind: gx_prog::spell::cond::RING_BEARER,
                value: 1,
                ..gx_prog::spell::Cond::NONE
            })),
            _ => refuse(k),
        };
    }
    // CR 603.4, 603.7c: "if any of those cards remain exiled", asked of what the trigger holds.
    if on.is_some()
        && let C::Compare(Value::Count(set), op, Value::Fixed(n)) = k
        && **set == gx_ir::filter::ObjSet::Held
    {
        return match (op, n) {
            (Cmp::Gt, 0) | (Cmp::Ge, 1) => Ok(Some(gx_prog::spell::Cond {
                kind: gx_prog::spell::cond::HOLDS,
                ..gx_prog::spell::Cond::NONE
            })),
            _ => refuse(k),
        };
    }
    let C::SubjectCounters(kind, op, n) = k else {
        // CR 603.4, 119.1, 700.5, 700.8a: the controller against each opponent, its party, its devotion.
        let row = if on.is_some() {
            super::row::standing::row(k, st)?
        } else {
            None
        };
        return row.map_or_else(|| monarch(k), |r| Ok(Some(r)));
    };
    if !on.is_some_and(gx_prog::spell::On::moves_subject) {
        return refuse(k);
    }
    let id = crate::routine::counter::of(*kind, st)?;
    let n = i16::from(*n).min(i16::from(u8::MAX));
    Ok(Some(gx_prog::spell::Cond {
        kind: gx_prog::spell::cond::SUBJECT_COUNTERS,
        cmp: code(*op),
        value: i16::from(id) << 8 | n,
        ..gx_prog::spell::Cond::NONE
    }))
}

/// The resolution re-test of an intervening "if" `k` at the head of the
/// routine (CR 603.4, 608.2a): false, the routine returns at once. A wrong
/// compile (test-only toggle) leaves out the monarch's, or every one.
pub(super) fn retest(
    k: &C,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    if let C::All(v) = k
        && v.iter().any(|x| matches!(x, C::OnEvent(_)))
    {
        return retest_rest(v, c, t);
    }
    // CR 603.4, 508.1: nothing is being declared while an ability resolves, so "if it isn't" holds.
    if t.trigger && matches!(k, C::Not(x) if **x == C::DeclaredAttacker) {
        return Ok(());
    }
    // CR 603.10a, 702.104b: the subject as it last existed, and how its tribute
    // was settled, never change; the row's test holds.
    if matches!(k, C::SubjectCounters(..) | C::TributeNotPaid) && t.trigger {
        return Ok(());
    }
    if t.trigger && super::row::of_the_group(k) {
        return Ok(());
    }
    if (matches!(
        k,
        C::Holds(SeatDesignation::Monarch | SeatDesignation::Initiative, _)
    ) && crate::toggle::on("monarch-resolve-check-skipped"))
        || crate::toggle::on("intervening-on-event-only")
    {
        return Ok(());
    }
    asks(k, c, t)
}

/// [`retest`] of what `v` asks beside its conditions of the event, which was as it was (CR 603.2, 603.4).
fn retest_rest(v: &[C], c: &mut super::Compiled, t: &mut super::Text<'_>) -> Result<(), Refusal> {
    // The routine lists the watches it tests, and the row names those by their place.
    if v.iter()
        .any(|x| matches!(x, C::OnEvent(_)) && super::row::watches(x))
    {
        return Err("engine:intervening if All of a counted event".into());
    }
    for x in v.iter().filter(|x| !matches!(x, C::OnEvent(_))) {
        retest(x, c, t)?;
    }
    Ok(())
}

/// The ops that ask `k` and end the routine when it is false; [`super::Compiled::asks`] names them.
fn asks(k: &C, c: &mut super::Compiled, t: &mut super::Text<'_>) -> Result<(), Refusal> {
    let start = t.pc();
    let d = super::test(k, c, t)?;
    let next = t.pc() + 2;
    t.lines.push(format!("JUMP_IF {d}, #{next}"));
    t.lines.push("RET".into());
    // CR 603.8, 603.4: a state row asks its state ([`on_event`]) and then the ability's own "if".
    let start = match c.asks {
        Some((state, end)) if super::super::follow::state() && usize::from(end) == start => {
            Some(state)
        }
        _ => u16::try_from(start).ok(),
    };
    c.asks = start.zip(u16::try_from(next).ok());
    Ok(())
}

/// A condition `k` of the event alone (CR 603.2). What the player attacked is, "a player who has
/// more life than you" (CR 508.3a), or whose step it is, "the monarch's" (CR 603.2b), no row kind asks: the row runs the ops the routine holds for it
/// (`layout::tested`), which the ability jumps over as it resolves. So does a state trigger's row for
/// its state (CR 603.8). Any other writes nothing here, and lists the counts of the turn its row reads.
pub(super) fn on_event(
    k: &C,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), Refusal> {
    let state = super::super::follow::state();
    if !state && !super::super::follow::names_player() {
        return super::row::compound::list_watches(k, &mut c.watches, t.st);
    }
    let (at, next, named) = (t.lines.len(), t.next, t.reads_event_subject);
    t.reads_event_subject = false;
    t.lines.push(String::new());
    let asked = match state {
        true => asks(k, c, t),
        false => retest(k, c, t),
    };
    if state || t.reads_event_subject {
        asked?;
        // Wrong compiles (scenario mutants): the ability asks again as it resolves.
        let again = match state {
            true => "state-asked-again",
            false => "attacked-player-tested-again",
        };
        let past = match crate::toggle::on(again) {
            true => at + 1,
            false => t.pc(),
        };
        if let Some(l) = t.lines.get_mut(at) {
            *l = format!("JUMP #{past}");
        }
        // The "if" of a state trigger stands behind its state.
        t.prologue = t.pc();
        return Ok(());
    }
    // The source's defending player has kinds of its own (dethrone).
    (t.next, t.reads_event_subject, c.asks) = (next, named, None);
    t.lines.truncate(at);
    Ok(())
}

/// "If you win the flip" (CR 705.2): `FLIP rF, ctx.controller`, then 1 in a
/// register when the controller, calling heads, wins (heads is 0).
pub(super) fn flip_won(t: &mut super::Text<'_>) -> Result<String, Refusal> {
    flip_won_seat("ctx.controller", t)
}

/// "If `p` wins the flip" (CR 705.2): `FLIP rF, seat`, then 1 in a register
/// when `p`, calling heads, wins (heads is 0).
pub(super) fn flip_won_by(
    p: &gx_ir::filter::PlayerRef,
    t: &mut super::Text<'_>,
) -> Result<String, Refusal> {
    // Scoped wrong compile (CR 705.2): flips for the ability's controller
    // instead of the named player.
    let seat = if crate::toggle::on("flip-by-reads-controller") {
        "ctx.controller".to_owned()
    } else {
        super::super::player(p, t)?
    };
    flip_won_seat(&seat, t)
}

fn flip_won_seat(seat: &str, t: &mut super::Text<'_>) -> Result<String, Refusal> {
    let (f, d) = (t.reg()?, t.reg()?);
    t.lines.push(format!("FLIP r{f}, {seat}"));
    // Scoped wrong compiles (CR 705.2): tails wins, or every flip does.
    let want = u8::from(crate::toggle::on("flip-tails-wins"));
    if crate::toggle::on("flip-always-won") {
        t.lines.push(format!("LOAD r{d}, #1"));
    } else {
        t.lines.push(format!("EQ r{d}, r{f}, #{want}"));
    }
    Ok(format!("r{d}"))
}

/// The register holding 1 when the turn is in the part `p` now, in the turns
/// `whose` names for the controller, else 0 (CR 500.1, 102.1): `GET #STEP`
/// with the window's code.
pub(super) fn period_now(
    p: gx_ir::casting::Period,
    whose: gx_ir::casting::Turns,
    t: &mut super::Text<'_>,
) -> Result<String, Refusal> {
    let seat = super::super::player(&gx_ir::filter::PlayerRef::You, t)?;
    let d = t.reg()?;
    let code = u16::from(crate::casting::during_code(p, whose)) << 8;
    let step = u16::from(gx_prog::filter::prop::STEP);
    t.lines.push(format!("GET r{d}, {seat}, #{}", code | step));
    Ok(format!("r{d}"))
}

/// The register holding 1 when the turn is in the step `st` now, else 0 (CR
/// 500.1): `GET #STEP` against the step's id.
pub(super) fn step_now(
    st: gx_ir::ability::Step,
    t: &mut super::Text<'_>,
) -> Result<String, Refusal> {
    let seat = super::super::player(&gx_ir::filter::PlayerRef::You, t)?;
    let d = t.reg()?;
    t.lines.push(format!(
        "GET r{d}, {seat}, #{}",
        gx_prog::filter::prop::STEP
    ));
    let id = crate::layout::parts::step_id(st);
    t.lines.push(format!("EQ r{d}, r{d}, #{id}"));
    Ok(format!("r{d}"))
}
