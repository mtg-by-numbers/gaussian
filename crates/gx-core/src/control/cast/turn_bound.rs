//! The cast restrictions "not during the caster's own turns before their
//! `n`-th" (CR 601.3, 117.1a, 109.5), "only if" a condition holds (CR 601.3) and "only during the declare attackers step and only if you've been
//! attacked this step" (CR 601.3, 508.1), as a face's casting records name
//! them, read by `castable_card` in the parent module.

use gx_prog::casting::combat_window;
use gx_prog::side;
use gx_state::event::emit::{combat_at, combat_header_flag};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::chars;

use super::super::{Ctx, GameStore, StepError};
use super::Listing;
use crate::control::step::{self, id};

/// The first of the caster's own turns this face may be cast in (the largest turn bound among its
/// casting records, 0 for none), whether one holds the cast to the step in
/// which the caster was attacked, and any combat timing window code (CR 506.8).
/// Cold: only a program with a casting record reaches it.
#[cold]
#[inline(never)]
fn bounds(prog: &dyn gx_view::derive::Program, card: u16, face: u8) -> (u8, bool, u8) {
    chars::casting_active(prog, card, face).fold((0, false, 0), |(n, at, w), c| {
        (
            n.max(c.after_turn()),
            at || c.when_attacked(),
            if w != 0 { w } else { c.combat_window() },
        )
    })
}

/// Whether `seat` is inside combat timing window `code` (CR 506.8, 506.8a-e, 506.8g).
#[cold]
#[inline(never)]
pub(crate) fn combat_window_ok<G: gx_state::event::emit::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    code: u8,
) -> bool {
    let r = g.regions();
    let (cur, px) = (
        r.turn_plan.cursor,
        r.combat.get(combat_at::PHASE_IX).copied().unwrap_or(0),
    );
    let fl = r.combat.get(combat_at::FLAGS).copied().unwrap_or(0);
    let skipped_end = cur == id::END_COMBAT
        && fl & combat_header_flag::ATTACKERS == 0
        && gx_state::mutant::on("before-skipped-allows-end-combat");
    let before_first = |step: u8| {
        (px == 0 && (cur < id::MAIN2 || gx_state::mutant::on("before-skipped-combat-allows-main2")))
            || ((px == 1 || gx_state::mutant::on("first-combat-allows-later-combat")) && cur < step)
    };
    if !turn_named(step::active(g) == seat, code) {
        return false;
    }
    match code & !(combat_window::YOURS | combat_window::OPPONENTS) {
        combat_window::DURING_COMBAT => (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cur),
        combat_window::DURING_COMBAT_BEFORE_BLOCKERS => {
            if px > 1 && gx_state::mutant::on("during-combat-first-phase-only") {
                return false;
            }
            (id::BEGIN_COMBAT..=id::ATTACKERS).contains(&cur)
                || (cur == id::MAIN1 && gx_state::mutant::on("combat-window-opens-in-main1"))
                || skipped_end
                || (cur == id::BLOCKERS
                    && fl & combat_header_flag::BLOCKERS == 0
                    && gx_state::mutant::on("before-blockers-allows-zero-declared"))
        }
        combat_window::YOUR_TURN_BEFORE_ATTACKERS => {
            step::active(g) == seat
                && (before_first(id::ATTACKERS)
                    || (cur == id::ATTACKERS
                        && gx_state::mutant::on("act-before-attackers-open-in-declare-step"))
                    || (cur == id::ATTACKERS
                        && fl & combat_header_flag::ATTACKERS == 0
                        && gx_state::mutant::on("before-attackers-allows-zero-declared")))
        }
        // CR 506.8f: a combat phase with no declare blockers step never opens it
        // (no attacker was declared, CR 508.8).
        combat_window::DURING_COMBAT_AFTER_BLOCKERS => {
            (id::BLOCKERS..=id::END_COMBAT).contains(&cur)
                && (fl & combat_header_flag::ATTACKERS != 0
                    || gx_state::mutant::on("after-blockers-opens-when-skipped"))
        }
        combat_window::BEFORE_COMBAT_DAMAGE => before_first(id::DAMAGE) || skipped_end,
        combat_window::BEFORE_BLOCKERS => before_first(id::BLOCKERS) || skipped_end,
        combat_window::BEFORE_END_COMBAT => before_first(id::END_COMBAT),
        combat_window::BEFORE_ATTACKERS => before_first(id::ATTACKERS),
        c => part_of_turn(g, (cur, px, skipped_end), c),
    }
}

