//! `gx-front::lower::lanes`: the M1 lane families (SEAM-M1).
//!
//! Every queued M1 brief owns one file, `lanes/m1_<brief>.rs`, with its
//! `KINDS` and its [`Hooks`]. The shared lowering (`lower.rs`,
//! `lower/ability.rs`, `lower/ability/event.rs`, `lower/filter.rs`) asks
//! [`ALL`] once at each hook point, before its own arms, so a lane lowers a
//! new node shape from its own file. A hook that answers `None` (and every
//! stub's hooks are unset) leaves today's lowering and today's refusal, so
//! with no lane filled the lowering is unchanged. Lanes are asked in [`ALL`]
//! order and the first answer wins; a lane answers only for the exact shape
//! it lowers.
//!
//! Lanes never edit this file: the `pub mod` lines and [`ALL`] are generated from the files
//! under `lanes/` (`tools/gen/lanes.py`), so a new lane adds only its file: [`ALL`] is
//! `lanes/ORDER` (frozen), then every other lane by name; asking one earlier is an `ORDER` edit.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::cost::CostPart;
use gx_ir::effect::{Effect, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::value::Value as Num;

/// A lane's answer at one hook point: `None` keeps today's lowering.
pub type Answer<T> = Option<Result<T, Refusal>>;

/// One lane's hooks, each called from one fixed line of the shared lowering.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// One ability, before `WithPresentation` is unwrapped (`ability::ability`).
    pub ability: Option<fn(&Value) -> Answer<Ability>>,
    /// An activated ability's `limits` (`ability::limits`).
    pub limits: Option<fn(&Value) -> Answer<Limits>>,
    /// An `Operation` by its kind and arguments (`ability::effect`).
    pub effect: Option<fn(&str, &Value) -> Answer<Effect>>,
    /// A `CostPart` by its kind and arguments (`ability`'s cost parts).
    pub cost_part: Option<fn(&str, &Value) -> Answer<CostPart>>,
    /// One `TargetSpec` at announcement position `at` (`ability`'s targets).
    pub target: Option<fn(&Value, usize) -> Answer<Target>>,
    /// A triggered ability's arguments and its event spec
    /// (`ability::triggered`), before the intervening if and the limits.
    pub triggered: Option<fn(&Value, &Value) -> Answer<Ability>>,
    /// One `EventSpec` (`ability::trigger_event`).
    pub trigger_event: Option<fn(&Value) -> Answer<TriggerEvent>>,
    /// An `ObjectFilter` (`filter::filter`).
    pub filter: Option<fn(&Value) -> Answer<Filter>>,
    /// A player set as a relation to the controller (`filter::relation`).
    pub relation: Option<fn(&Value) -> Answer<Relation>>,
    /// A number expression (`filter::number`).
    pub number: Option<fn(&Value) -> Answer<Num>>,
    /// An `ObjectRef` (`filter::obj_ref`).
    pub obj_ref: Option<fn(&Value) -> Answer<ObjRef>>,
    /// An `ObjectSet` (`filter::set`).
    pub set: Option<fn(&Value) -> Answer<ObjSet>>,
    /// Whether this lane lowers kind `k` inside ability `a` although
    /// `lower::lowered` refuses it elsewhere (`lower::judge`).
    pub exempt: Option<fn(&Value, &str) -> bool>,
}

impl Hooks {
    /// No hook set: the lane leaves every lowering as it is.
    pub const NONE: Hooks = Hooks {
        ability: None,
        limits: None,
        effect: None,
        cost_part: None,
        target: None,
        triggered: None,
        trigger_event: None,
        filter: None,
        relation: None,
        number: None,
        obj_ref: None,
        set: None,
        exempt: None,
    };
}

/// One lane: its name (its file's), the parser kinds it lowers and its hooks.
#[derive(Clone, Copy)]
pub struct Lane {
    /// The lane's file name under `lanes/`.
    pub name: &'static str,
    /// The parser kinds it lowers.
    pub kinds: &'static [&'static str],
    /// Its hooks.
    pub hooks: &'static Hooks,
}

