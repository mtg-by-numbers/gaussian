//! `gx-scenario::run::engine::oracle`: the game's card table, and the
//! "oracle face" form of it (docs/hld/16-scenarios.md, "Oracle faces").
//!
//! A scenario whose `def` lines are all `def "Name" oracle ID` plays real
//! cards: each is looked up by Oracle id in the pinned release's lowered
//! index, lowered again by the real front end (`Index::lower_one` judges the
//! face every time) and compiled by the real producer (`RealBook::of`), the
//! program real games run. Compile-time rules (card-text reading) can then be
//! proven, and a wrong-compile toggle (`gx_front::toggle`, `gx_compile::toggle`)
//! can break the producer itself.

mod facts;
mod lines;
pub(super) use lines::Asks;
pub(super) mod printed;
mod program;

pub use lines::Special;

use super::{Mutation, ScenarioProgram, not_impl, refused};
use crate::dsl::{Lined, Setup};
use crate::run::Refusal;
use gx_bench::real::RealBook;
use gx_front::ir::ability::Ability;
use gx_front::ir::casting::Casting;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::CardType;
use gx_front::lower::{Lowered, Verdicts, index::Index};
use gx_front::ogram::{self, Release};
use gx_prog::card::DeckFacts;
use gx_view::ce::part::Program;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// The game's card table.
pub enum Prog {
    /// The scenario's own `def` lines.
    Scen(Box<ScenarioProgram>),
    /// Real cards by Oracle id.
    Real(Box<OracleBook>),
}

impl From<ScenarioProgram> for Prog {
    fn from(p: ScenarioProgram) -> Self {
        Prog::Scen(Box::new(p))
    }
}

/// The real-card table of an all-`oracle` scenario.
pub struct OracleBook {
    book: RealBook,
    /// The def name of each row (card id = row + 1).
    names: BTreeMap<String, usize>,
    /// Printed P/T presence per `(def row, face index)`, for `FaceCtx::has_pt`.
    face_has_pt: Vec<Vec<bool>>,
    /// Active mutation applied to faces and spell timings.
    mutation: Mutation,
    /// Rows in the book, token faces included: filler cards take ids above.
    rows: u16,
    /// The deck check's facts of each def, from the compiled card (CR 903.4),
    /// computed while the wrong compile (if any) is on.
    facts: Vec<DeckFacts>,
    /// The subtype id of each subtype name the defs use ([`subtype_ids`]).
    subtypes: BTreeMap<String, u16>,
    /// Printed face and token names by `Face::name` id (CR 201.2, 111.4).
    face_names: BTreeMap<u32, String>,
    /// Printed planeswalker loyalty per `(def row, face index)` (CR 306.5b).
    printed_loyalty: Vec<Vec<Option<u8>>>,
    /// Per def row and face, the activated rows and any keyword special action
    /// each printed ability compiles to (`gx_compile::layout::ability_rows`);
    /// `None` when the face does not compile alone.
    printed: Vec<Vec<Option<Vec<lines::Line>>>>,
    /// Per def row, the subtypes of the cards that may be revealed for it as
    /// it enters (`lines::shown_to_enter`).
    shown: Vec<Vec<String>>,
    /// Per def row, whether something may be paid as it enters (CR 614.1c, 614.12a).
    priced: Vec<bool>,
    /// Per def row, what its text says of the choices it asks for.
    asks: Vec<Asks>,
    /// A stub card in the game forbids a move out of a zone (`Program::has_cant_move`): the book holds real cards only.
    stub_cant_move: bool,
    /// A stub card in the game says that something can't enter (`Program::has_cant_enter`).
    stub_cant_enter: bool,
    /// A stub card in the game replaces coin flips or die rolls (`Program::has_chance_rows`).
    stub_chance: bool,
}

/// What the printed ability at a position of a face is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Printed {
    /// An activated ability: its index among the face's activated abilities.
    Activated(u8),
    /// A printed ability that is not activated (a keyword with no
    /// activation, a static, a trigger).
    Other,
    /// Past the face's printed lines: `k` more than its printed rows, an
    /// ability the face has without printing it (a basic land's, CR 305.6)
    /// or a granted one (CR 113.10a).
    Past(u8),
    /// A `producing <colour>` modifier named a mana type the ability does not
    /// produce (CR 106.1, 605.1a).
    NoColour,
    /// The face prints no such line and the object has no other ability at
    /// that place now (CR 113.1, 602.1): the activation is illegal.
    Absent,
    /// No map for the face: no game, a scenario `def` card, no object.
    Missing,
}

/// What a face's printed-ability line `n` maps to before colour selection.
pub(super) enum PrintedLine {
    /// Printed line `n` compiled to these activated-ability indices.
    Line(core::ops::Range<usize>),
    /// Past the face's printed lines: `end` is the face's own compiled
    /// activated-ability count, and `offset` is how many lines past them `n` is.
    Past { end: usize, offset: usize },
}

