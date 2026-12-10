//! `gx-compile::family`: the census family of a compiled card, the newest
//! pipeline family it needs (counts only; kind names, never card text). The
//! census ratchet (`tests/census.rs`) and the real-card Commander decks
//! (`gx-bench::real_cmdr`) both read this one copy.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use std::collections::BTreeSet;

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::Effect;

use crate::layout::Row;

/// What the family tests read: the card, its parser kinds, its row and
/// the loop and value ops its routines use.
struct Facts<'a> {
    card: &'a Card,
    kinds: &'a BTreeSet<String>,
    r: &'a Row,
    /// `FOR_EACH_OBJ`, `FOR_EACH_SEAT`, `COUNT` or `GET` present.
    ops: [bool; 3],
}

impl Facts<'_> {
    fn spell(&self) -> Option<&gx_ir::effect::Body> {
        self.card.abilities.iter().find_map(|a| match a {
            Ability::Spell(b) => Some(b),
            _ => None,
        })
    }
}

fn simple(e: &Effect) -> bool {
    matches!(
        e,
        Effect::Damage { .. }
            | Effect::Draw(..)
            | Effect::GainLife(..)
            | Effect::LoseLife(..)
            | Effect::Destroy(_)
            | Effect::DestroyNoRegen(_)
    )
}

fn ops_of(r: &Row) -> [bool; 3] {
    use gx_prog::op::{Instr, Opcode};
    let ops = r
        .ops
        .iter()
        .chain(r.abilities.iter().flat_map(|a| a.ops.iter()))
        .chain(r.triggers.iter().flat_map(|t| t.ops.iter()));
    let mut has = [false; 3];
    for op in ops {
        match Instr::decode(*op).map(|i| i.op) {
            Ok(Opcode::ForEachObj) => has[0] = true,
            Ok(Opcode::ForEachSeat) => has[1] = true,
            Ok(Opcode::Count | Opcode::Get) => has[2] = true,
            _ => {}
        }
    }
    has
}

fn subtype(f: &Facts<'_>) -> bool {
    ["ObjectFilter::Subtype", "Filter::Subtype"]
        .iter()
        .any(|k| f.kinds.contains(*k))
}

fn another(f: &Facts<'_>) -> bool {
    format!("{:?}", f.card.abilities).contains("Not(SameObject(Source))")
}

fn player_or_filtered(f: &Facts<'_>) -> bool {
    let r = f.r;
    r.targets
        .iter()
        .chain(r.abilities.iter().flat_map(|a| a.targets.iter()))
        .chain(r.triggers.iter().flat_map(|t| t.targets.iter()))
        .any(|t| t.players && !t.filter.is_any())
}

/// One family's test.
type Test = fn(&Facts<'_>) -> bool;

/// The families, newest first: the first whose test holds names the card.
const FAMILIES: [(&str, Test); 21] = [
    // A Prototype card (CR 719.1, 719.2).
    ("prototype frame", |f| f.r.proto.is_some()),
    // An Aura, Equipment or Fortification face (CR 301.5, 303.4).
    ("Aura or Equipment", |f| f.r.mech.attach != 0),
    ("static ability", |f| !f.r.statics.is_empty()),
    ("token making", |f| !f.r.tokens.is_empty()),
    ("subtype filter", subtype),
    ("another, or the source itself", another),
    ("player or filtered object target", player_or_filtered),
    ("trigger with targets", |f| {
        f.r.triggers.iter().any(|t| !t.targets.is_empty())
    }),
    ("cost part past mana", |f| {
        f.r.abilities.iter().any(|a| !a.legs.is_empty())
    }),
    ("activated ability with targets", |f| {
        f.r.abilities.iter().any(|a| !a.targets.is_empty())
    }),
    ("each object of a set", |f| f.ops[0]),
    ("each player or opponent", |f| f.ops[1]),
    ("count, controller or owner", |f| f.ops[2]),
    ("sorcery-speed activation", |f| {
        f.r.abilities.iter().any(|a| a.sorcery)
    }),
    ("triggered ability", |f| !f.r.triggers.is_empty()),
    ("activated ability on the stack", |f| {
        f.r.abilities.iter().any(|a| !a.mana)
    }),
    ("mana ability with a mana cost", |f| {
        f.r.abilities.iter().any(|a| a.cost != [0; 8])
    }),
    ("filtered target", |f| {
        f.r.targets.iter().any(|t| !t.filter.is_any())
    }),
    ("several effects", |f| {
        f.spell().is_some_and(|b| b.effects.len() > 1)
    }),
    ("new effect or X", |f| {
        f.spell().is_some_and(|b| !b.effects.iter().all(simple)) || f.r.x != 0
    }),
    ("presentation label", |f| {
        f.kinds.contains("Ability::WithPresentation")
    }),
];

/// The newest family a compiled card needs (counts only, not pinned).
pub fn family(card: &Card, kinds: &BTreeSet<String>, r: &Row) -> &'static str {
    let f = Facts {
        card,
        kinds,
        r,
        ops: ops_of(r),
    };
    FAMILIES
        .iter()
        .find(|(_, test)| test(&f))
        .map_or("proof-of-concept shapes", |(name, _)| name)
}
