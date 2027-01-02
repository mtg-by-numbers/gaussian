//! `gx-compile::routine::players`: instructions done for each player (CR 608.2c, 101.4) as routine ops.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `ForEach { binding, seats, body }` | `FOR_EACH_SEAT s, #all or #opponents, #end`, the body, `NEXT` | 608.2c, 101.4 |
//! | the same, body creates or moves objects, or is damage alone | `BATCH_OPEN`, `FOR_EACH_SEAT ...`, the body, `NEXT`, `BATCH_CLOSE` | 101.4 |
//! | the same, body makes a token and puts counters on it | `COLLECT_NEXT s0`, the batch of all tokens, then one batch of `ADD_COUNTERS` over `s0`, each number read for the token's controller | 101.4, 608.2f |
//! | the body is one `ChooseCards` of the bound seat's own hand or graveyard, moved to a hand, graveyard, exile or (one card) library ([`chosen`]) | `SET_OP sP` cleared; `FOR_EACH_SEAT`, the seat's `CHOOSE_HAND`, `SET_OP sP, s, #2`, `NEXT`; then one `MOVE_SET sP` | 101.4, 608.2d |
//! | the body is one `DrawUpTo` of the bound seat ([`draws`]) | `FOR_EACH_SEAT`, the seat's `CHOOSE_VALUE`, `NEXT`; then `FOR_EACH_SEAT`, the seat's `DRAW`, `NEXT` | 101.4, 608.2e, 121.2c |
//! | the body adds constant mana for the bound seat, every player ([`super::mana::each_player`]) | the controller's `ADD_MANA`, then the loop over the opponents | 106.4, 605.3b |
//! | the body's moved cards are read later, or it is a discard the looped player chooses under a condition ([`gather`]) | the choices in one loop, then one move of every seat's cards | 101.4, 608.2c |
//! | the body starts with your search of the bound seat's library ([`see_first`]) | a loop of `LOOK_AT` over every library first | 701.23a |
//! | `Cond::OpponentHasMore(m)`, `Expr::OpponentsWithMore(m)` ([`opponent_more`]) | the controller's measure (`GET ... #LIFE`, or `COUNT`), `FOR_EACH_SEAT` over the opponents reading each one's (a count: an inner `FOR_EACH_OBJ` adding 1 where `GET ... #CONTROLLER` or `#OWNER` is the seat), `LT`, then `MAX` (some) or `ADD` (how many) | 603.4, 119.1 |
//! | `Cond::SomePlayer(x)`, `Expr::PlayersWho(x)` ([`who`]) | `LOAD acc, #0`; `FOR_EACH_SEAT` over the seats, the condition of `x` read for that seat, `MAX` (some) or `ADD` (how many) into `acc` | 603.4, 608.2h |
//! | `Cond::HighestAmong(p, f)` ([`highest`]) | `FOR_EACH_OBJ` over `f` taking the `MAX` of `GET ... #p`, a second loop over it testing the controller and the equal value | 603.4, 202.3 |
//!
//! The loop's register `s` holds the seat the body is at: the engine walks
//! seats in turn order from the active player (101.4) and skips one that has
//! left the game (800.4a). Inside the body, each [`PlayerRef::Bound`] of the
//! loop's `binding` reads `s`: the routine compiler names a register for a
//! player by [`PlayerRef::Target`], so the body is compiled with the bound
//! player replaced by the target numbered `s` (a register no target uses),
//! in the effects that name a player: draw, mill, gain and lose life,
//! damage, and the numbers and conditions they read. A bound player in any
//! other place keeps its `engine:players` refusal.
//!
//! A body that creates or moves objects (`CreateTokens`,
//! `CreateTokenAndAttach`, `Move`, a zone's cards put onto the battlefield) is one simultaneous step: the players
//! choose in APNAP order, then the step's actions happen simultaneously (CR
//! 101.4), so one `BATCH_OPEN` opens before the loop and one `BATCH_CLOSE`
//! closes it after `NEXT`. A body of anything else keeps each seat's
//! instructions separate (CR 608.2c); a draw keeps its own rule (CR 121.2).
//! An inner loop in an already open batch opens no second one (batches do not
//! nest). A trailing "shuffles their library" of the loop's own player in a
//! batch is not an op of the loop: every seat the loop visits is shuffled
//! once, after `BATCH_CLOSE` (CR 701.24a; exec `NeedsFlush`).

use super::choose_among::map as map_lists;
use super::{Compiled, Text, filter_ref, line as effect};
use crate::filter::{self, Refusal, Site, Subtypes};
use gx_ir::arith::Expr;
use gx_ir::effect::{AttachHost, ChooseCards, Effect, LifeFor, Recipient};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop, Relation};
use gx_ir::flow::{Cond, Measure};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats, Who};
use gx_ir::secret::Answer;
use gx_ir::tokens::{CreateTokens, EnterState};
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};
use gx_prog::op::{Opcode, spec::EventKind as K};
use gx_prog::spell::cond;

mod attacking;
mod chosen;
mod draws;
mod gather;
pub(super) mod kept;
pub(super) use gather::{discard_by_seats, passed_over};
mod together;
mod unless;
pub(super) mod votes;

/// Compiles a for-each-player instruction `x` into `t` (CR 608.2c, 101.4).
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    kept::open(&x.body, t)?;
    see_first(x, c, t)?;
    if one_go(x, c, t)? {
        return Ok(());
    }
    together::left(x)?;
    let code = visited(x)?;
    // The seat register and every temporary the body takes are dead once the
    // loop exits; any live binding or payment survives via `release`.
    let mark = t.next;
    let collects_created = (0..x.body.len()).any(|i| super::created::read_later(&x.body, i));
    // Wrong compile (scenario mutant, CR 101.4): each player's act is an event of its own.
    let batch = !t.batched
        && !collects_created
        && (x.body.iter().any(makes_or_moves) || only_damage(&x.body))
        && !crate::toggle::on("each-player-acts-in-turn");
    let who = match choices(x) {
        true => super::seats::kept(code, t)?,
        false => format!("#{code}"),
    };
    if batch {
        t.lines.push("BATCH_OPEN".into());
        t.after_batch.clear();
    }
    let s = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.bound.push((x.binding, s));
    let outer = t.batched;
    if batch {
        t.batched = true;
    }
    // A trailing "shuffles their library" of the loop's own player in a batch
    // waits for the batch to close (exec `NeedsFlush`): every seat the loop
    // visited is shuffled once, after `BATCH_CLOSE` (CR 701.24a).
    let hoist = if t.batched { trailing_shuffles(x) } else { 0 };
    let keep = x.body.len() - hoist;
    let done = match x.seats {
        Seats::Voters => votes::each((s, None), c, t, |c, t| {
            turn(x, (s, keep, collects_created), c, t)
        }),
        _ => turn(x, (s, keep, collects_created), c, t),
    };
    t.batched = outer;
    t.bound.pop();
    if let Err(err) = done {
        if batch {
            t.after_batch.clear();
        }
        return Err(err);
    }
    if batch && !t.after_batch.is_empty() && x.body.iter().any(super::dest::reads_or_moves_library)
    {
        t.after_batch.clear();
        return Err("engine:library read after a batched shuffle".into());
    }
    if hoist > 0 {
        super::dest::defer_all_seats(
            !matches!(x.seats, Seats::Opponents | Seats::OpponentsFromYou),
            t,
        );
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if batch {
        t.lines.push("BATCH_CLOSE".into());
        super::dest::flush_after_batch(t)?;
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{s}, {who}, #{end}");
    }
    if batch {
        unflushed(t.lines.get(head..).unwrap_or_default())?;
    }
    t.release(mark, c);
    Ok(())
}

/// You look at every library before the first choice, when the loop starts with your search of its player's
/// library: you may look through all of them before you choose in one (CR 701.23a, 608.2c).
fn see_first(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let own = PlayerRef::Bound(x.binding);
    let yours = |e: &Effect| matches!(e, Effect::Library(l) if matches!(&**l, Library::Search { searcher: PlayerRef::You, owner, .. } if *owner == own));
    if !x.body.first().is_some_and(yours) {
        return Ok(());
    }
    let library = ObjSet::Zone {
        zone: gx_ir::filter::Zone::Library,
        players: matches!(x.seats, Seats::Opponents | Seats::OpponentsFromYou)
            .then_some(PlayerSet::Opponents(PlayerRef::You)),
        filter: Filter::Card,
    };
    c.library = true;
    super::each_obj::each_obj(&library, true, false, t, c, |o| {
        format!("LOOK_AT {o}, ctx.controller")
    })
}

