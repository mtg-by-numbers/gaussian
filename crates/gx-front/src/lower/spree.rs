//! `gx-front::lower::spree`: spree (CR 702.172a), a spell whose modes each
//! have a cost of their own, as one [`Effect::ModalWeighted`].
//!
//! `Spree { modes }` lists the modes, each one spell and the mana it adds to
//! the total (CR 700.2h, 601.2f). The caster chooses one or more (CR 702.172a),
//! so the spell is a pick of `1..=n` modes with no surcharge, budget or
//! repeat, and the mode costs beside the modes; targets and effects lower as
//! any modal spell's (`lower::modal::one_mode`); a mode that reads what its own
//! choice or move made is lowered from a copy with those reads marked (`m1_l19::branch`). Refused by name: a cost that
//! is not one plain mana part without `{X}` or flex pips (`shape:spree cost`),
//! a mode that is modal or another shape (`shape:spree mode`), fewer than two
//! or more than `MAX_MODES` modes (`shape:spree count`).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md) "Modes and their targets"; module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, null, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::effect::{Body, Effect};
use gx_ir::modal::{MAX_MODES, Modal, ModalPick, ModalWeighted};

/// The spell ability a `Spree` ability's arguments `x` lower to.
pub fn ability(x: &Value) -> Result<Ability, Refusal> {
    let options = x.get("modes").and_then(Value::arr).unwrap_or(&[]);
    if options.len() < 2 || options.len() > MAX_MODES {
        return Err(shape("spree count"));
    }
    let (mut targets, mut list, mut costs) = (Vec::new(), Vec::new(), Vec::new());
    for o in options {
        let spell = o.get("ability").filter(|a| kind(a) == Some("Spell"));
        // CR 608.2c: a mode that reads what its own choice or move made has the
        // reads marked, as a spell's are.
        let marked = spell
            .map(super::lanes::m1_l19::branch)
            .transpose()?
            .flatten();
        let Some(spell) = marked
            .as_ref()
            .or(spell)
            .map(args)
            .filter(|s| null(s.get("announcement").and_then(|a| a.get("modes"))))
        else {
            return Err(shape("spree mode"));
        };
        let Some([part]) = o
            .get("cost")
            .and_then(|c| c.get("parts"))
            .and_then(Value::arr)
        else {
            return Err(shape("spree cost"));
        };
        let cost = part
            .get("Mana")
            .map(super::ability::mana_cost)
            .transpose()?
            .filter(|m| m.x == 0 && m.flex.is_empty())
            .ok_or_else(|| shape("spree cost"))?;
        costs.push(cost);
        list.push(super::modal::one_mode(
            spell.get("announcement"),
            spell.get("body"),
            &mut targets,
        )?);
    }
    let n = u8::try_from(list.len()).map_err(|_| "engine:modes".to_owned())?;
    let weighted = ModalWeighted {
        pick: ModalPick {
            modal: Modal { modes: list },
            min: 1,
            max: n,
            surcharge: Default::default(),
        },
        budget: 0,
        weights: Vec::new(),
        same: Vec::new(),
        costs,
    };
    Ok(Ability::Spell(Body {
        targets,
        effects: vec![Effect::ModalWeighted(Box::new(weighted))],
        ..Default::default()
    }))
}
