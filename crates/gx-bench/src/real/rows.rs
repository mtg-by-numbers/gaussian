//! `gx-bench::real::rows`: the front end's lowered cards to program rows
//! (one per card face) and the deck check's facts of them.
//!
//! Moved out of [`super`] unchanged except for [`deck_facts`], which counts
//! every face of a two-faced card (CR 712.9, 903.4).

use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile};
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
    gx_compile::class::compile_class(&l.card, &bars(l), st)
}

/// The Class level bars the lowering recorded beside a card ([`lower::Lowered::levels`]).
fn bars(l: &lower::Lowered) -> Vec<gx_compile::class::ClassBar> {
    l.levels
        .iter()
        .map(|lv| gx_compile::class::ClassBar {
            cost: lv.cost,
            first: lv.first,
        })
        .collect()
}

/// Every face of one lowered card, with its Class level bars or Case marks,
/// through the census's call ([`gx_compile::layout::compile_lowered`]; CR
/// 712.1, 717.2a, 720.3a): a deck report and the census give a card one verdict.
pub fn compile_lowered(l: &lower::Lowered, st: &Subtypes) -> Result<Vec<Row>, Refusal> {
    let faces: Vec<&gx_front::ir::card::Card> = core::iter::once(&l.card).chain(&l.faces).collect();
    let case = l.case.map(|m| gx_compile::case::CaseBar {
        to_solve: m.to_solve,
        solved_first: m.solved_first,
    });
    gx_compile::layout::compile_lowered(&faces, l.layout, &bars(l), case, st)
}

/// The deck check's facts per card id (see [`Real::facts`]); a name's
/// first id is its name id, so copies of one name count together; the
/// legality word from `legal` by Oracle id ([`legality_of`]).
pub(crate) fn deck_facts(
    cards: &[&lower::Lowered],
    rows: &[Row],
    legal: &std::collections::BTreeMap<String, [u8; 7]>,
) -> Vec<gx_prog::card::DeckFacts> {
    use gx_prog::card::DeckFacts;
    use gx_prog::table::NameId;
    let mut first = std::collections::BTreeMap::new();
    let mut v = vec![DeckFacts::new(NameId(0))];
    for (i, (l, _)) in cards.iter().zip(rows).enumerate() {
        let name = *first.entry(l.name.as_str()).or_insert(i as u32 + 1);
        // Every face counts: identity, producible colours and land types
        // (CR 903.4, 712.9: a modal back-face land is a land the deck can play).
        let faces: Vec<&gx_front::ir::card::Card> =
            core::iter::once(&l.card).chain(l.faces.iter()).collect();
        let mut f = gx_compile::layout::deck_facts(NameId(name), &faces);
        f.legality = legality_of(legal.get(&l.oracle_id));
        v.push(f);
    }
    v
}

/// Facts of a program that only a few cards make true, read once from its rows.
pub(crate) struct Rare {
    /// `Program::has_crimes` ([`crimes`]).
    pub(crate) crimes: bool,
    /// `Program::has_turn_rules` ([`turn_rules`]).
    pub(crate) turn_rules: bool,
    /// `Program::has_end_costs`: a payment ends an effect of some row (CR 116.2c).
    pub(crate) end_costs: bool,
    /// `Program::has_mana_spent`: some row reads the mana spent on a spell (CR 601.2h).
    pub(crate) mana_spent: bool,
    /// `Program::has_spell_copy`: some row copies a stack object (CR 707.10).
    pub(crate) spell_copy: bool,
    /// `Program::has_damage_pairs`: some row reads per-turn damage pairs (CR 120.3).
    pub(crate) damage_pairs: bool,
    /// `Program::reads_combat_seats`: some row asks who was dealt combat damage by what (CR 510.2).
    pub(crate) combat_seats: bool,
    /// `Program::reads_counters_put`: some row asks who put counters on an object (CR 122.6).
    pub(crate) counters_put: bool,
    /// `Program::reads_fought`: some row asks what its source fights (CR 509.1g, 608.2h).
    pub(crate) fought: bool,
    /// `Program::reads_crewed`: some row asks what crewed or saddled it (CR 702.122c, 702.171c).
    pub(crate) crewed: bool,
    /// `Program::reads_base_size`: some filter asks for a base size (CR 208.4b).
    pub base_size: bool,
    /// `Program::reads_was_cast`: some row asks whether an object was cast (CR 601.2a).
    pub(crate) was_cast: bool,
    /// `Program::shares_target_types`: two targets of some row must share a creature type (CR 608.2h).
    pub(crate) target_types: bool,
    /// `Program::reads_pairs`: some row asks whether a creature is paired (CR 702.95b).
    pub(crate) pairs: bool,
    /// `Program::keeps_choices`: some row keeps a choice as its ability resolves (CR 607.2d).
    pub(crate) choices: bool,
    /// `Program::reads_arrivals`: some row reads the graveyard arrival code (CR 400.7).
    pub(crate) arrivals: bool,
    /// `Program::has_prevented_trigger`: some row has the trigger (CR 615.13).
    pub(crate) prevented: bool,
    /// `Program::rare`: the word, set once the book is whole ([`Rare::with_word`]).
    pub(crate) word: u32,
    /// Some row has a state trigger (CR 603.8).
    state: bool,
    /// Some row reads excess damage (CR 120.10).
    excess: bool,
    /// `Program::has_first_tap`: some trigger asks for the first time a permanent became tapped this turn
    /// (CR 603.2).
    pub(crate) first_tap: bool,
    /// `Program::has_first_counter`: some trigger asks for the first time counters were put on a permanent
    /// this turn (CR 603.2, 122.6).
    pub(crate) first_counter: bool,
    /// `Program::has_activated_trigger`: some trigger hears an ability that is activated (CR 602.2).
    pub(crate) activated: bool,
}

