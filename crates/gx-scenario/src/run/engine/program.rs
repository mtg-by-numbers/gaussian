//! `gx-scenario::run::engine::program`: the scenario card table served as
//! the engine's `Program` (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! Each `def` line becomes a layer-0 [`Face`] and, for an instant or
//! sorcery, a [`Spell`] row: its cost in pips, its target specs and its
//! effect routine assembled from `gx-prog::op` text. A card id is bound to
//! its def when the setup creates the card; a card with no def reads as a
//! blank face, as under `NoProgram`. Lookups are `BTreeMap` reads, so the
//! armed engine never allocates through the program.

mod effects;
mod tokens;
mod words;

use super::mutant::{ManaWord, Mutation, Word};
use crate::dsl::{Activated, Def, Triggered, Where};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{
    Ability, GENERIC, Leg, On, Pips, SNOW, Spell, Target, Timing, Trigger, mana_bit, seat, this,
};
use gx_view::ce::part::{Face, Part, Program, Static, zone_bit};
use std::collections::BTreeMap;
use words::Ids;

/// Ops per scenario spell routine, the terminator included.
const OPS: usize = 32;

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
    x: bool,
    modes: u8,
    divide: u16,
    abilities: Vec<AbilityRow>,
    /// The routine's `regs` byte (02 "Set registers").
    regs: u8,
    /// Its other faces' rows, face 1 first (`back`, `half`).
    faces: Vec<usize>,
    /// Its layout (gx-view `ce::part::layout`).
    layout: u8,
    /// Triggered abilities (CR 603.1).
    triggers: Vec<TriggerRow>,
    /// The spell routine's constant pool (`filter` words).
    consts: Vec<u32>,
    /// Face subtype ids (CR 205.3a).
    subtypes: gx_prog::filter::Subtypes,
    /// Static abilities (CR 604): `control-enchanted`'s first (layer 2),
    /// then the layer-4 subtype statics (CR 613.1d).
    statics: Vec<Static>,
}

/// Routine ids of static abilities: `STATIC_ROUTINES + row * 8 + i`, above
/// every triggered ability's; `control-enchanted`'s is `i` 0.
use words::STATIC_ROUTINES;

/// `control-enchanted`'s one layer part: the effect's controller controls
/// the object the source is attached to (CR 613.1b, 303.4e).
const CONTROL_PART: Part = Part {
    layer: gx_view::ce::part::layer::L2,
    op: gx_view::ce::part::Op::Control,
    arg: Part::EFFECT_CONTROLLER,
    p: 0,
    t: 0,
    from_regs: false,
    cda: false,
    filter: gx_view::ce::part::Filter::ATTACHED,
};

/// One triggered ability of a row: event, player relation, object
/// relation and routine, as `gx-compile::layout::TriggerRow`.
struct TriggerRow {
    on: On,
    seat: u8,
    this: u8,
    ops: Vec<Op>,
    /// Its targets (CR 115.1d, 603.3d) and constant pool.
    targets: Vec<Target>,
    consts: Vec<u32>,
}

/// Routine ids of triggered abilities: `TRIGGER_ROUTINES + row * 8 + i`,
/// above every activated ability's.
const TRIGGER_ROUTINES: u16 = 0x600;

/// A `triggered` ability's row; under `TriggerSourceIgnored` its "this"
/// test is dropped (CR 603.6a broken).
fn trigger_row(t: &Triggered, ids: &mut Ids, mutation: Mutation) -> Result<TriggerRow, String> {
    let (on, seat) = match t.on.as_str() {
        "enters" => (On::Enter, seat::ANY),
        "dies" => (On::Die, seat::ANY),
        "upkeep" => (On::Step(1), seat::YOU),
        "end" => (On::Step(10), seat::YOU),
        "gain-life" => (On::GainLife, seat::YOU),
        "draw" => (On::Draw, seat::YOU),
        // "Whenever you cast a spell" (CR 601.2i).
        "cast" => (mutation.cast_trigger_on(), seat::YOU),
        w => return Err(format!("triggered {w:?}")),
    };
    let this = if mutation == Mutation::TriggerSourceIgnored {
        this::ANY
    } else {
        t.this
    };
    let targets = if mutation.is(Word::TriggerTargetsDropped) {
        Vec::new()
    } else {
        words::ability_targets(&t.aim, ids, mutation)
    };
    Ok(TriggerRow {
        on,
        seat,
        this,
        ops: routine(Some(&words::text(&t.does, mutation)))?,
        consts: words::pool(Vec::new(), &t.aim.filters, ids, mutation),
        targets,
    })
}

