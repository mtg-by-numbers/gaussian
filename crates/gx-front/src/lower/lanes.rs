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
//! Lanes never edit this file: the rows for every queued brief are here.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Refusal;
use crate::json::Value;
use gx_ir::ability::{Ability, Limits, TriggerEvent};
use gx_ir::cost::CostPart;
use gx_ir::effect::{Effect, Target};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation};
use gx_ir::value::Value as Num;

pub mod core_copy;
pub mod core_link;
pub mod core_trig;
pub mod core_value;
pub mod core_word;
pub mod m1_counters;
pub mod m1_l17;
pub mod m1_l19;
pub mod m1_l21;
pub mod m1_l22;
pub mod m1_l25;
pub mod m1_movetarget;
pub mod m1_r7;
pub mod m1_s1;
pub mod m1_s10;
pub mod m1_s11;
pub mod m1_s4;
pub mod m1_s5;
pub mod m1_s7;
pub mod m1_state;
pub mod m1_t10;
pub mod m1_t12;
pub mod m1_t13;
pub mod m1_t14b;
pub mod m1_t15;
pub mod m1_t16;
pub mod m1_t2;
pub mod m1_t3;
pub mod m1_t4;
pub mod m1_t5;
pub mod m1_t7;
pub mod m1_t8;
pub mod m1_thisway;
pub mod m1_z10;
pub mod m1_z12;
pub mod m1_z13;
pub mod m1_z14;
pub mod m1_z4;
pub mod m1_z6;
pub mod m1_z8;
pub mod m1_z9;
pub mod m1p_addcost;
pub mod m1p_behold;
pub mod m1p_choose;
pub mod m1p_combat;
pub mod m1p_copytok;
pub mod m1p_costred;
pub mod m1p_count;
pub mod m1p_counters;
pub mod m1p_created;
pub mod m1p_delayed;
pub mod m1p_dmgrepl;
pub mod m1p_fight;
pub mod m1p_history;
pub mod m1p_impulse;
pub mod m1p_kw;
pub mod m1p_look;
pub mod m1p_loyalty;
pub mod m1p_mana;
pub mod m1p_permit;
pub mod m1p_raid;
pub mod m1p_reveal;
pub mod m1p_small;
pub mod m1p_subject;
pub mod m1p_targets;
pub mod m1p_yard;
pub mod m1p_zonerepl;
pub mod sb_colour;
pub mod sb_counts;
pub mod sb_ctype;
pub mod sb_delayed;
pub mod sb_draws;
pub mod sb_remove;
pub mod sb_split;
pub mod sb_trig;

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

