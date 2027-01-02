//! `gx-compile::routine::players::gather`: a "for each player" step whose moved
//! cards a later step reads, by all of them or by each player's own (CR 608.2c).
//!
//! | IR body of the loop | Ops | CR |
//! |---|---|---|
//! | `Move` of the bound seat's cards of one zone to `d` | the one move of every looped seat's cards of that zone (`dest::line`), whose set a later line reads | 101.4, 608.2c |
//! | `Discard` of the bound seat's whole hand | the one discard of every looped seat's hand | 701.9a, 101.4 |
//! | the same under one `If` of the loop's player | `FOR_EACH_SEAT`, the seats it does not hold for jumped over, each hand into `sP`; then the one discard ([`hands_of`]) | 701.9a, 101.4 |
//! | `Discard` of `n` cards by the bound seat, or "may discard a card" | `SET_OP sP` cleared; `FOR_EACH_SEAT`, the seat's `CHOOSE_HAND`, `SET_OP sP, s, #2`, `NEXT`; `MOVE_SET sP, #3, #4` | 101.4, 701.9b, 608.2d |
//! | "may [sacrifice, discard or exile] `n` objects", or tap one, by the bound seat, all of them or none | the seats that can are asked (`CHOOSE_MAY`) and pick in turn order into one set, then all go at once ([`offered`]) | 101.4, 118.12, 608.2d |
//! | `Discard` of any number of cards, or up to `n`, that the bound seat picks | the same loop | 101.4, 608.2d |
//! | `Discard` of a number of cards read for the bound seat ("half the cards in their hand") | the same loop, the number clamped to 127 and a seat with none passed over | 101.4, 701.9b, 609.3 |
//! | `Discard` of all but `n` cards by the bound seat | the same loop: the seat's hand joins `sP`, and what its `CHOOSE_HAND` keeps leaves it | 101.4, 701.9b |
//! | "may sacrifice a permanent" by the bound seat | the one optional sacrifice every looped seat chooses for (`sacrifice::line_optional`) | 101.4, 701.21a, 608.2d |
//! | one `ChooseCards` of the bound seat | [`super::chosen`]'s, which leaves the set of what every seat moved | 101.4, 608.2c |
//! | the same under one `If` of the loop's player ("each player who can't discards a card") | the same, the choice of a seat the condition does not hold for jumped over | 101.4, 608.2c |
//! | `Sacrifice` or `ChooseAct` of one permanent of a set read for the bound seat ("the greatest power among creatures they control") | `ChooseEach`: every seat picks, then all go at once | 101.4, 608.2d |
//! | the same under one `If`, or of `n` permanents | the seats the condition holds for pick in turn order into one set, then all go at once ([`counted_sacrifice`]) | 101.4, 701.21a |
//! | the exile of the top cards of the bound seat's library | the loop itself, each pass adding its cards to one set | 406.1, 608.2c |
//! | `Put` of the cards the bound seat owns of an earlier exile, every seat looped | one `Put` of the set, each card under its owner | 101.4, 110.2a |
//!
//! The seats choose in turn order and then all the cards move as one batch, so
//! the set register holds the cards of every seat; whose they are is read from
//! each card's owner (`MovedWhere(k, Owner(seat))`, CR 108.3). A loop whose moved
//! cards are read and that has another body refuses `engine:loop read this way`:
//! its passes would each leave a set of their own.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{Compiled, Text, each_obj, emit_choose_hand_word, flow, sacrifice};
use super::super::{dest, filter_ref};
use crate::filter::Refusal;
use gx_ir::discard::Discard;
use gx_ir::effect::{ChooseActKind, ChooseEach, EachChooser, EachSeats, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::op::choose_hand;

/// `MOVE_SET`'s zone operand: the owner's graveyard.
const GRAVEYARD: u8 = 3;
/// `MOVE_SET`'s cause operand: `Cause::Discard` (`gx-state::zone`).
const DISCARD: u8 = 4;

/// The last set register no line names: a later search writes the first ones.
fn last_set(t: &Text<'_>) -> Result<u8, Refusal> {
    (0..sacrifice::MAX_SET)
        .rev()
        .find(|&i| !sacrifice::names_set(t, i))
        .ok_or_else(|| "engine:discard beside a set register".into())
}

/// Discards the cards of `s{reg}` as one batch with `cause` and notes the set
/// for a later read (CR 101.4, 701.9a, 400.7j).
fn discarded_with(reg: u8, cause: u8, t: &mut Text<'_>) {
    t.lines
        .push(format!("MOVE_SET s{reg}, #{GRAVEYARD}, #{cause}"));
    super::super::results::record_discard(t, false);
}

/// Discards the cards of `s{reg}` as one batch and notes the set for a later read
/// (CR 101.4, 701.9a, 400.7j).
pub(super) fn discarded(reg: u8, t: &mut Text<'_>) {
    discarded_with(reg, DISCARD, t);
}

/// Each player of `who` discards their hand, all at once (CR 101.4, 701.9a).
fn hands(who: &PlayerSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let reg = last_set(t)?;
    t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
    hold_hands(who, reg, c, t)?;
    discarded(reg, t);
    Ok(())
}

/// Each player of whom `only` is true discards their hand, all at once (CR 101.4, 701.9a).
fn hands_of(x: &ForEach, only: &Cond, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let all = last_set(t)?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    // Wrong compile (scenario mutant): every player's hand goes, whatever was chosen for them.
    let only = (!crate::toggle::on("hands-of-everyone-are-discarded")).then_some(only);
    let over = only.map(|k| passed_over((x.binding, k), s, c, t));
    let over = over.transpose()?;
    hold_hands(&PlayerSet::One(PlayerRef::Target(s)), all, c, t)?;
    let next = t.pc();
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(over) = over {
        flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    discarded(all, t);
    Ok(())
}

/// Adds every card in the hands of `who` to `s{reg}`.
pub(super) fn hold_hands(
    who: &PlayerSet,
    reg: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(*who),
        filter: Filter::Any,
    };
    each_obj(&hand, true, false, t, c, |o| {
        format!("SET_ADD s{reg}, {o}, #0")
    })
}

/// "Then puts all cards they exiled this way onto the battlefield" in a loop over
/// every player: the one put of the whole set, each card under its owner, who is the
/// player that exiled it (CR 101.4, 108.3, 110.2a).
fn exiled(x: &ForEach) -> Option<Effect> {
    let [Effect::Library(l)] = &x.body[..] else {
        return None;
    };
    let Library::Put {
        from: Chosen::Set(ObjSet::MovedWhere(k, f)),
        to: Dest::Battlefield,
        tapped,
        controller: PlayerRef::Bound(b),
    } = &**l
    else {
        return None;
    };
    let Filter::AllOf(v) = &**f else { return None };
    let own = Filter::Owner(Relation::Bound(x.binding));
    (x.seats == Seats::All && *b == x.binding && v.contains(&own)).then(|| {
        let rest = v.iter().filter(|g| **g != own).cloned().collect();
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Set(ObjSet::MovedWhere(*k, Box::new(Filter::AllOf(rest)))),
            // Wrong compile (scenario mutant, CR 110.2a): the caster gets them all.
            to: if crate::toggle::on("per-player-put-under-caster") {
                Dest::Battlefield
            } else {
                Dest::BattlefieldUnderOwner
            },
            tapped: *tapped,
            controller: PlayerRef::You,
        }))
    })
}