/// One activated ability of a row (CR 602.1).
struct AbilityRow {
    cost: Pips,
    tap: bool,
    mana: bool,
    /// Its targets (an equip ability's creature you control, CR 702.6a).
    targets: Vec<Target>,
    /// Sorcery timing ("activate only as a sorcery", CR 602.5d).
    timing: Timing,
    ops: Vec<Op>,
    consts: Vec<u32>,
    regs: u8,
    /// Cost parts past mana and `{T}` (CR 602.2b).
    legs: Vec<Leg>,
}

/// Routine ids of activated abilities: `ABILITY_ROUTINES + row * 8 + i`,
/// above every spell row's `row + 1`.
const ABILITY_ROUTINES: u16 = 0x400;
/// Activated abilities per def.
const ABILITIES: usize = 8;

/// One `adds` mana word: a single mana type's units (`{R}`, `{G}{G}`, `{2}`
/// as colourless), as `gx-state::event::mana::word`.
fn mana_word(m: &str) -> Result<u32, String> {
    use gx_state::event::mana;
    let p = pips(m, true)?;
    let mut kinds = p.iter().enumerate().filter(|(_, n)| **n > 0);
    match (kinds.next(), kinds.next()) {
        (Some((ty, &n)), None) if ty < mana::TYPES => {
            Ok(mana::word(mana::key(0, ty as u8, mana::GENERIC), n))
        }
        _ => Err(format!("adds {m}: one mana type per word")),
    }
}

/// The 605.1a mana-ability bit of an effect (gx-prog `mana_bit`): no target
/// (activated abilities have none here), an `ADD_MANA`, no loyalty cost, and
/// no card moved to or from a library (`DRAW`, `MILL`, `SHUFFLE`, `SEARCH`).
fn mana_ability(ops: &[Op], mutation: Mutation) -> bool {
    use gx_prog::op::{Instr, Opcode};
    let codes = || {
        ops.iter()
            .filter_map(|o| Instr::decode(*o).ok().map(|i| i.op))
    };
    let adds = codes().any(|c| c == Opcode::AddMana);
    let library = codes().any(|c| {
        matches!(
            c,
            Opcode::Draw | Opcode::Mill | Opcode::Shuffle | Opcode::Search
        )
    });
    match mutation {
        Mutation::ManaBitIgnored => false,
        Mutation::AbilityWithoutStack => true,
        _ => mana_bit(false, adds, false, library),
    }
}

fn ability_row(a: &Activated, ids: &mut Ids, mutation: Mutation) -> Result<AbilityRow, String> {
    let ops = routine(Some(&words::text(&a.does, mutation)))?;
    let adds = a
        .adds
        .iter()
        .map(|m| mana_word(m))
        .collect::<Result<_, _>>()?;
    let targets = if mutation.is(Word::AbilityTargetsDropped) {
        Vec::new()
    } else {
        words::ability_targets(&a.aim, ids, mutation)
    };
    Ok(AbilityRow {
        cost: pips(&a.cost, false)?,
        tap: a.tap,
        mana: targets.is_empty() && mana_ability(&ops, mutation),
        consts: words::pool(adds, &a.aim.filters, ids, mutation),
        regs: regs_of(Some(&a.does)),
        ops,
        legs: words::legs(a, ids, mutation),
        targets,
        timing: if a.sorcery && !mutation.is(Word::ActivateAnyTime) {
            Timing::Sorcery
        } else {
            Timing::Instant
        },
    })
}