impl OracleBook {
    /// The subtypes of the cards that may be revealed as card id `card` enters,
    /// by its own text (CR 614.12); empty for any other card.
    pub(super) fn shown_to_enter(&self, card: u16) -> &[String] {
        (usize::from(card).checked_sub(1))
            .and_then(|r| self.shown.get(r))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether something may be paid as `card` enters.
    pub(super) fn priced(&self, card: u16) -> bool {
        let row = usize::from(card).checked_sub(1);
        row.and_then(|r| self.priced.get(r)) == Some(&true)
    }

    /// What the text of the card with the routine of `of` says of the choices it asks for.
    pub(super) fn asks(&self, of: gx_prog::spell::Spell<'_>) -> Asks {
        use gx_view::derive::Program;
        let has = |card: u16| {
            let abilities = (0..=u8::MAX).map_while(|i| self.ability(card, 0, i));
            let triggers = (0..=u8::MAX).map_while(|i| self.trigger(card, 0, i));
            (self.spell(card, 0).into_iter())
                .chain(abilities.map(|a| a.effect))
                .chain(triggers.map(|t| t.effect))
                .any(|e| e.ops == of.ops)
        };
        (1u16..)
            .zip(&self.asks)
            .find(|(card, asks)| **asks != Asks::default() && has(*card))
            .map_or_else(Asks::default, |(_, asks)| *asks)
    }

    /// The printed ability line `n` (from 0) of `face` of card id `card`
    /// (CR 113.1), as either its compiled activated-ability range or an
    /// offset past the printed lines.
    pub(super) fn printed_line(&self, card: u16, face: u8, n: usize) -> Option<PrintedLine> {
        let all = usize::from(card)
            .checked_sub(1)
            .and_then(|r| self.printed.get(r))
            .and_then(|f| f.get(usize::from(face)))
            .and_then(Option::as_ref)?;
        Some(match all.get(n) {
            Some(l) => PrintedLine::Line(l.rows.clone()),
            None => PrintedLine::Past {
                end: all.iter().map(|l| l.rows.end).max().unwrap_or(0),
                offset: n - all.len(),
            },
        })
    }

    /// The keyword special action printed on line `n` (from 0) of `face` of
    /// `card` (CR 113.1, 116.2), or `None` when line `n` is not one.
    pub(super) fn printed_special(&self, card: u16, face: u8, n: usize) -> Option<Special> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|r| self.printed.get(r))
            .and_then(|f| f.get(usize::from(face)))
            .and_then(Option::as_ref)?
            .get(n)?
            .special
    }

    /// Whether `card` is a compiled token row past the fixture's own cards
    /// (CR 111.1, 111.3).
    pub(super) fn is_token_row(&self, card: u16) -> bool {
        usize::from(card) > self.printed.len() && card <= self.rows
    }

    /// The printed name of `Face::name` id `id` (a face's or token's name,
    /// CR 201.2, 111.4).
    pub fn name_of(&self, id: u32) -> Option<&str> {
        (id != 0)
            .then(|| self.face_names.get(&id).map(String::as_str))
            .flatten()
    }

    /// The token row that is card `card` where a token of it needs a row of
    /// its own, as one that enters tapped does (CR 111.11, 614.1d).
    fn token_of_card(&self, card: u16) -> Option<u16> {
        let first = u16::try_from(self.printed.len()).ok()? + 1;
        let name = self.book.face(card, 0).name;
        (first..=self.rows).find(|&id| self.book.face(id, 0).name == name)
    }

    /// The card id of the one token face of printed size `"P/T"` the real
    /// cards make (a real table has no def for a token to name; `await`
    /// names it by its size), or of `"P/T Subtype"` when two faces share a
    /// size. A bare subtype word (`"Role"`) names the one token face with that
    /// subtype (a Role has no size). `None` for another form of name, or none
    /// or several such faces.
    fn token_by_size(&self, name: &str) -> Option<u16> {
        let first = u16::try_from(self.printed.len()).ok()? + 1;
        if !name.contains('/') {
            let s = *self.subtypes.get(name)?;
            let mut hits = (first..=self.rows)
                .filter(|&id| self.book.row(id).is_some_and(|r| r.subtypes.contains(&s)));
            let one = hits.next();
            return one.filter(|_| hits.next().is_none());
        }
        let (size, sub) = name
            .split_once(' ')
            .map_or((name, None), |(a, b)| (a, Some(b)));
        let sub = match sub {
            Some(w) => Some(*self.subtypes.get(w)?),
            None => None,
        };
        let (p, t) = size.split_once('/')?;
        let (p, t): (i16, i16) = (p.parse().ok()?, t.parse().ok()?);
        let mut hits = (first..=self.rows).filter(|&id| {
            self.book.row(id).is_some_and(|r| {
                r.power == p && r.toughness == t && sub.is_none_or(|s| r.subtypes.contains(&s))
            })
        });
        let one = hits.next();
        one.filter(|_| hits.next().is_none())
    }
}