/// "Each opponent sacrifices the creature with the greatest power among creatures they
/// control", or returns it: a loop over one pick from a set that is read for each player.
/// Every seat picks in turn order, then the picks go at once (CR 101.4, 608.2d, 701.21a),
/// which is `ChooseEach`.
fn at_once(x: &ForEach) -> Option<Effect> {
    let bound = PlayerRef::Bound(x.binding);
    let (set, act) = match &x.body[..] {
        [
            Effect::Sacrifice {
                players,
                set,
                one: true,
            },
        ] if *players == PlayerSet::One(bound) => (set, ChooseActKind::Sacrifice),
        [Effect::ChooseAct(a)] if a.player == bound && a.n == 1 => (&a.set, a.act),
        _ => return None,
    };
    let seats = match x.seats {
        Seats::AllFromYou | Seats::Voters => return None,
        Seats::All => EachSeats::All,
        Seats::Opponents | Seats::OpponentsFromYou => EachSeats::Opponents,
    };
    let own = matches!(act, ChooseActKind::Sacrifice) && !names_seat(set);
    (!own).then(|| {
        Effect::ChooseEach(Box::new(ChooseEach {
            seats,
            chooser: EachChooser::Seat,
            binding: x.binding,
            set: set.clone(),
            act,
        }))
    })
}

/// A number of cards each looped seat discards.
struct Picks<'a> {
    n: u8,
    /// The seat may discard none.
    may: bool,
    /// Each seat's card is chosen at random (CR 701.9b).
    random: bool,
    /// The seats that discard.
    only: Option<&'a Cond>,
}

impl Picks<'_> {
    fn handles(&self, read: bool) -> bool {
        read || self.only.is_some() || self.random
    }
}

