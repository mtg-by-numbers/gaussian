//! `gx-scenario::dsl`: the scenario language, parsed by hand into a typed AST.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (LLD, Data: the
//! grammar); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A scenario file is line-oriented: one statement per line, `#` starts a
//! comment, `[setup]`, `[actions]` and `[expect]` switch sections. Every error
//! carries its 1-based line number. Parsing is tooling: it allocates freely and
//! never runs on an armed thread.

mod ast;
mod def;
mod ext;
mod stmt;
mod words;

pub use ast::*;
use stmt::{action, expect, is_mana, setup_stmt, tape};
pub use stmt::{is_event_name, is_op_name};

pub use def::{
    Activated, Def, LAYOUTS, Read, RuleWord, SUPERTYPES, TYPES, TargetKind, Triggered, Where,
};
pub use ext::{BASE_EXPECTS, BASE_SETUPS, EXT_GROUPS, ExtGroup, ExtWord};
use std::collections::BTreeSet;
use std::fmt;
pub use words::ability::{Aim, FilterWords, LegWord, Owner};
pub use words::again::CauseOn;
pub use words::cr2_combat::{Cant, Restriction};
pub use words::cr2_delayed::{Lasting, Later, Until, UntilAction, UntilOneShot, UntilWhen};
pub use words::cr2_layers::{Cr2LayersWords, LayerOp, LayerPart, LayerScope};
pub use words::cr2_pwbattle::GrantOn;
pub use words::effects::{EffectScope, EffectWords, SubEffect};
pub use words::flow::{CountWords, FlowWords, RoutineFlow};
pub use words::statics::{Scope, StaticWords, SubOp, SubStatic};
pub use words::tokens::TokenWords;
pub use words::{
    WORD_GROUPS, Word, WordGroup,
    attach::{AttachWords, EquipQuality},
    face::FaceWords,
};
pub use words::{faces::FaceNames, mana::ManaWords};

/// A parse or check problem at a line of a scenario file (line 0: the whole file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub line: u32,
    pub msg: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.msg)
    }
}

fn err<T>(line: u32, msg: impl Into<String>) -> Result<T, Problem> {
    Err(Problem {
        line,
        msg: msg.into(),
    })
}

/// A seat, 0-based; written `p1` to `p8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Seat(pub u8);

impl fmt::Display for Seat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "p{}", self.0 + 1)
    }
}

/// The CR zones a scenario can name (CR 400.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Zone {
    Library,
    Hand,
    Battlefield,
    Graveyard,
    Stack,
    Exile,
    Command,
    /// A seat's Attraction deck and junkyard, piles in the command zone (CR 718.2, 718.6a).
    AttractionDeck,
    Junkyard,
}

impl Zone {
    pub fn parse(s: &str) -> Option<Zone> {
        Some(match s {
            "library" => Zone::Library,
            "hand" => Zone::Hand,
            "battlefield" => Zone::Battlefield,
            "graveyard" => Zone::Graveyard,
            "stack" => Zone::Stack,
            "exile" => Zone::Exile,
            "command" => Zone::Command,
            "attraction-deck" => Zone::AttractionDeck,
            "junkyard" => Zone::Junkyard,
            _ => return None,
        })
    }
}

/// Steps of a turn (CR 500 to 514); `main1` and `main2` are the two main phases.
pub const STEPS: [&str; 12] = [
    "untap",
    "upkeep",
    "draw",
    "main1",
    "begin-combat",
    "attackers",
    "blockers",
    "damage",
    "end-combat",
    "main2",
    "end",
    "cleanup",
];

/// Where a scenario comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Written from a rule's own statement; names that id.
    CrRule(String),
    /// Paraphrases an example in the CR; names the id the example sits under.
    CrExample(String),
    /// A ruling, by its reference (a date and card name, or a ruling id).
    Ruling(String),
    /// Imported from an external scenario corpus; the reference is its case id.
    Import(String),
    /// Minimised from a fuzzing repro; the reference is the repro's id.
    Fuzz(String),
    /// A former test function, converted; the reference is its old name.
    Test(String),
}

/// How the game starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// Setup statements place everything; no mulligans; the game is at `turn`.
    Play,
    /// From game start: libraries shuffle from the tape, opening hands, mulligans.
    Game,
}

