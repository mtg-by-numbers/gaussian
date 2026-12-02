//! `gx-scenario::dsl::words::cr2_tokens`: the `tokens` lane's card-table words
//! (CR 111.10, 114.1, 114.2).
//!
//! - `token-kind NAME`: the def is the face of the predefined token NAME
//!   (CR 111.10): its types, subtypes, colours, power and toughness and
//!   abilities are the ones the definition lists ([`kind`]). A spell then
//!   creates it with the `token` word.
//! - `emblem "NAME"`: the spell's controller gets an emblem, a new object
//!   in the command zone made from the def NAME (CR 114.1, 114.2).
//! - `populate`: the spell targets a creature you control and creates a
//!   token that is a copy of it (CR 701.36a).
//! - `emblem-face`: the def is an emblem's face: it has no card types, so
//!   it is neither a card nor a permanent (CR 114.3, 114.5).
//!
//! `Def::cr2_tokens` ([`Cr2TokensWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_tokens`. Parsing is tooling: it
//! allocates.

use super::ability::{Activated, LegWord, Owner};
use super::face::keyword;
use super::statics::{Scope, SubOp, SubStatic};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, TargetKind, err};

/// What the `tokens` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2TokensWords {
    /// `token-kind NAME`: the predefined token this def is the face of.
    pub kind: Option<String>,
    /// `emblem "NAME"`: the def whose face the spell's emblem has.
    pub emblem: Option<String>,
    /// `emblem-face`: the def is an emblem's face (no card types).
    pub emblem_face: bool,
    /// `populate`: the spell populates (CR 701.36).
    pub populate: bool,
}

/// Card type bits (02-signature order).
const ARTIFACT: u16 = 1 << 0;
const CREATURE: u16 = 1 << 3;
const ENCHANTMENT: u16 = 1 << 5;

/// Colour bits, W U B R G at 0 to 4.
const BLACK: u8 = 1 << 2;
const RED: u8 = 1 << 3;
const GREEN: u8 = 1 << 4;

/// Spending restriction class for mana that can't be spent to cast a
/// nonartifact spell: spell use Artifact (3) in bits 3-5, ability use Any (1)
/// in bits 0-2 (`gx_ir::mana::ManaMore::class`, CR 111.10h, 106.6).
const POWERSTONE_CLASS: u8 = (3 << 3) | 1;

/// A predefined token's definition (CR 111.10a to 111.10x): what a def of
/// that kind is.
struct Kind {
    types: u16,
    subtypes: &'static [&'static str],
    colours: u8,
    pt: Option<(i16, i16)>,
    attach: u8,
    enchant: Option<TargetKind>,
    abilities: Vec<Activated>,
    statics: Vec<SubStatic>,
}

/// `{COST}, [{T},] [extra]: ASM` as an activated ability, the mana words
/// of its `ADD_MANA` ops in `adds`.
fn ability(cost: &str, tap: bool, sacrifice: bool, does: &str, adds: &[&str]) -> Activated {
    Activated {
        cost: cost.to_string(),
        tap,
        does: does.to_string(),
        adds: adds.iter().map(|s| (*s).to_string()).collect(),
        costs: if sacrifice {
            vec![LegWord::SacrificeThis]
        } else {
            Vec::new()
        },
        ..Activated::default()
    }
}

/// One mana ability per colour of "one mana of any color" (CR 111.10a): a
/// `k0` constant of that colour, since an ability adds a fixed word.
fn any_colour(cost: &str, tap: bool) -> Vec<Activated> {
    ["{W}", "{U}", "{B}", "{R}", "{G}"]
        .iter()
        .map(|m| ability(cost, tap, true, "ADD_MANA ctx.controller, k0; RET", &[m]))
        .collect()
}

