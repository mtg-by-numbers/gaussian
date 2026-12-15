//! `gx-scenario::dsl::words::cr2_combat`: the `combat` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_combat` ([`Cr2CombatWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_combat`.

use super::ability::{FilterWords, filter_words};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, Scope, Tok, err, is_mana};
use gx_prog::combat::{Kind as CheckKind, Scope as CheckScope, flags};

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
    /// `unless-controls-power N`: the static is lifted while its controller
    /// controls another creature with power `N` or greater; 0 for none
    /// (CR 508.1c, 509.1b).
    pub unless_power: u8,
}

/// One combat requirement or cost word (`must-block`, `must-be-blocked`,
/// `lure`, `attack-cost`, `block-cost`; CR 508.1g-508.1j, 509.1c-509.1f).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatCheckWord {
    pub kind: CheckKind,
    pub scope: CheckScope,
    /// Its game-state condition (`gx_prog::combat::flags`): 0 for none, else
    /// `while-untapped` or `while-attacking` (CR 611.3a).
    pub flags: u8,
    pub pips: Option<String>,
    /// `cant-be-blocked-by "FILTER"`: the blockers that may not block (CR
    /// 509.1b); `None` for every other check.
    pub by: Option<FilterWords>,
    /// `cant-be-blocked-by ... who "FILTER"`: which attackers of the scope it
    /// covers; `None` for every attacker in it.
    pub who: Option<FilterWords>,
}

/// What the `combat` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2CombatWords {
    /// `cant-attack SCOPE`, `cant-block SCOPE`: its rules effects (CR 613.11).
    pub cant: Vec<Cant>,
    /// `goad`: its spell goads its target until its controller's next turn
    /// (CR 701.15a).
    pub goad: bool,
    /// `unblockable`: its spell or ability makes its target creature unable
    /// to be blocked until end of turn (CR 509.1b, 611.2a). With an
    /// activated ability, the effect is the first one's.
    pub unblockable: bool,
    /// Block requirements and attack/block costs compiled into `Program::combat_checks`.
    pub checks: Vec<CombatCheckWord>,
    /// `if-had-counters`: gates the def's triggered abilities on the object
    /// their leaving event names having had a counter as it last existed,
    /// tested when the event occurs (CR 603.10a, 603.4).
    pub had_counters: bool,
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
        unless_power: 0,
    });
    Ok(())
}

fn cant_block(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = scope(c)?;
    d.cr2_combat.cant.push(Cant {
        what: Restriction::Block,
        scope,
        unless_power: 0,
    });
    Ok(())
}

fn must_attack(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = scope(c)?;
    d.cr2_combat.cant.push(Cant {
        what: Restriction::MustAttack,
        scope,
        unless_power: 0,
    });
    Ok(())
}

/// `unless-controls-power N`: the preceding `cant-attack`/`cant-block` on the
/// source itself is lifted while its controller controls another creature with
/// power `N` or greater (CR 508.1c, 509.1b, 613.4c).
fn unless_controls_power(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a power")?;
    let Ok(n) = u8::try_from(n) else {
        return err(line, format!("unless-controls-power {n}: at most 255"));
    };
    if n == 0 {
        return err(line, "unless-controls-power 0 lifts nothing (1 to 255)");
    }
    let Some(cant) = d.cr2_combat.cant.last_mut() else {
        return err(
            line,
            "unless-controls-power must follow a cant-attack or cant-block word",
        );
    };
    if cant.what == Restriction::MustAttack {
        return err(
            line,
            "unless-controls-power must follow a cant-attack or cant-block word",
        );
    }
    if cant.scope != Scope::This {
        return err(
            line,
            "unless-controls-power applies only to a cant-attack or cant-block on this/self",
        );
    }
    cant.unless_power = n;
    Ok(())
}

fn goad(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_combat.goad = true;
    Ok(())
}

fn unblockable(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_combat.unblockable = true;
    Ok(())
}