/// Whether it is a turn `code` names (CR 102.1): `mine`, the asking seat's own.
fn turn_named(mine: bool, code: u8) -> bool {
    gx_state::mutant::on("window-any-players-turn")
        || (code & combat_window::YOURS == 0 || mine)
            && (code & combat_window::OPPONENTS == 0 || !mine)
}

/// Whether the step `cur`, with `px` combat phases begun this turn, is in the
/// part of a turn `code` names (CR 500.1, 500.7, 505.1, 506.1, 513.1); another code bounds nothing.
fn part_of_turn<G: gx_state::event::emit::EmitStore + ?Sized>(
    g: &mut G,
    (cur, px, skipped_end): (u8, u8, bool),
    code: u8,
) -> bool {
    match code {
        combat_window::BEFORE_COMBAT => px == 0 && cur < id::BEGIN_COMBAT,
        combat_window::AFTER_COMBAT => (px == 1 && cur > id::END_COMBAT) || px >= 2,
        combat_window::BEFORE_COMBAT_OR_BEFORE_BLOCKERS => {
            (px == 0 && cur < id::BEGIN_COMBAT)
                || (id::BEGIN_COMBAT..=id::ATTACKERS).contains(&cur)
                || skipped_end
        }
        combat_window::NOT_COMBAT => !(id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cur),
        combat_window::AFTER_UPKEEP => cur > id::UPKEEP,
        combat_window::BEFORE_END_STEP => cur < id::END,
        combat_window::MAIN => cur == id::MAIN1 || cur == id::MAIN2,
        // CR 500.8: a combat phase an effect added is a later one.
        combat_window::FIRST_COMBAT => {
            (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&cur)
                && (px == 1 || gx_state::mutant::on("first-combat-phase-is-any"))
        }
        combat_window::FIRST_END_STEP => {
            crate::control::turn::is_first_end_step(g)
                || (cur == id::END && gx_state::mutant::on("first-end-step-allows-second"))
        }
        combat_window::EXTRA_TURN => {
            crate::control::turn::is_extra(g) && !gx_state::mutant::on("extra-turn-window-ignored")
        }
        c if c & combat_window::STEP != 0 => {
            cur == c & !combat_window::STEP || gx_state::mutant::on("step-window-any-step")
        }
        _ => true,
    }
}

/// Whether a creature was declared as an attacker against `seat` in the
/// declare attackers step that runs now (CR 508.1, 508.6): read from the
/// declaration's memory ([`crate::marks::link::ATTACKED_SEATS`]), which does
/// not ask the attacker, so one that left the battlefield or the combat still
/// counts (CR 400.7, 506.4); one put onto the battlefield attacking (CR 508.4)
/// and an attack on a planeswalker or a battle write none.
#[cold]
#[inline(never)]
fn attacked_now<G: GameStore>(g: &mut G, seat: u8) -> bool {
    let r = g.regions();
    let any_step = unrestricted();
    if r.turn_plan.cursor != id::ATTACKERS && !any_step {
        return false;
    }
    if gx_state::mutant::on("cast-when-attacked-any-seat") {
        return true;
    }
    // Wrong on purpose under a mutant: only the attackers still on the
    // battlefield are asked.
    if gx_state::mutant::on("cast-when-attacked-permanents-only") {
        // On the stack the field means another thing: an ability's defending player.
        let stack = gx_state::zone::stack(r.n);
        return r.facts.iter().zip(r.slots.iter()).any(|(&w, s)| {
            s.zone != stack && facts::get(w, facts::ATTACKED_SEAT) == u64::from(seat) + 1
        });
    }
    // Wrong on purpose under a mutant: the step of the declaration is not asked.
    let step = (!any_step).then_some(r.turn_plan.step_no);
    crate::marks::attacked_in_step(g, seat, step)
}

