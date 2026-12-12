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
//! - `incubate N "NAME"`: create an Incubator token of def NAME with N +1/+1
//!   counters on it (CR 701.53a).
//!
//! `Def::cr2_tokens` ([`Cr2TokensWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_tokens`. Parsing is tooling: it
//! allocates.

use super::ability::{Activated, Aim, FilterWords, LegWord, Owner, Triggered};
use super::face::keyword;
use super::statics::{Scope, SubOp, SubStatic};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, TargetKind, Where, err};

/// One `incubate N "NAME"` word (CR 701.53a).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Incubate {
    /// How many +1/+1 counters to put on the created Incubator token.
    pub n: u16,
    /// The def whose face the created Incubator token uses.
    pub name: String,
}

/// One `token-copy-except ...` word: create a token copy of the spell's
/// target creature with copy-exception overrides (CR 707.9b).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CopyExceptWord {
    /// `colour C...`: replaces colours with this W U B R G mask.
    pub colours: Option<u8>,
    /// `pt P/T`: replaces base power and toughness.
    pub pt: Option<(i16, i16)>,
    /// `subtype NAME`: subtypes added in addition to copied ones.
    pub add_subtypes: Vec<String>,
    /// `no-cost`: removes mana cost (`mana_value = 0`).
    pub no_cost: bool,
    /// `add-type NAME`: card types added to the copied ones (bit mask).
    pub add_types: u16,
    /// `not-legendary`: the copy has no legendary supertype.
    pub not_legendary: bool,
    /// `keyword NAME`: keyword bits (`face::keyword`) the copy has in addition.
    pub keywords: u64,
    pub name: Option<String>, // `name "DEF"`: the copy's name (CR 201.2)
}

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
    /// `incubate N "NAME"`: incubate N using token def NAME (CR 701.53a).
    pub incubate: Option<Incubate>,
    /// `token-copy-except ...`: create a token copy with exceptions (CR 707.9b).
    pub copy_except: Option<CopyExceptWord>,
}

/// Card type bits (02-signature order).
const ARTIFACT: u16 = 1 << 0;
const CREATURE: u16 = 1 << 3;
const ENCHANTMENT: u16 = 1 << 5;
const LAND: u16 = 1 << 8;

/// Supertype bits (02-signature order).
const BASIC: u8 = 1 << 0;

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
    /// Keyword bits (CR 702) the token has printed, 0 for none.
    keywords: u64,
    subtypes: &'static [&'static str],
    colours: u8,
    pt: Option<(i16, i16)>,
    attach: u8,
    enchant: Option<TargetKind>,
    abilities: Vec<Activated>,
    statics: Vec<SubStatic>,
    triggers: Vec<Triggered>,
    granted: Vec<Triggered>,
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

/// One triggered ability granted to the enchanted creature: its source is the
/// creature, so its controller controls the trigger (CR 603.3a, 113.10).
fn granted_trigger(does: &str) -> Triggered {
    Triggered {
        on: "attacks".to_string(),
        this: gx_prog::spell::this::SOURCE,
        filter: None,
        does: does.to_string(),
        ..Triggered::default()
    }
}

/// A layer-6 static that grants the `k`th granted trigger of the def to the
/// object it enchants (CR 113.10, 613.1f).
fn grant_trigger(k: u8) -> SubStatic {
    SubStatic {
        op: SubOp::GrantTrigger(k),
        name: String::new(),
        scope: Scope::Attached,
        wheres: Vec::new(),
    }
}