/// The mana abilities of `mana-choice` (CR 106.1, 605.1a): `{T}`: add one
/// mana of one colour, one ability per colour in W U B R G order, so the
/// player chooses the colour by choosing the ability. Under
/// `FlexPaysTwice` one ability adds every colour at once.
fn choice_rows(mask: u8, mutation: Mutation) -> Result<Vec<AbilityRow>, String> {
    let names = ["{W}", "{U}", "{B}", "{R}", "{G}"];
    let colours: Vec<&str> = (0..5)
        .filter(|i| mask & 1 << i != 0)
        .filter_map(|i| names.get(i).copied())
        .collect();
    let groups: Vec<Vec<&str>> = if mutation == Mutation::Mana(ManaWord::FlexPaysTwice) {
        vec![colours]
    } else {
        colours.into_iter().map(|c| vec![c]).collect()
    };
    let mut out = Vec::new();
    for g in groups.into_iter().filter(|g| !g.is_empty()) {
        let text: String = (0..g.len())
            .map(|k| format!("ADD_MANA ctx.controller, k{k}; "))
            .collect::<String>()
            + "RET";
        let ops = routine(Some(&text))?;
        out.push(AbilityRow {
            cost: [0; 8],
            tap: true,
            mana: mana_ability(&ops, mutation),
            targets: Vec::new(),
            timing: Timing::Instant,
            consts: g.iter().map(|m| mana_word(m)).collect::<Result<_, _>>()?,
            regs: 1,
            ops,
            legs: Vec::new(),
        });
    }
    Ok(out)
}

