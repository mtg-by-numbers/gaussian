//! `gx-compile::routine::counter`: the counter ids the compiler writes, as
//! the state-based checks read them.
//!
//! The object ids are `gx-view::sba_cand::counter`'s (`±1/±1`, loyalty,
//! defense, stun, page) and the seat ids are `gx-state::event::counter`'s
//! (poison, rad, energy). `gx-compile` has no edge to either crate, so they
//! are restated here; `gx-bench`'s family test (`real_families.rs`
//! `counter_ids_agree`) holds the three lists equal.

/// +1/+1 (CR 122.1a).
pub const PLUS_ONE: u8 = 1;
/// -1/-1 (CR 122.1a).
pub const MINUS_ONE: u8 = 2;
/// Loyalty (CR 306.5b).
pub const LOYALTY: u8 = 3;
/// Defense (CR 310.4c).
pub const DEFENSE: u8 = 4;
/// Stun (CR 122.1d).
pub const STUN: u8 = 5;
/// Page (CR 122.1).
pub const PAGE: u8 = 6;
/// Shield (CR 122.1c).
pub const SHIELD: u8 = 7;
/// Finality (CR 122.1h).
pub const FINALITY: u8 = 8;
/// Hone (CR 122.1j): `gx-view::sba_cand::counter::HONE`.
pub const HONE: u8 = 9;
/// Lore (CR 122.1, 715.3). 9 is `gx-view`'s hone.
pub const LORE: u8 = 10;
/// Level (CR 122.1, 711.2).
pub const LEVEL: u8 = 11;
/// Charge (CR 122.1, 722.2).
pub const CHARGE: u8 = 12;
/// Gold (CR 122.1).
pub const GOLD: u8 = 13;
/// Soul (CR 122.1).
pub const SOUL: u8 = 14;
/// Incubation (CR 122.1).
pub const INCUBATION: u8 = 15;
/// Fellowship (CR 122.1).
pub const FELLOWSHIP: u8 = 16;
/// Divinity (CR 122.1).
pub const DIVINITY: u8 = 17;
/// Revival (CR 122.1).
pub const REVIVAL: u8 = 18;
/// Wish (CR 122.1).
pub const WISH: u8 = 19;
/// Bait (CR 122.1).
pub const BAIT: u8 = 20;
/// Stash (CR 122.1).
pub const STASH: u8 = 21;
/// Time (CR 122.1, 702.62a, 702.63a); `gx_view::sba_cand::counter::TIME`.
pub const TIME: u8 = 22;
/// First non-±1/±1 P/T counter id (`gx-view::sba_cand::counter::PT_COUNTERS`, CR 122.1a).
pub const PT_FROM: u8 = 0x70;
/// Last non-±1/±1 P/T counter id (`gx-view::sba_cand::counter::PT_COUNTERS`, CR 122.1a).
pub const PT_TO: u8 = 0x7E;
/// The object counter id of a counter kind (CR 122.1), of a rare one in the program of `st`.
pub fn of(
    k: gx_ir::effect::Counter,
    st: &crate::filter::Subtypes,
) -> Result<u8, crate::filter::Refusal> {
    use gx_ir::effect::Counter;
    Ok(match k {
        Counter::PlusOne => PLUS_ONE,
        Counter::MinusOne => MINUS_ONE,
        Counter::Stun => STUN,
        Counter::Page => PAGE,
        // Scoped wrong compiles (CR 122.1c, 122.1h): a kind with no rules meaning, and one
        // kind's name on another's id.
        Counter::Shield if crate::toggle::on("shield-counter-is-plain") => PAGE,
        Counter::Finality if crate::toggle::on("finality-counter-is-shield") => SHIELD,
        Counter::Shield => SHIELD,
        // Scoped wrong compile (CR 122.1j): a hone counter means nothing.
        Counter::Hone if crate::toggle::on("hone-counter-is-plain") => PAGE,
        Counter::Hone => HONE,
        Counter::Finality => FINALITY,
        Counter::Lore => LORE,
        Counter::Level => LEVEL,
        Counter::Charge => CHARGE,
        Counter::Gold => GOLD,
        Counter::Soul => SOUL,
        Counter::Incubation => INCUBATION,
        Counter::Fellowship => FELLOWSHIP,
        Counter::Divinity => DIVINITY,
        Counter::Revival => REVIVAL,
        Counter::Wish => WISH,
        Counter::Bait => BAIT,
        Counter::Stash => STASH,
        Counter::Time => TIME,
        Counter::Loyalty => LOYALTY,
        Counter::Defense => DEFENSE,
        // CR 122.1: a kind with no rules meaning of its own.
        Counter::Plain(i) => {
            let i = if crate::toggle::on("plain-counters-share-one-id") {
                0
            } else {
                i
            };
            let id = gx_ir::effect::plain_counter_id(i).ok_or("engine:counter kind id")?;
            // Scoped wrong compile (CR 122.1a, 122.1b): the list runs on from 0x70, through
            // the power/toughness and the keyword counters' ids.
            if id >= KEYWORD_TO && crate::toggle::on("plain-counter-ids-run-on") {
                id - KEYWORD_TO + PT_FROM
            } else {
                id
            }
        }
        Counter::Keyword(i) => keyword(i)?,
        Counter::Rare(i) => st.rare_counter(i)?,
        // CR 122.1a, 613.4c: non-±1/±1 power/toughness counters (`0x70..=0x7E`).
        Counter::Pt(code) if (PT_FROM..=PT_TO).contains(&code) => code,
        Counter::Pt(_) => return Err("engine:counter kind id".into()),
        Counter::Poison => return Err("engine:poison counter on object".into()),
        Counter::Energy => return Err("engine:energy counter on object".into()),
        Counter::Rad => return Err("engine:rad counter on object".into()),
        Counter::Experience => return Err("engine:experience counter on object".into()),
        Counter::Ticket => return Err("engine:ticket counter on object".into()),
        Counter::EachKind => return Err("engine:every kind of counter".into()),
    })
}

