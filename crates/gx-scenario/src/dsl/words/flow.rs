//! `gx-scenario::dsl::words::flow`: the card-table words for conditions,
//! "you may" and intervening "if" (w7-flow; docs/hld/16-scenarios.md, "Card
//! table"; CR 608.2c, 608.2d, 603.4).
//!
//! Each word applies to the routine the last ability word opened (the
//! spell's before any): `if count "FILTER" CMP N` runs it only when the
//! number of battlefield objects passing FILTER compares with N (CMP is
//! `ge`, `gt`, `le`, `lt`, `eq` or `ne`); `may` runs it only when its
//! controller answers yes; `intervening count "FILTER" CMP N`, after a
//! `triggered` word only, is that trigger's intervening "if", tested when
//! the event occurs and again on resolution (`power "FILTER"` in place of
//! `count` compares the objects' total power, and `life you|that-player`
//! a life total; CR 603.4). A routine takes each word at
//! most once. Parsing is tooling: it allocates.

use super::Word;
use super::ability::{FilterWords, Owner, filter_words};
use crate::dsl::{Cur, Def, Problem, err};

/// A comparison word's `gx_prog::filter::cmp` code.
fn cmp_code(w: &str) -> Option<u8> {
    use gx_prog::filter::cmp;
    Some(match w {
        "eq" => cmp::EQ,
        "ne" => cmp::NE,
        "lt" => cmp::LT,
        "le" => cmp::LE,
        "gt" => cmp::GT,
        "ge" => cmp::GE,
        _ => return None,
    })
}

/// `count "FILTER" CMP N`: the number of battlefield objects passing the
/// filter, compared with `n`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountWords {
    /// What is compared, a `gx_prog::spell::cond` kind: `COUNT` (the
    /// filter's objects), `SUM_POWER_AT_LEAST` (their total power), `LIFE`
    /// or `EVENT_LIFE` (a life total; no filter), `EVENT_COUNT` (the
    /// filter's objects the event's seat owns).
    pub kind: u8,
    pub filter: FilterWords,
    /// A `gx_prog::filter::cmp` code.
    pub cmp: u8,
    pub n: i16,
}

/// The flow words of one routine.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RoutineFlow {
    /// `if count ...`.
    pub cond: Option<CountWords>,
    /// `may`.
    pub may: bool,
    /// `intervening count ...` (a triggered ability's only).
    pub intervening: Option<CountWords>,
}

/// Every routine's flow words, by the routine they apply to.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct FlowWords {
    pub list: Vec<(Owner, RoutineFlow)>,
}

impl FlowWords {
    /// The flow words of `o`, if any.
    pub fn of(&self, o: Owner) -> Option<&RoutineFlow> {
        self.list.iter().find(|(x, _)| *x == o).map(|(_, f)| f)
    }
    fn at(&mut self, o: Owner) -> &mut RoutineFlow {
        let i = match self.list.iter().position(|(x, _)| *x == o) {
            Some(i) => i,
            None => {
                self.list.push((o, RoutineFlow::default()));
                self.list.len() - 1
            }
        };
        &mut self.list[i].1
    }
}

