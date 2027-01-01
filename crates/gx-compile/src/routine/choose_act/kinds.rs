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
//! nothing past the seats in the game). The rest is `rest::finish`. `You` acts on
//! the picks themselves ([`picks_of_yours`]). Refusals:
//! `engine:choose kinds in a mana ability`, `... in a batch` (a suspension
//! would split it, D4), `engine:choose kinds set` and `engine:choose kinds
//! beside a set register`.

use super as choose_act;
use super::super::{
    Compiled, Text, emit_choose_hand_word, emit_choose_objs_word, filter_ref, mill_this_way,
    player, sacrifice,
};
use super::rest;
use crate::filter::Refusal;
use gx_ir::effect::{ChooseKinds, KindsChooser};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Relation, Zone};
use gx_prog::filter::seats;
use gx_prog::op::{choose_hand, choose_objs};

/// Most seats a game has (`gx-encode::view::MAX_SEATS`): the offsets a
/// controller's pick list per player is unrolled over.
const SEATS: u8 = 8;

/// Compiles `Effect::ChooseKinds(x)` into `t`.
pub(super) fn line(x: &ChooseKinds, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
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
    if x.chooser == KindsChooser::You {
        return picks_of_yours(x, pick, moved, c, t);
    }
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
            KindsChooser::You => {}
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
    let f = filter_ref(c, f, t)?;
    let k = t.reg()?;
    match l.seat {
        Some(s) => sacrifice::after_word(k, (&format!("r{s}"), bits), l.picks, c, t),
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
    let min = u8::from(!l.up_to);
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
        let f = filter_ref(c, &of_kind(pick, kind, Some(rel)), t)?;
        let seat = player(&PlayerRef::You, t)?;
        let (k, mask) = (t.reg()?, t.reg()?);
        emit_choose_objs_word(k, &seat, min, 1, choose_objs::PLAIN, c, t);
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

/// "Sacrifice a creature, an artifact, and a land": one pick for each kind among the
/// controller's own, each a different permanent, then one move of all the picks.
///
/// As much as possible is done (CR 609.3), so a pick may not use up what a later kind
/// needs. Each kind's candidates are a set. Before a pick the sets of the later kinds are
/// read: where the kinds of a group have, together, just as many candidates as they are,
/// those are kept for them, unless this kind has no other candidate.
fn picks_of_yours(
    x: &ChooseKinds,
    pick: &Filter,
    moved: Option<(u16, u8)>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // A group of three later kinds would need its own groups tested too.
    let (Some((zone, cause)), 1..=3, false) = (moved, x.kinds.len(), x.up_to) else {
        return Err("engine:choose kinds set".into());
    };
    let mark = t.next;
    let mut sets = Vec::new();
    for kind in &x.kinds {
        let s = sacrifice::free_set(t, "choose kinds")?;
        t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
        let yours = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: of_kind(pick, kind, Some(Relation::You)),
        };
        mill_this_way::collect_into(&yours, s, c, t)?;
        c.regs = c.regs.max(t.next);
        t.next = mark;
        sets.push(s);
    }
    let kept = sacrifice::free_set(t, "choose kinds")?;
    t.lines.push(format!("SET_OP s{kept}, s{kept}, #0"));
    let some = sacrifice::free_set(t, "choose kinds")?;
    let n = t.reg()?;
    for (i, &own) in sets.iter().enumerate() {
        let later = &sets[i + 1..];
        t.lines.push(format!("SET_OP s{kept}, s{kept}, #0"));
        for group in 1..1usize << later.len() {
            let of = |j: &usize| group >> j & 1 == 1;
            let group: Vec<u8> = (0..later.len()).filter(of).map(|j| later[j]).collect();
            keep_for(&group, kept, some, n, t);
        }
        t.lines.push(format!("SET_OP s{some}, s{own}, #1"));
        t.lines.push(format!("SET_OP s{some}, s{kept}, #3"));
        t.lines.push(format!("COUNT_SET r{n}, s{some}, #0"));
        let past = t.pc() + 2;
        t.lines.push(format!("JUMP_IF_NOT r{n}, #{past}"));
        t.lines.push(format!("SET_OP s{own}, s{some}, #1"));
        emit_choose_hand_word(n, "ctx.controller", 1, 1, choose_hand::AMONG, c, t);
        t.lines.push(format!("CHOOSE_HAND r{own}, #0, r{n}"));
        for s in later {
            t.lines.push(format!("SET_OP s{s}, s{own}, #3"));
        }
    }
    for s in &sets[1..] {
        t.lines.push(format!("SET_OP s{}, s{s}, #2", sets[0]));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    t.lines
        .push(format!("MOVE_SET s{}, #{zone}, #{cause}", sets[0]));
    crate::routine::linked::moved(sets[0], zone, t)
}

/// Adds the candidates of the kinds of `group` (their set registers) to `kept` when they
/// are as many as the kinds and each kind has one. `some` and `n` are scratch.
fn keep_for(group: &[u8], kept: u8, some: u8, n: u8, t: &mut Text<'_>) {
    let tests = if group.len() > 1 { 2 * group.len() } else { 0 };
    let end = t.pc() + tests + group.len() + 4;
    if group.len() > 1 {
        for s in group {
            t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
            t.lines.push(format!("JUMP_IF_NOT r{n}, #{end}"));
        }
    }
    for (i, s) in group.iter().enumerate() {
        let code = if i == 0 { 1 } else { 2 };
        t.lines.push(format!("SET_OP s{some}, s{s}, #{code}"));
    }
    t.lines.push(format!("COUNT_SET r{n}, s{some}, #0"));
    t.lines.push(format!("EQ r{n}, r{n}, #{}", group.len()));
    t.lines.push(format!("JUMP_IF_NOT r{n}, #{end}"));
    t.lines.push(format!("SET_OP s{kept}, s{some}, #2"));
}