/// Whether the loop is a vote, a secret choice or a villainous one: a player who left after it began has
/// one too, which another makes for them (CR 800.4g, 701.38a, 101.4, 701.55d).
fn choices(x: &ForEach) -> bool {
    let theirs = |p: &PlayerRef| *p == PlayerRef::Bound(x.binding);
    matches!(x.seats, Seats::AllFromYou | Seats::Voters)
        || crate::walk::all(&x.body).iter().any(|e| match e {
            Effect::Secret(s) => s.by().is_some_and(|p| theirs(&p)),
            Effect::ChooseAmongBy(who, _) => theirs(who),
            _ => false,
        })
}

/// The seats the loop visits, as `FOR_EACH_SEAT` names them.
fn visited(x: &ForEach) -> Result<u16, Refusal> {
    Ok(match x.seats {
        Seats::Opponents | Seats::OpponentsFromYou if counts_history(x)? => seats::EVERY_OPPONENT,
        of => super::seats::code(of),
    })
}

/// Whether the loop is one of the forms compiled without a loop of the whole body. One that
/// starts with you is none of them, and nothing moves while it asks (CR 701.38a).
fn one_go(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    if matches!(x.seats, Seats::AllFromYou | Seats::Voters) {
        return if x.body.iter().any(makes_or_moves) {
            Err("engine:players act starting with you".into())
        } else {
            Ok(false)
        };
    }
    Ok(super::mana::each_player(x, c, t)?
        || super::reveal_set::tops_kept(x, c, t)?
        || gather::line(x, c, t)?
        || unless::line(x, c, t)?
        || together::line(x, c, t)?
        || attacking::line(x, c, t)?
        || chosen::line(x, c, t)?
        || draws::line(x, c, t)?
        || made_with_counters(x, c, t)?
        || super::mill_this_way::each_own(x, visited(x)?, c, t)?)
}

/// "Each player creates a token and puts counters on it": every player's tokens are one event,
/// then every player's counters are one, each number read for the token's own player (CR 101.4,
/// 608.2e). `Ok(false)` for any other loop.
fn made_with_counters(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let [
        make @ Effect::CreateTokens(_),
        Effect::AddCounters {
            on: ObjSet::Created(_),
            counter,
            count,
        },
    ] = &x.body[..]
    else {
        return Ok(false);
    };
    if t.batched || crate::toggle::on("each-player-acts-in-turn") {
        return Ok(false);
    }
    let kind = super::counter::of(*counter, t.st)?;
    t.lines.push("COLLECT_NEXT s0".into());
    let makes = ForEach {
        body: vec![make.clone()],
        ..x.clone()
    };
    line(&makes, c, t)?;
    super::created::ready(t)?;
    let mark = t.next;
    let (o, s) = (t.reg()?, t.reg()?);
    t.lines.push("BATCH_OPEN".into());
    let head = open(t);
    t.lines
        .push(format!("GET r{s}, r{o}, #{}", prop::CONTROLLER));
    t.bound.push((x.binding, s));
    let own = bind(
        &Effect::AddCounters {
            on: ObjSet::Created(0),
            counter: *counter,
            count: count.clone(),
        },
        x.binding,
        s,
    );
    let n = match &own {
        Effect::AddCounters { count, .. } => super::amount(count, c, t),
        _ => Err("compile:counters of a made token".into()),
    };
    t.bound.pop();
    let kind = super::counter::with_putter(kind, Some(s));
    t.lines.push(format!("ADD_COUNTERS r{o}, #{kind}, {}", n?));
    close(head, |e| format!("FOR_EACH_IN r{o}, s0, #{e}"), t);
    t.lines.push("BATCH_CLOSE".into());
    t.release(mark, c);
    Ok(true)
}

/// "It deals damage to each player equal to the number of lands they control": one event for all
/// of them, each amount read for its own player (CR 101.4, 120.3). So is damage to each player of whom
/// something is true.
fn only_damage(body: &[Effect]) -> bool {
    match body {
        [Effect::Damage { .. } | Effect::DamageFrom { .. }] => true,
        // "Deals damage to that player and each creature that player controls" (CR 120.3, 608.2f).
        [
            Effect::Damage { amount: a, .. },
            Effect::Damage { amount: b, .. },
        ] => a == b && !crate::toggle::on("seats-damaged-in-turn"),
        [
            Effect::If {
                then, otherwise, ..
            },
        ] => otherwise.is_empty() && only_damage(then),
        _ => false,
    }
}

/// Refuses a routine in which players who act at the same time, with nothing to choose, make
/// their tokens, put their counters or are dealt damage in an event each (CR 101.4, 608.2f).
pub(super) fn check(lines: &[String]) -> Result<(), Refusal> {
    // The scoped wrong compiles write the loops this refuses.
    let wrong = [
        "each-player-acts-in-turn",
        "each-opponent-token-in-turn",
        "each-flip-acts-before-the-next",
        "seats-damaged-in-turn",
    ];
    if wrong.into_iter().any(crate::toggle::on) {
        return Ok(());
    }
    for (h, l) in lines.iter().enumerate() {
        if !l.starts_with("FOR_EACH_SEAT ") {
            continue;
        }
        let next = format!("NEXT #{h}");
        let of = lines[h..].iter().take_while(|l| **l != next);
        let body: Vec<&str> = of
            .map(|l| l.split(' ').next().unwrap_or_default())
            .collect();
        let asks = |op: &&str| op.starts_with("CHOOSE") || op.starts_with("PAY");
        let acts = |op: &&str| {
            op.starts_with("CREATE_TOKEN") || ["ADD_COUNTERS", "DEAL_DAMAGE"].contains(op)
        };
        let open = lines[..h].iter().rfind(|l| l.starts_with("BATCH_"));
        if open.is_none_or(|l| l != "BATCH_OPEN") && body.iter().any(acts) && !body.iter().any(asks)
        {
            return Err("compile:each player's act in an event of its own".into());
        }
    }
    Ok(())
}