// `pub mod <lane>;` for every file under `lanes/`, and `ALL` (tools/gen/lanes.py).
include!(env!("GX_GEN_LANES"));

/// The first lane's answer to `ask`.
fn first<T>(ask: impl Fn(&Hooks) -> Option<T>) -> Option<T> {
    ALL.iter().find_map(|l| ask(l.hooks))
}

/// Whether some lane lowers `kind`.
pub fn lowered(kind: &str) -> bool {
    ALL.iter().any(|l| l.kinds.contains(&kind))
}

/// Every lane that lowers a kind, by name and kinds: the lanes' part of the
/// lowered-faces cache key (`families::key`); a lane's code is hashed with
/// its file (`cache::LOWER_SOURCES`).
pub fn key() -> String {
    ALL.iter()
        .filter(|l| !l.kinds.is_empty())
        .map(|l| format!("{}|{:?};", l.name, l.kinds))
        .collect()
}

/// [`Hooks::ability`] of the first lane that answers.
pub fn ability(a: &Value) -> Answer<Ability> {
    first(|h| h.ability.and_then(|f| f(a)))
}

/// [`Hooks::limits`] of the first lane that answers.
pub fn limits(l: &Value) -> Answer<Limits> {
    first(|h| h.limits.and_then(|f| f(l)))
}

/// [`Hooks::effect`] of the first lane that answers.
pub fn effect(k: &str, a: &Value) -> Answer<Effect> {
    first(|h| h.effect.and_then(|f| f(k, a)))
}

/// [`Hooks::cost_part`] of the first lane that answers.
pub fn cost_part(k: &str, a: &Value) -> Answer<CostPart> {
    first(|h| h.cost_part.and_then(|f| f(k, a)))
}

/// [`Hooks::target`] of the first lane that answers.
pub fn target(t: &Value, at: usize) -> Answer<Target> {
    first(|h| h.target.and_then(|f| f(t, at)))
}

/// [`Hooks::triggered`] of the first lane that answers.
pub fn triggered(x: &Value, ev: &Value) -> Answer<Ability> {
    first(|h| h.triggered.and_then(|f| f(x, ev)))
}

/// [`Hooks::trigger_event`] of the first lane that answers.
pub fn trigger_event(v: &Value) -> Answer<TriggerEvent> {
    first(|h| h.trigger_event.and_then(|f| f(v)))
}

/// [`Hooks::filter`] of the first lane that answers.
pub fn filter(v: &Value) -> Answer<Filter> {
    first(|h| h.filter.and_then(|f| f(v)))
}

/// [`Hooks::relation`] of the first lane that answers.
pub fn relation(v: &Value) -> Answer<Relation> {
    first(|h| h.relation.and_then(|f| f(v)))
}

/// [`Hooks::number`] of the first lane that answers.
pub fn number(v: &Value) -> Answer<Num> {
    first(|h| h.number.and_then(|f| f(v)))
}

/// [`Hooks::obj_ref`] of the first lane that answers.
pub fn obj_ref(v: &Value) -> Answer<ObjRef> {
    first(|h| h.obj_ref.and_then(|f| f(v)))
}

/// [`Hooks::set`] of the first lane that answers.
pub fn set(v: &Value) -> Answer<ObjSet> {
    first(|h| h.set.and_then(|f| f(v)))
}

/// Whether some lane exempts kind `k` inside ability `a` ([`Hooks::exempt`]),
/// or, for `Operation::ChooseObjects`, every pick of the ability sits in an
/// instruction run some lane lowers ([`crate::lower::picks::all_taken`]): an
/// ability that holds a pick of one lane beside a pick of another still
/// lowers, each pick being one pick list (CR 608.2d).
pub fn exempt(a: &Value, k: &str) -> bool {
    ALL.iter().any(|l| l.hooks.exempt.is_some_and(|f| f(a, k)))
        || (k == "Operation::ChooseObjects"
            && (crate::lower::picks::all_taken(a) || crate::lower::two_returns::exempt(a)))
}
