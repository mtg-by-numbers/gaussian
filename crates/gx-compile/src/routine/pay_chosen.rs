//! `gx-compile::routine::pay_chosen`: "you may put a card milled this way into your hand" as a payment (CR 118.12, 608.2c, 701.17a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Pay` of one `Move { MovedWhere(i, f), 1, Hand }` after the controller's mill `i` | the pick of `ChooseCards { You, MovedWhere(i, f), 1, up to, Hand }` (`put_from_hand::cards`: one `CHOOSE_HAND` pick list with the milled cards that pass `f`, or none, then `MOVE_SET`); `COUNT_SET rK, sN, #0` after it, so `rK` is 1 when a card moved and 0 when none did | 118.12, 608.2c, 701.17a |
//! | `Pay` of one `Discard { 1, f, random: false }` (CR 701.9a: "you may discard a card. If you do, ...") | one `CHOOSE_HAND` pick list of the controller's hand cards that pass `f`, a pick each, and a decline ("up to one"); `MOVE_SET sN, #3, #4` discards the pick; `COUNT_SET rK, sN, #0` | 118.12, 608.2d, 701.9a |
//! | `Pay` of `OneOf` whose options are all the same single-object pick action in the same zone (CR 118.12, 608.2d: "unless you discard an X or Y card") | the same single pick list over `Filter::AnyOf` of every option's filter, with `DONE` and no `PAY_COST` | 118.12, 608.2d |
//! | `Pay` of one `Move` from the battlefield to hand or exile whose set names no player (CR 118.12a: "unless you return an enchantment to its owner's hand") | `ADD rK, ctx.controller, #(1 << 8)`; `CHOOSE_OBJS rM, #f, rK` (a pick of a permanent of any seat that passes `f`, or none); `MOVE_SET s0, #zone, #cause`; `COUNT_SET rK, s0, #0`; refuses when `s0` is taken | 118.12a, 608.2d |
//! | `PayBy` (not `must`) of one such pick part (sacrifice, discard, tap or move of one object), the payer a player the ability names | `EQ rE, <payer>, ctx.controller`; `JUMP_IF rE, #pick`; the payer's `PAY_COST` pair into `rK` (`pay::line_by`, a yes or no); `JUMP #end`; at `#pick` the pick list above, then `MAX rK, rP, rP`: the payer who is the ability's controller as it resolves picks, another player keeps the yes or no | 118.12, 608.2d |
//! | `Pay` or `PayMust` of `RemoveCountersFrom` ("you may remove a counter from a permanent you control. If you do, ...") | `CHOOSE_OBJ sN, #f, seat` over what holds the counters, up to one or, when not optional, one; `COUNT_SET rK, sN, #0`; for the pick `CHOOSE_VALUE k, #(CHOICE_COUNTER + o)` where no kind is named, then `REMOVE_COUNTERS` | 118.12, 122.1, 608.2d |
//! | `Pay` or `PayMust` of `Blight(n)` ("you may blight N", "blight N") | `CHOOSE_OBJ sN, #f, seat` over the controller's creatures, up to one or, when not optional, one; `COUNT_SET rK, sN, #0`; `ADD_COUNTERS` of `n` -1/-1 counters on the pick, put by the effect | 701.68a, 614.16 |
//! | `Pay` of `DiscardHand` ("you may discard your hand. If you do, ...") | `CHOOSE_MAY rK, ctx.controller`; `JUMP_IF rK`; the discard of every card in the hand (`discard::line`): a yes with an empty hand is paid too, as the cost of an activated ability is | 118.12, 701.9a, 608.2c |
//! | `Cond::Paid(n)`, `n` this payment's number | a copy of `rK` (`pay::cond`) | 608.2c |
//!
//! The payment has no `PAY_COST` ops: what is paid is the pick, which the
//! chooser may decline (CR 118.12). Any other shape of a payment from a mill's
//! cards (several cards, another destination, another player's mill, a
//! mandatory payment) keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::results::{self, fact};
use super::{Compiled, Text, emit_choose_objs_word, filter_ref, player, put_from_hand, sacrifice};
use crate::filter::Refusal;
use gx_ir::cost::CostPart;
use gx_ir::discard::Discard;
use gx_ir::effect::{ChooseCards, Destination};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::Pay;
use gx_ir::value::Value;
use gx_prog::op::{choose_hand, choose_objs};
use std::borrow::Cow;

