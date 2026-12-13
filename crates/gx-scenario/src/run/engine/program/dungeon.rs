//! `gx-scenario::run::engine::program::dungeon`: the card table's dungeons and
//! the spells that venture (CR 309.2, 701.49). `link` runs once, after every row
//! is built: a def with `dungeon-rooms` becomes a dungeon card (its id is the
//! token-face id, as an emblem's is), and a `venture` spell gets the `VENTURE` op.

use super::{ScenarioProgram, routine};
use crate::dsl::Def;
use gx_prog::dungeon::Dungeon;

pub(super) fn link(p: &mut ScenarioProgram, defs: &[&Def]) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        if let Some(rooms) = &d.cr2_status.dungeon {
            let card = p
                .token_face(&d.name)
                .ok_or((i, "too many defs for dungeon cards".to_owned()))?;
            p.bind(card, i).map_err(|e| (i, e))?;
            let dungeon = Dungeon::new(card, rooms)
                .ok_or((i, "dungeon-rooms: not a room graph (CR 309.2a)".to_owned()))?;
            p.dungeons.push(if d.cr2_status.dungeon_named {
                dungeon.only_by_name()
            } else {
                dungeon
            });
        }
        if d.cr2_status.venture || d.cr2_status.venture_named {
            let named = u8::from(d.cr2_status.venture_named);
            let ops = routine(Some(&format!("VENTURE ctx.controller, #{named}\nRET")))
                .map_err(|e| (i, e))?;
            if let Some(r) = p.rows.get_mut(i) {
                r.ops = ops;
                r.regs = r.regs.max(2);
                r.spell = true;
            }
        }
    }
    Ok(())
}