/// Parses a combat-check scope word.
fn check_scope_word(w: &str) -> Option<CheckScope> {
    Some(match w {
        "self" | "this" => CheckScope::SelfOnly,
        "attached" => CheckScope::Attached,
        "your-creatures" | "yours" => CheckScope::YourCreatures,
        "opponents" => CheckScope::OpponentsCreatures,
        "creatures" | "all" => CheckScope::AllCreatures,
        "attacking-you" => CheckScope::AttackingYou,
        "attacking-you-or-yours" => CheckScope::AttackingYouOrYours,
        "blocking-this" => CheckScope::BlockingThis,
        "blocking-yours" => CheckScope::BlockingYours,
        _ => return None,
    })
}

fn check_scope(c: &mut Cur<'_>) -> Result<CheckScope, Problem> {
    let line = c.line;
    let w =
        c.word("a combat scope (self, attached, yours, opponents, all, attacking-you-or-yours)")?;
    check_scope_word(w).ok_or_else(|| Problem {
        line,
        msg: format!("combat check scope {w:?}"),
    })
}

/// The game-state condition a tax word takes: "as long as this is untapped"
/// or "as long as this is attacking" (CR 110.5, 506.4, 611.3a).
fn check_cond_word(w: &str) -> Option<u8> {
    Some(match w {
        "while-untapped" => flags::SOURCE_UNTAPPED,
        "while-attacking" => flags::SOURCE_ATTACKING,
        _ => return None,
    })
}

/// The scope and condition words after a tax's mana cost, in any order: a
/// scope (`attacking-you-or-yours`, `all`, ...) and at most one condition
/// (`CR 611.3a`). Anything else is the next def word.
fn optional_check_tail(c: &mut Cur<'_>) -> (CheckScope, u8) {
    let mut scope = CheckScope::SelfOnly;
    let mut cond = 0u8;
    while let Some(Tok::Word(w)) = c.toks.get(c.i) {
        if let Some(s) = check_scope_word(w) {
            scope = s;
        } else if let Some(f) = check_cond_word(w) {
            cond = f;
        } else {
            break;
        }
        c.i += 1;
    }
    (scope, cond)
}

fn mana_str(c: &mut Cur<'_>, what: &str) -> Result<String, Problem> {
    let line = c.line;
    let m = c.string(what)?;
    if !is_mana(&m) {
        return err(line, format!("{what}: bad mana {m:?}"));
    }
    Ok(m)
}

fn must_block(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = check_scope(c)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::BlockRequire,
        scope,
        flags: 0,
        pips: None,
        by: None,
        who: None,
    });
    Ok(())
}

fn must_be_blocked(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = check_scope(c)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::BeBlockedRequire,
        scope,
        flags: 0,
        pips: None,
        by: None,
        who: None,
    });
    Ok(())
}

fn lure(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let scope = check_scope(c)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::LureRequire,
        scope,
        flags: 0,
        pips: None,
        by: None,
        who: None,
    });
    Ok(())
}

fn attack_cost(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let pips = mana_str(c, "an attack mana cost")?;
    let (scope, flags) = optional_check_tail(c);
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::AttackCost,
        scope,
        flags,
        pips: Some(pips),
        by: None,
        who: None,
    });
    Ok(())
}

fn block_cost(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let pips = mana_str(c, "a block mana cost")?;
    let (scope, flags) = optional_check_tail(c);
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::BlockCost,
        scope,
        flags,
        pips: Some(pips),
        by: None,
        who: None,
    });
    Ok(())
}

/// The scopes a `cant-be-blocked-by` word takes: the source itself, the
/// object it is attached to, the creatures its controller controls, or every
/// creature (CR 509.1b).
fn blocked_by_scope(w: &str) -> Option<CheckScope> {
    Some(match w {
        "self" | "this" => CheckScope::SelfOnly,
        "attached" => CheckScope::Attached,
        "your-creatures" | "yours" => CheckScope::YourCreatures,
        "creatures" | "all" => CheckScope::AllCreatures,
        _ => return None,
    })
}

