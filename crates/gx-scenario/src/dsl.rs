//! `gx-scenario::dsl`: the scenario language, parsed by hand into a typed AST.
//!
//! Design: [16-scenarios.md](../../../docs/hld/16-scenarios.md) (LLD, Data: the
//! grammar); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A scenario file is line-oriented: one statement per line, `#` starts a
//! comment, `[setup]`, `[actions]` and `[expect]` switch sections. Every error
//! carries its 1-based line number. Parsing is tooling: it allocates freely and
//! never runs on an armed thread.

mod def;
mod tokens;
mod words;

pub use def::{Activated, Def, LAYOUTS, SUPERTYPES, TYPES, TargetKind, Triggered, Where};
use std::collections::BTreeSet;
use std::fmt;
pub use tokens::TokenWords;
pub use words::{
    Aim, EffectScope, FilterWords, LegWord, Owner, Scope, SubEffect, SubOp, SubStatic,
};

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

/// An argument of an action or a card flag list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Handle(String),
    Seat(Seat),
    Int(i64),
    Word(String),
    Name(String),
    Mana(String),
}

/// A setup statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    Life(Seat, i64),
    /// `card SEAT ZONE "Name" [xN] [as @h] {flag}`. Library cards are listed top first.
    Card {
        owner: Seat,
        zone: Zone,
        name: String,
        copies: u32,
        handle: Option<String>,
        flags: Vec<Flag>,
    },
    /// `commander SEAT "Name" [ZONE] [as @h]`: the card with the commander
    /// marker, in the command zone unless a zone is named.
    Commander {
        owner: Seat,
        name: String,
        handle: Option<String>,
        zone: Zone,
    },
    /// `turn SEAT STEP [number N]`: the active seat and step.
    Turn {
        seat: Seat,
        step: String,
        number: u32,
    },
    /// `priority SEAT`.
    Priority(Seat),
    /// A `tape` result in `[setup]`: queued before the engine's setup runs.
    Tape(TapeEntry),
    /// `mana SEAT MANA`: units in the seat's pool, `{N}` as N colourless.
    Mana(Seat, String),
}

/// A flag on a `card` statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flag {
    Tapped,
    FaceDown,
    Sick,
    /// `counter KIND N`.
    Counter(String, u32),
    /// `controller SEAT`, when it differs from the owner.
    Controller(Seat),
    /// `damage N`: damage marked on the permanent (CR 120.3).
    Damage(u32),
    /// `deathtouched`: dealt damage by a source with deathtouch (CR 704.5h).
    Deathtouched,
    /// `token`: the object is a token (CR 111.1).
    Token,
    /// `attached @h`: attached to the handle's permanent, bound on an
    /// earlier setup line, through an `Attach` event (CR 701.3a).
    Attached(String),
}

/// An action at a decision: `SEAT VERB {ARG}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub seat: Seat,
    pub verb: Verb,
    pub args: Vec<Arg>,
}

/// The decisions a scenario can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Pass,
    Play,
    Cast,
    Activate,
    Choose,
    Attack,
    Block,
    Order,
    Keep,
    Mulligan,
    Concede,
    /// Pass priority until the named step of the named seat's turn.
    PassTo,
    /// Run one op directly, as from a resolving effect this seat controls.
    Op,
}

impl Verb {
    fn parse(s: &str) -> Option<Verb> {
        Some(match s {
            "pass" => Verb::Pass,
            "play" => Verb::Play,
            "cast" => Verb::Cast,
            "activate" => Verb::Activate,
            "choose" => Verb::Choose,
            "attack" => Verb::Attack,
            "block" => Verb::Block,
            "order" => Verb::Order,
            "keep" => Verb::Keep,
            "mulligan" => Verb::Mulligan,
            "concede" => Verb::Concede,
            "pass-to" => Verb::PassTo,
            "op" => Verb::Op,
            _ => return None,
        })
    }
}