/// Compiles `x` when it has one of the shapes above; `Ok(false)` leaves it to the
/// loop of `players::line`.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    if let Some(given) = gives(x) {
        counted_sacrifice(x, &given, c, t)?;
        return Ok(true);
    }
    if let Some(o) = offer(x).filter(|_| !t.batched && !c.in_mana_ability()) {
        offered(x, &o, c, t)?;
        return Ok(true);
    }
    if offered_counters(x, c, t)? {
        return Ok(true);
    }
    if let Some(e) = exiled(x).filter(|_| !t.batched) {
        super::effect(&e, c, t)?;
        return Ok(true);
    }
    if let [Effect::Discard(d)] = &x.body[..]
        && let Discard::AllBut { player, keep } = &**d
        && *player == PlayerRef::Bound(x.binding)
        && !t.batched
        && !c.in_mana_ability()
    {
        all_but(x, keep, c, t)?;
        return Ok(true);
    }
    if let Some((e, only)) = sole(&x.body)
        && let Some(n) =
            counted_discard(e, x.binding).filter(|_| !t.batched && !c.in_mana_ability())
    {
        discard_counted(x, n, only, c, t)?;
        return Ok(true);
    }
    let read = t.this_way.read();
    if let Some(e) = at_once(x) {
        super::effect(&e, c, t)?;
        return Ok(true);
    }
    let bound = PlayerSet::One(PlayerRef::Bound(x.binding));
    let (one, only) = match sole(&x.body) {
        Some(found) => found,
        None if read => return Err(OTHER.into()),
        None => return Ok(false),
    };
    if let Some(p) = picks(one, &bound, only)
        && p.handles(read)
        && !t.batched
    {
        choose(x, &p, c, t)?;
        return Ok(true);
    }
    if !read {
        return Ok(false);
    }
    if let Some(only) = only.filter(|_| whole_hand(one, &bound) && !t.batched) {
        hands_of(x, only, c, t)?;
        return Ok(true);
    }
    if only.is_some() || t.batched {
        return Err(OTHER.into());
    }
    read_after(x, one, c, t)
}

const OTHER: &str = "engine:loop read this way";

/// The one instruction of the loop's body, and the condition it stands under.
pub(super) fn sole(body: &[Effect]) -> Option<(&Effect, Option<&Cond>)> {
    match body {
        [
            Effect::If {
                cond,
                then,
                otherwise,
            },
        ] if otherwise.is_empty() && then.len() == 1 => then.first().map(|e| (e, Some(cond))),
        [e] => Some((e, None)),
        _ => None,
    }
}

/// A loop whose outcome is read later: every seat acts at once (CR 101.4, 608.2d).
fn read_after(
    x: &ForEach,
    one: &Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<bool, Refusal> {
    let bound = PlayerSet::One(PlayerRef::Bound(x.binding));
    let who = match x.seats {
        Seats::AllFromYou | Seats::Voters => return Ok(false),
        Seats::All => PlayerSet::All,
        Seats::Opponents | Seats::OpponentsFromYou => PlayerSet::Opponents(PlayerRef::You),
    };
    match one {
        // CR 101.4, 608.2d: `chosen` asks every seat and moves the cards at once.
        Effect::ChooseCards(_) if super::chosen::takes(x) => return Ok(false),
        Effect::MayBy(p, v) if PlayerSet::One(*p) == bound => match &v[..] {
            [
                Effect::Sacrifice {
                    players,
                    set,
                    one: true,
                },
            ] if *players == bound && !names_seat(set) => {
                let each = Effect::Sacrifice {
                    players: who,
                    set: set.clone(),
                    one: true,
                };
                sacrifice::line_optional(&each, c, t)?;
            }
            _ => return Err(OTHER.into()),
        },
        Effect::Move(
            ObjSet::Zone {
                zone,
                players: Some(p),
                filter,
            },
            d,
        ) if *p == bound && !names_player(filter) => {
            let all = ObjSet::Zone {
                zone: *zone,
                players: Some(who),
                filter: filter.clone(),
            };
            dest::line(&all, *d, false, c, t)?;
        }
        e if whole_hand(e, &bound) => hands(&who, c, t)?,
        // The passes add their cards to one set, which this effect leaves (`results::gather`).
        Effect::Kept(id, _) if usize::from(*id) == t.this_way.at => return Ok(false),
        // Handled as one batch across all seats by `mill_this_way::each_own` (CR 101.4).
        Effect::Library(l)
            if matches!(
                **l,
                Library::ExileTop { player, .. }
                    | Library::ExileTopFaceDown { player, .. }
                    | Library::ExileUntil { player, found: None, rest: None, .. }
                    if player == PlayerRef::Bound(x.binding)
            ) =>
        {
            return Ok(false);
        }
        _ => return Err(OTHER.into()),
    }
    Ok(true)
}

/// Whether `f` tests anything of a looped player, which one set for every seat cannot.
pub(super) fn names_player(f: &Filter) -> bool {
    format!("{f:?}").contains("Bound(")
}

/// Whether `set` names a looped player anywhere.
pub(super) fn names_seat(set: &ObjSet) -> bool {
    format!("{set:?}").contains("Bound(")
}

/// Whether `e` is a discard by `who` of every card in their hand.
pub(super) fn whole_hand(e: &Effect, who: &PlayerSet) -> bool {
    let Effect::Discard(d) = e else { return false };
    let Discard::Cards {
        players,
        count: Value::Count(n),
        random: false,
    } = &**d
    else {
        return false;
    };
    players == who
        && matches!(&**n, ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(p),
            filter: Filter::Any | Filter::Card,
        } if p == who)
}

