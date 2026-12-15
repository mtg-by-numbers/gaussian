//! `gx-compile::dungeon`: a dungeon face's room graph (CR 309.2, 309.4).
//!
//! | IR | Row |
//! |---|---|
//! | the face's `Triggered` abilities of `TriggerEvent::Room`, in order | trigger `i` is room `i`'s ability (`On::Room`), `Row::dungeon[i]` the mask of its arrows |
//! | `Effect::Venture(p)` | `VENTURE p, #0` (`routine::seam`) |
//!
//! A room arrow names a later room of the face; the graph is the one
//! `gx_prog::dungeon::Dungeon` takes (at most 16 rooms, 4 arrows a room, every arrow
//! forward), and a face holds at most `spell::MAX_TRIGGERS` rooms, one trigger each.
//! A dungeon face with any other triggered ability, or a room outside a dungeon,
//! refuses by name, and so does a graph that is not one. No dungeon is named here.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), "Dungeons".

use crate::filter::Refusal;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_ir::keyword::Keyword;

/// The arrows of each room of `c` (empty when `c` is no dungeon).
pub fn graph(c: &Card) -> Result<Vec<u16>, Refusal> {
    let rooms: Vec<(&str, &[String])> = c
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered {
                event: TriggerEvent::Room { name, leads_to },
                ..
            } => Some((name.as_str(), leads_to.as_slice())),
            _ => None,
        })
        .collect();
    let triggers = c
        .abilities
        .iter()
        .filter(|a| matches!(a, Ability::Triggered { .. }))
        .count();
    if rooms.is_empty() && !c.is(CardType::Dungeon) {
        return Ok(Vec::new());
    }
    if rooms.is_empty() || rooms.len() != triggers || !c.is(CardType::Dungeon) {
        return Err("engine:dungeon face".into());
    }
    let mut next = Vec::with_capacity(rooms.len());
    for (_, leads) in &rooms {
        let mut mask = 0u16;
        for to in *leads {
            let j = rooms
                .iter()
                .position(|(n, _)| n == to)
                .ok_or("engine:room arrow to no room")?;
            mask |= 1 << j;
        }
        next.push(mask);
    }
    // The card id is the program's to give: any one proves the graph.
    gx_prog::dungeon::Dungeon::new(0, &next).ok_or("engine:room graph")?;
    Ok(next)
}

/// A face's room graph and whether only a venture naming it may begin it (CR 701.49d).
pub fn face(c: &Card) -> Result<(Vec<u16>, bool), Refusal> {
    let named = c
        .abilities
        .contains(&Ability::Keyword(Keyword::VentureOnlyByName));
    Ok((graph(c)?, named))
}

/// The refusal of a venture the release cannot play: no real dungeon lowers yet, so
/// the program holds none, and a venture with no marker must choose one and enter its
/// first room (CR 701.49a). A card that ventures would count as working and start
/// nothing, so it refuses by name; a dungeon face's own rooms (a graph) are exempt.
/// The check that fails when a venture card compiles beside a program with no
/// dungeon is `gx-bench`'s `real_dungeon` test; lift this refusal with it.
pub(crate) fn refuse_free_venture(row: &crate::layout::Row) -> Result<(), Refusal> {
    use gx_prog::op::Opcode;
    if !row.dungeon.is_empty() {
        return Ok(());
    }
    let venture = |ops: &[gx_prog::op::d02_ir_program_filters::Op]| {
        ops.iter().any(|o| o.opcode == Opcode::Venture as u8)
    };
    if venture(&row.ops)
        || row.abilities.iter().any(|a| venture(&a.ops))
        || row.triggers.iter().any(|t| venture(&t.ops))
    {
        return Err("engine:venture without a dungeon".into());
    }
    Ok(())
}
