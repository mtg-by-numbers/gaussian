//! Clairvoyant search arms: research ceilings, named `clair-`, never a seat.
//!
//! A `clair-` arm is a `search-tree` arm (the same grammar after `clair-`)
//! whose searcher was made clairvoyant (`gx_search::clair`) by the tokens that
//! end its name, in this order and each at most once:
//!
//! - a sight: `-masked` (the honest redeal through this path: the control,
//!   equal to the `search-` arm game for game), `-hands` (opponents' hands
//!   known, the rest redealt) or `-peek` (nothing redealt; chance reseeded);
//! - `-oracle<K>` (K in 1..=64): every new leaf scored by K playouts of
//!   [`ORACLE_CAP`] decisions at most, in the simulation's world;
//! - `-model.<abc>`: the walk's policy per seat, relative to the arm's own
//!   seat (`a` the next seat, then `b`, then `c`), each `b` (`hbot`, the tree's
//!   walk) or `h` (`heuristic`), so a pair rotation keeps it right; the arm's
//!   own seat walks `hbot`. Only the tree's `hbot` walk takes it.
//!
//! The base arm may carry the block a `search-` arm takes
//! (`clair-tree-25[leaf=mix;net=PATH;signals=...]-peek`): the same keys, the
//! same label parts. The network reads what the seat to act may see; only
//! the redeal of the hidden cards is left out.
//!
//! At least one token: `clair-tree-25-peek`, `clair-tree-25-oracle4`,
//! `clair-tree-25-peek-oracle4`, `clair-tree-25-model.hhh`. The name says
//! `clair` in every output that names the arm. The run file and the hosted
//! server have no such name (they refuse `peek` and `truelist`, and seat no
//! `pair` arm).

use gx_core::control::DecisionKind;
use gx_encode::facts::CardFacts;
use gx_encode::{Pending, SeatView};
use gx_policy::obs::Note;
use gx_policy::{Ctx as PolCtx, Hbot, Heuristic, Info, Policies, Policy, WithFacts};
use gx_search::clair::{Clair, Oracle, Sight};
use gx_search::eval::Spec;
use gx_search::sim::Config;
use gx_search::tree;
use gx_view::ce::part::Program;

use crate::pair::arm::{Arm, Bot};
use crate::pair::search_arm::{self, Kind, Walk};

/// Decisions one oracle playout answers before its static leaf is read.
pub const ORACLE_CAP: u32 = 4000;

/// The most oracle playouts a leaf takes.
pub const ORACLE_MAX: u32 = 64;

/// The accepted forms, for an error text.
pub const FORMS: &str = "clair-<a search-tree arm without its search- prefix>, then -masked, \
     -hands or -peek, then -oracle<K> (1..=64), then -model.<abc> (each b or h), in that order, \
     at least one";

/// A walk policy per seat: the seat the walk runs for picks the policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    /// `hbot` with the run's card facts.
    Hbot,
    /// `heuristic` with the run's card facts.
    Heuristic,
}

/// What a `clair-` name asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClairSpec {
    /// The tree's settings.
    pub cfg: Config,
    /// What the search knows.
    pub clair: Clair,
    /// The walk's policy at the seats after the arm's own (`None`: `hbot`).
    pub model: Option<[Model; 3]>,
    /// The evaluator the arm's `[...]` block writes (else the default).
    pub eval: Spec,
    /// The name results are compared by: `clair-`, the base arm's label
    /// without `search-`, then the tokens.
    pub label: String,
}