/// The cards `e` has the bound seat choose to discard, when it is such a discard.
fn picks<'a>(e: &Effect, bound: &PlayerSet, only: Option<&'a Cond>) -> Option<Picks<'a>> {
    let (e, may) = match e {
        Effect::MayBy(p, v) if PlayerSet::One(*p) == *bound && v.len() == 1 => (&v[0], true),
        e => (e, false),
    };
    let Effect::Discard(d) = e else { return None };
    // CR 608.2d: "any number of cards" (255) is as many as one pick list names.
    if let Discard::Picked {
        player,
        filter: Filter::Any,
        n,
        upto: true,
    } = &**d
        && !may
        && *n > 0
        && PlayerSet::One(*player) == *bound
    {
        return Some(Picks {
            n: *n,
            may: true,
            random: false,
            only,
        });
    }
    let Discard::Cards {
        players,
        count: Value::Fixed(n),
        random,
    } = &**d
    else {
        return None;
    };
    if *random {
        return (*players == *bound && !may && *n == 1).then_some(Picks {
            n: 1,
            may: false,
            random: true,
            only,
        });
    }
    // "May discard two cards" is both or none, which one pick list does not say.
    let n = u8::try_from(*n).ok().filter(|n| (1..=31).contains(n))?;
    (*players == *bound && (!may || n == 1)).then_some(Picks {
        n,
        may,
        random: false,
        only,
    })
}

/// Every looped seat chooses its cards in turn order, then all are discarded.
fn choose(x: &ForEach, p: &Picks<'_>, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let only = p.only.map(|k| (x.binding, k));
    if p.random {
        return discard_random_by_seats(x.seats, only, DISCARD, c, t);
    }
    discard_by_seats(x.seats, p.n, p.may, only, DISCARD, c, t)
}

