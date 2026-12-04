//! A search arm: the flat strategy over the heuristic walk.
//!
//! At a searched point (`walk::searched`) the arm runs `flat::Searcher` from
//! the live position and answers with its choice. Every other decision is
//! answered by the registry's `heuristic`, so a point the search skips is
//! exactly the heuristic's answer.
//!
//! Names: `search-flat` is [`Config::DEFAULT`]; `search-flat-<sims>` sets the
//! simulations and a 48-decision walk (the depth of the report-only
//! search-sim rows).

use gx_core::control::{Decision, DecisionKind};
use gx_policy::Ctx as PolCtx;
use gx_search::sim::flat::Searcher;
use gx_search::sim::walk::searched;
use gx_search::sim::{Config, Never, Root, SearchCtx};
use gx_view::ce::part::Program;

use crate::arm::{Arm, Bot, Pos};

/// The walk depth of a `search-flat-<sims>` arm.
const WALK_CAP: u32 = 48;

/// The accepted forms, for an error text.
pub const FORMS: &str = "search-flat, search-flat-<sims>";

/// A searching seat.
pub struct SearchArm<'p> {
    name: String,
    s: Searcher<'p>,
    cfg: Config,
    prev: Option<(DecisionKind, u8, u16)>,
    base: Bot,
}

/// The settings a search arm name asks for: `None` when it is not a `search-`
/// name, `Some(Err)` when it is one in no accepted form.
pub fn config(name: &str) -> Option<Result<Config, String>> {
    let rest = name.strip_prefix("search-")?;
    let bad = || format!("no search arm called {name:?}; the accepted forms are {FORMS}");
    Some(match rest.strip_prefix("flat") {
        Some("") => Ok(Config::DEFAULT),
        Some(n) => match n.strip_prefix('-').and_then(|s| s.parse::<u32>().ok()) {
            Some(sims) if sims > 0 && !n[1..].starts_with('+') => Ok(Config {
                sims,
                walk_cap: WALK_CAP,
                ..Config::DEFAULT
            }),
            _ => Err(bad()),
        },
        None => Err(bad()),
    })
}

/// A fresh search arm called `name` over `program`, or `None` for a name that
/// is not a `search-` one.
pub fn of<'p>(name: &str, program: &'p dyn Program) -> Option<Result<Box<dyn Arm + 'p>, String>> {
    Some(config(name)?.map(|cfg| {
        let base = Bot::of("heuristic").expect("the registry has a heuristic");
        Box::new(SearchArm {
            name: name.to_owned(),
            s: Searcher::new(program),
            cfg,
            prev: None,
            base,
        }) as Box<dyn Arm + 'p>
    }))
}

impl Arm for SearchArm<'_> {
    fn name(&self) -> &str {
        &self.name
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.base.reset(seed, seat);
        self.prev = None;
    }

    fn answer(&mut self, pos: &mut Pos<'_, '_>, dec: &Decision, codes: &[u32], cx: &PolCtx) -> u16 {
        let choice = if searched(dec, self.prev) {
            let root = Root::new(&*pos.g, &*pos.d, pos.program, *dec, codes);
            self.s
                .run(&root, &SearchCtx { seed: cx.seed }, &self.cfg, &mut Never)
                .choice
        } else {
            self.base.answer(pos, dec, codes, cx)
        };
        self.prev = Some((dec.kind, dec.answerer, dec.frame));
        choice
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_resolve() {
        assert_eq!(config("search-flat"), Some(Ok(Config::DEFAULT)));
        let c = config("search-flat-16").unwrap().unwrap();
        assert_eq!((c.sims, c.walk_cap), (16, 48));
        assert_eq!(c.candidates, Config::DEFAULT.candidates);
        assert!(config("heuristic").is_none());
        for bad in [
            "search-",
            "search-tree",
            "search-flat-",
            "search-flat-0",
            "search-flat-x",
            "search-flatx",
        ] {
            let e = config(bad).unwrap().unwrap_err();
            assert!(e.contains(FORMS), "{bad}: {e}");
        }
    }
}