/// An expected fact, checked at the point it appears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    Life(Seat, i64),
    /// `count SEAT ZONE N`.
    Count(Seat, Zone, u32),
    /// `zone @h ZONE`: where the card the handle named is now.
    Zone(String, Zone),
    /// `stale @h`: the handle's object reference no longer resolves (CR 400.7).
    Stale(String),
    /// `live @h`: it still resolves.
    Live(String),
    /// `events KIND N`: events of this kind since the first action.
    Events(String, u32),
    /// `decision SEAT KIND [STEP]`: the pending decision, its kind and,
    /// when given, the step it is posed in.
    Decision(Seat, String, Option<String>),
    /// `decision none`: no decision is pending (the game is over).
    NoDecision,
    /// `pool SEAT N`: mana units in the seat's pool.
    Pool(Seat, u32),
    Lost(Seat),
    Alive(Seat),
    Tapped(String),
    Untapped(String),
    Counter(String, String, u32),
    Damage(String, u32),
    Power(String, i64),
    Toughness(String, i64),
    /// `tape-empty`: every recorded random result was consumed.
    TapeEmpty,
    /// `mode @h N`: the mode the spell the handle's card became announced (CR 601.2b).
    Mode(String, u32),
    /// `share @h I N`: that spell's share for target I, from 0 (CR 601.2d).
    Share(String, u32, u32),
    /// `library SEAT @h...`: the seat's library starts with these cards, top first.
    Library(Seat, Vec<String>),
    /// `attacking @h`, `blocking @h`, `blocked @h`, `out-of-combat @h`:
    /// the permanent's combat role (CR 506.4, 509.1h).
    Combat(String, CombatFact),
    /// `castable @h`, `not-castable @h`: whether the pending priority
    /// decision lists casting the handle's card (CR 117.1a, 307.1).
    Castable(String, bool),
    /// `offered VERB ARG...`, `not-offered VERB ARG...`: whether the pending
    /// decision lists that answer: `attack @h SEAT|@w`, `block @b @a` or
    /// `activate @h [N]` (CR 302.6, 508.1a, 509.1a, 702).
    Offered(bool, Verb, Vec<Arg>),
    /// `poison SEAT N`: the seat's poison counters (CR 122.1f, 120.3b).
    Poison(Seat, u32),
    /// `cmd-damage SEAT @h N`: combat damage the seat was dealt by that
    /// commander this game, its damage-matrix cell (CR 903.10a).
    CmdDamage(Seat, String, u32),
    /// `winner SEAT`, `winner none`: the game's winners are that seat, or
    /// none (a draw, CR 104.4a); read from the seat header's `winners`.
    Winner(Option<Seat>),
    /// `attached @a @h`: the first handle's permanent is attached to the
    /// second's (CR 701.3a, 303.4b, 301.5a).
    AttachedTo(String, String),
    /// `unattached @a`: the handle's permanent is attached to nothing
    /// (CR 701.3d, 704.5n, 704.5p).
    Unattached(String),
    /// `deck SEAT VERDICT`: the seat's deck check, `legal` or its first
    /// failure (`size`, `copies`, `identity`, `commander`; CR 903.5).
    Deck(Seat, String),
    /// `controller @h SEAT`: the store's controller of the handle's card,
    /// wherever it is now, is that seat (CR 108.4, 110.2a, 613.1b).
    Controller(String, Seat),
    /// `subtype @h NAME`, `not-subtype @h NAME`: whether the permanent has
    /// that subtype now, after layer 4 (CR 205.3a, 613.1d).
    Subtype(String, String, bool),
}

/// A combat fact a scenario checks (10-combat).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatFact {
    /// An attacking creature (CR 508.1).
    Attacking,
    /// A blocking creature (CR 509.1).
    Blocking,
    /// An attacking creature that is blocked, even with no blocker left (CR 509.1h).
    Blocked,
    /// Neither attacking nor blocking (CR 506.4, 511.3).
    OutOfCombat,
}

