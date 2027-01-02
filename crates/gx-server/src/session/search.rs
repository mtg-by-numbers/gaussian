//! `gx-server::session::search`: a hosted search seat answers from the live
//! position.
//!
//! A search seat ([`crate::bot::Policy::Search`]) roots `gx-search` at the
//! decision posed to it and plays the search's choice: the tree
//! ([`gx_search::tree`]) or the flat strategy
//! ([`gx_search::sim::flat`]), with its checked settings
//! ([`crate::search_settings`]) and a decision seed that is a child of the
//! table's bot seed, never of the game seed
//! (`gx_policy::seed::decision_seed`). Every decision it does not search —
//! a decision the walk never scores, a declaration's later decision, and
//! every decision once the game's simulations are spent — is its base
//! policy's, answered as a native seat answers
//! ([`Session::native_choose_with`]).
//!
//! The tree walks with `hbot` and the program's printed card facts
//! (`gx_policy::WithFacts`), and the base answers with the same facts
//! attached, as the pair harness's tree arm does (`gx-run`'s
//! `pair/search_arm.rs`; D26, SRCH-FLIP2). The facts table is built once per
//! seat and game, at its first answer. `walk = "heuristic"`
//! ([`crate::search_settings::Walk`]) is the seat before D26 reached the
//! server: the tree walks with the heuristic and the base answers without
//! facts, exactly as a native seat. The flat strategy always walks with the
//! heuristic.
//!
//! A declaration is one macro edge in the tree, so the tree chooses its
//! variant at the declaration's first decision and the seat plays the rest of
//! the declaration with [`macro_step`], as the play runner's search seat does
//! (`crates/gx-bench/examples/play/seat.rs`).
//!
//! A search must run without the caller's lock (one lock serves every table in
//! the web site): [`Session::search_job`] copies what the search reads out of the
//! session under the lock and [`SearchJob::run`] searches over the copy.
//! [`Session::search_choose`] is that pair when the decision is searched. A
//! late answer is refused as stale by [`Session::answer`] like any other.
//!
//! Design: [18-production-service.md](../../../../docs/hld/18-production-service.md),
//! [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md); module map row
//! in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::{Decision, DecisionKind};
use gx_encode::facts::CardFacts;
use gx_policy::seed::decision_seed;
use gx_policy::{Hbot, WithFacts};
use gx_search::sim::walk::searched;
use gx_search::sim::{Never, Root, SearchCtx, flat};
use gx_search::tree;
use gx_search::tree::macros::{self, NO_STEP, Variant};
use gx_view::ce::part::Program;

use crate::bot::SearchSeat;
use crate::search_settings::{SearchSettings, Strategy};

use super::{Answer, Dv, N, Session, St, State};

/// The previous decision as the walk's `searched` reads it.
fn prev_triple(prev: Option<Decision>) -> Option<(DecisionKind, u8, u16)> {
    prev.map(|p| (p.kind, p.answerer, p.frame))
}

/// Whether `d` continues the declaration `prev` was part of.
fn continues(d: &Decision, prev: Option<&Decision>) -> bool {
    macros::declaration(d)
        && prev.is_some_and(|p| (p.kind, p.answerer, p.frame) == (d.kind, d.answerer, d.frame))
}

/// The printed card facts the seat walks and answers its base with: built
/// from `prog`'s `cards` cards into `slot` at the first call of a seat that
/// walks with `hbot` ([`SearchSettings::hbot`]), `None` for any other seat.
fn facts_of<'s>(
    settings: &SearchSettings,
    slot: &'s mut Option<Box<CardFacts>>,
    prog: &dyn Program,
    cards: u16,
) -> Option<&'s CardFacts> {
    if !settings.hbot() {
        return None;
    }
    Some(&**slot.get_or_insert_with(|| Box::new(CardFacts::build(prog, cards))))
}

/// What a search reads, copied out of the session so the search runs without
/// it: the store and its `derived` by value (as a snapshot copies them), the
/// decision and its legal list, the decision answered before it, the seat's
/// decision ordinal, the posed tag the answer carries and the program's
/// card count, for the facts table ([`Session::search_job`]).
pub struct SearchJob {
    g: Box<St>,
    d: Box<Dv>,
    decision: Decision,
    codes: Vec<u32>,
    prev: Option<Decision>,
    ordinal: u32,
    seat: u8,
    tag: u32,
    cards: u16,
}

