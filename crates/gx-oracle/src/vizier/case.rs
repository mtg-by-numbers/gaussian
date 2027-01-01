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
    /// The owner's commander (CR 903.3).
    pub commander: bool,
    /// Phased out on the battlefield (CR 702.26).
    pub phased_out: bool,
    /// Back face up on the battlefield (CR 712.9, 712.11).
    pub back_face: bool,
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

/// One step inside an open payment (CR 118.12, 601.2g, 601.2h).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Payment {
    Auto,
    Cancel,
    Commit,
    Spend(String),
    SpendFrom(String, String),
    /// `spend C for N`: the unit pays symbol `N` of the cost, from 0.
    SpendFor(String, u32),
    Activate {
        source: String,
        sacrifice: Option<String>,
    },
    /// `splice $card`: a card revealed to splice onto the spell being cast
    /// (CR 702.47a).
    Splice(String),
}

/// One `choice N = ...` inside a cast's `choosing { ... }` block (CR 601.2b).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CastChoice {
    /// `choice N = true` or `choice N = false` (kicker, buyback, gift decline).
    Bool(bool),
    /// `choice N = K` (multikicker count).
    Count(u32),
    /// `choice N = P` (gift opponent).
    Player(usize),
}

/// One fixture action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Pass(usize),
    Cast {
        by: usize,
        card: String,
        /// Optional spell alias from `cast $card as $spell`.
        alias: Option<String>,
        targets: Vec<Target>,
        /// The size of each `target_group`, in order (empty for `targeting`);
        /// a group that takes fewer than it allows is closed before the next.
        groups: Vec<usize>,
        modes: Vec<u32>,
        choices: Vec<(u32, CastChoice)>,
        costs: Vec<(&'static str, String)>,
        x: Option<u32>,
        /// `divisions N = [a, b]`: each target's share of a divided amount (CR 601.2d).
        divisions: Vec<u32>,
        hold: bool,
        /// `face back`: the other face (CR 712.8b); `prepared`: its prepare spell's copy (CR 723.3c).
        back: bool,
        prepared: bool,
    },
    Activate {
        by: usize,
        source: String,
        ability: u32,
        /// `ability granted $g slot N`: the object that gives the source its ability, whose N-th
        /// one `ability` is (CR 113.10a).
        granted: Option<String>,
        /// Optional alias from `creating $alias` (stack ability with `hold`,
        /// otherwise the created token).
        creating: Option<String>,
        targets: Vec<Target>,
        /// The size of each `target_group`, in order (empty for `targeting`).
        groups: Vec<usize>,
        /// `mode_group N = [mode K]`: the modes picked, one-based (CR 700.2).
        modes: Vec<u32>,
        /// `divisions N = [3, 2]`: each target's share of a divided amount (CR 601.2d).
        divisions: Vec<u32>,
        costs: Vec<(&'static str, String)>,
        producing: Option<String>,
        /// `producing white blue`: the colour of each mana after the first (CR 106.1b).
        more: Vec<String>,
        x: Option<u32>,
        /// `choice N = color C`: the colour a later `choose` gives it.
        colour: Option<String>,
        hold: bool,
    },
    Play {
        by: usize,
        card: String,
        back: bool,
    },
    Attack {
        by: usize,
        /// Each attacker with its own defender; `None` is the `at` target.
        attackers: Vec<(String, Option<Target>)>,
        at: Target,
        bands: Vec<Vec<String>>,
        hold: bool,
    },
    Block {
        by: usize,
        pairs: Vec<(String, String)>,
        hold: bool,
    },
    /// Combat damage assignment from one creature (`assign combat_damage
    /// from $src = [$b: 2, B: 1]`, CR 510.1c, 510.1d).
    Assign {
        by: usize,
        source: String,
        shares: Vec<(Target, u32)>,
        hold: bool,
    },
    Choose {
        by: usize,
        /// As for [`Act::ChooseWord`].
        of: String,
        value: Target,
    },
    /// A list answer (`[]`, `[$a, $b]`, `[1, 3]`): one pick-list choice (CR 608.2d, 700.2).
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
        /// As for [`Act::ChooseWord`].
        of: String,
        n: i64,
    },
    /// A word answer: a colour, a type, an option's name, or `true` / `false`.
    ChooseWord {
        by: usize,
        /// The object the choice is `for`: the source that asks, or whose replacement effect is meant.
        of: String,
        word: String,
    },
    /// `P payment ...`: one step inside an open payment (CR 118.12, 601.2g-h).
    Payment {
        by: usize,
        kind: Payment,
    },
    /// `P cancel decision`: declines an optional pending decision (CR 608.2d, 700.2).
    Cancel(usize),
    /// `choose ... = color_words a b` (or `basic_land_words`): one word per pending choice (CR 105.1, 205.3i).
    ChooseWords {
        by: usize,
        words: Vec<String>,
    },
    /// `dungeon "NAME"`: the dungeon a venture begins (CR 701.49a).
    ChooseDungeon {
        by: usize,
        name: String,
    },
    /// `division [$a:1, B:2]`: shares of a divided amount (CR 601.2d, 603.3d).
    ChooseDivision {
        by: usize,
        shares: Vec<(Target, u32)>,
    },
    /// `P begin_cast $card`: the cast opened and left at its first decision (CR 601.2).
    BeginCast {
        by: usize,
        card: String,
    },
    /// `P take special_action`: the end of an effect that lasts until its cost is paid (CR 116.2c).
    EndEffect(usize),
    Concede(usize),
    /// `P keep opening_hand` and `P mulligan`: the opening-hand decision (CR 103.5).
    Keep(usize),
    /// `P variables x = N, y = M`: the numbers a pending choice asks for, in order (CR 107.3, 608.2d).
    Variables {
        by: usize,
        values: Vec<(String, u32)>,
    },
    Mulligan(usize),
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
    /// `(seat, counter kind lowercase, count)`.
    pub player_counters: Vec<(usize, String, u32)>,
    /// `(seat, spells cast this turn)`.
    pub spells_cast: Vec<(usize, u32)>,
    /// `(seat, lands played this turn)`.
    pub lands_played: Vec<(usize, u32)>,
    pub cards: Vec<Card>,
    /// `(seat, [(colour word, units)])`.
    pub mana: Vec<(usize, Vec<(String, u32)>)>,
    pub turn_number: u32,
    pub active: usize,
    /// The seats of the next turns, in order (`turn { upcoming = [...]; }`).
    pub upcoming: Vec<usize>,
    /// The profile's phase and step words.
    pub phase: String,
    pub step: String,
    pub priority: usize,
    /// Consecutive passes before `priority` in turn order (CR 117.3d, 117.4).
    pub priority_passed: u8,
    /// `priority { available = false; }`: the game has not begun, the opening hands are held (CR 103.5).
    pub opening: bool,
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
            (Some("definitions"), Some(b)) if b.is_empty() => {}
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
        prio_started: None,
        prio_passed: Vec::new(),
        controlled_since: Vec::new(),
        standalone_lib: Vec::new(),
        first: None,
        used_aliases: std::collections::BTreeSet::new(),
        next_alias: 0,
    };
    for s in &state {
        r.state(s)?;
    }
    r.seed_aliases(&actions);
    for s in &actions {
        r.action(s)?;
    }
    let first = r.first.unwrap_or(0);
    let mut case = r.case;
    case.active = r.turn.unwrap_or(first);
    case.priority = r.prio.or(r.prio_started).unwrap_or(first);
    case.priority_passed = resolve_passed(&labels, case.priority, r.prio_started, &r.prio_passed)?;
    resolve_controlled_since(&mut case, &r.controlled_since)?;
    order_standalone_libraries(&mut case.cards, &r.standalone_lib);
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
    prio_started: Option<usize>,
    prio_passed: Vec<usize>,
    controlled_since: Vec<(usize, i64)>,
    /// Indices in `case.cards` of standalone `card ... { zone = library; }`
    /// declarations (not inside an explicit `zone P.library bottom_to_top` block).
    standalone_lib: Vec<usize>,
    /// The first action's actor: active and holding priority by default.
    first: Option<usize>,
    used_aliases: std::collections::BTreeSet<String>,
    next_alias: u32,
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
                self.player_block(p, b)
            }
            (Some("card"), b) => self.card(a, b, None),
            (Some("zone"), Some(b)) => self.zone_block(s, b),
            (Some("mana"), Some(b)) if a.get(2) == Some(&Tok::Sym("=")) => {
                let p = self.player(a.get(1))?;
                let mut units = Vec::new();
                // The entries are a list (`white: 1, red: 2`) or fields (`white = 1; red = 2;`).
                let entries = b.split(|t| matches!(t, Tok::Sym("," | ";")));
                for it in entries.filter(|it| !it.is_empty()) {
                    match it {
                        [Tok::Word(c), Tok::Sym(":" | "="), Tok::Int(n)]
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
                        (Some("holder"), t) => self.prio = Some(self.player(t)?),
                        (Some("started_with"), t) => self.prio_started = Some(self.player(t)?),
                        (Some("passed"), Some(Tok::Group('[', l))) => {
                            self.prio_passed.clear();
                            for it in items(l) {
                                match it {
                                    [t] => self.prio_passed.push(self.player(Some(t))?),
                                    _ => return Err(Refusal::invalid("priority passed")),
                                }
                            }
                        }
                        (Some("available"), Some(Tok::Word(w))) if w == "true" || w == "false" => {
                            self.case.opening = w == "false";
                        }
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

    fn player_block(&mut self, p: usize, b: &[Tok]) -> Result<(), Refusal> {
        for kv in statements(b)? {
            match (kv.word(0), kv.atoms.get(2)) {
                (Some("life"), Some(Tok::Int(v))) => self.case.life.push((p, *v)),
                (Some(k @ ("spells_cast" | "lands_played")), Some(Tok::Int(v))) => {
                    let n = u32::try_from(*v).map_err(|_| Refusal::invalid(k))?;
                    if k == "spells_cast" {
                        self.case.spells_cast.push((p, n));
                    } else {
                        self.case.lands_played.push((p, n));
                    }
                }
                (Some("counters"), None)
                    if kv.atoms.len() == 2 && kv.atoms.get(1) == Some(&Tok::Sym("=")) =>
                {
                    let blk = kv.block.as_deref().ok_or(Refusal::invalid("counters"))?;
                    for (k, v) in parse_counter_map(blk)? {
                        let kind = k.to_ascii_lowercase();
                        if !matches!(kind.as_str(), "poison" | "energy" | "rad" | "experience") {
                            return Err(Refusal::unsupported(
                                "state:player",
                                format!("counter {k}"),
                            ));
                        }
                        if v > 0 {
                            self.case.player_counters.push((p, kind, v));
                        }
                    }
                }
                (Some(k), _) => return Err(Refusal::unsupported("state:player", k.to_string())),
                _ => return Err(Refusal::invalid("player field")),
            }
        }
        Ok(())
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
                // The seats of the turns that follow, in order (CR 500.1, 500.7).
                (Some("upcoming"), Some(Tok::Group('[', l))) => {
                    self.case.upcoming = items(l)
                        .into_iter()
                        .map(|it| self.player(it.first()))
                        .collect::<Result<_, _>>()?;
                }
                (Some(k), _) => return Err(Refusal::unsupported("state:turn", k.to_string())),
                _ => return Err(Refusal::invalid("turn field")),
            }
        }
        Ok(())
    }

    /// `card oracle "ID" as $x { owner = P; ... }`, or a library entry.
    /// `zone P.library|graveyard bottom_to_top|top_to_bottom { card oracle "ID" as $x; ... }`
    /// (CR 401.2, 404.2): the cards are set up top card first.
    fn zone_block(&mut self, s: &Stmt, b: &[Tok]) -> Result<(), Refusal> {
        let a = &s.atoms;
        let p = self.player(a.get(1))?;
        let Some([Tok::Sym("."), Tok::Word(z), Tok::Word(o)]) = a.get(2..) else {
            return Err(uns("state:zone", s));
        };
        let held = match z.as_str() {
            "library" => Zone::Library,
            "graveyard" => Zone::Graveyard,
            _ => return Err(uns("state:zone", s)),
        };
        let mut cards = statements(b)?;
        match o.as_str() {
            "bottom_to_top" => cards.reverse(),
            "top_to_bottom" => {}
            _ => return Err(uns("state:zone", s)),
        }
        for c in &cards {
            self.card(&c.atoms, None, Some(p))?;
            if let Some(last) = self.case.cards.last_mut() {
                last.zone = held;
            }
        }
        Ok(())
    }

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
        let mut commander_of = None;
        let mut controlled_since = None;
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
                (Some("commander"), [t]) => commander_of = Some(self.player(Some(t))?),
                (Some("phased_out"), [Tok::Word(w)]) if w == "true" => c.phased_out = true,
                (Some("phased_out"), [Tok::Word(w)]) if w == "false" => c.phased_out = false,
                (Some("face"), [Tok::Word(w) | Tok::Str(w)]) if w == "front" => c.back_face = false,
                (Some("face"), [Tok::Word(w) | Tok::Str(w)]) if w == "back" => c.back_face = true,
                (Some("controlled_since"), [Tok::Word(w)]) if w == "before_current_turn" => {
                    c.sick = false;
                    controlled_since = None;
                }
                (Some("controlled_since"), [Tok::Word(w)]) if w == "current_turn" => {
                    c.sick = true;
                    controlled_since = None;
                }
                (Some("controlled_since"), [Tok::Int(n)]) => controlled_since = Some(*n),
                (Some("counters"), []) => {
                    c.counters
                        .extend(parse_counter_map(kv.block.as_deref().unwrap_or(&[]))?);
                }
                (Some(k), _) => return Err(Refusal::unsupported("state:card", k.to_string())),
                _ => return Err(Refusal::invalid("card field")),
            }
        }
        if !owner {
            return Err(Refusal::invalid(format!("${alias} has no owner")));
        }
        if let Some(cp) = commander_of {
            if cp != c.owner {
                return Err(Refusal::unsupported("state:card", "commander"));
            }
            c.commander = true;
        }
        if c.phased_out && c.zone != Zone::Battlefield {
            return Err(Refusal::unsupported("state:card", "phased_out"));
        }
        if c.back_face && c.zone != Zone::Battlefield {
            return Err(Refusal::unsupported("state:card", "face"));
        }
        if c.zone == Zone::Battlefield && c.controller.is_none() {
            c.controller = Some(c.owner);
        }
        let is_standalone_lib = library.is_none() && c.zone == Zone::Library;
        let idx = self.case.cards.len();
        self.case.cards.push(c);
        if is_standalone_lib {
            self.standalone_lib.push(idx);
        }
        if let Some(n) = controlled_since {
            self.controlled_since.push((idx, n));
        }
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

