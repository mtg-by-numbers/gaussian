//! `gx-front::lower::lanes::m1_t15_exempt`: the walks behind `m1_t15`'s
//! `exempt` hook (CR 608.2d): whether every use of a kind in an ability is a
//! shape `m1_t15` lowers. Helper of `m1_t15`; it lowers no parser kind of its own.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use super::m1_t15::{attacking_arrival, create_and_attach, effect_op, matched, taps_last_known_host, untap_up_to};
use crate::json::Value;
use crate::lower::{args, kind};

/// The parser kinds this lane lowers: none.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: none; `m1_t15`'s `exempt` asks these walks.
pub const HOOKS: Hooks = Hooks::NONE;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `a` is a `Sacrifice` of any number of the controller's permanents
/// of a battlefield set (the arguments of the operation).
fn sacrifices_any(a: &Value) -> bool {
    kind(field(a, "players")) == Some("One")
        && kind(args(field(a, "players"))) == Some("AbilityController")
        && kind(field(a, "objects")) == Some("Zone")
        && field(args(field(a, "objects")), "scope")
            .get("Shared")
            .and_then(Value::str)
            == Some("Battlefield")
}

/// Whether every `"AnyNumber"` count in `v` sits in a `Sacrifice` that
/// `lower::sacrifice` lowers to `Effect::SacrificeAny`.
pub(super) fn any_number_only_in_sacrifice(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(any_number_only_in_sacrifice);
    }
    if kind(v) == Some("Sacrifice") && sacrifices_any(args(v)) {
        return args(v).obj().is_some_and(|kv| {
            kv.iter()
                .all(|(k, x)| k == "choose" || any_number_only_in_sacrifice(x))
        });
    }
    match v {
        Value::Str(s) => s != "AnyNumber",
        _ => v
            .obj()
            .is_none_or(|kv| kv.iter().all(|(_, x)| any_number_only_in_sacrifice(x))),
    }
}

/// Whether every `AttachedToCurrentOrLastKnown` reference in `v` sits in a
/// `SetTapped` that `m1_t15`'s `effect` lowers, or a filter on the host.
pub(super) fn host_only_in_tap(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(host_only_in_tap);
    }
    match kind(v) {
        Some("SetTapped") if taps_last_known_host(args(v)) => true,
        // CR 205.3m, 608.2h: a filter on the host: its creature types, or itself.
        Some("Shares") if crate::lower::shares::on_host_types(args(v)) => true,
        Some("SameObject") if kind(args(v)) == Some("AttachedToCurrentOrLastKnown") => true,
        Some("AttachedToCurrentOrLastKnown") => false,
        _ => v
            .obj()
            .is_none_or(|kv| kv.iter().all(|(_, x)| host_only_in_tap(x))),
    }
}

/// Whether every `Attacking` state in `v` sits in a destination that
/// [`attacking_arrival`] takes.
pub(super) fn attacking_only_in_arrival(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(attacking_only_in_arrival);
    }
    if attacking_arrival(v) {
        return true;
    }
    v.obj().is_none_or(|kv| {
        kv.iter()
            .all(|(k, x)| k != "Attacking" && attacking_only_in_arrival(x))
    })
}

/// Whether every `CanMoveTo` constraint in `v` sits in a `ChooseObjects` that
/// [`matched`] pairs with its following battlefield `Move`.
pub(super) fn can_move_only_in_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _)))
                && matched(xs, i).is_some()
            {
                i += 2;
                continue;
            }
            if !can_move_only_in_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    v.obj().is_none_or(|kv| {
        kv.iter()
            .all(|(k, x)| k != "CanMoveTo" && can_move_only_in_paired(x))
    })
}

pub(super) fn all_paired(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        let mut i = 0;
        while i < xs.len() {
            if matches!(effect_op(&xs[i]), Some((_, "ChooseObjects", _))) {
                if matched(xs, i).is_none()
                    && untap_up_to(xs, i).is_none()
                    && !super::sb_host::is_pair(xs, i)
                    && !i.checked_sub(1).is_some_and(|j| create_and_attach(xs, j))
                {
                    return false;
                }
                i += 1;
            }
            if !all_paired(&xs[i]) {
                return false;
            }
            i += 1;
        }
        return true;
    }
    match v.obj() {
        Some(kv) => kv.iter().all(|(_, x)| all_paired(x)),
        None => true,
    }
}
