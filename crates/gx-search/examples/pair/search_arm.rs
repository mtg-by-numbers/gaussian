//! Search arms: the flat strategy or the tree over the heuristic walk.
//!
//! At a searched point (`walk::searched`) the arm runs its searcher from the
//! live position and answers with its choice. Every other decision is
//! answered by the registry's `heuristic`, so a point the search skips is
//! exactly the heuristic's answer.
//!
//! The tree arm plays a declaration as the tree chose it: at the first
//! decision of an attack or block declaration it keeps the chosen macro
//! variant (`Outcome.variant`) and answers the declaration's later decisions
//! with `macro_step`, or with the heuristic's answer when the variant has no
//! legal step (`NO_STEP`). The heuristic is asked at every declaration
//! decision, so its block memory sees the whole declaration.
//!
//! Names: `search-flat` and `search-tree` are [`Config::DEFAULT`];
//! `search-flat-<sims>` and `search-tree-<sims>` set the simulations and a
//! 48-decision walk (the depth of the report-only search-sim rows).
//!
//! Every tree search adds to process-wide counters that [`report`] prints at
//! the end of a run (the cost row: searches, nodes, decisions walked and
//! replayed). No clock is read.

use std::sync::atomic::{AtomicU64, Ordering};

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::class_of;
use gx_policy::Ctx as PolCtx;
use gx_search::sim::flat;
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_search::tree;
use gx_search::tree::macros::{NO_STEP, Variant, declaration, macro_step};
use gx_view::ce::part::Program;

use crate::arm::{Arm, Bot, Pos};

/// The walk depth of a `search-flat-<sims>` or `search-tree-<sims>` arm.
const WALK_CAP: u32 = 48;

/// The accepted forms, for an error text.
pub const FORMS: &str = "search-flat, search-flat-<sims>, search-tree, search-tree-<sims>";

/// Which search an arm runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// SR1B's flat strategy.
    Flat,
    /// SR2B's tree.
    Tree,
}

/// The searcher an arm holds.
enum Engine<'p> {
    Flat(flat::Searcher<'p>),
    Tree(tree::Searcher<'p>),
}

/// A searching seat.
pub struct SearchArm<'p> {
    name: String,
    s: Engine<'p>,
    cfg: Config,
    prev: Option<Decision>,
    /// The macro variant of the declaration in progress, if the tree chose
    /// one at its first decision.
    decl: Option<Variant>,
    base: Bot,
}

/// Tree searches, and their summed counters, over the whole run.
static SEARCHES: AtomicU64 = AtomicU64::new(0);
static NODES: AtomicU64 = AtomicU64::new(0);
static WALKED: AtomicU64 = AtomicU64::new(0);
static REPLAYED: AtomicU64 = AtomicU64::new(0);
static DIVERGED: AtomicU64 = AtomicU64::new(0);
static MACRO_STEPS: AtomicU64 = AtomicU64::new(0);
/// Searches whose choice is not the heuristic's, by the high nibble of the
/// base code's class and of the chosen code's class (`legal::class`).
static CHANGED: [[AtomicU64; 16]; 16] = [const { [const { AtomicU64::new(0) }; 16] }; 16];

/// The settings a search arm name asks for: `None` when it is not a `search-`
/// name, `Some(Err)` when it is one in no accepted form.
pub fn config(name: &str) -> Option<Result<(Kind, Config), String>> {
    let rest = name.strip_prefix("search-")?;
    let bad = || format!("no search arm called {name:?}; the accepted forms are {FORMS}");
    let (kind, n) = if let Some(n) = rest.strip_prefix("flat") {
        (Kind::Flat, n)
    } else if let Some(n) = rest.strip_prefix("tree") {
        (Kind::Tree, n)
    } else {
        return Some(Err(bad()));
    };
    Some(match n {
        "" => Ok((kind, Config::DEFAULT)),
        n => match n.strip_prefix('-').and_then(|s| s.parse::<u32>().ok()) {
            Some(sims) if sims > 0 && !n[1..].starts_with('+') => Ok((
                kind,
                Config {
                    sims,
                    walk_cap: WALK_CAP,
                    ..Config::DEFAULT
                },
            )),
            _ => Err(bad()),
        },
    })
}

/// A fresh search arm called `name` over `program`, or `None` for a name that
/// is not a `search-` one.
pub fn of<'p>(name: &str, program: &'p dyn Program) -> Option<Result<Box<dyn Arm + 'p>, String>> {
    Some(config(name)?.map(|(kind, cfg)| {
        let base = Bot::of("heuristic").expect("the registry has a heuristic");
        let s = match kind {
            Kind::Flat => Engine::Flat(flat::Searcher::new(program)),
            Kind::Tree => Engine::Tree(tree::Searcher::new(program)),
        };
        Box::new(SearchArm {
            name: name.to_owned(),
            s,
            cfg,
            prev: None,
            decl: None,
            base,
        }) as Box<dyn Arm + 'p>
    }))
}

/// The tree's cost row over the run, or `None` when no tree searched.
pub fn report() -> Option<String> {
    let n = SEARCHES.load(Ordering::Relaxed);
    if n == 0 {
        return None;
    }
    let per = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / n as f64;
    Some(
        format!(
            "pair: tree cost: {n} searches; per search {:.1} nodes, {:.1} decisions walked, \
         {:.1} replayed, {:.2} diverged; {} declaration steps played by macro",
            per(&NODES),
            per(&WALKED),
            per(&REPLAYED),
            per(&DIVERGED),
            MACRO_STEPS.load(Ordering::Relaxed),
        ) + &changed(),
    )
}

