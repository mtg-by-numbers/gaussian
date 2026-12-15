//! `gx-scenario::dsl::words::cr2_keywords`: the `keywords` lane's card-table words.
//!
//! `scales KIND TIMES`: the spell doubles or triples one quantity of its target
//! (CR 701.10, 701.11). KIND is `power`, `toughness`, `pt` (a creature's size,
//! as a continuous effect), `counters` (the +1/+1 counters on a permanent) or
//! `poison` (a player's poison counters); TIMES is `double` or `triple`. The
//! engine reads it in `run::engine::program::cr2_keywords`, which writes the
//! spell's routine. KIND `mana` doubles or triples the amount of each type of
//! mana in the caster's pool (CR 701.10f, 701.11).
//!
//! `clash`: the caster clashes with one opponent they choose (CR 701.30b):
//! both reveal the top card of their library, each in turn order from the
//! active player chooses whether to put theirs on the bottom, and the cards
//! move together; the caster gains 3 life if their card has a higher mana
//! value than the opponent's (701.30d). A hand-written routine, not compiled from IR.
//!
//! `proliferate`: the caster chooses any number of permanents and players that
//! have a counter (one yes/no choice per counter-holding permanent, then per
//! counter-holding player), then adds one counter of each kind already present
//! on each chosen one in a single batch (CR 701.34, 701.34a). A hand-written
//! routine, not compiled from IR.
//!
//! `cycling MANA`: `[cost], discard this card: draw a card`, activated only
//! while this card is in its owner's hand (CR 702.29a).
//!
//! `amass N "NAME"`: if you control no Army creature, create a token of def
//! NAME; then choose an Army creature you control and put N +1/+1 counters on
//! it (CR 701.47, 701.47a, 701.47b). A hand-written routine, not compiled from
//! IR.
//!
//! `suspend N MANA`: the card has suspend N with that cost (CR 702.62a), served
//! as `Program::suspend`, so the engine lists suspend's special action for it.

use super::ability::Owner;
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err, is_mana};

/// `scales`' KIND codes.
pub mod kind {
    /// A creature's power.
    pub const POWER: u8 = 0;
    /// A creature's toughness.
    pub const TOUGHNESS: u8 = 1;
    /// A creature's power and toughness.
    pub const PT: u8 = 2;
    /// The +1/+1 counters on a permanent.
    pub const COUNTERS: u8 = 3;
    /// A player's poison counters.
    pub const POISON: u8 = 4;
    /// Each type of mana in the caster's pool.
    pub const MANA: u8 = 5;
}

/// One `scales` word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    /// A [`kind`] code.
    pub kind: u8,
    /// 2 (double) or 3 (triple).
    pub times: u8,
}

/// One `amass N "NAME"` word (CR 701.47a, 701.47b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Amass {
    /// How many +1/+1 counters to put on the chosen Army.
    pub n: u16,
    /// The def whose face the created Army token uses.
    pub name: String,
}

/// What the `keywords` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2KeywordsWords {
    /// Its `scales` words, in order.
    pub scales: Vec<Scale>,
    /// Whether the def has the `clash` word.
    pub clash: bool,
    /// Whether the def has the `proliferate` word.
    pub proliferate: bool,
    /// `cycling MANA`: a cycling ability that works only from a hand (CR 702.29a).
    pub cycling: Option<String>,
    /// `reinforce N MANA`: a reinforce ability that works only from a hand
    /// (CR 702.77a, 702.77b).
    pub reinforce: Option<(u8, String)>,
    /// `amass N "NAME"`: amass N using token def NAME (CR 701.47).
    pub amass: Option<Amass>,
    /// `echo-due`: the permanent is "echo due" for its controller from the
    /// moment it comes under their control (CR 702.30a); the def's triggered
    /// abilities test it (CR 603.4).
    pub echo_due: bool,
    /// `kicked-target`: the index of the spell target before it, chosen only
    /// when the spell was kicked (CR 702.33g).
    pub kicked_target: Option<u8>,
    /// `suspend N MANA`: its time counters and suspend cost (CR 702.62a).
    pub suspend: Option<(u8, String)>,
}

fn scales(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let k = c.word("power, toughness, pt, counters, poison or mana")?;
    let kind = match k {
        "power" => kind::POWER,
        "toughness" => kind::TOUGHNESS,
        "pt" => kind::PT,
        "counters" => kind::COUNTERS,
        "poison" => kind::POISON,
        "mana" => kind::MANA,
        k => return err(c.line, format!("scales kind {k:?}")),
    };
    let times = match c.word("double or triple")? {
        "double" => 2,
        "triple" => 3,
        w => return err(c.line, format!("scales {w:?}")),
    };
    d.cr2_keywords.scales.push(Scale { kind, times });
    Ok(())
}

fn clash(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_keywords.clash = true;
    Ok(())
}

fn proliferate(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_keywords.proliferate = true;
    Ok(())
}

fn cycling(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let m = c.word("a cycling cost")?;
    if !is_mana(m) {
        return err(line, format!("bad cycling cost {m:?}"));
    }
    if d.cr2_keywords.cycling.is_some() {
        return err(line, "a def has at most one cycling word");
    }
    d.cr2_keywords.cycling = Some(m.to_string());
    Ok(())
}

