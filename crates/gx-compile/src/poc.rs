//! `gx-compile::poc`: the front-end proof of concept's compile, a
//! [`gx_ir::poc::Card`] to the program rows the engine reads (a face with
//! its signature fields, a spell row, mana ability rows).
//!
//! Rows hold owned vectors; the caller (a `Program`) serves them by
//! reference, so the armed engine never allocates through them. A mana
//! ability's mana word is left to the caller as a [`Mana`] type index
//! (`gx-state::event::mana::word` is outside this crate's graph edge).
//!
//! **Stand-in:** the engine's `Resolve` frame has no permanent-spell branch
//! yet (CR 608.3: a resolving creature or artifact spell enters the
//! battlefield); it moves every resolved spell to its owner's graveyard.
//! Until it does, a permanent spell's routine is `MOVE ctx.self` onto the
//! battlefield (cause `Resolve`), after which the frame finds the stack
//! object gone and moves nothing.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::poc::{Card, CardType, Effect, Keyword, Target, Who};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::{Op, signature_keywords as kw};
use gx_prog::spell::{self, GENERIC, Pips, Timing};

/// Card type bits, 02-signature order.
pub mod types {
    /// Artifact.
    pub const ARTIFACT: u16 = 1;
    /// Battle.
    pub const BATTLE: u16 = 1 << 1;
    /// Creature.
    pub const CREATURE: u16 = 1 << 3;
    /// Enchantment.
    pub const ENCHANTMENT: u16 = 1 << 5;
    /// Instant.
    pub const INSTANT: u16 = 1 << 6;
    /// Land.
    pub const LAND: u16 = 1 << 8;
    /// Planeswalker.
    pub const PLANESWALKER: u16 = 1 << 11;
    /// Sorcery.
    pub const SORCERY: u16 = 1 << 13;
}

/// The battlefield's bit in a target's zone mask (`exec::zone_code` 2).
const BATTLEFIELD: u8 = 1 << 2;

/// One activated mana ability row: `{T}: Add one mana of type `adds``.
#[derive(Clone, Debug)]
pub struct ManaRow {
    /// The mana type, WUBRG C as 0 to 5 (`Pips` order).
    pub adds: u8,
    /// Its routine (`ADD_MANA ctx.controller, k0`).
    pub ops: Vec<Op>,
    /// The 605.1a mana-ability bit.
    pub mana: bool,
}

/// One card's program rows.
#[derive(Clone, Debug)]
pub struct Row {
    /// Card types (02-signature bits).
    pub types: u16,
    /// Supertypes: basic bit 0, legendary bit 1.
    pub supertypes: u8,
    /// Colours: W U B R G bits 0 to 4, multicoloured bit 6.
    pub colours: u8,
    /// The 48 keyword bits.
    pub keywords: u64,
    /// Printed power.
    pub power: i16,
    /// Printed toughness.
    pub toughness: i16,
    /// Mana value.
    pub mana_value: u8,
    /// The spell's cost in pips (WUBRG C, snow, generic).
    pub cost: Pips,
    /// Instant or sorcery speed.
    pub timing: Timing,
    /// Target specifications.
    pub targets: Vec<spell::Target>,
    /// The spell's routine; empty for a land (no spell).
    pub ops: Vec<Op>,
    /// Mana abilities, in order.
    pub abilities: Vec<ManaRow>,
}

/// A compile failure (an assembler error: a bug in this module).
#[derive(Debug)]
pub struct Error(pub String);

fn routine(text: &str) -> Result<Vec<Op>, Error> {
    let mut ops = vec![Op::ZERO; 16];
    let n = assemble(text, &mut ops).map_err(|e| Error(format!("{e:?}")))?;
    ops.truncate(n + 1);
    Ok(ops)
}