/// The searches whose choice left the heuristic's, as `base class -> chosen
/// class: count` (class bytes as `legal::class` names them, high nibble).
fn changed() -> String {
    let mut out = String::from("; changed from the heuristic:");
    let mut any = false;
    for (b, row) in CHANGED.iter().enumerate() {
        for (c, n) in row.iter().enumerate() {
            let n = n.load(Ordering::Relaxed);
            if n > 0 {
                any = true;
                out += &format!(" {:#04x}->{:#04x} {n}", b << 4, c << 4);
            }
        }
    }
    if !any {
        out += " none";
    }
    out
}

fn count(o: &tree::Outcome) {
    SEARCHES.fetch_add(1, Ordering::Relaxed);
    NODES.fetch_add(u64::from(o.nodes), Ordering::Relaxed);
    WALKED.fetch_add(o.decisions, Ordering::Relaxed);
    REPLAYED.fetch_add(o.replayed, Ordering::Relaxed);
    DIVERGED.fetch_add(u64::from(o.diverged), Ordering::Relaxed);
}

/// Whether `dec` continues the declaration `prev` was part of.
fn continues(dec: &Decision, prev: Option<&Decision>) -> bool {
    declaration(dec)
        && prev
            .is_some_and(|p| (p.kind, p.answerer, p.frame) == (dec.kind, dec.answerer, dec.frame))
}

impl SearchArm<'_> {
    /// The tree's answer at `dec`: a search at a searched point, the kept
    /// macro variant inside a declaration, the heuristic elsewhere.
    fn tree_answer(
        &mut self,
        pos: &mut Pos<'_, '_>,
        dec: &Decision,
        codes: &[u32],
        cx: &PolCtx,
    ) -> u16 {
        let Engine::Tree(s) = &mut self.s else {
            unreachable!("a tree arm holds a tree");
        };
        let decl = declaration(dec);
        // The heuristic answers every declaration decision, so its block
        // memory follows the declaration; its answer is the fallback.
        let base = decl.then(|| self.base.answer(pos, dec, codes, cx));
        if continues(dec, self.prev.as_ref()) {
            let base = base.unwrap_or(0);
            return match self.decl {
                Some(v) => {
                    let step = macro_step(v, &*pos.g, dec, codes, base);
                    MACRO_STEPS.fetch_add(1, Ordering::Relaxed);
                    if step == NO_STEP { base } else { step }
                }
                None => base,
            };
        }
        self.decl = None;
        let prev = self.prev.map(|p| (p.kind, p.answerer, p.frame));
        if !searched(dec, prev) {
            return base.unwrap_or_else(|| self.base.answer(pos, dec, codes, cx));
        }
        let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes).after(self.prev.as_ref());
        let o = s.run(&root, &SearchCtx { seed: cx.seed }, &self.cfg, &mut Never);
        count(&o);
        if o.choice != o.base {
            let class =
                |i: u16| usize::from(codes.get(usize::from(i)).map_or(0, |&c| class_of(c)) >> 4);
            CHANGED[class(o.base)][class(o.choice)].fetch_add(1, Ordering::Relaxed);
        }
        if decl && o.searched {
            self.decl = o.variant;
        }
        o.choice
    }
}

impl Arm for SearchArm<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.base.reset(seed, seat);
        self.prev = None;
        self.decl = None;
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let choice = match &mut self.s {
            Engine::Tree(_) => self.tree_answer(pos, dec, codes, cx),
            Engine::Flat(s) => {
                let prev: Option<(DecisionKind, u8, u16)> =
                    self.prev.map(|p| (p.kind, p.answerer, p.frame));
                if searched(dec, prev) {
                    let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes);
                    s.run(&root, &SearchCtx { seed: cx.seed }, &self.cfg, &mut Never)
                        .choice
                } else {
                    self.base.answer(pos, dec, codes, cx)
                }
            }
        };
        self.prev = Some(*dec);
        choice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve() {
        assert_eq!(
            config("search-flat"),
            Some(Ok((Kind::Flat, Config::DEFAULT)))
        );
        assert_eq!(
            config("search-tree"),
            Some(Ok((Kind::Tree, Config::DEFAULT)))
        );
        let (k, c) = config("search-flat-16").unwrap().unwrap();
        assert_eq!((k, c.sims, c.walk_cap), (Kind::Flat, 16, 48));
        assert_eq!(c.candidates, Config::DEFAULT.candidates);
        let (k, c) = config("search-tree-400").unwrap().unwrap();
        assert_eq!((k, c.sims, c.walk_cap), (Kind::Tree, 400, 48));
        assert!(config("heuristic").is_none());
        for bad in [
            "search-",
            "search-trees",
            "search-flat-",
            "search-flat-0",
            "search-flat-x",
            "search-flatx",
            "search-tree-",
            "search-tree-0",
            "search-tree-+5",
        ] {
            let e = config(bad).unwrap().unwrap_err();
            assert!(e.contains(FORMS), "{bad}: {e}");
        }
    }
}
