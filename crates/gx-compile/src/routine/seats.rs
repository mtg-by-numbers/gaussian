//! Per-seat routine loop helper (`FOR_EACH_SEAT`) for [`super`].

use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_prog::filter::seats;

use super::{Text, player};
use crate::filter::Refusal;

/// `each_obj` for players: one seat, or a `FOR_EACH_SEAT` loop.
pub(super) fn each_seat(
    p: &PlayerSet,
    alone: bool,
    t: &mut Text<'_>,
    op: impl Fn(&str) -> String,
) -> Result<(), Refusal> {
    let code = match p {
        PlayerSet::One(r) => {
            let s = player(r, t)?;
            t.lines.push(op(&s));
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
