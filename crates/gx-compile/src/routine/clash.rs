//! `gx-compile::routine::clash`: `KeywordAct::Clash` (CR 701.30) as routine ops.
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | the opponent | the one the text names, or one chosen by the controller (`pick_player::opponent`) | 701.30b, 800.4a |
//! | the reveal | per seat in `FOR_EACH_SEAT` order, only the controller and the opponent: `TAKE_TOP`, `REVEAL` to every seat, `GET` of the mana value | 701.30a, 701.30c |
//! | the choice | per seat in the same order (the active player first, CR 101.4), the same two seats: `CHOOSE_MAY` by that seat, yes adds its card to one set | 701.30c |
//! | the move | one `MOVE_SET` of the set to the bottom of its owners' libraries | 701.30c |
//! | the win | `LT` of the opponent's value against the controller's, each kept as the mana value plus 1 and 0 for a player who revealed no card; the won effects run only when it holds, and the others only when it does not, a tie included; both read the other player as `Bound(CLASHED)` | 701.30d |
//!
//! The same steps as the scenario crate's hand-written routine
//! (`gx-scenario::run::engine::program::cr2_keywords::clash`). Refused by
//! name: a batch, a mana ability.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::flow::{fill, hole};
use super::pick_player::Pick;
use super::sacrifice::free_set;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::{CLASHED, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};

/// `MOVE_SET`'s zone operand: the owner's library, at the bottom.
const LIBRARY_BOTTOM: u16 = 256;

/// The registers of the player to clash with, and the hole to fill with a jump when nobody is left to
/// choose.
fn other(
    with: Option<PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(Pick, Option<usize>), Refusal> {
    let Some(p) = with else {
        // CR 701.30b: the controller chooses the opponent.
        return super::pick_player::opponent(c, t).map(|(p, none)| (p, Some(none)));
    };
    let who = super::value::player(&p, t)?;
    let (mask, tmp, seat) = (t.reg()?, t.reg()?, t.reg()?);
    t.lines.push(format!("ADD r{seat}, {who}, #0"));
    Ok((Pick { mask, seat, tmp }, None))
}

/// Compiles a clash with `with` into `t`, and what its controller does when they win it or do not.
pub(super) fn line(
    with: Option<PlayerRef>,
    (win, lose): (&[Effect], &[Effect]),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:clash in a mana ability".into());
    }
    if t.batched {
        return Err("engine:clash in a batch".into());
    }
    c.library = true;
    let mark = t.next;
    // Set registers: the card named, and the cards put on the bottom.
    let named = free_set(t, "clash")?;
    t.lines
        .push(format!("TAKE_TOP s{named}, ctx.controller, #1"));
    let chosen = free_set(t, "clash")?;
    // The mask is scratch from here.
    let (opponent, none) = other(with, c, t)?;
    let (mv, opp, card) = (opponent.mask, opponent.seat, opponent.tmp);
    let (seat, theirs, mine) = (t.reg()?, t.reg()?, t.reg()?);
    let base = t.pc();
    let mut v: Vec<String> = Vec::new();
    // The reveal: the caster's value in `mine`, the opponent's in `theirs`,
    // each plus 1, so that 0 is a player who revealed no card (CR 701.30d).
    // Mutant: no card counts as a card of mana value 0.
    let shown = u8::from(!crate::toggle::on("clash-no-card-is-zero"));
    let both = |v: &mut Vec<String>, to: &str| {
        // Mutant: every seat clashes, not the two alone (CR 701.30b).
        if crate::toggle::on("clash-every-player") {
            return;
        }
        v.push(format!("EQ r{mv}, r{seat}, ctx.controller"));
        v.push(format!("EQ r{card}, r{seat}, r{opp}"));
        v.push(format!("ADD r{mv}, r{mv}, r{card}"));
        v.push(format!("JUMP_IF_NOT r{mv}, @{to}"));
    };
    v.push(format!("LOAD r{theirs}, #0"));
    v.push(format!("LOAD r{mine}, #0"));
    v.push(format!(":h1 FOR_EACH_SEAT r{seat}, #0, @x1"));
    both(&mut v, "e1");
    v.push(format!("TAKE_TOP s{named}, r{seat}, #1"));
    v.push(format!(":i1 FOR_EACH_IN r{card}, s{named}, @e1"));
    v.push(format!(
        "REVEAL r{card}, #{}",
        super::library::look::reveal_mask()
    ));
    v.push(format!("GET r{mv}, r{card}, #3"));
    v.push(format!("EQ r{card}, r{seat}, ctx.controller"));
    v.push(format!("JUMP_IF r{card}, @m1"));
    v.push(format!("ADD r{theirs}, r{mv}, #{shown}"));
    v.push("JUMP @n1".into());
    v.push(format!(":m1 ADD r{mine}, r{mv}, #{shown}"));
    v.push(":n1 NEXT @i1".into());
    v.push(":e1 NEXT @h1".into());
    // The choice, in turn order from the active player.
    v.push(format!(":x1 FOR_EACH_SEAT r{seat}, #0, @x2"));
    both(&mut v, "k2");
    v.push(format!("TAKE_TOP s{named}, r{seat}, #1"));
    v.push(format!(":i2 FOR_EACH_IN r{card}, s{named}, @k2"));
    v.push(format!("CHOOSE_MAY r{mv}, r{seat}"));
    v.push(format!("JUMP_IF_NOT r{mv}, @n2"));
    v.push(format!("SET_ADD s{chosen}, r{card}, #0"));
    v.push(":n2 NEXT @i2".into());
    v.push(":k2 NEXT @x1".into());
    // The cards move together; the caster wins with the greater value.
    // Every player saw each card and where it went (CR 701.20a, 401.2).
    let cause = gx_prog::op::SHOWN_MOVE;
    v.push(format!(
        ":x2 MOVE_SET s{chosen}, #{LIBRARY_BOTTOM}, #{cause}"
    ));
    // CR 701.30d: the opponent clashes too, and wins with the greater value.
    v.push(format!("LT r{mv}, r{mine}, r{theirs}"));
    resolve(&mut v, base)?;
    t.lines.extend(v);
    let lost = hole(t);
    won(&format!("r{opp}"), t);
    let on = t.pc();
    fill(t, lost, format!("JUMP_IF_NOT r{mv}, #{on}"));
    t.lines.push(format!("LT r{mv}, r{theirs}, r{mine}"));
    let skip = hole(t);
    won("ctx.controller", t);
    let first = t.pc();
    let named = win.iter().chain(lose).any(names_the_other);
    let held = named || !lose.is_empty();
    t.release(if held { opp.max(mv) + 1 } else { mark }, c);
    after((win, lose), (mv, named.then_some(opp)), c, t)?;
    let to = if lose.is_empty() { t.pc() } else { first };
    fill(t, skip, format!("JUMP_IF_NOT r{mv}, #{to}"));
    if let Some(none) = none {
        fill(t, none, format!("JUMP_IF_NOT r{mv}, #{to}"));
    }
    Ok(())
}