/// The settings behind `name`: `None` when it is not a `clair-` name,
/// `Some(Err)` when it is one in no accepted form.
pub fn spec(name: &str) -> Option<Result<ClairSpec, String>> {
    let rest = name.strip_prefix("clair-")?;
    let bad = || format!("no clairvoyant arm called {name:?}; the accepted forms are {FORMS}");
    let Some(toks) = tokens(rest) else {
        return Some(Err(bad()));
    };
    // The clairvoyant tokens, read from the end; each ranks below the one after it.
    let mut clair = Clair::MASKED;
    let mut model = None;
    let (mut end, mut rank, mut any) = (toks.len(), u8::MAX, false);
    while end > 0 {
        let t = toks[end - 1];
        let r = if let Some(m) = t.strip_prefix("model.") {
            model = Some(models(m).ok_or_else(bad));
            3
        } else if let Some(k) = t.strip_prefix("oracle") {
            let k = k
                .bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| k.parse::<u32>().ok())
                .flatten()
                .filter(|k| (1..=ORACLE_MAX).contains(k));
            let Some(playouts) = k else {
                return Some(Err(bad()));
            };
            clair.oracle = Some(Oracle {
                playouts,
                cap: ORACLE_CAP,
            });
            2
        } else {
            clair.sight = match t {
                "masked" => Sight::Masked,
                "hands" => Sight::Hands,
                "peek" => Sight::Peek,
                _ => break,
            };
            1
        };
        if r >= rank {
            return Some(Err(bad()));
        }
        (rank, any, end) = (r, true, end - 1);
    }
    let model = match model.transpose() {
        Ok(m) => m,
        Err(e) => return Some(Err(e)),
    };
    if !any || end == 0 {
        return Some(Err(bad()));
    }
    let base = format!("search-{}", toks[..end].join("-"));
    let suffix = toks[end..].iter().fold(String::new(), |s, t| s + "-" + t);
    Some(match search_arm::named(&base) {
        Some(Ok(search_arm::Named {
            kind: Kind::Tree,
            cfg,
            walk: Walk::Hbot,
            eval,
            label,
        })) => Ok(ClairSpec {
            cfg,
            clair,
            model,
            eval,
            label: format!(
                "clair-{}{suffix}",
                label.strip_prefix("search-").unwrap_or(&label)
            ),
        }),
        Some(Ok(_)) => Err(format!(
            "{name:?}: a clairvoyant arm is a tree with the hbot walk"
        )),
        Some(Err(e)) => Err(format!("{name:?}: {e}")),
        None => Err(bad()),
    })
}

/// `rest` split at its `-`s, except a `[key=value;...]` block (a path may hold
/// a `-`), which stays whole in the base arm's last token; `None` when text
/// follows the block's `]` with no `-`.
fn tokens(rest: &str) -> Option<Vec<&str>> {
    let Some(i) = rest.find(']') else {
        return Some(rest.split('-').collect());
    };
    let (head, tail) = rest.split_at(i + 1);
    let tail = tail.strip_prefix('-')?;
    Some(std::iter::once(head).chain(tail.split('-')).collect())
}

/// `abc`, three letters `b` or `h`.
fn models(m: &str) -> Option<[Model; 3]> {
    let b = m.as_bytes();
    if b.len() != 3 {
        return None;
    }
    let one = |c: u8| match c {
        b'b' => Some(Model::Hbot),
        b'h' => Some(Model::Heuristic),
        _ => None,
    };
    Some([one(b[0])?, one(b[1])?, one(b[2])?])
}

/// The walk policy of a clairvoyant tree: `hbot`, or under a model the policy
/// of the seat it was last reset for.
#[derive(Clone)]
pub struct ClairPol<'f> {
    hbot: WithFacts<'f, Hbot>,
    heuristic: WithFacts<'f, Heuristic>,
    /// The policy at each seat after `own` (`None`: `hbot` everywhere).
    model: Option<[Model; 3]>,
    /// The seat the arm sits at.
    own: u8,
    /// The policy answering now.
    at: Model,
}

impl<'f> ClairPol<'f> {
    /// `hbot` everywhere, or `model` after `own`.
    pub fn new(facts: &'f CardFacts, model: Option<[Model; 3]>) -> Self {
        Self {
            hbot: WithFacts::new(Hbot::new(), facts),
            heuristic: WithFacts::new(Heuristic::new(), facts),
            model,
            own: 0,
            at: Model::Hbot,
        }
    }

    /// The seat the arm sits at, for the model's relative seats.
    pub fn sit(&mut self, own: u8) {
        self.own = own;
    }

    fn pol(&mut self) -> &mut dyn Policy {
        match self.at {
            Model::Hbot => &mut self.hbot,
            Model::Heuristic => &mut self.heuristic,
        }
    }
}

impl Policy for ClairPol<'_> {
    fn info(&self) -> &'static Info {
        match self.at {
            Model::Hbot => self.hbot.info(),
            Model::Heuristic => self.heuristic.info(),
        }
    }

    fn reset(&mut self, seed: u64, seat: u8) {
        self.at = model_at(self.model, self.own, seat);
        self.pol().reset(seed, seat);
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &PolCtx) -> u16 {
        self.pol().choose(v, p, cx)
    }

    fn note(&self) -> Note {
        match self.at {
            Model::Hbot => self.hbot.note(),
            Model::Heuristic => self.heuristic.note(),
        }
    }

    fn forced(&mut self, kind: DecisionKind) -> bool {
        self.pol().forced(kind)
    }
}