/// Compiles `x` when it is an optional single-object choice payment (milled
/// card, discard, tap, sacrifice, or single-object move; CR 118.12, 608.2d);
/// `None` for any other payment.
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    if let [part] = x.cost.parts.as_slice()
        && !crate::toggle::on("may-set-yes-no")
        && !crate::toggle::on("split-found-choice-skipped")
        && !c.in_mana_ability()
        && !t.batched
        && let Some(r) = single_pick(part, c, t)
    {
        return Some(r);
    }
    if x.cost.parts == [CostPart::DiscardHand] && !c.in_mana_ability() && !t.batched {
        return Some(whole_hand(c, t));
    }
    let [
        CostPart::Move {
            set,
            count: 1,
            to: Destination::Hand,
        },
    ] = x.cost.parts.as_slice()
    else {
        return None;
    };
    let r = results::read(set).filter(|r| r.filter.is_some())?;
    if results::facts(r.k, t) & fact::YOURS == 0 {
        return None;
    }
    let pick = ChooseCards {
        player: PlayerRef::You,
        set: set.clone(),
        n: 1,
        upto: true,
        to: Some(Destination::Hand),
        tapped: false,
    };
    Some(emit(&pick, c, t))
}

/// [`line`] for a payment that is not optional: a blight ([`blight_one`]), or counters off one permanent,
/// of a kind the payer picks ([`counters_off`]); `None` for any other.
pub(super) fn line_must(
    x: &Pay,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    match x.cost.parts.as_slice() {
        // CR 614.16, 701.68a: an effect that tells its controller to blight puts the counters, no cost does.
        // Wrong compile (scenario mutant): it is paid as a cost.
        [CostPart::Blight(n)]
            if *n > 0
                && !c.in_mana_ability()
                && !t.batched
                && !crate::toggle::on("told-blight-is-a-cost") =>
        {
            Some(blight_one(*n, true, c, t))
        }
        [part] if !c.in_mana_ability() && !t.batched => counters_off(part, true, c, t),
        _ => None,
    }
}

/// "You may discard your hand. If you do" (CR 118.12, 608.2c, 701.9a): the controller's yes or no
/// is the register `Cond::Paid` reads, and every card in hand is discarded at once on a yes. An
/// empty hand is asked for too: a cost asks for no more than it names (CR 118.3).
fn whole_hand(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = super::pay::ordinal(t);
    let paid = t.reg()?;
    t.lines.push(format!("CHOOSE_MAY r{paid}, ctx.controller"));
    let skip = t.pc();
    t.lines.push(String::new());
    let mark = t.next;
    // Test-only wrong compile (CR 701.9a): one card stands for the hand.
    let count = if crate::toggle::on("may-discard-hand-is-one-card") {
        Value::Fixed(1)
    } else {
        Value::Count(Box::new(ObjSet::Zone {
            zone: Zone::Hand,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Any,
        }))
    };
    let all = Discard::Cards {
        players: PlayerSet::One(PlayerRef::You),
        count,
        random: false,
    };
    super::discard::line(&all, c, t)?;
    t.release(mark, c);
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP_IF_NOT r{paid}, #{end}");
    }
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Opens a payment by a player the ability names, `x` (CR 118.12, 608.2d),
/// when it is one part that [`line`] would pose as a pick list: `who` (the
/// payer's operand) is tested against the ability's controller, and the
/// `JUMP_IF` to the pick, filled by [`by_join`], is returned with its
/// register. `None` for any other payment: the payer's yes or no alone.
pub(super) fn by_fork(
    x: &Pay,
    who: &str,
    c: &Compiled,
    t: &mut Text<'_>,
) -> Result<Option<(usize, u8)>, Refusal> {
    let [part] = x.cost.parts.as_slice() else {
        return Ok(None);
    };
    // Test-only wrong compile (CR 608.2d): the caster who pays is asked yes or no first.
    if crate::toggle::on("payer-pick-yes-no")
        || crate::toggle::on("may-set-yes-no")
        || crate::toggle::on("split-found-choice-skipped")
        || c.in_mana_ability()
        || t.batched
        || pick_spec(part).is_none()
    {
        return Ok(None);
    }
    let mark = t.next;
    let e = t.reg()?;
    t.lines.push(format!("EQ r{e}, {who}, ctx.controller"));
    let at = t.pc();
    t.lines.push(String::new());
    t.next = mark;
    Ok(Some((at, e)))
}