/// An equip ability (CR 702.6a): `cost`, sorcery timing, one target (a
/// creature its controller controls) and `ATTACH_TO` the source to it.
fn equip_row(cost: &str, mutation: Mutation) -> Result<AbilityRow, String> {
    let does = match mutation {
        Mutation::AttachIgnored => "RET",
        Mutation::EquipReattaches => "UNATTACH ctx.self; ATTACH_TO ctx.self, r0; RET",
        _ => "ATTACH_TO ctx.self, r0; RET",
    };
    Ok(AbilityRow {
        cost: pips(cost, false)?,
        tap: false,
        mana: false,
        targets: vec![Target {
            zones: zone_bit::BATTLEFIELD | Target::YOURS,
            types: 1 << 3,
            players: false,
            filter: gx_prog::filter::Filter::ANY,
        }],
        timing: if mutation == Mutation::EquipAnyTime {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        ops: routine(Some(does))?,
        consts: Vec::new(),
        regs: regs_of(None),
        legs: Vec::new(),
    })
}

/// A def's attachment kind, colours and protection on its face, as the
/// mutation reads them (CR 303.4, 301.5, 105.1, 702.16a). An Aura's
/// enchant restriction is its target's card types (303.4a).
fn attach_face(face: &mut Face, d: &Def, targets: &[Target], mutation: Mutation) {
    use gx_view::ce::part::attach;
    face.colours = d.colours;
    face.protection = d.protection;
    face.landwalk = if mutation == Mutation::LandwalkIgnored {
        0
    } else {
        d.landwalk
    };
    face.attach = match (d.attach, mutation) {
        (1, Mutation::AuraNotAura) => attach::NONE,
        (2, Mutation::EquipmentAsAura) | (1, _) => attach::AURA,
        (2, _) => attach::EQUIPMENT,
        _ => attach::NONE,
    };
    face.enchant = targets.first().map_or(0, |t| t.types);
    if mutation == Mutation::NoProtection {
        face.protection = 0;
        face.keywords &= !gx_view::chars::kw::PROTECTION;
    }
}

/// The card table of one scenario.
#[derive(Default)]
pub struct ScenarioProgram {
    rows: Vec<Row>,
    /// Layer-4 parts of `static` words, by routine.
    parts: BTreeMap<u16, Part>,
    /// Parts of `effect` words, by (routine, part).
    effects: BTreeMap<(u16, u8), Part>,
    /// Subtype ids by name (`program::words::Ids`).
    ids: Ids,
    names: BTreeMap<String, usize>,
    /// Card id to row.
    bound: BTreeMap<u16, usize>,
    /// Whether any row has a layout other than normal (`Program::has_faces`),
    /// set once when the table is built.
    faced: bool,
    /// Whether any row has two or more cost-free mana abilities
    /// (`Program::has_flex_mana`), set once when the table is built.
    flex: bool,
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

/// Target `i`'s spec with its `where` words compiled into its filter (02
/// "Filter form"): one clause with the controller or owner patch, the
/// power, subtype and source atoms residual (`program::words::filter`).
fn filtered(d: &Def, i: usize, ids: &mut Ids, mutation: Mutation) -> Option<Target> {
    let mut t = words::target(*d.targets.get(i)?, mutation);
    let ws: Vec<&Where> = d
        .wheres
        .iter()
        .filter(|(at, _)| usize::from(*at) == i)
        .map(|(_, w)| w)
        .collect();
    if !ws.is_empty() {
        t.filter = words::filter(0, &ws, 0, ids, mutation);
    }
    Some(t)
}

/// A routine's `regs` byte (gx-prog `Spell::regs`): one scalar register in
/// the low nibble, and in the high nibble the set registers its text names
/// (`s0` to `s5`), so the `Resolve` frame gets its set tail (02 "Set
/// registers"; without one every set op is refused).
fn regs_of(text: Option<&str>) -> u8 {
    let sets = text
        .unwrap_or("")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|w| w.strip_prefix('s')?.parse::<u8>().ok())
        .filter(|&i| i < 6)
        .map(|i| i + 1)
        .max()
        .unwrap_or(0);
    sets << 4 | 1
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
        let mut ids = Ids::default();
        for (i, d) in defs.iter().enumerate() {
            let made = effects::with_does(d, mutation);
            let d = &made;
            let mut row = Self::row(d, i, &mut ids, mutation).map_err(|e| (i, e))?;
            row.subtypes = words::face_subtypes(d, &mut ids, mutation);
            if let Some(c) = row.statics.first() {
                p.parts.insert(c.routine, CONTROL_PART);
            }
            let (st, parts) = words::statics(d, i, row.statics.len(), &mut ids, mutation);
            row.statics.extend(st);
            p.parts.extend(parts);
            p.effects.extend(effects::parts(d, i, mutation));
            if p.names.insert(d.name.clone(), i).is_some() {
                return Err((i, format!("a second def of {:?}", d.name)));
            }
            p.rows.push(row);
        }
        // Faces name other defs: resolved once every def has a row.
        for (i, d) in defs.iter().enumerate() {
            let mut faces = Vec::new();
            for n in &d.faces {
                faces.push(p.def_of(n).ok_or((i, format!("face {n:?} has no def")))?);
            }
            if let Some(r) = p
                .rows
                .get_mut(i)
                .filter(|_| mutation != Mutation::FacesIgnored)
            {
                r.faces = faces;
            }
        }
        tokens::link(&mut p, defs, mutation)?;
        p.faced = p.rows.iter().any(|r| r.layout != 0);
        p.flex = mutation != Mutation::Mana(ManaWord::FlexCountsFirstOnly)
            && p.rows.iter().any(|r| {
                let free = |a: &&AbilityRow| a.mana && a.cost == [0; 8] && a.legs.is_empty();
                r.abilities.iter().filter(free).count() >= 2
            });
        p.ids = ids;
        Ok(p)
    }

    fn row(d: &Def, i: usize, ids: &mut Ids, mutation: Mutation) -> Result<Row, String> {
        let (power, toughness) = d.pt.unwrap_or((0, 0));
        let mut face = Face {
            types: d.types,
            supertypes: d.supertypes,
            power,
            toughness,
            keywords: d.keywords & !mutation.dropped_keywords(),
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
        let choices = d.mana_choice.count_ones() as usize;
        if d.activated.len() + usize::from(d.equip.is_some()) + choices > ABILITIES {
            return Err(format!("at most {ABILITIES} activated abilities"));
        }
        let mut abilities: Vec<AbilityRow> = d
            .activated
            .iter()
            .map(|a| ability_row(a, ids, mutation))
            .collect::<Result<_, _>>()?;
        if let Some(c) = &d.equip {
            abilities.push(equip_row(c, mutation)?);
        }
        abilities.extend(choice_rows(d.mana_choice, mutation)?);
        let targets: Vec<Target> = (0..d.targets.len())
            .filter_map(|i| filtered(d, i, ids, mutation))
            .collect();
        attach_face(&mut face, d, &targets, mutation);
        if d.triggered.len() > ABILITIES {
            return Err(format!("at most {ABILITIES} triggered abilities"));
        }
        let triggers = d
            .triggered
            .iter()
            .map(|t| trigger_row(t, ids, mutation))
            .collect::<Result<_, _>>()?;
        let statics = if d.control {
            vec![Static {
                routine: STATIC_ROUTINES
                    + u16::try_from(i * ABILITIES).map_err(|e| e.to_string())?,
                parts: 1,
                zones: 0,
            }]
        } else {
            Vec::new()
        };
        Ok(Row {
            statics,
            triggers,
            face,
            timing: if d.types & INSTANT != 0 || mutation == Mutation::SorceryAnyTime {
                Timing::Instant
            } else {
                Timing::Sorcery
            },
            cost,
            targets: if mutation == Mutation::AuraUntargeted && d.attach == 1 {
                Vec::new()
            } else {
                targets
            },
            ops: match (mutation, d.does.as_deref()) {
                // CR 707.2 broken: the copy is a blank token of no card.
                (Mutation::CopyValuesLost, Some(t)) => routine(Some(
                    &t.replace("CREATE_TOKEN_COPY r1, r0,", "CREATE_TOKEN r1, #0,"),
                ))?,
                // CR 707.10 broken: the copy op does nothing.
                (Mutation::SpellCopyLost, Some(t)) => routine(Some(
                    &t.replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
                ))?,
                (_, text) => routine(text.map(|t| words::text(t, mutation)).as_deref())?,
            },
            consts: words::pool(Vec::new(), &d.filters, ids, mutation),
            subtypes: [0; gx_prog::filter::SUBTYPE_CELLS],
            spell: d.types & (INSTANT | 1 << 13) != 0 || d.attach == 1 || d.cost.is_some(),
            x: d.x,
            modes: d.modes,
            divide: d.divide,
            abilities,
            regs: regs_of(d.does.as_deref()),
            faces: Vec::new(),
            layout: d
                .layout
                .as_deref()
                .filter(|_| mutation != Mutation::FacesIgnored)
                .map_or(0, |w| {
                    crate::dsl::LAYOUTS
                        .iter()
                        .find(|(n, _)| *n == w)
                        .map_or(0, |(_, v)| *v)
                }),
        })
    }

    /// The id of a subtype the scenario names, if any `def` names it.
    pub fn subtype_id(&self, name: &str) -> Option<u16> {
        self.ids.get(name)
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

    /// The row of face `face` of `card`: its own for face 0, else the def
    /// its `back` or `half` names; none for a face it does not have.
    fn face_row(&self, card: u16, face: u8) -> Option<usize> {
        let row = *self.bound.get(&card)?;
        match face {
            0 => Some(row),
            f => self.rows.get(row)?.faces.get(usize::from(f) - 1).copied(),
        }
    }

    fn spell_row(&self, row: usize) -> Option<Spell<'_>> {
        let r = self.rows.get(row).filter(|r| r.spell)?;
        Some(Spell {
            cost: r.cost,
            additional: [0; 8],
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts: &r.consts,
            regs: r.regs,
            routine: u16::try_from(row + 1).unwrap_or(u16::MAX),
            modes: r.modes,
            x: r.x,
            divide: r.divide,
        })
    }

    fn trigger_row(&self, row: usize, i: usize) -> Option<Trigger<'_>> {
        let t = self.rows.get(row)?.triggers.get(i)?;
        let routine = TRIGGER_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        Some(Trigger {
            on: t.on,
            seat: t.seat,
            this: t.this,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                ops: &t.ops,
                targets: &t.targets,
                consts: &t.consts,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
        })
    }

    fn ability_row(&self, row: usize, i: usize) -> Option<Ability<'_>> {
        let a = self.rows.get(row)?.abilities.get(i)?;
        let routine = ABILITY_ROUTINES + u16::try_from(row * ABILITIES + i).ok()?;
        Some(Ability {
            cost: a.cost,
            tap: a.tap,
            mana: a.mana,
            effect: Spell {
                targets: &a.targets,
                timing: a.timing,
                ops: &a.ops,
                consts: &a.consts,
                regs: a.regs,
                routine,
                ..Spell::EMPTY
            },
            costs: &a.legs,
        })
    }
}

