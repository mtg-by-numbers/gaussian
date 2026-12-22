//! `gx-compile::routine::clash`: `KeywordAct::Clash(win)` (CR 701.30) as routine ops.
//!
//! | Step | Ops | CR |
//! |---|---|---|
//! | the opponent | `CHOOSE_SEAT` by the controller among the other seats (the mask `255 - 2^controller`), the picked mask turned to its seat by seven `LT`/`SUB` steps; no opponent left ends the routine | 701.30b, 800.4a |
//! | the reveal | per seat in `FOR_EACH_SEAT` order, only the controller and the opponent: `TAKE_TOP`, `REVEAL` to every seat, `GET` of the mana value | 701.30a, 701.30c |
//! | the choice | per seat in the same order (the active player first, CR 101.4), the same two seats: `CHOOSE_MAY` by that seat, yes adds its card to one set | 701.30c |
//! | the move | one `MOVE_SET` of the set to the bottom of its owners' libraries | 701.30c |
//! | the win | `LT` of the opponent's value against the controller's, each kept as the mana value plus 1 and 0 for a player who revealed no card; the effects of the node run only when it holds, so a tie runs none | 701.30d |
//!
//! The same steps as the scenario crate's hand-written routine
//! (`gx-scenario::run::engine::program::cr2_keywords::clash`). Refused by
//! name: a batch, a mana ability.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::flow::{fill, hole};
use super::sacrifice::free_set;
use super::{Compiled, Text};
use crate::filter::Refusal;
use gx_ir::effect::Effect;

/// `MOVE_SET`'s zone operand: the owner's library, at the bottom.
const LIBRARY_BOTTOM: u16 = 256;
/// The seats the mask arithmetic reads.
const SEATS: u16 = 8;

/// Compiles `KeywordAct::Clash(win)` into `t`.
pub(super) fn line(win: &[Effect], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:clash in a mana ability".into());
    }
    if t.batched {
        return Err("engine:clash in a batch".into());
    }
    c.library = true;
    let mark = t.next;
    let (seat, card, mv, theirs, mine, opp) =
        (t.reg()?, t.reg()?, t.reg()?, t.reg()?, t.reg()?, t.reg()?);
    // Set registers: the card named, and the cards put on the bottom.
    let named = free_set(t, "clash")?;
    t.lines
        .push(format!("TAKE_TOP s{named}, ctx.controller, #1"));
    let chosen = free_set(t, "clash")?;
    let none = opponent(t, (theirs, mine, mv, card, opp));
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
    v.push(format!(":x2 MOVE_SET s{chosen}, #{LIBRARY_BOTTOM}, #0"));
    v.push(format!("LT r{mv}, r{theirs}, r{mine}"));
    resolve(&mut v, base)?;
    t.lines.extend(v);
    let skip = hole(t);
    t.release(mark, c);
    super::created::lines(win, c, t)?;
    let end = t.pc();
    fill(t, skip, format!("JUMP_IF_NOT r{mv}, #{end}"));
    fill(t, none, format!("JUMP_IF_NOT r{opp}, #{end}"));
    Ok(())
}

/// Leaves the opponent's seat in `opp` (CR 701.30b): the controller chooses
/// one of the seats but their own. Returns the hole to fill with the jump over
/// the clash when no opponent is left. `r` holds the registers free to use:
/// two for the masks, two scratch and the result.
fn opponent(t: &mut Text<'_>, r: (u8, u8, u8, u8, u8)) -> usize {
    let (pow, cand, tmp, tmp2, opp) = r;
    t.lines.push(format!("LOAD r{pow}, #1"));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, ctx.controller, #{k}"));
        t.lines.push(format!("LOAD r{tmp2}, #1"));
        t.lines.push(format!("SUB r{tmp2}, r{tmp2}, r{tmp}"));
        t.lines.push(format!("MUL r{tmp2}, r{tmp2}, r{pow}"));
        t.lines.push(format!("ADD r{pow}, r{pow}, r{tmp2}"));
    }
    t.lines.push(format!("LOAD r{cand}, #255"));
    t.lines.push(format!("SUB r{cand}, r{cand}, r{pow}"));
    // CHOOSE_SEAT's `who` packs the chooser, min 1 and max 1.
    t.lines.push(format!("LOAD r{tmp}, #256"));
    t.lines.push(format!("MUL r{tmp}, r{tmp}, #257"));
    t.lines.push(format!("ADD r{tmp}, r{tmp}, ctx.controller"));
    t.lines.push(format!("CHOOSE_SEAT r{opp}, r{cand}, r{tmp}"));
    let none = hole(t);
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    t.lines.push(format!("LOAD r{tmp2}, #{}", SEATS - 1));
    for k in 1..SEATS {
        t.lines.push(format!("LT r{tmp}, r{opp}, #{}", 1u32 << k));
        t.lines.push(format!("SUB r{tmp2}, r{tmp2}, r{tmp}"));
    }
    t.lines.push(format!("LOAD r{opp}, r{tmp2}"));
    none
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