/// The first `keep` instructions of the loop's body, for the player in register `s`.
fn turn(
    x: &ForEach,
    (s, keep, collects_created): (u8, usize, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let body_mark = t.next;
    // CR 608.2c: what this one player did, read later in the same turn of the loop.
    let measured = t.performed.arm(&x.body, t.this_way.at)?;
    let done = (0..keep).try_for_each(|i| {
        // CR 611.2e: compiled with the tokens before it.
        if super::entering::follows(&x.body, i) {
            return Ok(());
        }
        // Wrong compile (scenario mutant, CR 611.2e): the tokens enter without what is said of them.
        if !crate::toggle::on("loop-tokens-enter-unchanged") {
            super::entering::leave(&x.body, i, c, t)?;
        }
        if collects_created && super::created::read_later(&x.body, i) {
            t.lines.push("COLLECT_NEXT s0".into());
        }
        let step = bind(&x.body[i], x.binding, s);
        let open = (measured == Some(i)).then(|| super::arith::performed_open(&step, c, t));
        let open = open.transpose()?;
        effect(&step, c, t)?;
        super::entering::taken(t)?;
        if let Some(regs) = open {
            super::arith::performed_after(&step, t.this_way.at, regs, c, t)?;
        }
        t.release(body_mark, c);
        Ok(())
    });
    if measured.is_some() {
        t.performed.close_arm();
    }
    done
}

/// The register holding how many players of the seats still in the game `x` is true of when
/// `sum`, else 1 when it is true of one and 0 when of none (CR 102.1, 603.4, 608.2h, 800.4a).
pub(super) fn who(
    x: &Who,
    sum: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    // A player who left the game is asked too when their history of the turn is (CR 800.4i): every
    // opponent there was, then the controller.
    let left = own_history(&x.cond, x.binding)?;
    let code = match x.seats {
        _ if left => seats::EVERY_OPPONENT,
        of => super::seats::code(of),
    };
    let acc = t.reg()?;
    let mark = t.next;
    let s = t.reg()?;
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = open(t);
    ask(x, sum, (acc, s), c, t)?;
    close(head, |e| format!("FOR_EACH_SEAT r{s}, #{code}, #{e}"), t);
    if left && x.seats == Seats::All {
        t.lines.push(format!("LOAD r{s}, ctx.controller"));
        ask(x, sum, (acc, s), c, t)?;
    }
    t.release(mark, c);
    Ok(format!("r{acc}"))
}

/// Adds to `acc` what `x` says of the player in register `s`: 1 more when it is true of them, or
/// without `sum` at least 1.
fn ask(
    x: &Who,
    sum: bool,
    (acc, s): (u8, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    t.bound.push((x.binding, s));
    let one = super::flow::test(&cond(&x.cond, x.binding, s), c, t);
    t.bound.pop();
    let one = one?;
    // Wrong compile (scenario mutant): the last player asked speaks for all of them.
    if crate::toggle::on("some-player-is-the-last-one") {
        t.lines.push(format!("LOAD r{acc}, #0"));
    }
    let fold = if sum { "ADD" } else { "MAX" };
    t.lines.push(format!("{fold} r{acc}, r{acc}, {one}"));
    Ok(())
}

/// Whether the loop `x` only counts the players whose own history of the turn passes a test ("each
/// opponent who was dealt damage this turn"): one who left the game since counts (CR 800.4i).
fn counts_history(x: &ForEach) -> Result<bool, Refusal> {
    let [
        Effect::If {
            cond,
            then,
            otherwise,
        },
    ] = x.body.as_slice()
    else {
        return Ok(false);
    };
    let counts = matches!(then.as_slice(), [Effect::BindValue(..)]) && otherwise.is_empty();
    Ok(counts && own_history(cond, x.binding)?)
}

/// Whether `c` tests the history of the turn of the player `k` in a way a player who left the
/// game still passes (CR 800.4i).
fn own_history(c: &Cond, k: u8) -> Result<bool, Refusal> {
    let Cond::Compare(Value::Expr(own), cmp, n) = c else {
        return Ok(false);
    };
    match &**own {
        Expr::TurnHistory(PlayerSet::One(PlayerRef::Bound(b)), h) if *b == k => {
            super::m1p::history::finds_who_left(*h, *cmp, n)
        }
        Expr::WatchedBy {
            who: PlayerSet::One(PlayerRef::Bound(b)),
            edge,
            ..
        } if *b == k => super::m1p::history::watch_finds_who_left(*edge, *cmp, n),
        _ => Ok(false),
    }
}

/// `e` with every player an earlier instruction chose ([`Text::picks`]) read
/// from its register, the latest choice of a binding first; `None` when `e`
/// names none.
pub(super) fn picked(e: &Effect, t: &Text<'_>) -> Option<Effect> {
    let mut picks = t.picks.iter().rev();
    let first = picks.next().map(|&(k, r)| bind_picked(e, k, r))?;
    let all = picks.fold(first, |e, &(k, r)| bind_picked(&e, k, r));
    (all != *e).then_some(all)
}

/// [`bind`] for a player chosen once: it also makes the choices a loop over players
/// must gather first (CR 101.4), as here one player makes them.
fn bind_picked(e: &Effect, k: u8, r: u8) -> Effect {
    match e {
        // CR 608.2d: a card that player picks, or one of theirs.
        Effect::ChooseCards(x) => Effect::ChooseCards(Box::new(ChooseCards {
            player: player(&x.player, k, r),
            set: super::bound_count::set(&x.set, k, r),
            ..(**x).clone()
        })),
        // A target register is counted as a target there; `player` finds the seat.
        Effect::GainControlThen(..) => e.clone(),
        other => bind(other, k, r),
    }
}

/// How many effects at the end of the body of `x` shuffle the loop's own
/// player's library: those shuffle every seat the loop visits.
fn trailing_shuffles(x: &ForEach) -> usize {
    x.body
        .iter()
        .rev()
        .take_while(|e| {
            matches!(e, Effect::Library(l)
                if matches!(&**l, Library::Shuffle(PlayerSet::One(PlayerRef::Bound(b))) if *b == x.binding))
        })
        .count()
}

/// The body creates or moves objects, or sets life totals, so the seats'
/// actions are one simultaneous step (CR 101.4, 608.2h). A put of a whole zone's cards onto the
/// battlefield is such a move.
fn makes_or_moves(e: &Effect) -> bool {
    if let Effect::Library(l) = e {
        return matches!(
            **l,
            Library::Put {
                from: Chosen::Set(ObjSet::Zone { .. }),
                to: Dest::Battlefield | Dest::BattlefieldUnderOwner | Dest::BattlefieldTurned(_),
                ..
            }
        );
    }
    // "Each player who did creates a token", or is dealt damage: all of them at once.
    // A "may" branch that also shuffles its bound seat's library cannot be batched here:
    // only seats that chose yes shuffle (CR 701.24a), so `trailing_shuffles` cannot hoist it.
    if let Some(then) = kept::acts(e) {
        let shuffles = then
            .iter()
            .any(|e| matches!(e, Effect::Library(l) if matches!(**l, Library::Shuffle(_))));
        return !shuffles
            && then.iter().any(|e| {
                makes_or_moves(e)
                    || matches!(
                        e,
                        Effect::Damage { .. }
                            | Effect::DamageFrom { .. }
                            | Effect::CreateTokenCopies(_)
                    )
            });
    }
    // A simultaneous batch of acts inside the loop ("shuffles their hand and graveyard into their
    // library", or "deals damage to that player and each creature they control"): all players' at
    // once (CR 101.4, 608.2f). Wrong compile (scenario mutant): one player's after another's.
    if let Effect::If {
        cond,
        then,
        otherwise,
    } = e
        && super::flow::is_batch(cond, otherwise)
    {
        return then.iter().any(makes_or_moves)
            && !(crate::toggle::on("seats-damaged-in-turn")
                && then.iter().any(damages_seats_objects));
    }
    if matches!(e, Effect::Damage { .. }) {
        return damages_seats_objects(e);
    }
    // "Each opponent attacking that player does the same": a test, then nothing but tokens made.
    if let Effect::If {
        then, otherwise, ..
    } = e
    {
        let makes =
            |e: &Effect| matches!(e, Effect::CreateTokens(_) | Effect::CreateTokensSized(..));
        return !then.is_empty() && then.iter().chain(otherwise).all(makes);
    }
    if let Effect::TokensEnter(x) = e {
        return matches!(x.state, EnterState::AttachedTo(_));
    }
    matches!(
        e,
        Effect::CreateTokens(_)
            | Effect::CreateTokensSized(..)
            | Effect::CreateTokenCopies(_)
            | Effect::CreateTokenAndAttach(_)
            | Effect::PutAttached { .. }
            | Effect::Move(..)
            | Effect::PutOntoBattlefieldWithCounters { .. }
            | Effect::Sacrifice { one: false, .. }
            | Effect::SetLife(..)
    )
}

/// Whether `e` is damage to a set of objects that names the looped player.
fn damages_seats_objects(e: &Effect) -> bool {
    matches!(e, Effect::Damage { to: Recipient::Objects(s), .. } if gather::names_seat(s))
}

/// Refuses a batch (its lines) with an op that reads what the batch has not
/// written yet: a draw or mill takes the top of a library (CR 121.2), and a set
/// life total is a change from the one it reads (CR 119.5), so it is the batch's
/// one change of life, once for each seat.
pub(super) fn unflushed(batch: &[String]) -> Result<(), Refusal> {
    let op = |l: &String| l.split(' ').next().unwrap_or_default().to_owned();
    if batch.iter().any(|l| matches!(&*op(l), "DRAW" | "MILL")) {
        return Err("engine:draw or mill in a batch".into());
    }
    let Some(at) = batch.iter().position(|l| op(l) == "SET_LIFE") else {
        return Ok(());
    };
    // What an op can do is its own table's to say.
    let life = K::GainLife.mask() | K::LoseLife.mask();
    let changes =
        |l: &&String| Opcode::from_name(&op(l)).is_some_and(|o| o.info().emits & life != 0);
    // The loops around it: none, or one over the seats it is set for.
    let (before, rest) = batch.split_at(at);
    let mut loops: Vec<&String> = Vec::new();
    for l in before {
        if l.starts_with("FOR_EACH") {
            loops.push(l);
        } else if l.starts_with("NEXT") {
            loops.pop();
        }
    }
    let seat = rest
        .first()
        .and_then(|l| l.split([' ', ',']).nth(1))
        .unwrap_or_default();
    let once = match &*loops {
        [] => true,
        [one] => one.starts_with(&format!("FOR_EACH_SEAT {seat},")),
        _ => false,
    };
    if !once || batch.iter().filter(changes).count() != 1 {
        return Err("engine:set life beside another change in a batch".into());
    }
    Ok(())
}

/// What a life total is exchanged with, for the seat in register `r`.
fn life_for(with: &LifeFor, k: u8, r: u8) -> LifeFor {
    match with {
        LifeFor::Life(q) => LifeFor::Life(player(q, k, r)),
        size => *size,
    }
}

/// `p` with the loop's bound player `k` read from register `r`.
fn player(p: &PlayerRef, k: u8, r: u8) -> PlayerRef {
    match p {
        PlayerRef::Bound(b) if *b == k => PlayerRef::Target(r),
        other => *other,
    }
}

pub(super) fn set(p: &PlayerSet, k: u8, r: u8) -> PlayerSet {
    match p {
        PlayerSet::One(x) => PlayerSet::One(player(x, k, r)),
        PlayerSet::Opponents(x) => PlayerSet::Opponents(player(x, k, r)),
        PlayerSet::OpponentsExcept(x) => PlayerSet::OpponentsExcept(player(x, k, r)),
        PlayerSet::All => PlayerSet::All,
    }
}

pub(super) fn number(v: &Value, k: u8, r: u8) -> Value {
    let x = match v {
        // CR 608.2c: "for each creature they control" is read at each seat.
        Value::Count(s) => return Value::Count(Box::new(super::bound_count::set(s, k, r))),
        Value::Expr(x) => x,
        other => return other.clone(),
    };
    let two = |a: &Value, b: &Value| (number(a, k, r), number(b, k, r));
    Value::Expr(Box::new(match &**x {
        Expr::Mul(a, b) => {
            let (a, b) = two(a, b);
            Expr::Mul(a, b)
        }
        Expr::Add(a, b) => {
            let (a, b) = two(a, b);
            Expr::Add(a, b)
        }
        Expr::Sub(a, b) => {
            let (a, b) = two(a, b);
            Expr::Sub(a, b)
        }
        Expr::Max(a, b) => {
            let (a, b) = two(a, b);
            Expr::Max(a, b)
        }
        Expr::Min(a, b) => {
            let (a, b) = two(a, b);
            Expr::Min(a, b)
        }
        Expr::Pow(a, b) => {
            let (a, b) = two(a, b);
            Expr::Pow(a, b)
        }
        Expr::Div(a, b, m) => {
            let (a, b) = two(a, b);
            Expr::Div(a, b, *m)
        }
        Expr::Sum(p, s) => Expr::Sum(*p, super::bound_count::set(s, k, r)),
        Expr::Most(p, s) => Expr::Most(*p, super::bound_count::set(s, k, r)),
        Expr::ManaSymbols(m, s) => Expr::ManaSymbols(*m, super::bound_count::set(s, k, r)),
        Expr::Least(p, s) => Expr::Least(*p, super::bound_count::set(s, k, r)),
        Expr::CountersIn(n, s) => Expr::CountersIn(*n, super::bound_count::set(s, k, r)),
        Expr::DoorsOf(s) => Expr::DoorsOf(super::bound_count::set(s, k, r)),
        Expr::LargestGroup(s, p) => Expr::LargestGroup(super::bound_count::set(s, k, r), *p),
        Expr::Players(p) => Expr::Players(set(p, k, r)),
        Expr::Life(p) => Expr::Life(player(p, k, r)),
        Expr::PartySize(p) => Expr::PartySize(player(p, k, r)),
        Expr::DungeonsCompleted(p) => Expr::DungeonsCompleted(player(p, k, r)),
        Expr::Speed(p) => Expr::Speed(player(p, k, r)),
        Expr::Unspent(p) => Expr::Unspent(player(p, k, r)),
        Expr::Secret(Answer::Of(p)) => Expr::Secret(Answer::Of(player(p, k, r))),
        Expr::Secret(Answer::ForPlayer(p)) => Expr::Secret(Answer::ForPlayer(player(p, k, r))),
        Expr::Hurt(i, Some(p)) => Expr::Hurt(*i, Some(player(p, k, r))),
        Expr::OpponentsAttacked(p) => Expr::OpponentsAttacked(player(p, k, r)),
        Expr::OpponentsAttackedThisCombat(p) => Expr::OpponentsAttackedThisCombat(player(p, k, r)),
        Expr::CommanderCasts(p) => Expr::CommanderCasts(player(p, k, r)),
        Expr::PlayerCounters(c, p) => Expr::PlayerCounters(*c, set(p, k, r)),
        other => other.clone(),
    }))
}

pub(super) fn cond(c: &Cond, k: u8, r: u8) -> Cond {
    match c {
        Cond::Compare(a, m, b) => Cond::Compare(number(a, k, r), *m, number(b, k, r)),
        Cond::Prime(n) => Cond::Prime(number(n, k, r)),
        Cond::OpponentCounters(c, m, n) => Cond::OpponentCounters(*c, *m, number(n, k, r)),
        Cond::Not(x) => Cond::Not(Box::new(cond(x, k, r))),
        Cond::All(v) => Cond::All(v.iter().map(|x| cond(x, k, r)).collect()),
        Cond::Any(v) => Cond::Any(v.iter().map(|x| cond(x, k, r)).collect()),
        Cond::FlipWonBy(p) => Cond::FlipWonBy(player(p, k, r)),
        Cond::Kept(p) => Cond::Kept(player(p, k, r)),
        Cond::Leads(p, m) => Cond::Leads(player(p, k, r), m.clone()),
        Cond::Holds(d, p) => Cond::Holds(*d, player(p, k, r)),
        Cond::MaxSpeed(p) => Cond::MaxSpeed(player(p, k, r)),
        Cond::ActivePlayerIs(p) => Cond::ActivePlayerIs(player(p, k, r)),
        Cond::SamePlayer(a, b) => Cond::SamePlayer(player(a, k, r), player(b, k, r)),
        other => other.clone(),
    }
}

fn bind_recipient(to: &Recipient, k: u8, r: u8) -> Recipient {
    match to {
        Recipient::Players(p) => Recipient::Players(set(p, k, r)),
        Recipient::Objects(s) => Recipient::Objects(super::bound_count::set(s, k, r)),
        Recipient::PlayerOrPlaneswalker(p) => Recipient::PlayerOrPlaneswalker(player(p, k, r)),
        other => other.clone(),
    }
}

/// Counters put on or lost by the bound player (CR 122.1).
fn counters_bound(e: &Effect, k: u8, r: u8) -> Effect {
    match e {
        Effect::LosePlayerCounters(p, counter) => {
            Effect::LosePlayerCounters(set(p, k, r), *counter)
        }
        Effect::PutPlayerCounters {
            players,
            counter,
            count,
        } => Effect::PutPlayerCounters {
            players: set(players, k, r),
            counter: *counter,
            count: number(count, k, r),
        },
        e => e.clone(),
    }
}

/// A damage redirect with its shield bound as `e` is (CR 614.9).
fn redirect_bound(shield: &Effect, dest: gx_ir::shield::RedirectTo, k: u8, r: u8) -> Effect {
    Effect::RedirectNext {
        shield: Box::new(bind(shield, k, r)),
        dest,
    }
}

/// `Damage` or `PreventNext` with its recipient and amount bound as `e` is.
fn to_amount_bound(e: &Effect, k: u8, r: u8) -> Effect {
    match e {
        Effect::Damage { to, amount } => Effect::Damage {
            to: bind_recipient(to, k, r),
            amount: number(amount, k, r),
        },
        Effect::PreventNext { to, amount } => Effect::PreventNext {
            to: bind_recipient(to, k, r),
            amount: number(amount, k, r),
        },
        other => other.clone(),
    }
}

/// A shield against one source, to a recipient with player `k` bound to register `r`.
fn one_source_bound(e: &Effect, k: u8, r: u8) -> Effect {
    let bound = |to: &Option<Recipient>| to.as_ref().map(|to| bind_recipient(to, k, r));
    match e {
        Effect::PreventNextFromChosenSource { sources, to } => {
            Effect::PreventNextFromChosenSource {
                sources: sources.clone(),
                to: bound(to),
            }
        }
        Effect::NextTimeFrom(x) => Effect::NextTimeFrom(Box::new(gx_ir::shield::NextTime {
            to: bound(&x.to),
            ..(**x).clone()
        })),
        other => other.clone(),
    }
}

/// [`made_bound`] of either form of a made replacement.
fn any_made_bound(e: &Effect, k: u8, r: u8) -> Effect {
    match e {
        Effect::MakeReplacement(x) => Effect::MakeReplacement(Box::new(made_bound(x, k, r))),
        Effect::MakePrinted(x) => Effect::MakePrinted(Box::new(gx_ir::shield::MadePrinted {
            on: x.on.as_ref().map(|p| player(p, k, r)),
            ..(**x).clone()
        })),
        other => other.clone(),
    }
}

/// A made replacement with the bound player `k` read from register `r`.
fn made_bound(x: &gx_ir::shield::MadeReplacement, k: u8, r: u8) -> gx_ir::shield::MadeReplacement {
    use gx_ir::shield::{MadeEvent, MadeTo};
    let mut x = x.clone();
    x.amount = x.amount.map(|n| number(&n, k, r));
    let MadeEvent::Damage { to, .. } = &mut x.event;
    match to {
        MadeTo::Named(to) => *to = bind_recipient(to, k, r),
        MadeTo::Described { players, .. } => *players = players.as_ref().map(|p| set(p, k, r)),
    }
    x
}

/// The coin flips `f` with player `k` read as `r`.
fn bind_flips(f: &gx_ir::effect::Flips, k: u8, r: u8) -> Effect {
    use gx_ir::effect::{FlipTimes, Flips};
    let times = match &f.times {
        FlipTimes::Number(n) => FlipTimes::Number(number(n, k, r)),
        t => t.clone(),
    };
    Effect::FlipCoins(Box::new(Flips {
        who: player(&f.who, k, r),
        times,
        called: f.called,
    }))
}

/// The dice `x` with player `k` read as `r`.
fn bind_dice(x: &gx_ir::effect::Dice, k: u8, r: u8) -> Effect {
    Effect::RollDice(Box::new(gx_ir::effect::Dice {
        who: player(&x.who, k, r),
        times: number(&x.times, k, r),
        ..x.clone()
    }))
}

/// [`bind`] for a whole-set sacrifice whose set names the loop's player (CR 608.2c).
fn sacrifice_bound(e: &Effect, k: u8, r: u8) -> Effect {
    let mut out = e.clone();
    if let Effect::Sacrifice { set: s, .. } = &mut out {
        *s = super::bound_count::set(s, k, r);
    }
    out
}

/// `e` with the bound player `k` read from register `r`, through nested
/// conditions, optional steps and inner loops (an inner loop that rebinds `k`
/// keeps its own).
fn bind(e: &Effect, k: u8, r: u8) -> Effect {
    let all = |v: &[Effect]| v.iter().map(|x| bind(x, k, r)).collect::<Vec<_>>();
    let two = |a: &[Vec<Effect>; 2]| Box::new([all(&a[0]), all(&a[1])]);
    match e {
        Effect::Damage { .. } | Effect::PreventNext { .. } => to_amount_bound(e, k, r),
        Effect::PreventNextFromChosenSource { .. } | Effect::NextTimeFrom(_) => {
            one_source_bound(e, k, r)
        }
        Effect::RedirectNext { shield, dest } => redirect_bound(shield, *dest, k, r),
        Effect::MakeReplacement(_) | Effect::MakePrinted(_) => any_made_bound(e, k, r),
        Effect::Draw(p, n) => Effect::Draw(set(p, k, r), number(n, k, r)),
        Effect::DrawUpTo { player: p, n } => Effect::DrawUpTo {
            player: player(p, k, r),
            n: number(n, k, r),
        },
        Effect::Mill(p, n) => Effect::Mill(set(p, k, r), number(n, k, r)),
        Effect::GainLife(p, n) => Effect::GainLife(set(p, k, r), number(n, k, r)),
        Effect::LoseLife(p, n) => Effect::LoseLife(set(p, k, r), number(n, k, r)),
        Effect::SetLife(p, n) => Effect::SetLife(set(p, k, r), number(n, k, r)),
        Effect::LosePlayerCounters(..) | Effect::PutPlayerCounters { .. } => {
            counters_bound(e, k, r)
        }
        Effect::Sacrifice { .. } => sacrifice_bound(e, k, r),
        Effect::PreventToPlayers {
            players,
            sources,
            combat_only,
        } => Effect::PreventToPlayers {
            players: set(players, k, r),
            sources: sources.clone(),
            combat_only: *combat_only,
        },
        Effect::If {
            cond: c,
            then,
            otherwise,
        } => Effect::If {
            cond: cond(c, k, r),
            then: all(then),
            otherwise: all(otherwise),
        },
        Effect::May(v) => Effect::May(all(v)),
        Effect::MayOnceEachTurn(v) => Effect::MayOnceEachTurn(all(v)),
        Effect::MayBy(p, v) => Effect::MayBy(player(p, k, r), all(v)),
        Effect::PayBy(x) => Effect::PayBy(Box::new(gx_ir::pay::PayBy {
            payer: player(&x.payer, k, r),
            pay: x.pay.clone(),
            must: x.must,
        })),
        Effect::Library(l) => Effect::Library(Box::new(bind_library(l, k, r))),
        Effect::ChooseOne(a) => Effect::ChooseOne(two(a)),
        Effect::MayElse(a) => Effect::MayElse(two(a)),
        Effect::MayByElse(p, a) => Effect::MayByElse(player(p, k, r), two(a)),
        Effect::GainControlThen(p, o, v) => Effect::GainControlThen(player(p, k, r), *o, all(v)),
        Effect::ChooseAmong(_) | Effect::ChooseSubset(_) => map_lists(e, |x| bind(x, k, r)),
        Effect::DamageFrom { source, to, amount } => Effect::DamageFrom {
            source: *source,
            to: bind_recipient(to, k, r),
            amount: number(amount, k, r),
        },
        Effect::ForEachPlayer(x) if x.binding != k => Effect::ForEachPlayer(Box::new(ForEach {
            body: all(&x.body),
            ..(**x).clone()
        })),
        Effect::BindValue(id, v) => Effect::BindValue(*id, number(v, k, r)),
        Effect::BecomeMonarch(p) => Effect::BecomeMonarch(player(p, k, r)),
        Effect::TakeInitiative(p) => Effect::TakeInitiative(player(p, k, r)),
        Effect::KeepPlayer(p) => Effect::KeepPlayer(player(p, k, r)),
        Effect::SeatAbility(x) => Effect::SeatAbility(Box::new(gx_ir::effect::SeatAbility {
            seat: player(&x.seat, k, r),
            ..(**x).clone()
        })),
        Effect::Venture(p) => Effect::Venture(player(p, k, r)),
        Effect::Populate(p) => Effect::Populate(player(p, k, r)),
        Effect::LookAtRandomInHand { player: p, n } => Effect::LookAtRandomInHand {
            player: player(p, k, r),
            n: *n,
        },
        other => bind_attached(other, k, r).unwrap_or_else(|| other.clone()),
    }
}

/// `l` with the bound player `k` read from register `r`: a search by, or a
/// shuffle, put or scry for, that player.
fn bind_library(l: &Library, k: u8, r: u8) -> Library {
    match l {
        Library::Search {
            searcher,
            owner,
            filter,
            max,
            exact,
            into,
        } => Library::Search {
            searcher: player(searcher, k, r),
            owner: player(owner, k, r),
            filter: filter.clone(),
            max: *max,
            exact: *exact,
            into: *into,
        },
        Library::SearchUpTo {
            searcher,
            owner,
            filter,
            max,
            distinct,
            into,
        } => Library::SearchUpTo {
            searcher: player(searcher, k, r),
            owner: player(owner, k, r),
            filter: filter.clone(),
            max: number(max, k, r),
            distinct: *distinct,
            into: *into,
        },
        Library::SearchPair {
            searcher,
            owner,
            pair,
            into,
        } => Library::SearchPair {
            searcher: player(searcher, k, r),
            owner: player(owner, k, r),
            pair: pair.clone(),
            into: *into,
        },
        Library::SearchZones(z) => {
            let mut z = z.clone();
            (z.searcher, z.owner) = (player(&z.searcher, k, r), player(&z.owner, k, r));
            Library::SearchZones(z)
        }
        Library::Shuffle(p) => Library::Shuffle(set(p, k, r)),
        Library::ShuffleIfSearched(p) => Library::ShuffleIfSearched(set(p, k, r)),
        Library::Put {
            from,
            to,
            tapped,
            controller,
        } => Library::Put {
            from: from.clone(),
            to: *to,
            tapped: *tapped,
            controller: player(controller, k, r),
        },
        Library::Scry(p, n) => Library::Scry(player(p, k, r), number(n, k, r)),
        // CR 108.3, 406.3: the library is the loop's player's; who may play is not.
        Library::ExilePlayable {
            owner,
            n,
            choose_one,
            play,
        } => Library::ExilePlayable {
            owner: player(owner, k, r),
            n: number(n, k, r),
            choose_one: *choose_one,
            play: gx_ir::effect::PlayTerms {
                player: player(&play.player, k, r),
                ..play.clone()
            },
        },
        other => other.clone(),
    }
}

/// `bind` for the attached-arrival effects, a choice by one player and the counters a spell enters
/// with; `None` for any other effect.
fn bind_attached(e: &Effect, k: u8, r: u8) -> Option<Effect> {
    Some(match e {
        Effect::FlipCoins(f) => bind_flips(f, k, r),
        Effect::RollDice(x) => bind_dice(x, k, r),
        Effect::LookAtHand(p) => Effect::LookAtHand(player(p, k, r)),
        Effect::LookAtObjects(s) => Effect::LookAtObjects(super::bound_count::set(s, k, r)),
        Effect::AddManaFor(p, made) => {
            Effect::AddManaFor(player(p, k, r), Box::new(bind(made, k, r)))
        }
        Effect::ExchangeLife(p, with) => {
            Effect::ExchangeLife(player(p, k, r), life_for(with, k, r))
        }
        Effect::AttachToPlayer(what, p) => Effect::AttachToPlayer(*what, player(p, k, r)),
        // CR 608.2c, 701.26: "untap each nonland permanent they control", at each seat.
        Effect::Tap(s) => Effect::Tap(super::bound_count::set(s, k, r)),
        Effect::Untap(s) => Effect::Untap(super::bound_count::set(s, k, r)),
        Effect::LookAtTop { by, whose, n } => Effect::LookAtTop {
            by: player(by, k, r),
            whose: player(whose, k, r),
            n: n.clone(),
        },
        Effect::MayCast(a) => {
            let all = |v: &[Effect]| v.iter().map(|x| bind(x, k, r)).collect();
            Effect::MayCast(Box::new([all(&a[0]), all(&a[1])]))
        }
        Effect::ChooseCardName(p, of) => Effect::ChooseCardName(player(p, k, r), *of),
        Effect::Secret(s) => Effect::Secret(s.with(|p| player(&p, k, r), |p| set(&p, k, r))),
        Effect::ChooseAmongBy(p, v) => {
            let all = |l: &Vec<Effect>| l.iter().map(|x| bind(x, k, r)).collect();
            Effect::ChooseAmongBy(player(p, k, r), v.iter().map(all).collect())
        }
        Effect::PutOntoBattlefieldWithCounters {
            set,
            controller,
            tapped,
            counter,
            count,
        } => Effect::PutOntoBattlefieldWithCounters {
            set: set.clone(),
            controller: player(controller, k, r),
            tapped: *tapped,
            counter: *counter,
            count: number(count, k, r),
        },
        Effect::CreateTokens(tokens) => Effect::CreateTokens(Box::new(CreateTokens {
            count: number(&tokens.count, k, r),
            who: player(&tokens.who, k, r),
            face: tokens.face.clone(),
        })),
        Effect::AddCounters { on, counter, count } => Effect::AddCounters {
            on: on.clone(),
            counter: *counter,
            count: number(count, k, r),
        },
        Effect::Repeat(n, v) => {
            Effect::Repeat(number(n, k, r), v.iter().map(|x| bind(x, k, r)).collect())
        }
        Effect::Again(n) => Effect::Again(n.as_ref().map(|n| number(n, k, r))),
        Effect::TokensEnter(x) => Effect::TokensEnter(Box::new(gx_ir::tokens::TokensEnter {
            make: bind(&x.make, k, r),
            state: x.state,
        })),
        Effect::PutAttached {
            set,
            controller,
            host,
        } => Effect::PutAttached {
            set: set.clone(),
            controller: player(controller, k, r),
            host: match host {
                AttachHost::Player(p) => AttachHost::Player(player(p, k, r)),
                h => h.clone(),
            },
        },
        Effect::CopySpell(x) => Effect::CopySpell(Box::new(gx_ir::effect::CopySpell {
            controller: player(&x.controller, k, r),
            times: number(&x.times, k, r),
            ..(**x).clone()
        })),
        Effect::SpellEntersWith(o, c, n) => Effect::SpellEntersWith(*o, *c, number(n, k, r)),
        _ => return None,
    })
}

/// The `GET` code of a property.
fn code(p: Prop) -> u8 {
    match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
        Prop::StationPower => prop::STATION_POWER,
    }
}

/// `f` without its "you control" or "you own" leaves, and which of the two it
/// held: the count of one seat's objects reads that seat, not "you".
fn strip(f: &Filter, by: &mut Option<u8>) -> Option<Filter> {
    match f {
        Filter::Controller(Relation::You) => {
            *by = Some(prop::CONTROLLER);
            None
        }
        Filter::Owner(Relation::You) => {
            *by = Some(prop::OWNER);
            None
        }
        Filter::AllOf(v) => Some(Filter::AllOf(
            v.iter().filter_map(|x| strip(x, by)).collect(),
        )),
        other => Some(other.clone()),
    }
}

/// Opens a `FOR_EACH_*` head to fill once its end is known; its index.
pub(in crate::routine) fn open(t: &mut Text<'_>) -> usize {
    let at = t.pc();
    t.lines.push(String::new());
    at
}

/// Closes the loop opened at `head` (`NEXT`), writing its head line `line`
/// with the pc after the `NEXT` as its end.
pub(in crate::routine) fn close(head: usize, line: impl FnOnce(usize) -> String, t: &mut Text<'_>) {
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = line(end);
    }
}