/// A random result on the tape (03's `ChanceSource::Tape`), consumed in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapeEntry {
    Coin(bool),
    /// `die SIDES VALUE`, VALUE in 1..=SIDES.
    Die {
        sides: u32,
        value: u32,
    },
    /// `pick BOUND VALUE`, VALUE in 0..BOUND.
    Pick {
        bound: u32,
        value: u32,
    },
    /// The resulting order of a seat's library, as 1-based positions of the pre-shuffle order.
    Shuffle {
        seat: Seat,
        order: Vec<u32>,
    },
    /// The seat that goes first (CR 103.1), when the start chooses it at random.
    Seating(Seat),
}

/// A value with its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lined<T> {
    pub line: u32,
    pub item: T,
}

/// Default transition cap; a scenario over it fails without a clock.
pub const DEFAULT_BUDGET: u32 = 10_000;

/// A parsed scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub name: String,
    pub cites: Vec<Lined<String>>,
    pub source: Source,
    /// External compliance corpus case ids the situation was taken from
    /// (`source vizier ID`, zero or more, in file order). Ids only: nothing
    /// else of the case is stored.
    pub vizier: Vec<Lined<String>>,
    pub seats: u8,
    pub format: String,
    pub start: Start,
    pub budget: u32,
    pub tags: Vec<String>,
    /// `engine-only "reason"`: why the scenario states its situation by engine
    /// ops alone (no card or player action reaches it).
    pub engine_only: Option<Lined<String>>,
    /// The card table: `def` lines, in file order.
    pub defs: Vec<Lined<Def>>,
    pub setup: Vec<Lined<Setup>>,
    pub steps: Vec<Lined<Step>>,
}

impl Scenario {
    /// The vizier case ids this scenario records, in file order.
    pub fn vizier_ids(&self) -> Vec<&str> {
        self.vizier.iter().map(|v| v.item.as_str()).collect()
    }

    /// The cited CR ids, in file order, without duplicates.
    pub fn cited(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for c in &self.cites {
            if !out.contains(&c.item.as_str()) {
                out.push(&c.item);
            }
        }
        out
    }

    /// Whether every action is an `op` line or a pass, with at least one op:
    /// the situation is stated to the engine and no player action reaches it.
    pub fn only_ops_and_passes(&self) -> bool {
        let mut op = false;
        for s in &self.steps {
            match &s.item {
                Step::Act(a) if a.verb == Verb::Op => op = true,
                Step::Act(a) if a.verb == Verb::Pass => {}
                Step::Act(_) | Step::Tape(_) => return false,
                Step::Expect(_) => {}
            }
        }
        op
    }

    /// Whether this scenario uses real Oracle card definitions (`def "N" oracle ID`),
    /// exercising `gx-front` and `gx-compile` on the proof path.
    pub fn uses_oracle(&self) -> bool {
        self.defs.iter().any(|d| d.item.oracle.is_some())
    }
}

// ---------------------------------------------------------------- tokens

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Word(String),
    Str(String),
}

fn tokens(line: u32, text: &str) -> Result<Vec<Tok>, Problem> {
    let mut out = Vec::new();
    let mut it = text.chars().peekable();
    while let Some(&c) = it.peek() {
        if c == ' ' || c == '\t' {
            it.next();
        } else if c == '#' {
            break;
        } else if c == '"' {
            it.next();
            let mut s = String::new();
            loop {
                match it.next() {
                    None => return err(line, "unterminated string"),
                    Some('"') => break,
                    Some('\\') => match it.next() {
                        Some('"') => s.push('"'),
                        Some('\\') => s.push('\\'),
                        _ => return err(line, "bad escape: only \\\" and \\\\"),
                    },
                    Some(ch) => s.push(ch),
                }
            }
            out.push(Tok::Str(s));
        } else if c.is_control() {
            return err(line, format!("control character {:?}", c));
        } else {
            let mut s = String::new();
            while let Some(&ch) = it.peek() {
                // A word ends at a blank, a string, a comment or a control
                // character (16 "Grammar": `#` comments outside strings).
                if ch == ' ' || ch == '\t' || ch == '"' || ch == '#' || ch.is_control() {
                    break;
                }
                s.push(ch);
                it.next();
            }
            out.push(Tok::Word(s));
        }
    }
    Ok(out)
}

pub(crate) struct Cur<'a> {
    line: u32,
    toks: &'a [Tok],
    i: usize,
}