/// One body statement, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Act(Action),
    Tape(TapeEntry),
    Expect(Expect),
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
    pub seats: u8,
    pub format: String,
    pub start: Start,
    pub budget: u32,
    pub tags: Vec<String>,
    /// The card table: `def` lines, in file order.
    pub defs: Vec<Lined<Def>>,
    pub setup: Vec<Lined<Setup>>,
    pub steps: Vec<Lined<Step>>,
}

impl Scenario {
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

struct Cur<'a> {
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

fn parse_seat(w: &str) -> Option<Seat> {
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

/// Parses a scenario file. Stops at the first error.
pub fn parse(text: &str) -> Result<Scenario, Problem> {
    let mut name: Option<String> = None;
    let mut cites = Vec::new();
    let mut source: Option<Source> = None;
    let mut seats: Option<u8> = None;
    let mut format: Option<String> = None;
    let mut start = Start::Play;
    let mut budget = DEFAULT_BUDGET;
    let mut tags = Vec::new();
    let mut defs = Vec::new();
    let mut setup = Vec::new();
    let mut steps = Vec::new();
    let mut section = Section::Header;
    let mut seen_setup = false;
    let mut once: BTreeSet<String> = BTreeSet::new();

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
            section = match w.as_str() {
                "[setup]" if !seen_setup && section == Section::Header => {
                    seen_setup = true;
                    Section::Setup
                }
                "[setup]" => return err(line, "[setup] comes once, right after the header"),
                // 16 "Grammar": `file := header "[setup]" setup* body*`.
                "[actions]" | "[expect]" if !seen_setup => {
                    return err(line, format!("{w} before [setup]"));
                }
                "[actions]" => Section::Actions,
                "[expect]" => Section::Expect,
                _ => return err(line, format!("unknown section {w}")),
            };
            continue;
        }
        let mut c = Cur {
            line,
            toks: &toks,
            i: 0,
        };
        match section {
            Section::Header => {
                let kw = c.word("a header keyword")?;
                if name.is_none() && kw != "scenario" {
                    return err(line, "the scenario line comes first");
                }
                match kw {
                    "scenario" => {
                        if name.is_some() {
                            return err(line, "a second scenario line");
                        }
                        let n = c.word("a scenario name")?;
                        if !is_name_word(n) {
                            return err(line, format!("scenario name {n:?}: a-z, 0-9 and -"));
                        }
                        name = Some(n.to_string());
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
                            cites.push(Lined {
                                line,
                                item: id.to_string(),
                            });
                        }
                    }
                    "source" => {
                        if source.is_some() {
                            return err(line, "a second source line");
                        }
                        let kind = c.word("a source kind")?;
                        source = Some(match kind {
                            "cr-rule" => {
                                let id = c.word("the CR id the scenario is written from")?;
                                if !is_cr_id(id) {
                                    return err(line, format!("not a CR id: {id:?}"));
                                }
                                Source::CrRule(id.to_string())
                            }
                            "cr-example" => {
                                let id = c.word("the CR id holding the example")?;
                                if !is_cr_id(id) {
                                    return err(line, format!("not a CR id: {id:?}"));
                                }
                                Source::CrExample(id.to_string())
                            }
                            "ruling" => Source::Ruling(c.string("a ruling reference")?),
                            "import" => Source::Import(c.string("an import case id")?),
                            "fuzz" => Source::Fuzz(c.string("a repro id")?),
                            "test" => Source::Test(c.string("the former test name")?),
                            _ => {
                                return err(
                                    line,
                                    format!(
                                        "source {kind:?}: one of cr-rule, cr-example, ruling, import, fuzz, test"
                                    ),
                                );
                            }
                        });
                    }
                    "seats" if seats.is_some() => return err(line, "a second seats line"),
                    "seats" => {
                        let n = c.uint("a seat count")?;
                        if !(2..=8).contains(&n) {
                            return err(line, format!("seats {n}: 2 to 8"));
                        }
                        seats = Some(n as u8);
                    }
                    "format" if format.is_some() => return err(line, "a second format line"),
                    "format" => {
                        let f = c.word("a format")?;
                        if !is_name_word(f) {
                            return err(line, format!("format {f:?}: a-z, 0-9 and -"));
                        }
                        format = Some(f.to_string());
                    }
                    "start" | "budget" if !once.insert(kw.to_string()) => {
                        return err(line, format!("a second {kw} line"));
                    }
                    "start" => {
                        start = match c.word("play or game")? {
                            "play" => Start::Play,
                            "game" => Start::Game,
                            w => return err(line, format!("start {w:?}: play or game")),
                        }
                    }
                    "budget" => {
                        budget = c.uint("a transition budget")?;
                        if budget == 0 {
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
                            tags.push(t.to_string());
                        }
                    }
                    "def" => defs.push(Lined {
                        line,
                        item: def::def(&mut c)?,
                    }),
                    _ => return err(line, format!("unknown header keyword {kw:?}")),
                }
                c.end()?;
            }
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
                setup.push(Lined { line, item });
            }
            Section::Actions => {
                let item = if c.peek_word() == Some("tape") {
                    c.i += 1;
                    Step::Tape(tape(&mut c)?)
                } else {
                    Step::Act(action(&mut c)?)
                };
                c.end()?;
                steps.push(Lined { line, item });
            }
            Section::Expect => {
                let item = Step::Expect(expect(&mut c)?);
                c.end()?;
                steps.push(Lined { line, item });
            }
        }
    }
    let name = name.ok_or_else(|| Problem {
        line: 0,
        msg: "no scenario line".into(),
    })?;
    if cites.is_empty() {
        return err(0, "no cites line: a scenario proves at least one CR id");
    }
    let source = source.ok_or_else(|| Problem {
        line: 0,
        msg: "no source line".into(),
    })?;
    let seats = seats.ok_or_else(|| Problem {
        line: 0,
        msg: "no seats line".into(),
    })?;
    Ok(Scenario {
        name,
        cites,
        source,
        seats,
        format: format.unwrap_or_else(|| "duel".into()),
        start,
        budget,
        tags,
        defs,
        setup,
        steps,
    })
}

