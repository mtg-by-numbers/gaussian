//! `gx-compile::mech::myriad`: myriad (CR 702.116a, 702.116b) as a triggered
//! ability row.
//!
//! Every instance is its own `On::Attacks` (`this::SOURCE`) row, so each
//! triggers separately (CR 702.116b). The routine reads the defending player
//! via `GET #DEFENDING` (CR 508.5, 508.7a), then:
//!
//! 1. For each opponent but that player, in turn order, `CHOOSE_MAY` by the
//!    controller; each accepted seat is pushed on a base-16 list in `r1`
//!    (digit `seat + 1`), so every choice is made before anything is created.
//! 2. One `BATCH_OPEN` makes the token copies tapped
//!    (`CREATE_TOKEN_COPY_TAPPED` of the source, its last known values when it
//!    left, CR 608.2h) so they enter together, collected into `s0`; the tokens
//!    a replacement adds to them (CR 614.1a, 614.6) into `s1` (`COLLECT_NEXT`).
//! 3. Each token, in creation order, `ENTER_ATTACKING` its seat (never
//!    declared, so no attack trigger, CR 508.4) and `RESELECT`s among that
//!    player and their planeswalkers (one defender: no question, CR 101.3).
//!    An added token is made by the same effect: a creature among them attacks
//!    an opponent a token was made for, its controller's choice when there is
//!    more than one (`CHOOSE_SEAT`, CR 508.4), and each joins `s0`.
//!    Then, when any token was made,
//!    one `DELAY` of `MYRIAD_EXILE` at the next end of combat step, once, holds
//!    all of them (`s0`): one delayed triggered ability exiles the tokens
//!    together (CR 702.116a, 603.7a).
//!
//! Design: [10 combat](../../../../docs/hld/10-combat.md).

use crate::filter::{Refusal, Site, Subtypes, compile_x};
use crate::layout::{Row, TriggerRow};
use crate::routine::{self, NEXT_ATTACK_OFF, next_attack};
use gx_ir::filter::{CardType, Filter};
use gx_prog::filter::{prop, seats};
use gx_prog::spell::{MAX_TRIGGERS, On, seat, this};

/// The engine's end-of-combat exile routine (`gx-core::marks::routine::MYRIAD_EXILE`).
pub const ROUTINE: u16 = 0x7F44;
/// `gx-state::event::EventKind::StepBegin`.
const STEP_BEGIN: u16 = 39;
/// `gx-core::control::step::id::END_COMBAT`, plus one (the key's qualifier).
const END_COMBAT: u16 = 8 + 1;
/// The key bit that makes the delayed record hold the objects of set register
/// `s0` (bits 12 to 14 name the register; `gx-core::exec::delay::HELD_ENGINE`).
pub const HELD: u16 = 1 << 15;
/// The key bits that name set register `s1` (bits 12 to 14).
pub const S1: u16 = 1 << 12;
/// `COLLECT_NEXT` operand bit 7 (`gx_state::event::emit::COLLECT_NO_EXTRA`):
/// skip replacement-added extra tokens (`CREATE_EXTRA`, CR 614.1a) when
/// collecting the creation batch into `s0`.
pub(crate) const COLLECT_NO_EXTRA: u16 = 0x80;
/// `COLLECT_NEXT` operand bit 6 (`gx_state::event::emit::COLLECT_SPLIT_EXTRA`):
/// the copies into `s0`, the extra tokens into `s1`.
const COLLECT_SPLIT_EXTRA: u16 = 0x40;
/// The delayed record's key: a `StepBegin` of the end of combat step, once
/// (bit 7, CR 603.7b).
pub const KEY: u16 = STEP_BEGIN | 1 << 7 | END_COMBAT << 8;

/// `r7` = the low base-16 digit of `r6`, `r6` = the rest (`r2` is scratch).
fn pop(l: &mut Vec<String>) {
    l.push("DIV r2, r6, #16".into());
    l.push("MUL r7, r2, #16".into());
    l.push("SUB r7, r6, r7".into());
    l.push("LOAD r6, r2".into());
}