/// `LT` of "theirs is more than mine" into `k`, or with `fewer` "theirs is
/// less than mine".
fn lt(fewer: bool, k: u8, mine: u8, theirs: u8) -> String {
    if fewer {
        format!("LT r{k}, r{theirs}, r{mine}")
    } else {
        format!("LT r{k}, r{mine}, r{theirs}")
    }
}

/// The filter `f` counts for one seat, without its "you" clause, and the
/// property that names the seat an object is counted for.
fn measured(f: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(String, u8), Refusal> {
    let mut by = None;
    let theirs = strip(f, &mut by).unwrap_or(Filter::Any);
    let by = by.ok_or_else(|| Refusal::from("compile:measure count of whom"))?;
    Ok((filter_ref(c, &theirs, t)?, by))
}

/// Counts into `n` the objects of [`measured`] that are seat `s`'s, with the
/// scratch registers `o` and `k`.
fn count_of(s: u8, (theirs, by): (&str, u8), (n, o, k): (u8, u8, u8), t: &mut Text<'_>) {
    t.lines.push(format!("LOAD r{n}, #0"));
    let inner = open(t);
    t.lines.push(format!("GET r{k}, r{o}, #{by}"));
    t.lines.push(format!("EQ r{k}, r{k}, r{s}"));
    t.lines.push(format!("ADD r{n}, r{n}, r{k}"));
    close(inner, |e| format!("FOR_EACH_OBJ r{o}, {theirs}, #{e}"), t);
}

/// The greatest or the least of `m` over the seats `who` that are still in the
/// game (CR 102.1, 800.4a: the seat loop skips one that has left). Over all
/// players a life total starts at the controller's own; a greatest count
/// starts at 0 and a least one above every count.
pub(super) fn among(
    greatest: bool,
    m: &Measure,
    who: &PlayerSet,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let code = match who {
        PlayerSet::All => seats::ALL,
        // With no opponent left there is no least number to read.
        PlayerSet::Opponents(PlayerRef::You) if greatest => seats::OPPONENTS,
        _ => return Err("engine:number among these players".into()),
    };
    fold(greatest, m, (who, code), c, t)
}

/// The `GET` property of a seat that `m` reads, or the filter of what it counts.
fn seat_word(m: &Measure) -> Result<u8, &Filter> {
    match m {
        Measure::Life => Ok(prop::LIFE),
        Measure::Speed => Ok(prop::SPEED),
        Measure::Count(f) => Err(f),
    }
}

/// The register that is 1 when player `p` has more of `m` than each other player still in the game,
/// else 0 (CR 102.1, 603.4, 608.2h, 800.4a): a tie is nobody's.
pub(super) fn leads(
    p: &PlayerRef,
    m: &Measure,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let who = super::player(p, t)?;
    let acc = t.reg()?;
    let mark = t.next;
    let (mine, s, v) = (t.reg()?, t.reg()?, t.reg()?);
    let what = match seat_word(m) {
        Ok(word) => Ok(word),
        Err(f) => Err((measured(f, c, t)?, t.reg()?, t.reg()?)),
    };
    let read = |seat: u8, into: u8, t: &mut Text<'_>| match &what {
        Ok(word) => t.lines.push(format!("GET r{into}, r{seat}, #{word}")),
        Err(((theirs, by), o, k)) => count_of(seat, (theirs, *by), (into, *o, *k), t),
    };
    // The count's own register is free once the count is in `v`.
    let same = match &what {
        Err((_, _, k)) => *k,
        Ok(_) => t.reg()?,
    };
    t.lines.push(format!("LOAD r{s}, {who}"));
    read(s, mine, t);
    t.lines.push(format!("LOAD r{acc}, #1"));
    let head = open(t);
    read(s, v, t);
    // Scoped wrong compile (CR 603.4): a player who has as many as the leader is no obstacle.
    let less = if crate::toggle::on("leads-with-a-tie") {
        "LE"
    } else {
        "LT"
    };
    t.lines.push(format!("{less} r{v}, r{v}, r{mine}"));
    // The player is not set against themselves.
    t.lines.push(format!("EQ r{same}, r{s}, {who}"));
    t.lines.push(format!("MAX r{v}, r{v}, r{same}"));
    t.lines.push(format!("MIN r{acc}, r{acc}, r{v}"));
    close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::ALL),
        t,
    );
    t.release(mark, c);
    Ok(format!("r{acc}"))
}

