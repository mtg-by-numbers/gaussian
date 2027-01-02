//! `gx-compile::routine::m1p_combat`: the M1P-10 lane's compile path.
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Effect::AddCombat { then_main }` | `ADD_COMBAT #130, ctx.active`; `#130 + 131 << 8` with a main phase after it | 500.8, 500.10a, 506.1 |
//! | `Effect::AddPart { what, after_step, whose }` | the same op with `#128` (a beginning phase), `#1` (an upkeep) or `#130`; `+ 64` after the step the turn is in | 500.8 to 500.10a |
//! | `Effect::PutAttacking { from }` | `CHOOSE_HAND r0, #f, ctx.controller`; `FOR_EACH_IN r0, s0, #end`; `PUT_ONTO_BATTLEFIELD r0, ctx.controller, #1`; `GET r1, ctx.self, #ATTACKED`; `ENTER_ATTACKING r0, r1`; `RESELECT r0`; `NEXT` | 508.4, 506.3, 508.7 |
//!
//! | `Effect::BecomeBlocked(o)` | `BECOME_BLOCKED o` | 509.1h, 509.3c |
//! | `Effect::RemoveFromCombat(o)` | `REMOVE_FROM_COMBAT o`; the event's object inside `FOR_EACH_OBJ` over the event group | 506.4, 603.2 |
//!
//! `#130` is the combat phase (`PHASE | 2`); the op adds it right after the
//! phase the turn is in when it runs (`gx-core::exec::m1p_combat`). Every
//! other IR shape of the lane refuses `engine:m1p combat not built`.

use crate::filter::Refusal;
use crate::routine::next_attack;
use crate::routine::sacrifice::free_set;
use crate::routine::{
    Compiled, Text, emit_choose_hand_word, event_group_filter_ref, filter_ref, player,
};
use gx_ir::effect::{AddedPart, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef};
use gx_prog::filter::prop;
use gx_prog::op::choose_hand;

/// The combat phase as a turn-plan entry id (`PHASE | phase::COMBAT`).
pub(crate) const COMBAT_PHASE: u16 = 0x80 | 2;

/// The postcombat main phase as the second entry of the pair (`(PHASE | phase::MAIN2) << 8`, CR 505.1a).
const THEN_MAIN: u16 = (0x80 | 3) << 8;

/// `ADD_COMBAT`'s operand bit for "after this step" (`gx-core::exec::m1p_combat`).
const AFTER_STEP: u16 = 0x40;

/// The turn-plan id of an added part (CR 500.1, 501.1, 503.1).
fn part_id(what: AddedPart) -> u16 {
    match what {
        // Scoped wrong compile (CR 501.1): the added beginning phase is its upkeep alone.
        AddedPart::Beginning if crate::toggle::on("added-beginning-is-an-upkeep") => 1,
        AddedPart::Beginning => 0x80,
        // Scoped wrong compile (CR 500.10): the added upkeep brings its untap and draw steps.
        AddedPart::Upkeep if crate::toggle::on("added-upkeep-is-a-beginning-phase") => 0x80,
        AddedPart::Upkeep => 1,
        AddedPart::Combat => COMBAT_PHASE,
        AddedPart::End => 10,
    }
}

/// The M1P-10 lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p combat not built".into())
}

/// Compiles one of the lane's effects: "after this phase, there is an
/// additional combat phase" (CR 500.8), added to the turn it resolves in,
/// whoever's that is (only a phase "you get" is for the controller's own turn,
/// CR 500.10a), or a
/// card put from the controller's hand onto the battlefield tapped and
/// attacking (CR 508.4).
pub(crate) fn line(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if let Effect::BecomeBlocked(o) = e {
        let creature = crate::routine::guards::resolve_obj(*o, t)?;
        t.lines.push(format!("BECOME_BLOCKED {creature}"));
        return Ok(());
    }
    if let Effect::RemoveFromCombat(o) = e {
        return remove_from_combat(*o, c, t);
    }
    if let Effect::PutAttacking { from } = e {
        return put_attacking(from, c, t);
    }
    if let Effect::PutSelfAttacking { .. } = e {
        return put_self_attacking(c, t);
    }
    if let Effect::AddPart {
        what,
        after_step,
        whose,
    } = e
    {
        // Scoped wrong compile (CR 500.10a): added to whoever's turn it is.
        let any = crate::toggle::on("added-part-in-any-turn");
        let seat = player(if any { &PlayerRef::ActivePlayer } else { whose }, t)?;
        let after = if *after_step { AFTER_STEP } else { 0 };
        t.lines
            .push(format!("ADD_COMBAT #{}, {seat}", part_id(*what) | after));
        return Ok(());
    }
    let &Effect::AddCombat { then_main } = e else {
        return not_built();
    };
    // Scoped wrong compile (CR 500.8): the added phase is dropped.
    if crate::toggle::on("additional-combat-dropped") {
        return Ok(());
    }
    // Scoped wrong compile (CR 500.8, 500.10a): read as "you get" the phase.
    let whose = if crate::toggle::on("additional-combat-on-your-turn-only") {
        PlayerRef::You
    } else {
        PlayerRef::ActivePlayer
    };
    let seat = player(&whose, t)?;
    let phases = COMBAT_PHASE | if then_main { THEN_MAIN } else { 0 };
    t.lines.push(format!("ADD_COMBAT #{phases}, {seat}"));
    Ok(())
}