/// The token in `r5` attacks the player in register `seat`, or a planeswalker
/// they control (CR 702.116a, 508.4): `RESELECT` offers those, and asks nothing
/// when the player has none.
fn attack(l: &mut Vec<String>, seat: &str) {
    l.push(format!("ENTER_ATTACKING r5, {seat}"));
    // Scoped wrong compile (CR 702.116a): the planeswalkers are not offered.
    if crate::toggle::on("myriad-walker-not-offered") {
        return;
    }
    l.push(format!("ADD r2, {seat}, #1"));
    l.push("RESELECT r5, r2".into());
}

/// The added tokens in `s1` (CR 614.1a, 614.6, 702.116a, 702.141a): each gets
/// the ops `every` pushes; for each creature one of the seats listed in `r1`,
/// chosen by the controller when there are several, goes in `r7` for the ops
/// `of_seat` pushes; every token joins `s0`, to leave with the copies.
/// `creature` is the offset of the creature filter in the row's words. `r3` is
/// the seat mask and `r0` how many seats it holds.
pub(crate) fn added(
    l: &mut Vec<String>,
    creature: usize,
    every: impl Fn(&mut Vec<String>),
    of_seat: impl Fn(&mut Vec<String>),
) {
    let done = l.len();
    l.push(String::new());
    l.push("LOAD r3, #0".into());
    l.push("LOAD r0, #0".into());
    l.push("LOAD r6, r1".into());
    let seats = l.len();
    l.push(String::new());
    pop(l);
    l.push("LOAD r4, #1".into());
    let power = l.len();
    l.push("SUB r7, r7, #1".into());
    l.push(format!("JUMP_IF_NOT r7, #{}", power + 4));
    l.push("ADD r4, r4, r4".into());
    l.push(format!("JUMP #{power}"));
    l.push("ADD r3, r3, r4".into());
    l.push("ADD r0, r0, #1".into());
    l.push(format!("JUMP #{seats}"));
    l[seats] = format!("JUMP_IF_NOT r6, #{}", l.len());
    let head = l.len();
    l.push(String::new());
    every(l);
    l.push(format!("TEST r2, #{creature}, r5"));
    let skip = l.len();
    l.push(String::new());
    l.push("EQ r2, r0, #1".into());
    let several = l.len();
    l.push(String::new());
    l.push("LOAD r6, r1".into());
    pop(l);
    l.push("SUB r7, r7, #1".into());
    let one = l.len();
    l.push(String::new());
    l[several] = format!("JUMP_IF_NOT r2, #{}", l.len());
    // `who` packs the chooser, at least one and at most one.
    l.push("LOAD r2, #256".into());
    l.push("MUL r2, r2, #257".into());
    l.push("ADD r2, r2, ctx.controller".into());
    l.push("CHOOSE_SEAT r4, r3, r2".into());
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    l.push("LOAD r7, #7".into());
    for k in 1..8 {
        l.push(format!("LT r2, r4, #{}", 1u32 << k));
        l.push("SUB r7, r7, r2".into());
    }
    l[one] = format!("JUMP #{}", l.len());
    of_seat(l);
    l[skip] = format!("JUMP_IF_NOT r2, #{}", l.len());
    l.push("SET_ADD s0, r5, #0".into());
    l.push(format!("NEXT #{head}"));
    l[head] = format!("FOR_EACH_IN r5, s1, #{}", l.len());
    l[done] = format!("JUMP_IF_NOT r1, #{}", l.len());
}

/// Scoped wrong-compile helper (CR 702.116a, 702.141a, 111.4): notes the first
/// copy made when `by_name` restores the name-based filter (`first`, set while
/// `r4` is still 0 right after the create op).
pub(crate) fn first_copy(l: &mut Vec<String>, first: u8, by_name: bool) {
    if by_name {
        l.push(format!("JUMP_IF r4, #{}", l.len() + 2));
        l.push(format!("LOAD r{first}, r5"));
    }
}