fn setup_stmt(c: &mut Cur<'_>) -> Result<Setup, Problem> {
    let line = c.line;
    let kw = c.word("a setup keyword")?;
    Ok(match kw {
        "life" => Setup::Life(c.seat()?, c.int("a life total")?),
        "card" => {
            let owner = c.seat()?;
            let zone = c.zone()?;
            let name = c.string("a card name")?;
            let mut copies = 1;
            let mut handle = None;
            let mut flags = Vec::new();
            while let Some(w) = c.peek_word() {
                c.i += 1;
                match w {
                    // 16 "Grammar": `["x" N]`, two tokens.
                    "x" => {
                        copies = c.uint("a number of copies after x")?;
                        if copies == 0 {
                            return err(line, "copies x 0");
                        }
                    }
                    "as" => handle = Some(c.handle()?),
                    "tapped" => flags.push(Flag::Tapped),
                    "face-down" => flags.push(Flag::FaceDown),
                    "sick" => flags.push(Flag::Sick),
                    "counter" => {
                        let k = c.word("a counter kind")?.to_string();
                        flags.push(Flag::Counter(k, c.uint("a counter number")?));
                    }
                    "controller" => flags.push(Flag::Controller(c.seat()?)),
                    "damage" => flags.push(Flag::Damage(c.uint("damage")?)),
                    "deathtouched" => flags.push(Flag::Deathtouched),
                    "token" => flags.push(Flag::Token),
                    "attached" => flags.push(Flag::Attached(c.handle()?)),
                    _ => return err(line, format!("unknown card flag {w:?}")),
                }
            }
            if handle.is_some() && copies > 1 {
                return err(line, "a handle names one card: drop xN or the handle");
            }
            Setup::Card {
                owner,
                zone,
                name,
                copies,
                handle,
                flags,
            }
        }
        "commander" => {
            let owner = c.seat()?;
            let name = c.string("a card name")?;
            let zone = c.peek_word().and_then(Zone::parse).unwrap_or(Zone::Command);
            c.i += usize::from(c.peek_word().and_then(Zone::parse).is_some());
            let handle = if c.peek_word() == Some("as") {
                c.i += 1;
                Some(c.handle()?)
            } else {
                None
            };
            Setup::Commander {
                owner,
                name,
                handle,
                zone,
            }
        }
        "turn" => {
            let seat = c.seat()?;
            let step = c.word("a step")?;
            if !STEPS.contains(&step) {
                return err(line, format!("not a step: {step:?}"));
            }
            let mut number = 1;
            if c.peek_word() == Some("number") {
                c.i += 1;
                number = c.uint("a turn number")?;
            }
            Setup::Turn {
                seat,
                step: step.to_string(),
                number,
            }
        }
        "priority" => Setup::Priority(c.seat()?),
        "mana" => {
            let s = c.seat()?;
            let m = c.word("mana")?;
            if !is_mana(m) {
                return err(line, format!("bad mana {m:?}"));
            }
            Setup::Mana(s, m.to_string())
        }
        _ => return err(line, format!("unknown setup keyword {kw:?}")),
    })
}

