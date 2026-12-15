//! `gx-front::lower::lanes::enter_other_colour`: a colour chosen as it enters,
//! other than a named one (CR 614.1c, 614.12, 105.1), a reason the
//! single-blocker census ranked (lane `cards`, issue 2366).
//!
//! | Replacement | Lowers to |
//! |---|---|
//! | `SourceEntering`, one `ChooseValue` of a `Color` by the controller whose one option is `Term[ChoosableColor/Other]` of one colour word | `Entry::choose = Some(Choose::ColourExcept(X))` |
//!
//! The lowering is `lower::enter`'s (`other_colour` names the shape); this
//! lane only exempts the census kinds of that option, `Operand::Term
//! [ChoosableColor/Other]` and the five `Operand::Vocabulary[Color/..]`, and
//! only inside an ability whose every such node is part of a choice the
//! lowering takes. Any other use of those kinds, or another shape of "other"
//! option, keeps its refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, enter, kind};

/// The parser kinds this lane lowers: none; the option's kinds are
/// [`exempt`]ed inside the shape only.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the census exemption.
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Whether census kind `k` is one of the option's two kinds.
fn option_kind(k: &str) -> bool {
    k == "Operand::Term[ChoosableColor/Other]"
        || ["White", "Blue", "Black", "Red", "Green"]
            .iter()
            .any(|w| k.strip_prefix("Operand::Vocabulary[Color/") == Some(&format!("{w}]")))
}

/// Whether `v` is a `Term` of `Other` or a `Vocabulary` word of a colour.
fn is_option_node(v: &Value) -> bool {
    let a = args(v);
    let (fam, form) = (
        a.get("family").and_then(Value::str),
        a.get("form").and_then(Value::str),
    );
    match kind(v) {
        Some("Term") => fam == Some("ChoosableColor") && form == Some("Other"),
        Some("Vocabulary") => fam == Some("Color"),
        _ => false,
    }
}

/// Whether `v` is a `ChooseValue` of a colour whose one option is the shape.
fn is_choice(v: &Value) -> bool {
    let a = args(v);
    kind(v) == Some("ChooseValue")
        && a.get("kind").and_then(Value::str) == Some("Color")
        && matches!(
            a.get("terms").and_then(|t| t.get("options")).and_then(Value::arr),
            Some([o]) if enter::other_colour(o).is_some()
        )
}

/// Counts the option nodes in a matched choice (`n[0]`) and anywhere else
/// (`n[1]`) under `v`.
fn tally(v: &Value, n: &mut [usize; 2], inside: bool) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| tally(x, n, inside)),
        Value::Obj(kv) => {
            let inside = inside || is_choice(v);
            if is_option_node(v) {
                n[usize::from(!inside)] += 1;
            }
            kv.iter().for_each(|(_, x)| tally(x, n, inside));
        }
        _ => {}
    }
}

/// Whether kind `k` is an option kind of a matched choice in ability `a`,
/// and no option node of that ability lies outside one.
fn exempt(a: &Value, k: &str) -> bool {
    option_kind(k) && {
        let mut n = [0; 2];
        tally(a, &mut n, false);
        n[0] > 0 && n[1] == 0
    }
}
