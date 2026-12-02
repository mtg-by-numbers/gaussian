//! Per-seat routine loop helper (`FOR_EACH_SEAT`) for [`super`].

use gx_ir::effect::{Players, Target};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_prog::filter::seats;

use super::{Text, patch_skips, player};
use crate::filter::Refusal;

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
            let mut skips = Vec::new();
            if t.batched {
                let mut k_reg = None;
                let prevs: Vec<PlayerRef> = t
                    .batch_seats
                    .iter()
                    .copied()
                    .filter(|&prev| !seats_disjoint(*r, prev, t.targets))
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
                t.batch_seats.push(*r);
            }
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
