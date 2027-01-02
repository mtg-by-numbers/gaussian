//! `gx-compile::class`: compiling a Class enchantment's flat abilities and
//! level ranges onto per-ability minimum levels and sorcery-speed level-up
//! bars (CR 717.2a, 717.3).
//!
//! Lowering flattens a Class card's abilities in level order into
//! `Card::abilities` and records each post-level-1 level's mana cost and
//! starting ability index. Because this crate has no `gx-front` edge, callers
//! pass those descriptors as plain [`ClassBar`] values. [`compile_class`]
//! compiles the card through the same ability expansion as
//! [`crate::layout::compile`], records the minimum level of every static,
//! trigger and activated row as it is produced, and appends one sorcery-speed
//! level-up bar row (`RET` only, `(0, N)`) per level into `Row::abilities`.
//!
//! Design: [11-copy-faces.md](../../../docs/hld/11-copy-faces.md), [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::statics::StaticCond;

use crate::filter::{Refusal, Subtypes};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row, compile_with, pips};
use crate::routine;

/// Maximum levels a compiled Class enchantment may have (levels 1 to 3; the
/// engine's Class level designation is a two-bit field).
pub const MAX_LEVELS: usize = 3;

/// One Class level beyond level 1 (CR 717.2a): its level-up mana cost and the
/// index in `Card::abilities` where its abilities begin.
///
/// Callers fill this from `gx_front::lower::Lowered::levels`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassBar {
    /// Mana cost to activate this level bar.
    pub cost: ManaCost,
    /// Index of this level's first ability in `Card::abilities`.
    pub first: u16,
}

/// Per-ability Class level gates and level-up bar tags for one compiled face
/// (CR 717.2a, 717.3).
///
/// Row-aligned with `Row::statics`, `Row::triggers`, `Row::abilities`, `Row::player_rules`, `Row::repl`
/// and `Row::cost_mods`,
/// matching `Program::static_min_level`, `Program::trigger_min_level` and
/// `Program::ability_level_req`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassRows {
    /// Minimum Class level (`1..=3`) for each entry of `Row::statics`.
    pub static_min: Vec<u8>,
    /// Minimum Class level (`1..=3`) for each entry of `Row::triggers`.
    pub trigger_min: Vec<u8>,
    /// `(min, up_to)` for each entry of `Row::abilities`: level-gated
    /// abilities carry `(min, 0)` and level-up bars carry `(0, N)` with
    /// `N >= 2`.
    pub ability_req: Vec<(u8, u8)>,
    /// Minimum Class level (`1..=3`) for each entry of `Row::player_rules`.
    pub rule_min: Vec<u8>,
    /// Minimum Class level (`1..=3`) for each entry of `Row::repl`.
    pub repl_min: Vec<u8>,
    /// Minimum Class level (`1..=3`) for each entry of `Row::cost_mods`.
    pub cost_min: Vec<u8>,
}

/// The Class level (`1..=MAX_LEVELS`) owning `Card::abilities[idx]`.
fn level_of(idx: usize, bars: &[ClassBar]) -> u8 {
    let mut lvl = 1u8;
    for bar in bars {
        if idx >= usize::from(bar.first) {
            lvl = lvl.saturating_add(1);
        }
    }
    lvl
}

/// The level a Class level trigger waits for (CR 717.2a), if `ab` is one.
fn trigger_level(ab: &Ability) -> Option<u8> {
    match ab {
        Ability::Triggered {
            event: TriggerEvent::ClassLevel { level, .. },
            ..
        } => Some(*level),
        _ => None,
    }
}

/// Whether `ab` is a Class level trigger.
pub(crate) fn level_trigger(ab: &Ability) -> bool {
    trigger_level(ab).is_some()
}

/// Validates `bars` against `ability_count` and checks each bar's mana cost.
fn validate(bars: &[ClassBar], ability_count: usize) -> Result<(), Refusal> {
    if bars.is_empty() || bars.len() + 1 > MAX_LEVELS {
        return Err("engine:class levels".into());
    }
    let mut prev = 0usize;
    for bar in bars {
        let first = usize::from(bar.first);
        if first < prev || first > ability_count {
            return Err("engine:class ranges".into());
        }
        prev = first;
    }
    for bar in bars {
        if bar.cost.x > 0 {
            return Err("engine:activated X".into());
        }
        // CR 107.4e, 602.2b: flex symbols are legs; more than MAX_FLEX refuse.
        crate::mech::flex_legs(&bar.cost)?;
    }
    Ok(())
}

