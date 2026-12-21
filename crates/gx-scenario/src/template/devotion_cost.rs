//! Template `devotion-cost`: a real spell that costs less for its caster's devotion (#6647).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a printed card whose cost is generic mana and symbols of one colour, with
//! "this spell costs {X} less to cast, where X is your devotion to" a colour. The rules,
//! paraphrased: a player's devotion to a colour is the number of mana symbols of that colour
//! among the mana costs of the permanents that player controls (CR 700.5); a hybrid symbol
//! with that colour counts once (CR 700.5a); the reduction is counted as the total cost is
//! determined and takes generic mana only (CR 601.2f, 118.7a, 118.7c). Each case puts real
//! creatures with no abilities on the battlefield, gives the caster exactly the mana of the
//! reduced cost, or one unit less, and expects the spell castable, or not (a spell with a
//! target creature is not played at an empty board); with the exact mana the spell is then
//! cast and the pool is expected empty, so what is listed is what is paid. Every expected
//! fact comes from the printed costs and these rules, never from the engine.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face, Sym, arr_at, str_at};
use super::{Case, Expansion, case_name};

const TPL: &str = include_str!("../../templates/devotion-cost.tpl");
const NAME: &str = "devotion-cost";

/// Keywords that change how a spell is paid for or what it costs: a subject has none.
const COST_KEYWORDS: &str =
    "Convoke Delve Improvise Emerge Kicker Multikicker Evoke Affinity Assist Undaunted Offering";

/// The letter of a colour name of the card-data release.
fn letter(name: &str) -> Option<char> {
    ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .position(|n| *n == name)
        .and_then(|i| "WUBRG".chars().nth(i))
}

/// The colour a face's own cost reduction counts devotion to: one `ReduceCost` entry of no
/// colour whose amount is the mana symbols of one colour among the permanents its caster
/// controls. `None` for any other face.
pub fn colour(f: &Face) -> Option<char> {
    let mut casting = f.abilities.iter().filter(|a| a.kind == "Casting");
    let (c, None) = (casting.next()?, casting.next()) else {
        return None;
    };
    let [r] = arr_at(&c.value, &["ReduceCost"])? else {
        return None;
    };
    let a = r.get("amount")?;
    let yours = str_at(a, &["args", "objects", "kind"]) == Some("Zone")
        && str_at(a, &["args", "objects", "args", "kind"]) == Some("Permanent")
        && str_at(a, &["args", "objects", "args", "filter", "kind"]) == Some("ControlledBy")
        && str_at(a, &["args", "objects", "args", "filter", "args", "kind"]) == Some("One")
        && str_at(
            a,
            &["args", "objects", "args", "filter", "args", "args", "kind"],
        ) == Some("AbilityController");
    let [col] = arr_at(a, &["args", "colors"])? else {
        return None;
    };
    let plain = r.get("color").is_some_and(|v| v.str().is_none())
        && str_at(a, &["kind"]) == Some("CountManaSymbols");
    (yours && plain).then(|| col.str().and_then(letter))?
}

/// A subject: its colour, the generic mana and the coloured symbols of its printed cost,
/// and whether it is a spell with one target creature (it cannot be cast at an empty board).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Subject {
    pub colour: char,
    pub generic: u32,
    pub coloured: u32,
    pub targets: bool,
}

/// Whether the face's spell ability has targets, and whether they are one target creature
/// on the battlefield and nothing else: `(false, _)` for a face that targets nothing.
fn spell_targets(f: &Face) -> (bool, bool) {
    let mut all = (f.abilities.iter().filter(|a| a.kind == "Spell"))
        .flat_map(|a| arr_at(&a.value, &["announcement", "targets"]).unwrap_or(&[]));
    let Some(t) = all.next() else {
        return (false, true);
    };
    let creature = str_at(t, &["filter", "kind"]) == Some("CardType")
        && str_at(t, &["filter", "args"]) == Some("Creature")
        && str_at(t, &["kind", "Object", "kind"]) == Some("Permanent")
        && arr_at(t, &["constraints"]).is_some_and(<[_]>::is_empty);
    (true, creature && all.next().is_none())
}