impl Program for Prog {
    gx_view::forward_program!(self => self.p());
}

impl Prog {
    fn p(&self) -> &dyn Program {
        match self {
            Prog::Scen(p) => &**p,
            Prog::Real(b) => &**b,
        }
    }

    /// The row a card name names, if the table defines it.
    pub fn def_of(&self, name: &str) -> Option<usize> {
        match self {
            Prog::Scen(p) => p.def_of(name),
            Prog::Real(b) => b.names.get(name).copied(),
        }
    }

    /// Notes that card id `card` is in the game (`ScenarioProgram::note_card`); an all-`oracle`
    /// scenario may still include a stub that forbids a move or replaces a coin/die roll.
    pub fn note_card(&mut self, card: u16) {
        match self {
            Prog::Scen(p) => p.note_card(card),
            Prog::Real(b) => {
                let defs = gx_view::repl_index::stub::defs(card);
                b.stub_cant_move |= defs.iter().any(gx_view::repl_index::ReplDef::cant_move);
                b.stub_cant_enter |= defs.iter().any(gx_view::repl_index::ReplDef::cant_enter);
                b.stub_chance |= gx_view::repl_index::chance::is_chance_card(card);
            }
        }
    }

    /// Binds card id `card` to `row`.
    pub fn bind(&mut self, card: u16, row: usize) -> Result<(), String> {
        match self {
            Prog::Scen(p) => p.bind(card, row),
            Prog::Real(_) if usize::from(card) == row + 1 => Ok(()),
            Prog::Real(_) => Err(format!("card {card} is not row {row}'s id")),
        }
    }

    /// The `Face::name` id of a `def`, by its scenario name.
    pub fn name_id(&self, name: &str) -> Option<u32> {
        match self {
            Prog::Scen(p) => p.name_id(name),
            Prog::Real(b) => (b.names.get(name)).map(|&r| b.book.face(r as u16 + 1, 0).name),
        }
    }

    /// The printed name of `Face::name` id `id`, if the table knows one
    /// (CR 201.2, 111.4).
    pub fn name_of(&self, id: u32) -> Option<&str> {
        match self {
            Prog::Scen(p) => p.name_of(id),
            Prog::Real(b) => b.name_of(id),
        }
    }

    /// The id of a subtype a scenario names (CR 205.3m: card-data enum names omit apostrophes).
    pub fn subtype_id(&self, name: &str) -> Option<u16> {
        match self {
            Prog::Scen(p) => p.subtype_id(name),
            Prog::Real(b) => b.subtypes.get(name).copied().or_else(|| {
                let plain = |s: &str| s.replace(['\'', '\u{2019}'], "");
                b.subtypes
                    .iter()
                    .find(|(k, _)| plain(k) == name)
                    .map(|(_, &id)| id)
            }),
        }
    }

    /// The name of subtype `id`, if the scenario numbered one.
    pub fn subtype_name(&self, id: u16) -> Option<&str> {
        match self {
            Prog::Scen(p) => p.subtype_name(id),
            Prog::Real(b) => b
                .subtypes
                .iter()
                .find(|&(_, &i)| i == id)
                .map(|(n, _)| n.as_str()),
        }
    }

    /// The card id of the token face def `name` is (a real table has none).
    pub fn token_face(&self, name: &str) -> Option<u16> {
        match self {
            Prog::Scen(p) => p.token_face(name),
            Prog::Real(b) => b
                .names
                .get(name)
                .and_then(|&row| u16::try_from(row + 1).ok())
                .map(|id| b.token_of_card(id).unwrap_or(id))
                .or_else(|| b.token_by_size(name)),
        }
    }

    pub(super) fn collect_choosable_names(&mut self, setup: &[Lined<Setup>]) {
        if let Prog::Scen(p) = self {
            p.collect_choosable_names(setup);
        }
    }

    /// The card id of a def row when the table fixes it (every copy shares it).
    pub(super) fn fixed_card(&self, row: usize) -> Option<u16> {
        matches!(self, Prog::Real(_)).then(|| row as u16 + 1)
    }

    /// The last card id the table itself uses: fillers number from here.
    pub(super) fn first_free(&self) -> u16 {
        match self {
            Prog::Scen(_) => 0,
            Prog::Real(b) => b.rows,
        }
    }

    /// The deck check's facts of the oracle defs, row by row (none for a scenario table).
    pub(super) fn deck_facts(&self) -> Option<&[DeckFacts]> {
        match self {
            Prog::Scen(_) => None,
            Prog::Real(b) => Some(&b.facts),
        }
    }

