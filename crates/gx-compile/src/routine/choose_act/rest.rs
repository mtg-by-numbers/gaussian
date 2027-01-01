//! `gx-compile::routine::choose_act::rest`: `Effect::ChooseRest`, permanents are
//! chosen and then every other permanent of a set is acted on at once
//! (CR 608.2d, 609.3, 101.4).
//!
//! The choice is `CHOOSE_OBJ` with seat `#255` for each player (every live seat
//! picks among what it controls, the active seat first, CR 101.4), or the one
//! seat, or `CHOOSE_OBJS` (`routine::chosen`) for up to `n` of any player's.
//!
//! A number that is not fixed ("the number of lands controlled by the player who controls the
//! fewest") is counted once before the choice, which is jumped over when it is none.
//!
//! Then `SET_OP sA, sA, #0`, a loop adding every permanent of `rest` to `sA`,
//! `SET_OP sA, sP, #3` (the picks leave), and `MOVE_SET sA` or one batch of the
//! act over `sA` (`choose_act::act_on`). Refusals: `engine:choose rest in a mana
//! ability`, `... in a batch` (a suspension would split it, D4), `engine:choose
//! rest set`.

use super as choose_act;
use super::super::{Compiled, Text, amount, chosen, filter_ref, mill_this_way, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseActKind, ChooseRest, RestChooser};
use gx_ir::filter::{ChosenUpTo, ObjSet, PlayerRef, Zone};
use gx_ir::value::Value;

/// The seat operand of "every live seat" (`gx-core::control::choose::ALL_SEATS`).
pub(super) const ALL_SEATS: u32 = 255;

/// The "up to" bit of the count word above the seat byte.
const UP_TO: u32 = sacrifice::CHOOSE_OBJ_UPTO;

/// Compiles `Effect::ChooseRest(x)` into `t`.
pub(super) fn line(x: &ChooseRest, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:choose rest in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose rest in a batch".into());
    }
    let (
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: pick,
        },
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        },
    ) = (&x.pick, &x.rest)
    else {
        return Err("engine:choose rest set".into());
    };
    let moved = choose_act::moved_to(x.act, c)?;
    let mark = t.next;
    let fixed = match x.n {
        Value::Fixed(n) => Some(u8::try_from(n).map_err(|_| "engine:choose rest count")?),
        _ => None,
    };
    let picks = match (x.chooser, fixed) {
        (RestChooser::EachControls, None) if !x.up_to => {
            let reg = sacrifice::free_set(t, "choose rest")?;
            t.lines.push(format!("SET_OP s{reg}, s{reg}, #0"));
            let n = amount(&x.n, c, t)?;
            let seat = format!("#{ALL_SEATS}");
            sacrifice::emit_counted_choose(&n, &seat, pick, reg, None, c, t)?;
            c.regs = c.regs.max(t.next);
            t.next = mark;
            reg
        }
        (_, None) => return Err("engine:choose rest count".into()),
        (RestChooser::Any, Some(n)) => {
            let up = ChosenUpTo {
                player: PlayerRef::You,
                set: x.pick.clone(),
                n,
            };
            chosen::choose(&up, false, c, t)?;
            0
        }
        (RestChooser::Controls(_) | RestChooser::EachControls, Some(n)) => {
            let reg = sacrifice::free_set(t, "choose rest")?;
            let f = filter_ref(c, pick, t)?;
            let bits = (u32::from(n) << 8) | if x.up_to { UP_TO } else { 0 };
            let word = match x.chooser {
                RestChooser::Controls(p) if bits == 0x100 => player(&p, t)?,
                RestChooser::Controls(p) => {
                    let seat = player(&p, t)?;
                    let k = t.reg()?;
                    t.lines.push(format!("ADD r{k}, {seat}, #{bits}"));
                    format!("r{k}")
                }
                _ => {
                    let k = t.reg()?;
                    // Test-only wrong compile: the controller alone chooses.
                    let seat = if crate::toggle::on("choose-rest-controller-only") {
                        0
                    } else {
                        ALL_SEATS
                    };
                    t.lines.push(format!("LOAD r{k}, #{}", seat | bits));
                    format!("r{k}")
                }
            };
            t.lines.push(format!("CHOOSE_OBJ r{reg}, {f}, {word}"));
            reg
        }
    };
    finish(picks, &x.rest, x.act, moved, mark, c, t)
}

/// Takes `picks` (set register) out of the permanents of `rest` and acts on
/// what is left: one `MOVE_SET` (`moved`) or one batch of `act`.
pub(super) fn finish(
    picks: u8,
    rest: &ObjSet,
    act: ChooseActKind,
    moved: Option<(u16, u8)>,
    mark: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let all = (0..6u8)
        .find(|&i| i != picks && !sacrifice::names_set(t, i))
        .ok_or("engine:choose rest beside a set register")?;
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    let inner = t.next;
    mill_this_way::collect_into(rest, all, c, t)?;
    c.regs = c.regs.max(t.next);
    t.next = inner;
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): the
    // picks are not kept out of the rest.
    if !crate::toggle::on("choose-rest-includes-picks") {
        t.lines.push(format!("SET_OP s{all}, s{picks}, #3"));
    }
    t.next = mark;
    if let Some((zone, cause)) = moved {
        t.lines.push(format!("MOVE_SET s{all}, #{zone}, #{cause}"));
        return crate::routine::linked::moved(all, zone, t);
    }
    choose_act::act_on(act, true, all, t)?;
    t.next = mark;
    Ok(())
}