/// Whether `ab` compiles solely into the level-gated tables
/// (`Row::{statics, triggers, abilities, repl}`) and touches no face-wide field.
///
/// Any ability that writes to face-wide fields (`Row::{keywords, colours, mech,
/// enter, casting, ops, proto, ascend}`, or hand-scoped abilities)
/// cannot be gated by [`ClassRows`] and must be refused at Class level 2+.
pub(crate) fn level_gated_ok(ab: &Ability) -> bool {
    match ab {
        Ability::Static(s) => {
            let gives = matches!(
                s.cond,
                Some(StaticCond::TenPermanents | StaticCond::Storied)
            );
            !(gives && s.changes.is_empty())
        }
        Ability::Triggered { .. } | Ability::Activated { .. } | Ability::Replacement(_) => true,
        Ability::Keyword(_)
        | Ability::Spell(_)
        | Ability::Enter(_)
        | Ability::CostMod(_)
        | Ability::Scoped(_)
        | Ability::Casting(_)
        | Ability::Prototype { .. }
        | Ability::CantBeCountered(_)
        | Ability::CantBeCopied
        | Ability::Anchored { .. }
        | Ability::ColourIndicator(_)
        | Ability::CounterBand(_)
        | Ability::EntersPrepared
        | Ability::CanBeCommander
        | Ability::DeckCopies(_)
        | Ability::TriggersAgain(_) => false,
    }
}

/// How much `r` holds in the tables that work for the whole face, whatever its Class level or whether
/// its Case is solved: rules about a skipped step, combat checks, extra triggers, castings,
/// riders, protections, copy exceptions, entry grants and keywords.
///
/// [`level_gated_ok`] reads the ability; this reads what it became. An ability of level 2 or higher, or a
/// solved one, that adds to them would work too early (CR 717.2a, 720.3c).
pub(crate) fn face_wide(r: &Row) -> (u64, [usize; 8]) {
    let tables = [
        // The index of skipped steps does not hear a new level.
        (r.player_rules.iter())
            .filter(|p| p.what() == gx_prog::player_rule::kind::SKIP_STEP)
            .count(),
        r.combat.len(),
        r.again.len(),
        // A cost for other spells is read through the rule that names it, which has the level (CR 118.9).
        r.casting.records.iter().filter(|c| !c.given()).count(),
        r.riders.len(),
        r.protection_filters.len(),
        r.copy_excepts.len(),
        r.enter.grants.len(),
    ];
    (r.keywords, tables)
}

/// Compiles a Class enchantment `c` with its post-level-1 level descriptors
/// `bars` (level 2 at index 0, level 3 at index 1).
///
/// Expands each ability through the same pipeline as [`crate::layout::compile`],
/// records the minimum level of every static, trigger and activated row as it
/// is produced, and appends one sorcery-speed level-up bar row per entry in
/// `bars` onto `Row::abilities`. Refuses any level-2+ ability that writes
/// outside the level-gated tables (`engine:class level-gated ability`).
pub fn compile_class(c: &Card, bars: &[ClassBar], st: &Subtypes) -> Result<Row, Refusal> {
    validate(bars, c.abilities.len())?;
    for (idx, ab) in c.abilities.iter().enumerate() {
        // CR 717.2a: a cost change has its level (`ClassRows::cost_min`).
        let ok = level_gated_ok(ab) || matches!(ab, Ability::CostMod(_));
        if level_of(idx, bars) >= 2 && !ok {
            return Err("engine:class level-gated ability".into());
        }
        // CR 717.2a: "becomes level N" sits in level N's own list.
        if trigger_level(ab).is_some_and(|n| n != level_of(idx, bars)) {
            return Err("engine:class level trigger".into());
        }
    }
    let mut class = ClassRows::default();
    let (mut gated_ascend, mut escaped) = (false, false);
    let mut wide = face_wide(&Row::default());
    let mut row = compile_with(c, st, &mut |idx, s0, t0, a0, r| {
        let lvl = level_of(idx, bars);
        let before = core::mem::replace(&mut wide, face_wide(r));
        escaped |= lvl >= 2 && wide != before;
        if lvl >= 2
            && r.statics
                .get(s0..)
                .is_some_and(|s| s.iter().any(|x| x.ascend))
        {
            gated_ascend = true;
        }
        for _ in s0..r.statics.len() {
            class.static_min.push(lvl);
        }
        for _ in t0..r.triggers.len() {
            class.trigger_min.push(lvl);
        }
        for _ in a0..r.abilities.len() {
            class.ability_req.push((lvl, 0));
        }
        class.rule_min.resize(r.player_rules.len(), lvl);
        class.repl_min.resize(r.repl.len(), lvl);
        class.cost_min.resize(r.cost_mods.mods.len(), lvl);
    })?;
    if gated_ascend || escaped {
        return Err("engine:class level-gated ability".into());
    }
    let ret = routine::assemble_text("RET")?;
    for (i, bar) in bars.iter().enumerate() {
        if row.abilities.len() == MAX_ABILITIES {
            return Err("engine:ability count".into());
        }
        let up_to = u8::try_from(i + 2).map_err(|_| "engine:class levels")?;
        let level = AbilityRow {
            cost: pips(&bar.cost),
            // CR 107.4e, 107.4f, 602.2b: each symbol is announced, as any ability's.
            legs: crate::mech::flex_legs(&bar.cost)?,
            ops: ret.clone(),
            regs: 1,
            sorcery: true,
            sort: gx_prog::spell::ability_sort::CLASS_LEVEL,
            ..AbilityRow::default()
        };
        // CR 717.2a: a level ability is the Class's own, whatever it gives others.
        crate::layout::granted::add_own(&mut row, level);
        class.ability_req.push((0, up_to));
        row.identity |= bar.cost.colour_mask();
    }
    row.class = Some(class);
    Ok(row)
}