/// A predefined Role Aura enchantment token face (CR 111.10j, k, m, n, p, q, r;
/// letter pairing is an unverified alphabetical guess).
fn role_kind(name: &str) -> Option<Kind> {
    let pump = SubStatic {
        op: SubOp::Pump(1, 1),
        name: String::new(),
        scope: Scope::Attached,
        wheres: Vec::new(),
    };
    let (statics, triggers, granted) = match name {
        // CR 111.10k (alphabetical guess): Monster Role, "+1/+1 and trample."
        "RoleMonster" => (
            vec![
                pump,
                SubStatic {
                    op: SubOp::Grant(keyword("trample").unwrap_or(0)),
                    name: "trample".to_string(),
                    scope: Scope::Attached,
                    wheres: Vec::new(),
                },
            ],
            Vec::new(),
            Vec::new(),
        ),
        // CR 111.10j (alphabetical guess): Cursed Role, "Enchanted creature is 1/1."
        "RoleCursed" => (
            vec![SubStatic {
                op: SubOp::SetPt(1, 1),
                name: String::new(),
                scope: Scope::Attached,
                wheres: Vec::new(),
            }],
            Vec::new(),
            Vec::new(),
        ),
        // CR 111.10m (alphabetical guess): Royal Role, "+1/+1 and ward {1}."
        "RoleRoyal" => (
            vec![
                pump,
                SubStatic {
                    op: SubOp::Grant(
                        keyword("ward").unwrap_or(0) | (1u64 << gx_view::chars::WARD_ARG),
                    ),
                    name: "ward".to_string(),
                    scope: Scope::Attached,
                    wheres: Vec::new(),
                },
            ],
            Vec::new(),
            Vec::new(),
        ),
        // CR 111.10n (alphabetical guess): Sorcerer Role, "+1/+1" and the
        // enchanted creature has "Whenever this creature attacks, scry 1."
        "RoleSorcerer" => (
            vec![pump, grant_trigger(0)],
            Vec::new(),
            vec![granted_trigger(
                "SCRY ctx.controller, #1, ctx.controller; SET_OP s0, s0, #0; RET",
            )],
        ),
        // CR 111.10p (alphabetical guess): Virtuous Role, "+1/+1 for each enchantment you control."
        "RoleVirtuous" => (
            vec![SubStatic {
                op: SubOp::PumpPer(1, 1, u64::from(ENCHANTMENT) | 1 << 16, 0),
                name: String::new(),
                scope: Scope::Attached,
                wheres: Vec::new(),
            }],
            Vec::new(),
            Vec::new(),
        ),
        // CR 111.10q (alphabetical guess): Wicked Role, "+1/+1" and
        // "When this token is put into a graveyard from the battlefield, each opponent loses 1 life."
        "RoleWicked" => (
            vec![pump],
            vec![Triggered {
                on: "dies".to_string(),
                batch: false,
                this: gx_prog::spell::this::SOURCE,
                filter: None,
                does: "BATCH_OPEN; FOR_EACH_SEAT r0, #1, #4; LOSE_LIFE r0, #1; NEXT #1; BATCH_CLOSE; RET"
                    .to_string(),
                aim: Default::default(),
                ..Triggered::default()
            }],
            Vec::new(),
        ),
        // CR 111.10r (alphabetical guess): Young Hero Role, the enchanted
        // creature has "Whenever this creature attacks, if its toughness is 3
        // or less, put a +1/+1 counter on it."
        "RoleYoungHero" => (
            vec![grant_trigger(0)],
            Vec::new(),
            vec![granted_trigger(
                "GET r1, ctx.self, #2; LE r2, r1, #3; JUMP_IF_NOT r2, #4; ADD_COUNTERS ctx.self, #1, #1; RET",
            )],
        ),
        _ => return None,
    };
    Some(Kind {
        types: ENCHANTMENT,
        keywords: 0,
        subtypes: &["Aura", "Role"],
        colours: 0,
        pt: None,
        attach: 1,
        enchant: Some(TargetKind::Creature),
        abilities: Vec::new(),
        statics,
        triggers,
        granted,
    })
}

/// A colourless artifact predefined token with `subtypes` and `abilities`.
fn artifact_kind(subtypes: &'static [&'static str], abilities: Vec<Activated>) -> Kind {
    Kind {
        types: ARTIFACT,
        keywords: 0,
        subtypes,
        colours: 0,
        pt: None,
        attach: 0,
        enchant: None,
        abilities,
        statics: Vec::new(),
        triggers: Vec::new(),
        granted: Vec::new(),
    }
}

/// A `{COST}, {T}, Sacrifice this token: ASM` colourless artifact predefined
/// token (Map, Lander, Mutagen); `sorcery` adds "Activate only as a sorcery".
fn sacrifice_artifact(
    subtypes: &'static [&'static str],
    cost: &str,
    does: &str,
    aim: Aim,
    sorcery: bool,
) -> Kind {
    let mut a = ability(cost, true, true, does, &[]);
    a.sorcery = sorcery;
    a.aim = aim;
    artifact_kind(subtypes, vec![a])
}

/// A sorcery-speed [`sacrifice_artifact`] token (Map, Mutagen).
fn sorcery_artifact(subtypes: &'static [&'static str], cost: &str, does: &str, aim: Aim) -> Kind {
    sacrifice_artifact(subtypes, cost, does, aim, true)
}