    /// The scenario program, if the table is one.
    pub fn scenario(&self) -> Option<&ScenarioProgram> {
        match self {
            Prog::Scen(p) => Some(p),
            Prog::Real(_) => None,
        }
    }
}

/// Refusal reasons when `Index::lower_one` returns `Ok(None)`.
pub(crate) const NOT_IN_RELEASE: &str = "not in the card-data release";
pub(crate) const OUTSIDE_POOL: &str = "outside the census pool";
pub(crate) const NOT_LOWERED: &str = "not lowered";

/// The release's Oracle-id sets used to classify a missing index entry.
struct Membership {
    /// Every Oracle id present in the pinned release's snapshot.
    snapshot: BTreeSet<String>,
    /// Every Oracle id in the census pool.
    pool: Arc<BTreeSet<String>>,
}

/// The opened release and its lowered-faces index.
struct Opened {
    release: Release,
    index: Index,
    /// Loaded lazily on the first `lower_one` miss (`Ok(None)`) so passing
    /// runs never inflate `oracle-source.jsonl.gz`.
    membership: OnceLock<Result<Membership, String>>,
    /// The per-card refusal kinds (the verdicts cache), loaded on the first
    /// not-lowered miss; `None` when the cache cannot be read.
    verdicts: OnceLock<Option<std::sync::Arc<Verdicts>>>,
    /// The rules text by Oracle id, loaded on the first face with two keywords.
    texts: OnceLock<Option<Arc<BTreeMap<String, String>>>>,
}

impl Opened {
    fn membership(&self) -> Result<&Membership, &str> {
        self.membership
            .get_or_init(|| {
                let err = |e| format!("oracle release at {}: {e:?}", self.release.dir().display());
                let snapshot = self
                    .release
                    .legalities_shared()
                    .map_err(err)?
                    .keys()
                    .cloned()
                    .collect();
                let pool = self.release.pool_shared().map_err(err)?;
                Ok(Membership { snapshot, pool })
            })
            .as_ref()
            .map_err(String::as_str)
    }

    /// The keyword line grouping of face `fi` (`c`) of `l` (see [`lines`]);
    /// read from the rules text only for a face with two or more keywords.
    fn keyword_groups(&self, l: &Lowered, fi: usize, c: &gx_front::ir::card::Card) -> Vec<usize> {
        let keywords: Vec<String> = c
            .abilities
            .iter()
            .filter(|a| matches!(a, Ability::Keyword(_)))
            .map(|a| match a {
                Ability::Keyword(k) => lines::keyword_name(&format!("{k:?}")),
                _ => String::new(),
            })
            .collect();
        if keywords.len() < 2 {
            return Vec::new();
        }
        self.face_text(l, fi)
            .map_or_else(Vec::new, |t| lines::keyword_groups(t, &keywords))
    }

    /// The rules text of face `fi` of `l`.
    fn face_text(&self, l: &Lowered, fi: usize) -> Option<&str> {
        let texts = self
            .texts
            .get_or_init(|| self.release.rules_text_shared().ok());
        let text = texts.as_ref()?.get(&l.oracle_id)?;
        let parts: Vec<&str> = text.split("\n//\n").collect();
        Some(if parts.len() == 1 + l.faces.len() {
            parts[fi]
        } else {
            text
        })
    }

    /// What may be revealed for each of `cards` as it enters.
    fn shown(&self, cards: &[Lowered]) -> Vec<Vec<String>> {
        let of = |l| (self.face_text(l, 0)).map_or_else(Vec::new, lines::shown_to_enter);
        cards.iter().map(of).collect()
    }

    /// The printed lines of each face of `l` (`lines::printed_lines`); `None`
    /// for a face that does not compile alone.
    fn printed_faces(&self, l: &Lowered) -> Vec<Option<Vec<lines::Line>>> {
        let bars: Vec<u16> = l.levels.iter().map(|b| b.first).collect();
        std::iter::once(&l.card)
            .chain(&l.faces)
            .enumerate()
            .map(|(fi, c)| {
                let st = gx_compile::filter::Subtypes::default();
                // CR 111.11: and the cards its tokens are, which must be named to compile.
                let named = gx_compile::tokens::named_cards(c).zip(2..);
                st.set_card_names(std::iter::once((l.name.as_str(), 1)).chain(named));
                let rows = gx_compile::layout::ability_rows(c, &st).ok()?;
                let groups = self.keyword_groups(l, fi, c);
                let bars = if fi == 0 { bars.as_slice() } else { &[] };
                let kept = lines::printed_lines(c, &rows, &groups, bars);
                // Only an activated ability is asked for by its line.
                if kept.iter().all(|l| l.rows.is_empty()) {
                    return Some(kept);
                }
                let triggers = c
                    .abilities
                    .iter()
                    .filter(|a| lines::is_triggered(a))
                    .count();
                Some(match self.face_text(l, fi) {
                    Some(t) => lines::fill_by_paragraph(t, lines::by_text(t, kept, triggers)),
                    None => kept,
                })
            })
            .collect()
    }

