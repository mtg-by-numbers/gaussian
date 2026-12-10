//! `gx-oracle::vizier::case`: a language-5 case read into what gaussian can
//! set up and drive ([docs/compliance.md](../../../../docs/compliance.md#reading-a-case)).
//!
//! Everything the reader does not know is refused here, before a game is
//! built: a capability gaussian lacks is [`Code::Unsupported`](super::Code)
//! under a counted kind, and a malformed case is invalid. Defaults follow the
//! isolated profile: life 20, turn 1 in the precombat main phase, the first
//! acting player active and holding priority.

use super::Refusal;
use super::text::{Stmt, Tok, items, lex, statements};

/// A zone a fixture card starts in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Zone {
    #[default]
    Library,
    Hand,
    Graveyard,
    Battlefield,
    Exile,
    Command,
}

/// One card of the starting state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// The Oracle id, lowercase canonical form.
    pub oracle: String,
    pub alias: String,
    pub owner: usize,
    pub controller: Option<usize>,
    pub zone: Zone,
    pub tapped: bool,
    pub damage: u32,
    pub counters: Vec<(String, u32)>,
    /// Controlled since the current turn began (summoning sick).
    pub sick: bool,
}

/// What a target or an attack names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Player(usize),
    Object(String),
}

/// What a list answer to `choose` names: zero or more objects or players, or
/// one-based positions in the offered list (CR 608.2d, 700.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickList {
    Targets(Vec<Target>),
    Ordinals(Vec<u32>),
}

/// One fixture action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Pass(usize),
    Cast {
        by: usize,
        card: String,
        targets: Vec<Target>,
        modes: Vec<u32>,
        x: Option<u32>,
        hold: bool,
    },
    Activate {
        by: usize,
        source: String,
        ability: u32,
        targets: Vec<Target>,
        costs: Vec<(&'static str, String)>,
        producing: Option<String>,
        x: Option<u32>,
        hold: bool,
    },
    Play {
        by: usize,
        card: String,
    },
    Attack {
        by: usize,
        attackers: Vec<String>,
        at: Target,
        hold: bool,
    },
    Block {
        by: usize,
        pairs: Vec<(String, String)>,
        hold: bool,
    },
    Choose {
        by: usize,
        value: Target,
    },
    /// A list answer (`[]`, `[$a, $b]`, `[1, 3]`): one pick-list choice, never
    /// a run of yes/no answers (CR 608.2d, 700.2).
    ChooseMany {
        by: usize,
        picks: PickList,
    },
    /// An ordered list answer (`ordered []`, `ordered [$a, $b]`,
    /// `ordered [2, 1]`): simultaneous-trigger placement (CR 603.3b) or an
    /// ordered pick list (scry, surveil, library placement; CR 401.4, 701.22,
    /// 701.25).
    ChooseOrdered {
        by: usize,
        picks: PickList,
    },
    /// A number answer: an announced value, a count, a number to name.
    ChooseNumber {
        by: usize,
        n: i64,
    },
    /// A word answer: a colour, a creature type, an offered option's
    /// name, or `true` / `false` for a yes-or-no choice.
    ChooseWord {
        by: usize,
        word: String,
    },
    Concede(usize),
    /// `checkpoint`: the state saved and restored before the next action.
    Checkpoint,
    /// `assert_replay`: the state equals a replay of the actions before it.
    AssertReplay,
}

/// A whole case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Case {
    pub id: String,
    /// Player labels in label order; the index is the seat.
    pub labels: Vec<String>,
    pub life: Vec<(usize, i64)>,
    pub cards: Vec<Card>,
    /// `(seat, [(colour word, units)])`.
    pub mana: Vec<(usize, Vec<(String, u32)>)>,
    pub turn_number: u32,
    pub active: usize,
    /// The profile's phase and step words.
    pub phase: String,
    pub step: String,
    pub priority: usize,
    pub actions: Vec<Act>,
}

/// Colour words a pool may hold.
pub const COLOURS: [&str; 6] = ["white", "blue", "black", "red", "green", "colorless"];