/// Predefined artifact tokens with a sacrifice ability (Map, Lander, Mutagen, Junk;
/// CR 111.10s, 111.10t, 111.10u, 111.10v). Map's and Mutagen's are sorcery-speed;
/// Lander's is not.
fn sacrifice_artifact_kind(name: &str) -> Option<Kind> {
    match name {
        // CR 111.10s: "{1}, {T}, Sacrifice this token: Target creature you
        // control explores. Activate only as a sorcery."
        // Explore (CR 701.44a): reveal top card of library; if land put it
        // into hand, else put a +1/+1 counter on the creature and you may put
        // the revealed card into your graveyard (reuses the raw explore ops
        // from I1084b / scenarios/701/explore-*.scn; no gx-compile routine).
        "Map" => Some(sorcery_artifact(
            &["Map"],
            "{1}",
            "TAKE_TOP s0, ctx.controller, #1; FOR_EACH_IN r1, s0, #12; REVEAL r1, #15; TEST r2, #0, r1; JUMP_IF_NOT r2, #7; MOVE r1, #1, #0; RET; ADD_COUNTERS r0, #1, #1; CHOOSE_MAY r3, ctx.controller; JUMP_IF_NOT r3, #11; MOVE r1, #3, #0; RET; ADD_COUNTERS r0, #1, #1; RET",
            Aim {
                targets: vec![TargetKind::Creature],
                wheres: vec![(0, Where::YouControl)],
                filters: vec![FilterWords {
                    types: LAND,
                    zone: gx_view::ce::part::zone_bit::LIBRARY,
                    ..FilterWords::default()
                }],
            },
        )),
        // CR 111.10u: "{2}, {T}, Sacrifice this token: Search your library for a
        // basic land card, put it onto the battlefield tapped, then shuffle."
        // No sorcery-speed restriction (unlike Map and Mutagen).
        "Lander" => Some(sacrifice_artifact(
            &["Lander"],
            "{2}",
            "LOAD r0, #1; SEARCH r0, #0, ctx.controller; FOR_EACH_IN r1, s0, #5; PUT_ONTO_BATTLEFIELD r1, ctx.controller, #1; NEXT #2; SHUFFLE ctx.controller; RET",
            Aim {
                filters: vec![FilterWords {
                    types: LAND,
                    supertypes: BASIC,
                    zone: gx_view::ce::part::zone_bit::LIBRARY,
                    ..FilterWords::default()
                }],
                ..Aim::default()
            },
            false,
        )),
        // CR 111.10t: "{T}, Sacrifice this token: Exile the top card of your
        // library. You may play that card this turn. Activate only as a
        // sorcery." (the impulse op, window "this turn").
        "Junk" => Some(sorcery_artifact(
            &["Junk"],
            "",
            "IMPULSE_EXILE ctx.controller, #1, #0; RET",
            Aim::default(),
        )),
        // CR 111.10v: "{1}, {T}, Sacrifice this token: Put a +1/+1 counter on
        // target creature. Activate only as a sorcery."
        "Mutagen" => Some(sorcery_artifact(
            &["Mutagen"],
            "{1}",
            "ADD_COUNTERS r0, #1, #1; RET",
            Aim {
                targets: vec![TargetKind::Creature],
                ..Aim::default()
            },
        )),
        _ => None,
    }
}

/// The `{T}` ability that adds one restricted `{C}`: the Powerstone mana
/// (CR 111.10h, 106.6).
fn powerstone_mana() -> Activated {
    let mut a = ability(
        "",
        true,
        false,
        "ADD_MANA ctx.controller, k0; RET",
        &["{C}"],
    );
    a.class = POWERSTONE_CLASS;
    a
}

/// The predefined token `name` (CR 111.10): Treasure, Food, Gold, Walker,
/// Clue, Blood, Powerstone, Incubator, Heartwood, Shard, Vibranium,
/// Map, Lander, Mutagen, Junk, RoleMonster, RoleCursed, RoleRoyal, RoleSorcerer,
/// RoleVirtuous, RoleWicked or RoleYoungHero.
fn kind(name: &str) -> Option<Kind> {
    role_kind(name)
        .or_else(|| sacrifice_artifact_kind(name))
        .or_else(|| artifact_with_ability(name))
        .or_else(|| face_kind(name))
}

