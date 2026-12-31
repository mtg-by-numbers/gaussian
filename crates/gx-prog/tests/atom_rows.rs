//! Pinned answers for every filter atom kind (CR 115.3, 601.2c, 608.2b):
//! `(needs, chars_reads, self_reads, ctx_reads, parts)` for each of the 63
//! kinds, plus the three lists of kinds that read an earlier target.
//!
//! Written before any source line changes; the pinned table below is never
//! edited afterwards.

gx_alloc::install!();

use gx_prog::filter::{Atom, Filter, atom, cmp, needs as n, parts as p};
use gx_prog::op::spec::chars_field::{self as cf, FieldMask};
use gx_prog::op::spec::facet::{self as f, FacetSet};

type Pinned = (&'static str, u16, FieldMask, FacetSet, FacetSet, u32);

/// Pinned `(name, needs, chars_reads, self_reads, ctx_reads, parts)` for every
/// atom kind in kind order (1..=63).
///
/// Notes measured from today's arms:
/// - Only `POWER`, `TOUGHNESS`, `OWNER_TARGET_PLAYER`, and
///   `CONTROLLER_TARGET_PLAYER` take `CHARS_PT` from `extra_reads`'s default.
/// - `FAMILY` has an arm in both `filter.rs` and `needs.rs` (`filter.rs` wins;
///   both yield `CHARS_COPY`).
/// - Ten kinds have `needs == 0`.
const PINNED: &[Pinned] = &[
    ("POWER", 0, cf::CHARS_PT, 0, 0, 0),
    ("TOUGHNESS", 0, cf::CHARS_PT, 0, 0, 0),
    ("MANA_VALUE", 0, cf::CHARS_COPY, 0, 0, 0),
    (
        "SUBTYPE",
        n::SUBTYPES,
        cf::CHARS_SUBTYPES | cf::CHARS_COPY,
        0,
        0,
        0,
    ),
    ("SOURCE", 0, 0, 0, f::ZONE, p::SOURCE),
    ("TYPE_ANY", 0, cf::CHARS_TYPES, 0, 0, 0),
    ("ATTACHED", n::ATTACHED, 0, 0, f::ATTACH, p::ATTACHED),
    (
        "EVENT_GROUP",
        n::EVENT_GROUP,
        0,
        0,
        f::STACK,
        p::EVENT_GROUP,
    ),
    (
        "COMMANDER",
        n::COMMANDER,
        0,
        f::DESIGNATION | f::CHARS_BASE,
        0,
        0,
    ),
    ("SOURCE_CARD", n::SOURCE_CARD, 0, 0, f::ZONE, p::SOURCE_CARD),
    (
        "CHOSEN_TYPE",
        n::SUBTYPES | n::CHOSEN,
        cf::CHARS_SUBTYPES | cf::CHARS_COPY,
        0,
        0,
        p::CHOSEN,
    ),
    (
        "CHOSEN_COLOUR",
        n::CHOSEN,
        cf::CHARS_COLORS,
        0,
        0,
        p::CHOSEN,
    ),
    ("COUNTERS", n::COUNTERS, 0, f::COUNTERS, 0, p::CELLS),
    (
        "DEALT_TO_CONTROLLER",
        n::MARK,
        cf::CHARS_CONTROLLER,
        0,
        f::LINK,
        p::DAMAGE,
    ),
    ("ATTACKING_SEAT", n::DEFENDER, 0, f::COMBAT, 0, p::COMBAT),
    (
        "PROTECTOR",
        n::PROTECTOR,
        cf::CHARS_CONTROLLER,
        0,
        f::DESIGNATION,
        p::PROTECTOR,
    ),
    (
        "SUBTYPE_IN",
        n::SUBTYPES,
        cf::CHARS_SUBTYPES | cf::CHARS_COPY,
        0,
        0,
        0,
    ),
    ("TARGET_REF", n::TARGETS, 0, 0, 0, p::TARGETS),
    (
        "ATTACKED_CONTROLLER_THIS_COMBAT",
        n::DEFENDER,
        0,
        0,
        f::DESIGNATION,
        p::COMBAT,
    ),
    (
        "DEFENDING_PLAYER",
        n::DEFENDING,
        cf::CHARS_CONTROLLER,
        0,
        f::COMBAT,
        p::DEFENDING,
    ),
    (
        "EVENT_PLAYER",
        n::EVENT_PLAYER,
        cf::CHARS_CONTROLLER,
        0,
        f::STACK,
        p::EVENT_PLAYER,
    ),
    (
        "PRINTED",
        n::PRINTED,
        cf::CHARS_COPY | cf::CHARS_ABILITIES | cf::CHARS_TYPES | cf::CHARS_SUBTYPES,
        0,
        0,
        p::PRINTED,
    ),
    ("SEAT_OFFSET", 0, cf::CHARS_CONTROLLER, 0, 0, p::SEATS),
    ("UNBLOCKED", n::DEFENDER, 0, f::COMBAT, 0, p::COMBAT),
    ("FACT", n::DEFENDER, 0, f::DESIGNATION, 0, 0),
    (
        "WAS_DEALT_DAMAGE_THIS_TURN",
        n::DEFENDER,
        0,
        f::DESIGNATION,
        0,
        0,
    ),
    ("ATTACKED_THIS_TURN", n::DEFENDER, 0, f::DESIGNATION, 0, 0),
    (
        "DEALT_DAMAGE_THIS_TURN",
        n::DEFENDER,
        0,
        f::DESIGNATION,
        0,
        0,
    ),
    (
        "ATTACHED_TO_SOURCE",
        n::ATTACHED,
        0,
        f::ATTACH,
        f::ZONE,
        p::SOURCE,
    ),
    (
        "ATTACHED_TO_TARGET",
        n::ATTACHED | n::TARGETS,
        0,
        f::ATTACH,
        0,
        p::TARGETS,
    ),
    // At the value 0: only "modified" reads counters (CR 700.9; `worn_atom.rs`).
    (
        "WORN",
        n::COUNTERS,
        cf::CHARS_CONTROLLER | cf::CHARS_SUBTYPES,
        f::ATTACH | f::CHARS_BASE | f::CONTROLLER,
        0,
        p::CELLS,
    ),
    ("FAMILY", n::PRINTED, cf::CHARS_COPY, 0, 0, p::PRINTED),
    (
        "ATTACKING_SEAT_OR_WALKER",
        n::DEFENDER,
        cf::CHARS_CONTROLLER,
        f::COMBAT,
        0,
        p::COMBAT,
    ),
    ("SHARES_NAME", n::TARGETS, cf::CHARS_NAME, 0, 0, p::TARGETS),
    (
        "OWNER_TARGET_PLAYER",
        n::TARGETS,
        cf::CHARS_PT,
        0,
        0,
        p::TARGETS,
    ),
    ("ATTACHED_ANY", n::ATTACHED, 0, f::ATTACH, 0, 0),
    ("MELD_PARTNER", 0, cf::CHARS_NAME, 0, 0, p::MELD_NAME),
    (
        "EVENT_OBJECT",
        n::EVENT_PLAYER,
        0,
        0,
        f::STACK,
        p::EVENT_OBJECT,
    ),
    (
        "CONTROLLER_TARGET_PLAYER",
        n::TARGETS,
        cf::CHARS_PT,
        0,
        0,
        p::TARGETS,
    ),
    ("SOURCE_NAME", 0, cf::CHARS_NAME, 0, 0, p::SOURCE_NAME),
    ("ACTIVATED_THIS_TURN", n::DEFENDER, 0, f::DESIGNATION, 0, 0),
    ("HAD_TO_ATTACK", n::DEFENDER, 0, f::COMBAT, 0, p::COMBAT),
    (
        "BLOCKED_BY_SOURCE",
        n::DEFENDER,
        0,
        f::COMBAT,
        f::COMBAT,
        p::COMBAT,
    ),
    (
        "BLOCKED_BY_TARGET",
        n::DEFENDER | n::TARGETS,
        0,
        f::COMBAT,
        0,
        p::COMBAT,
    ),
    (
        "WAS_DEALT_DAMAGE_BY_SOURCE",
        n::MARK,
        0,
        f::DESIGNATION | f::LINK,
        f::LINK,
        p::DAMAGE,
    ),
    (
        "CONVOKED_SOURCE",
        n::DEFENDER | n::MARK,
        0,
        0,
        f::LINK,
        p::COMBAT,
    ),
    (
        "DEALT_DAMAGE_TO_PLAYER",
        n::MARK,
        0,
        f::LINK,
        f::LINK,
        p::DAMAGE,
    ),
    (
        "SHARES_COLOUR",
        n::TARGETS,
        cf::CHARS_COLORS,
        0,
        0,
        p::TARGETS,
    ),
    ("SHARES_TYPE", n::TARGETS, cf::CHARS_TYPES, 0, 0, p::TARGETS),
    (
        "HOST",
        n::COUNTERS,
        cf::CHARS_TYPES | cf::CHARS_CONTROLLER,
        f::ATTACH | f::CHARS_BASE | f::CONTROLLER | f::COMBAT | f::PHASING | f::ZONE,
        f::CONTROLLER,
        p::CELLS,
    ),
    (
        "DEALT_DAMAGE_TO_EVENT_OBJECT",
        n::MARK | n::EVENT_PLAYER,
        0,
        f::DESIGNATION | f::LINK,
        f::LINK,
        p::DAMAGE,
    ),
    (
        "HOST_REF",
        n::SUBTYPES | n::ATTACHED,
        cf::CHARS_SUBTYPES | cf::CHARS_NAME,
        f::ATTACH | f::CHARS_BASE | f::PHASING | f::ZONE,
        0,
        p::HOST_REF,
    ),
    (
        "ATTACHED_TO_EVENT_OBJECT",
        n::ATTACHED | n::EVENT_PLAYER,
        0,
        f::ATTACH,
        0,
        p::EVENT_OBJECT,
    ),
    ("TARGET_HOST", n::TARGETS, 0, f::ATTACH, 0, p::TARGETS),
    (
        "COMMON_COLOUR",
        0,
        cf::CHARS_COLORS,
        0,
        0,
        p::COMMON_COLOURS,
    ),
    (
        "ENCHANTED_PLAYER",
        n::ATTACHED,
        0,
        f::ATTACH,
        0,
        p::ATTACHED,
    ),
    ("NAME_IS", 0, cf::CHARS_NAME, 0, 0, 0),
    ("BLOCKED", n::DEFENDER, 0, f::COMBAT, 0, p::COMBAT),
    ("ARRIVED_THIS_TURN", n::DEFENDER, 0, f::DESIGNATION, 0, 0),
    (
        "BLOCKING_SOURCE",
        n::DEFENDER,
        0,
        f::COMBAT,
        f::COMBAT,
        p::COMBAT,
    ),
    (
        "BLOCKING_TARGET",
        n::DEFENDER | n::TARGETS,
        0,
        f::COMBAT,
        0,
        p::COMBAT,
    ),
    (
        "BLOCKING_EVENT_OBJECT",
        n::DEFENDER | n::EVENT_PLAYER,
        0,
        f::COMBAT,
        f::COMBAT | f::STACK,
        p::COMBAT | p::EVENT_OBJECT,
    ),
    (
        "STACK_FACT",
        n::DEFENDER,
        cf::CHARS_TYPES | cf::CHARS_COLORS | cf::CHARS_SUBTYPES,
        f::STACK | f::ZONE,
        0,
        p::STACK_FACT,
    ),
    ("POWER_OVER_TOUGHNESS", 0, cf::CHARS_PT, 0, 0, 0),
    ("GOADED", n::DEFENDER, 0, f::COMBAT, 0, p::COMBAT),
    (
        "ALIKE",
        n::TARGETS | n::SUBTYPES,
        cf::CHARS_TYPES | cf::CHARS_SUBTYPES,
        0,
        0,
        p::TARGETS,
    ),
    ("SEAT_QUALITY", 0, 0, 0, 0, 0),
    ("COUNTERS_PUT", n::MARK, 0, f::LINK, 0, p::DAMAGE),
    (
        "ATTACKING_EVENT_PLAYER",
        n::DEFENDER | n::EVENT_PLAYER,
        0,
        f::COMBAT,
        f::STACK,
        p::COMBAT | p::EVENT_PLAYER,
    ),
    ("CHOSEN_PLAYER", n::CHOSEN, cf::CHARS_CONTROLLER, 0, 0, p::CHOSEN),
    ("WAS_CAST", n::DEFENDER, 0, f::DESIGNATION, 0, 0),
    ("PAIRED", n::MARK, 0, f::LINK, 0, p::DAMAGE),
    (
        "CREWED",
        n::MARK,
        0,
        f::LINK,
        f::LINK,
        p::DAMAGE,
    ),
    (
        "BASE_POWER",
        n::PRINTED,
        cf::CHARS_PT | cf::CHARS_COPY,
        0,
        0,
        p::PRINTED,
    ),
    (
        "BASE_TOUGHNESS",
        n::PRINTED,
        cf::CHARS_PT | cf::CHARS_COPY,
        0,
        0,
        p::PRINTED,
    ),
    (
        "POWER_OVER_BASE",
        n::PRINTED,
        cf::CHARS_PT | cf::CHARS_COPY,
        0,
        0,
        p::PRINTED,
    ),
    ("EXILED_WITH", n::MARK, 0, f::LINK, f::LINK, p::DAMAGE),
    (
        "CHOSEN_QUALITY",
        n::CHOSEN,
        cf::CHARS_TYPES | cf::CHARS_COPY,
        0,
        0,
        p::CHOSEN,
    ),
    (
        "ATTACKED_LAST_TURN",
        n::MARK,
        cf::CHARS_CONTROLLER,
        f::LINK,
        0,
        p::DAMAGE,
    ),
    ("HAS_DEALT", n::MARK, 0, f::LINK, 0, p::DAMAGE),
    ("DONE_THIS_TURN", n::MARK, 0, f::LINK, 0, p::DAMAGE),
    ("STICKERED", n::MARK, 0, f::STICKERS, 0, p::DAMAGE),
    (
        "ATTACKING_CHOSEN_PLAYER",
        n::DEFENDER | n::CHOSEN,
        0,
        f::COMBAT,
        0,
        p::COMBAT | p::CHOSEN,
    ),
    (
        "COMBAT_HISTORY",
        n::MARK,
        0,
        f::LINK | f::COMBAT,
        f::LINK,
        p::DAMAGE | p::TARGETS,
    ),
    (
        "CONTROLLER_HAS",
        0,
        cf::CHARS_CONTROLLER | cf::CHARS_TYPES | cf::CHARS_SUBTYPES,
        f::ZONE | f::CONTROLLER | f::PHASING,
        0,
        0,
    ),
    (
        "ATTACHED_TO_PLAYER",
        n::ATTACHED | n::EVENT_PLAYER,
        0,
        f::ATTACH,
        0,
        p::EVENT_PLAYER,
    ),
    ("POWER_PLUS_TOUGHNESS", 0, cf::CHARS_PT, 0, 0, 0),
    (
        "HAS_ATTACHED",
        n::COUNTERS,
        cf::CHARS_CONTROLLER | cf::CHARS_TYPES | cf::CHARS_SUBTYPES | cf::CHARS_COLORS,
        f::ATTACH | f::COUNTERS | f::CHARS_BASE | f::CONTROLLER,
        0,
        p::CELLS,
    ),
];

/// Kinds whose `needs` carries `needs::TARGETS` (11: `needs.rs:89,108,112..=118`).
const EARLIER_BY_NEEDS: &[&str] = &[
    "TARGET_REF",
    "ATTACHED_TO_TARGET",
    "SHARES_NAME",
    "OWNER_TARGET_PLAYER",
    "CONTROLLER_TARGET_PLAYER",
    "BLOCKED_BY_TARGET",
    "SHARES_COLOUR",
    "SHARES_TYPE",
    "TARGET_HOST",
    "BLOCKING_TARGET",
    "ALIKE",
];

/// Kinds whose `parts` carries `parts::TARGETS` (10: `parts.rs:89..=96`); `COMBAT_HISTORY` needs a target only
/// with a value that names one.
/// Difference from `EARLIER_BY_NEEDS`: `BLOCKED_BY_TARGET` and `BLOCKING_TARGET`
/// carry `parts::COMBAT` without `parts::TARGETS` because the combat fill reads
/// their target (`gx-core/src/control/combat/mod.rs:649..=671`).
const EARLIER_BY_PARTS: &[&str] = &[
    "TARGET_REF",
    "ATTACHED_TO_TARGET",
    "SHARES_NAME",
    "OWNER_TARGET_PLAYER",
    "CONTROLLER_TARGET_PLAYER",
    "SHARES_COLOUR",
    "SHARES_TYPE",
    "TARGET_HOST",
    "ALIKE",
    "COMBAT_HISTORY",
];

fn one_atom(kind: u8) -> Filter {
    let mut flt = Filter::ANY;
    flt.atoms[0] = Atom {
        kind,
        cmp: cmp::EQ,
        value: 0,
        clauses: 0xff,
    };
    flt.atoms_n = 1;
    flt.with_reads()
}

#[test]
fn every_atom_kind_matches_pinned_table() {
    assert_eq!(atom::ROWS.len(), PINNED.len(), "atom count");
    assert_eq!(atom::row(0), &atom::Row::NONE);
    assert_eq!(atom::row(u8::MAX), &atom::Row::NONE);
    let mut needs_targets = Vec::new();
    let mut parts_targets = Vec::new();
    for (r, &want) in atom::ROWS.iter().zip(PINNED.iter()) {
        assert_eq!(atom::row(r.kind), r, "row lookup for {}", r.name);
        let flt = one_atom(r.kind);
        let got = (
            r.name,
            flt.needs,
            flt.chars_reads,
            flt.self_reads,
            flt.ctx_reads,
            flt.parts(),
        );
        assert_eq!(got, want, "atom kind {} ({})", r.kind, r.name);
        let probe = Atom {
            kind: r.kind,
            cmp: cmp::EQ,
            value: 3,
            clauses: 0xff,
        };
        assert_eq!(probe.earlier(), (flt.needs & n::TARGETS != 0).then_some(3));
        if flt.needs & n::TARGETS != 0 {
            needs_targets.push(r.name);
        }
        if flt.parts() & p::TARGETS != 0 {
            parts_targets.push(r.name);
        }
    }
    assert_eq!(needs_targets, EARLIER_BY_NEEDS);
    assert_eq!(parts_targets, EARLIER_BY_PARTS);
    assert_eq!(EARLIER_BY_NEEDS.len(), 11);
    assert_eq!(EARLIER_BY_PARTS.len(), 10);
}

/// CR 509.1g, 115.3: "blocked by that target" names its target in the value.
#[test]
fn a_combat_history_atom_names_its_target_only_where_it_has_one() {
    use atom::combat_history as v;
    let at = |value| Atom { kind: atom::COMBAT_HISTORY, cmp: cmp::EQ, value, clauses: 0xff };
    assert_eq!(at(v::BLOCKED | v::TARGET | 2 << v::TARGET_SHIFT).earlier(), Some(2));
    assert_eq!(at(v::BLOCKED | v::SOURCE).earlier(), None);
    assert_eq!(at(v::BLOCKED | v::EVENT_OBJECT).earlier(), None);
}