/// The seat counter id of a player counter kind (CR 122.1f).
pub fn seat_of(k: gx_ir::effect::Counter) -> Result<u8, crate::filter::Refusal> {
    match k {
        gx_ir::effect::Counter::Poison => Ok(SEAT_POISON),
        // Scoped wrong compile (CR 122.1i): rad counters are another player counter.
        gx_ir::effect::Counter::Rad if crate::toggle::on("rad-counter-is-energy") => {
            Ok(SEAT_ENERGY)
        }
        gx_ir::effect::Counter::Rad => Ok(SEAT_RAD),
        gx_ir::effect::Counter::Energy => Ok(SEAT_ENERGY),
        gx_ir::effect::Counter::Experience => Ok(SEAT_EXPERIENCE),
        gx_ir::effect::Counter::Ticket => Ok(SEAT_TICKETS),
        _ => Err("engine:player counter kind".into()),
    }
}

/// The first counter-pool id of a keyword counter (`gx-state::event::counter::KEYWORD_FROM`).
pub const KEYWORD_FROM: u8 = 0x80;
/// The first id above the keyword counters (`gx-state::event::counter::KEYWORD_TO`).
pub const KEYWORD_TO: u8 = 0xB0;
// CR 122.1b: the ids of the plain kinds start again where the keyword counters end.
const _: () = assert!(gx_ir::effect::PLAIN_COUNTER_HIGH == KEYWORD_TO);
const _: () = assert!(gx_ir::effect::PLAIN_COUNTER_END as u16 == gx_prog::op::COUNTER_IN);

/// The counter-pool id of keyword counter `i` (CR 122.1b, 613.1f):
/// [`KEYWORD_FROM`] plus its keyword's signature bit, which layer 6 reads as
/// that keyword (`gx-view::chars::keyword`). A keyword with no signature bit
/// refuses by name.
fn keyword(i: u8) -> Result<u8, crate::filter::Refusal> {
    let name = gx_ir::effect::KEYWORD_COUNTERS
        .get(usize::from(i))
        .ok_or("engine:counter kind id")?;
    let bit = gx_ir::keyword::Keyword::of(name)
        .map(crate::layout::keyword_bit)
        .filter(|b| {
            b.count_ones() == 1 && b.trailing_zeros() < u32::from(KEYWORD_TO - KEYWORD_FROM)
        })
        .ok_or_else(|| format!("engine:keyword counter {name}"))?;
    // Mutant: the counter lands below the keyword range, where no layer reads it.
    if crate::toggle::on("keyword-counters-plain") {
        return Ok(KEYWORD_FROM - 1);
    }
    Ok(KEYWORD_FROM + bit.trailing_zeros() as u8)
}