/// Closes [`by_fork`] after the payer's `PAY_COST` pair, whose result register
/// is `k`: a jump past the pick, then the controller's pick list (the one
/// [`line`] compiles for `You`), its paid count copied into `k` so a later
/// `Cond::Paid` reads either path (CR 118.12, 608.2c, 608.2d).
pub(super) fn by_join(
    x: &Pay,
    (at, e): (usize, u8),
    k: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let [part] = x.cost.parts.as_slice() else {
        return Err("compile:payer pick".into());
    };
    // Another payer's own path leaves no set of what they gave up.
    if t.this_way.read() {
        return Err(results::THIS_WAY.into());
    }
    let skip = t.pc();
    t.lines.push(String::new());
    let pick = t.pc();
    let floor = t.next;
    single_pick(part, c, t).ok_or_else(|| Refusal::from("compile:payer pick"))??;
    let Some((_, paid)) = t.chosen_pays.pop() else {
        return Err("compile:payer pick".into());
    };
    t.lines.push(format!("MAX r{k}, r{paid}, r{paid}"));
    t.next = floor;
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(at) {
        *l = format!("JUMP_IF r{e}, #{pick}");
    }
    if let Some(l) = t.lines.get_mut(skip) {
        *l = format!("JUMP #{end}");
    }
    Ok(())
}

/// Which single-object optional pick action and zone a cost part performs,
/// so a `CostPart::OneOf` whose options all share one kind folds into a single
/// pick list over the disjunction of their filters (CR 118.12, 608.2d).
#[derive(Clone, Copy, PartialEq, Eq)]
enum PickKind {
    Tap,
    Discard,
    Sacrifice,
    Move(&'static str, u32, (u16, u8)),
    /// A battlefield move of a set that names no controller: the chooser may
    /// pick a permanent of any seat (CR 118.12a).
    MoveAny((u16, u8)),
}

/// Maps a single-object cost part to its [`PickKind`] and filter, or `None`
/// when it is not a controller single-object choice in one zone.
fn pick_spec(part: &CostPart) -> Option<(PickKind, &Filter)> {
    let you = |p: &Option<PlayerSet>| p.is_none() || *p == Some(PlayerSet::One(PlayerRef::You));
    let hw = |gy| {
        choose_hand::pack(
            0,
            1,
            if gy {
                choose_hand::GRAVE
            } else {
                choose_hand::HAND
            },
        )
    };
    let ow = sacrifice::CHOOSE_OBJ_UPTO;
    let dst = |to| {
        if to == Destination::Hand {
            (1, 0)
        } else {
            (5, 3)
        }
    };
    Some(match part {
        CostPart::TapUntapped {
            count: 1,
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
        } if you(players) => (PickKind::Tap, filter),
        CostPart::Discard {
            count: 1,
            filter,
            random: false,
        } => (PickKind::Discard, filter),
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
            count: 1,
        } if you(players) => (PickKind::Sacrifice, filter),
        CostPart::Move {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None,
                    filter,
                },
            count: 1,
            to: to @ (Destination::Hand | Destination::Exile),
        } if !crate::toggle::on("pay-move-yours-only") => (PickKind::MoveAny(dst(*to)), filter),
        CostPart::Move {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players,
                    filter,
                },
            count: 1,
            to: to @ (Destination::Hand | Destination::Exile),
        } if you(players) => (PickKind::Move("CHOOSE_OBJ", ow, dst(*to)), filter),
        CostPart::Move {
            set:
                ObjSet::Zone {
                    zone: z @ (Zone::Graveyard | Zone::Hand),
                    players: Some(PlayerSet::One(PlayerRef::You)),
                    filter,
                },
            count: 1,
            to: to @ (Destination::Exile | Destination::Hand),
        } if *z == Zone::Graveyard || *to == Destination::Exile => (
            PickKind::Move("CHOOSE_HAND", hw(*z == Zone::Graveyard), dst(*to)),
            filter,
        ),
        _ => return None,
    })
}