/// Scoped wrong-compile helper (CR 702.116a, 702.141a, 111.4): filters `s0`
/// into `s1` by `NAME_SHARES` with the first copy when `by_name` is on, which
/// misreads a non-copy extra token sharing that name as a copy.
pub(crate) fn only_copies(l: &mut Vec<String>, first: u8, by_name: bool) {
    if !by_name {
        return;
    }
    let head = l.len();
    l.push(String::new());
    l.push(format!("NAME_SHARES r2, r5, r{first}"));
    l.push(format!("JUMP_IF_NOT r2, #{}", l.len() + 2));
    l.push("SET_ADD s1, r5, #0".into());
    l.push(format!("NEXT #{head}"));
    l[head] = format!("FOR_EACH_IN r5, s0, #{}", l.len());
}

/// The `COLLECT_NEXT` line for a copy-only batch: skips `CREATE_EXTRA` unless
/// either `extras` (extras kept as copies) or `by_name` (filtered by name into
/// `s1`) is turned on.
pub(crate) fn collect_copies(extras: bool, by_name: bool) -> String {
    if extras || by_name {
        "COLLECT_NEXT s0".into()
    } else {
        format!("COLLECT_NEXT #{COLLECT_NO_EXTRA}")
    }
}

/// Pushes the `COLLECT_NEXT` of the token batch; `true` when the copies and
/// the added tokens go into registers of their own.
pub(crate) fn collect(l: &mut Vec<String>, extras: bool, by_name: bool, left_out: bool) -> bool {
    // `left_out` is a scoped wrong compile (CR 614.6): the added token gets
    // nothing the effect says of its tokens.
    let split = !extras && !by_name && !left_out;
    l.push(if split {
        format!("COLLECT_NEXT #{COLLECT_SPLIT_EXTRA}")
    } else {
        collect_copies(extras, by_name)
    });
    split
}

/// The copy made next attacks the player in `r7`, less one, as it enters (CR 508.4, 611.3c), and so do the
/// tokens a replacement adds, until their player is chosen. `on` false ends it. Not under the scoped wrong compiles that
/// say after the creation whom the tokens attack.
fn settle(l: &mut Vec<String>, on: bool) {
    let after = ["myriad-tokens-attack-defender", "myriad-pairs-by-position"];
    if after.into_iter().any(crate::toggle::on) {
        return;
    }
    if on {
        l.push("SUB r7, r7, #1".into());
        l.push(next_attack("r7", 0));
    } else {
        l.push(NEXT_ATTACK_OFF.into());
    }
}