/// The subject a face is: a card that reduces its own cost by devotion to the one colour of
/// its cost, with at least {1} to take off and nothing else that changes what it costs.
pub fn subject(f: &Face) -> Option<Subject> {
    let colour = colour(f)?;
    let (mut generic, mut coloured) = (0, 0);
    for s in &f.cost {
        match s {
            Sym::Generic(n) => generic += n,
            Sym::Color(c) if *c == colour => coloured += 1,
            _ => return None,
        }
    }
    let quiet = f.abilities.iter().all(|a| {
        matches!(
            a.kind.as_str(),
            "Casting" | "Keyword" | "Spell" | "Triggered" | "Activated"
        )
    }) && !COST_KEYWORDS.split(' ').any(|k| f.has_keyword(k));
    let (targets, creature) = spell_targets(f);
    let plain = !f.is("Land") && !f.subtypes.iter().any(|s| s == "Aura") && creature;
    (generic > 0 && coloured > 0 && quiet && plain).then_some(Subject {
        colour,
        generic,
        coloured,
        targets,
    })
}

/// The mana symbols of `colour` in a printed cost (CR 700.5): one for each symbol of that
/// colour, and one for each hybrid symbol with it (CR 700.5a).
pub fn symbols(cost: &[Sym], colour: char) -> u32 {
    cost.iter()
        .map(|s| match s {
            Sym::Color(c) => u32::from(*c == colour),
            Sym::Hybrid(a, b) => u32::from(*a == colour || *b == colour),
            _ => 0,
        })
        .sum()
}

/// A creature with no abilities and a cost of known symbols: a permanent whose only part in
/// a case is its mana cost.
fn piece(f: &Face) -> bool {
    f.vanilla()
        && f.types == ["Creature"]
        && f.supertypes.is_empty()
        && !f.cost.is_empty()
        && !f.cost.iter().any(|s| matches!(s, Sym::X | Sym::Other))
}

/// The real creatures a subject's cases use, by name: one symbol of the colour, a symbol of
/// another colour only, and (when the release has one) hybrid symbols with the colour, the
/// creature with the fewest of them.
pub struct Pieces<'a> {
    pub one: &'a Face,
    pub off: &'a Face,
    pub hybrid: Option<&'a Face>,
}

/// The pieces for `colour`, the first of each kind in the corpus's order.
pub fn pieces(corpus: &Corpus, colour: char) -> Option<Pieces<'_>> {
    let ok = |f: &&Face| piece(f) && corpus.supported(&f.oracle_id);
    let hybrids = |f: &Face| f.cost.iter().any(|s| matches!(s, Sym::Hybrid(..)));
    let coloured = |f: &Face| f.cost.iter().filter(|s| matches!(s, Sym::Color(_))).count();
    let one = (corpus.faces.iter().filter(ok))
        .find(|f| symbols(&f.cost, colour) == 1 && coloured(f) == 1 && !hybrids(f))?;
    let off = (corpus.faces.iter().filter(ok))
        .find(|f| symbols(&f.cost, colour) == 0 && coloured(f) == 1 && !hybrids(f))?;
    let hybrid = (corpus.faces.iter().filter(ok))
        .filter(|f| hybrids(f) && coloured(f) == 0 && symbols(&f.cost, colour) > 0)
        .min_by_key(|f| symbols(&f.cost, colour));
    Some(Pieces { one, off, hybrid })
}

/// What is on the battlefield in a case.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Board {
    /// Nothing.
    Empty,
    /// The caster controls one symbol of the colour.
    One,
    /// The caster controls more symbols of the colour than the cost has generic mana.
    Over,
    /// The caster controls the hybrid creature.
    Hybrid,
    /// The caster controls a symbol of another colour.
    Off,
    /// The seat this many places after the caster controls one symbol of the colour.
    Theirs(usize),
    /// The caster controls one symbol of the colour and one of another; the next seat one
    /// of the colour.
    Mixed,
}

impl Board {
    pub const ALL: [Board; 9] = [
        Board::Empty,
        Board::One,
        Board::Over,
        Board::Hybrid,
        Board::Off,
        Board::Theirs(1),
        Board::Theirs(2),
        Board::Theirs(3),
        Board::Mixed,
    ];