impl<'a> Cur<'a> {
    fn done(&self) -> bool {
        self.i >= self.toks.len()
    }
    fn peek_word(&self) -> Option<&'a str> {
        match self.toks.get(self.i) {
            Some(Tok::Word(w)) => Some(w),
            _ => None,
        }
    }
    fn word(&mut self, what: &str) -> Result<&'a str, Problem> {
        match self.toks.get(self.i) {
            Some(Tok::Word(w)) => {
                self.i += 1;
                Ok(w)
            }
            Some(Tok::Str(_)) => err(self.line, format!("expected {what}, got a string")),
            None => err(self.line, format!("expected {what}")),
        }
    }
    fn string(&mut self, what: &str) -> Result<String, Problem> {
        match self.toks.get(self.i) {
            Some(Tok::Str(s)) => {
                self.i += 1;
                Ok(s.clone())
            }
            _ => err(self.line, format!("expected {what} in double quotes")),
        }
    }
    fn int(&mut self, what: &str) -> Result<i64, Problem> {
        let w = self.word(what)?;
        w.parse::<i64>().map_err(|_| Problem {
            line: self.line,
            msg: format!("expected {what} as an integer, got {w:?}"),
        })
    }
    fn uint(&mut self, what: &str) -> Result<u32, Problem> {
        let n = self.int(what)?;
        u32::try_from(n).map_err(|_| Problem {
            line: self.line,
            msg: format!("{what} must be 0 or more, got {n}"),
        })
    }
    fn seat(&mut self) -> Result<Seat, Problem> {
        let w = self.word("a seat (p1 to p8)")?;
        parse_seat(w).ok_or_else(|| Problem {
            line: self.line,
            msg: format!("not a seat: {w:?} (p1 to p8)"),
        })
    }
    fn zone(&mut self) -> Result<Zone, Problem> {
        let w = self.word("a zone")?;
        Zone::parse(w).ok_or_else(|| Problem {
            line: self.line,
            msg: format!("not a zone: {w:?}"),
        })
    }
    fn handle(&mut self) -> Result<String, Problem> {
        let w = self.word("a handle (@name)")?;
        parse_handle(w).ok_or_else(|| Problem {
            line: self.line,
            msg: format!("not a handle: {w:?} (@ then a-z, 0-9, - or _)"),
        })
    }
    fn end(&self) -> Result<(), Problem> {
        if self.done() {
            Ok(())
        } else {
            err(self.line, "unexpected text after the statement")
        }
    }
}

pub(crate) fn parse_seat(w: &str) -> Option<Seat> {
    let n: u8 = w.strip_prefix('p')?.parse().ok()?;
    (1..=8).contains(&n).then_some(Seat(n - 1))
}

fn parse_handle(w: &str) -> Option<String> {
    let rest = w.strip_prefix('@')?;
    let ok = !rest.is_empty()
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    ok.then(|| rest.to_string())
}

/// A CR id in form only: `NNN`, `NNN.N` or `NNN.Nx` (existence is `run`'s check).
pub fn is_cr_id(w: &str) -> bool {
    let b = w.as_bytes();
    if b.len() < 3 || !b[..3].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if b.len() == 3 {
        return true;
    }
    if b[3] != b'.' {
        return false;
    }
    let rest = &b[4..];
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    digits > 0
        && (rest.len() == digits || (rest.len() == digits + 1 && rest[digits].is_ascii_lowercase()))
}

fn is_name_word(w: &str) -> bool {
    !w.is_empty()
        && w.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && w.as_bytes()[0].is_ascii_lowercase()
}

// ---------------------------------------------------------------- parser

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Header,
    Setup,
    Actions,
    Expect,
}

/// What the parser has gathered so far; `parse` feeds it line by line.
struct Parser {
    name: Option<String>,
    cites: Vec<Lined<String>>,
    source: Option<Source>,
    vizier: Vec<Lined<String>>,
    seats: Option<u8>,
    format: Option<String>,
    start: Start,
    budget: u32,
    tags: Vec<String>,
    engine_only: Option<Lined<String>>,
    defs: Vec<Lined<Def>>,
    setup: Vec<Lined<Setup>>,
    steps: Vec<Lined<Step>>,
    section: Section,
    seen_setup: bool,
    once: BTreeSet<String>,
}

