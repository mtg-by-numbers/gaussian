//! Per-seat routine loop helper (`FOR_EACH_SEAT`) for [`super`].

use gx_ir::discard::Discard;
use gx_ir::effect::{Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::Library;
use gx_ir::players::Seats;
use gx_prog::filter::{prop, seats};

use super::{Compiled, Text, amount, arm_hole, one_obj, patch_arm, patch_skips, player, skip_hole};
use crate::filter::Refusal;

/// The seat set a `FOR_EACH_SEAT` over `s` visits (`gx_prog::filter::seats`).
pub(super) const fn code(s: Seats) -> u16 {
    match s {
        Seats::All => seats::ALL,
        Seats::Opponents => seats::OPPONENTS,
        Seats::OpponentsFromYou => seats::OPPONENTS_FROM_YOU,
        Seats::AllFromYou | Seats::Voters => seats::FROM_YOU,
    }
}

/// What a `FOR_EACH_SEAT` over seat set `code` names when each player it visits makes a choice that
/// another makes for one who leaves (CR 800.4g): the register that keeps who was in the game as the
/// choices began.
pub(super) fn kept(code: u16, t: &mut Text<'_>) -> Result<String, Refusal> {
    let who = t.reg()?;
    let prop = u16::from(prop::SEAT_BIT) | (code + 1) << 8;
    t.lines.push(format!("GET r{who}, ctx.controller, #{prop}"));
    Ok(format!("r{who}"))
}

/// Whether target `i` may name a player (CR 115.1, 115.4).
fn names_player(i: u8, targets: &[Target]) -> bool {
    targets
        .get(usize::from(i))
        .is_some_and(|x| matches!(x.kind, TargetKind::Player | TargetKind::Any))
}

/// Classifies a player-set operand into multi-seat and total player-arm counts.
fn classify_player_set(p: &PlayerSet, multi: &mut usize, player_arms: &mut usize) {
    match p {
        PlayerSet::One(_) => *player_arms += 1,
        PlayerSet::All | PlayerSet::Opponents(_) | PlayerSet::OpponentsExcept(_) => {
            *multi += 1;
            *player_arms += 1;
        }
    }
}

/// Counts the arm of a union batch whose recipient is `to`.
fn classify_recipient(
    to: Option<&Recipient>,
    targets: &[Target],
    multi: &mut usize,
    player_arms: &mut usize,
) {
    match to {
        Some(Recipient::Target(i)) if names_player(*i, targets) => *player_arms += 1,
        Some(Recipient::Players(p)) => classify_player_set(p, multi, player_arms),
        Some(
            Recipient::Target(_)
            | Recipient::Objects(_)
            | Recipient::Live(_)
            | Recipient::AttackedBy(_)
            | Recipient::PlayerOrPlaneswalker(_),
        )
        | None => {}
    }
}

/// Recursively counts multi-seat and player-affecting arms in a union batch,
/// descending through nested union-batch sentinels (CR 608.2f).
fn scan_union(arms: &[Effect], targets: &[Target], multi: &mut usize, player_arms: &mut usize) {
    for e in arms {
        match e {
            Effect::If {
                cond: Cond::OnEvent(inner),
                then,
                otherwise,
            } if otherwise.is_empty() && matches!(&**inner, Cond::All(v) if v.is_empty()) => {
                scan_union(then, targets, multi, player_arms);
            }
            Effect::RedirectNext { shield, .. } => {
                scan_union(std::slice::from_ref(&**shield), targets, multi, player_arms);
            }
            Effect::NextTimeFrom(x) => {
                classify_recipient(x.to.as_ref(), targets, multi, player_arms);
            }
            Effect::MakeReplacement(x) => {
                classify_recipient(x.event.names(), targets, multi, player_arms);
            }
            Effect::MakePrinted(x) => {
                let on = x.on.map(|p| Recipient::Players(PlayerSet::One(p)));
                let it = x.it.map(|o| Recipient::Objects(ObjSet::One(o)));
                classify_recipient(on.or(it).as_ref(), targets, multi, player_arms);
            }
            Effect::Damage { to, .. }
            | Effect::DamageFrom { to, .. }
            | Effect::PreventNext { to, .. }
            | Effect::PreventNextFromChosenSource { to: Some(to), .. } => {
                classify_recipient(Some(to), targets, multi, player_arms);
            }
            Effect::GainLife(p, _)
            | Effect::LoseLife(p, _)
            | Effect::SetLife(p, _)
            | Effect::Draw(p, _)
            | Effect::Mill(p, _)
            | Effect::PutPlayerCounters { players: p, .. }
            | Effect::LosePlayerCounters(p, _)
            | Effect::PreventToPlayers { players: p, .. }
            | Effect::Sacrifice { players: p, .. } => {
                classify_player_set(p, multi, player_arms);
            }
            Effect::Discard(d) => match &**d {
                Discard::Cards { players, .. } => {
                    classify_player_set(players, multi, player_arms);
                }
                Discard::ChosenFromHand { from, .. } => {
                    classify_player_set(&PlayerSet::One(*from), multi, player_arms);
                }
                Discard::ChosenFromShown { chooser, from, .. } => {
                    classify_player_set(&PlayerSet::One(*chooser), multi, player_arms);
                    classify_player_set(&PlayerSet::One(*from), multi, player_arms);
                }
                Discard::Picked { player, .. } | Discard::AllBut { player, .. } => {
                    classify_player_set(&PlayerSet::One(*player), multi, player_arms);
                }
                Discard::AnyNumber | Discard::Objects(_) => {}
            },
            Effect::ForEachPlayer(_) => {
                *multi += 1;
                *player_arms += 1;
            }
            Effect::BecomeMonarch(_)
            | Effect::TakeInitiative(_)
            | Effect::Venture(_)
            | Effect::Populate(_) => *player_arms += 1,
            Effect::Library(lib) => {
                if let Library::Shuffle(p) = &**lib {
                    classify_player_set(p, multi, player_arms);
                }
            }
            _ => {}
        }
    }
}

/// Whether two creations of a union batch name two players that may be one (CR 608.2f): each
/// arm creates its tokens, so a player both name would get them twice.
fn makers_may_be_one(arms: &[Effect], t: &Text<'_>) -> bool {
    let who: Vec<PlayerRef> = arms
        .iter()
        .map(|e| match e {
            Effect::TokensEnter(x) => &x.make,
            _ => e,
        })
        .filter_map(|e| match e {
            Effect::CreateTokens(k) => Some(k.who),
            Effect::CreateTokensSized(k, _) => Some(k.who),
            _ => None,
        })
        .collect();
    who.iter().enumerate().any(|(i, a)| {
        who.iter()
            .skip(i + 1)
            .any(|b| a != b && !seats_disjoint(*a, *b, t))
    })
}

/// Refuses a union batch that mixes a multi-seat arm with any other
/// player-affecting arm: the seat loop cannot skip a seat already handled by
/// another arm, so overlapping players would be affected twice (CR 608.2f).
/// Emits nothing.
pub(super) fn check_union(arms: &[Effect], t: &Text<'_>) -> Result<(), Refusal> {
    let (mut multi, mut player_arms) = (0, 0);
    scan_union(arms, t.targets, &mut multi, &mut player_arms);
    if (multi >= 1 && player_arms >= 2) || makers_may_be_one(arms, t) {
        return Err("compile:player set union".into());
    }
    Ok(())
}

/// Emits, for seat `r` (operand `s`) in a union batch, one `EQ` and a skip
/// per earlier seat arm that may name the same seat, records `r`, and
/// returns the holes and the register they test for [`patch_arm`] (CR 608.2f).
/// An earlier arm whose target is illegal skips nothing (CR 608.2b).
fn seat_skips(
    r: PlayerRef,
    s: &str,
    t: &mut Text<'_>,
) -> Result<(Vec<usize>, Option<u8>), Refusal> {
    let mut skips = Vec::new();
    let mut k_reg = None;
    let prevs: Vec<PlayerRef> = t
        .batch_seats
        .iter()
        .copied()
        .filter(|&prev| !seats_disjoint(r, prev, t))
        .collect();
    for prev in prevs {
        let prev_op = player(&prev, t)?;
        let k = match k_reg {
            Some(k) => k,
            None => {
                let k = t.reg()?;
                k_reg = Some(k);
                k
            }
        };
        t.lines.push(format!("EQ r{k}, {s}, {prev_op}"));
        skips.push(arm_hole(&mut t.lines, k));
    }
    t.batch_seats.push(r);
    Ok((skips, k_reg))
}

/// A union batch's target damage arm (CR 608.2f). When the target may name a
/// player it is also a seat arm: it skips its op when an earlier seat arm
/// names the same seat, and later seat arms skip theirs. An object ref never
/// equals a seat number, so a creature target is never skipped.
pub(super) fn target_arm(
    i: u8,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let me = PlayerRef::Target(i);
    if !t.dedup_seats || !names_player(i, t.targets) {
        return one_obj(ObjRef::Target(i), true, false, t, op);
    }
    if t.batch_seats.contains(&me) {
        return Ok(());
    }
    let (skips, k) = seat_skips(me, &format!("r{i}"), t)?;
    one_obj(ObjRef::Target(i), true, false, t, op)?;
    let after = t.pc();
    patch_arm(&mut t.lines, &skips, k, after);
    Ok(())
}

/// Whether two single-player references can never resolve to the same seat.
fn seats_disjoint(a: PlayerRef, b: PlayerRef, t: &Text<'_>) -> bool {
    let you = PlayerRef::You;
    let ((PlayerRef::Target(i), other) | (other, PlayerRef::Target(i))) = (a, b) else {
        return false;
    };
    let aimed = t.targets.get(usize::from(i));
    // CR 608.2d: past the targets, the register of an opponent an earlier instruction chose.
    other == you && aimed.map_or(t.rivals.contains(&i), |x| x.players == Players::Opponents)
}

/// Emits `op` for one seat (deduplicating within a union batch) or a `FOR_EACH_SEAT` loop.
pub(super) fn each_seat(
    p: &PlayerSet,
    alone: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let code = match p {
        PlayerSet::One(r) => {
            if t.dedup_seats && t.batch_seats.contains(r) {
                return Ok(());
            }
            let s = player(r, t)?;
            let (skips, k) = if t.dedup_seats {
                seat_skips(*r, &s, t)?
            } else {
                (Vec::new(), None)
            };
            t.lines.push(op(&s));
            let after = t.pc();
            patch_arm(&mut t.lines, &skips, k, after);
            return Ok(());
        }
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        // CR 102.3: the opponents of the player `x` names are every player but `x`.
        PlayerSet::Opponents(x) => return except_seat((seats::ALL, *x), alone, t, op),
        PlayerSet::OpponentsExcept(x) => return except_seat((seats::OPPONENTS, *x), alone, t, op),
    };
    let r = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(op(&format!("r{r}")));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{r}, #{code}, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// Emits `op` for each seat of `among` ([`seats`]) except the player `x`
/// names (CR 102.3, 603.2): the seat loop, its body skipped at the
/// seat equal to `x`. `x` is read once, before the loop.
fn except_seat(
    (among, x): (u16, PlayerRef),
    alone: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let skip = player(&x, t)?;
    let r = t.reg()?;
    let k = t.reg()?;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    if crate::toggle::on("other-opponents-include-named") {
        t.lines.push(format!("EQ r{k}, r{r}, #255"));
    } else {
        t.lines.push(format!("EQ r{k}, r{r}, {skip}"));
    }
    let hole = skip_hole(&mut t.lines, k, true);
    t.lines.push(op(&format!("r{r}")));
    let next = t.pc();
    patch_skips(&mut t.lines, &[hole], next);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_SEAT r{r}, #{among}, #{end}");
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// Whether `e` is one of the five instructions [`super::seat_line`] emits for
/// each seat: a draw, a mill, a life gain, a life loss or a life-total set.
pub(super) fn is_seat_line(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Draw(..)
            | Effect::Mill(..)
            | Effect::GainLife(..)
            | Effect::LoseLife(..)
            | Effect::SetLife(..)
            | Effect::ReduceSpeed { .. }
    )
}

/// `DESIGNATE`'s seat id of speed (`gx_state::event::designation::SPEED`, CR 702.179).
const SPEED: u8 = 8;

/// [`speed`] for the `ReduceSpeed` effect.
pub(super) fn speed_at(
    e: &gx_ir::effect::Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let gx_ir::effect::Effect::ReduceSpeed {
        player,
        amount,
        floor,
    } = e
    else {
        return Err("compile:not a speed reduction".into());
    };
    speed(player, amount, floor, c, t)
}

/// Reduces a player's speed by an amount, never below its floor (CR 702.179f).
pub(super) fn speed(
    p: &PlayerRef,
    n: &gx_ir::value::Value,
    floor: &gx_ir::value::Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 702.179f): the reduction does nothing.
    if crate::toggle::on("speed-reduce-ignored") {
        return Ok(());
    }
    let who = player(p, t)?;
    let cur = t.reg()?;
    t.lines.push(format!("GET r{cur}, {who}, #{}", prop::SPEED));
    let down = amount(n, c, t)?;
    let low = amount(floor, c, t)?;
    let next = t.reg()?;
    t.lines.push(format!("SUB r{next}, r{cur}, {down}"));
    // Wrong compile (scenario mutant, CR 702.179f): the floor is ignored.
    if !crate::toggle::on("speed-floor-ignored") {
        t.lines.push(format!("MAX r{next}, r{next}, {low}"));
    }
    t.lines.push(format!("DESIGNATE {who}, #{SPEED}, r{next}"));
    Ok(())
}