fn parse_counter_map(toks: &[Tok]) -> Result<Vec<(String, u32)>, Refusal> {
    let mut out = Vec::new();
    for it in items(toks) {
        match it {
            [Tok::Str(k) | Tok::Word(k), Tok::Sym(":"), Tok::Int(n)] if *n >= 0 => {
                out.push((
                    k.clone(),
                    u32::try_from(*n).map_err(|_| Refusal::invalid("counter"))?,
                ));
            }
            _ => return Err(Refusal::invalid("counters")),
        }
    }
    Ok(out)
}

/// Validates `passed` against turn order immediately preceding `holder`
/// (CR 117.3d, 117.4): gaussian's `Priority` frame counts consecutive passes.
fn resolve_passed(
    labels: &[String],
    holder: usize,
    started: Option<usize>,
    passed: &[usize],
) -> Result<u8, Refusal> {
    let (n, k) = (labels.len(), passed.len());
    if k == 0 {
        return Ok(0);
    }
    let bad = k >= n
        || started.is_some_and(|st| st != passed[0])
        || passed
            .iter()
            .enumerate()
            .any(|(i, &p)| p != (holder + n - k + i) % n);
    if bad {
        return Err(Refusal::unsupported("state:priority", "passed"));
    }
    u8::try_from(k).map_err(|_| Refusal::unsupported("state:priority", "passed"))
}