/// The colourless artifact tokens whose one ability makes mana, gains life or
/// draws a card (CR 111.10a, b, c, f, g, h, i, w).
fn artifact_with_ability(name: &str) -> Option<Kind> {
    let draw = "DRAW ctx.controller, #1; RET";
    Some(match name {
        // CR 111.10a: "{T}, Sacrifice this token: Add one mana of any color."
        "Treasure" => artifact_kind(&["Treasure"], any_colour("", true)),
        // CR 111.10b: "{2}, {T}, Sacrifice this token: You gain 3 life."
        "Food" => artifact_kind(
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
        "Gold" => artifact_kind(&["Gold"], any_colour("", false)),
        // CR 111.10f: "{2}, Sacrifice this token: Draw a card."
        "Clue" => artifact_kind(&["Clue"], vec![ability("{2}", false, true, draw, &[])]),
        // CR 111.10g: "{1}, {T}, Discard a card, Sacrifice this token: Draw a card."
        "Blood" => {
            let mut a = ability("{1}", true, true, draw, &[]);
            a.costs.insert(0, LegWord::Discard(1, Default::default()));
            artifact_kind(&["Blood"], vec![a])
        }
        // CR 111.10h: a colourless Powerstone artifact, "{T}: Add {C}. This
        // mana can't be spent to cast a nonartifact spell."
        "Powerstone" => artifact_kind(&["Powerstone"], vec![powerstone_mana()]),
        // CR 111.10i, 701.53b: a double-faced colourless Incubator artifact
        // with "{2}: Transform this token" (no sorcery-speed restriction);
        // the def pairs it with `back "..." layout transforming` for its 0/0
        // colourless Phyrexian artifact creature back face.
        "Incubator" => artifact_kind(
            &["Incubator"],
            vec![ability(
                "{2}",
                false,
                false,
                "SET_FACE ctx.self, #0, #0; RET",
                &[],
            )],
        ),
        // CR 111.10w: a colourless Vibranium artifact with indestructible
        // and "{T}: Add {C}. This mana can't be spent to cast a nonartifact
        // spell."
        "Vibranium" => Kind {
            keywords: gx_view::chars::kw::INDESTRUCTIBLE,
            ..artifact_kind(&["Vibranium"], vec![powerstone_mana()])
        },
        _ => return None,
    })
}

/// The predefined tokens that are a creature, a coloured artifact or an
/// enchantment (CR 111.10d, e, x).
fn face_kind(name: &str) -> Option<Kind> {
    Some(match name {
        // CR 111.10d: a 2/2 black Zombie creature token named Walker.
        "Walker" => Kind {
            types: CREATURE,
            keywords: 0,
            subtypes: &["Zombie"],
            colours: BLACK,
            pt: Some((2, 2)),
            attach: 0,
            enchant: None,
            abilities: Vec::new(),
            statics: Vec::new(),
            triggers: Vec::new(),
            granted: Vec::new(),
        },
        // CR 111.10x: a red and green artifact, "{T}: Add {R} or {G}."
        "Heartwood" => Kind {
            keywords: 0,
            colours: RED | GREEN,
            ..artifact_kind(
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
            keywords: 0,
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
            triggers: Vec::new(),
            granted: Vec::new(),
        },
        _ => return None,
    })
}

/// `token-kind NAME`: the def is that predefined token's face.
fn token_kind(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let name = c.word(
        "a predefined token (Treasure, Food, Gold, Walker, Clue, Blood, Powerstone, Incubator, Heartwood, Shard, Vibranium, Map, Lander, Mutagen, Junk, RoleMonster, RoleCursed, RoleRoyal, RoleSorcerer, RoleVirtuous, RoleWicked, RoleYoungHero)",
    )?;
    let Some(k) = kind(name) else {
        return err(
            line,
            format!(
                "token-kind {name:?}: Treasure, Food, Gold, Walker, Clue, Blood, Powerstone, Incubator, Heartwood, Shard, Vibranium, Map, Lander, Mutagen, Junk, RoleMonster, RoleCursed, RoleRoyal, RoleSorcerer, RoleVirtuous, RoleWicked or RoleYoungHero"
            ),
        );
    };
    d.types |= k.types;
    d.face.keywords |= k.keywords;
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
    for t in k.triggers {
        d.triggered.push(t);
        d.last = Owner::Triggered(d.triggered.len() - 1);
    }
    d.granted_triggers.extend(k.granted);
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

/// `incubate N "NAME"`: create an Incubator token of def NAME with N +1/+1
/// counters on it (CR 701.53a).
fn incubate(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_tokens.incubate.is_some() {
        return err(line, "a def has at most one incubate word");
    }
    let raw = c.uint("an incubate count")?;
    let Ok(n) = u16::try_from(raw) else {
        return err(line, "incubate count out of range");
    };
    let name = c.string("the Incubator token's def name")?;
    d.cr2_tokens.incubate = Some(Incubate { n, name });
    Ok(())
}

/// `token-copy-except [colour C...] [pt P/T] [subtype NAME]... [no-cost]`:
/// create a token copy of the target creature with copy exceptions (CR 707.9b).
fn token_copy_except(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_tokens.copy_except.is_some() {
        return err(line, "a def has at most one token-copy-except word");
    }
    let mut ex = CopyExceptWord::default();
    while let Some(w) = c.peek_word() {
        match w {
            "colour" => {
                c.i += 1;
                ex.colours = Some(super::face::colour_words(c, "token-copy-except colour")?);
            }
            "pt" => {
                c.i += 1;
                let s = c.word("P/T")?;
                let Some((p, t)) = s
                    .split_once('/')
                    .and_then(|(p, t)| Some((p.parse().ok()?, t.parse().ok()?)))
                else {
                    return err(line, format!("token-copy-except pt {s:?}: P/T"));
                };
                ex.pt = Some((p, t));
            }
            "subtype" => {
                c.i += 1;
                if ex.add_subtypes.len() >= gx_prog::filter::SUBTYPE_CELLS {
                    return err(line, "token-copy-except: at most four added subtypes");
                }
                ex.add_subtypes.push(c.word("a subtype")?.to_string());
            }
            "add-type" => {
                c.i += 1;
                let w = c.word("a card type")?;
                let Some(i) = crate::dsl::def::TYPES.iter().position(|t| *t == w) else {
                    return err(
                        line,
                        format!("token-copy-except add-type {w:?}: a card type"),
                    );
                };
                ex.add_types |= 1 << i;
            }
            "no-cost" | "not-legendary" => {
                c.i += 1;
                ex.no_cost |= w == "no-cost";
                ex.not_legendary |= w == "not-legendary";
            }
            "keyword" => {
                c.i += 1;
                let w = c.word("a keyword")?;
                let Some(m) = super::face::keyword(w) else {
                    return err(
                        line,
                        format!("token-copy-except keyword {w:?}: a keyword name"),
                    );
                };
                ex.keywords |= m;
            }
            "name" => {
                c.i += 1;
                ex.name = Some(c.string("the name of a def")?);
            }
            _ => break,
        }
    }
    if ex == CopyExceptWord::default() {
        return err(
            line,
            "token-copy-except: at least one of colour, pt, subtype, no-cost, add-type, not-legendary, keyword or name",
        );
    }
    d.cr2_tokens.copy_except = Some(ex);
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
    Word {
        name: "incubate",
        parse: incubate,
        help: "incubate N \"NAME\": create token NAME with N +1/+1 counters (CR 701.53a)",
    },
    Word {
        name: "token-copy-except",
        parse: token_copy_except,
        help: "token-copy-except [colour C...] [pt P/T] [subtype NAME]... [no-cost] [add-type TYPE]... [not-legendary] [keyword NAME]... [name \"DEF\"]: copy target with exceptions (CR 707.9b)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `tokens` lane adds; the
/// engine maps each in `run::engine::program::cr2_tokens::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["turned-face-up", "manifests-dread"];

/// The `tokens` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let has_other = d.does.is_some()
        || !d.effects.list.is_empty()
        || d.token.is_some()
        || d.cr2_tokens.emblem.is_some()
        || d.cr2_tokens.populate;
    if d.cr2_tokens.incubate.is_some() && (has_other || d.cr2_tokens.copy_except.is_some()) {
        return err(
            line,
            "incubate writes the routine: no does, effect, token, emblem, populate or token-copy-except word",
        );
    }
    if d.cr2_tokens.copy_except.is_some() {
        if has_other {
            return err(
                line,
                "token-copy-except writes the routine: no does, effect, token, emblem or populate word",
            );
        }
        if d.targets.len() != 1 {
            return err(line, "token-copy-except: the spell takes one target");
        }
    }
    Ok(())
}