/// The walk policy at `seat` for an arm at `own`: the model's entry for the
/// seats after `own` (`a` the next), `hbot` at `own` and with no model.
fn model_at(model: Option<[Model; 3]>, own: u8, seat: u8) -> Model {
    let rel = usize::from((seat % 4 + 4 - own % 4) % 4);
    match (model, rel) {
        (Some(m), 1..=3) => m[rel - 1],
        _ => Model::Hbot,
    }
}

/// A fresh clairvoyant tree searcher for `s` over `program`.
pub fn searcher<'p>(
    s: &ClairSpec,
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> tree::Searcher<'p, ClairPol<'p>> {
    let eval = s
        .eval
        .resolve()
        .with_facts(std::sync::Arc::new(facts.clone()));
    let mut t = tree::Searcher::with_policy(program, ClairPol::new(facts, s.model)).with_eval(eval);
    if s.cfg.tt {
        t.tt_reserve(search_arm::TT_ENTRIES);
    }
    t.clairvoyant(s.clair);
    t
}

/// A fresh `clair-` arm called `name`, or `None` for a name that is not one.
pub fn of<'p>(
    policies: &Policies,
    name: &str,
    program: &'p dyn Program,
    facts: &'p CardFacts,
) -> Option<Result<Box<dyn Arm + 'p>, String>> {
    Some(spec(name)?.map(|s| {
        let base = Bot::of(policies, "hbot").expect("the registry has hbot");
        search_arm::clair(&s.label, s.cfg, base, searcher(&s, program, facts))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clair_name_is_a_tree_arm_and_its_tokens() {
        let s = spec("clair-tree-25-peek").unwrap().unwrap();
        assert_eq!(
            (s.cfg.sims, s.clair.sight, s.clair.oracle),
            (25, Sight::Peek, None)
        );
        let s = spec("clair-tree-25-opp1-hands-oracle4-model.hbh")
            .unwrap()
            .unwrap();
        assert_eq!(s.cfg.opponent_limit, 1);
        assert_eq!(s.clair.sight, Sight::Hands);
        assert_eq!(s.clair.oracle.map(|o| o.playouts), Some(4));
        assert_eq!(
            s.model,
            Some([Model::Heuristic, Model::Hbot, Model::Heuristic])
        );
        let m = spec("clair-tree-100-masked").unwrap().unwrap();
        assert!(!m.clair.cheats());
        assert_eq!(
            m.cfg,
            search_arm::spec("search-tree-100").unwrap().unwrap().1
        );
        assert!(spec("search-tree-25").is_none());
        for bad in [
            "clair-tree-25",
            "clair-peek",
            "clair-tree-25-peek-hands",
            "clair-tree-25-oracle4-peek",
            "clair-tree-25-oracle0",
            "clair-tree-25-oracle65",
            "clair-tree-25-model.hh",
            "clair-tree-25-model.hhx",
            "clair-tree-25-heuristic-peek",
            "clair-flat-peek",
            "clair-tree-25-bogus-peek",
        ] {
            assert!(spec(bad).unwrap().is_err(), "{bad}");
        }
    }

    #[test]
    fn a_clair_name_takes_the_base_arms_block() {
        let b = "[leaf=mix;signals=life,hand,permanents;weights=1.2.3]";
        let s = spec(&format!("clair-tree-25{b}-peek-oracle4")).unwrap();
        let s = s.unwrap();
        assert_eq!(s.clair.sight, Sight::Peek);
        assert_ne!(s.eval, Spec::DEFAULT);
        assert_eq!(
            s.eval,
            search_arm::named(&format!("search-tree-25{b}"))
                .unwrap()
                .unwrap()
                .eval
        );
        assert!(s.label.starts_with("clair-tree-25[") && s.label.ends_with("-peek-oracle4"));
        assert!(spec("clair-tree-25[leaf=mix]").unwrap().is_err());
        assert!(spec("clair-tree-25[leaf=mix]peek").unwrap().is_err());
        assert!(spec("clair-tree-25[bogus=1]-peek").unwrap().is_err());
        assert!(spec("clair-flat-25[leaf=mix]-peek").unwrap().is_err());
    }

    #[test]
    fn the_model_is_relative_to_the_arms_seat() {
        let m = Some([Model::Heuristic, Model::Hbot, Model::Heuristic]);
        let at: Vec<Model> = (0..4).map(|s| model_at(m, 2, s)).collect();
        // Seat 2 is the arm's own; 3 is next, then 0, then 1.
        assert_eq!(
            at,
            [Model::Hbot, Model::Heuristic, Model::Hbot, Model::Heuristic]
        );
        assert!((0..4).all(|s| model_at(None, 1, s) == Model::Hbot));
    }
}