fn uns(kind: &'static str, s: &Stmt) -> Refusal {
    Refusal::unsupported(kind, format!("{:?}", s.atoms.first()))
}

/// Reads a case.
pub fn read(src: &str) -> Result<Case, Refusal> {
    let all = statements(&lex(src)?)?;
    let mut case = Case {
        turn_number: 1,
        phase: "precombat_main".into(),
        step: "none".into(),
        ..Case::default()
    };
    let mut labels: Vec<String> = vec!["A".into(), "B".into()];
    let (mut state, mut actions) = (None, None);
    for s in &all {
        match (s.word(0), &s.block) {
            (Some("compliance"), None) => match s.atoms.get(2) {
                Some(Tok::Int(5)) => {}
                Some(Tok::Int(v)) => {
                    return Err(Refusal::unsupported(
                        "lang:version",
                        format!("compliance {v}"),
                    ));
                }
                _ => return Err(Refusal::invalid("compliance")),
            },
            (Some("id"), None) => match s.atoms.get(2) {
                Some(Tok::Str(v)) => case.id.clone_from(v),
                _ => return Err(Refusal::invalid("id")),
            },
            (Some("defaults"), None) if s.word(2) != Some("isolated_action_v3") => {
                return Err(Refusal::unsupported(
                    "lang:profile",
                    format!("{:?}", s.atoms.get(2)),
                ));
            }
            (
                Some(
                    "case" | "rules" | "oracle" | "defaults" | "format" | "seed" | "tags"
                    | "covers",
                ),
                None,
            ) => {}
            (Some("definitions"), Some(_)) => return Err(uns("lang:definitions", s)),
            (Some("template"), Some(_)) => return Err(uns("lang:template", s)),
            (Some("state"), Some(b)) => state = Some(statements(b)?),
            (Some("actions"), Some(b)) => actions = Some(statements(b)?),
            _ => {
                return Err(Refusal::invalid(format!(
                    "header statement {:?}",
                    s.atoms.first()
                )));
            }
        }
    }
    let (Some(state), Some(actions)) = (state, actions) else {
        return Err(Refusal::invalid("a case needs state and actions"));
    };
    if case.id.is_empty() {
        return Err(Refusal::invalid("a case needs an id"));
    }
    collect_labels(&all, &mut labels);
    labels.sort();
    labels.dedup();
    let seat = |w: &str| labels.iter().position(|l| l == w);
    let mut r = Reader {
        case,
        seat: &seat,
        turn: None,
        prio: None,
        first: None,
    };
    for s in &state {
        r.state(s)?;
    }
    for s in &actions {
        r.action(s)?;
    }
    let first = r.first.unwrap_or(0);
    let (turn, prio) = (r.turn, r.prio);
    let mut case = r.case;
    case.active = turn.unwrap_or(first);
    case.priority = prio.unwrap_or(first);
    case.labels = labels;
    Ok(case)
}

/// Every word that is a player label (one uppercase letter) anywhere in the
/// case: player blocks, owners, actors, targets.
fn collect_labels(all: &[Stmt], out: &mut Vec<String>) {
    fn walk(toks: &[Tok], out: &mut Vec<String>) {
        for t in toks {
            match t {
                Tok::Word(w) if w.len() == 1 && w.as_bytes()[0].is_ascii_uppercase() => {
                    out.push(w.clone())
                }
                Tok::Group(_, inner) => walk(inner, out),
                _ => {}
            }
        }
    }
    for s in all
        .iter()
        .filter(|s| matches!(s.word(0), Some("state" | "actions")))
    {
        walk(s.block.as_deref().unwrap_or(&[]), out);
    }
}

struct Reader<'a> {
    case: Case,
    seat: &'a dyn Fn(&str) -> Option<usize>,
    turn: Option<usize>,
    prio: Option<usize>,
    /// The first action's actor: active and holding priority by default.
    first: Option<usize>,
}