    fn missing_reason(&self, id: &str) -> String {
        match self.membership() {
            Ok(m) => {
                let verdicts = self
                    .verdicts
                    .get_or_init(|| gx_front::lower::verdicts_shared(&self.release).ok());
                let kinds = verdicts.as_ref().and_then(|v| v.get(id));
                classify_missing(id, &m.snapshot, &m.pool, kinds.map(Vec::as_slice))
            }
            Err(e) => format!("oracle id {id}: {e}"),
        }
    }
}

/// The miss message; a not-lowered card appends its blocker kinds (`kinds`, from
/// the verdicts cache) as `: <Kind>, <Kind>`, and stays bare when there are none.
fn classify_missing(
    id: &str,
    snapshot: &BTreeSet<String>,
    pool: &BTreeSet<String>,
    kinds: Option<&[String]>,
) -> String {
    let reason = if !snapshot.contains(id) {
        NOT_IN_RELEASE
    } else if !pool.contains(id) {
        OUTSIDE_POOL
    } else {
        NOT_LOWERED
    };
    match kinds {
        Some(ks) if reason == NOT_LOWERED && !ks.is_empty() => {
            format!("oracle id {id}: {reason}: {}", ks.join(", "))
        }
        _ => format!("oracle id {id}: {reason}"),
    }
}

/// What opening the release gave, once per process.
enum Gate {
    /// No release (the reason names where it should be).
    Missing(String),
    Failed(String),
    Open(Box<Opened>),
}

fn gate() -> &'static Gate {
    static GATE: OnceLock<Gate> = OnceLock::new();
    GATE.get_or_init(|| {
        // `default_dir` panics when the release is required and absent.
        let dir = match std::panic::catch_unwind(ogram::default_dir) {
            Ok(Some(d)) => d,
            Ok(None) => return Gate::Missing(MISSING.into()),
            Err(_) => return Gate::Failed(format!("{MISSING} (GX_ORACLE_REQUIRE is set)")),
        };
        match Release::open(&dir).and_then(|release| {
            let index = Index::open(&release)?;
            Ok(Opened {
                release,
                index,
                membership: OnceLock::new(),
                verdicts: OnceLock::new(),
                texts: OnceLock::new(),
            })
        }) {
            Ok(o) => Gate::Open(Box::new(o)),
            Err(e) => Gate::Failed(format!("oracle release at {}: {e:?}", dir.display())),
        }
    })
}

/// The Oracle id of the card named `name` (CR 201.2) in the card data; `None` without either.
pub fn id_of_name(name: &str) -> Option<&'static str> {
    match gate() {
        Gate::Open(o) => o.index.id_by_name(name),
        _ => None,
    }
}

const MISSING: &str = "oracle def: no card data (.cards/oracle-grammar)";

/// Runs `f` with the wrong compile `name` on in the front end and the compiler.
fn toggled<R>(name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
    gx_front::toggle::with(name, || gx_compile::toggle::with(name, f))
}

/// The card, the ability and the printed kinds [`without`] is switching off.
type Dropped = (String, usize, Vec<Option<usize>>);

thread_local! {
    static DROPPED: std::cell::RefCell<Option<Dropped>> =
        const { std::cell::RefCell::new(None) };
}

/// For tests: runs `f` with ability `k` of the card `oracle` made to do nothing in every program
/// built on this thread, so that a board which still passes does not show that ability. An
/// ability with a body keeps its cost, its event and its targets, so it is still activated and
/// still triggers, and loses its effects; any other ability is taken out.
///
/// `k` counts the printed abilities, `printed` their kinds, and the program may split one into
/// two. Nothing is changed where the two counts have come apart: where the program holds another
/// number of triggered, activated or spell abilities before its own `k` than the print does, or
/// where both its `k` and the printed one are one of those and they differ.
pub fn without<R>(oracle: &str, k: usize, printed: &[String], f: impl FnOnce() -> R) -> R {
    let printed = printed.iter().map(|p| word(p)).collect();
    DROPPED.set(Some((oracle.into(), k, printed)));
    let r = f();
    DROPPED.set(None);
    r
}

fn drop_ability(id: &str, l: &mut Lowered) {
    DROPPED.with_borrow(|d| {
        if let Some((o, k, printed)) = d
            && o == id
        {
            let kept: Vec<usize> = (0..l.card.abilities.len())
                .filter(|&i| !alt_keyword(&l.card.abilities[i]))
                .collect();
            let program: Vec<_> = kept.iter().map(|&i| kind(&l.card.abilities[i])).collect();
            if let Some(&at) = kept.get(*k)
                && names(&program, printed, *k)
                && !emptied(&mut l.card.abilities[at])
            {
                let gone = remove_at(l, at);
                // The keyword of the alternative cost goes with the cost it names.
                if let Ability::Casting(c) = gone
                    && matches!(*c, Casting::AlternativeCost(_))
                    && let Some(at) = l.card.abilities.iter().position(alt_keyword)
                {
                    remove_at(l, at);
                }
            }
        }
    });
}

