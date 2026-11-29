//! `gx-scenario::run::engine::program`: the scenario card table served as
//! the engine's `Program` (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! Each `def` line becomes a layer-0 [`Face`] and, for an instant or
//! sorcery, a [`Spell`] row: its cost in pips, its target specs and its
//! effect routine assembled from `gx-prog::op` text. A card id is bound to
//! its def when the setup creates the card; a card with no def reads as a
//! blank face, as under `NoProgram`. Lookups are `BTreeMap` reads, so the
//! armed engine never allocates through the program.

use super::mutant::Mutation;
use crate::dsl::{Def, TargetKind};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{GENERIC, Pips, SNOW, Spell, Target, Timing};
use gx_view::ce::part::{Face, Part, Program, Static, zone_bit};
use std::collections::BTreeMap;

/// Ops per scenario spell routine, the terminator included.
const OPS: usize = 32;

const CREATURE: u16 = 1 << 3;
const INSTANT: u16 = 1 << 6;
const PLANESWALKER: u16 = 1 << 11;
const LEGENDARY: u8 = 1 << 1;

struct Row {
    face: Face,
    timing: Timing,
    cost: Pips,
    targets: Vec<Target>,
    ops: Vec<Op>,
    spell: bool,
}

/// The card table of one scenario.
#[derive(Default)]
pub struct ScenarioProgram {
    rows: Vec<Row>,
    names: BTreeMap<String, usize>,
    /// Card id to row.
    bound: BTreeMap<u16, usize>,
}

/// A mana cost's pips (WUBRG C, snow, generic): `{N}` is generic.
pub fn pips(m: &str, generic_is_colourless: bool) -> Result<Pips, String> {
    let mut p: Pips = [0; 8];
    for sym in m.split('}').filter(|s| !s.is_empty()) {
        let sym = sym.trim_start_matches('{');
        let (i, n) = match sym {
            "W" => (0, 1),
            "U" => (1, 1),
            "B" => (2, 1),
            "R" => (3, 1),
            "G" => (4, 1),
            "C" => (5, 1),
            "S" => (SNOW, 1),
            _ => match sym.parse::<u8>() {
                Ok(n) if generic_is_colourless => (5, n),
                Ok(n) => (GENERIC, n),
                Err(_) => return Err(format!("mana symbol {{{sym}}} is not built yet")),
            },
        };
        p[i] = p[i].saturating_add(n);
    }
    Ok(p)
}

fn target(k: TargetKind) -> Target {
    match k {
        TargetKind::Player => Target {
            zones: 0,
            types: 0,
            players: true,
        },
        TargetKind::Creature => Target {
            zones: zone_bit::BATTLEFIELD,
            types: CREATURE,
            players: false,
        },
        TargetKind::Permanent => Target {
            zones: zone_bit::BATTLEFIELD,
            types: 0,
            players: false,
        },
    }
}

/// A def's effect: `;`-separated assembly, then the zero terminator.
fn routine(text: Option<&str>) -> Result<Vec<Op>, String> {
    let mut ops = vec![Op::ZERO; OPS];
    let src = text.unwrap_or("RET").replace(';', "\n");
    let n = assemble(&src, &mut ops).map_err(|e| format!("does: {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}

impl ScenarioProgram {
    /// The table of a scenario's `def` lines, as `mutation` reads it.
    pub fn new(defs: &[&Def], mutation: Mutation) -> Result<Self, (usize, String)> {
        let mut p = Self::default();
        for (i, d) in defs.iter().enumerate() {
            let row = Self::row(d, i, mutation).map_err(|e| (i, e))?;
            if p.names.insert(d.name.clone(), i).is_some() {
                return Err((i, format!("a second def of {:?}", d.name)));
            }
            p.rows.push(row);
        }
        Ok(p)
    }

    fn row(d: &Def, i: usize, mutation: Mutation) -> Result<Row, String> {
        let (power, toughness) = d.pt.unwrap_or((0, 0));
        let mut face = Face {
            types: d.types,
            supertypes: d.supertypes,
            power,
            toughness,
            name: u32::try_from(i + 1).unwrap_or(u32::MAX),
            ..Face::default()
        };
        match mutation {
            Mutation::NoLegendRule => face.supertypes &= !LEGENDARY,
            Mutation::NoLoyaltyCheck => face.types &= !PLANESWALKER,
            Mutation::ToughnessFloor => face.toughness = face.toughness.max(1),
            _ => {}
        }
        let cost = pips(d.cost.as_deref().unwrap_or(""), false)?;
        face.mana_value = cost.iter().sum();
        Ok(Row {
            face,
            timing: if d.types & INSTANT != 0 {
                Timing::Instant
            } else {
                Timing::Sorcery
            },
            cost,
            targets: d.targets.iter().copied().map(target).collect(),
            ops: routine(d.does.as_deref())?,
            spell: d.types & (INSTANT | 1 << 13) != 0,
        })
    }

    /// The row a card name names, if the table defines it.
    pub fn def_of(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// Binds card id `card` to row `row`; a second binding to another row
    /// is refused (two defs sharing one stub ability's id).
    pub fn bind(&mut self, card: u16, row: usize) -> Result<(), String> {
        match self.bound.insert(card, row) {
            Some(old) if old != row => Err(format!(
                "card id {card:#x} is two defs: one stub ability per def"
            )),
            _ => Ok(()),
        }
    }

    fn at(&self, card: u16) -> Option<&Row> {
        self.rows.get(*self.bound.get(&card)?)
    }

    fn spell_row(&self, row: usize) -> Option<Spell<'_>> {
        let r = self.rows.get(row).filter(|r| r.spell)?;
        Some(Spell {
            cost: r.cost,
            additional: [0; 8],
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts: &[],
            regs: 1,
            routine: u16::try_from(row + 1).unwrap_or(u16::MAX),
            // The card table has no modes, X or divided amounts yet (16).
            modes: 0,
            x: false,
            divide: 0,
        })
    }
}

impl Program for ScenarioProgram {
    fn face(&self, card: u16, _: u8) -> Face {
        self.at(card).map_or_else(Face::default, |r| r.face)
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_row(*self.bound.get(&card)?)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_row(usize::from(routine).checked_sub(1)?)
    }
}