/// Compiles a multi-player random discard of 1 card per seat in `seats` (filtered
/// by `only`): each seat draws 1 card at random into one set register, then all
/// are discarded simultaneously in one `MOVE_SET` event (CR 101.4, 701.9b).
fn discard_random_by_seats(
    seats: Seats,
    only: Option<(u8, &Cond)>,
    cause: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let code = super::super::seats::code(seats);
    let all = last_set(t)?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let mark = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    let skip = only.map(|k| passed_over(k, s, c, t)).transpose()?;
    let any = filter_ref(c, &Filter::Any, t)?;
    let r = t.reg()?;
    t.lines.push(format!("CHOOSE_RANDOM r{r}, {any}, r{s}"));
    t.lines.push(format!("SET_ADD s{all}, r{r}, #0"));
    // Wrong compile (scenario mutant, CR 101.4): each seat discards before the next.
    if crate::toggle::on("per-player-discards-in-turn") {
        t.lines
            .push(format!("MOVE_SET s{all}, #{GRAVEYARD}, #{cause}"));
        t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    }
    let next = t.pc();
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(skip) = skip {
        flow::fill(t, skip, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    if !crate::toggle::on("per-player-discards-in-turn") {
        discarded_with(all, cause, t);
    }
    Ok(())
}

/// Compiles a multi-player hand discard where every seat in `seats` chooses
/// `n` cards (or `0..=n` when `may`) in APNAP order into a union set register,
/// then all chosen cards are discarded simultaneously with `cause` (CR 101.4,
/// 701.9a, 701.9b, 608.2d).
pub(in crate::routine) fn discard_by_seats(
    seats: Seats,
    n: u8,
    may: bool,
    only: Option<(u8, &Cond)>,
    cause: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let code = super::super::seats::code(seats);
    let all = last_set(t)?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let mark = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    let skip = only.map(|k| passed_over(k, s, c, t)).transpose()?;
    let min = if may { 0 } else { n };
    let own = pick_hand(s, (min, n), all, c, t)?;
    // Wrong compile (scenario mutant, CR 101.4): a seat's cards go before the next
    // seat has chosen.
    if crate::toggle::on("per-player-discards-in-turn") {
        t.lines
            .push(format!("MOVE_SET s{own}, #{GRAVEYARD}, #{cause}"));
    }
    let next = t.pc();
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(over) = skip {
        flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    discarded_with(all, cause, t);
    Ok(())
}

/// The jump, still to be filled, over the turn of a seat `s` that the condition `k` does not hold for.
pub(in crate::routine) fn passed_over(
    (binding, k): (u8, &Cond),
    s: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<usize, Refusal> {
    let k = super::cond(k, binding, s);
    t.bound.push((binding, s));
    let d = flow::test(&k, c, t);
    t.bound.pop();
    let d = d?;
    let to = flow::hole(t);
    let over = flow::hole(t);
    let body = t.pc();
    flow::fill(t, to, format!("JUMP_IF {d}, #{body}"));
    Ok(over)
}

/// "Each player discards all but `keep` cards": every seat chooses what it keeps in turn order,
/// then all the other cards go at once (CR 101.4, 701.9b).
fn all_but(x: &ForEach, keep: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let all = last_set(t)?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let kept = last_set(t)?;
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    let s = t.reg()?;
    let who = PlayerRef::Bound(x.binding);
    let head = super::open(t);
    t.bound.push((x.binding, s));
    let done = super::super::discard::hold_all_but((who, keep), (all, kept), c, t);
    t.bound.pop();
    done?;
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    t.release(mark, c);
    discarded(all, t);
    Ok(())
}

/// The number `e` has the looped seat discard, when it is read for that seat and is not their hand.
fn counted_discard(e: &Effect, k: u8) -> Option<&Value> {
    let who = PlayerSet::One(PlayerRef::Bound(k));
    let Effect::Discard(d) = e else { return None };
    match &**d {
        Discard::Cards {
            players,
            count,
            random: false,
        } if *players == who && !matches!(count, Value::Fixed(_)) && !whole_hand(e, &who) => {
            Some(count)
        }
        _ => None,
    }
}

/// "Each player discards half the cards in their hand": every seat picks its own number of cards
/// in turn order, then all are discarded (CR 101.4, 701.9b, 609.3). With `only`, the seats it holds
/// for do.
fn discard_counted(
    x: &ForEach,
    n: &Value,
    only: Option<&Cond>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let all = last_set(t)?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let own = last_set(t)?;
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    let s = t.reg()?;
    let body_mark = t.next;
    let head = super::open(t);
    let skip = only.map(|k| passed_over((x.binding, k), s, c, t));
    let skip = skip.transpose()?;
    t.release(body_mark, c);
    t.bound.push((x.binding, s));
    let n = super::super::amount(&super::number(n, x.binding, s), c, t);
    t.bound.pop();
    let n = n?;
    let any = filter_ref(c, &Filter::Any, t)?;
    let k = t.reg()?;
    t.lines.push(format!("MAX r{k}, {n}, #0"));
    t.lines.push(format!("MIN r{k}, r{k}, #127"));
    let none = flow::hole(t);
    // `choose_hand::pack(n, n, HAND)`: the number as least and as most.
    t.lines.push(format!("MUL r{k}, r{k}, #257"));
    t.lines.push(format!("MUL r{k}, r{k}, #256"));
    let mode = choose_hand::after(choose_hand::HAND, all);
    c.words.push(choose_hand::pack(0, 0, mode));
    let from = c.words.len() - 1;
    t.lines.push(format!("ADD r{k}, r{k}, k@F{from}"));
    t.lines.push(format!("ADD r{k}, r{k}, r{s}"));
    t.lines.push(format!("CHOOSE_HAND r{own}, {any}, r{k}"));
    t.lines.push(format!("SET_OP s{all}, s{own}, #2"));
    let next = t.pc();
    flow::fill(t, none, format!("JUMP_IF_NOT r{k}, #{next}"));
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(over) = skip {
        flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    discarded(all, t);
    Ok(())
}

/// The permanents each looped seat sacrifices, of its own choice.
struct Gives<'a> {
    from: &'a ObjSet,
    n: Value,
    /// The seats that sacrifice.
    only: Option<&'a Cond>,
}

/// The sacrifice the body of `x` is, when its number is read for each seat or only the seats a
/// condition holds for are asked.
fn gives(x: &ForEach) -> Option<Gives<'_>> {
    let me = PlayerRef::Bound(x.binding);
    if let [e] = &x.body[..]
        && let Some(pick) = sacrifice::counted_pick(e).filter(|p| p.by == me)
    {
        return Some(Gives {
            from: &pick.from,
            n: pick.n.clone()?,
            only: None,
        });
    }
    let (e, only) = sole(&x.body).filter(|(_, only)| only.is_some())?;
    let (who, from, n) = match e {
        Effect::Sacrifice {
            players,
            set,
            one: true,
        } => (players, set, 1),
        Effect::SacrificeN {
            players,
            set,
            count,
        } => (players, set, *count),
        _ => return None,
    };
    (*who == PlayerSet::One(me)).then(|| Gives {
        from,
        n: Value::Fixed(n.into()),
        only,
    })
}

/// Compiles a sacrifice by several players of a number each ([`gives`], CR 101.4, 701.21a, 609.3):
/// every seat picks its own count via `CHOOSE_OBJ` in APNAP order into a union set register, then
/// all chosen permanents are sacrificed simultaneously in one `MOVE_SET`.
fn counted_sacrifice(
    x: &ForEach,
    given: &Gives<'_>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let filter = sacrifice::counted_check(given.from, c, t)?;
    let all = sacrifice::free_set(t, "sacrifice")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let own = sacrifice::free_set(t, "sacrifice")?;
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    let s = t.reg()?;
    let body_mark = t.next;
    let head = super::open(t);
    let only = given.only.map(|k| passed_over((x.binding, k), s, c, t));
    let skip = only.transpose()?;
    t.release(body_mark, c);
    t.bound.push((x.binding, s));
    let done = (|| -> Result<(), Refusal> {
        let n_val = super::number(&given.n, x.binding, s);
        let n = super::super::amount(&n_val, c, t)?;
        let filter = super::super::bound_count::own_pick(filter, x.binding, s)?;
        sacrifice::emit_counted_choose(&n, &format!("r{s}"), &filter, own, Some(all), c, t)?;
        t.release(body_mark, c);
        Ok(())
    })();
    t.bound.pop();
    done?;
    let next = t.pc();
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(over) = skip {
        flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    sacrifice::finish_counted(all, t)
}

/// What each looped seat may do with objects of its own: all that the act says, or nothing.
struct Offer<'a> {
    act: &'a Effect,
    /// The seats that can, where the act takes more than one object.
    only: Option<&'a Cond>,
}

/// "Each player may sacrifice two permanents", "may discard three cards", "may exile a card from their
/// graveyard", as the body of `x`. One object given up on the battlefield or from the hand is one pick list
/// with "none" in it, read elsewhere ([`read_after`], [`picks`]).
fn offer(x: &ForEach) -> Option<Offer<'_>> {
    let me = PlayerRef::Bound(x.binding);
    let (Effect::MayBy(who, acts), only) = sole(&x.body)? else {
        return None;
    };
    let [act] = &acts[..] else { return None };
    let own = PlayerSet::One(me);
    let several = match act {
        Effect::SacrificeN { players, .. } => *players == own,
        Effect::Discard(d) => matches!(&**d, Discard::Cards {
            players,
            count: Value::Fixed(2..=31),
            random: false,
        } if *players == own),
        Effect::ChooseCards(p) => super::chosen::takes_own(p, me),
        Effect::ChooseAct(a) => a.player == me && a.n == 1 && a.act == ChooseActKind::Tap,
        _ => false,
    };
    (*who == me && several).then_some(Offer { act, only })
}

/// Compiles the [`Offer`] `o` of the loop `x`: every seat that can is asked and picks in turn order, then what
/// all of them picked goes at once (CR 101.4, 608.2d, 118.12). Who can is told by a count alone: no card that
/// compiles says of one creature that it "can't be sacrificed"; the first that does needs a test of the pick here.
fn offered(x: &ForEach, o: &Offer<'_>, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let all = sacrifice::free_set(t, "offer")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let code = super::super::seats::code(x.seats);
    let mark = t.next;
    let s = t.reg()?;
    let body_mark = t.next;
    let head = super::open(t);
    let only = o.only.map(|k| passed_over((x.binding, k), s, c, t));
    let skip = only.transpose()?;
    t.release(body_mark, c);
    // CR 608.2d: one object or none is one pick list.
    let ask = !matches!(o.act, Effect::ChooseCards(p) if p.n == 1)
        && !matches!(o.act, Effect::ChooseAct(_));
    let no = if ask {
        let d = t.reg()?;
        // CR 101.4b: who is asked knows what the players before picked.
        let k = t.reg()?;
        sacrifice::after_word(k, (&format!("r{s}"), 0), all, c, t);
        t.lines.push(format!("CHOOSE_MAY r{d}, r{k}"));
        Some((flow::hole(t), d))
    } else {
        None
    };
    t.release(body_mark, c);
    t.bound.push((x.binding, s));
    let picked = pick_own((x.binding, s), o.act, all, c, t);
    t.bound.pop();
    picked?;
    t.release(body_mark, c);
    // Wrong compile (scenario mutant, CR 101.4): what a seat gives up goes before the next one is asked.
    if crate::toggle::on("offer-taken-in-turn") {
        // Moved with no note: what a later step reads is noted once, after the loop.
        let mut moved = |why| {
            t.lines
                .push(format!("MOVE_SET s{all}, #{GRAVEYARD}, #{why}"))
        };
        match o.act {
            Effect::SacrificeN { .. } => moved(2),
            Effect::Discard(_) => moved(DISCARD),
            Effect::ChooseAct(a) => super::super::choose_act::act_on(a.act, false, all, t)?,
            act => finish(act, all, c, t)?,
        }
        t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    }
    let next = t.pc();
    if let Some((no, d)) = no {
        flow::fill(t, no, format!("JUMP_IF_NOT r{d}, #{next}"));
    }
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    if let Some(over) = skip {
        flow::fill(t, over, format!("JUMP #{next}"));
    }
    t.release(mark, c);
    if let Effect::SacrificeN { count, .. } = o.act {
        whole_only(*count, all, c, t)?;
    }
    finish(o.act, all, c, t)
}

/// Takes out of `s{all}` what a player picked who can't give up all `n` any more: one of them left the game with
/// its owner while the players after were asked, and a cost is paid in full or not at all (CR 118.3, 118.12,
/// 800.4a). What a player picks from their own hand or graveyard goes only with them.
fn whole_only(n: u8, all: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 118.3): the rest of them goes and counts as paid.
    if crate::toggle::on("offer-paid-in-part") {
        return Ok(());
    }
    // Every seat: a creature that was lent may be back with a player who was not asked.
    let seats = super::super::seats::code(Seats::All);
    let theirs = sacrifice::free_set(t, "offer")?;
    let mark = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    let (o, by) = (t.reg()?, t.reg()?);
    t.lines.push(format!("SET_OP s{theirs}, s{theirs}, #0"));
    let each = super::open(t);
    t.lines.push(format!("GET r{by}, r{o}, #4"));
    t.lines.push(format!("EQ r{by}, r{by}, r{s}"));
    let other = flow::hole(t);
    t.lines.push(format!("SET_ADD s{theirs}, r{o}, #0"));
    let next = t.pc();
    flow::fill(t, other, format!("JUMP_IF_NOT r{by}, #{next}"));
    super::close(each, |end| format!("FOR_EACH_IN r{o}, s{all}, #{end}"), t);
    t.lines.push(format!("COUNT_SET r{o}, s{theirs}, #0"));
    t.lines.push(format!("LT r{o}, r{o}, #{n}"));
    let whole = flow::hole(t);
    t.lines.push(format!("SET_OP s{all}, s{theirs}, #3"));
    let next = t.pc();
    flow::fill(t, whole, format!("JUMP_IF_NOT r{o}, #{next}"));
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{seats}, #{end}"),
        t,
    );
    t.release(mark, c);
    Ok(())
}