/// Resolves numeric `controlled_since = N` values against `turn_number` and
/// `active` (CR 302.6).
fn resolve_controlled_since(case: &mut Case, entries: &[(usize, i64)]) -> Result<(), Refusal> {
    let cur = i64::from(case.turn_number);
    for &(idx, n) in entries {
        let c = &mut case.cards[idx];
        let ctl = c.controller.unwrap_or(c.owner);
        c.sick = if n == cur {
            true
        } else if n == 0 || (n > 0 && n < cur && ctl == case.active) {
            false
        } else {
            return Err(Refusal::unsupported("state:card", "controlled_since"));
        };
    }
    Ok(())
}

/// Orders each player's standalone `card ... { zone = library; }` entries
/// descending by alias so bottom-to-top canonical alias order becomes
/// top-to-bottom setup insertion order, without disturbing explicit
/// `zone P.library bottom_to_top` blocks. They lie on top of the cards of a block (CR 401.2).
fn order_standalone_libraries(cards: &mut [Card], indices: &[usize]) {
    let mut by_owner: std::collections::BTreeMap<usize, Vec<usize>> =
        std::collections::BTreeMap::new();
    for &i in indices {
        by_owner.entry(cards[i].owner).or_default().push(i);
    }
    for idxs in by_owner.into_values() {
        let mut group: Vec<Card> = idxs.iter().map(|&i| cards[i].clone()).collect();
        group.sort_by(|a, b| b.alias.cmp(&a.alias));
        let owner = group[0].owner;
        let all: Vec<usize> = (0..cards.len())
            .filter(|&i| cards[i].owner == owner && cards[i].zone == Zone::Library)
            .collect();
        group.extend(
            all.iter()
                .filter(|i| !idxs.contains(i))
                .map(|&i| cards[i].clone()),
        );
        for (i, c) in all.into_iter().zip(group) {
            cards[i] = c;
        }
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
mod named;