/// Whether the conditions of the face's "cast this only if" hold for `seat` casting the card in
/// `slot` (CR 601.3); true for a face with none.
fn conditions<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (card, face): (u16, u8),
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let prog = cx.env.derive.prog;
    if prog.side_flags() & side::flag(side::CAST_EXTRA) == 0 {
        return Ok(true);
    }
    for rec in chars::casting_active(prog, card, face).filter(|c| c.only_if()) {
        // Whose turn it is and what happened this turn are no change of the board.
        cx.env.step_read = true;
        if !super::affinity::holds(cx, (seat, slot), (card, face), rec)? && !unrestricted() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether `seat` may cast the card in `slot` now, by the face's cast
/// restrictions (CR 601.3, 117.1a, 508.1): true for a face with none, else
/// in another seat's turn or once the seat's own turns begun reach the bound,
/// and only in the step in which the seat was attacked if a record asks for it.
pub(super) fn allows<J, L, G, C>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    (card, face): (u16, u8),
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    let (n, when_attacked, window) = bounds(cx.env.derive.prog, card, face);
    if when_attacked || window != combat_window::NONE {
        cx.env.step_read = true;
    }
    if when_attacked && !attacked_now(cx.g, seat) {
        return Ok(false);
    }
    if window != combat_window::NONE
        && !gx_state::mutant::on("cast-combat-window-ignored")
        && !unrestricted()
        && !combat_window_ok(cx.g, seat, window)
    {
        return Ok(false);
    }
    if !conditions(cx, (seat, slot), (card, face))? {
        return Ok(false);
    }
    // CR 109.5: the turns the bound names are the caster's own. Engine point:
    // wrong, it holds in every other seat's turn too.
    if n == 0
        || (step::active(cx.g) != seat && !gx_state::mutant::on("turn-bound-binds-other-turns"))
    {
        return Ok(true);
    }
    Ok(cx
        .g
        .regions()
        .seat_facts
        .get(usize::from(seat))
        .is_some_and(|f| f.turns_taken >= first_turn(n)))
}

/// The first of the caster's own turns that the bound `n` leaves open.
#[inline]
fn first_turn(n: u8) -> u16 {
    // Engine points (CR 601.3): wrong, the bound ends a turn early, or a turn late.
    if gx_state::mutant::on("turn-bound-ends-early") {
        return u16::from(n).saturating_sub(1);
    }
    u16::from(n) + u16::from(gx_state::mutant::on("turn-bound-ends-late"))
}

/// Whether [`allows`] refuses face `face` of `card` to `seat`, keeping the
/// refusal in `memo.paid` for a later copy of the same card and face.
#[inline]
pub(super) fn refuses<J, L, G, C, const MODS: bool, const FLEX: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot): (u8, u16),
    (card, face): (u16, u8),
) -> Result<bool, StepError>
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    if allows(cx, (seat, slot), (card, face))? {
        return Ok(false);
    }
    memo.note_paid(card, face, false);
    Ok(true)
}

/// Whether `castable_card` may ask the turn bound after its printed and
/// timing tests rather than before (most cards a listing sees stop at the
/// timing test, and then never read the casting records). Exact when `chars`
/// is fresh: [`allows`] only reads (never an error) and the tests it moves
/// past are pure but for their `Chars` pulls (`legend`'s, and
/// `player_rules::each`'s under `flash::ok`), each a no-op that cannot fail
/// on the fresh view, so every refusal is the same and none can turn into an
/// error. A card the timing test refuses first keeps no `memo.paid`; a later
/// copy is then judged in full (or by the entry an earlier card left, which
/// the memo serves only for its own card and face), to the same answer.
#[inline]
pub(super) fn late<J, L, G, C>(cx: &mut Ctx<'_, '_, J, L, G, C>) -> bool
where
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
{
    gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::Chars)
}

/// Wrong on purpose under a mutant: no restriction on casting applies (CR
/// 601.3), neither a named step nor a permanent's "can't cast" ([`super::ban`]).
pub(super) fn unrestricted() -> bool {
    gx_state::mutant::on("cast-when-attacked-any-step")
}