/// The ops of one instance.
fn text(creature: usize) -> String {
    let mut l: Vec<String> = vec![
        format!("GET r0, ctx.self, #{}", prop::DEFENDING),
        "LOAD r1, #0".into(),
    ];
    // 1: the choices, in turn order.
    let head = l.len();
    l.push(String::new());
    // Scoped wrong compile (CR 702.116a): the defending player is asked too.
    if crate::toggle::on("myriad-copies-defender") {
        l.push("EQ r2, r3, #99".into());
    } else {
        l.push("EQ r2, r3, r0".into());
    }
    let skip = l.len() + 6;
    l.push(format!("JUMP_IF r2, #{skip}"));
    l.push("CHOOSE_MAY r4, ctx.controller".into());
    l.push(format!("JUMP_IF_NOT r4, #{skip}"));
    l.push("MUL r1, r1, #16".into());
    l.push("ADD r2, r3, #1".into());
    l.push("ADD r1, r1, r2".into());
    l.push(format!("NEXT #{head}"));
    l[head] = format!("FOR_EACH_SEAT r3, #{}, #{}", seats::OPPONENTS, l.len());
    // 2: the tokens, together.
    let extras = crate::toggle::on("myriad-extras-are-copies");
    let by_name = !extras && crate::toggle::on("myriad-copies-by-name");
    let set = if by_name { "s1" } else { "s0" };
    let held_set = if by_name { S1 } else { 0 };
    let left_out = crate::toggle::on("myriad-added-token-left-out");
    let split = collect(&mut l, extras, by_name, left_out);
    l.push("BATCH_OPEN".into());
    l.push("LOAD r6, r1".into());
    l.push("LOAD r4, #0".into());
    let top = l.len();
    l.push(String::new());
    pop(&mut l);
    settle(&mut l, true);
    l.push("CREATE_TOKEN_COPY_TAPPED r5, ctx.self, ctx.controller".into());
    first_copy(&mut l, 3, by_name);
    l.push("ADD r4, r4, #1".into());
    l.push(format!("JUMP #{top}"));
    l[top] = format!("JUMP_IF_NOT r6, #{}", l.len());
    l.push("BATCH_CLOSE".into());
    settle(&mut l, false);
    only_copies(&mut l, 3, by_name);
    // 3: each copy attacks the seat its original was made for and is exiled
    // at end of combat. A replacement that makes more tokens (CR 614.1a) makes
    // the same number for every seat, the copies of one original following it,
    // so the seat changes after every `r3` tokens.
    l.push(format!("COUNT_SET r2, {set}, #0"));
    l.push("MAX r4, r4, #1".into());
    l.push("DIV r3, r2, r4".into());
    // Scoped wrong compile (CR 702.116a): one seat for each token, in order.
    if crate::toggle::on("myriad-pairs-by-position") {
        l.push("LOAD r3, #1".into());
    }
    l.push("LOAD r4, #0".into());
    l.push("LOAD r6, r1".into());
    let head = l.len();
    l.push(String::new());
    l.push(format!("JUMP_IF r4, #{}", l.len() + 7));
    pop(&mut l);
    l.push("SUB r7, r7, #1".into());
    l.push("LOAD r4, r3".into());
    l.push("SUB r4, r4, #1".into());
    // Scoped wrong compile (CR 702.116a): every token attacks the defending player.
    let seat = if crate::toggle::on("myriad-tokens-attack-defender") {
        "r0"
    } else {
        "r7"
    };
    attack(&mut l, seat);
    // Scoped wrong compile (CR 702.116a, 603.7a): a delayed exile per token.
    let each = crate::toggle::on("myriad-exile-per-token");
    // Scoped wrong compile (CR 702.116a): the tokens are never exiled.
    let stay = crate::toggle::on("myriad-tokens-stay");
    if each && !stay {
        l.push(format!("DELAY #{ROUTINE}, #0, #{}", KEY | HELD | held_set));
    }
    l.push(format!("NEXT #{head}"));
    l[head] = format!("FOR_EACH_IN r5, {set}, #{}", l.len());
    if split {
        added(&mut l, creature, |_| {}, |l| attack(l, "r7"));
    }
    if !each && !stay {
        // No token, no delayed trigger: `r1` lists the seats that got one.
        l.push(format!("JUMP_IF_NOT r1, #{}", l.len() + 2));
        l.push(format!("DELAY #{ROUTINE}, #0, #{}", KEY | HELD | held_set));
    }
    l.push("RET".into());
    l.join("\n")
}

/// Appends the creature filter to a row's constant words; its offset.
pub(crate) fn push_creature(words: &mut Vec<u32>) -> Result<usize, Refusal> {
    let f = compile_x(
        &Filter::Type(CardType::Creature),
        Site::Routine,
        &Subtypes::default(),
    )?;
    let at = words.len();
    words.resize(at + f.words(), 0);
    if let Some(w) = words.get_mut(at..) {
        f.encode(w);
    }
    Ok(at)
}

/// The trigger row of one myriad instance (CR 702.116a): printed on a card
/// ([`keyword`]) or granted to it (CR 113.10, `layout::granted`).
pub(crate) fn trigger_row() -> Result<TriggerRow, Refusal> {
    let pf = gx_prog::filter::Filter::ANY;
    let mut words = vec![0u32; pf.words()];
    pf.encode(&mut words);
    let creature = push_creature(&mut words)?;
    Ok(TriggerRow {
        on: On::Attacks,
        seat: seat::ANY,
        this: this::SOURCE,
        filter: gx_prog::filter::Filter::ANY,
        ops: routine::assemble_text(&text(creature))?,
        words,
        // 2 set registers (high nibble): `s0` the copies, `s1` the added
        // tokens; 8 scalar registers.
        regs: 2 << 4 | 8,
        ..TriggerRow::default()
    })
}

/// Pushes one myriad trigger onto `row` (CR 702.116a, 702.116b).
pub(crate) fn keyword(row: &mut Row) -> Result<(), Refusal> {
    if row.triggers.len() == usize::from(MAX_TRIGGERS) {
        return Err("engine:triggers per face".into());
    }
    row.triggers.push(trigger_row()?);
    Ok(())
}