/// Poison (CR 122.1f), a seat counter (`gx-state::event::counter`).
pub const SEAT_POISON: u8 = 1;
/// Rad (CR 122.1i), a seat counter.
pub const SEAT_RAD: u8 = 2;
/// Energy (CR 122.1), a seat counter.
pub const SEAT_ENERGY: u8 = 3;
/// Experience (CR 122.1), a seat counter.
pub const SEAT_EXPERIENCE: u8 = 4;
/// Tickets (CR 107.17), a seat counter.
pub const SEAT_TICKETS: u8 = 5;

/// Counters of kind `k` off each object of `on` (CR 122.1, 122.8): at most
/// the counters there are leave (`REMOVE_COUNTERS`).
pub(super) fn remove_counters(
    on: &gx_ir::filter::ObjSet,
    k: gx_ir::effect::Counter,
    count: &gx_ir::value::Value,
    alone: bool,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    let id = of(k, t.st)?;
    let n = super::amount(count, c, t)?;
    // Mutant: the counters are put on, not removed.
    let op = if crate::toggle::on("remove-counters-adds") {
        "ADD_COUNTERS"
    } else {
        "REMOVE_COUNTERS"
    };
    super::each_obj(on, alone, false, t, c, |o| format!("{op} {o}, #{id}, {n}"))
}

/// Packs the putting seat register `reg` into an `ADD_COUNTERS` counter immediate (CR 122.6).
pub(super) fn with_putter(id: u8, reg: Option<u8>) -> u16 {
    let base = u16::from(id);
    reg.map_or(base, |r| {
        base | ((u16::from(r) + 1) << gx_prog::op::COUNTER_PUTTER_SHIFT)
    })
}

/// Loads `who` into a register for `ADD_COUNTERS`'s putting-seat bits when `who` is not the
/// ability's controller; returns `Some((reg, allocated))`.
pub(super) fn putter_reg(
    who: &gx_ir::filter::PlayerRef,
    t: &mut super::Text<'_>,
) -> Result<Option<(u8, bool)>, crate::filter::Refusal> {
    if *who == gx_ir::filter::PlayerRef::You {
        return Ok(None);
    }
    let seat = super::player(who, t)?;
    if seat == "ctx.controller" {
        return Ok(None);
    }
    if let Some(r) = seat.strip_prefix('r').and_then(|s| s.parse::<u8>().ok()) {
        return Ok(Some((r, false)));
    }
    let r = t.reg()?;
    t.lines.push(format!("LOAD r{r}, {seat}"));
    Ok(Some((r, true)))
}

/// The player putting counters on `on` when it differs from the ability's controller (CR 122.6):
/// a `Pick` by another player, a `ChoosePermanent` by another player, or a target chosen by
/// another player (`Body::chooser`).
fn putter_of(
    on: &gx_ir::filter::ObjSet,
    t: &mut super::Text<'_>,
) -> Result<Option<(u8, bool)>, crate::filter::Refusal> {
    use gx_ir::effect::{Chooser, Effect};
    use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
    match on {
        ObjSet::Moved(k) | ObjSet::MovedWhere(k, _) => {
            let picks = crate::walk::all(t.effects);
            let by = picks.iter().find_map(|e| match e {
                Effect::Pick(x) if x.keep == *k && x.by != PlayerRef::You && !x.at_random => {
                    Some(x.by)
                }
                _ => None,
            });
            match by {
                Some(who) => putter_reg(&who, t),
                None => Ok(None),
            }
        }
        ObjSet::One(ObjRef::Target(0)) => match t.target_chooser {
            Some(c) if matches!(c.who, Chooser::Player(p) if p != PlayerRef::You) => {
                let Chooser::Player(who) = c.who else {
                    return Ok(None);
                };
                putter_reg(&who, t)
            }
            _ => Ok(None),
        },
        ObjSet::One(ObjRef::Picked(idx)) => {
            let at = if *idx == u8::MAX {
                t.picked.len().checked_sub(1)
            } else {
                Some(usize::from(*idx))
            };
            let by = at.and_then(|i| {
                crate::walk::all(t.effects)
                    .into_iter()
                    .filter_map(|e| match e {
                        Effect::ChoosePermanent(who, _) => Some(*who),
                        _ => None,
                    })
                    .nth(i)
            });
            match by.filter(|w| *w != PlayerRef::You) {
                Some(who) => putter_reg(&who, t),
                None => Ok(None),
            }
        }
        _ => Ok(None),
    }
}

