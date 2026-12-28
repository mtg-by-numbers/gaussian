//! `gx-front::lower::lanes`: the M1 lane families (SEAM-M1).
//!
//! Every queued M1 brief owns one file, `lanes/m1_<brief>.rs`, with its
//! [`Hooks`]. The shared lowering (`lower.rs`,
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
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Effect, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet};
use gx_ir::value::Value as Num;

/// A lane's answer at one hook point: `None` keeps today's lowering.
pub type Answer<T> = Option<Result<T, Refusal>>;

/// One lane's hooks, each called from one fixed line of the shared lowering.
#[derive(Clone, Copy)]
pub struct Hooks {
    /// One ability, before `WithPresentation` is unwrapped (`ability::ability`).
    pub ability: Option<fn(&Value) -> Answer<Ability>>,
    /// An `Operation` by its kind and arguments (`ability::effect`).
    pub effect: Option<fn(&str, &Value) -> Answer<Effect>>,
    /// One `TargetSpec` at announcement position `at` (`ability`'s targets).
    pub target: Option<fn(&Value, usize) -> Answer<Target>>,
    /// A triggered ability's arguments and its event spec
    /// (`ability::triggered`), before the intervening if and the limits.
    pub triggered: Option<fn(&Value, &Value) -> Answer<Ability>>,
    /// One `EventSpec` (`ability::trigger_event`).
    pub trigger_event: Option<fn(&Value) -> Answer<TriggerEvent>>,
    /// An `ObjectFilter` (`filter::filter`).
    pub filter: Option<fn(&Value) -> Answer<Filter>>,
    /// A number expression (`filter::number`).
    pub number: Option<fn(&Value) -> Answer<Num>>,
    /// An `ObjectRef` (`filter::obj_ref`).
    pub obj_ref: Option<fn(&Value) -> Answer<ObjRef>>,
    /// An `ObjectSet` (`filter::set`).
    pub set: Option<fn(&Value) -> Answer<ObjSet>>,
}

impl Hooks {
    /// No hook set: the lane leaves every lowering as it is.
    pub const NONE: Hooks = Hooks {
        ability: None,
        effect: None,
        target: None,
        triggered: None,
        trigger_event: None,
        filter: None,
        number: None,
        obj_ref: None,
        set: None,
    };
}

/// One lane: its name (its file's) and its hooks.
#[derive(Clone, Copy)]
pub struct Lane {
    /// The lane's file name under `lanes/`.
    pub name: &'static str,
    /// Its hooks.
    pub hooks: &'static Hooks,
}

// `pub mod <lane>;` for every file under `lanes/`, and `ALL` (tools/gen/lanes.py).
include!(env!("GX_GEN_LANES"));

/// The first lane's answer to `ask`.
fn first<T>(ask: impl Fn(&Hooks) -> Option<T>) -> Option<T> {
    ALL.iter().find_map(|l| ask(l.hooks))
}

/// [`Hooks::ability`] of the first lane that answers.
pub fn ability(a: &Value) -> Answer<Ability> {
    first(|h| h.ability.and_then(|f| f(a)))
}

/// [`Hooks::effect`] of the first lane that answers.
pub fn effect(k: &str, a: &Value) -> Answer<Effect> {
    first(|h| h.effect.and_then(|f| f(k, a)))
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
