//! `gx-scenario::run::engine::program::tokens`: the `token` card-table word
//! compiled for the engine (docs/hld/16-scenarios.md, "Card table"; CR
//! 111.1, 111.2, 701.7a), as `gx-compile::routine` compiles a token-making
//! effect.
//!
//! The def a `token` word names is the token's face: it gets the reserved
//! card id [`id`] (from just below the stub range down, one per def row),
//! bound to its row, so `CREATE_TOKEN` reads its characteristics from the
//! card table (CR 111.3). The spell's routine creates the tokens in one
//! batch under its controller (CR 111.2): N `CREATE_TOKEN` ops, or a loop
//! counting `ctx.x` down for X.

use super::super::mutant::Mutation;
use super::{ScenarioProgram, routine};
use crate::dsl::Def;

/// The card id of a token face: def row `row`, below the stub range.
fn id(row: usize) -> Result<u16, String> {
    u16::try_from(row)
        .ok()
        .and_then(|r| gx_view::repl_index::stub::FIRST.checked_sub(1 + r))
        .ok_or_else(|| "too many defs for token faces".to_owned())
}

/// The routine text of a `token` word, as `m` reads it.
fn text(count: Option<u16>, card: u16, attached: bool, m: Mutation) -> String {
    let card = if m == Mutation::FaceIgnored { 0 } else { card };
    let (who, pre) = if m == Mutation::UnderNextSeat {
        ("r3", "ADD r3, ctx.controller, #1\n")
    } else {
        ("ctx.controller", "")
    };
    let count = if m == Mutation::CountIgnored {
        Some(1)
    } else {
        count
    };
    if attached {
        let attach = if m == Mutation::RoleNotAttached {
            ""
        } else {
            "\nATTACH_TO r4, r0"
        };
        let op = format!("CREATE_TOKEN r4, #{card}, {who}{attach}");
        // One batch, as the compiled form is: the token enters with its host row
        // staged beside it (CR 303.4f), never as a separate step.
        return match count {
            Some(n) => {
                let ops = vec![op; usize::from(n)].join("\n");
                format!("{pre}BATCH_OPEN\n{ops}\nBATCH_CLOSE\nRET")
            }
            None => {
                let head = 2 + usize::from(!pre.is_empty());
                let exit = head + 5 + usize::from(!attach.is_empty());
                format!(
                    "{pre}BATCH_OPEN\nLOAD r1, ctx.x\nEQ r2, r1, #0\nJUMP_IF r2, #{exit}\n{op}\nSUB r1, r1, #1\nJUMP #{head}\nBATCH_CLOSE\nRET"
                )
            }
        };
    }
    let op = format!("CREATE_TOKEN r0, #{card}, {who}");
    match count {
        Some(n) => {
            let ops = vec![op; usize::from(n)].join("\n");
            format!("{pre}BATCH_OPEN\n{ops}\nBATCH_CLOSE\nRET")
        }
        // Lines from 0: `LOAD` 1 (2 after `pre`), the loop head next.
        None => {
            let head = 2 + usize::from(!pre.is_empty());
            let exit = head + 5;
            format!(
                "{pre}BATCH_OPEN\nLOAD r1, ctx.x\nEQ r2, r1, #0\nJUMP_IF r2, #{exit}\n{op}\nSUB r1, r1, #1\nJUMP #{head}\nBATCH_CLOSE\nRET"
            )
        }
    }
}

/// Compiles every def's `token` word and binds each face's card id.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    m: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        // The tokens an exile rider creates (CR 614.1a, 111.1): each names a
        // def, bound to a card id as a `token` word's is.
        for name in &d.repl.riders {
            let row = p
                .def_of(name)
                .ok_or((i, format!("rider token {name:?} has no def")))?;
            let card = id(row).map_err(|e| (i, e))?;
            p.bound.insert(card, row);
            if let Some(r) = p.rows.get_mut(i) {
                r.rider_tokens.push(card);
            }
        }
        let Some(t) = &d.token else {
            continue;
        };
        let row = p
            .def_of(&t.name)
            .ok_or((i, format!("token {:?} has no def", t.name)))?;
        let card = id(row).map_err(|e| (i, e))?;
        p.bound.insert(card, row);
        if t.own {
            continue;
        }
        let ops = routine(Some(&text(t.count, card, t.attached, m))).map_err(|e| (i, e))?;
        if let Some(r) = p.rows.get_mut(i) {
            r.ops = ops;
            r.regs = r.regs.max(if t.attached { 5 } else { 4 });
            r.x |= t.count.is_none();
            r.spell = true;
        }
    }
    Ok(())
}
