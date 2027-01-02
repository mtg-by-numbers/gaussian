//! `gx-compile::routine::players::unless`: "each player does X unless they pay Y", and "each player
//! discards a card; for each one who can't, X" (CR 101.4, 118.12a, 608.2e): every seat chooses in turn
//! order how it pays, or what it loses; only then is anything paid or lost, all of it at once.
//!
//! | IR body of the loop | Ops |
//! |---|---|
//! | `PayBy` of a card discarded or a permanent sacrificed by the looped seat, or one of the two | the seat's `CHOOSE_HAND` or `CHOOSE_OBJ` of up to one (exactly one when it must); the pick joins the set of all discards or of all sacrifices |
//! | `PayBy` of several cards discarded | a seat with that many is asked, and one that says yes picks them |
//! | `PayBy` of mana | the seat's payment as [`pay::line_by`](super::super::pay) asks it, paid as it is made |
//! | `If` not paid: a sacrifice or a discard | the seat's pick, which joins the same sets |
//! | `If` not paid: life lost | the seat's bit, and a round of those seats in the batch the sets move in |
//! | `If` not paid: a number counted up | the seat's bit, and a round of those seats after the sets have moved |
//! | `If` not paid: the seat kept for a later step | the seat's bit, in the set of `super::kept` |
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::super::{
    Compiled, Text, emit_choose_hand_word, filter_ref, flow, line as effect, sacrifice,
};
use super::{bind, gather, together};
use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_ir::discard::Discard;
use gx_ir::effect::Effect;
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::players::ForEach;
use gx_ir::value::Value;
use gx_prog::op::choose_hand;

/// The graveyard as a destination, and the causes of the moves there (`zone::Cause`).
const GRAVEYARD: u8 = 3;
const DISCARD: u8 = 4;
const SACRIFICE: u8 = 2;

/// Cards or permanents of the seat that go: what a pick is made from.
enum Pick<'a> {
    Discard(&'a Filter, u8),
    Sacrifice(&'a Filter),
}

/// How a seat pays.
enum Ways<'a> {
    /// One of these, the first that is not declined.
    Picks(Vec<Pick<'a>>),
    /// A payment of its own.
    Asked,
}

/// What a seat that does not pay loses.
enum Loss<'a> {
    Pick(Pick<'a>),
    /// No choice of the seat's: a round of its own.
    Later(&'a Effect),
}

struct Unless<'a> {
    ways: Ways<'a>,
    must: bool,
    loss: Loss<'a>,
}

/// The sets of all that is discarded and all that is sacrificed, when the loop has such picks, and one for
/// the pick of a seat. With both kinds the second one has every pick until the loop ends ([`parted`]).
struct Sets {
    discards: Option<u8>,
    sacrifices: Option<u8>,
    own: u8,
}

impl Unless<'_> {
    /// Whether a seat that does not pay is only kept for a later step.
    fn keeps(&self) -> bool {
        matches!(self.loss, Loss::Later(Effect::KeepPlayer(_)))
    }

    /// Whether some pick of a seat is one that `is` takes.
    fn has(&self, is: impl Fn(&Pick<'_>) -> bool) -> bool {
        let paid = matches!(&self.ways, Ways::Picks(v) if v.iter().any(&is));
        paid || matches!(&self.loss, Loss::Pick(p) if is(p))
    }
}

fn yours(set: &ObjSet) -> Option<&Filter> {
    match set {
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } if !gather::names_player(filter) => Some(filter),
        _ => None,
    }
}

fn way(part: &CostPart) -> Option<Pick<'_>> {
    match part {
        CostPart::Discard {
            count: n @ 1..=31,
            filter,
            random: false,
        } => Some(Pick::Discard(filter, *n)),
        CostPart::Sacrifice { set, count: 1 } => yours(set).map(Pick::Sacrifice),
        _ => None,
    }
}

fn ways(parts: &[CostPart]) -> Option<Ways<'_>> {
    match parts {
        [CostPart::Mana(_) | CostPart::Helped { .. }] => Some(Ways::Asked),
        [CostPart::OneOf(v)] => {
            let one = |c: &gx_ir::cost::Cost| c.parts.len() == 1;
            let picks = v
                .iter()
                .all(one)
                .then(|| v.iter().map(|c| way(&c.parts[0])));
            picks?.collect::<Option<Vec<_>>>().map(Ways::Picks)
        }
        [part] => way(part).map(|p| Ways::Picks(vec![p])),
        _ => None,
    }
}

