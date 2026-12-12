//! `gx-compile::routine::populate`: `Effect::Populate(p)` as routine ops
//! (CR 701.36a, 701.36b, 707.2).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Populate(You)` | `CHOOSE_OBJ rS, #f, seat`; `FOR_EACH_IN rO, sS, #end`; `CREATE_TOKEN_COPY rD, rO, seat`; `NEXT` | 701.36a |
//!
//! `f` is a creature token the player controls on the battlefield, matched
//! when the choice is posed, so a token an earlier instruction of the same
//! resolution made is a candidate. The player chooses one (the choice op
//! takes a lone candidate without asking); with no candidate the set is empty,
//! the loop body never runs and nothing is created (CR 701.36b), and the
//! instructions after it still run. The copy takes copiable values only
//! (CR 707.2): `CREATE_TOKEN_COPY` reads them, so counters, tapped state and
//! effects stay on the original. `rD` is `Text::token_dest`, so the next
//! instruction can name the new token (`routine::created`).
//!
//! Refusals: `engine:populate in a mana ability`, `engine:populate choice in a
//! batch`, `engine:populate player` (any player but the controller), and every
//! register shortage `free_set` names.

use super::sacrifice::free_set;
use super::{Compiled, Text, counter::PLUS_ONE, filter_ref_regs, player};
use crate::filter::Refusal;
use gx_ir::filter::{CardType, Filter, PlayerRef, Relation};

/// The creature tokens `p` controls (CR 701.36a, 111.1).
fn candidates() -> Filter {
    // Scoped wrong compile (CR 701.36b): any creature is a candidate, so a
    // seat with no creature token still makes one by copying a card.
    let token = if crate::toggle::on("populate-without-token") {
        Filter::Any
    } else {
        Filter::Token
    };
    Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        token,
        Filter::Controller(Relation::You),
    ])
}

/// Compiles `Effect::Populate(p)` into `t`.
pub(super) fn line(p: &PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:populate in a mana ability".into());
    }
    if t.batched {
        return Err("engine:populate choice in a batch".into());
    }
    if *p != PlayerRef::You {
        return Err("engine:populate player".into());
    }
    // Scoped wrong compile (CR 701.36a): populate copies nothing.
    if crate::toggle::on("populate-none") {
        return Ok(());
    }
    let set = free_set(t, "populate")?;
    let mark = t.next;
    let f = filter_ref_regs(c, &candidates(), t)?;
    let seat = player(p, t)?;
    // Scoped wrong compile (CR 701.36a): no choice, the first creature token
    // of the zone is the one copied.
    let first = crate::toggle::on("populate-first-token");
    if !first {
        t.lines.push(format!("CHOOSE_OBJ r{set}, {f}, {seat}"));
    }
    t.next = mark;
    let d = match t.token_dest {
        Some(d) => d,
        None => {
            let d = t.reg()?;
            t.token_dest = Some(d);
            d
        }
    };
    let o = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("CREATE_TOKEN_COPY r{d}, r{o}, {seat}"));
    // Scoped wrong compile (CR 707.2): the copy also gets the original's counters.
    if crate::toggle::on("populate-copies-counters") {
        let k = t.reg()?;
        t.lines
            .push(format!("COUNT_COUNTERS r{k}, r{o}, #{PLUS_ONE}"));
        t.lines
            .push(format!("ADD_COUNTERS r{d}, #{PLUS_ONE}, r{k}"));
    }
    t.lines.push(if first {
        format!("JUMP #{}", t.pc() + 1)
    } else {
        format!("NEXT #{head}")
    });
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = if first {
            format!("FOR_EACH_OBJ r{o}, {f}, #{end}")
        } else {
            format!("FOR_EACH_IN r{o}, s{set}, #{end}")
        };
    }
    Ok(())
}