    fn word(self) -> String {
        match self {
            Board::Empty => "empty".into(),
            Board::One => "one".into(),
            Board::Over => "over".into(),
            Board::Hybrid => "hybrid".into(),
            Board::Off => "off".into(),
            Board::Theirs(k) => format!("theirs{k}"),
            Board::Mixed => "mixed".into(),
        }
    }

    /// The permanents of the board for a caster at seat `c`: the seat, the piece's name and
    /// how many; `None` when the board needs a piece the release does not have. `hybrid` is
    /// the hybrid piece's symbols of the colour: its board is played only when they are
    /// fewer than the subject's generic mana, so a count of both halves of a hybrid symbol
    /// takes more off than the rule does.
    fn cards(
        self,
        s: &Subject,
        c: usize,
        hybrid: Option<u32>,
    ) -> Option<Vec<(usize, &'static str, u32)>> {
        let next = |k: usize| (c + k - 1) % 4 + 1;
        Some(match self {
            // A spell with a target creature has no target here, whatever it costs.
            Board::Empty if s.targets => return None,
            Board::Empty => vec![],
            Board::One => vec![(c, "One", 1)],
            Board::Over => vec![(c, "One", s.generic + 1)],
            Board::Hybrid if hybrid.is_some_and(|h| h < s.generic) => vec![(c, "Hybrid", 1)],
            Board::Hybrid => return None,
            Board::Off => vec![(c, "Off", 1)],
            Board::Theirs(k) => vec![(next(k), "One", 1)],
            Board::Mixed => vec![(c, "One", 1), (c, "Off", 1), (next(1), "One", 1)],
        })
    }
}

/// Which permanents and which symbols a count of devotion reads: the rule, and the two
/// wrong rules of the template's wrong engines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Count {
    /// The caster's permanents, the symbols of the colour (CR 700.5).
    Rule,
    /// Every player's permanents.
    AnySeat,
    /// The symbols of every colour, a hybrid symbol once for each of its two.
    AnyColour,
}

/// The symbols a count reads in one printed cost.
fn counted(cost: &[Sym], colour: char, how: Count) -> u32 {
    if how != Count::AnyColour {
        return symbols(cost, colour);
    }
    cost.iter()
        .map(|s| match s {
            Sym::Color(_) => 1,
            Sym::Hybrid(..) => 2,
            _ => 0,
        })
        .sum()
}

/// The hybrid piece's symbols of the subject's colour, if the release has the piece.
fn hybrid_symbols(s: &Subject, p: &Pieces<'_>) -> Option<u32> {
    p.hybrid.map(|f| symbols(&f.cost, s.colour))
}

/// What `how` counts on `board` for a caster at seat `c`; `None` when the board is not
/// played for the subject.
pub fn count(s: &Subject, p: &Pieces<'_>, board: Board, c: usize, how: Count) -> Option<u32> {
    let cost = |name: &str| match name {
        "One" => Some(&p.one.cost),
        "Off" => Some(&p.off.cost),
        _ => p.hybrid.map(|f| &f.cost),
    };
    let mut n = 0;
    for (seat, name, k) in board.cards(s, c, hybrid_symbols(s, p))? {
        if seat == c || how == Count::AnySeat {
            n += k * counted(cost(name)?, s.colour, how);
        }
    }
    Some(n)
}

/// The caster's devotion to the subject's colour on `board`: the symbols of the colour in
/// the printed costs of the permanents the caster controls (CR 700.5).
pub fn devotion(s: &Subject, p: &Pieces<'_>, board: Board, c: usize) -> Option<u32> {
    count(s, p, board, c, Count::Rule)
}

/// Whether a count by `how` takes more generic mana off the subject's cost than the rule
/// does on `board` (the reduction stops at the generic mana, CR 118.7c): the cases a wrong
/// engine that counts so gets wrong, with the exact pool and with one unit less.
pub fn overcounts(s: &Subject, p: &Pieces<'_>, board: Board, c: usize, how: Count) -> bool {
    let taken = |how| count(s, p, board, c, how).map(|n| n.min(s.generic));
    taken(how) > taken(Count::Rule)
}