fn keyword_bit(k: Keyword) -> u64 {
    use Keyword as K;
    match k {
        K::Flying => kw::FLYING,
        K::Reach => kw::REACH,
        K::FirstStrike => kw::FIRST_STRIKE,
        K::DoubleStrike => kw::DOUBLE_STRIKE,
        K::Deathtouch => kw::DEATHTOUCH,
        K::Lifelink => kw::LIFELINK,
        K::Trample => kw::TRAMPLE,
        K::Vigilance => kw::VIGILANCE,
        K::Haste => kw::HASTE,
        K::Menace => kw::MENACE,
        K::Defender => kw::DEFENDER,
        K::Indestructible => kw::INDESTRUCTIBLE,
        K::Infect => kw::INFECT,
        K::Wither => kw::WITHER,
        K::Fear => kw::FEAR,
        K::Intimidate => kw::INTIMIDATE,
        K::Shadow => kw::SHADOW,
        K::Horsemanship => kw::HORSEMANSHIP,
        K::Skulk => kw::SKULK,
    }
}

fn target(t: Target) -> spell::Target {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let (zones, types, players) = match t {
        Target::Player => (0, 0, true),
        Target::Creature => (BATTLEFIELD, CREATURE, false),
        Target::Permanent => (BATTLEFIELD, 0, false),
        Target::Any => (BATTLEFIELD, CREATURE | PLANESWALKER | BATTLE, true),
    };
    spell::Target {
        zones,
        types,
        players,
    }
}

fn effect(e: Effect) -> String {
    let who = |w| match w {
        Who::You => "ctx.controller",
        Who::Target => "r0",
    };
    match e {
        Effect::Damage(n) => format!("DEAL_DAMAGE ctx.self, r0, #{n}"),
        Effect::Draw(w, n) => format!("DRAW {}, #{n}", who(w)),
        Effect::GainLife(w, n) => format!("GAIN_LIFE {}, #{n}", who(w)),
        Effect::LoseLife(w, n) => format!("LOSE_LIFE {}, #{n}", who(w)),
        Effect::Destroy => "DESTROY r0".into(),
    }
}

/// Compiles one lowered card.
pub fn compile(c: &Card) -> Result<Row, Error> {
    let mut t = 0u16;
    for ty in &c.types {
        t |= match ty {
            CardType::Artifact => types::ARTIFACT,
            CardType::Creature => types::CREATURE,
            CardType::Enchantment => types::ENCHANTMENT,
            CardType::Instant => types::INSTANT,
            CardType::Land => types::LAND,
            CardType::Sorcery => types::SORCERY,
        };
    }
    let mut cost: Pips = [0; 8];
    if let Some(k) = c.cost {
        cost[..6].copy_from_slice(&k.pips);
        cost[GENERIC] = k.generic;
    }
    let mut colours = 0u8;
    for (i, &p) in cost.iter().take(5).enumerate() {
        if p > 0 {
            colours |= 1 << i;
        }
    }
    if colours.count_ones() > 1 {
        colours |= 1 << 6;
    }
    let ops = if t & types::LAND != 0 {
        Vec::new()
    } else if let Some(s) = c.spell {
        routine(&format!("{}\nRET", effect(s.effect)))?
    } else {
        // The 608.3 stand-in (module doc).
        routine("MOVE ctx.self, #2, #7\nRET")?
    };
    let abilities = c
        .taps_for
        .iter()
        .map(|&m| {
            Ok(ManaRow {
                adds: m as u8,
                ops: routine("ADD_MANA ctx.controller, k0\nRET")?,
                mana: spell::mana_bit(false, true, false, false),
            })
        })
        .collect::<Result<_, Error>>()?;
    let (power, toughness) = c.pt.unwrap_or((0, 0));
    Ok(Row {
        types: t,
        supertypes: u8::from(c.basic) | u8::from(c.legendary) << 1,
        colours,
        keywords: c.keywords.iter().fold(0, |m, &k| m | keyword_bit(k)),
        power,
        toughness,
        mana_value: cost.iter().fold(0u8, |a, &p| a.saturating_add(p)),
        cost,
        timing: if t & types::INSTANT != 0 {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        targets: c
            .spell
            .and_then(|s| s.target)
            .map(target)
            .into_iter()
            .collect(),
        ops,
        abilities,
    })
}