/// The position of a posed decision, copied out of the session for a bot that
/// searches outside this crate ([`Session::position`]).
///
/// It is the whole game, hidden cards included: a bot must read it as its seat
/// sees it (`gx_encode::SeatView`) and deal the hidden cards anew before it
/// plays anything out.
pub struct Position {
    /// The store.
    pub g: Box<St>,
    /// Its derived views, the characteristics pulled.
    pub d: Box<Dv>,
    /// The posed decision.
    pub decision: Decision,
    /// Its legal list, in the engine's order.
    pub codes: Vec<u32>,
    /// The tag an [`Answer`] to it carries.
    pub tag: u32,
}

impl SearchJob {
    /// Runs the seat's strategy over the copied position with `prog`, adds the
    /// simulations to the seat's game budget, and answers the posed decision.
    pub fn run(&self, prog: &dyn Program, s: &mut SearchSeat) -> Answer {
        let cx = SearchCtx {
            seed: decision_seed(s.seed, self.seat, u64::from(self.ordinal)),
        };
        let cfg = s.settings.config();
        // The evaluator carries the base-policy prior shares. A seat that
        // walks with `hbot` gives the evaluator's base policy the facts too,
        // as the pair arm does; the table is copied only when a share is on.
        let mut eval = s.settings.eval();
        if s.settings.hbot()
            && (s.settings.base_prior_own | s.settings.base_prior_opp) != 0
            && let Some(f) = facts_of(&s.settings, &mut s.facts, prog, self.cards)
        {
            eval = eval.with_facts(std::sync::Arc::new(f.clone()));
        }
        let root = Root::new(&self.g, &self.d, prog, self.decision, &self.codes);
        let (choice, sims) = match s.settings.strategy {
            Strategy::Flat => {
                let o = flat::Searcher::new(prog)
                    .with_eval(eval)
                    .run(&root, &cx, &cfg, &mut Never);
                (o.choice, o.sims)
            }
            Strategy::Tree => {
                let root = root.after(self.prev.as_ref());
                let o = match facts_of(&s.settings, &mut s.facts, prog, self.cards) {
                    Some(f) => {
                        // Boxed: it carries five copies of the walk policy.
                        let pol = WithFacts::new(Hbot::new(), f);
                        let mut t =
                            Box::new(tree::Searcher::with_policy(prog, pol).with_eval(eval));
                        t.run(&root, &cx, &cfg, &mut Never)
                    }
                    None => tree::Searcher::new(prog)
                        .with_eval(eval)
                        .run(&root, &cx, &cfg, &mut Never),
                };
                if macros::declaration(&self.decision) && o.searched {
                    s.decl = o.variant;
                }
                (o.choice, o.sims)
            }
        };
        s.used = s.used.saturating_add(u64::from(sims));
        let id = self
            .codes
            .get(usize::from(choice))
            .or(self.codes.first())
            .copied()
            .unwrap_or(0);
        Answer {
            tag: self.tag,
            ids: vec![id],
        }
    }
}

impl<P: Program> Session<P> {
    /// The search seat `seat`'s answer to the posed decision, when it is the
    /// seat's; `None` otherwise. A decision the seat does not search, and
    /// every decision after the game's simulations are spent, is the base
    /// policy's ([`Session::native_choose_with`]). Nothing changes in the session:
    /// apply the answer with [`Session::answer`].
    pub fn search_choose(&mut self, seat: u8, s: &mut SearchSeat) -> Option<Answer> {
        let State::Posed(p) = &self.state else {
            return None;
        };
        let d = p.decision;
        if d.answerer != seat {
            return None;
        }
        // A declaration's later decisions are not searched again: the tree
        // chose the declaration's macro variant at its first decision, and
        // the seat plays the rest of it with that variant (the play runner's
        // `choose`). A buffered `DeclareAttackers` step (`!self.attacks.is_empty()`)
        // is also a later step of the same declaration.
        let buffered_attack =
            d.kind == gx_core::control::DecisionKind::DeclareAttackers && !self.attacks.is_empty();
        if s.settings.strategy == Strategy::Tree
            && (continues(&d, self.prev.as_ref()) || buffered_attack)
        {
            let Some(v) = s.decl else {
                return self.base_choose(seat, s);
            };
            if v == Variant::Base {
                return self.base_choose(seat, s);
            }
            if macros::needs_base(v) {
                // The variant moves the base's attack: ask the base once,
                // then apply the rule to its answer.
                let base = self.base_choose(seat, s)?;
                return Some(self.refocus_answer(&d, v, base));
            }
            let Some(i) = self.macro_answer(&d, v) else {
                return self.base_choose(seat, s);
            };
            return Some(Answer {
                tag: self.tag()?,
                ids: vec![i],
            });
        }
        s.decl = None;
        let Some(job) = self.search_job(seat, s) else {
            return self.base_choose(seat, s);
        };
        Some(job.run(&self.prog, s))
    }