/// A predefined Role Aura enchantment token face (CR 111.10j, 111.10k).
fn role_kind(name: &str) -> Option<Kind> {
    let statics = match name {
        // CR 111.10k (alphabetical guess): Monster Role Aura enchantment token,
        // "Enchant creature" and "Enchanted creature gets +1/+1 and has trample."
        "RoleMonster" => vec![
            SubStatic {
                op: SubOp::Pump(1, 1),
                name: String::new(),
                scope: Scope::Attached,
            },
            SubStatic {
                op: SubOp::Grant(keyword("trample").unwrap_or(0)),
                name: "trample".to_string(),
                scope: Scope::Attached,
            },
        ],
        // CR 111.10j (alphabetical guess): Cursed Role Aura enchantment token,
        // "Enchant creature" and "Enchanted creature is 1/1."
        "RoleCursed" => vec![SubStatic {
            op: SubOp::SetPt(1, 1),
            name: String::new(),
            scope: Scope::Attached,
        }],
        _ => return None,
    };
    Some(Kind {
        types: ENCHANTMENT,
        subtypes: &["Aura", "Role"],
        colours: 0,
        pt: None,
        attach: 1,
        enchant: Some(TargetKind::Creature),
        abilities: Vec::new(),
        statics,
    })
}

/// The predefined token `name` (CR 111.10): Treasure, Food, Gold, Walker,
/// Clue, Blood, Powerstone, Heartwood, Shard, Vibranium, RoleMonster or
/// RoleCursed. The others (Incubator, the remaining Roles, Map, Junk, Lander,
/// Mutagen) are not yet built in the scenario card table.
fn kind(name: &str) -> Option<Kind> {
    if let Some(r) = role_kind(name) {
        return Some(r);
    }
    let draw = "DRAW ctx.controller, #1; RET";
    let powerstone_mana = || {
        let mut a = ability(
            "",
            true,
            false,
            "ADD_MANA ctx.controller, k0; RET",
            &["{C}"],
        );
        a.class = POWERSTONE_CLASS;
        a
    };
    let artifact = |subtypes: &'static [&'static str], abilities| Kind {
        types: ARTIFACT,
        subtypes,
        colours: 0,
        pt: None,
        attach: 0,
        enchant: None,
        abilities,
        statics: Vec::new(),
    };
    Some(match name {
        // CR 111.10a: "{T}, Sacrifice this token: Add one mana of any color."
        "Treasure" => artifact(&["Treasure"], any_colour("", true)),
        // CR 111.10b: "{2}, {T}, Sacrifice this token: You gain 3 life."
        "Food" => artifact(
            &["Food"],
            vec![ability(
                "{2}",
                true,
                true,
                "GAIN_LIFE ctx.controller, #3; RET",
                &[],
            )],
        ),
        // CR 111.10c: "Sacrifice this token: Add one mana of any color."
        "Gold" => artifact(&["Gold"], any_colour("", false)),
        // CR 111.10d: a 2/2 black Zombie creature token named Walker.
        "Walker" => Kind {
            types: CREATURE,
            subtypes: &["Zombie"],
            colours: BLACK,
            pt: Some((2, 2)),
            attach: 0,
            enchant: None,
            abilities: Vec::new(),
            statics: Vec::new(),
        },
        // CR 111.10f: "{2}, Sacrifice this token: Draw a card."
        "Clue" => artifact(&["Clue"], vec![ability("{2}", false, true, draw, &[])]),
        // CR 111.10g: "{1}, {T}, Discard a card, Sacrifice this token: Draw a card."
        "Blood" => {
            let mut a = ability("{1}", true, true, draw, &[]);
            a.costs.insert(0, LegWord::Discard(1, Default::default()));
            artifact(&["Blood"], vec![a])
        }
        // CR 111.10h: a colourless Powerstone artifact, "{T}: Add {C}. This
        // mana can't be spent to cast a nonartifact spell."
        "Powerstone" => artifact(&["Powerstone"], vec![powerstone_mana()]),
        // Colourless Vibranium artifact with the same restricted mana ability.
        "Vibranium" => artifact(&["Vibranium"], vec![powerstone_mana()]),
        // CR 111.10x: a red and green artifact, "{T}: Add {R} or {G}."
        "Heartwood" => Kind {
            colours: RED | GREEN,
            ..artifact(
                &["Heartwood"],
                vec![
                    ability(
                        "",
                        true,
                        false,
                        "ADD_MANA ctx.controller, k0; RET",
                        &["{R}"],
                    ),
                    ability(
                        "",
                        true,
                        false,
                        "ADD_MANA ctx.controller, k0; RET",
                        &["{G}"],
                    ),
                ],
            )
        },
        // CR 111.10e: a colourless Shard enchantment, "{2}, Sacrifice this
        // token: Scry 1, then draw a card."
        "Shard" => Kind {
            types: ENCHANTMENT,
            subtypes: &["Shard"],
            colours: 0,
            pt: None,
            attach: 0,
            enchant: None,
            abilities: vec![ability(
                "{2}",
                false,
                true,
                "SCRY ctx.controller, #1, ctx.controller; SET_OP s0, s0, #0; DRAW ctx.controller, #1; RET",
                &[],
            )],
            statics: Vec::new(),
        },
        _ => return None,
    })
}

