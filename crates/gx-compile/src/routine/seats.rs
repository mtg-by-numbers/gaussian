//! Per-seat routine loop helper (`FOR_EACH_SEAT`) for [`super`].

use gx_ir::effect::{Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{ObjRef, PlayerRef, PlayerSet};
use gx_prog::filter::seats;

use super::{Text, one_obj, patch_skips, player};
use crate::filter::Refusal;

/// Whether target `i` may name a player (CR 115.1, 115.4).
fn names_player(i: u8, targets: &[Target]) -> bool {
    targets
        .get(usize::from(i))
        .is_some_and(|x| matches!(x.kind, TargetKind::Player | TargetKind::Any))
}

/// Refuses a union batch with a multi-seat damage arm beside a target arm
/// that may name a player: the seat loop cannot skip the targeted seat, so
/// that player would be dealt damage twice (CR 608.2f). Emits nothing.
pub(super) fn check_union(arms: &[Effect], targets: &[Target]) -> Result<(), Refusal> {
    let target = arms.iter().any(|x| {
        matches!(x, Effect::Damage { to: Recipient::Target(i), .. } if names_player(*i, targets))
    });
    let multi = arms.iter().any(|x| {
        matches!(
            x,
            Effect::Damage {
                to: Recipient::Players(PlayerSet::All | PlayerSet::Opponents(_)),
                ..
            }
        )
    });
    if target && multi {
        return Err("compile:player set union".into());
    }
    Ok(())
}

/// Emits, for seat `r` (operand `s`) in a union batch, one `EQ` and a hole
/// per earlier seat arm that may name the same seat, records `r`, and
/// returns the holes for [`patch_skips`] (CR 608.2f).
fn seat_skips(r: PlayerRef, s: &str, t: &mut Text<'_>) -> Result<Vec<(u8, usize)>, Refusal> {
    let mut skips = Vec::new();
    let mut k_reg = None;
    let prevs: Vec<PlayerRef> = t
        .batch_seats
        .iter()
        .copied()
        .filter(|&prev| !seats_disjoint(r, prev, t.targets))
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
        skips.push((k, t.pc()));
        t.lines.push(String::new());
    }
    t.batch_seats.push(r);
    Ok(skips)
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
    if !names_player(i, t.targets) {
        return one_obj(ObjRef::Target(i), true, false, t, op);
    }
    if t.batch_seats.contains(&me) {
        return Ok(());
    }
    let skips = seat_skips(me, &format!("r{i}"), t)?;
    one_obj(ObjRef::Target(i), true, false, t, op)?;
    let after = t.pc();
    patch_skips(&mut t.lines, &skips, after);
    Ok(())
}

/// Whether two single-player references can never resolve to the same seat.
fn seats_disjoint(a: PlayerRef, b: PlayerRef, targets: &[Target]) -> bool {
    let is_opp = |i: u8| {
        targets
            .get(usize::from(i))
            .is_some_and(|t| t.players == Players::Opponents)
    };
    matches!(
        (a, b),
        (PlayerRef::You, PlayerRef::Target(i)) | (PlayerRef::Target(i), PlayerRef::You)
            if is_opp(i)
    )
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
            if t.batched && t.batch_seats.contains(r) {
                return Ok(());
            }
            let s = player(r, t)?;
            let skips = if t.batched {
                seat_skips(*r, &s, t)?
            } else {
                Vec::new()
            };
            t.lines.push(op(&s));
            let after = t.pc();
            patch_skips(&mut t.lines, &skips, after);
            return Ok(());
        }
        PlayerSet::All => seats::ALL,
        PlayerSet::Opponents(PlayerRef::You) => seats::OPPONENTS,
        PlayerSet::Opponents(_) => return Err("engine:opponents of another player".into()),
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
