//! `gx-scenario::dsl::words::cr2_combat`: the `combat` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_combat` ([`Cr2CombatWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_combat`.

use super::{Def, Problem, Word};
use crate::dsl::{Cur, Scope, err};

/// A rules effect on combat (CR 613.11): what its objects can't do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restriction {
    /// `cant-attack`: can't attack (CR 508.1c).
    Attack,
    /// `cant-block`: can't block (CR 509.1b).
    Block,
    /// `must-attack`: attacks each combat if able (CR 508.1d).
    MustAttack,
}

/// One `cant-attack SCOPE` or `cant-block SCOPE` static.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cant {
    pub what: Restriction,
    pub scope: Scope,
}

/// What the `combat` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2CombatWords {
    /// `cant-attack SCOPE`, `cant-block SCOPE`: its rules effects (CR 613.11).
    pub cant: Vec<Cant>,
    /// `goad`: its spell goads its target until its controller's next turn
    /// (CR 701.15a).
    pub goad: bool,
}

/// A rules effect's scope word.
fn scope(c: &mut Cur<'_>) -> Result<Scope, Problem> {
    let line = c.line;
    Ok(
        match c.word("a scope (this, attached, yours, others-yours, opponents, all)")? {
            "self" | "this" => Scope::This,
            "creatures" | "all" => Scope::Creatures,
            "your-creatures" | "yours" => Scope::YourCreatures,
            "other-creatures" => Scope::OtherCreatures,
            "attached" => Scope::Attached,
            "others-yours" => Scope::OthersYours,
            "opponents" => Scope::Opponents,
            w => return err(line, format!("cant scope {w:?}")),
        },
    )
}

fn cant_attack(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = scope(c)?;
    d.cr2_combat.cant.push(Cant {
        what: Restriction::Attack,
        scope,
    });
    Ok(())
}

fn cant_block(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = scope(c)?;
    d.cr2_combat.cant.push(Cant {
        what: Restriction::Block,
        scope,
    });
    Ok(())
}

fn must_attack(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = scope(c)?;
    d.cr2_combat.cant.push(Cant {
        what: Restriction::MustAttack,
        scope,
    });
    Ok(())
}

fn goad(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_combat.goad = true;
    Ok(())
}

/// The `combat` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "must-attack",
        parse: must_attack,
        help: "must-attack SCOPE: creatures in scope attack each combat if able (CR 508.1d, 613.11)",
    },
    Word {
        name: "goad",
        parse: goad,
        help: "goad: the spell's target creature is goaded until your next turn (CR 701.15a)",
    },
    Word {
        name: "cant-attack",
        parse: cant_attack,
        help: "cant-attack SCOPE: creatures in scope can't attack (CR 508.1c, 613.11)",
    },
    Word {
        name: "cant-block",
        parse: cant_block,
        help: "cant-block SCOPE: creatures in scope can't block (CR 509.1b, 613.11)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `combat` lane adds; the
/// engine maps each in `run::engine::program::cr2_combat::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[
    "attacks",
    "attacks-you",
    "blocks",
    "blocks-you",
    "combat-damage",
];

/// The `combat` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.cr2_combat.cant.len() > 4 {
        return err(line, "a def has at most 4 cant-attack and cant-block words");
    }
    Ok(())
}