impl Rare {
    /// The facts of `rows`.
    pub(crate) fn of(rows: &[Row]) -> Self {
        Self {
            crimes: crimes(rows),
            turn_rules: turn_rules(rows),
            end_costs: super::effects::end_costs(rows),
            mana_spent: rows.iter().any(Row::reads_mana_spent),
            spell_copy: rows.iter().any(Row::copies_spell),
            damage_pairs: rows.iter().any(Row::reads_damage_pairs),
            combat_seats: rows.iter().any(Row::reads_combat_seats),
            counters_put: rows.iter().any(Row::reads_counters_put),
            fought: rows.iter().any(Row::reads_fought),
            crewed: rows.iter().any(Row::reads_crewed),
            base_size: rows.iter().any(Row::reads_base_size),
            was_cast: rows.iter().any(Row::reads_was_cast),
            target_types: rows.iter().any(Row::shares_target_types),
            pairs: rows.iter().any(Row::reads_pairs),
            choices: rows.iter().any(Row::keeps_choices),
            arrivals: rows.iter().any(Row::reads_arrivals),
            prevented: (rows.iter()).any(|r| {
                r.triggers
                    .iter()
                    .any(|t| t.on == gx_prog::spell::On::DamagePrevented)
            }),
            word: 0,
            state: rows
                .iter()
                .any(|r| r.triggers.iter().any(|t| t.on == gx_prog::spell::On::State)),
            excess: rows.iter().any(Row::reads_excess),
            first_tap: (rows.iter()).any(|r| r.asks_first(gx_prog::spell::BECAME_TAPPED)),
            first_counter: (rows.iter()).any(|r| {
                use gx_prog::spell::{GOT_CHARGE, GOT_COUNTER, GOT_PLUS_ONE};
                r.asks_first(GOT_COUNTER | GOT_PLUS_ONE | GOT_CHARGE)
            }),
            activated: (rows.iter().flat_map(|r| &r.triggers))
                .any(|t| matches!(t.on, gx_prog::spell::On::Activated(_))),
        }
    }

    /// These facts with the word `scan` read off the whole book: the state and
    /// excess bits are the rows' own, since the scan cannot tell them.
    pub(crate) fn with_word(mut self, scan: u32) -> Self {
        use gx_prog::rare::{EXCESS, STATE};
        let own = if self.state { STATE } else { 0 } | if self.excess { EXCESS } else { 0 };
        self.word = (scan & !(STATE | EXCESS)) | own;
        self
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
        fn has_end_costs(&$s) -> bool {
            $s.rare.end_costs
        }
        fn has_mana_spent(&$s) -> bool {
            $s.rare.mana_spent
        }
        fn has_spell_copy(&$s) -> bool {
            $s.rare.spell_copy
        }
        fn has_damage_pairs(&$s) -> bool {
            $s.rare.damage_pairs
        }
        fn reads_combat_seats(&$s) -> bool {
            $s.rare.combat_seats
        }
        fn reads_counters_put(&$s) -> bool {
            $s.rare.counters_put
        }
        fn reads_fought(&$s) -> bool {
            $s.rare.fought
        }
        fn reads_crewed(&$s) -> bool {
            $s.rare.crewed
        }
        fn reads_base_size(&$s) -> bool {
            $s.rare.base_size
        }
        fn reads_was_cast(&$s) -> bool {
            $s.rare.was_cast
        }
        fn shares_target_types(&$s) -> bool {
            $s.rare.target_types
        }
        fn reads_pairs(&$s) -> bool {
            $s.rare.pairs
        }
        fn keeps_choices(&$s) -> bool {
            $s.rare.choices
        }
        fn reads_arrivals(&$s) -> bool {
            $s.rare.arrivals
        }
        fn has_first_tap(&$s) -> bool {
            $s.rare.first_tap
        }
        fn has_first_counter(&$s) -> bool {
            $s.rare.first_counter
        }
        fn has_activated_trigger(&$s) -> bool {
            $s.rare.activated
        }
        fn has_prevented_trigger(&$s) -> bool {
            $s.rare.prevented
        }
        fn rare(&$s) -> u32 {
            $s.rare.word
        }
        fn has_rooms(&$s) -> bool {
            $s.dfc.has_rooms()
        }
        fn meld_pair(&$s, card: u16) -> Option<(u16, u16)> {
            $s.dfc.meld_pair(card)
        }
        // CR 709.5h: a half's unlock row belongs to that half's own door.
        fn trigger_door(&$s, card: u16, face: u8, i: u8) -> u8 {
            let unlock = $s.trigger(card, face, i).is_some_and(|t| t.on == gx_prog::spell::On::Unlock);
            if unlock && matches!(face, 1 | 2) { face } else { 0 }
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

impl super::RealBook {
    /// The book with its rare-parts word made (`Program::rare`), once, from
    /// the methods of the whole book.
    pub(super) fn sealed(mut self) -> Self {
        let scan = gx_view::ce::part::Program::rare_scan(&self);
        // The lists of the rows are linked by now: the book's one list says it (CR 120.10).
        let excess =
            |w: &gx_prog::spell::tally::Watch| w.edge == gx_prog::spell::tally::edge::EXCESS_DEALT;
        self.rare.excess |= self.watches.all().iter().any(excess);
        self.rare = self.rare.with_word(scan);
        self
    }
}