/// The kept set `on` names when each player of a loop picked among what they control: that player puts
/// the counters on it, so its controller is who does (CR 101.4, 122.6).
pub(super) fn put_by_each(on: &gx_ir::filter::ObjSet, t: &super::Text<'_>) -> Option<u8> {
    use gx_ir::effect::Effect;
    use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation};
    fn of(f: &Filter, b: u8) -> bool {
        match f {
            Filter::AllOf(v) => v.iter().any(|f| of(f, b)),
            f => *f == Filter::Controller(Relation::Bound(b)),
        }
    }
    let ObjSet::Moved(k) = on else { return None };
    let all = crate::walk::all(t.effects);
    let mut picks = all.iter().filter_map(|e| match e {
        Effect::Pick(x) if x.keep == *k => Some(x),
        _ => None,
    });
    // Two picks kept by one number name no one set: the caller refuses the loop's player.
    let (Some(x), None) = (picks.next(), picks.next()) else {
        return None;
    };
    let (_, b) = x.each?;
    let puts = |e: &&Effect| matches!(e, Effect::AddCounters { on: o, .. } if o == on);
    let theirs = matches!(&x.from, ObjSet::Zone { filter, .. } if of(filter, b));
    (theirs && all.iter().any(puts) && x.also.is_empty() && x.by == PlayerRef::Bound(b))
        .then_some(*k)
}

/// Counters of kind `k` onto each object of `on` (CR 122.1, 122.6).
pub(super) fn add_counters(
    on: &gx_ir::filter::ObjSet,
    k: gx_ir::effect::Counter,
    count: &gx_ir::value::Value,
    alone: bool,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    // CR 122.1: kind 0 of a put is every kind that is there, `n` more of each.
    let id = if k == gx_ir::effect::Counter::EachKind {
        0
    } else {
        of(k, t.st)?
    };
    let n = super::amount(count, c, t)?;
    let mark = t.next;
    if let Some(k) = put_by_each(on, t) {
        let seat = t.reg()?;
        let id = with_putter(id, Some(seat));
        c.regs = c.regs.max(seat + 1);
        super::mill_this_way::each_moved_ops(
            k,
            &gx_ir::filter::Filter::Any,
            !alone,
            c,
            t,
            |o, lines| {
                lines.push(format!(
                    "GET r{seat}, {o}, #{}",
                    gx_prog::filter::prop::CONTROLLER
                ));
                lines.push(format!("ADD_COUNTERS {o}, #{id}, {n}"));
            },
        )?;
        t.release(mark, c);
        return Ok(());
    }
    let putter = putter_of(on, t)?;
    let id = with_putter(id, putter.map(|(r, _)| r));
    // CR 400.7, 122.1, 702.62a: counters placed on the card(s) an earlier move
    // sent to exile (tracked in a set register by `move_this_way`).
    let res = if let Some(r) = super::results::read(on)
        && !super::pick::kept(r.k)
        && super::results::has_set(usize::from(r.k), t)
    {
        super::mill_this_way::each_moved(r.k, r.filter_or_any(), !alone, c, t, |o| {
            format!("ADD_COUNTERS {o}, #{id}, {n}")
        })
    } else {
        super::each_obj(on, alone, false, t, c, |o| {
            format!("ADD_COUNTERS {o}, #{id}, {n}")
        })
    };
    if matches!(putter, Some((_, true))) {
        t.release(mark, c);
    }
    res
}