fn tape(c: &mut Cur<'_>) -> Result<TapeEntry, Problem> {
    let line = c.line;
    let kind = c.word("a tape kind")?;
    Ok(match kind {
        "coin" => match c.word("heads or tails")? {
            "heads" => TapeEntry::Coin(true),
            "tails" => TapeEntry::Coin(false),
            w => return err(line, format!("coin {w:?}: heads or tails")),
        },
        "die" => {
            let sides = c.uint("die sides")?;
            let value = c.uint("a die result")?;
            if sides == 0 || value == 0 || value > sides {
                return err(line, format!("die {sides} {value}: result in 1..={sides}"));
            }
            TapeEntry::Die { sides, value }
        }
        "pick" => {
            let bound = c.uint("a bound")?;
            let value = c.uint("a pick")?;
            if value >= bound {
                return err(line, format!("pick {bound} {value}: pick in 0..{bound}"));
            }
            TapeEntry::Pick { bound, value }
        }
        "shuffle" => {
            let seat = c.seat()?;
            let mut order = Vec::new();
            while !c.done() {
                order.push(c.uint("a library position")?);
            }
            let mut sorted = order.clone();
            sorted.sort_unstable();
            if sorted.is_empty() || sorted.iter().enumerate().any(|(i, &p)| p as usize != i + 1) {
                return err(line, "shuffle order must be a permutation of 1..=n");
            }
            TapeEntry::Shuffle { seat, order }
        }
        "seating" => TapeEntry::Seating(c.seat()?),
        _ => {
            return err(
                line,
                format!("tape {kind:?}: one of coin, die, pick, shuffle, seating"),
            );
        }
    })
}

fn arg(c: &mut Cur<'_>) -> Result<Arg, Problem> {
    let line = c.line;
    if let Some(Tok::Str(_)) = c.toks.get(c.i) {
        return Ok(Arg::Name(c.string("a name")?));
    }
    let w = c.word("an argument")?;
    if let Some(h) = parse_handle(w) {
        return Ok(Arg::Handle(h));
    }
    if let Some(s) = parse_seat(w) {
        return Ok(Arg::Seat(s));
    }
    if let Ok(n) = w.parse::<i64>() {
        return Ok(Arg::Int(n));
    }
    if w.starts_with('{') {
        return if is_mana(w) {
            Ok(Arg::Mana(w.to_string()))
        } else {
            err(line, format!("bad mana {w:?}"))
        };
    }
    let ok = w
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'+' || b == b'/');
    if ok {
        Ok(Arg::Word(w.to_string()))
    } else {
        err(line, format!("bad argument {w:?}"))
    }
}