/// What is done after the clash whose result is in `r{won}`; the player clashed with is in register `opp` for
/// what names them, "that player" (CR 701.30b).
fn after(
    both: (&[Effect], &[Effect]),
    (won, opp): (u8, Option<u8>),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let outer = t.bound.len();
    if let Some(opp) = opp {
        // Wrong compile (scenario mutant): "that player" is the controller.
        if crate::toggle::on("clash-other-is-the-controller") {
            t.lines.push(format!("ADD r{opp}, ctx.controller, #0"));
        }
        t.bound.push((CLASHED, opp));
    }
    let done = arms(both, won, c, t);
    t.bound.truncate(outer);
    done
}

/// Whether `e` names the player clashed with.
fn names_the_other(e: &Effect) -> bool {
    format!("{e:?}").contains(&format!("Bound({CLASHED})"))
}

/// The two blocks of the clash whose result is in `r{won}`, or the won one alone, which the caller jumps over.
fn arms(
    (win, lose): (&[Effect], &[Effect]),
    won: u8,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if lose.is_empty() {
        return super::created::lines(win, c, t);
    }
    // Wrong compile (scenario mutant): what is done otherwise is done after a win too.
    let then = if crate::toggle::on("clash-otherwise-is-also") {
        [win, lose].concat()
    } else {
        win.to_vec()
    };
    t.bound_values.push((CLASHED, won));
    let either = Effect::If {
        cond: Cond::Compare(Value::Bound(CLASHED), Cmp::Eq, Value::Fixed(1)),
        then,
        otherwise: lose.to_vec(),
    };
    let done = super::flow::line(&either, c, t);
    t.bound_values.pop();
    done
}

/// Records that `who` won the clash, which has ended (CR 701.30d).
fn won(who: &str, t: &mut Text<'_>) {
    super::acts::did(who, gx_prog::enter::acts::WON_CLASH, t);
}

/// Resolves the `:label` prefixes and `@label` operands of `v` into the
/// absolute pcs of ops placed from `base`.
fn resolve(v: &mut [String], base: usize) -> Result<(), Refusal> {
    let mut at = std::collections::BTreeMap::new();
    for (i, l) in v.iter().enumerate() {
        if let Some(rest) = l.strip_prefix(':') {
            let name = rest.split_whitespace().next().unwrap_or("");
            at.insert(name.to_owned(), base + i);
        }
    }
    for l in v.iter_mut() {
        let body = l
            .strip_prefix(':')
            .map_or(l.as_str(), |r| r.split_once(' ').map_or("", |(_, op)| op));
        let mut out = Vec::new();
        for w in body.split(' ') {
            match w.trim_end_matches(',').strip_prefix('@') {
                Some(name) => {
                    let to = at
                        .get(name)
                        .ok_or_else(|| Refusal::from("compile:clash label"))?;
                    out.push(format!("#{to}"));
                }
                None => out.push(w.to_owned()),
            }
        }
        *l = out.join(" ");
    }
    Ok(())
}