/// `count "FILTER" CMP N`, after the word that names it; with `measures`
/// (an intervening "if", CR 603.4) also `power "FILTER" CMP N` (the
/// objects' total power, CR 208.1), `life you|that-player CMP N` (the
/// controller's or the event's seat's life total, CR 119.1), `that-player
/// "FILTER" CMP N` (the objects passing the filter that the event's seat owns,
/// "if that player has two or fewer cards in hand") and `event-n CMP N` (the
/// event's own count, CR 509.3e) and `renowned CMP N` (the source's designation, 0 or 1,
/// CR 702.112a).
fn count_words(c: &mut Cur<'_>, measures: bool) -> Result<CountWords, Problem> {
    use gx_prog::spell::cond;
    let line = c.line;
    let (kind, filter) = match c.word("count")? {
        "count" => (cond::COUNT, None),
        "power" if measures => (cond::SUM_POWER_AT_LEAST, None),
        "that-player" if measures => (cond::EVENT_COUNT, None),
        "life" if measures => match c.word("you or that-player")? {
            "you" => (cond::LIFE, Some(FilterWords::default())),
            "that-player" => (cond::EVENT_LIFE, Some(FilterWords::default())),
            w => return err(line, format!("life {w:?}: you or that-player")),
        },
        // CR 509.3e: the event's own count (`c`), e.g. the number of creatures
        // blocking the attacker at the declaration of blockers.
        "event-n" if measures => (cond::EVENT_N, Some(FilterWords::default())),
        // CR 702.112a: the source's renowned designation, 0 or 1.
        "renowned" if measures => (cond::RENOWNED, Some(FilterWords::default())),
        // CR 508.3a, 508.1b, 506.2: the player this creature directly attacks
        // has a count of objects passing the filter comparing with N.
        "defender" if measures => (cond::DEFENDER_COUNT, None),
        // CR 601.2a, 603.2, 108.3: cast-event origin zone (low byte zone code + 1;
        // bit 0x100 requires caster == owner; cmp::NE negates).
        "cast-from" if measures => (cond::EVENT_CAST_FROM, Some(FilterWords::default())),
        _ => return err(line, "expected `count \"FILTER\" CMP N`"),
    };
    let filter = match filter {
        Some(f) => f,
        None => filter_words(line, &c.string("the counted filter")?)?,
    };
    let w = c.word("a comparison (ge, gt, le, lt, eq, ne)")?;
    let Some(cmp) = cmp_code(w) else {
        return err(line, format!("comparison {w:?}: ge, gt, le, lt, eq or ne"));
    };
    let n = c.int("the number compared with")?;
    let Ok(n) = i16::try_from(n) else {
        return err(line, "the number compared with does not fit");
    };
    Ok(CountWords {
        kind,
        filter,
        cmp,
        n,
    })
}

/// `step NAME`, after `intervening`: the trigger's event happened in that
/// step (CR 500.1, 603.4), a fact of the event tested only when it occurs
/// (`cond::STEP`, the step's id as the number).
fn step_words(c: &mut Cur<'_>) -> Result<CountWords, Problem> {
    use gx_prog::spell::cond;
    let line = c.line;
    c.word("step")?;
    let n = match c.word("a step (declare-attackers)")? {
        "declare-attackers" => gx_core::control::step::id::ATTACKERS,
        w => return err(line, format!("step {w:?}: declare-attackers")),
    };
    Ok(CountWords {
        kind: cond::STEP,
        filter: FilterWords::default(),
        cmp: gx_prog::filter::cmp::EQ,
        n: i16::from(n),
    })
}

fn if_word(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let w = count_words(c, false)?;
    let f = d.flow.at(d.last);
    if f.cond.replace(w).is_some() {
        return err(line, "one `if` per routine");
    }
    Ok(())
}

fn may_word(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let f = d.flow.at(d.last);
    if std::mem::replace(&mut f.may, true) {
        return err(line, "one `may` per routine");
    }
    Ok(())
}

fn intervening_word(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if !matches!(d.last, Owner::Triggered(_)) {
        return err(line, "`intervening` follows a `triggered` word (CR 603.4)");
    }
    let w = if c.peek_word() == Some("step") {
        step_words(c)?
    } else {
        count_words(c, true)?
    };
    let f = d.flow.at(d.last);
    if f.intervening.replace(w).is_some() {
        return err(line, "one `intervening` per triggered ability");
    }
    Ok(())
}

/// The flow words.
pub const WORDS: &[Word] = &[
    Word {
        name: "if",
        parse: if_word,
        help: "if count \"FILTER\" ge|gt|le|lt|eq|ne N: the routine runs only when the count compares (CR 608.2c)",
    },
    Word {
        name: "may",
        parse: may_word,
        help: "may: the routine runs only when its controller answers yes (CR 608.2d)",
    },
    Word {
        name: "intervening",
        parse: intervening_word,
        help: "intervening count|power|that-player|defender \"FILTER\" CMP N, intervening life you|that-player CMP N, intervening event-n CMP N, intervening renowned CMP N, or intervening step declare-attackers (tested only at the event): the trigger's intervening if, at the event and on resolution (CR 603.4, 508.3a)",
    },
];
