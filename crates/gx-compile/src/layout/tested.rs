//! `gx-compile::layout::tested`: the general intervening "if" of a trigger row (CR 603.4):
//! a condition no other row kind asks is run by the row itself, through the ops its routine
//! starts with ([`cond::TESTED`], `gx-core::trigger::cond::tested`). No list of conditions:
//! what decides is each op ([`tested::runs`]), and one the row cannot run as the event
//! occurs is refused by the op's name.
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::TriggerEvent;
use gx_prog::filter::{Filter, needs};
use gx_prog::op::{Arg, Ctx, Instr, Opcode, REGS};
use gx_prog::spell::{Cond, On, cond, tested};

use crate::filter::Refusal;
use crate::routine::Compiled;

/// The row of the condition routine `c` starts with, on a trigger of event `on`; `why`, the
/// refusal of the row's own reader, when the routine asks none as it resolves.
pub(super) fn row(
    (on, ev): (On, &TriggerEvent),
    c: &Compiled,
    why: Refusal,
) -> Result<Cond, Refusal> {
    let Some((start, end)) = c.asks else {
        return Err(why);
    };
    // CR 603.2, 508.3a: the player a step or an attack on a player names; a damage event's, or
    // that of "a creature attacks", is not read here.
    let player =
        matches!(on, On::Step(_) | On::Draw | On::GainLife | On::LoseLife) || ev.names_attacked();
    // CR 603.10a: a trigger that looks back is matched before its event is written.
    if on.looks_back() {
        return Err(why);
    }
    let ops = c
        .ops
        .get(usize::from(start)..usize::from(end))
        .ok_or("compile:intervening if ops")?;
    let mut written = 0u16;
    // The op after the loop over objects the ops are in.
    let mut past = 0u16;
    for (pc, op) in (start..).zip(ops) {
        let i = Instr::decode(*op).map_err(|e| format!("compile:intervening if op {e:?}"))?;
        known((player, on == On::Cast), &i, &mut written, c)?;
        // The row remembers the objects of one loop at a time.
        if let (Opcode::ForEachObj, [.., Arg::Imm(end)]) = (i.op, i.args) {
            if pc < past {
                return Err("engine:intervening if of a loop in a loop".into());
            }
            past = end;
        }
    }
    let value = tested::span(start, end).ok_or("engine:intervening if of too many ops")?;
    Ok(Cond {
        kind: cond::TESTED,
        value,
        ..Cond::NONE
    })
}

/// Whether the ops of the condition `c` starts with read the event's player.
pub(super) fn reads_player(c: &Compiled) -> bool {
    let (start, end) = c.asks.unwrap_or_default();
    (c.ops
        .get(usize::from(start)..usize::from(end))
        .unwrap_or(&[])
        .iter())
    .filter_map(|op| Instr::decode(*op).ok())
    .any(|i| i.args.contains(&Arg::Ctx(Ctx::EventA)))
}

/// Refuses op `i` unless the row can run it when its event occurs, which names a `player` it
/// reads, or is the `cast` of a spell it reads (CR 601.2i); `written` holds the registers the ops
/// before it wrote.
fn known(
    (player, cast): (bool, bool),
    i: &Instr,
    written: &mut u16,
    c: &Compiled,
) -> Result<(), Refusal> {
    if !tested::runs(i) {
        return Err(format!("engine:intervening if reads {:?}", i.op));
    }
    let [dst, ..] = i.args;
    let writes = !matches!(i.op, Opcode::JumpIf | Opcode::JumpIfNot);
    let read = &i.args[usize::from(writes)..];
    if read
        .iter()
        .any(|a| matches!(a, Arg::Reg(r) if *written & 1 << r == 0))
    {
        return Err("engine:intervening if reads an earlier value".into());
    }
    if !player && read.contains(&Arg::Ctx(Ctx::EventA)) {
        return Err("engine:intervening if of that player".into());
    }
    if let (Opcode::Count | Opcode::ForEachObj | Opcode::Test, [_, Arg::Imm(k), _]) = (i.op, i.args)
    {
        filter(k, cast && i.op == Opcode::ForEachObj, c)?;
    }
    if let (true, Arg::Reg(r)) = (writes, dst) {
        debug_assert!(u16::from(r) < REGS);
        *written |= 1 << r;
    }
    Ok(())
}

/// Refuses the filter at constant `k` unless the row fills all it reads: what the source chose,
/// the attackers, subtypes and commanders. A loop over the event's `group`, of which nothing more is
/// asked, reads the spell that was cast.
fn filter(k: u16, group: bool, c: &Compiled) -> Result<(), Refusal> {
    let filled = needs::SUBTYPES | needs::COMMANDER | needs::DEFENDER | needs::CHOSEN;
    let at = usize::from(k).checked_sub(c.adds.len());
    let f = at
        .and_then(|k| c.words.get(k..))
        .and_then(Filter::decode)
        .ok_or("compile:intervening if filter")?;
    if group && f.is_event_group() && f.n == 0 && f.atoms_n == 1 {
        return Ok(());
    }
    if f.needs & !filled != 0 || f.ops_n != 0 || f.is_event_group() {
        return Err("engine:intervening if filter".into());
    }
    Ok(())
}