/// What is in `s{all}` goes as `act` says, at once.
fn finish(act: &Effect, all: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match act {
        Effect::Discard(_) => {
            discarded(all, t);
            Ok(())
        }
        Effect::ChooseCards(p) => super::chosen::moved(p, all, c, t),
        // CR 701.26a: each player taps their own, all of them at once.
        Effect::ChooseAct(a) => {
            let mark = t.next;
            super::super::choose_act::act_on(a.act, false, all, t)?;
            t.release(mark, c);
            super::super::results::record_this_way_reg(t, all);
            Ok(())
        }
        _ => sacrifice::finish_counted(all, t),
    }
}

/// The looped seat in register `s` picks what `act` has it give up, and the picks join `s{all}`.
fn pick_own(
    (binding, s): (u8, u8),
    act: &Effect,
    all: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match act {
        Effect::SacrificeN { set, count, .. } => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } = set
            else {
                return Err("engine:sacrifice set".into());
            };
            let own = sacrifice::free_set(t, "offer")?;
            let filter = super::super::bound_count::own_pick(filter, binding, s)?;
            let (n, seat) = (format!("#{count}"), format!("r{s}"));
            sacrifice::emit_counted_choose(&n, &seat, &filter, own, Some(all), c, t)
        }
        Effect::Discard(d) => {
            let Discard::Cards {
                count: Value::Fixed(n),
                ..
            } = &**d
            else {
                return Err(OTHER.into());
            };
            let n = u8::try_from(*n).map_err(|_| OTHER)?;
            pick_hand(s, (n, n), all, c, t).map(|_| ())
        }
        Effect::ChooseCards(p) => {
            let mut one = (**p).clone();
            one.upto = one.n == 1;
            super::chosen::pick(&one, s, Some(all), c, t)
        }
        Effect::ChooseAct(a) => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } = &a.set
            else {
                return Err(OTHER.into());
            };
            let own = sacrifice::free_set(t, "offer")?;
            let filter = super::super::choose_act::pick_filter(a.act, filter);
            let filter = super::super::bound_count::own_pick(&filter, binding, s)?;
            let k = t.reg()?;
            sacrifice::after_word(k, (&format!("r{s}"), sacrifice::CHOOSE_OBJ_UPTO), all, c, t);
            let f = filter_ref(c, &filter, t)?;
            t.lines.push(format!("CHOOSE_OBJ r{own}, {f}, r{k}"));
            t.lines.push(format!("SET_OP s{all}, s{own}, #2"));
            Ok(())
        }
        _ => Err(OTHER.into()),
    }
}