fn loss(e: &Effect, me: PlayerRef) -> Option<Loss<'_>> {
    match e {
        Effect::Sacrifice {
            players: PlayerSet::One(p),
            set,
            one: true,
        } if *p == me => yours(set).map(|f| Loss::Pick(Pick::Sacrifice(f))),
        Effect::Discard(d) => match &**d {
            Discard::Cards {
                players: PlayerSet::One(p),
                count: Value::Fixed(n @ 1..=31),
                random: false,
            } if *p == me => Some(Loss::Pick(Pick::Discard(&Filter::Any, *n as u8))),
            _ => None,
        },
        Effect::LoseLife(PlayerSet::One(p), Value::Fixed(_)) if *p == me => Some(Loss::Later(e)),
        Effect::BindValue(..) | Effect::KeepPlayer(_) => Some(Loss::Later(e)),
        _ => None,
    }
}

fn shape<'a>(x: &'a ForEach, t: &Text<'_>) -> Option<Unless<'a>> {
    let me = PlayerRef::Bound(x.binding);
    let [
        Effect::PayBy(p),
        Effect::If {
            cond: Cond::Not(k),
            then,
            otherwise,
        },
    ] = &x.body[..]
    else {
        return None;
    };
    let ([then], [], Cond::Paid(n)) = (&then[..], &otherwise[..], &**k) else {
        return None;
    };
    (p.payer == me && usize::from(*n) == super::super::pay::ordinal(t)).then_some(())?;
    let ways = ways(&p.pay.cost.parts)?;
    (!p.must || matches!(&ways, Ways::Picks(v) if matches!(v[..], [Pick::Discard(_, 1) | Pick::Sacrifice(_)])))
        .then_some(())?;
    Some(Unless {
        ways,
        must: p.must,
        loss: loss(then, me)?,
    })
}

/// The seat `s` picks from `p`, at least `min`; the pick is left in `sets.own` and joins its set. The seats
/// after it know what every seat picked so far, of either kind (CR 101.4b).
fn pick(
    p: &Pick<'_>,
    min: u8,
    s: u8,
    sets: &Sets,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let own = sets.own;
    let (Pick::Discard(filter, _) | Pick::Sacrifice(filter)) = p;
    let f = filter_ref(c, filter, t)?;
    let k = t.reg()?;
    let known = sets.sacrifices.or(sets.discards);
    match p {
        Pick::Discard(_, n) => {
            let hand = choose_hand::HAND;
            let mode = known.map_or(hand, |all| choose_hand::after(hand, all));
            emit_choose_hand_word(k, &format!("r{s}"), min, *n, mode, c, t);
            t.lines.push(format!("CHOOSE_HAND r{own}, {f}, r{k}"));
        }
        Pick::Sacrifice(_) => {
            let upto = if min == 0 {
                sacrifice::CHOOSE_OBJ_UPTO
            } else {
                0
            };
            let seat = format!("r{s}");
            match known {
                Some(all) => sacrifice::after_word(k, (&seat, upto), all, c, t),
                None => t.lines.push(format!("ADD r{k}, {seat}, #{upto}")),
            }
            t.lines.push(format!("CHOOSE_OBJ r{own}, {f}, r{k}"));
        }
    }
    let discards = sets.discards.filter(|_| matches!(p, Pick::Discard(..)));
    for all in discards.into_iter().chain(sets.sacrifices) {
        t.lines.push(format!("SET_OP s{all}, s{own}, #2"));
    }
    t.release(mark, c);
    Ok(())
}

/// Every seat has picked: what is discarded isn't in the set of what is sacrificed any more.
fn parted(sets: &Sets, t: &mut Text<'_>) {
    if let (Some(discards), Some(all)) = (sets.discards, sets.sacrifices) {
        super::super::pick::left_over(all, discards, t);
    }
}