/// The lowered name of a printed alternative cost (CR 118.9): no ability of its own, so `k` does
/// not count it.
fn alt_keyword(a: &Ability) -> bool {
    matches!(a, Ability::Casting(c) if matches!(**c, Casting::AltKeyword(_)))
}

fn remove_at(l: &mut Lowered, at: usize) -> Ability {
    if at < l.card.paragraphs.len() {
        l.card.paragraphs.remove(at);
    }
    l.card.abilities.remove(at)
}

/// Takes the effects out of an ability that has a body; `false` for one that has none.
fn emptied(a: &mut Ability) -> bool {
    match a {
        Ability::Spell(body)
        | Ability::Activated { body, .. }
        | Ability::Triggered { body, .. } => {
            body.effects.retain_mut(keeps_modes);
            true
        }
        Ability::Scoped(s) => emptied(&mut s.ability),
        Ability::Anchored { ability, .. } => emptied(ability),
        _ => false,
    }
}

/// A modal ability is still asked for its modes; each of them does nothing.
fn keeps_modes(e: &mut Effect) -> bool {
    let modal = match e {
        Effect::Modal(m) => &mut **m,
        Effect::ModalPick(p) => &mut p.modal,
        Effect::ModalWeighted(w) => &mut w.pick.modal,
        _ => return false,
    };
    modal.modes.iter_mut().for_each(|(_, does)| does.clear());
    true
}

/// Whether the program's ability `k` can be the printed one ([`without`]).
fn names(program: &[Option<usize>], printed: &[Option<usize>], k: usize) -> bool {
    let held = |of: &[Option<usize>]| {
        let mut n = [0; 3];
        of.iter().take(k).flatten().for_each(|i| n[*i] += 1);
        n
    };
    let Some(&at) = program.get(k) else {
        return false;
    };
    let other = matches!((at, printed.get(k)), (Some(a), Some(&Some(p))) if a != p);
    held(program) == held(printed) && !other
}

/// Which of the three a printed ability's kind is.
fn word(kind: &str) -> Option<usize> {
    ["Triggered", "Activated", "Spell"]
        .iter()
        .position(|w| *w == kind)
}

/// Which of triggered, activated and spell an ability is; a scoped or anchored one is none of
/// them, as the print names it for its scope.
fn kind(a: &Ability) -> Option<usize> {
    match a {
        Ability::Triggered { .. } => Some(0),
        Ability::Activated { .. } => Some(1),
        Ability::Spell(_) => Some(2),
        _ => None,
    }
}

/// The row of each def by its name, and of each dungeon by its Oracle id: it comes from
/// outside the game (CR 309.2) and has no def.
fn row_names(defs: &[Lined<crate::dsl::Def>], dungeons: &[Lowered]) -> BTreeMap<String, usize> {
    let defs = defs.iter().map(|d| &d.item.name);
    let dungeons = dungeons.iter().map(|l| &l.oracle_id);
    defs.chain(dungeons).cloned().zip(0..).collect()
}