/// Parses a scenario file. Stops at the first error.
pub fn parse(text: &str) -> Result<Scenario, Problem> {
    let mut p = Parser {
        name: None,
        cites: Vec::new(),
        source: None,
        vizier: Vec::new(),
        seats: None,
        format: None,
        start: Start::Play,
        budget: DEFAULT_BUDGET,
        tags: Vec::new(),
        engine_only: None,
        defs: Vec::new(),
        setup: Vec::new(),
        steps: Vec::new(),
        section: Section::Header,
        seen_setup: false,
        once: BTreeSet::new(),
    };
    for (i, raw) in text.split('\n').enumerate() {
        let line = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let raw = raw.strip_suffix('\r').unwrap_or(raw);
        let toks = tokens(line, raw)?;
        if toks.is_empty() {
            continue;
        }
        if let [Tok::Word(w)] = toks.as_slice()
            && w.starts_with('[')
        {
            p.enter_section(line, w)?;
            continue;
        }
        let mut c = Cur {
            line,
            toks: &toks,
            i: 0,
        };
        match p.section {
            Section::Header => p.header_line(line, &mut c)?,
            Section::Setup => {
                // A setup tape result stays in `setup`: the runner queues it
                // before the engine's setup, which may read it (a start game's
                // shuffles and seating, 16 "Grammar").
                let item = if c.peek_word() == Some("tape") {
                    c.i += 1;
                    Setup::Tape(tape(&mut c)?)
                } else {
                    setup_stmt(&mut c)?
                };
                c.end()?;
                p.setup.push(Lined { line, item });
            }
            Section::Actions => {
                let item = if c.peek_word() == Some("tape") {
                    c.i += 1;
                    Step::Tape(tape(&mut c)?)
                } else {
                    Step::Act(action(&mut c)?)
                };
                c.end()?;
                p.steps.push(Lined { line, item });
            }
            Section::Expect => {
                let item = Step::Expect(expect(&mut c)?);
                c.end()?;
                p.steps.push(Lined { line, item });
            }
        }
    }
    p.finish()
}

impl Parser {
    /// A `[section]` line.
    fn enter_section(&mut self, line: u32, w: &str) -> Result<(), Problem> {
        self.section = match w {
            "[setup]" if !self.seen_setup && self.section == Section::Header => {
                self.seen_setup = true;
                Section::Setup
            }
            "[setup]" => return err(line, "[setup] comes once, right after the header"),
            // 16 "Grammar": `file := header "[setup]" setup* body*`.
            "[actions]" | "[expect]" if !self.seen_setup => {
                return err(line, format!("{w} before [setup]"));
            }
            "[actions]" => Section::Actions,
            "[expect]" => Section::Expect,
            _ => return err(line, format!("unknown section {w}")),
        };
        Ok(())
    }

    /// One header line: a keyword and its arguments.
    fn header_line(&mut self, line: u32, c: &mut Cur) -> Result<(), Problem> {
        let kw = c.word("a header keyword")?;
        if self.name.is_none() && kw != "scenario" {
            return err(line, "the scenario line comes first");
        }
        match kw {
            "scenario" => {
                if self.name.is_some() {
                    return err(line, "a second scenario line");
                }
                let n = c.word("a scenario name")?;
                if !is_name_word(n) {
                    return err(line, format!("scenario name {n:?}: a-z, 0-9 and -"));
                }
                self.name = Some(n.to_string());
            }
            "cites" => {
                if c.done() {
                    return err(line, "cites needs at least one CR id");
                }
                while !c.done() {
                    let id = c.word("a CR id")?;
                    if !is_cr_id(id) {
                        return err(line, format!("not a CR id: {id:?}"));
                    }
                    self.cites.push(Lined {
                        line,
                        item: id.to_string(),
                    });
                }
            }
            "source" if c.peek_word() == Some("vizier") => self.vizier_line(line, c)?,
            "source" => {
                if self.source.is_some() {
                    return err(line, "a second source line");
                }
                self.source = Some(source_line(line, c)?);
            }
            "seats" if self.seats.is_some() => return err(line, "a second seats line"),
            "seats" => {
                let n = c.uint("a seat count")?;
                if !(2..=8).contains(&n) {
                    return err(line, format!("seats {n}: 2 to 8"));
                }
                self.seats = Some(n as u8);
            }
            "format" if self.format.is_some() => return err(line, "a second format line"),
            "format" => {
                let f = c.word("a format")?;
                if !is_name_word(f) {
                    return err(line, format!("format {f:?}: a-z, 0-9 and -"));
                }
                self.format = Some(f.to_string());
            }
            "start" | "budget" if !self.once.insert(kw.to_string()) => {
                return err(line, format!("a second {kw} line"));
            }
            "start" => {
                self.start = match c.word("play or game")? {
                    "play" => Start::Play,
                    "game" => Start::Game,
                    w => return err(line, format!("start {w:?}: play or game")),
                }
            }
            "budget" => {
                self.budget = c.uint("a transition budget")?;
                if self.budget == 0 {
                    return err(line, "budget must be at least 1");
                }
            }
            "tag" => {
                if c.done() {
                    return err(line, "tag needs at least one name");
                }
                while !c.done() {
                    let t = c.word("a tag")?;
                    if !is_name_word(t) {
                        return err(line, format!("tag {t:?}: a-z, 0-9 and -"));
                    }
                    self.tags.push(t.to_string());
                }
            }
            "engine-only" if self.engine_only.is_some() => {
                return err(line, "a second engine-only line");
            }
            "engine-only" => {
                let why = c.string("a reason")?;
                if why.trim().is_empty() {
                    return err(line, "engine-only needs a reason");
                }
                self.engine_only = Some(Lined { line, item: why });
            }
            "def" => self.defs.push(Lined {
                line,
                item: def::def(c)?,
            }),
            _ => return err(line, format!("unknown header keyword {kw:?}")),
        }
        c.end()
    }