/// Seat `s` may discard `n` cards that pass `filter`, all or none: a seat that has them is asked, and
/// one that says yes picks them (CR 118.3, 608.2d). `paid` says whether it did.
fn several(
    p: &Pick<'_>,
    (filter, n): (&Filter, u8),
    (s, paid): (u8, u8),
    sets: &Sets,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let hand = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::Target(s))),
        filter: filter.clone(),
    };
    t.lines.push(format!("LOAD r{paid}, #0"));
    let have = super::super::amount(&Value::Count(Box::new(hand)), c, t)?;
    let few = t.reg()?;
    t.lines.push(format!("LT r{few}, {have}, #{n}"));
    let short = flow::hole(t);
    t.release(mark, c);
    t.lines.push(format!("CHOOSE_MAY r{paid}, r{s}"));
    let no = flow::hole(t);
    pick(p, n, s, sets, c, t)?;
    let end = t.pc();
    flow::fill(t, short, format!("JUMP_IF r{few}, #{end}"));
    flow::fill(t, no, format!("JUMP_IF_NOT r{paid}, #{end}"));
    Ok(())
}

/// What seat `s` pays; the operand that says whether it did.
fn pay(
    x: &ForEach,
    u: &Unless<'_>,
    (s, paid): (u8, u8),
    sets: &Sets,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let Ways::Picks(picks) = &u.ways else {
        let n = super::super::pay::ordinal(t);
        let n = u8::try_from(n).map_err(|_| Refusal::from("engine:payments in a loop"))?;
        effect(&bind(&x.body[0], x.binding, s), c, t)?;
        let paid = flow::test(&Cond::Paid(n), c, t)?;
        super::super::pay::unless(&Cond::Paid(n), c, t);
        return Ok(paid);
    };
    let mut done = Vec::new();
    for (i, p) in picks.iter().enumerate() {
        if i > 0 {
            done.push(flow::hole(t));
        }
        if let Pick::Discard(filter, n @ 2..) = p {
            several(p, (filter, *n), (s, paid), sets, c, t)?;
            continue;
        }
        pick(p, u8::from(u.must), s, sets, c, t)?;
        t.lines
            .push(format!("COUNT_SET r{paid}, s{}, #0", sets.own));
    }
    let end = t.pc();
    for at in done {
        flow::fill(t, at, format!("JUMP_IF r{paid}, #{end}"));
    }
    Ok(format!("r{paid}"))
}

/// All that was picked goes, and the seats that lose life lose it, as one event: a permanent that
/// goes in it sees nothing else of it (CR 101.4, 603.10, 608.2e). `life` writes the loss of life.
fn go(
    sets: &Sets,
    life: Option<impl FnOnce(&mut Compiled, &mut Text<'_>) -> Result<(), Refusal>>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match (sets.discards, sets.sacrifices, life) {
        (Some(all), None, None) => gather::discarded(all, t),
        (None, Some(all), None) => sacrifice::finish_counted(all, t)?,
        (None, None, None) => {}
        (discards, sacrifices, life) => {
            t.lines.push("BATCH_OPEN".into());
            for (all, cause) in [(discards, DISCARD), (sacrifices, SACRIFICE)] {
                if let Some(all) = all {
                    let r = t.reg()?;
                    let head = flow::hole(t);
                    t.lines.push(format!("MOVE r{r}, #{GRAVEYARD}, #{cause}"));
                    t.lines.push(format!("NEXT #{head}"));
                    let end = t.pc();
                    flow::fill(t, head, format!("FOR_EACH_IN r{r}, s{all}, #{end}"));
                }
            }
            if let Some(life) = life {
                t.batched = true;
                let done = life(c, t);
                t.batched = false;
                done?;
            }
            t.lines.push("BATCH_CLOSE".into());
        }
    }
    Ok(())
}

