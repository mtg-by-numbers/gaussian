//! `gx-server::view::ask`: what a posed decision asks beyond its kind
//! (17, "Adapter to the reference web client").
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md);
//! module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::Topic;
use gx_view::ce::part::Program;
use gx_view::derive::View as DView;

use super::{For, obj_of, obj_ref};
use crate::json::Out;
use crate::posed::Posed;

/// Writes what a decision asks beyond its kind (17, "Adapter to the
/// reference web client"): `"topic"`, and for a cast frame's ask
/// (`gx_core::control::cast::asked`) `"ask"`: `"x"`, `"mode"` or `"share"`,
/// or for the mana window (CR 601.2g) `"pay"`: the spell, the locked total
/// (601.2f) and what the pool leaves owed (`gx_core::mana::owed`), each
/// in pip order (W, U, B, R, G, C, snow, generic). Cost: one frame read per
/// decision line, and one matching over 12 pool cells for a mana window.
pub fn write_ask(
    o: &mut Out,
    f: &mut For<'_>,
    ch: Option<&DView<'_>>,
    prog: &dyn Program,
    p: &Posed,
) {
    use gx_core::control::cast::{self, Asked};
    let name = match p.topic {
        Topic::Plain => "plain",
        Topic::Mana => "mana",
        Topic::Target => "target",
        Topic::Announce => "announce",
        Topic::Hand => "hand",
        Topic::Permanent => "permanent",
        Topic::YesNo => "yes_no",
        Topic::Replacement => "replacement",
        Topic::StateBased => "state_based",
        Topic::Library => "library",
    };
    o.str("topic", name);
    // CR 903.9a, 903.9b: a commander's move offer, named so a client can
    // ask it as yes or no (`Posed::commander`).
    if let Some(slot) = p.commander {
        o.str("offer", "commander");
        obj_ref(o, f, "obj", obj_of(u32::from(slot)));
    }
    if !matches!(p.topic, Topic::Mana | Topic::Announce) {
        return;
    }
    match cast::asked(f.g, prog, p.decision.frame) {
        Some(Asked::Mana(spell, seat, total)) => {
            let pool = gx_core::mana::pool(f.g, seat);
            let admit = cast::asked_admit(f.g, ch, prog, p.decision.frame);
            let owed = gx_core::mana::owed(&pool, &total, admit);
            o.obj_at("pay");
            obj_ref(o, f, "obj", obj_of(spell.to_u32()));
            o.ints("cost", total.iter().map(|&n| i64::from(n)));
            o.ints("owed", owed.iter().map(|&n| i64::from(n)));
            o.end_obj();
        }
        Some(Asked::Kick(pips, multi)) => {
            o.str("ask", "kick");
            o.ints("cost", pips.iter().map(|&n| i64::from(n)));
            if multi {
                o.bool("multi", true);
            }
        }
        Some(Asked::X) => {
            o.str("ask", "x");
        }
        Some(Asked::Mode) => {
            o.str("ask", "mode");
        }
        Some(Asked::Share) => {
            o.str("ask", "share");
        }
        _ => {}
    }
}