/// The `[SCOPE] [who "FILTER"]` tail of a blocker rule word: its scope and
/// which creatures of a scope over others it covers (CR 509.1b).
fn scope_and_who(c: &mut Cur<'_>, line: u32) -> Result<(CheckScope, Option<FilterWords>), Problem> {
    let mut scope = CheckScope::SelfOnly;
    let mut who = None;
    while let Some(Tok::Word(w)) = c.toks.get(c.i) {
        let w = w.as_str();
        if let Some(s) = blocked_by_scope(w) {
            scope = s;
            c.i += 1;
        } else if w == "who" {
            c.i += 1;
            who = Some(filter_words(line, &c.string("an attacker filter")?)?);
        } else {
            break;
        }
    }
    if who.is_some() && matches!(scope, CheckScope::SelfOnly | CheckScope::Attached) {
        return err(line, "who needs a scope over others (your-creatures, all)");
    }
    Ok((scope, who))
}

/// `cant-be-blocked-by "FILTER" [SCOPE] [who "FILTER"]`: the objects in
/// scope can't be blocked by blockers that pass the filter (CR 509.1b), the
/// source itself by default; `who` narrows which creatures of a scope over
/// others it covers.
fn cant_be_blocked_by(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let by = filter_words(line, &c.string("a blocker filter")?)?;
    let (scope, who) = scope_and_who(c, line)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::CantBeBlockedBy,
        scope,
        flags: 0,
        pips: None,
        by: Some(by),
        who,
    });
    Ok(())
}

/// `max-blockers N [SCOPE] [who "FILTER"]`: the objects in scope can't be
/// blocked by more than `N` creatures (CR 509.1b), the source itself by
/// default. The count rides in the word's `pips` as its decimal text.
fn max_blockers(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a blocker limit")?;
    if !(1..=255).contains(&n) {
        return err(line, format!("max-blockers {n}: 1 to 255"));
    }
    let (scope, who) = scope_and_who(c, line)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::MaxBlockers,
        scope,
        flags: 0,
        pips: Some(n.to_string()),
        by: None,
        who,
    });
    Ok(())
}

/// `block-extra N [SCOPE] [who "FILTER"]`: the creatures in scope can block `N`
/// additional creatures (CR 509.1a), the source itself by default. The count
/// rides in the word's `pips` as its decimal text.
fn block_extra(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("an additional block count")?;
    if !(1..=255).contains(&n) {
        return err(line, format!("block-extra {n}: 1 to 255"));
    }
    let (scope, who) = scope_and_who(c, line)?;
    d.cr2_combat.checks.push(CombatCheckWord {
        kind: CheckKind::BlockExtra,
        scope,
        flags: 0,
        pips: Some(n.to_string()),
        by: None,
        who,
    });
    Ok(())
}

/// `combat-check cant-attack-you [SCOPE] [or-planeswalkers] [who "FILTER"]` and
/// `combat-check cant-attack-unless "FILTER" [SCOPE] [who "FILTER"]`: the
/// creatures in scope (that pass `who`) can't attack the source's controller,
/// and with `or-planeswalkers` the planeswalkers they control; or can't attack
/// a defender who controls no permanent that passes the first filter (CR
/// 508.1c, 802.3a).
fn combat_check(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let kw = c.word("cant-attack-you or cant-attack-unless")?;
    let (kind, by) = match kw {
        "cant-attack-you" => (CheckKind::CantAttackYou, None),
        "cant-attack-unless" => (
            CheckKind::CantAttackUnless,
            Some(filter_words(line, &c.string("a permanent filter")?)?),
        ),
        _ => return err(line, format!("combat-check {kw:?}")),
    };
    let (mut scope, mut cond, mut who) = (CheckScope::SelfOnly, 0u8, None);
    while let Some(Tok::Word(w)) = c.toks.get(c.i) {
        if let Some(s) = check_scope_word(w) {
            scope = s;
        } else if w == "or-planeswalkers" && kind == CheckKind::CantAttackYou {
            cond = flags::OR_PLANESWALKERS;
        } else if w == "who" {
            c.i += 1;
            who = Some(filter_words(line, &c.string("an attacker filter")?)?);
            continue;
        } else {
            break;
        }
        c.i += 1;
    }
    d.cr2_combat.checks.push(CombatCheckWord {
        kind,
        scope,
        flags: cond,
        pips: None,
        by,
        who,
    });
    Ok(())
}