/// What follows the round of choices: all that was picked goes and life is lost ([`go`]), and then
/// each seat of `code` whose bit of `lost` is set adds to the number that is counted.
fn ends(
    u: &Unless<'_>,
    sets: &Sets,
    k: u8,
    (code, lost): (u16, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let round = |e: &Effect, c: &mut Compiled, t: &mut Text<'_>| {
        together::each_yes(code, Some(lost), c, t, |s, c, t| {
            together::seated(e, (k, s), c, t)
        })
    };
    let (life, later) = match u.loss {
        Loss::Later(e @ Effect::LoseLife(..)) => (Some(e), None),
        _ if u.keeps() => (None, None),
        Loss::Later(e) => (None, Some(e)),
        Loss::Pick(_) => (None, None),
    };
    let life = life.map(|e| move |c: &mut Compiled, t: &mut Text<'_>| round(e, c, t));
    go(sets, life, c, t)?;
    later.map_or(Ok(()), |e| round(e, c, t))
}

/// Emits quiet checks setting a register to 1 iff seat `s` still has a live permanent in
/// `sets.sacrifices` (controlled by `s`) or a live card in `sets.discards` (owned by `s`).
fn seat_has_pick(sets: &Sets, s: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<u8, Refusal> {
    use gx_prog::filter::prop;
    let ok = t.reg()?;
    t.lines.push(format!("LOAD r{ok}, #0"));
    let mark = t.next;
    let (o, by) = (t.reg()?, t.reg()?);
    for (set, p) in [
        (sets.sacrifices, prop::CONTROLLER),
        (sets.discards, prop::OWNER),
    ] {
        let Some(reg) = set else { continue };
        let each = super::open(t);
        t.lines.push(format!("GET r{by}, r{o}, #{p}"));
        t.lines.push(format!("EQ r{by}, r{by}, r{s}"));
        let hit = flow::hole(t);
        let miss = flow::hole(t);
        let found = t.pc();
        t.lines.push(format!("LOAD r{ok}, #1"));
        let next = t.pc();
        flow::fill(t, hit, format!("JUMP_IF r{by}, #{found}"));
        flow::fill(t, miss, format!("JUMP #{next}"));
        super::close(each, |end| format!("FOR_EACH_IN r{o}, s{reg}, #{end}"), t);
    }
    t.release(mark, c);
    Ok(ok)
}

/// Marks in bitmask `lost` every live seat of `code` that has no live object left in
/// `sets.sacrifices` (by controller) or `sets.discards` (by owner) after all players have
/// chosen (CR 101.4, 118.3, 118.12a): a permanent that left the game or returned to another
/// player before the simultaneous moves does not pay the cost.
fn mark_unpaid(
    sets: &Sets,
    (code, lost): (u16, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mark = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    let ok = seat_has_pick(sets, s, c, t)?;
    let yes = flow::hole(t);
    let bit = t.reg()?;
    t.lines.push(together::seat_bit(bit, s));
    t.lines.push(format!("ADD r{lost}, r{lost}, r{bit}"));
    let next = t.pc();
    flow::fill(t, yes, format!("JUMP_IF r{ok}, #{next}"));
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    t.release(mark, c);
    Ok(())
}

/// For a loss-pick unless sacrifice loop, any seat that chose to pay (`chose` bit set) whose
/// sacrifice left the game or changed hands before resolution must now make the loss pick
/// (CR 101.4, 118.3, 118.12a).
fn fallback_pick(
    p: &Pick<'_>,
    sets: &Sets,
    (code, chose): (u16, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let n = if let Pick::Discard(_, n) = p { *n } else { 1 };
    together::each_yes(code, Some(chose), c, t, |s, c, t| {
        let ok = seat_has_pick(sets, s, c, t)?;
        let yes = flow::hole(t);
        pick(p, n, s, sets, c, t)?;
        let next = t.pc();
        flow::fill(t, yes, format!("JUMP_IF r{ok}, #{next}"));
        Ok(())
    })?;
    parted(sets, t);
    Ok(())
}

/// Emits the APNAP pick loop over `x.seats`, running `pay` and recording any early loss or paid bit.
fn choose_round(
    x: &ForEach,
    u: &Unless<'_>,
    sets: &Sets,
    (code, paid, lost): (u16, u8, u8),
    (late_later, late_pick): (bool, bool),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let inner = t.next;
    let s = t.reg()?;
    let head = super::open(t);
    t.bound.push((x.binding, s));
    let done = (|| -> Result<(), Refusal> {
        let body = t.next;
        let d = pay(x, u, (s, paid), sets, c, t)?;
        if !late_later {
            let over = flow::hole(t);
            match &u.loss {
                Loss::Pick(p) => {
                    let n = if let Pick::Discard(_, n) = p { *n } else { 1 };
                    pick(p, n, s, sets, c, t)?;
                }
                Loss::Later(_) => {
                    let bit = t.reg()?;
                    t.lines.push(together::seat_bit(bit, s));
                    t.lines.push(format!("ADD r{lost}, r{lost}, r{bit}"));
                }
            }
            if late_pick {
                let done_loss = flow::hole(t);
                let paid_at = t.pc();
                let bit = t.reg()?;
                t.lines.push(together::seat_bit(bit, s));
                t.lines.push(format!("ADD r{lost}, r{lost}, r{bit}"));
                let next = t.pc();
                flow::fill(t, over, format!("JUMP_IF {d}, #{paid_at}"));
                flow::fill(t, done_loss, format!("JUMP #{next}"));
            } else {
                let next = t.pc();
                flow::fill(t, over, format!("JUMP_IF {d}, #{next}"));
            }
        }
        t.release(body, c);
        Ok(())
    })();
    t.bound.pop();
    done?;
    super::close(
        head,
        |end| format!("FOR_EACH_SEAT r{s}, #{code}, #{end}"),
        t,
    );
    t.release(inner, c);
    Ok(())
}

/// Compiles `x` when it is such a loop; `Ok(false)` leaves it to the others.
pub(super) fn line(x: &ForEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<bool, Refusal> {
    // Wrong compile (scenario mutant, CR 101.4): each seat pays or loses before the next one chooses.
    if t.batched
        || t.this_way.read()
        || c.in_mana_ability()
        || crate::toggle::on("each-search-in-turn")
    {
        return Ok(false);
    }
    let Some(u) = shape(x, t) else {
        return Ok(false);
    };
    let ordinal = super::super::pay::ordinal(t);
    let cleared = |used: bool, t: &mut Text<'_>| -> Result<Option<u8>, Refusal> {
        if !used {
            return Ok(None);
        }
        let i = sacrifice::free_set(t, "payment")?;
        t.lines.push(format!("SET_OP s{i}, s{i}, #0"));
        Ok(Some(i))
    };
    let discards = cleared(u.has(|p| matches!(p, Pick::Discard(..))), t)?;
    let sacrifices = cleared(u.has(|p| matches!(p, Pick::Sacrifice(_))), t)?;
    let sets = Sets {
        discards,
        sacrifices,
        own: sacrifice::free_set(t, "payment")?,
    };
    let code = super::super::seats::code(x.seats);
    let paid = t.reg()?;
    let mark = t.next;
    // Wrong compile (scenario mutant, CR 118.3, 118.12a): counts as paid at pick time rather than
    // when the simultaneous moves happen.
    let early = crate::toggle::on("unless-paid-at-pick");
    let late_later = !early && matches!(u.ways, Ways::Picks(_)) && matches!(u.loss, Loss::Later(_));
    let late_pick = !early
        && matches!(&u.ways, Ways::Picks(v) if v.iter().any(|p| matches!(p, Pick::Sacrifice(_))))
        && matches!(u.loss, Loss::Pick(_));
    // The seats kept for a later step are the ones that did not pay: one set, which is empty now.
    let kept = t.kept_players.filter(|_| u.keeps());
    let lost = kept.map_or_else(|| t.reg(), Ok)?;
    if (matches!(u.loss, Loss::Later(_)) && kept.is_none()) || late_pick {
        t.lines.push(format!("SUB r{lost}, r{lost}, r{lost}"));
    }
    choose_round(
        x,
        &u,
        &sets,
        (code, paid, lost),
        (late_later, late_pick),
        c,
        t,
    )?;
    if matches!(&u.ways, Ways::Picks(_)) {
        t.chosen_pays.push((ordinal, paid));
    }
    parted(&sets, t);
    if late_later {
        mark_unpaid(&sets, (code, lost), c, t)?;
    } else if late_pick && let Loss::Pick(p) = &u.loss {
        fallback_pick(p, &sets, (code, lost), c, t)?;
    }
    ends(&u, &sets, x.binding, (code, lost), c, t)?;
    t.release(mark, c);
    Ok(true)
}