/// `token-kind NAME`: the def is that predefined token's face.
fn token_kind(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let name = c.word(
        "a predefined token (Treasure, Food, Gold, Walker, Clue, Blood, Powerstone, Heartwood, Shard, Vibranium, RoleMonster, RoleCursed)",
    )?;
    let Some(k) = kind(name) else {
        return err(
            line,
            format!(
                "token-kind {name:?}: Treasure, Food, Gold, Walker, Clue, Blood, Powerstone, Heartwood, Shard, Vibranium, RoleMonster or RoleCursed"
            ),
        );
    };
    d.types |= k.types;
    d.face.colours |= k.colours;
    if k.pt.is_some() {
        d.pt = k.pt;
    }
    if k.attach != 0 {
        d.attach.kind = k.attach;
    }
    if let Some(t) = k.enchant {
        d.targets.push(t);
    }
    for s in k.subtypes {
        d.statics.subtypes.push((*s).to_string());
    }
    d.statics.list.extend(k.statics);
    for a in k.abilities {
        d.activated.push(a);
        d.last = Owner::Activated(d.activated.len() - 1);
    }
    d.cr2_tokens.kind = Some(name.to_string());
    Ok(())
}

/// `emblem "NAME"`: the spell gives its controller an emblem of def NAME.
fn emblem(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_tokens.emblem = Some(c.string("the emblem's def name")?);
    Ok(())
}

/// `emblem-face`: the def is an emblem's face.
fn emblem_face(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    // A def needs a type to parse; the engine's row drops it (CR 114.3).
    d.types |= ARTIFACT;
    d.cr2_tokens.emblem_face = true;
    Ok(())
}

/// `populate`: "create a token that's a copy of a creature token you
/// control" (CR 701.36a), as one target and a `CREATE_TOKEN_COPY`.
fn populate(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if !d.targets.is_empty() || d.does.is_some() {
        return err(c.line, "populate: the spell has no other target or effect");
    }
    d.targets.push(crate::dsl::TargetKind::Creature);
    d.wheres.push((0, crate::dsl::Where::YouControl));
    d.does = Some("CREATE_TOKEN_COPY r1, r0, ctx.controller; RET".to_owned());
    d.cr2_tokens.populate = true;
    Ok(())
}

/// The `tokens` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "token-kind",
        parse: token_kind,
        help: "token-kind NAME: the def is a predefined token (CR 111.10)",
    },
    Word {
        name: "emblem",
        parse: emblem,
        help: "emblem \"NAME\": the spell gives its controller an emblem of def NAME (CR 114.1)",
    },
    Word {
        name: "populate",
        parse: populate,
        help: "populate: copy a creature you control as a token (CR 701.36a)",
    },
    Word {
        name: "emblem-face",
        parse: emblem_face,
        help: "emblem-face: the def is an emblem's face, with no card types (CR 114.3)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `tokens` lane adds; the
/// engine maps each in `run::engine::program::cr2_tokens::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["turned-face-up", "manifests-dread"];

/// The `tokens` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