fn reinforce(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a reinforce counter count")?;
    let Some(n) = u8::try_from(n).ok().filter(|&n| (1..=15).contains(&n)) else {
        return err(line, "reinforce takes 1 to 15 counters");
    };
    let m = c.word("a reinforce cost")?;
    if !is_mana(m) {
        return err(line, format!("bad reinforce cost {m:?}"));
    }
    if d.cr2_keywords
        .reinforce
        .replace((n, m.to_string()))
        .is_some()
    {
        return err(line, "a def has at most one reinforce word");
    }
    Ok(())
}

fn suspend(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = c.uint("a time counter count")?;
    let Some(n) = u8::try_from(n).ok().filter(|&n| (1..=15).contains(&n)) else {
        return err(line, "suspend takes 1 to 15 time counters");
    };
    let m = c.word("a suspend cost")?;
    if !is_mana(m) {
        return err(line, format!("bad suspend cost {m:?}"));
    }
    if d.cr2_keywords.suspend.replace((n, m.to_string())).is_some() {
        return err(line, "a def has at most one suspend word");
    }
    Ok(())
}

fn amass(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_keywords.amass.is_some() {
        return err(line, "a def has at most one amass word");
    }
    let raw = c.uint("an amass count")?;
    let Ok(n) = u16::try_from(raw) else {
        return err(line, "amass count out of range");
    };
    let name = c.string("the Army token's def name")?;
    d.cr2_keywords.amass = Some(Amass { n, name });
    Ok(())
}

fn kicked_target(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.last != Owner::Spell {
        return err(line, "kicked-target follows a spell target");
    }
    let Some(i) = d.targets.len().checked_sub(1) else {
        return err(line, "kicked-target follows a target");
    };
    if d.cr2_keywords.kicked_target.is_some() {
        return err(line, "a def has at most one kicked-target word");
    }
    d.cr2_keywords.kicked_target = Some(i as u8);
    Ok(())
}

/// The `keywords` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "scales",
        parse: scales,
        help: "scales power|toughness|pt|counters|poison|mana double|triple: its target's quantity, or your pool's (CR 701.10, 701.11)",
    },
    Word {
        name: "clash",
        parse: clash,
        help: "clash: the caster and one opponent they choose clash, and the caster gains 3 life on a win (CR 701.30)",
    },
    Word {
        name: "proliferate",
        parse: proliferate,
        help: "proliferate: choose permanents and players with counters, then add one of each kind (CR 701.34)",
    },
    Word {
        name: "cycling",
        parse: cycling,
        help: "cycling MANA: [cost], discard this card: draw a card, only from a hand (CR 702.29a)",
    },
    Word {
        name: "reinforce",
        parse: reinforce,
        help: "reinforce N MANA: [cost], discard this card: put N +1/+1 counters on target creature, only from a hand (CR 702.77a, 702.77b)",
    },
    Word {
        name: "suspend",
        parse: suspend,
        help: "suspend N MANA: the card has suspend N with that cost, so its owner may exile it from hand with N time counters (CR 702.62a)",
    },
    Word {
        name: "amass",
        parse: amass,
        help: "amass N \"NAME\": create token NAME if you control no Army, then put N +1/+1 counters on an Army you control (CR 701.47)",
    },
    Word {
        name: "kicked-target",
        parse: kicked_target,
        help: "kicked-target: the target before it is chosen only if the spell was kicked (CR 702.33g)",
    },
    Word {
        name: "echo-due",
        parse: echo_due,
        help: "echo-due: marks the permanent \"echo due\" when it enters or changes controller, and gates its triggered abilities on it (CR 702.30a, 603.4)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `keywords` lane adds; the
/// engine maps each in `run::engine::program::cr2_keywords::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `keywords` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    // CR 702.33g, 601.2c: the kicked-only target is the last, after every
    // always target, and the spell has a kicker to be kicked with.
    if let Some(i) = d.cr2_keywords.kicked_target {
        if usize::from(i) + 1 != d.targets.len() {
            return err(line, "kicked-target marks the last target of the spell");
        }
        if d.cr2_costs.kickers.is_empty() && d.cr2_costs.multikicker.is_none() {
            return err(line, "kicked-target needs a kicker or multikicker");
        }
    }
    if d.cr2_keywords.scales.len() > 1 {
        return err(line, "a def has at most one scales word");
    }
    let writers = usize::from(!d.cr2_keywords.scales.is_empty())
        + usize::from(d.cr2_keywords.clash)
        + usize::from(d.cr2_keywords.proliferate)
        + usize::from(d.cr2_keywords.amass.is_some());
    if writers > 1 {
        return err(
            line,
            "a def has at most one of scales, clash, proliferate and amass",
        );
    }
    if writers > 0 && (d.does.is_some() || !d.effects.list.is_empty() || d.token.is_some()) {
        return err(
            line,
            "scales, clash, proliferate and amass write the routine: no does, effect or token word",
        );
    }
    Ok(())
}

fn echo_due(_: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_keywords.echo_due = true;
    Ok(())
}
