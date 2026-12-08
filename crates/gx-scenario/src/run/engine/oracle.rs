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

mod program;

use super::{Mutation, ScenarioProgram, not_impl, refused};
use crate::dsl::{Lined, Setup};
use crate::run::Refusal;
use gx_bench::real::RealBook;
use gx_front::ir::filter::{CardType, Supertype};
use gx_front::lower::{Lowered, index::Index};
use gx_front::ogram::{self, Release};
use gx_prog::card::{DeckFacts, Kinds};
use gx_prog::table::NameId;
use gx_view::ce::part::Program;
use std::collections::BTreeMap;
use std::sync::OnceLock;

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
    /// Def names in row order (card id = index + 1), for `FaceCtx::name`.
    def_names: Vec<String>,
    /// Printed P/T presence per `(def row, face index)`, for `FaceCtx::has_pt`.
    face_has_pt: Vec<Vec<bool>>,
    /// Subtype id of `"Vehicle"` in this book, for `FaceCtx::is_vehicle`.
    vehicle_subtype: Option<u16>,
    /// Active mutation applied to faces and spell timings.
    mutation: Mutation,
    /// Rows in the book, token faces included: filler cards take ids above.
    rows: u16,
    /// The deck check's facts of each def, from the compiled card (CR 903.4),
    /// computed while the wrong compile (if any) is on.
    facts: Vec<DeckFacts>,
    /// The subtype id of each subtype name the defs use ([`subtype_ids`]).
    subtypes: BTreeMap<String, u16>,
    /// Whether any def reads mana spent to cast a spell (`Program::has_mana_spent`).
    mana_spent: bool,
}

impl OracleBook {
    /// The card id of the one token face of printed size `"P/T"` the real
    /// cards make (a real table has no def for a token to name; `await`
    /// names it by its size), or of `"P/T Subtype"` when two faces share a
    /// size. `None` for another form of name, or none or several such faces.
    fn token_by_size(&self, name: &str) -> Option<u16> {
        let (size, sub) = name
            .split_once(' ')
            .map_or((name, None), |(a, b)| (a, Some(b)));
        let sub = match sub {
            Some(w) => Some(*self.subtypes.get(w)?),
            None => None,
        };
        let (p, t) = size.split_once('/')?;
        let (p, t): (i16, i16) = (p.parse().ok()?, t.parse().ok()?);
        let first = u16::try_from(self.names.len()).ok()? + 1;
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
            Prog::Real(b) => b.names.get(name).map(|&r| r as u32 + 1),
        }
    }

    /// The id of a subtype a scenario names.
    pub fn subtype_id(&self, name: &str) -> Option<u16> {
        match self {
            Prog::Scen(p) => p.subtype_id(name),
            Prog::Real(b) => b.subtypes.get(name).copied(),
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
            Prog::Real(b) => b.token_by_size(name),
        }
    }

    pub(crate) fn is_ascend_card(&self, card: u16) -> bool {
        match self {
            Prog::Scen(p) => p.is_ascend_card(card),
            Prog::Real(_) => false,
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

/// What opening the release gave, once per process.
enum Gate {
    /// No release (the reason names where it should be).
    Missing(String),
    Failed(String),
    Open(Index),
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
        match Release::open(&dir).and_then(|rel| Index::open(&rel)) {
            Ok(i) => Gate::Open(i),
            Err(e) => Gate::Failed(format!("oracle release at {}: {e:?}", dir.display())),
        }
    })
}

const MISSING: &str = "oracle def: no card data (.cards/oracle-grammar)";