impl Reader<'_> {
    fn player(&self, t: Option<&Tok>) -> Result<usize, Refusal> {
        match t {
            Some(Tok::Word(w)) => {
                (self.seat)(w).ok_or_else(|| Refusal::invalid(format!("player {w}")))
            }
            t => Err(Refusal::invalid(format!("a player, not {t:?}"))),
        }
    }

    fn target(&self, t: &[Tok]) -> Result<Target, Refusal> {
        match t {
            [Tok::Alias(a)] => Ok(Target::Object(a.clone())),
            [Tok::Word(_)] => Ok(Target::Player(self.player(t.first())?)),
            _ => Err(Refusal::unsupported("action:target-form", format!("{t:?}"))),
        }
    }

    fn state(&mut self, s: &Stmt) -> Result<(), Refusal> {
        let a = &s.atoms;
        match (s.word(0), s.block.as_deref()) {
            (Some("player"), Some(b)) => {
                let p = self.player(a.get(1))?;
                for kv in statements(b)? {
                    match (kv.word(0), kv.atoms.get(2)) {
                        (Some("life"), Some(Tok::Int(v))) => self.case.life.push((p, *v)),
                        (Some(k), _) => {
                            return Err(Refusal::unsupported("state:player", k.to_string()));
                        }
                        _ => return Err(Refusal::invalid("player field")),
                    }
                }
                Ok(())
            }
            (Some("card"), b) => self.card(a, b, None),
            (Some("zone"), Some(b)) => {
                // `zone P.library bottom_to_top { card oracle "ID" as $x; ... }`
                let p = self.player(a.get(1))?;
                if a.get(2..)
                    != Some(
                        &[
                            Tok::Sym("."),
                            Tok::Word("library".into()),
                            Tok::Word("bottom_to_top".into()),
                        ][..],
                    )
                {
                    return Err(uns("state:zone", s));
                }
                for c in statements(b)?.iter().rev() {
                    self.card(&c.atoms, None, Some(p))?;
                }
                Ok(())
            }
            (Some("mana"), Some(b)) if a.get(2) == Some(&Tok::Sym("=")) => {
                let p = self.player(a.get(1))?;
                let mut units = Vec::new();
                for it in items(b) {
                    match it {
                        [Tok::Word(c), Tok::Sym(":"), Tok::Int(n)]
                            if COLOURS.contains(&c.as_str()) && *n >= 0 =>
                        {
                            units.push((
                                c.clone(),
                                u32::try_from(*n).map_err(|_| Refusal::invalid("mana"))?,
                            ));
                        }
                        _ => {
                            return Err(Refusal::unsupported("state:mana-kind", format!("{it:?}")));
                        }
                    }
                }
                self.case.mana.push((p, units));
                Ok(())
            }
            (Some("turn"), Some(b)) => self.turn(b),
            (Some("priority"), Some(b)) => {
                for kv in statements(b)? {
                    match (kv.word(0), kv.atoms.get(2)) {
                        (Some("holder" | "started_with"), t) => self.prio = Some(self.player(t)?),
                        (Some("passed"), Some(Tok::Group('[', l))) if l.is_empty() => {}
                        (Some(k), _) => {
                            return Err(Refusal::unsupported("state:priority", k.to_string()));
                        }
                        _ => return Err(Refusal::invalid("priority field")),
                    }
                }
                Ok(())
            }
            _ => Err(uns("state:statement", s)),
        }
    }

    fn turn(&mut self, b: &[Tok]) -> Result<(), Refusal> {
        for kv in statements(b)? {
            match (kv.word(0), kv.atoms.get(2)) {
                (Some("number"), Some(Tok::Int(n))) => {
                    self.case.turn_number =
                        u32::try_from(*n).map_err(|_| Refusal::invalid("turn number"))?;
                }
                (Some("active"), t) => self.turn = Some(self.player(t)?),
                (Some("phase"), Some(Tok::Word(w))) => self.case.phase.clone_from(w),
                (Some("step"), Some(Tok::Word(w))) => self.case.step.clone_from(w),
                // The upcoming turns follow seat order unless a case changes it.
                (Some("upcoming"), Some(Tok::Group('[', _))) => {}
                (Some(k), _) => return Err(Refusal::unsupported("state:turn", k.to_string())),
                _ => return Err(Refusal::invalid("turn field")),
            }
        }
        Ok(())
    }

    /// `card oracle "ID" as $x { owner = P; ... }`, or a library entry.
    fn card(
        &mut self,
        a: &[Tok],
        b: Option<&[Tok]>,
        library: Option<usize>,
    ) -> Result<(), Refusal> {
        let (oracle, alias) = match a {
            [
                Tok::Word(c),
                Tok::Word(o),
                Tok::Str(id),
                Tok::Word(w),
                Tok::Alias(x),
            ] if c == "card" && o == "oracle" && w == "as" => (id, x),
            [Tok::Word(c), Tok::Str(_), ..] if c == "card" => {
                return Err(Refusal::unsupported("lang:card-name", "a card by name"));
            }
            _ => return Err(Refusal::unsupported("state:card-form", format!("{a:?}"))),
        };
        check_uuid(oracle)?;
        let mut c = Card {
            oracle: oracle.clone(),
            alias: alias.clone(),
            owner: library.unwrap_or(0),
            ..Card::default()
        };
        let mut owner = library.is_some();
        for kv in statements(b.unwrap_or(&[]))? {
            let v = kv.atoms.get(2..).unwrap_or(&[]);
            match (kv.word(0), v) {
                (Some("owner"), _) => (c.owner, owner) = (self.player(v.first())?, true),
                (Some("controller"), _) => c.controller = Some(self.player(v.first())?),
                (Some("zone"), _) => c.zone = self.zone(v)?,
                (Some("tapped"), [Tok::Word(t)]) => c.tapped = t == "true",
                (Some("damage"), [Tok::Int(n)]) => {
                    c.damage = u32::try_from(*n).map_err(|_| Refusal::invalid("damage"))?
                }
                (Some("controlled_since"), [Tok::Word(w)]) if w == "before_current_turn" => {}
                (Some("controlled_since"), [Tok::Word(w)]) if w == "current_turn" => c.sick = true,
                (Some("counters"), []) => {
                    for it in items(kv.block.as_deref().unwrap_or(&[])) {
                        match it {
                            [Tok::Str(k), Tok::Sym(":"), Tok::Int(n)] if *n >= 0 => {
                                c.counters.push((
                                    k.clone(),
                                    u32::try_from(*n).map_err(|_| Refusal::invalid("counter"))?,
                                ));
                            }
                            _ => return Err(Refusal::invalid("counters")),
                        }
                    }
                }
                (Some(k), _) => return Err(Refusal::unsupported("state:card", k.to_string())),
                _ => return Err(Refusal::invalid("card field")),
            }
        }
        if !owner {
            return Err(Refusal::invalid(format!("${alias} has no owner")));
        }
        if c.zone == Zone::Battlefield && c.controller.is_none() {
            c.controller = Some(c.owner);
        }
        self.case.cards.push(c);
        Ok(())
    }

    fn zone(&self, v: &[Tok]) -> Result<Zone, Refusal> {
        let (w, p) = match v {
            [Tok::Word(w)] => (w, None),
            [Tok::Word(p), Tok::Sym("."), Tok::Word(w)] => (w, Some(p)),
            _ => return Err(Refusal::invalid(format!("zone {v:?}"))),
        };
        if let Some(p) = p {
            (self.seat)(p).ok_or_else(|| Refusal::invalid(format!("zone of {p}")))?;
        }
        Ok(match w.as_str() {
            "library" => Zone::Library,
            "hand" => Zone::Hand,
            "graveyard" => Zone::Graveyard,
            "battlefield" => Zone::Battlefield,
            "exile" => Zone::Exile,
            "command" => Zone::Command,
            other => return Err(Refusal::unsupported("state:zone", other.to_string())),
        })
    }
}

/// An Oracle id: lowercase 8-4-4-4-12 hexadecimal.
pub fn check_uuid(id: &str) -> Result<(), Refusal> {
    let parts: Vec<&str> = id.split('-').collect();
    let ok = parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts.iter().all(|p| {
            p.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        });
    if ok {
        Ok(())
    } else {
        Err(Refusal::invalid(format!("Oracle id {id:?}")))
    }
}

mod act;
