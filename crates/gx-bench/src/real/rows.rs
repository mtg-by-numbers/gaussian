//! `gx-bench::real::rows`: the front end's lowered cards to program rows
//! (one per card face) and the deck check's facts of them.
//!
//! Moved out of [`super`] unchanged except for [`deck_facts`], which counts
//! every face of a two-faced card (CR 712.9, 903.4).

use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile, types};
use gx_front::lower;

use super::{case, legality_of};

/// The colour a nonland card's cost needs (WUBRG index), `Some(None)` for
/// colourless, `None` for two or more colours.
pub(crate) fn colour_of(r: &Row) -> Option<Option<u8>> {
    let mut c = None;
    for (i, &p) in r.cost.iter().take(5).enumerate() {
        if p > 0 {
            if c.is_some() {
                return None;
            }
            c = Some(i as u8);
        }
    }
    Some(c)
}

/// The row of one lowered card: a face carrying Class level bars through
/// [`gx_compile::class::compile_class`] (CR 717.2a), every other card through
/// [`compile`]. The bars are the levels the lowering recorded beside the card
/// ([`lower::Lowered::levels`]).
pub fn compile_row(l: &lower::Lowered, st: &Subtypes) -> Result<Row, Refusal> {
    if l.case.is_some() {
        return case::compile_with_gates(l, st).map(|(row, _)| row);
    }
    if l.levels.is_empty() {
        return compile(&l.card, st);
    }
    let bars: Vec<gx_compile::class::ClassBar> = l
        .levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect();
    gx_compile::class::compile_class(&l.card, &bars, st)
}

/// The deck check's facts per card id (see [`Real::facts`]); a name's
/// first id is its name id, so copies of one name count together; the
/// legality word from `legal` by Oracle id ([`legality_of`]).
pub(crate) fn deck_facts(
    cards: &[&lower::Lowered],
    rows: &[Row],
    legal: &std::collections::BTreeMap<String, [u8; 7]>,
) -> Vec<gx_prog::card::DeckFacts> {
    use gx_prog::card::{DeckFacts, Kinds};
    use gx_prog::table::NameId;
    let mut first = std::collections::BTreeMap::new();
    let mut v = vec![DeckFacts::new(NameId(0))];
    for (i, (l, r)) in cards.iter().zip(rows).enumerate() {
        let name = *first.entry(l.name.as_str()).or_insert(i as u32 + 1);
        // Every face counts: identity, producible colours and land types
        // (CR 903.4, 712.9: a modal back-face land is a land the deck can play).
        let faces: Vec<&gx_front::ir::card::Card> =
            core::iter::once(&l.card).chain(l.faces.iter()).collect();
        let mut f = gx_compile::layout::deck_facts(NameId(name), &faces);
        f.legality = legality_of(legal.get(&l.oracle_id));
        let mut k = 0;
        if r.supertypes & 2 != 0 {
            k |= Kinds::LEGENDARY.0;
        }
        if r.supertypes & 1 != 0 {
            k |= Kinds::BASIC.0;
        }
        if r.types & types::CREATURE != 0 {
            k |= Kinds::CREATURE.0;
        }
        f.kinds = Kinds(k);
        v.push(f);
    }
    v
}

/// Per-row `ADD_MANA` constant pools, as `kI`: each ability's, each
/// triggered ability's, and the spell routine's (`RealBook`'s word tables).
pub(super) type Words = (Vec<Vec<Vec<u32>>>, Vec<Vec<Vec<u32>>>, Vec<Vec<u32>>);

/// The constant pools of every row of the program (see [`Words`]).
pub(super) fn words(rows: &[Row]) -> Words {
    let word = |&(t, n): &(u8, u8)| {
        use gx_state::event::mana as m;
        m::word(m::key(0, t, m::GENERIC), n)
    };
    let pool = |adds: &[(u8, u8)], raw: &[u32]| -> Vec<u32> {
        adds.iter().map(word).chain(raw.iter().copied()).collect()
    };
    let mut out: Words = (Vec::new(), Vec::new(), Vec::new());
    for r in rows {
        out.0.push(
            r.abilities
                .iter()
                .map(|a| pool(&a.adds, &a.words))
                .collect(),
        );
        out.1
            .push(r.triggers.iter().map(|t| pool(&t.adds, &t.words)).collect());
        out.2.push(pool(&r.adds, &r.words));
    }
    out
}

/// Facts of a program that only a few cards make true, read once from its rows.
pub(crate) struct Rare {
    /// `Program::has_crimes` ([`crimes`]).
    pub(crate) crimes: bool,
    /// `Program::has_turn_rules` ([`turn_rules`]).
    pub(crate) turn_rules: bool,
    /// `Program::has_mana_spent`: some row reads the mana spent on a spell (CR 601.2h).
    pub(crate) mana_spent: bool,
}

impl Rare {
    /// The facts of `rows`.
    pub(crate) fn of(rows: &[Row]) -> Self {
        Self {
            crimes: crimes(rows),
            turn_rules: turn_rules(rows),
            mana_spent: rows.iter().any(Row::reads_mana_spent),
        }
    }
}

/// The `Program` methods of [`Rare`], read from `$s.rare`.
macro_rules! rare_methods {
    ($s:ident) => {
        fn has_crimes(&$s) -> bool {
            $s.rare.crimes
        }
        fn has_turn_rules(&$s) -> bool {
            $s.rare.turn_rules
        }
        fn has_mana_spent(&$s) -> bool {
            $s.rare.mana_spent
        }
    };
}
pub(crate) use rare_methods;

/// Whether some card has a "commits a crime" trigger, or a condition or count
/// that reads the `CRIMES` tally (`Program::has_crimes`, CR 700.13): the
/// tally's cap is set by any such read, a trigger row's event by the trigger.
fn crimes(rows: &[Row]) -> bool {
    let on = gx_prog::spell::On::CommitsCrime;
    tally(rows).of(usize::from(gx_prog::spell::tally::CRIMES)) > 0
        || rows.iter().any(|r| r.triggers.iter().any(|t| t.on == on))
}

/// Whether some row's ops give a seat a rule for the turn
/// (`Program::has_turn_rules`, CR 611.2a).
fn turn_rules(rows: &[Row]) -> bool {
    let g = gx_prog::player_rule::grants;
    rows.iter().any(|r| {
        g(&r.ops) || r.abilities.iter().any(|a| g(&a.ops)) || r.triggers.iter().any(|t| g(&t.ops))
    })
}

/// The loop fingerprint's tally caps over every row (`Program::tally_clamp`).
pub(crate) fn tally(rows: &[Row]) -> gx_prog::spell::tally::Clamp {
    let mut all = gx_prog::spell::tally::Clamp::MASKED;
    rows.iter().for_each(|r| all.merge(&r.tally_clamp()));
    all
}