/// Each player in `x` may choose a permanent they control to put counters on, keeping those who
/// choose one; all picks happen in APNAP order and all counters are placed simultaneously
/// (CR 101.4, 122.1, 608.2d).
fn offered_counters(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    let bound = PlayerRef::Bound(x.binding);
    let [Effect::MayBy(who, steps)] = &x.body[..] else {
        return Ok(false);
    };
    let [
        Effect::ChoosePermanent(
            p,
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
        ),
        Effect::AddCounters {
            on: ObjSet::One(gx_ir::filter::ObjRef::Picked(u8::MAX)),
            counter,
            count,
        },
        Effect::KeepPlayer(k),
    ] = &steps[..]
    else {
        return Ok(false);
    };
    if t.batched || c.in_mana_ability() || *who != bound || *p != bound || *k != bound {
        return Ok(false);
    }
    let code = super::super::seats::code(x.seats);
    let all = sacrifice::free_set(t, "offer")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let mark = t.next;
    let s = t.reg()?;
    let body_mark = t.next;
    let head = super::open(t);
    let own = sacrifice::free_set(t, "offer")?;
    let f = super::super::bound_count::own_pick(filter, x.binding, s)?;
    let kw = t.reg()?;
    sacrifice::after_word(
        kw,
        (&format!("r{s}"), sacrifice::CHOOSE_OBJ_UPTO),
        all,
        c,
        t,
    );
    let fr = filter_ref(c, &f, t)?;
    t.lines.push(format!("CHOOSE_OBJ r{own}, {fr}, r{kw}"));
    let n = t.reg()?;
    t.lines.push(format!("COUNT_SET r{n}, s{own}, #0"));
    let skip = flow::hole(t);
    t.lines.push(format!("SET_OP s{all}, s{own}, #2"));
    super::kept::add(&PlayerRef::Target(s), c, t)?;
    let next = t.pc();
    flow::fill(t, skip, format!("JUMP_IF_NOT r{n}, #{next}"));
    t.release(body_mark, c);
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    t.release(mark, c);
    let kind = super::super::counter::of(*counter, t.st)?;
    let amt = super::super::amount(count, c, t)?;
    let o = t.reg()?;
    let p = t.reg()?;
    let kind = super::super::counter::with_putter(kind, Some(p));
    t.lines.push("BATCH_OPEN".into());
    let h2 = super::open(t);
    t.lines.push(format!(
        "GET r{p}, r{o}, #{}",
        gx_prog::filter::prop::CONTROLLER
    ));
    t.lines.push(format!("ADD_COUNTERS r{o}, #{kind}, {amt}"));
    super::close(h2, |end| format!("FOR_EACH_IN r{o}, s{all}, #{end}"), t);
    t.lines.push("BATCH_CLOSE".into());
    t.release(mark, c);
    Ok(true)
}

/// The seat in register `s` picks `min` to `max` cards of its hand, which join `s{all}`; the set register of
/// its own pick.
fn pick_hand(
    s: u8,
    (min, max): (u8, u8),
    all: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u8, Refusal> {
    let own = last_set(t)?;
    let any = filter_ref(c, &Filter::Any, t)?;
    let k = t.reg()?;
    let mode = choose_hand::after(choose_hand::HAND, all);
    emit_choose_hand_word(k, &format!("r{s}"), min, max, mode, c, t);
    t.lines.push(format!("CHOOSE_HAND r{own}, {any}, r{k}"));
    t.lines.push(format!("SET_OP s{all}, s{own}, #2"));
    Ok(own)
}