    /// End of input: the required header lines and the whole-file checks.
    /// A `source vizier ID` line: records the id, one per line.
    fn vizier_line(&mut self, line: u32, c: &mut Cur) -> Result<(), Problem> {
        c.word("a source kind")?;
        let id = c.word("a vizier case id")?;
        if !is_vizier_id(id) {
            return err(
                line,
                format!("source vizier {id:?}: a path-like id of a-z, A-Z, 0-9 and . _ - /"),
            );
        }
        self.vizier.push(Lined {
            line,
            item: id.to_string(),
        });
        Ok(())
    }

    fn finish(self) -> Result<Scenario, Problem> {
        let name = self.name.ok_or_else(|| Problem {
            line: 0,
            msg: "no scenario line".into(),
        })?;
        if self.cites.is_empty() {
            return err(0, "no cites line: a scenario proves at least one CR id");
        }
        let source = self.source.ok_or_else(|| Problem {
            line: 0,
            msg: "no source line".into(),
        })?;
        let seats = self.seats.ok_or_else(|| Problem {
            line: 0,
            msg: "no seats line".into(),
        })?;
        let defs = self.defs;
        // An `oracle` card table is all or nothing: the program is the real one.
        if defs.iter().any(|d| d.item.oracle.is_some())
            && let Some(d) = defs.iter().find(|d| d.item.oracle.is_none())
        {
            return err(
                d.line,
                format!(
                    "def {:?}: a scenario with an oracle def has only oracle defs",
                    d.item.name
                ),
            );
        }
        Ok(Scenario {
            name,
            cites: self.cites,
            source,
            vizier: self.vizier,
            seats,
            format: self.format.unwrap_or_else(|| "duel".into()),
            start: self.start,
            budget: self.budget,
            tags: self.tags,
            engine_only: self.engine_only,
            defs,
            setup: self.setup,
            steps: self.steps,
        })
    }
}

/// A vizier case id: a relative, path-like string of `[A-Za-z0-9._/-]`, at most
/// 200 bytes, no empty or `.`/`..` segment. Nothing else of the case is kept.
fn is_vizier_id(w: &str) -> bool {
    !w.is_empty()
        && w.len() <= 200
        && w.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-' | b'/'))
        && w.split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

/// A CR id argument that must be well-formed.
fn cr_id_arg(line: u32, c: &mut Cur, what: &str) -> Result<String, Problem> {
    let id = c.word(what)?;
    if !is_cr_id(id) {
        return err(line, format!("not a CR id: {id:?}"));
    }
    Ok(id.to_string())
}

/// The arguments of a `source` line.
fn source_line(line: u32, c: &mut Cur) -> Result<Source, Problem> {
    let kind = c.word("a source kind")?;
    Ok(match kind {
        "cr-rule" => Source::CrRule(cr_id_arg(
            line,
            c,
            "the CR id the scenario is written from",
        )?),
        "cr-example" => Source::CrExample(cr_id_arg(line, c, "the CR id holding the example")?),
        "ruling" => Source::Ruling(c.string("a ruling reference")?),
        "import" => Source::Import(c.string("an import case id")?),
        "fuzz" => Source::Fuzz(c.string("a repro id")?),
        "test" => Source::Test(c.string("the former test name")?),
        _ => {
            return err(
                line,
                format!(
                    "source {kind:?}: one of cr-rule, cr-example, ruling, import, fuzz, test, vizier"
                ),
            );
        }
    })
}