/// Every M1 lane, one row each, in the order their hooks are asked.
pub const ALL: [Lane; 75] = [
    Lane {
        name: "m1_l17",
        kinds: m1_l17::KINDS,
        hooks: &m1_l17::HOOKS,
    },
    Lane {
        name: "m1_l19",
        kinds: m1_l19::KINDS,
        hooks: &m1_l19::HOOKS,
    },
    Lane {
        name: "m1_l21",
        kinds: m1_l21::KINDS,
        hooks: &m1_l21::HOOKS,
    },
    Lane {
        name: "m1_l22",
        kinds: m1_l22::KINDS,
        hooks: &m1_l22::HOOKS,
    },
    Lane {
        name: "m1_l25",
        kinds: m1_l25::KINDS,
        hooks: &m1_l25::HOOKS,
    },
    Lane {
        name: "m1_r7",
        kinds: m1_r7::KINDS,
        hooks: &m1_r7::HOOKS,
    },
    Lane {
        name: "m1_s1",
        kinds: m1_s1::KINDS,
        hooks: &m1_s1::HOOKS,
    },
    Lane {
        name: "m1_s4",
        kinds: m1_s4::KINDS,
        hooks: &m1_s4::HOOKS,
    },
    Lane {
        name: "m1_s5",
        kinds: m1_s5::KINDS,
        hooks: &m1_s5::HOOKS,
    },
    Lane {
        name: "m1_s7",
        kinds: m1_s7::KINDS,
        hooks: &m1_s7::HOOKS,
    },
    Lane {
        name: "m1_s10",
        kinds: m1_s10::KINDS,
        hooks: &m1_s10::HOOKS,
    },
    Lane {
        name: "m1_s11",
        kinds: m1_s11::KINDS,
        hooks: &m1_s11::HOOKS,
    },
    Lane {
        name: "m1_t2",
        kinds: m1_t2::KINDS,
        hooks: &m1_t2::HOOKS,
    },
    Lane {
        name: "m1_t3",
        kinds: m1_t3::KINDS,
        hooks: &m1_t3::HOOKS,
    },
    Lane {
        name: "m1_t4",
        kinds: m1_t4::KINDS,
        hooks: &m1_t4::HOOKS,
    },
    Lane {
        name: "m1_t5",
        kinds: m1_t5::KINDS,
        hooks: &m1_t5::HOOKS,
    },
    Lane {
        name: "m1_t7",
        kinds: m1_t7::KINDS,
        hooks: &m1_t7::HOOKS,
    },
    Lane {
        name: "m1_t8",
        kinds: m1_t8::KINDS,
        hooks: &m1_t8::HOOKS,
    },
    Lane {
        name: "m1_t10",
        kinds: m1_t10::KINDS,
        hooks: &m1_t10::HOOKS,
    },
    Lane {
        name: "m1_t12",
        kinds: m1_t12::KINDS,
        hooks: &m1_t12::HOOKS,
    },
    Lane {
        name: "m1_t13",
        kinds: m1_t13::KINDS,
        hooks: &m1_t13::HOOKS,
    },
    Lane {
        name: "m1_t14b",
        kinds: m1_t14b::KINDS,
        hooks: &m1_t14b::HOOKS,
    },
    Lane {
        name: "m1_t15",
        kinds: m1_t15::KINDS,
        hooks: &m1_t15::HOOKS,
    },
    Lane {
        name: "m1_t16",
        kinds: m1_t16::KINDS,
        hooks: &m1_t16::HOOKS,
    },
    Lane {
        name: "m1_counters",
        kinds: m1_counters::KINDS,
        hooks: &m1_counters::HOOKS,
    },
    Lane {
        name: "m1_state",
        kinds: m1_state::KINDS,
        hooks: &m1_state::HOOKS,
    },
    Lane {
        name: "m1_thisway",
        kinds: m1_thisway::KINDS,
        hooks: &m1_thisway::HOOKS,
    },
    Lane {
        name: "m1_z4",
        kinds: m1_z4::KINDS,
        hooks: &m1_z4::HOOKS,
    },
    Lane {
        name: "m1_z6",
        kinds: m1_z6::KINDS,
        hooks: &m1_z6::HOOKS,
    },
    Lane {
        name: "m1_z8",
        kinds: m1_z8::KINDS,
        hooks: &m1_z8::HOOKS,
    },
    Lane {
        name: "m1_movetarget",
        kinds: m1_movetarget::KINDS,
        hooks: &m1_movetarget::HOOKS,
    },
    Lane {
        name: "m1_z9",
        kinds: m1_z9::KINDS,
        hooks: &m1_z9::HOOKS,
    },
    Lane {
        name: "m1_z10",
        kinds: m1_z10::KINDS,
        hooks: &m1_z10::HOOKS,
    },
    Lane {
        name: "m1_z12",
        kinds: m1_z12::KINDS,
        hooks: &m1_z12::HOOKS,
    },
    Lane {
        name: "m1_z13",
        kinds: m1_z13::KINDS,
        hooks: &m1_z13::HOOKS,
    },
    Lane {
        name: "m1_z14",
        kinds: m1_z14::KINDS,
        hooks: &m1_z14::HOOKS,
    },
    Lane {
        name: "core_link",
        kinds: core_link::KINDS,
        hooks: &core_link::HOOKS,
    },
    Lane {
        name: "core_word",
        kinds: core_word::KINDS,
        hooks: &core_word::HOOKS,
    },
    Lane {
        name: "core_copy",
        kinds: core_copy::KINDS,
        hooks: &core_copy::HOOKS,
    },
    Lane {
        name: "core_trig",
        kinds: core_trig::KINDS,
        hooks: &core_trig::HOOKS,
    },
    Lane {
        name: "core_value",
        kinds: core_value::KINDS,
        hooks: &core_value::HOOKS,
    },
    Lane {
        name: "m1p_impulse",
        kinds: m1p_impulse::KINDS,
        hooks: &m1p_impulse::HOOKS,
    },
    Lane {
        name: "m1p_look",
        kinds: m1p_look::KINDS,
        hooks: &m1p_look::HOOKS,
    },
    Lane {
        name: "m1p_reveal",
        kinds: m1p_reveal::KINDS,
        hooks: &m1p_reveal::HOOKS,
    },
    Lane {
        name: "m1p_permit",
        kinds: m1p_permit::KINDS,
        hooks: &m1p_permit::HOOKS,
    },
    Lane {
        name: "m1p_raid",
        kinds: m1p_raid::KINDS,
        hooks: &m1p_raid::HOOKS,
    },
    Lane {
        name: "m1p_history",
        kinds: m1p_history::KINDS,
        hooks: &m1p_history::HOOKS,
    },
    Lane {
        name: "sb_draws",
        kinds: sb_draws::KINDS,
        hooks: &sb_draws::HOOKS,
    },
    Lane {
        name: "m1p_copytok",
        kinds: m1p_copytok::KINDS,
        hooks: &m1p_copytok::HOOKS,
    },
    Lane {
        name: "m1p_created",
        kinds: m1p_created::KINDS,
        hooks: &m1p_created::HOOKS,
    },
    Lane {
        name: "m1p_dmgrepl",
        kinds: m1p_dmgrepl::KINDS,
        hooks: &m1p_dmgrepl::HOOKS,
    },
    Lane {
        name: "m1p_zonerepl",
        kinds: m1p_zonerepl::KINDS,
        hooks: &m1p_zonerepl::HOOKS,
    },
    Lane {
        name: "m1p_loyalty",
        kinds: m1p_loyalty::KINDS,
        hooks: &m1p_loyalty::HOOKS,
    },
    Lane {
        name: "m1p_combat",
        kinds: m1p_combat::KINDS,
        hooks: &m1p_combat::HOOKS,
    },
    Lane {
        name: "m1p_counters",
        kinds: m1p_counters::KINDS,
        hooks: &m1p_counters::HOOKS,
    },
    Lane {
        name: "m1p_kw",
        kinds: m1p_kw::KINDS,
        hooks: &m1p_kw::HOOKS,
    },
    Lane {
        name: "m1p_fight",
        kinds: m1p_fight::KINDS,
        hooks: &m1p_fight::HOOKS,
    },
    Lane {
        name: "m1p_addcost",
        kinds: m1p_addcost::KINDS,
        hooks: &m1p_addcost::HOOKS,
    },
    Lane {
        name: "m1p_costred",
        kinds: m1p_costred::KINDS,
        hooks: &m1p_costred::HOOKS,
    },
    Lane {
        name: "m1p_mana",
        kinds: m1p_mana::KINDS,
        hooks: &m1p_mana::HOOKS,
    },
    Lane {
        name: "m1p_subject",
        kinds: m1p_subject::KINDS,
        hooks: &m1p_subject::HOOKS,
    },
    Lane {
        name: "m1p_targets",
        kinds: m1p_targets::KINDS,
        hooks: &m1p_targets::HOOKS,
    },
    Lane {
        name: "m1p_delayed",
        kinds: m1p_delayed::KINDS,
        hooks: &m1p_delayed::HOOKS,
    },
    Lane {
        name: "m1p_small",
        kinds: m1p_small::KINDS,
        hooks: &m1p_small::HOOKS,
    },
    Lane {
        name: "m1p_count",
        kinds: m1p_count::KINDS,
        hooks: &m1p_count::HOOKS,
    },
    Lane {
        name: "m1p_choose",
        kinds: m1p_choose::KINDS,
        hooks: &m1p_choose::HOOKS,
    },
    Lane {
        name: "m1p_yard",
        kinds: m1p_yard::KINDS,
        hooks: &m1p_yard::HOOKS,
    },
    Lane {
        name: "sb_colour",
        kinds: sb_colour::KINDS,
        hooks: &sb_colour::HOOKS,
    },
    Lane {
        name: "sb_ctype",
        kinds: sb_ctype::KINDS,
        hooks: &sb_ctype::HOOKS,
    },
    Lane {
        name: "sb_trig",
        kinds: sb_trig::KINDS,
        hooks: &sb_trig::HOOKS,
    },
    Lane {
        name: "sb_delayed",
        kinds: sb_delayed::KINDS,
        hooks: &sb_delayed::HOOKS,
    },
    Lane {
        name: "m1p_behold",
        kinds: m1p_behold::KINDS,
        hooks: &m1p_behold::HOOKS,
    },
    Lane {
        name: "sb_counts",
        kinds: sb_counts::KINDS,
        hooks: &sb_counts::HOOKS,
    },
    Lane {
        name: "sb_remove",
        kinds: sb_remove::KINDS,
        hooks: &sb_remove::HOOKS,
    },
    Lane {
        name: "sb_split",
        kinds: sb_split::KINDS,
        hooks: &sb_split::HOOKS,
    },
];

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

/// Whether some lane exempts kind `k` inside ability `a` ([`Hooks::exempt`]).
pub fn exempt(a: &Value, k: &str) -> bool {
    ALL.iter().any(|l| l.hooks.exempt.is_some_and(|f| f(a, k)))
}