/// The real-card table of `defs` (every one an `oracle` def), built under
/// `mutation`'s wrong compile if it has one. A missing release is `NotImpl`
/// (it proves nothing) unless `GX_ORACLE_REQUIRE` asks for it; anything else
/// that goes wrong is a refusal, never a blank face.
pub(super) fn build(
    defs: &[Lined<crate::dsl::Def>],
    mutation: Mutation,
) -> Result<OracleBook, Lined<Refusal>> {
    let at = |i: usize, r: Refusal| Lined {
        line: defs.get(i).map_or(0, |d| d.line),
        item: r,
    };
    let opened = match gate() {
        Gate::Open(o) => o,
        Gate::Missing(m) if ogram::required(std::env::var_os("GX_ORACLE_REQUIRE").as_deref()) => {
            return Err(at(0, refused(m.clone())));
        }
        Gate::Missing(m) => return Err(at(0, not_impl(m.clone()))),
        Gate::Failed(m) => return Err(at(0, refused(m.clone()))),
    };
    toggled(mutation.compile_toggle(), || {
        let mut cards: Vec<Lowered> = Vec::with_capacity(defs.len());
        for (i, d) in defs.iter().enumerate() {
            let id = d.item.oracle.as_deref().unwrap_or_default();
            match opened.index.lower_one(id) {
                Ok(Some(mut l)) => {
                    drop_ability(id, &mut l);
                    cards.push(l);
                }
                Ok(None) => return Err(at(i, refused(opened.missing_reason(id)))),
                Err(e) => return Err(at(i, refused(format!("oracle id {id}: {e:?}")))),
            }
        }
        let own: Vec<&Lowered> = cards.iter().collect();
        let dungeons = gx_front::lower::dungeon::outside(&own, opened.release.dir())
            .map_err(|e| at(0, refused(e)))?;
        cards.extend(dungeons.cards.iter().cloned());
        facts::append_meld_results(&opened.index, &mut cards);
        facts::append_named_tokens(&opened.index, &mut cards);
        forget(&mut cards, mutation);
        let refs: Vec<&Lowered> = cards.iter().collect();
        let book = RealBook::of(&refs).map_err(|e| at(0, refused(format!("oracle: {e}"))))?;
        let rows = (1..=u16::MAX)
            .take_while(|&c| book.row(c).is_some())
            .count();
        let names = row_names(defs, &dungeons.cards);
        let subtypes = program_subtypes(&book);
        let printed = cards.iter().map(|l| opened.printed_faces(l)).collect();
        let facts = facts::all(&cards);
        let face_names = face_names(&cards, &opened.index, &book);
        let printed_loyalty = cards.iter().map(card_loyalty).collect();
        Ok(OracleBook {
            facts,
            printed,
            book,
            names,
            face_has_pt: cards.iter().map(faces_with_pt).collect(),
            mutation,
            rows: rows as u16,
            subtypes,
            face_names,
            printed_loyalty,
            shown: opened.shown(&cards),
            priced: cards.iter().map(|l| lines::priced(&l.card)).collect(),
            asks: (cards.iter())
                .map(|l| (opened.face_text(l, 0)).map_or_else(Asks::default, lines::asks))
                .collect(),
            stub_cant_move: false,
            stub_cant_enter: false,
            stub_chance: false,
        })
    })
}

/// Whether each face of `l`, the front first, prints power and toughness.
fn faces_with_pt(l: &Lowered) -> Vec<bool> {
    let faces = l.faces.iter().map(|f| f.pt.is_some());
    std::iter::once(l.card.pt.is_some()).chain(faces).collect()
}

/// Maps every card face and token `Face::name` id in `book` to its printed
/// name (CR 201.2, 111.4): front faces from `cards`, split halves from their
/// `" // "` name, Prototype and Bestow extra faces from their front name, and
/// token faces as the book numbers them (`RealBook::token_names`), then the names an effect gives.
fn face_names(cards: &[Lowered], index: &Index, book: &RealBook) -> BTreeMap<u32, String> {
    use gx_front::ir::card::Layout;
    let mut out = BTreeMap::new();
    for (i, l) in cards.iter().enumerate() {
        let card = i as u16 + 1;
        out.insert(book.face(card, 0).name, l.name.clone());
        match l.layout {
            Layout::Split | Layout::Room => {
                if let Some((left, right)) = l.name.split_once(" // ") {
                    out.insert(book.face(card, 1).name, left.to_owned());
                    out.insert(book.face(card, 2).name, right.to_owned());
                }
            }
            Layout::Prototype | Layout::Bestow => {
                out.insert(book.face(card, 1).name, l.name.clone());
            }
            lay if lay.names_other_faces() => {
                if let Ok(names) = index.face_names_of(&l.oracle_id) {
                    for (fi, name) in names.into_iter().skip(1).enumerate() {
                        out.insert(book.face(card, fi as u8 + 1).name, name);
                    }
                }
            }
            _ => {}
        }
    }
    for (id, names) in book.token_names() {
        for (face, name) in names.iter().enumerate() {
            out.entry(book.face(id, face as u8).name)
                .or_insert_with(|| name.clone());
        }
    }
    for (name, id) in book.other_names() {
        out.entry(u32::from(*id)).or_insert_with(|| name.clone());
    }
    out
}

/// The subtype ids the program numbers, by name: those of every face, token and
/// filter it compiled (CR 205.3m).
fn program_subtypes(book: &RealBook) -> BTreeMap<String, u16> {
    (1..Program::subtype_id_end(book))
        .filter_map(|id| Some((Program::subtype_name(book, id)?.to_string(), id)))
        .collect()
}

fn card_loyalty(l: &Lowered) -> Vec<Option<u8>> {
    use gx_front::ir::{effect::Counter, value::Value};
    std::iter::once(&l.card)
        .chain(&l.faces)
        .map(|c| {
            c.types.contains(&CardType::Planeswalker).then(|| {
                c.abilities.iter().rev().find_map(|a| {
                    let Ability::Enter(e) = a else { return None };
                    e.counters.iter().find_map(|(k, v)| match (k, v) {
                        (Counter::Loyalty, Value::Fixed(n)) => u8::try_from(*n).ok(),
                        _ => None,
                    })
                })
            })?
        })
        .collect()
}

