//! `gx-compile::routine::choose_act::kinds`: `Effect::ChooseKinds`, one
//! permanent is picked for each of several kinds and every other permanent of
//! a set is then acted on at once (CR 608.2d, 101.4).
//!
//! One pick list per kind, each into a scratch set that is added to the picks
//! (`SET_OP #2`). `EachControls`: `FOR_EACH_SEAT` over the live seats with the
//! kinds inside, each a `CHOOSE_OBJ` by the loop's seat among what it controls:
//! a seat makes all its choices before the next (CR 101.4). `ForEachPlayer`: the
//! controller picks (`CHOOSE_OBJS`, any controller's permanents), once per seat
//! offset of the table (`Controller(You)`, then `OpponentSeat(i)`, which matches
//! nothing past the seats in the game). The rest is `rest::finish`. Refusals:
//! `engine:choose kinds in a mana ability`, `... in a batch` (a suspension
//! would split it, D4), `engine:choose kinds set` and `engine:choose kinds
//! beside a set register`.

use super as choose_act;
use super::super::{Compiled, Text, filter_ref_regs, player, sacrifice};
use super::rest;
use crate::filter::Refusal;
use gx_ir::effect::{ChooseKinds, KindsChooser};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_prog::filter::seats;

/// Most seats a game has (`gx-encode::view::MAX_SEATS`): the offsets a
/// controller's pick list per player is unrolled over.
const SEATS: u8 = 8;

/// Compiles `Effect::ChooseKinds(x)` into `t`.
pub(super) fn line(x: &ChooseKinds, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:choose kinds in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose kinds in a batch".into());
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
        return Err("engine:choose kinds set".into());
    };
    let moved = choose_act::moved_to(x.act, c)?;
    let mark = t.next;
    let picks = sacrifice::free_set(t, "choose kinds")?;
    // `CHOOSE_OBJS` delivers to `s0`, so the picks of a controller's lists wait in `s1`.
    let picks = if x.chooser == KindsChooser::ForEachPlayer {
        if picks != 0 || sacrifice::names_set(t, 1) {
            return Err("engine:choose kinds beside a set register".into());
        }
        1
    } else {
        picks
    };
    t.lines.push(format!("SET_OP s{picks}, s{picks}, #0"));
    let tmp = sacrifice::free_set(t, "choose kinds")?;
    // Test-only wrong compile: no seat loop, a round of seats per kind.
    let by_kind = crate::toggle::on("choose-kinds-by-kind");
    let seat = (x.chooser == KindsChooser::EachControls && !by_kind)
        .then(|| t.reg())
        .transpose()?;
    let l = Lists {
        picks,
        tmp,
        mark,
        up_to: x.up_to,
        seat,
    };
    // Test-only wrong compile (docs/hld/16-scenarios.md, "Oracle faces"): one
    // kind gets a pick list.
    let shown = if crate::toggle::on("choose-kinds-first-only") {
        1
    } else {
        x.kinds.len()
    };
    let head = t.pc();
    if seat.is_some() {
        t.lines.push(String::new());
    }
    let body = t.next;
    for kind in x.kinds.iter().take(shown) {
        match x.chooser {
            KindsChooser::EachControls => each_list(&of_kind(pick, kind, None), &l, c, t)?,
            KindsChooser::ForEachPlayer => controller_lists(pick, kind, &l, c, t)?,
        }
        t.next = body;
    }
    if let Some(s) = seat {
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        if let Some(h) = t.lines.get_mut(head) {
            *h = format!("FOR_EACH_SEAT r{s}, #{}, #{end}", seats::ALL);
        }
    }
    t.next = mark;
    rest::finish(picks, &x.rest, x.act, moved, mark, c, t)
}

/// Where a kind's picks go: the set register `picks`, through `tmp`.
struct Lists {
    picks: u8,
    tmp: u8,
    mark: u8,
    up_to: bool,
    seat: Option<u8>,
}

/// One pick list in which the loop's seat picks among what it controls (no
/// loop: every seat in one round, the wrong compile).
fn each_list(f: &Filter, l: &Lists, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let bits = (1u32 << 8)
        | if l.up_to {
            sacrifice::CHOOSE_OBJ_UPTO
        } else {
            0
        };
    let f = filter_ref_regs(c, f, t)?;
    let k = t.reg()?;
    match l.seat {
        Some(s) => t.lines.push(format!("ADD r{k}, r{s}, #{bits}")),
        None => t
            .lines
            .push(format!("LOAD r{k}, #{}", rest::ALL_SEATS | bits)),
    }
    t.lines.push(format!("CHOOSE_OBJ r{}, {f}, r{k}", l.tmp));
    t.lines.push(format!("SET_OP s{}, s{}, #2", l.picks, l.tmp));
    c.regs = c.regs.max(t.next);
    Ok(())
}

/// The controller's pick lists of `kind`, one per seat offset.
fn controller_lists(
    pick: &Filter,
    kind: &Filter,
    l: &Lists,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // `CHOOSE_OBJS` counts "up to n" unless the word is `CHOOSE_OBJS_ONE`.
    let words = if l.up_to {
        1
    } else {
        sacrifice::CHOOSE_OBJS_ONE
    };
    // Test-only wrong compile: the controller picks only among their own.
    let seats = if crate::toggle::on("choose-kinds-own-only") {
        1
    } else {
        SEATS
    };
    for offset in 0..seats {
        let rel = match offset {
            0 => Relation::You,
            i => Relation::OpponentSeat(i - 1),
        };
        let f = filter_ref_regs(c, &of_kind(pick, kind, Some(rel)), t)?;
        let seat = player(&PlayerRef::You, t)?;
        let (k, mask) = (t.reg()?, t.reg()?);
        t.lines.push(format!("ADD r{k}, {seat}, #{}", words << 8));
        t.lines.push("SET_OP s0, s0, #0".into());
        t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{k}"));
        t.lines.push(format!("SET_OP s{}, s0, #2", l.picks));
        c.regs = c.regs.max(t.next);
        t.next = l.mark;
    }
    Ok(())
}

/// The permanents of `pick` that are of `kind`, and `rel` controls them.
fn of_kind(pick: &Filter, kind: &Filter, rel: Option<Relation>) -> Filter {
    let mut all = vec![pick.clone(), kind.clone()];
    all.extend(rel.map(Filter::Controller));
    Filter::AllOf(all)
}
