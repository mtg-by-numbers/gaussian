//! `gx-scenario::dsl::words::spell`: the spell's card-table words: `ability`
//! (a stub by name), `cost`, `target`, `up-to`, `where`, `does`, `x`, `modes`
//! and `divide` (CR 601.2, 115.1). `cost`, `target` and `where` after an
//! ability word belong to that ability (`ability`). Their fields are
//! `Def`'s own.

use super::ability::Owner;
use super::{Word, ability};
use crate::dsl::{Cur, Def, Problem, err, is_mana};

fn stub(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.ability = Some(c.string("a stub ability name")?);
    Ok(())
}

/// `cost MANA`, or after an activated ability
/// `cost sacrifice|sacrifice-another-as-x|discard|pay|move-to-hand|move-to-exile|move-this-to-hand|move-this-to-exile`.
fn cost(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if matches!(
        c.peek_word(),
        Some(
            "sacrifice"
                | "sacrifice-x"
                | "sacrifice-another-as-x"
                | "sacrifice-as-x"
                | "record-paid"
                | "discard"
                | "discard-random"
                | "pay"
                | "tap"
                | "tap-x"
                | "tap-power"
                | "move-to-hand"
                | "move-to-exile"
                | "exile-from-graveyard"
                | "return-from-graveyard"
                | "move-this-to-hand"
                | "move-this-to-exile"
                | "untap-this"
                | "discard-hand"
                | "add-counter"
                | "remove-counter",
        )
    ) {
        return ability::cost_leg(c, d);
    }
    let line = c.line;
    let m = c.word("a mana cost")?;
    if !is_mana(m) {
        return err(line, format!("bad mana cost {m:?}"));
    }
    d.cost = Some(m.to_string());
    Ok(())
}

fn target(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if d.last != Owner::Spell {
        return ability::target(c, d);
    }
    let k = ability::target_kind(c.line, c.word("a target kind")?)?;
    d.targets.push(k);
    Ok(())
}

/// `up-to`: the spell's last target may be left unchosen (CR 601.2c).
fn up_to(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.targets.len().checked_sub(1) {
        Some(i) if d.last == Owner::Spell && i < 8 => {
            d.up_to |= 1 << i;
            Ok(())
        }
        _ => err(c.line, "up-to follows a spell's target"),
    }
}

/// `word`: the spell's last target continues the word of the one before it, so
/// it differs from that word's earlier targets (CR 601.2c, 115.3).
fn word(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.targets.len().checked_sub(1) {
        Some(i) if d.last == Owner::Spell && (1..8).contains(&i) => {
            d.up_to |= 1 << (8 + i);
            Ok(())
        }
        _ => err(c.line, "word follows a spell's second or later target"),
    }
}

/// `x-count`: the spell's last target is a place of a word of exactly X
/// targets, X announced at 601.2b (CR 601.2c, 107.3a).
fn x_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    match d.targets.len().checked_sub(1) {
        Some(i) if d.last == Owner::Spell && i < 8 => {
            d.counts |= 1 << i | 1 << (8 + i);
            Ok(())
        }
        _ => err(c.line, "x-count follows a spell's target"),
    }
}

fn where_(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    if d.last != Owner::Spell {
        return ability::where_(c, d);
    }
    let line = c.line;
    let i = d.targets.len().checked_sub(1).ok_or_else(|| Problem {
        line,
        msg: "where follows a target".into(),
    })?;
    let x = ability::where_word(c)?;
    d.wheres.push((i as u8, x));
    Ok(())
}

fn does(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.does = Some(c.string("op assembly")?);
    Ok(())
}

fn x(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.x = true;
    Ok(())
}

fn modes(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    d.modes = u8::try_from(c.uint("a mode count")?)
        .ok()
        .filter(|&m| m >= 2)
        .ok_or_else(|| Problem {
            line,
            msg: "modes: 2 to 255".into(),
        })?;
    Ok(())
}

fn divide(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    d.divide = u16::try_from(c.uint("an amount to divide")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "divide: 1 to 65535".into(),
        })?;
    Ok(())
}

/// The spell's words after the whole line: a card with any of them is a
/// spell (an instant, a sorcery, an Aura or a permanent spell, CR 608.3,
/// 110.4), and its targets and shares fit the engine's tables (CR 115.1,
/// 601.2d).
pub(super) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    const INSTANT: u16 = 1 << 6;
    const SORCERY: u16 = 1 << 13;
    // A cost alone makes any card a spell: a permanent spell resolves onto
    // the battlefield with no effect of its own.
    let spellish = d.does.is_some() || !d.targets.is_empty();
    let permanent = d.cost.is_some() && !spellish && d.modes == 0 && d.divide == 0;
    let spell = d.types & (INSTANT | SORCERY) != 0 || d.attach.kind == 1 || permanent;
    if (spellish || d.x || d.modes > 0 || d.divide > 0) && !spell {
        return err(
            line,
            "target, does, x, modes and divide belong to an instant, sorcery or aura",
        );
    }
    if d.divide > 0 && (d.targets.is_empty() || usize::from(d.divide) < d.targets.len()) {
        return err(line, "divide needs a target and at least one per target");
    }
    if d.targets.len() > 4 {
        return err(line, "a def has at most 4 targets");
    }
    Ok(())
}

/// The spell's words.
pub const WORDS: &[Word] = &[
    Word {
        name: "ability",
        parse: stub,
        help: "ability \"STUB\": a stub ability by name",
    },
    Word {
        name: "cost",
        parse: cost,
        help: "cost MANA, or a cost part of the last activated ability",
    },
    Word {
        name: "target",
        parse: target,
        help: "target KIND: of the spell, or of the last ability",
    },
    Word {
        name: "up-to",
        parse: up_to,
        help: "up-to: the spell's last target may be left unchosen (CR 601.2c)",
    },
    Word {
        name: "word",
        parse: word,
        help: "word: the spell's last target continues the word before it (CR 601.2c)",
    },
    Word {
        name: "x-count",
        parse: x_count,
        help: "x-count: the spell's last target is a place of a word of X (CR 107.3a)",
    },
    Word {
        name: "where",
        parse: where_,
        help: "where WORD: for the last target",
    },
    Word {
        name: "does",
        parse: does,
        help: "does \"ASM\": the spell's effect",
    },
    Word {
        name: "x",
        parse: x,
        help: "x: the cost has {X} (CR 107.3)",
    },
    Word {
        name: "modes",
        parse: modes,
        help: "modes N: choose one of N (CR 700.2)",
    },
    Word {
        name: "divide",
        parse: divide,
        help: "divide N: divided among the targets (CR 601.2d)",
    },
];