/// Move counters of kind `k` from `from` onto `to` (CR 122.5): `count` `None`
/// moves every counter of that kind (`cap = 0`); `Some(Fixed(n))` with `n` below
/// `COUNT_IN` moves up to `n` counters (`cap = n` in operand `c`'s high byte), any other number as many as its register holds.
/// An `EventSubject` endpoint loops over the trigger's event group (CR 603.2).
pub(super) fn move_counters(
    from: gx_ir::filter::ObjRef,
    to: gx_ir::filter::ObjRef,
    k: gx_ir::effect::Counter,
    count: Option<&gx_ir::value::Value>,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    use gx_ir::filter::ObjRef;
    use gx_ir::value::Value;
    // CR 122.5: kind 0 is every kind, each by its own number.
    let id = match (k, count) {
        (gx_ir::effect::Counter::EachKind, None) => 0,
        _ => of(k, t.st)?,
    };
    let cap: u16 = match count {
        None => 0,
        Some(Value::Fixed(n)) if *n <= 0 => return Ok(()),
        Some(Value::Fixed(n)) if *n < i32::from(gx_prog::op::COUNT_IN) => *n as u16,
        Some(Value::Fixed(_)) => return Err("engine:move counters count".into()),
        // CR 122.5: as many as the number worked out, which a register holds.
        Some(n) => {
            let (n, r) = (super::amount(n, c, t)?, t.reg()?);
            t.lines.push(format!("LOAD r{r}, {n}"));
            gx_prog::op::COUNT_IN + u16::from(r)
        }
    };
    let word = (cap << 8) | u16::from(id);
    if from != ObjRef::EventSubject && to != ObjRef::EventSubject {
        let (a, b) = (super::resolve_obj(from, t)?, super::resolve_obj(to, t)?);
        t.lines.push(format!("MOVE_COUNTERS {a}, {b}, #{word}"));
        return Ok(());
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let group = super::event_group_filter_ref(c);
    let member = t.reg()?;
    let operand = |o: ObjRef, t: &mut super::Text<'_>| match o {
        ObjRef::EventSubject => Ok(format!("r{member}")),
        o => super::resolve_obj(o, t),
    };
    let (a, b) = (operand(from, t)?, operand(to, t)?);
    let head = t.lines.len();
    t.lines.push(String::new());
    t.lines.push(format!("MOVE_COUNTERS {a}, {b}, #{word}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.lines.len();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
    }
    Ok(())
}

/// Counters of seat kind `k` onto each player of `players` (CR 122.1f, 122.6).
pub(super) fn add_player_counters(
    players: &gx_ir::filter::PlayerSet,
    k: gx_ir::effect::Counter,
    count: &gx_ir::value::Value,
    alone: bool,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    // "Double the number of each kind of counter you have" (CR 701.10e): one operand takes
    // each kind the seat holds and doubles it; the object form is `counters_whole::EACH_KIND`.
    if k == gx_ir::effect::Counter::EachKind
        && let gx_ir::value::Value::Expr(e) = count
        && matches!(
            &**e,
            gx_ir::arith::Expr::PlayerCounters(gx_ir::effect::Counter::EachKind, _)
        )
    {
        let id = super::counters_on::whole::EACH_KIND;
        return super::each_seat(players, alone, t, |s| {
            format!("ADD_COUNTERS {s}, #{id}, #1")
        });
    }
    let id = if k == gx_ir::effect::Counter::EachKind {
        0
    } else {
        seat_of(k)?
    };
    let n = super::amount(count, c, t)?;
    super::each_seat(players, alone, t, |s| {
        format!("ADD_COUNTERS {s}, #{id}, {n}")
    })
}

/// Every counter of seat kind `k`, or of every kind, off each player of `players` (CR 122.1). The op
/// takes no more than are there (CR 609.3), so the number is the most a player can have.
pub(super) fn lose_player_counters(
    players: &gx_ir::filter::PlayerSet,
    k: gx_ir::effect::Counter,
    alone: bool,
    t: &mut super::Text<'_>,
) -> Result<(), crate::filter::Refusal> {
    let (id, n) = match k {
        // Scoped wrong compile (CR 122.1): a named kind takes every other with it.
        _ if crate::toggle::on("player-loses-every-kind") => {
            (super::counters_on::whole::EACH_KIND, 1)
        }
        gx_ir::effect::Counter::EachKind => (super::counters_on::whole::EACH_KIND, 1),
        k => (u16::from(seat_of(k)?), u16::MAX),
    };
    super::each_seat(players, alone, t, |s| {
        format!("REMOVE_COUNTERS {s}, #{id}, #{n}")
    })
}

/// Total seat counters of kind `k` across `players` (CR 122.1f): one
/// `COUNT_COUNTERS` for a single seat, or a summing `FOR_EACH_SEAT` loop over
/// all living seats or living opponents.
pub(super) fn read_player_counters(
    k: gx_ir::effect::Counter,
    players: &gx_ir::filter::PlayerSet,
    t: &mut super::Text<'_>,
) -> Result<String, crate::filter::Refusal> {
    use gx_ir::filter::{PlayerRef, PlayerSet};
    use gx_prog::filter::seats;
    let id = seat_of(k)?;
    let code = match players {
        PlayerSet::One(r) => {
            let seat = super::value::player_lki(r, t)?;
            let d = t.reg()?;
            t.lines.push(format!("COUNT_COUNTERS r{d}, {seat}, #{id}"));
            return Ok(format!("r{d}"));
        }
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        _ => return Err("engine:player counters over these players".into()),
    };
    let acc = t.reg()?;
    let mark = t.next;
    let (s, v) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = super::players::open(t);
    t.lines.push(format!("COUNT_COUNTERS r{v}, r{s}, #{id}"));
    t.lines.push(format!("ADD r{acc}, r{acc}, r{v}"));
    super::players::close(head, |e| format!("FOR_EACH_SEAT r{s}, #{code}, #{e}"), t);
    t.next = mark;
    Ok(format!("r{acc}"))
}

/// The register holding 1 when some living opponent of the controller has a
/// count of seat counters of kind `k` comparing with `n` as `op` says, else 0
/// (CR 122.1f, 102.2, 800.4a).
pub(super) fn opponent_counters(
    k: gx_ir::effect::Counter,
    op: gx_ir::value::Cmp,
    n: &gx_ir::value::Value,
    c: &mut super::Compiled,
    t: &mut super::Text<'_>,
) -> Result<String, crate::filter::Refusal> {
    use gx_ir::value::Cmp;
    use gx_prog::filter::seats;
    let id = seat_of(k)?;
    let bound = super::amount(n, c, t)?;
    let acc = t.reg()?;
    let mark = t.next;
    let (s, cnt) = (t.reg()?, t.reg()?);
    t.lines.push(format!("LOAD r{acc}, #0"));
    let head = super::players::open(t);
    t.lines.push(format!("COUNT_COUNTERS r{cnt}, r{s}, #{id}"));
    let (name, x, y) = match op {
        Cmp::Lt => ("LT", format!("r{cnt}"), bound),
        Cmp::Le => ("LE", format!("r{cnt}"), bound),
        Cmp::Gt => ("LT", bound, format!("r{cnt}")),
        Cmp::Ge => ("LE", bound, format!("r{cnt}")),
        Cmp::Eq => ("EQ", format!("r{cnt}"), bound),
        Cmp::Ne => ("NE", format!("r{cnt}"), bound),
    };
    t.lines.push(format!("{name} r{cnt}, {x}, {y}"));
    t.lines.push(format!("MAX r{acc}, r{acc}, r{cnt}"));
    super::players::close(
        head,
        |e| format!("FOR_EACH_SEAT r{s}, #{}, #{e}", seats::OPPONENTS),
        t,
    );
    t.next = mark;
    Ok(format!("r{acc}"))
}

#[cfg(test)]
mod tests {
    use crate::filter::Subtypes;
    use crate::routine::compile;
    use gx_ir::effect::{Body, Counter, Effect, Players, Target, TargetKind};
    use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, Zone};
    use gx_ir::value::Value;
    use gx_prog::op::{Arg, Instr, Opcode, counter_putter};

    #[test]
    fn putter_of_picked_credits_the_pick_that_object_came_from() {
        let creatures = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Any,
        };
        let target_player = || Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        };
        let body = Body {
            targets: vec![target_player(), target_player()],
            effects: vec![
                Effect::ChoosePermanent(PlayerRef::Target(0), creatures.clone()),
                Effect::ChoosePermanent(PlayerRef::Target(1), creatures.clone()),
                Effect::ChoosePermanent(PlayerRef::You, creatures),
                Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Picked(1)),
                    counter: Counter::PlusOne,
                    count: Value::Fixed(1),
                },
                Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Picked(2)),
                    counter: Counter::PlusOne,
                    count: Value::Fixed(1),
                },
            ],
            ..Body::default()
        };
        let st = Subtypes::default();
        let compiled = compile(&body, &st).expect("compiles");
        let add_ops: Vec<Instr> = compiled
            .ops
            .iter()
            .filter_map(|&w| Instr::decode(w).ok())
            .filter(|i| i.op == Opcode::AddCounters)
            .collect();
        assert_eq!(add_ops.len(), 2, "{add_ops:?}");
        // Pick 1 belongs to Target(1) -> putter register 1 (not Target(0)'s register 0).
        let Arg::Imm(imm1) = add_ops[0].args[1] else {
            panic!("expected imm");
        };
        assert_eq!(counter_putter(imm1), Some(1));
        // Pick 2 belongs to You -> controller (None).
        let Arg::Imm(imm2) = add_ops[1].args[1] else {
            panic!("expected imm");
        };
        assert_eq!(counter_putter(imm2), None);
    }
}