/// "Put a card from your hand onto the battlefield tapped and attacking"
/// (CR 508.4): the choice of `PutFromHand`, then per card `next_attack` (it attacks as it enters,
/// 611.3c), the put (tapped, not batched: the register then names the new object, CR 400.7),
/// `ENTER_ATTACKING` against what the source attacks and `RESELECT`, which
/// lets the controller choose the player or planeswalker it attacks. The
/// creature is never declared, so no attack trigger fires.
///
/// Run outside a combat the source attacks nothing: `GET` leaves the target
/// register dead, `ENTER_ATTACKING` skips it, and the card only enters.
fn put_attacking(from: &Filter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:put attacking in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put attacking in a batch".into());
    }
    let set_reg = free_set(t, "put attacking")?;
    let f = filter_ref(c, from, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let mark = t.next;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, 0, 1, choose_hand::HAND | choose_hand::ENTER, c, t);
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, r{k}"));
    t.next = mark;
    put_attacking_loop(set_reg, &seat, t)
}

/// Like [`put_attacking`], keeping `s0` free for `COLLECT_NEXT s0` and arming
/// it only inside the taken branch after a card is picked from hand
/// (CR 508.4, 608.2c, 608.2d). Returns `(chosen_reg, skip_hole)`.
pub(in crate::routine) fn put_attacking_collected(
    from: &Filter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(u8, usize), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:put attacking in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put attacking in a batch".into());
    }
    let pick = (1..crate::routine::sacrifice::MAX_SET)
        .find(|&i| !crate::routine::sacrifice::names_set(t, i))
        .ok_or_else(|| "engine:put attacking beside a set register".to_string())?;
    let f = filter_ref(c, from, t)?;
    let seat = player(&PlayerRef::You, t)?;
    let mark = t.next;
    let k = t.reg()?;
    emit_choose_hand_word(k, &seat, 0, 1, choose_hand::HAND | choose_hand::ENTER, c, t);
    t.lines.push(format!("CHOOSE_HAND r{pick}, {f}, r{k}"));
    t.next = mark;
    let chosen = t.reg()?;
    t.lines.push(format!("COUNT_SET r{chosen}, s{pick}, #0"));
    let skip = crate::routine::flow::hole(t);
    t.next = mark;
    t.lines.push("COLLECT_NEXT s0".into());
    put_attacking_loop(pick, &seat, t)?;
    Ok((chosen, skip))
}

fn put_attacking_loop(set_reg: u8, seat: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    let head = t.pc();
    t.lines.push(String::new());
    let (r, d) = (t.reg()?, t.reg()?);
    // Scoped wrong compile (CR 508.4): the card enters and never attacks.
    let attacks = !crate::toggle::on("put-attacking-not-attacking");
    if attacks {
        t.lines
            .push(format!("GET r{d}, ctx.self, #{}", prop::ATTACKED));
        // CR 508.4: no player is named, so one who has left is not the only one to attack.
        // Scoped wrong compile: it attacks only what the source did.
        let any = !crate::toggle::on("put-attacking-only-what-the-source-attacked");
        let how = u16::from(any) * gx_prog::op::next_attack::ANY;
        t.lines.push(next_attack(&format!("r{d}"), how));
    }
    t.lines
        .push(format!("PUT_ONTO_BATTLEFIELD r{r}, {seat}, #1"));
    if attacks {
        t.lines.push(format!("ENTER_ATTACKING r{r}, r{d}"));
        t.lines.push(format!("RESELECT r{r}, #0"));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set_reg}, #{end}");
    }
    Ok(())
}

/// "Put this card onto the battlefield from your hand tapped and attacking"
/// the defender bound from the cost's returned attacker (`ctx.event_a`, CR
/// 702.49a, 702.49c, 508.4): if the card left its zone before resolution, both
/// ops skip (CR 400.7); the creature is never declared, so no attack trigger
/// fires.
fn put_self_attacking(c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:put attacking in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put attacking in a batch".into());
    }
    let r = t.reg()?;
    let seat = player(&PlayerRef::You, t)?;
    let flags = if crate::toggle::on("ninjutsu-enters-untapped") {
        0
    } else {
        1
    };
    t.lines.push(format!("LOAD r{r}, ctx.self"));
    let attacks = !crate::toggle::on("ninjutsu-not-attacking");
    if attacks {
        t.lines.push(next_attack("ctx.event_a", 0));
    }
    t.lines
        .push(format!("PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{flags}"));
    if attacks {
        t.lines.push(format!("ENTER_ATTACKING r{r}, ctx.event_a"));
    }
    Ok(())
}

/// "Remove it from combat" (CR 506.4). The event's object is the one member of the trigger's
/// event group, so it is read by the loop over that group (CR 603.2).
fn remove_from_combat(o: ObjRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 506.4): the creature stays in combat.
    if crate::toggle::on("remove-from-combat-dropped") {
        return Ok(());
    }
    if o != ObjRef::EventSubject {
        let creature = crate::routine::guards::resolve_obj(o, t)?;
        t.lines.push(format!("REMOVE_FROM_COMBAT {creature}"));
        return Ok(());
    }
    if !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    c.reads_group = true;
    t.reads_event_subject = true;
    let group = event_group_filter_ref(c);
    let mark = t.next;
    let r = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("REMOVE_FROM_COMBAT r{r}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{r}, {group}, #{end}");
    }
    t.next = mark;
    Ok(())
}