impl Program for ScenarioProgram {
    fn face(&self, card: u16, face: u8) -> Face {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or_else(Face::default, |r| r.face)
    }
    fn layout(&self, card: u16) -> u8 {
        self.at(card).map_or(0, |r| r.layout)
    }
    fn has_faces(&self) -> bool {
        self.faced
    }
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        self.face_row(card, face)
            .and_then(|r| self.rows.get(r))
            .map_or([0; gx_prog::filter::SUBTYPE_CELLS], |r| r.subtypes)
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        self.at(card).map_or(&[], |r| r.statics.as_slice())
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (i == 0)
            .then(|| self.parts.get(&routine).copied())
            .flatten()
            .or_else(|| self.effects.get(&(routine, i)).copied())
    }
    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.spell_row(self.face_row(card, face)?)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_row(usize::from(routine).checked_sub(1)?)
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_row(self.face_row(card, face)?, usize::from(i))
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = usize::from(routine.checked_sub(ABILITY_ROUTINES)?);
        (routine < TRIGGER_ROUTINES)
            .then(|| self.ability_row(k / ABILITIES, k % ABILITIES))
            .flatten()
    }
    fn has_triggers(&self) -> bool {
        self.rows.iter().any(|r| !r.triggers.is_empty())
    }
    fn has_flex_mana(&self) -> bool {
        self.flex
    }
    fn has_landwalk(&self) -> bool {
        self.rows.iter().any(|r| r.face.landwalk != 0)
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        ["Plains", "Island", "Swamp", "Mountain", "Forest"].map(|n| self.ids.get(n).unwrap_or(0))
    }
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        self.trigger_row(self.face_row(card, face)?, usize::from(i))
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        let k = usize::from(routine.checked_sub(TRIGGER_ROUTINES)?);
        (routine < STATIC_ROUTINES)
            .then(|| self.trigger_row(k / ABILITIES, k % ABILITIES))
            .flatten()
    }
}

/// Keyword counter kinds (CR 122.1b): each keyword's scenario word
/// (`first-strike`) names counter id `KEYWORD_FROM + bit`, which layer 6
/// reads as that keyword (gx-view `chars::keyword`).
/// Under `KeywordCountersUnread` there are none: each word is then an
/// ordinary counter kind, which no layer reads.
pub fn keyword_counters(mutation: Mutation) -> impl Iterator<Item = (String, u8)> {
    let names: &[&str] = if mutation == Mutation::KeywordCountersUnread {
        &[]
    } else {
        &gx_view::chars::kw::NAMES
    };
    names.iter().zip(0u8..).map(|(n, b)| {
        (
            n.replace('_', "-"),
            gx_state::event::counter::KEYWORD_FROM.saturating_add(b),
        )
    })
}
