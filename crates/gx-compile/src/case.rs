//! `gx-compile::case`: compiling a Case enchantment's flat abilities onto the
//! to-solve trigger and the solved-only gates (CR 720.3a, 720.3c).
//!
//! Lowering flattens a Case card's abilities as the ordinary ones, the
//! to-solve trigger, then the solved abilities, and records where the last
//! two start. Because this crate has no `gx-front` edge, callers pass those
//! marks as a plain [`CaseBar`]. [`compile_case`] compiles the card through the
//! same ability expansion as [`crate::layout::compile`] and records, for every
//! static, trigger and activated row as it is produced, whether it functions
//! only while the Case is solved, and which trigger is the to-solve trigger.
//! The rows travel beside the [`Row`] in [`CaseRows`].
//!
//! Design: [02-ir-program-filters.md](../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../docs/hld/00-overview.md#module-map).

use gx_ir::card::Card;

use crate::class::{face_wide, level_gated_ok};
use crate::filter::{Refusal, Subtypes};
use crate::layout::{Row, compile_with};

/// A trigger with no Case gate.
pub const GATE_NONE: u8 = 0;
/// A trigger that functions only while the Case is solved (CR 720.3c).
pub const GATE_SOLVED: u8 = 1;
/// The to-solve trigger: functions only while unsolved (CR 720.3a).
pub const GATE_TO_SOLVE: u8 = 2;

/// Where a Case's gated abilities sit in `Card::abilities` (CR 720.3a,
/// 720.3c).
///
/// Callers fill this from `gx_front::lower::Lowered::case`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaseBar {
    /// Index of the to-solve trigger.
    pub to_solve: u16,
    /// Index of the first solved-only ability.
    pub solved_first: u16,
}

/// Per-ability Case gates for one compiled face (CR 720.3a, 720.3c).
///
/// Row-aligned with `Row::statics`, `Row::triggers` and `Row::abilities`,
/// matching `Program::static_requires_solved`, `Program::trigger_case_gate`
/// and `Program::ability_requires_solved`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaseRows {
    /// Whether each entry of `Row::statics` works only while solved.
    pub static_solved: Vec<bool>,
    /// The gate ([`GATE_NONE`], [`GATE_SOLVED`], [`GATE_TO_SOLVE`]) of each
    /// entry of `Row::triggers`.
    pub trigger_gate: Vec<u8>,
    /// Whether each entry of `Row::abilities` works only while solved.
    pub ability_solved: Vec<bool>,
    /// Whether each entry of `Row::player_rules` works only while solved.
    pub rule_solved: Vec<bool>,
    /// Whether each entry of `Row::repl` works only while solved.
    pub repl_solved: Vec<bool>,
    /// The `Row::triggers` index of the to-solve trigger, whose resolution
    /// solves the Case (CR 720.3a).
    pub solve_trigger: Option<u8>,
}

/// Compiles a Case enchantment `c` with the marks `m`.
///
/// Expands each ability through the same pipeline as [`crate::layout::compile`]
/// and records the gates of the rows it produces. Refuses a solved ability that
/// writes outside the per-ability tables (`engine:case solved ability`) and a
/// to-solve ability that is not exactly one trigger (`engine:case to-solve
/// trigger`).
pub fn compile_case(c: &Card, m: CaseBar, st: &Subtypes) -> Result<(Row, CaseRows), Refusal> {
    let (solve, first) = (usize::from(m.to_solve), usize::from(m.solved_first));
    if solve >= first || first > c.abilities.len() {
        return Err("engine:case ranges".into());
    }
    for ab in c.abilities.iter().skip(first) {
        if !level_gated_ok(ab) {
            return Err("engine:case solved ability".into());
        }
    }
    let mut rows = CaseRows::default();
    let mut bad_solve = false;
    let (mut gated_ascend, mut escaped) = (false, false);
    let mut wide = face_wide(&Row::default());
    let mut costs = 0;
    let row = compile_with(c, st, &mut |idx, s0, t0, a0, r| {
        let solved = idx >= first;
        let before = core::mem::replace(&mut wide, face_wide(r));
        // A cost change has a Class level, not whether a Case is solved.
        escaped |= solved && (wide != before || r.cost_mods.mods.len() != costs);
        costs = r.cost_mods.mods.len();
        if solved
            && r.statics
                .get(s0..)
                .is_some_and(|s| s.iter().any(|x| x.ascend))
        {
            gated_ascend = true;
        }
        for _ in s0..r.statics.len() {
            rows.static_solved.push(solved);
        }
        let gate = match idx {
            i if i == solve => GATE_TO_SOLVE,
            _ if solved => GATE_SOLVED,
            _ => GATE_NONE,
        };
        for _ in t0..r.triggers.len() {
            rows.trigger_gate.push(gate);
        }
        for _ in a0..r.abilities.len() {
            rows.ability_solved.push(solved);
        }
        rows.rule_solved.resize(r.player_rules.len(), solved);
        rows.repl_solved.resize(r.repl.len(), solved);
        if idx == solve {
            let made = r.triggers.len() - t0;
            match u8::try_from(t0) {
                Ok(t) if made == 1 && r.statics.len() == s0 && r.abilities.len() == a0 => {
                    rows.solve_trigger = Some(t);
                }
                _ => bad_solve = true,
            }
        }
    })?;
    if bad_solve || rows.solve_trigger.is_none() {
        return Err("engine:case to-solve trigger".into());
    }
    if gated_ascend || escaped {
        return Err("engine:case solved ability".into());
    }
    Ok((row, rows))
}