/// Single-object optional payments compiled as one pick list with `DONE`
/// (CR 118.12, 608.2d): discard, tap untapped, sacrifice, zone move of 1, or
/// a `OneOf` whose options are all the same single-object pick in one zone.
fn single_pick(part: &CostPart, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<(), Refusal>> {
    // CR 701.68a, 608.2d: blight N is one creature you control or none, never a yes or no first.
    if let CostPart::Blight(n) = part
        && *n > 0
        && !crate::toggle::on("blight-asks-yes-no")
    {
        return Some(blight_one(*n, false, c, t));
    }
    if let Some(r) = counters_off(part, false, c, t) {
        return Some(r);
    }
    let (kind, filter) = match part {
        CostPart::OneOf(opts) if opts.len() >= 2 => {
            let mut kind = None;
            let mut filters = Vec::with_capacity(opts.len());
            for opt in opts {
                let [p] = opt.parts.as_slice() else {
                    return None;
                };
                let (k, f) = pick_spec(p)?;
                if *kind.get_or_insert(k) != k {
                    return None;
                }
                filters.push(f.clone());
            }
            (kind?, Cow::Owned(Filter::AnyOf(filters)))
        }
        other => {
            let (k, f) = pick_spec(other)?;
            (k, Cow::Borrowed(f))
        }
    };
    Some(match kind {
        PickKind::Tap => tap_one(&filter, c, t),
        PickKind::Discard => move_one(
            &filter,
            "CHOOSE_HAND",
            choose_hand::pack(0, 1, choose_hand::HAND),
            (3, 4),
            "discard",
            c,
            t,
        ),
        PickKind::Sacrifice => move_one(
            &filter,
            "CHOOSE_OBJ",
            sacrifice::CHOOSE_OBJ_UPTO,
            (3, 2),
            "sacrifice",
            c,
            t,
        ),
        PickKind::Move(op, word, to) => move_one(&filter, op, word, to, "move", c, t),
        PickKind::MoveAny(to) => move_any(&filter, to, c, t),
    })
}

/// Emits an optional single-object pick (`CHOOSE_OBJ` or `CHOOSE_HAND` up to 1)
/// and returns `(pay_ordinal, set_reg, paid_reg, scratch_mark)`.
fn pick_one(
    filter: &Filter,
    op: &str,
    word: u32,
    what: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(usize, u8, u8, u8), Refusal> {
    let n = super::pay::ordinal(t);
    let set = sacrifice::free_set(t, what)?;
    let paid = t.reg()?;
    let mark = t.next;
    let f = filter_ref(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let k = t.reg()?;
    if op == "CHOOSE_HAND" {
        c.words.push(word);
        t.lines
            .push(format!("ADD r{k}, {seat}, k@F{}", c.words.len() - 1));
    } else {
        t.lines.push(format!("ADD r{k}, {seat}, #{word}"));
    }
    t.lines.push(format!("{op} r{set}, {f}, r{k}"));
    t.next = mark;
    Ok((n, set, paid, mark))
}

/// Optional single-object pick + `MOVE_SET` + `COUNT_SET` into `t.chosen_pays`.
fn move_one(
    filter: &Filter,
    op: &str,
    word: u32,
    (zone, cause): (u16, u8),
    what: &str,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (n, set, paid, _) = pick_one(filter, op, word, what, c, t)?;
    // CR 608.2h: what a later step reads of the pick is read before it moves.
    // Scenario mutant: the read after the move, of a permanent no longer there.
    let late = crate::toggle::on("paid-object-read-after-move");
    if !late {
        results::capture(set, false, t)?;
    }
    t.lines.push(format!(
        "MOVE_SET s{set}, #{zone}, #{}",
        u16::from(cause) | t.this_way.lki_flag()
    ));
    results::record_this_way(t);
    if late {
        results::capture(set, false, t)?;
    }
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    super::linked::moved_paid(set, zone, t)?;
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Optional move of one permanent of any seat (`CHOOSE_OBJS` up to one, the
/// pick in `s0`, then `MOVE_SET`; CR 118.12a, 608.2d).
fn move_any(
    filter: &Filter,
    (zone, cause): (u16, u8),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if sacrifice::free_set(t, "move")? != 0 {
        return Err("engine:move beside a set register".into());
    }
    let n = super::pay::ordinal(t);
    let paid = t.reg()?;
    let mark = t.next;
    // Test-only wrong compile (CR 118.12a): the text's own tests are dropped.
    let any = Filter::AllOf(Vec::new());
    let filter = if crate::toggle::on("pay-move-ignores-filter") {
        &any
    } else {
        filter
    };
    let f = filter_ref(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let k = t.reg()?;
    let mask = t.reg()?;
    emit_choose_objs_word(k, &seat, 0, 1, choose_objs::PLAIN, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
    t.next = mark;
    // CR 608.2h: what a later step reads of the pick is read before it moves.
    let late = crate::toggle::on("paid-object-read-after-move");
    if !late {
        results::capture(0, false, t)?;
    }
    t.lines.push(format!(
        "MOVE_SET s0, #{zone}, #{}",
        u16::from(cause) | t.this_way.lki_flag()
    ));
    results::record_this_way(t);
    if late {
        results::capture(0, false, t)?;
    }
    t.lines.push(format!("COUNT_SET r{paid}, s0, #0"));
    super::linked::moved_paid(0, zone, t)?;
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Optional single-permanent tap (`CHOOSE_OBJ` up to one over untapped + `TAP` batch).
fn tap_one(filter: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let untapped = Filter::Not(Box::new(Filter::Tapped));
    let fl = match filter {
        x if *x == untapped => filter.clone(),
        Filter::AllOf(v) if v.contains(&untapped) => filter.clone(),
        Filter::AllOf(v) => Filter::AllOf(v.iter().cloned().chain([untapped]).collect()),
        other => Filter::AllOf(vec![other.clone(), untapped]),
    };
    let (n, set, paid, mark) =
        pick_one(&fl, "CHOOSE_OBJ", sacrifice::CHOOSE_OBJ_UPTO, "tap", c, t)?;
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    let o = t.reg()?;
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("TAP r{o}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    t.next = mark;
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// Blight N (CR 701.68a, 608.2d): one pick list over the creatures you control, with `DONE` unless it
/// `must` be done, then N -1/-1 counters on the pick; paid when one was picked.
fn blight_one(n: u8, must: bool, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let creature = Filter::Type(gx_ir::filter::CardType::Creature);
    let (ord, set, paid, mark) = pick_one(
        &creature,
        "CHOOSE_OBJ",
        if must { 0 } else { sacrifice::CHOOSE_OBJ_UPTO },
        "blight",
        c,
        t,
    )?;
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    let o = t.reg()?;
    // Wrong compile (scenario mutant): one counter whatever the count (CR 701.68a).
    let n = if crate::toggle::on("blight-pick-one-counter") {
        1
    } else {
        n
    };
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!(
        "ADD_COUNTERS r{o}, #{}, #{n}",
        super::counter::MINUS_ONE
    ));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    // CR 118.12, 608.2c: a later step speaks of "the blighted creature". After the counters: the
    // engine leaves out who can't have them as long as nothing else reads the pick before they go on.
    results::capture(set, false, t)?;
    results::record_this_way_reg(t, set);
    t.next = mark;
    t.chosen_pays.push((ord, paid));
    Ok(())
}

/// "Remove a counter from a permanent you control" as a payment (CR 118.12, 122.1, 608.2d): one pick list of
/// the permanents that hold the counters, with a decline unless the payment `must` be made; where the text
/// names no kind, the payer picks one among those on it (`exec::choice::counter_kind`). `None` for another part.
fn counters_off(
    part: &CostPart,
    must: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    let CostPart::RemoveCountersFrom {
        filter,
        counter,
        count,
    } = part
    else {
        return None;
    };
    Some(counters_off_one(filter, (*counter, *count), must, c, t))
}

fn counters_off_one(
    filter: &Filter,
    (counter, count): (Option<gx_ir::effect::Counter>, u8),
    must: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    use gx_prog::op::{CHOICE_COUNTER, COUNTER_IN};
    if counter.is_none() && count != 1 {
        return Err("engine:cost remove counters any kind".into());
    }
    let of = counter.unwrap_or(gx_ir::effect::Counter::EachKind);
    let kind = crate::filter::counters::id(of, t.st)?;
    let holds = Filter::Counters {
        kind: of,
        cmp: gx_ir::value::Cmp::Ge,
        value: Value::Fixed(i32::from(count)),
    };
    let held = Filter::AllOf(vec![filter.clone(), holds]);
    // Wrong compile (scenario mutant): a decline is among the choices always.
    let word = if must && !crate::toggle::on("counter-payment-may-be-declined") {
        0
    } else {
        sacrifice::CHOOSE_OBJ_UPTO
    };
    let (n, set, paid, mark) = pick_one(&held, "CHOOSE_OBJ", word, "counters", c, t)?;
    t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    if counter.is_none() {
        let k = t.reg()?;
        t.lines.push(format!(
            "CHOOSE_VALUE r{k}, #{}, ctx.controller",
            CHOICE_COUNTER + u16::from(o)
        ));
        let kind = COUNTER_IN + u16::from(k);
        t.lines.push(format!("REMOVE_COUNTERS r{o}, #{kind}, #1"));
    } else {
        t.lines
            .push(format!("REMOVE_COUNTERS r{o}, #{kind}, #{count}"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{set}, #{end}");
    }
    t.next = mark;
    t.chosen_pays.push((n, paid));
    Ok(())
}

/// The pick, then the register that says a card moved.
fn emit(pick: &ChooseCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let n = super::pay::ordinal(t);
    put_from_hand::cards(pick, c, t)?;
    let Some(set) = t.lines.last().and_then(|l| {
        l.strip_prefix("MOVE_SET s")?
            .split(',')
            .next()?
            .parse::<u8>()
            .ok()
    }) else {
        return Err("compile:payment pick".into());
    };
    let paid = t.reg()?;
    // Test-only wrong compile (CR 118.12): the payment reads as made though
    // the chooser took none.
    if crate::toggle::on("chosen-pay-always-paid") {
        t.lines.push(format!("LOAD r{paid}, #1"));
    } else {
        t.lines.push(format!("COUNT_SET r{paid}, s{set}, #0"));
    }
    t.chosen_pays.push((n, paid));
    Ok(())
}