/// Mana in braces: `{2}{G}{W/U}{C}{X}`.
fn is_mana(w: &str) -> bool {
    let mut rest = w;
    if rest.is_empty() {
        return false;
    }
    while !rest.is_empty() {
        let Some(r) = rest.strip_prefix('{') else {
            return false;
        };
        let Some(end) = r.find('}') else {
            return false;
        };
        let sym = &r[..end];
        let ok = !sym.is_empty()
            && sym
                .bytes()
                .all(|b| b.is_ascii_digit() || b"WUBRGCXSP/".contains(&b));
        if !ok {
            return false;
        }
        rest = &r[end + 1..];
    }
    true
}

fn action(c: &mut Cur<'_>) -> Result<Action, Problem> {
    let line = c.line;
    let seat = c.seat()?;
    let v = c.word("a verb")?;
    let verb = Verb::parse(v).ok_or_else(|| Problem {
        line,
        msg: format!("unknown verb {v:?}"),
    })?;
    let mut args = Vec::new();
    while !c.done() {
        args.push(arg(c)?);
    }
    let shape_ok = match verb {
        Verb::Pass | Verb::Keep | Verb::Mulligan | Verb::Concede => args.is_empty(),
        Verb::Play => matches!(args.as_slice(), [Arg::Handle(_)]),
        Verb::Cast | Verb::Activate => matches!(args.first(), Some(Arg::Handle(_))),
        Verb::Choose | Verb::Order => !args.is_empty(),
        Verb::Attack => {
            matches!(
                args.as_slice(),
                [Arg::Handle(_), Arg::Seat(_) | Arg::Handle(_)]
            ) || is_done(&args)
        }
        Verb::Block => {
            matches!(args.as_slice(), [Arg::Handle(_), Arg::Handle(_)]) || is_done(&args)
        }
        Verb::PassTo => {
            matches!(args.as_slice(), [Arg::Seat(_), Arg::Word(s)] if STEPS.contains(&s.as_str()))
        }
        Verb::Op => matches!(args.first(), Some(Arg::Word(w)) if is_op_name(w)),
    };
    if !shape_ok {
        return err(
            line,
            format!("{v}: wrong arguments (see 16-scenarios, grammar)"),
        );
    }
    Ok(Action { seat, verb, args })
}

/// `attack done`, `block done`: the declaration is finished (16).
fn is_done(args: &[Arg]) -> bool {
    matches!(args, [Arg::Word(w)] if w == "done")
}

/// An op name of gx-prog's op set (16: `op NAME`, NAME from `gx-prog::op`).
pub fn is_op_name(w: &str) -> bool {
    gx_prog::op::Opcode::from_name(w).is_some()
}

/// An event kind name of 03's catalogue (`ZoneMove`, `LoseLife`).
pub fn is_event_name(w: &str) -> bool {
    (0..128u8)
        .filter_map(gx_state::event::EventKind::from_u8)
        .any(|k| k.name() == w)
}

/// `offered VERB ARG...`: `attack @h SEAT|@w`, `block @b @a`, `activate @h [N]`.
fn offered(c: &mut Cur<'_>, want: bool) -> Result<Expect, Problem> {
    let line = c.line;
    let verb = c.word("attack, block or activate")?;
    let h = c.handle()?;
    let (verb, rest) = match verb {
        "attack" => match c.peek_word() {
            Some(w) if w.starts_with('@') => (Verb::Attack, Arg::Handle(c.handle()?)),
            _ => (Verb::Attack, Arg::Seat(c.seat()?)),
        },
        "block" => (Verb::Block, Arg::Handle(c.handle()?)),
        "activate" if c.done() => (Verb::Activate, Arg::Int(0)),
        "activate" => (Verb::Activate, Arg::Int(c.int("an ability index")?)),
        v => return err(line, format!("offered {v:?}: attack, block or activate")),
    };
    Ok(Expect::Offered(want, verb, vec![Arg::Handle(h), rest]))
}