/// Runs `f` with the wrong compile `name` on in the front end and the compiler.
fn toggled<R>(name: Option<&'static str>, f: impl FnOnce() -> R) -> R {
    gx_front::toggle::with(name, || gx_compile::toggle::with(name, f))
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
    let index = match gate() {
        Gate::Open(i) => i,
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
            match index.lower_one(id) {
                Ok(Some(l)) => cards.push(l),
                Ok(None) => {
                    return Err(at(
                        i,
                        refused(format!("oracle id {id}: not in the lowered index")),
                    ));
                }
                Err(e) => return Err(at(i, refused(format!("oracle id {id}: {e:?}")))),
            }
        }
        if mutation == Mutation::InsteadIgnored {
            use gx_front::ir::ability::{Ability, Repl};
            for l in &mut cards {
                l.card.abilities.retain(|a| {
                    !matches!(
                        a,
                        Ability::Replacement(
                            Repl::DamageMultiply { .. }
                                | Repl::DiesExileInstead { .. }
                                | Repl::ToGraveyardInstead { .. }
                                | Repl::DiesInstead { .. }
                                | Repl::SelfToLibraryShuffled { .. }
                        )
                    )
                });
            }
        }
        let refs: Vec<&Lowered> = cards.iter().collect();
        let book = RealBook::of(&refs).map_err(|e| at(0, refused(format!("oracle: {e}"))))?;
        let rows = (1..=u16::MAX)
            .take_while(|&c| book.row(c).is_some())
            .count();
        let names = defs
            .iter()
            .enumerate()
            .map(|(i, d)| (d.item.name.clone(), i))
            .collect();
        let def_names: Vec<String> = defs.iter().map(|d| d.item.name.clone()).collect();
        let face_has_pt: Vec<Vec<bool>> = cards
            .iter()
            .map(|l| {
                std::iter::once(l.card.pt.is_some())
                    .chain(l.faces.iter().map(|f| f.pt.is_some()))
                    .collect()
            })
            .collect();
        let (subtypes, mana_spent) = subtype_ids(&refs);
        let vehicle_subtype = subtypes.get("Vehicle").copied();
        let facts = cards
            .iter()
            .enumerate()
            .map(|(i, l)| facts_of(i, l))
            .collect();
        Ok(OracleBook {
            facts,
            book,
            names,
            def_names,
            face_has_pt,
            vehicle_subtype,
            mutation,
            rows: rows as u16,
            subtypes,
            mana_spent,
        })
    })
}

/// The subtype id of each subtype name `cards` use, as the real program numbers
/// them, and whether any compiled row reads mana spent (`Program::has_mana_spent`).
fn subtype_ids(cards: &[&Lowered]) -> (BTreeMap<String, u16>, bool) {
    let st = gx_compile::filter::Subtypes::default();
    match gx_bench::real::case::compile_all(cards, &st) {
        Ok((rows, _)) => (
            st.names().into_iter().collect(),
            rows.iter().any(gx_compile::layout::Row::reads_mana_spent),
        ),
        Err(_) => (BTreeMap::new(), false),
    }
}

/// The deck check's facts of def `i`: identity, produced colours and land
/// types from the compiler (CR 903.4), kinds from the card's types.
fn facts_of(i: usize, l: &Lowered) -> DeckFacts {
    // Every face counts (CR 903.4d, 903.4e): the back face or the inset joins the front.
    let faces: Vec<&gx_front::ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
    let mut f = gx_compile::layout::deck_facts(NameId(i as u32), &faces);
    f.legality = gx_prog::format::Legality::ALL_LEGAL;
    let has = |s: Supertype| l.card.supertypes.contains(&s);
    let mut k = 0;
    if has(Supertype::Legendary) {
        k |= Kinds::LEGENDARY.0;
    }
    if has(Supertype::Basic) {
        k |= Kinds::BASIC.0;
    }
    if l.card.types.contains(&CardType::Creature) {
        k |= Kinds::CREATURE.0;
    }
    if l.card.types.contains(&CardType::Planeswalker) {
        k |= Kinds::PLANESWALKER.0;
    }
    // The compiler's pairing kinds (CR 702.124k, 702.124m) join the type kinds.
    f.kinds = f.kinds.or(Kinds(k));
    f
}

#[cfg(test)]
mod tests {
    use super::toggled;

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
}
