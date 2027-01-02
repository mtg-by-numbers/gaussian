//! `gx-bench::real::layer_op`: the layer part of one compiled op, the same for a static
//! ([`super::statics`]) and for a continuous effect ([`super::effects`]) (CR 613.1).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_compile::statics::{Op as COp, Rel as CRel, Scope};
use gx_view::ce::part::{Filter, Op, Part, Rel, layer, linked};

/// The card a granted ability's row index counts in: its id, and the routine id its first
/// static has or would have (CR 113.10).
#[derive(Clone, Copy)]
pub(super) struct Grants {
    pub(super) card: u16,
    pub(super) statics: u16,
}

/// The layer, op, argument, `p` and `t` of `op`. A Ring-bearer's and a suspect's parts are an
/// effect's alone (CR 701.54a, 701.60c; `effects`), so they are inert here.
pub(super) fn of(op: COp, g: Grants) -> (u8, Op, u64, i16, i16) {
    let grant = |op, routine| (layer::L6, op, u64::from(routine), 0, 0);
    match op {
        COp::ModPt { p, t } => (layer::L7C, Op::ModPt, 0, p, t),
        COp::AddKeywords(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        COp::RemoveKeywords(k) => (layer::L6, Op::RemoveKeywords, k, 0, 0),
        COp::Control => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0),
        COp::MonarchControls => (layer::L2, Op::Control, Part::MONARCH, 0, 0),
        // CR 613.1f, 613.7, 613.11: a granted rule is an ability, so layer 6 orders it against
        // a "loses all abilities"; any other is a rules effect.
        COp::Rule(b) if b & gx_compile::rule::GRANTED != 0 => {
            (layer::L6, Op::Rule, u64::from(b), 0, 0)
        }
        COp::Rule(b) => (layer::RULES, Op::Rule, u64::from(b), 0, 0),
        COp::SetPt { p, t } => (layer::L7B, Op::SetPt, 0, p, t),
        COp::AddTypes(m) => (layer::L4, Op::AddTypes, u64::from(m), 0, 0),
        COp::SetTypes(m) => (layer::L4, Op::SetTypes, u64::from(m), 0, 0),
        COp::RemoveTypes(m) => (layer::L4, Op::RemoveTypes, u64::from(m), 0, 0),
        COp::RemoveSubtypes(a) => (layer::L4, Op::RemoveSubtypes, a, 0, 0),
        COp::SetName(id) => (layer::L3, Op::SetName, u64::from(id), 0, 0),
        COp::Switch => (layer::L7D, Op::Switch, 0, 0, 0),
        COp::AddColors(m) => (layer::L5, Op::AddColors, u64::from(m), 0, 0),
        COp::SetColors(m) => (layer::L5, Op::SetColors, u64::from(m), 0, 0),
        COp::RemoveAll => (layer::L6, Op::RemoveAll, 0, 0, 0),
        COp::SetPower(v) => (layer::L7B, Op::SetPower, 0, v, 0),
        COp::SetToughness(v) => (layer::L7B, Op::SetToughness, 0, 0, v),
        COp::AddSubtypes(a) => (layer::L4, Op::AddSubtypes, a, 0, 0),
        COp::SetCreatureTypes(a) => (layer::L4, Op::SetCreatureSubtypes, a, 0, 0),
        COp::ClearLandTypes => (layer::L4, Op::ClearLandSubtypes, 0, 0, 0),
        COp::SetSubtypes(a) => (layer::L4, Op::SetSubtypes, a, 0, 0),
        // CR 607.2, 613.1d: the source's chosen type, read from its mark (D-M2).
        COp::AddChosenType => (layer::L4, Op::AddChosenType, 0, 0, 0),
        COp::SetChosenLand => (layer::L4, Op::AddChosenType, linked::SET_LAND, 0, 0),
        // CR 607.2a, 613.4b, 613.1d: the last linked card's size and creature types, read from
        // the link rows each walk (D-M2). An effect refuses both by name.
        COp::SetPtLinked(n) => (layer::L7B, Op::SetPt, linked::arg(linked::SET_PT, n), 0, 0),
        COp::AddTypesLinked(n) => (
            layer::L4,
            Op::AddChosenType,
            linked::arg(linked::ADD_TYPES, n),
            0,
            0,
        ),
        // CR 604.3, 613.4a: a counted base size is a CDA, layer 7a ([`is_cda`]).
        COp::SetPtCount(a) => (layer::L7A, Op::SetPtCount, a, 1, 1),
        // CR 604.3, 208.2a, 613.4a: a `*/N` card's counted power on the printed `*` base of 0,
        // so adding the count to power alone sets it and the printed toughness stays (D-M2);
        // an `N/*` card's toughness the same.
        COp::SetPowerCount(a) => (layer::L7A, Op::ModPtCount, a, 1, 0),
        COp::SetToughnessCount(a) => (layer::L7A, Op::ModPtCount, a, 0, 1),
        // CR 604.3a, 613.4b: a counted base size of an ability that defines no characteristic;
        // a side of scale 0 keeps its value.
        COp::SetBasePtCount(a, m) => {
            let side = |bit: u8| i16::from(m & bit != 0);
            (layer::L7B, Op::SetPtCount, a, side(1), side(2))
        }
        // CR 613.4c, 107.1a: a pump of one count on both sides (D-M2).
        COp::ModPtCount(a) => (layer::L7C, Op::ModPtCount, a, 1, 1),
        COp::ModPtCountBy { arg, p, t } => (layer::L7C, Op::ModPtCount, arg, p.into(), t.into()),
        // CR 613.4c: the walk reads the object's own size, so no operand.
        COp::Double => (layer::L7C, Op::Double, 0, 0, 0),
        // CR 707.2, 613.2a: the layer-1a part whose `p` and `t` name the registers the effect's
        // `COPY_VALUE` filled (D-M2); a static copy refuses at compile.
        COp::Copy { p, t } => (layer::L1A, Op::Copy, 0, i16::from(p), i16::from(t)),
        // CR 113.10, 113.10a, 613.1f, 602.2, 603.3a: the routine of the given ability, its row
        // past the card's own.
        COp::GrantTrigger(i) => grant(
            Op::GrantTrigger,
            super::trigger_routine(g.card, i).unwrap_or(0),
        ),
        COp::GrantActivated(i) => grant(
            Op::GrantActivated,
            super::ability_routine(g.card, i).unwrap_or(0),
        ),
        // CR 113.10, 613.1f: the word is the part's own; the walk reads the cards it names.
        COp::GrantActivatedOf(a) => (layer::L6, Op::GrantActivatedOf, a, 0, 0),
        COp::GrantKeywordsOf(a) => (layer::L6, Op::GrantKeywordsOf, a, 0, 0),
        // CR 611.2c: the record keeps which of them the effect found, from two registers.
        COp::KeywordsFound { list, .. } => {
            let (p, t) = gx_compile::effects::X_REGS;
            (layer::L6, Op::AddKeywords, list, p.into(), t.into())
        }
        COp::GrantStatic(i) => grant(Op::GrantStatic, g.statics + u16::from(i)),
        // CR 613.11: no ability, so after the layer in which an object loses them.
        COp::BanStatic(i) => {
            let routine = u64::from(g.statics + u16::from(i));
            (layer::RULES, Op::GrantStatic, routine, 0, 0)
        }
        // CR 611.2a, 613.10: a player's, of no layer the walk of the objects runs.
        COp::SeatStatic(i, kept) => (
            layer::PLAYER,
            Op::GrantStatic,
            u64::from(g.statics + u16::from(i)),
            i16::from(gx_compile::effects::X_REGS.0),
            i16::from(kept),
        ),
        COp::RingBearer(_) | COp::Suspect(_) => (layer::RULES, Op::Rule, 0, 0, 0),
    }
}

/// Whether `op` is a characteristic-defining ability's (CR 604.3).
pub(super) fn is_cda(op: COp) -> bool {
    matches!(
        op,
        COp::SetPtCount(_) | COp::SetPowerCount(_) | COp::SetToughnessCount(_)
    )
}

/// The five tests of scope `s` (CR 611.2c, 611.3a), which the layer walk reads at each refresh.
pub(super) fn filter(s: Scope) -> Filter {
    Filter {
        self_only: s.self_only,
        types_any: s.types_any,
        ctl: match s.ctl {
            CRel::Any => Rel::Any,
            CRel::You => Rel::You,
            CRel::Opponent => Rel::Opponent,
        },
        other: s.other,
        attached: s.attached,
    }
}