/// The mana that pays the subject's cost with `off` generic mana taken off, or one unit less
/// than that when `short`: a generic unit while one is left, else a coloured one.
fn pool(s: &Subject, off: u32, short: bool) -> String {
    let generic = s.generic.saturating_sub(off);
    let (generic, coloured) = match (short, generic) {
        (false, g) => (g, s.coloured),
        (true, 0) => (0, s.coloured - 1),
        (true, g) => (g - 1, s.coloured),
    };
    let mut cost = vec![Sym::Generic(generic)];
    cost.extend((0..coloured).map(|_| Sym::Color(s.colour)));
    expand::mana(&cost, 0).unwrap_or_default()
}

/// One case's holes, or `None` when the board is not played for the subject. The first
/// permanent of the board has a handle, the target of a subject with a target. With the
/// exact pool the spell is cast and the pool expected empty.
fn holes(
    s: &Subject,
    p: &Pieces<'_>,
    board: Board,
    c: usize,
    short: bool,
    flip: bool,
) -> Option<Bindings> {
    let off = devotion(s, p, board, c)?;
    let mut field = Vec::new();
    for (i, (seat, name, n)) in (board.cards(s, c, hybrid_symbols(s, p))?.iter()).enumerate() {
        let handle = if i == 0 { " as @t" } else { "" };
        field.push(format!("card p{seat} battlefield \"{name}\"{handle}"));
        if *n > 1 {
            field.push(format!("card p{seat} battlefield \"{name}\" x {}", n - 1));
        }
    }
    if flip {
        field.reverse();
    }
    let mut setup = vec![format!("card p{c} hand \"Subject\" as @a")];
    setup.extend(field);
    let mana = pool(s, off, short);
    if !mana.is_empty() {
        setup.push(format!("mana p{c} {mana}"));
    }
    let mut defs = vec![
        format!("def \"One\" oracle {}", p.one.oracle_id),
        format!("def \"Off\" oracle {}", p.off.oracle_id),
    ];
    defs.extend(
        p.hybrid
            .map(|f| format!("def \"Hybrid\" oracle {}", f.oracle_id)),
    );
    let fact = if short {
        "not-castable @a".to_string()
    } else {
        let target = if s.targets { " target @t" } else { "" };
        format!(
            "castable @a\n\n[actions]\np{c} cast @a{target}\n\n[expect]\npool p{c} 0\ncount p{c} stack 1"
        )
    };
    Some(Bindings::from([
        ("defs", defs.join("\n")),
        ("setup", setup.join("\n")),
        ("libs", expand::LIBS.to_string()),
        ("c", c.to_string()),
        ("fact", fact),
    ]))
}

fn class(f: &Face) -> String {
    subject(f).map_or_else(String::new, |s| {
        format!("{}/{}", s.colour, f.types.join("+"))
    })
}

/// The template's cases: every subject at every seat, on every board, with the exact pool
/// and with one unit less, the slot order of the battlefield changing from case to case.
pub fn expand_devotion_cost(corpus: &Corpus) -> Expansion {
    let p = expand::pick(
        corpus.faces.iter().filter(|f| subject(f).is_some()),
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &p.faces {
        let Some(s) = subject(f) else { continue };
        let Some(pc) = pieces(corpus, s.colour) else {
            continue;
        };
        // Every seat, board and pool of the subject, in a fixed order.
        let grid = (1..=4usize).flat_map(|c| {
            Board::ALL
                .into_iter()
                .flat_map(move |board| [false, true].map(|short| (c, board, short)))
        });
        for (n, (c, board, short)) in grid.enumerate() {
            let Some(mut b) = holes(&s, &pc, board, c, short, n % 2 == 1) else {
                continue;
            };
            let pool = if short { "short" } else { "exact" };
            let form = format!("c{c}-{}-{pool}", board.word());
            b.extend([
                ("name", case_name(NAME, f, &form)),
                ("id", f.oracle_id.clone()),
            ]);
            cases.push(Case::new(NAME, &b, TPL));
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: p.unsupported,
    }
}
