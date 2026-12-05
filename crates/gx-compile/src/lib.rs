//! `gx-compile`: card IR to the program.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); crate graph and module map in [00-overview](../../../docs/hld/00-overview.md#module-map).

#![forbid(unsafe_code)]

pub mod anchor;
pub mod case;
pub mod casting;
pub mod cda;
pub mod class;
pub mod cmdr;
pub mod combat;
pub mod costred;
pub mod count;
pub mod cycling;
pub mod discard;
pub mod dmgtrig;
pub mod effects;
pub mod enter;
pub mod family;
pub mod filter;
pub mod keyword;
pub mod layout;
pub mod link;
pub mod mech;
pub mod pay;
pub mod player_rule;
pub mod proto;
pub mod replace;
pub mod routine;
pub mod rule;
pub mod statics;
pub mod toggle;
pub mod tokens;
pub mod walk;

/// Every compiler source file under `src/` (except this module list), hashed
/// into derived caches that depend on `gx-compile`'s acceptance and census
/// family classification (e.g. `gx-bench::real_cmdr::lists_cache_path`).
/// Kept in sync with `src/` by `tests/compile_sources.rs`.
pub const COMPILE_SOURCES: &[(&str, &str)] = &[
    ("anchor.rs", include_str!("anchor.rs")),
    ("casting.rs", include_str!("casting.rs")),
    ("cda.rs", include_str!("cda.rs")),
    ("case.rs", include_str!("case.rs")),
    ("class.rs", include_str!("class.rs")),
    ("cmdr.rs", include_str!("cmdr.rs")),
    ("combat.rs", include_str!("combat.rs")),
    ("costred.rs", include_str!("costred.rs")),
    ("count.rs", include_str!("count.rs")),
    ("cycling.rs", include_str!("cycling.rs")),
    ("discard.rs", include_str!("discard.rs")),
    ("dmgtrig.rs", include_str!("dmgtrig.rs")),
    ("effects.rs", include_str!("effects.rs")),
    ("enter.rs", include_str!("enter.rs")),
    ("family.rs", include_str!("family.rs")),
    ("filter.rs", include_str!("filter.rs")),
    ("filter/clause.rs", include_str!("filter/clause.rs")),
    ("filter/counters.rs", include_str!("filter/counters.rs")),
    ("filter/operand.rs", include_str!("filter/operand.rs")),
    (
        "filter/operand_read.rs",
        include_str!("filter/operand_read.rs"),
    ),
    (
        "filter/operand_reg.rs",
        include_str!("filter/operand_reg.rs"),
    ),
    ("filter/operand_x.rs", include_str!("filter/operand_x.rs")),
    ("filter/relation.rs", include_str!("filter/relation.rs")),
    ("filter/subtypes.rs", include_str!("filter/subtypes.rs")),
    ("filter/word.rs", include_str!("filter/word.rs")),
    ("keyword.rs", include_str!("keyword.rs")),
    ("layout.rs", include_str!("layout.rs")),
    ("layout/chapter.rs", include_str!("layout/chapter.rs")),
    ("layout/colours.rs", include_str!("layout/colours.rs")),
    ("layout/faces.rs", include_str!("layout/faces.rs")),
    ("layout/fused.rs", include_str!("layout/fused.rs")),
    ("layout/granted.rs", include_str!("layout/granted.rs")),
    ("layout/copy.rs", include_str!("layout/copy.rs")),
    ("layout/counters.rs", include_str!("layout/counters.rs")),
    ("layout/identity.rs", include_str!("layout/identity.rs")),
    ("layout/keyword.rs", include_str!("layout/keyword.rs")),
    ("layout/kicked.rs", include_str!("layout/kicked.rs")),
    ("layout/library.rs", include_str!("layout/library.rs")),
    ("layout/upto.rs", include_str!("layout/upto.rs")),
    ("layout/manatrig.rs", include_str!("layout/manatrig.rs")),
    ("layout/abilities.rs", include_str!("layout/abilities.rs")),
    ("layout/atkwith.rs", include_str!("layout/atkwith.rs")),
    ("layout/blocked.rs", include_str!("layout/blocked.rs")),
    ("layout/nth.rs", include_str!("layout/nth.rs")),
    ("layout/pending.rs", include_str!("layout/pending.rs")),
    ("layout/parts.rs", include_str!("layout/parts.rs")),
    (
        "layout/parts/act_mode.rs",
        include_str!("layout/parts/act_mode.rs"),
    ),
    (
        "layout/parts/xtarget.rs",
        include_str!("layout/parts/xtarget.rs"),
    ),
    ("layout/paid.rs", include_str!("layout/paid.rs")),
    ("layout/split.rs", include_str!("layout/split.rs")),
    ("layout/targeting.rs", include_str!("layout/targeting.rs")),
    ("layout/types.rs", include_str!("layout/types.rs")),
    ("link.rs", include_str!("link.rs")),
    ("mech.rs", include_str!("mech.rs")),
    ("pay.rs", include_str!("pay.rs")),
    ("player_rule.rs", include_str!("player_rule.rs")),
    ("proto.rs", include_str!("proto.rs")),
    ("replace.rs", include_str!("replace.rs")),
    ("routine.rs", include_str!("routine.rs")),
    ("routine/arith.rs", include_str!("routine/arith.rs")),
    (
        "routine/cast_permit.rs",
        include_str!("routine/cast_permit.rs"),
    ),
    ("routine/damage.rs", include_str!("routine/damage.rs")),
    ("routine/dest.rs", include_str!("routine/dest.rs")),
    ("routine/created.rs", include_str!("routine/created.rs")),
    ("routine/fight.rs", include_str!("routine/fight.rs")),
    ("routine/discard.rs", include_str!("routine/discard.rs")),
    ("routine/flow.rs", include_str!("routine/flow.rs")),
    ("routine/follow.rs", include_str!("routine/follow.rs")),
    ("routine/flow/cmps.rs", include_str!("routine/flow/cmps.rs")),
    (
        "routine/flow/count.rs",
        include_str!("routine/flow/count.rs"),
    ),
    ("routine/flow/row.rs", include_str!("routine/flow/row.rs")),
    (
        "routine/flow/union.rs",
        include_str!("routine/flow/union.rs"),
    ),
    ("routine/guards.rs", include_str!("routine/guards.rs")),
    ("routine/operand.rs", include_str!("routine/operand.rs")),
    ("routine/hidden.rs", include_str!("routine/hidden.rs")),
    ("routine/library.rs", include_str!("routine/library.rs")),
    ("routine/linked.rs", include_str!("routine/linked.rs")),
    ("routine/m1p.rs", include_str!("routine/m1p.rs")),
    (
        "routine/m1p_impulse.rs",
        include_str!("routine/m1p_impulse.rs"),
    ),
    ("routine/m1p_look.rs", include_str!("routine/m1p_look.rs")),
    (
        "routine/m1p_reveal.rs",
        include_str!("routine/m1p_reveal.rs"),
    ),
    (
        "routine/m1p_permit.rs",
        include_str!("routine/m1p_permit.rs"),
    ),
    ("routine/m1p_raid.rs", include_str!("routine/m1p_raid.rs")),
    (
        "routine/m1p_history.rs",
        include_str!("routine/m1p_history.rs"),
    ),
    (
        "routine/m1p_copytok.rs",
        include_str!("routine/m1p_copytok.rs"),
    ),
    (
        "routine/m1p_created.rs",
        include_str!("routine/m1p_created.rs"),
    ),
    (
        "routine/m1p_dmgrepl.rs",
        include_str!("routine/m1p_dmgrepl.rs"),
    ),
    (
        "routine/m1p_zonerepl.rs",
        include_str!("routine/m1p_zonerepl.rs"),
    ),
    (
        "routine/m1p_loyalty.rs",
        include_str!("routine/m1p_loyalty.rs"),
    ),
    (
        "routine/m1p_combat.rs",
        include_str!("routine/m1p_combat.rs"),
    ),
    ("routine/m1p_fight.rs", include_str!("routine/m1p_fight.rs")),
    (
        "routine/m1p_addcost.rs",
        include_str!("routine/m1p_addcost.rs"),
    ),
    (
        "routine/m1p_costred.rs",
        include_str!("routine/m1p_costred.rs"),
    ),
    ("routine/m1p_mana.rs", include_str!("routine/m1p_mana.rs")),
    (
        "routine/m1p_subject.rs",
        include_str!("routine/m1p_subject.rs"),
    ),
    (
        "routine/m1p_targets.rs",
        include_str!("routine/m1p_targets.rs"),
    ),
    (
        "routine/m1p_delayed.rs",
        include_str!("routine/m1p_delayed.rs"),
    ),
    ("routine/m1p_small.rs", include_str!("routine/m1p_small.rs")),
    ("routine/m1p_count.rs", include_str!("routine/m1p_count.rs")),
    (
        "routine/m1p_choose.rs",
        include_str!("routine/m1p_choose.rs"),
    ),
    ("routine/m1p_yard.rs", include_str!("routine/m1p_yard.rs")),
    ("routine/m1z_8.rs", include_str!("routine/m1z_8.rs")),
    ("routine/m1z_9.rs", include_str!("routine/m1z_9.rs")),
    ("routine/m1z_10.rs", include_str!("routine/m1z_10.rs")),
    ("routine/m1z_13.rs", include_str!("routine/m1z_13.rs")),
    (
        "routine/library/look.rs",
        include_str!("routine/library/look.rs"),
    ),
    ("routine/counter.rs", include_str!("routine/counter.rs")),
    (
        "routine/counter_test.rs",
        include_str!("routine/counter_test.rs"),
    ),
    ("routine/mana.rs", include_str!("routine/mana.rs")),
    (
        "routine/mana_choices.rs",
        include_str!("routine/mana_choices.rs"),
    ),
    ("routine/members.rs", include_str!("routine/members.rs")),
    ("routine/modal.rs", include_str!("routine/modal.rs")),
    ("routine/pay.rs", include_str!("routine/pay.rs")),
    ("routine/players.rs", include_str!("routine/players.rs")),
    (
        "routine/proliferate.rs",
        include_str!("routine/proliferate.rs"),
    ),
    (
        "routine/put_from_hand.rs",
        include_str!("routine/put_from_hand.rs"),
    ),
    ("routine/reflexive.rs", include_str!("routine/reflexive.rs")),
    ("routine/sacrifice.rs", include_str!("routine/sacrifice.rs")),
    (
        "routine/sacrifice_any.rs",
        include_str!("routine/sacrifice_any.rs"),
    ),
    ("routine/seats.rs", include_str!("routine/seats.rs")),
    ("routine/shield.rs", include_str!("routine/shield.rs")),
    ("routine/transform.rs", include_str!("routine/transform.rs")),
    ("routine/seam.rs", include_str!("routine/seam.rs")),
    ("routine/targets.rs", include_str!("routine/targets.rs")),
    (
        "routine/targets/seam.rs",
        include_str!("routine/targets/seam.rs"),
    ),
    (
        "routine/targets/paid_by.rs",
        include_str!("routine/targets/paid_by.rs"),
    ),
    ("routine/tokens.rs", include_str!("routine/tokens.rs")),
    ("rule.rs", include_str!("rule.rs")),
    ("statics.rs", include_str!("statics.rs")),
    ("toggle.rs", include_str!("toggle.rs")),
    ("tokens.rs", include_str!("tokens.rs")),
    ("walk.rs", include_str!("walk.rs")),
];