fn expect(c: &mut Cur<'_>) -> Result<Expect, Problem> {
    let line = c.line;
    let kw = c.word("an expectation")?;
    Ok(match kw {
        "life" => Expect::Life(c.seat()?, c.int("a life total")?),
        "count" => Expect::Count(c.seat()?, c.zone()?, c.uint("a count")?),
        "zone" => Expect::Zone(c.handle()?, c.zone()?),
        "stale" => Expect::Stale(c.handle()?),
        "live" => Expect::Live(c.handle()?),
        "events" => {
            let k = c.word("an event kind")?;
            if !is_event_name(k) {
                return err(line, format!("event kind {k:?}: UpperCamel, as in 03"));
            }
            Expect::Events(k.to_string(), c.uint("an event count")?)
        }
        "decision" if c.peek_word() == Some("none") => {
            c.i += 1;
            Expect::NoDecision
        }
        "decision" => {
            let s = c.seat()?;
            let k = c.word("a decision kind")?.to_string();
            let step = match c.peek_word() {
                Some(w) if STEPS.contains(&w) => {
                    c.i += 1;
                    Some(w.to_string())
                }
                _ => None,
            };
            Expect::Decision(s, k, step)
        }
        "pool" => Expect::Pool(c.seat()?, c.uint("mana units")?),
        "lost" => Expect::Lost(c.seat()?),
        "alive" => Expect::Alive(c.seat()?),
        "tapped" => Expect::Tapped(c.handle()?),
        "untapped" => Expect::Untapped(c.handle()?),
        "attacking" => Expect::Combat(c.handle()?, CombatFact::Attacking),
        "blocking" => Expect::Combat(c.handle()?, CombatFact::Blocking),
        "blocked" => Expect::Combat(c.handle()?, CombatFact::Blocked),
        "out-of-combat" => Expect::Combat(c.handle()?, CombatFact::OutOfCombat),
        "offered" | "not-offered" => offered(c, kw == "offered")?,
        "poison" => Expect::Poison(c.seat()?, c.uint("poison counters")?),
        "cmd-damage" => Expect::CmdDamage(c.seat()?, c.handle()?, c.uint("damage")?),
        "winner" if c.peek_word() == Some("none") => {
            c.i += 1;
            Expect::Winner(None)
        }
        "winner" => Expect::Winner(Some(c.seat()?)),
        "castable" => Expect::Castable(c.handle()?, true),
        "not-castable" => Expect::Castable(c.handle()?, false),
        "counter" => {
            let h = c.handle()?;
            let k = c.word("a counter kind")?.to_string();
            Expect::Counter(h, k, c.uint("a counter number")?)
        }
        "damage" => Expect::Damage(c.handle()?, c.uint("damage")?),
        "power" => Expect::Power(c.handle()?, c.int("power")?),
        "toughness" => Expect::Toughness(c.handle()?, c.int("toughness")?),
        "tape-empty" => Expect::TapeEmpty,
        "attached" => Expect::AttachedTo(c.handle()?, c.handle()?),
        "unattached" => Expect::Unattached(c.handle()?),
        w @ ("subtype" | "not-subtype") => {
            Expect::Subtype(c.handle()?, c.word("a subtype")?.into(), w == "subtype")
        }
        "deck" => Expect::Deck(c.seat()?, c.word("verdict")?.to_string()),
        "controller" => Expect::Controller(c.handle()?, c.seat()?),
        "mode" => Expect::Mode(c.handle()?, c.uint("a mode index")?),
        "library" => {
            let s = c.seat()?;
            let mut hs = vec![c.handle()?];
            while !c.done() {
                hs.push(c.handle()?);
            }
            Expect::Library(s, hs)
        }
        "share" => {
            let h = c.handle()?;
            Expect::Share(h, c.uint("a target index")?, c.uint("a share")?)
        }
        _ => return err(line, format!("unknown expectation {kw:?}")),
    })
}