/// `if-had-counters`: see [`Cr2CombatWords::had_counters`].
fn if_had_counters(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_combat.had_counters = true;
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
        name: "must-block",
        parse: must_block,
        help: "must-block SCOPE: creatures in scope block each combat if able (CR 509.1c)",
    },
    Word {
        name: "must-be-blocked",
        parse: must_be_blocked,
        help: "must-be-blocked SCOPE: attackers in scope must be blocked if able (CR 509.1c)",
    },
    Word {
        name: "lure",
        parse: lure,
        help: "lure SCOPE: all creatures able to block attackers in scope do so (CR 509.1c)",
    },
    Word {
        name: "attack-cost",
        parse: attack_cost,
        help: "attack-cost \"{1}\" [SCOPE] [while-untapped|while-attacking]: mana cost per attacking creature (CR 508.1g-508.1j); scope attacking-you-or-yours taxes the seat and its planeswalkers (CR 508.1h); a condition gates the tax on its source at the declaration (CR 611.3a)",
    },
    Word {
        name: "block-cost",
        parse: block_cost,
        help: "block-cost \"{1}\" [SCOPE] [while-untapped|while-attacking]: mana cost per blocking creature (CR 509.1d-509.1f); a condition gates the tax on its source at the declaration (CR 611.3a)",
    },
    Word {
        name: "cant-be-blocked-by",
        parse: cant_be_blocked_by,
        help: "cant-be-blocked-by \"FILTER\" [SCOPE] [who \"FILTER\"]: creatures in scope can't be blocked by blockers that pass the filter (CR 509.1b); self by default, attached for the object the source is attached to, your-creatures or all with who for a static over others",
    },
    Word {
        name: "max-blockers",
        parse: max_blockers,
        help: "max-blockers N [SCOPE] [who \"FILTER\"]: creatures in scope can't be blocked by more than N creatures (CR 509.1b); self by default, your-creatures or all with who for a static over others",
    },
    Word {
        name: "block-extra",
        parse: block_extra,
        help: "block-extra N [SCOPE] [who \"FILTER\"]: creatures in scope can block N additional creatures (CR 509.1a); self by default, your-creatures or all with who for a static over others",
    },
    Word {
        name: "combat-check",
        parse: combat_check,
        help: "combat-check cant-attack-you [SCOPE] [or-planeswalkers] [who \"FILTER\"] | cant-attack-unless \"FILTER\" [SCOPE] [who \"FILTER\"]: creatures in scope can't attack you (and your planeswalkers), or a defender who controls no permanent passing the filter (CR 508.1c, 802.3a)",
    },
    Word {
        name: "if-had-counters",
        parse: if_had_counters,
        help: "if-had-counters: gates the def's triggered abilities on the object their leaving event names having had a counter on it as it last existed, tested when the event occurs (CR 603.10a, 603.4)",
    },
    Word {
        name: "goad",
        parse: goad,
        help: "goad: the spell's target creature is goaded until your next turn (CR 701.15a)",
    },
    Word {
        name: "unblockable",
        parse: unblockable,
        help: "unblockable: the target creature can't be blocked this turn (CR 509.1b, 611.2a)",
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
    Word {
        name: "unless-controls-power",
        parse: unless_controls_power,
        help: "unless-controls-power N: the preceding cant-attack/cant-block on this is lifted while you control another creature with power N or greater, checked at declaration (CR 508.1c, 509.1b, 613.4c)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `combat` lane adds; the
/// engine maps each in `run::engine::program::cr2_combat::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[
    "attacks",
    "attacks-you",
    "attacked-you",
    "attacked-you-or-walkers",
    "blocks",
    "blocks-you",
    "combat-damage",
    "damage-opponent",
    "dealt-damage",
    "excess-damage",
    "combat-damage-per-player",
    "you-attack",
    "you-are-attacked",
    "you-attack-a-player",
    "unblocked",
    "blockers-declared",
    "blocked-by",
];

/// The `combat` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.cr2_combat.cant.len() > 4 {
        return err(line, "a def has at most 4 cant-attack and cant-block words");
    }
    if d.cr2_combat.checks.len() > gx_prog::combat::MAX_PER_FACE {
        return err(line, "a def has at most 4 combat checks");
    }
    if d.cr2_combat.had_counters && d.triggered.is_empty() {
        return err(line, "if-had-counters needs a triggered ability (CR 603.4)");
    }
    Ok(())
}