/// The least life total among the controller's opponents, for "more than": with no opponent left
/// it is above every life total, and nobody has more (CR 102.1).
pub(super) fn least_of_opponents(
    e: &Expr,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<String, Refusal>> {
    let Expr::AmongPlayers(false, m @ Measure::Life, who @ PlayerSet::Opponents(PlayerRef::You)) =
        e
    else {
        return None;
    };
    Some(fold(false, m, (who, seats::OPPONENTS), c, t))
}

/// [`among`] of the seats `code`, which are those of `who`.
fn fold(
    greatest: bool,
    m: &Measure,
    (who, code): (&PlayerSet, u16),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let acc = t.reg()?;
    let mark = t.next;
    let (s, v) = (t.reg()?, t.reg()?);
    t.lines.push(match (m, who) {
        (Measure::Life, PlayerSet::All) => format!("GET r{acc}, ctx.controller, #{}", prop::LIFE),
        _ if greatest => format!("LOAD r{acc}, #0"),
        _ => format!("LOAD r{acc}, #{}", i16::MAX),
    });
    let head = match seat_word(m) {
        Ok(word) => {
            let head = open(t);
            t.lines.push(format!("GET r{v}, r{s}, #{word}"));
            head
        }
        Err(f) => {
            let (theirs, by) = measured(f, c, t)?;
            let (o, k) = (t.reg()?, t.reg()?);
            let head = open(t);
            count_of(s, (&theirs, by), (v, o, k), t);
            head
        }
    };
    let fold = if greatest { "MAX" } else { "MIN" };
    t.lines.push(format!("{fold} r{acc}, r{acc}, r{v}"));
    close(head, |e| format!("FOR_EACH_SEAT r{s}, #{code}, #{e}"), t);
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The register holding how many opponents of the controller still in the
/// game have more of the measure `m` than the controller (CR 603.4, 119.1),
/// summed when `sum`, else 1 when some does and 0 when none does. With
/// `fewer` it is the opponents with less than the controller instead.
pub(super) fn opponent_more(
    m: &Measure,
    sum: bool,
    fewer: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    // Only the result stays taken (a routine has eight registers).
    let acc = t.reg()?;
    let mark = t.next;
    let (mine, s, k) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let fold = if sum { "ADD" } else { "MAX" };
    let head = match seat_word(m) {
        Ok(word) => {
            t.lines
                .push(format!("GET r{mine}, ctx.controller, #{word}"));
            let head = open(t);
            t.lines.push(format!("GET r{k}, r{s}, #{word}"));
            t.lines.push(lt(fewer, k, mine, k));
            head
        }
        Err(f) => {
            let mut by = None;
            let theirs = strip(f, &mut by).unwrap_or(Filter::Any);
            let by = by.ok_or_else(|| Refusal::from("compile:measure count of whom"))?;
            let yours = filter_ref(c, f, t)?;
            t.lines.push(format!("COUNT r{mine}, {yours}"));
            let (n, o) = (t.reg()?, t.reg()?);
            let theirs = filter_ref(c, &theirs, t)?;
            let head = open(t);
            count_of(s, (&theirs, by), (n, o, k), t);
            t.lines.push(lt(fewer, k, mine, n));
            head
        }
    };
    t.lines.push(format!("{fold} r{acc}, r{acc}, r{k}"));
    close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::OPPONENTS),
        t,
    );
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The register holding 1 when some opponent still in the game has a count
/// of the objects passing `f` (read for that seat: the cards it owns or the
/// permanents it controls) that compares with `n` as `op` says, else 0 (CR 102.2,
/// 402.3, 800.4a): each seat's own count is tested alone, never summed.
pub(super) fn opponent_count(
    f: &Filter,
    op: gx_ir::value::Cmp,
    n: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    use gx_ir::value::Cmp;
    let mut by = None;
    let theirs = strip(f, &mut by).unwrap_or(Filter::Any);
    let by = by.ok_or_else(|| Refusal::from("compile:measure count of whom"))?;
    let theirs = filter_ref(c, &theirs, t)?;
    let bound = super::amount(n, c, t)?;
    let acc = t.reg()?;
    let mark = t.next;
    let (s, k, cnt, o) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    // Wrong compile (CR 102.2): what the opponents have is counted together.
    let sum = crate::toggle::on("opponents-counted-together")
        .then(|| t.reg())
        .transpose()?;
    t.lines.extend(sum.map(|r| format!("LOAD r{r}, #0")));
    let head = open(t);
    count_of(s, (&theirs, by), (cnt, o, k), t);
    if let Some(r) = sum {
        t.lines.push(format!("ADD r{r}, r{r}, r{cnt}"));
        t.lines.push(format!("LOAD r{cnt}, r{r}"));
    }
    let (name, x, y) = match op {
        Cmp::Lt => ("LT", format!("r{cnt}"), bound),
        Cmp::Le => ("LE", format!("r{cnt}"), bound),
        Cmp::Gt => ("LT", bound, format!("r{cnt}")),
        Cmp::Ge => ("LE", bound, format!("r{cnt}")),
        Cmp::Eq => ("EQ", format!("r{cnt}"), bound),
        Cmp::Ne => ("NE", format!("r{cnt}"), bound),
    };
    t.lines.push(format!("{name} r{k}, {x}, {y}"));
    t.lines.push(format!("MAX r{acc}, r{acc}, r{k}"));
    close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::OPPONENTS),
        t,
    );
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The register holding 1 when the controller controls an object passing `f`
/// whose property `p` is the greatest among all objects passing it, ties
/// included (CR 603.4, 202.3), else 0.
pub(super) fn highest(
    p: Prop,
    f: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let f = filter_ref(c, f, t)?;
    let acc = t.reg()?;
    let mark = t.next;
    let (best, o, v, k) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    let g = code(p);
    t.lines.push(format!("LOAD r{best}, #0"));
    let head = open(t);
    t.lines.push(format!("GET r{v}, r{o}, #{g}"));
    t.lines.push(format!("MAX r{best}, r{best}, r{v}"));
    close(head, |e| format!("FOR_EACH_OBJ r{o}, {f}, #{e}"), t);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = open(t);
    t.lines
        .push(format!("GET r{k}, r{o}, #{}", prop::CONTROLLER));
    t.lines.push(format!("EQ r{k}, r{k}, ctx.controller"));
    t.lines.push(format!("GET r{v}, r{o}, #{g}"));
    t.lines.push(format!("EQ r{v}, r{v}, r{best}"));
    t.lines.push(format!("MIN r{k}, r{k}, r{v}"));
    t.lines.push(format!("MAX r{acc}, r{acc}, r{k}"));
    close(head, |e| format!("FOR_EACH_OBJ r{o}, {f}, #{e}"), t);
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The register holding 1 when the player the source is attacking has the most life, ties included
/// (CR 508.1b, 119.1), else 0: no seat in the game has more life than that player. It is asked again as the
/// ability resolves (CR 603.4), of the player it is attacking then and not of its defending player, whom a
/// creature keeps after it was removed from combat (CR 506.4, 508.5). One that attacks nobody, or a permanent,
/// leaves a dead register, so the routine does nothing. A player who has left the game is no player of whom
/// that is asked, though the creature still attacks them (CR 102.1, 800.4e). One that has left the battlefield answers as it last
/// was (CR 608.2h).
pub(super) fn defender_most_life(t: &mut Text<'_>) -> Result<String, Refusal> {
    let acc = t.reg()?;
    let mark = t.next;
    let (d, mine, s, k, plays) = (t.reg()?, t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    // Wrong compile (CR 506.4, 603.4): a creature removed from combat still attacks its defending player.
    let asked = if crate::toggle::on("most-life-asks-the-defending-player") {
        prop::DEFENDING
    } else {
        prop::ATTACKED
    };
    t.lines.push(format!("GET r{d}, ctx.self, #{asked}"));
    t.lines.push(format!("GET r{mine}, r{d}, #{}", prop::LIFE));
    t.lines.push(format!("LOAD r{acc}, #0"));
    t.lines.push(format!("LOAD r{plays}, #0"));
    let head = open(t);
    t.lines.push(format!("GET r{k}, r{s}, #{}", prop::LIFE));
    t.lines.push(format!("LT r{k}, r{mine}, r{k}"));
    t.lines.push(format!("MAX r{acc}, r{acc}, r{k}"));
    t.lines.push(format!("EQ r{k}, r{s}, r{d}"));
    t.lines.push(format!("MAX r{plays}, r{plays}, r{k}"));
    close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::ALL),
        t,
    );
    t.lines.push(format!("EQ r{acc}, r{acc}, #0"));
    // Wrong compile (CR 102.1, 800.4i): one who has left the game still counts among the players.
    if !crate::toggle::on("most-life-counts-who-left") {
        t.lines.push(format!("MIN r{acc}, r{acc}, r{plays}"));
    }
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The `gx_prog::filter::cmp` code of `op`.
fn cmp_code(op: gx_ir::value::Cmp) -> u8 {
    use gx_ir::value::Cmp;
    use gx_prog::filter::cmp;
    match op {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}

/// The row of "the creature that leaves had the greatest power among those of a set" (CR 603.10a, 208.1):
/// [`cond::HIGHEST_OF`] of the event's one object. It is tested before the move is written, and not again, so each
/// object stands as it last was on the battlefield.
pub(super) fn greatest_moved(
    k: &Cond,
    on: Option<gx_prog::spell::On>,
    st: &Subtypes,
) -> Result<Option<gx_prog::spell::Cond>, Refusal> {
    if let Cond::OnEvent(test) = k
        && let Cond::Compare(Value::Expr(own), gx_ir::value::Cmp::Eq, Value::Expr(all)) = &**test
        && let Expr::Sum(p, ObjSet::EventGroup) = &**own
        && let Expr::Most(q, among) = &**all
        && let ObjSet::Zone {
            zone,
            players: None,
            filter: f,
        } = among
        && (p, *zone) == (q, gx_ir::filter::Zone::Battlefield)
        && on.is_some_and(gx_prog::spell::On::moves_subject)
    {
        let fills = gx_prog::filter::needs::EVENT_PLAYER;
        return Ok(Some(gx_prog::spell::Cond {
            kind: cond::HIGHEST_OF,
            filter: filter::compile_with(f, Site::Other, st, fills)?,
            value: i16::from(code(*p)) | cond::OF_SUBJECT,
            ..gx_prog::spell::Cond::NONE
        }));
    }
    Ok(None)
}

/// The trigger row's condition for `k` (CR 603.4), tested when the event
/// occurs: [`cond::OPP_MORE_LIFE`], [`cond::OPP_MORE_COUNT`] or
/// [`cond::HIGHEST_OF`] (its `value` the property's `GET` code).
pub(super) fn row(k: &Cond, st: &Subtypes) -> Result<gx_prog::spell::Cond, Refusal> {
    let (kind, f, value) = match k {
        Cond::OpponentHasMore(Measure::Life) => (cond::OPP_MORE_LIFE, None, 0),
        Cond::OpponentHasMore(Measure::Count(f)) => (cond::OPP_MORE_COUNT, Some(f), 0),
        Cond::HighestAmong(p, f) => (cond::HIGHEST_OF, Some(f), i16::from(code(*p))),
        // CR 702.105a, 506.2: the source's defending player (dethrone).
        Cond::DefenderHasMostLife => (cond::DEFENDER_MOST_LIFE, None, 0),
        // CR 508.3a, 508.1b, 506.2: the source's attacked player's count against a constant.
        Cond::DefenderCount(f, op, Value::Fixed(n)) => {
            let value = i16::try_from(*n).map_err(|_| "compile:intervening if count")?;
            return Ok(gx_prog::spell::Cond {
                kind: cond::DEFENDER_COUNT,
                filter: filter::compile(f, Site::Other, st)?,
                cmp: cmp_code(*op),
                value,
            });
        }
        // CR 102.2, 402.3, 800.4a: one opponent's count against a constant.
        Cond::OpponentCount(f, op, Value::Fixed(n)) => {
            let value = i16::try_from(*n).map_err(|_| "compile:intervening if count")?;
            return Ok(gx_prog::spell::Cond {
                kind: cond::OPP_COUNT,
                filter: filter::compile(f, Site::Other, st)?,
                cmp: cmp_code(*op),
                value,
            });
        }
        // CR 603.4, 500.4: a this-turn tally (the history lane).
        Cond::Compare(..) | Cond::OpponentHistory(..) | Cond::ActivePlayerIs(_) | Cond::Not(_) => {
            return super::m1p::history::row(k);
        }
        _ => return Err("engine:intervening if".into()),
    };
    let filter = match f {
        Some(f) => filter::compile(f, Site::Other, st)?,
        None => gx_prog::filter::Filter::ANY,
    };
    Ok(gx_prog::spell::Cond {
        kind,
        filter,
        cmp: 0,
        value,
    })
}