/// The wrong engines that take a card's preventions or its other damage and "instead" rows away.
fn forget(cards: &mut [Lowered], mutation: Mutation) {
    use gx_front::ir::ability::Repl;
    use gx_front::ir::shield::DamageHow;
    if mutation == Mutation::PreventionIgnored {
        // A card that also changes damage keeps those rows: only its prevention goes.
        for l in cards.iter_mut() {
            l.card.abilities.retain(|a| {
                !matches!(a, Ability::Replacement(Repl::DamageEdit(e)) if e.how == DamageHow::PreventHalfUp)
                    && !matches!(a, Ability::Replacement(Repl::DamageBody(b)) if b.prevents)
            });
        }
    }
    if mutation == Mutation::InsteadIgnored {
        for l in cards.iter_mut() {
            l.card.abilities.retain(|a| {
                !matches!(
                    a,
                    Ability::Replacement(Repl::DamageEdit(e)) if e.how != DamageHow::PreventHalfUp
                ) && !matches!(a, Ability::Replacement(Repl::DamageBody(b)) if !b.prevents)
                    && !matches!(
                        a,
                        Ability::Replacement(
                            Repl::DamageMultiply { .. }
                                | Repl::DamagePlus { .. }
                                | Repl::DiesExileInstead { .. }
                                | Repl::DiesExileInsteadReflexive { .. }
                                | Repl::ToGraveyardInstead { .. }
                                | Repl::DiesInstead { .. }
                                | Repl::MovedThen { .. }
                                | Repl::SelfToLibraryShuffled { .. }
                                | Repl::SelfDiscardedInstead { .. }
                                | Repl::TokensTimes(_)
                                | Repl::AnyTokensTimes(_)
                                | Repl::TokensChange { .. }
                                | Repl::TokensOf { .. }
                                | Repl::TokensMay(_)
                                | Repl::FirstTokensCopyHost
                                | Repl::PutCounters(_)
                                | Repl::GainLifeInstead { .. }
                                | Repl::LoseLifeTimes { .. }
                                | Repl::DrawInstead { .. }
                                | Repl::TextInstead(..)
                                | Repl::TokensEach { .. }
                        )
                    )
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{classify_missing, names, toggled};
    use std::collections::BTreeSet;

    /// The wrong-compile name reaches both producer crates, and only inside.
    #[test]
    fn a_toggle_reaches_the_front_end_and_the_compiler() {
        let seen = toggled(Some("x"), || {
            (gx_front::toggle::on("x"), gx_compile::toggle::on("x"))
        });
        assert_eq!(seen, (true, true));
        assert!(!gx_front::toggle::on("x") && !gx_compile::toggle::on("x"));
        assert!(!toggled(None, || gx_front::toggle::on("x")));
    }

    /// A trigger the program splits in two must not be taken for the ability printed after it.
    #[test]
    fn an_ability_is_named_only_where_the_counts_still_agree() {
        let (t, a) = (Some(0), Some(1));
        let (split, print) = ([t, t, a, a], [t, a, a]);
        assert!(names(&split, &print, 0));
        assert!(!names(&split, &print, 1));
        assert!(!names(&split, &print, 2));
        // A keyword the program holds as an activated ability, one for one.
        assert!(names(&[t, a, a], &[t, a, None], 2));
        assert!(!names(&[t, a], &[t, a, None], 2));
    }

    #[test]
    fn classify_missing_separates_unknown_outside_pool_and_not_lowered() {
        let snapshot: BTreeSet<String> = ["in-pool", "out-of-pool"]
            .into_iter()
            .map(str::to_owned)
            .collect();
        let pool: BTreeSet<String> = ["in-pool"].into_iter().map(str::to_owned).collect();

        assert_eq!(
            classify_missing("absent", &snapshot, &pool, None),
            "oracle id absent: not in the card-data release"
        );
        assert_eq!(
            classify_missing("out-of-pool", &snapshot, &pool, None),
            "oracle id out-of-pool: outside the census pool"
        );
        assert_eq!(
            classify_missing("in-pool", &snapshot, &pool, None),
            "oracle id in-pool: not lowered"
        );
        let kinds = ["Operation::ChooseObjects".to_owned(), "X::Y".to_owned()];
        assert_eq!(
            classify_missing("in-pool", &snapshot, &pool, Some(&kinds)),
            "oracle id in-pool: not lowered: Operation::ChooseObjects, X::Y"
        );
        assert_eq!(
            classify_missing("in-pool", &snapshot, &pool, Some(&[])),
            "oracle id in-pool: not lowered"
        );
        assert_eq!(
            classify_missing("absent", &snapshot, &pool, Some(&kinds)),
            "oracle id absent: not in the card-data release"
        );
    }
}