    /// The seat's base answer: its base policy's, with the card facts
    /// attached when the seat walks with `hbot`.
    fn base_choose(&mut self, seat: u8, s: &mut SearchSeat) -> Option<Answer> {
        let cards = self.cards();
        let facts = facts_of(&s.settings, &mut s.facts, &self.prog, cards);
        self.native_choose_with(seat, &mut s.base, facts)
    }

    /// Cards of the program: ids 1 to this (`names` holds id - 1).
    fn cards(&self) -> u16 {
        u16::try_from(self.names.len()).unwrap_or(u16::MAX)
    }

    /// Legal codes for macro continuation, filtering out already-buffered attackers when active.
    fn continuation_codes(&mut self, d: &Decision) -> Option<Vec<u32>> {
        let State::Posed(p) = &self.state else {
            return None;
        };
        if d.kind == gx_core::control::DecisionKind::DeclareAttackers && !self.attacks.is_empty() {
            let p = p.clone();
            let chosen = self.attacks.clone();
            return Some(self.remaining_attacks(&p, &chosen));
        }
        Some(p.codes.clone())
    }

    /// `base` after attack-focus variant `v`'s rule: the listed attack of the
    /// same creature at the variant's seat, else `base` itself.
    fn refocus_answer(&mut self, d: &Decision, v: Variant, base: Answer) -> Answer {
        let Some(codes) = self.continuation_codes(d) else {
            return base;
        };
        let at = base
            .ids
            .first()
            .and_then(|id| codes.iter().position(|c| c == id));
        let Some(at) = at.and_then(|i| u16::try_from(i).ok()) else {
            return base;
        };
        let step = macros::macro_step(v, &self.g, d, &codes, at);
        match codes.get(usize::from(step)) {
            Some(&id) if step != NO_STEP => Answer {
                tag: base.tag,
                ids: vec![id],
            },
            _ => base,
        }
    }

    /// Option id of the first legal step of macro variant `v` at `d`, or
    /// `None` when the variant has none here.
    fn macro_answer(&mut self, d: &Decision, v: Variant) -> Option<u32> {
        let codes = self.continuation_codes(d)?;
        let step = macros::macro_step(v, &self.g, d, &codes, NO_STEP);
        if step == NO_STEP {
            return None;
        }
        codes.get(usize::from(step)).copied()
    }

    /// What a search of the posed decision reads, copied out of the session so
    /// the search may run without its lock: `None` when the decision is not
    /// seat `seat`'s, is not a searched decision, or the game's simulations
    /// are spent (the caller then uses [`Session::search_choose`], which
    /// answers with the base).
    pub fn search_job(&mut self, seat: u8, s: &SearchSeat) -> Option<SearchJob> {
        let (decision, codes) = match &self.state {
            State::Posed(p) if p.decision.answerer == seat => (p.decision, p.codes.clone()),
            _ => return None,
        };
        if s.used >= s.caps.game_sims
            || !searched(&decision, prev_triple(self.prev))
            || (decision.kind == gx_core::control::DecisionKind::DeclareAttackers
                && !self.attacks.is_empty())
        {
            return None;
        }
        let ordinal = self.ordinals.get(usize::from(seat) % N).copied()?;
        let (g, d) = self.copied();
        Some(SearchJob {
            g,
            d,
            decision,
            codes,
            prev: self.prev,
            ordinal,
            seat,
            tag: self.tag()?,
            cards: self.cards(),
        })
    }

    /// The store and its derived view by value. The view is pulled before the
    /// copy, as `native_choose` pulls it for the base: a search reads the same
    /// view the seat's policy would.
    fn copied(&mut self) -> (Box<St>, Box<Dv>) {
        self.pull_chars();
        let mut g = Box::new(St::EMPTY);
        *g = *self.g;
        let mut d = Box::new(Dv::ZERO);
        *d = *self.d;
        (g, d)
    }

    /// The position of the posed decision, for a bot outside this crate to
    /// search without this session: `None` when the decision is not seat
    /// `seat`'s, or is a declaration whose first attackers the session holds
    /// back (`session::attack`), which the position would not show. The answer,
    /// an option of [`Position::codes`], goes to [`Session::answer_bot`].
    pub fn position(&mut self, seat: u8) -> Option<Position> {
        let (decision, codes) = match &self.state {
            State::Posed(p) if p.decision.answerer == seat => (p.decision, p.codes.clone()),
            _ => return None,
        };
        if !self.attacks.is_empty() {
            return None;
        }
        let tag = self.tag()?;
        let (g, d) = self.copied();
        Some(Position {
            g,
            d,
            decision,
            codes,
            tag,
        })
    }
}
