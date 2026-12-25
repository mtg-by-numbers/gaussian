//! `gx-bench::real::effects`: the layer parts of the continuous effects a
//! card's routines make (CR 611.2), served by `Program::part` for the
//! records `ADD_EFFECT` writes (`gx-core::exec::effect`).
//!
//! A record names the routine that made it: the spell's (the card id), an
//! activated ability's (`ABILITIES + card * 8 + i`) or a triggered
//! ability's (`TRIGGERS + card * 8 + i`); its part index is the effect's
//! slot in that routine's `gx_compile::effects::Table`. A part is scoped by
//! its record (a locked object or set, CR 611.2c), so its filter is the
//! source's and never read; a live part (a rules-only effect over a set read
//! at each walk) carries its scope's five tests. Nothing here runs per event:
//! the walk asks for a record's parts when `ce` is rebuilt.

use gx_compile::effects::{EffectPart, Rows, Table};
use gx_compile::layout::Row;
use gx_compile::rule::{Ring, Suspect};
use gx_compile::statics::{Op as COp, Rel as CRel, Scope};
use gx_view::ce::part::{Filter, Op, Part, Rel, layer, linked};

use super::{ABILITIES, TRIGGERS, statics::BASE, trigger_routine, trigger_split};

/// `AddTypes`' argument for the legendary supertype (`gx_view::sba_cand::ty`, bit 1 above the 16 type bits).
const LEGENDARY: u64 = (gx_view::sba_cand::ty::LEGENDARY as u64) << 16;
/// The part marker of a Ring-bearer.
const RING_BEARER: i16 = gx_core::control::combat::require::RING_BEARER;

/// The part marker of a suspect designation.
const SUSPECT: i16 = gx_core::control::combat::require::SUSPECT;

/// The `(arg, p, t)` of a rule part an effect marks by `p`: a goad (CR 701.15b,
/// the must-attack bit), "attacks that player if able" (CR 508.1d; `t` names
/// the register holding the seat), or a "can't be blocked by" effect
/// (CR 509.1b, no bit; the blocker filter is `Program::effect_block`'s).
fn marked_rule(b: u16, blocked_by: bool) -> Option<(u64, i16, i16)> {
    use gx_core::control::combat::require as req;
    if b == gx_compile::rule::GOAD {
        Some((u64::from(gx_compile::rule::MUST_ATTACK), req::GOAD, 0))
    } else if b == gx_compile::rule::ATTACK_PLAYER {
        Some((
            u64::from(b),
            req::ATTACK_PLAYER,
            gx_compile::rule::ATTACK_PLAYER_REG,
        ))
    } else if b == 0 && blocked_by {
        Some((0, req::BLOCKED_BY, 0))
    } else {
        None
    }
}

/// A suspect's parts (CR 701.60c): menace and the bar on blocking, both with the marker
/// `gx-core::exec::effect` and `UNDESIGNATE` read. The bar is an ability too, so it is of layer 6,
/// where a later loss of all abilities takes it (CR 613.1f, 613.7), as a granted rule is.
fn suspect_part(s: Suspect) -> (u8, Op, u64, i16, i16) {
    let menace = gx_view::chars::kw::MENACE;
    let cant_block = u64::from(gx_compile::rule::CANT_BLOCK);
    match s {
        Suspect::Menace => (layer::L6, Op::AddKeywords, menace, SUSPECT, 0),
        Suspect::CantBlock => (layer::L6, Op::Rule, cant_block, SUSPECT, 0),
        Suspect::Unmarked => (layer::L6, Op::AddKeywords, menace, 0, 0),
    }
}

fn part_of(e: &EffectPart, routine: u16) -> Part {
    let (layer, op, arg, p, t) = match e.op {
        COp::ModPt { p, t } => (layer::L7C, Op::ModPt, 0, p, t),
        COp::AddKeywords(k) => (layer::L6, Op::AddKeywords, k, 0, 0),
        COp::RemoveKeywords(k) => (layer::L6, Op::RemoveKeywords, k, 0, 0),
        COp::Control => (layer::L2, Op::Control, Part::EFFECT_CONTROLLER, 0, 0),
        // CR 613.1f, 613.7: a granted rule is an ability, so layer 6 orders it
        // against a "loses all abilities".
        COp::Rule(b) if b & gx_compile::rule::GRANTED != 0 => {
            (layer::L6, Op::Rule, u64::from(b), 0, 0)
        }
        COp::Rule(b) if marked_rule(b, e.block.is_some()).is_some() => {
            let (arg, p, t) = marked_rule(b, e.block.is_some()).unwrap_or_default();
            (layer::RULES, Op::Rule, arg, p, t)
        }
        // A Ring-bearer's parts (CR 701.54a, 701.54c): legendary (the
        // supertype bit above the 16 type bits) and the rules mark, both
        // carrying the marker `replace_ring_bearer` and the combat checks read.
        COp::RingBearer(r) => match r {
            Ring::Legendary => (layer::L4, Op::AddTypes, LEGENDARY, RING_BEARER, 0),
            Ring::Rule => (layer::RULES, Op::Rule, 0, RING_BEARER, 0),
            Ring::Unmarked => (layer::L4, Op::AddTypes, LEGENDARY, 0, 0),
        },
        COp::Suspect(s) => suspect_part(s),
        COp::Rule(b) => (layer::RULES, Op::Rule, u64::from(b), 0, 0),
        COp::SetPt { p, t } => (layer::L7B, Op::SetPt, 0, p, t),
        COp::AddTypes(m) => (layer::L4, Op::AddTypes, u64::from(m), 0, 0),
        COp::SetTypes(m) => (layer::L4, Op::SetTypes, u64::from(m), 0, 0),
        COp::RemoveTypes(m) => (layer::L4, Op::RemoveTypes, u64::from(m), 0, 0),
        COp::RemoveSubtypes(a) => (layer::L4, Op::RemoveSubtypes, a, 0, 0),
        COp::Switch => (layer::L7D, Op::Switch, 0, 0, 0),
        COp::AddColors(m) => (layer::L5, Op::AddColors, u64::from(m), 0, 0),
        COp::SetColors(m) => (layer::L5, Op::SetColors, u64::from(m), 0, 0),
        COp::RemoveAll => (layer::L6, Op::RemoveAll, 0, 0, 0),
        COp::SetPower(v) => (layer::L7B, Op::SetPower, 0, v, 0),
        COp::SetToughness(v) => (layer::L7B, Op::SetToughness, 0, 0, v),
        COp::AddSubtypes(a) => (layer::L4, Op::AddSubtypes, a, 0, 0),
        // CR 205.3m, 608.2d: "the creature type of your choice" reads the X registers.
        COp::SetCreatureTypes(a) if e.from_regs => (
            layer::L4,
            Op::SetCreatureSubtypes,
            a,
            i16::from(gx_compile::effects::X_REGS.0),
            i16::from(gx_compile::effects::X_REGS.1),
        ),
        COp::SetCreatureTypes(a) => (layer::L4, Op::SetCreatureSubtypes, a, 0, 0),
        COp::SetSubtypes(a) => (layer::L4, Op::SetSubtypes, a, 0, 0),
        // CR 607.2, 613.1d: the source's chosen type, read from its mark (D-M2).
        COp::AddChosenType => (layer::L4, Op::AddChosenType, 0, 0, 0),
        // A static's parts (D-M2): `effects::part` builds none for a resolving
        // effect, which refuses the linked changes by name.
        COp::SetPtLinked(n) => (layer::L7B, Op::SetPt, linked::arg(linked::SET_PT, n), 0, 0),
        COp::AddTypesLinked(n) => (
            layer::L4,
            Op::AddChosenType,
            linked::arg(linked::ADD_TYPES, n),
            0,
            0,
        ),
        // A counted base size is a CDA's (`effect_op` answers `None` for one).
        COp::SetPtCount(a) => (layer::L7A, Op::SetPtCount, a, 1, 1),
        // A counted power is a CDA's too (D-M2).
        COp::SetPowerCount(a) => (layer::L7A, Op::ModPtCount, a, 1, 0),
        COp::SetToughnessCount(a) => (layer::L7A, Op::ModPtCount, a, 0, 1),
        // CR 613.4c, 107.1a: a static pump of one count (`gx-compile::effects`
        // lowers a resolved effect's computed pump to a `DynPump`, so no
        // effect part holds this op today; D-M2).
        COp::ModPtCount(a) => (layer::L7C, Op::ModPtCount, a, 1, 1),
        // CR 613.4c: the walk reads the object's own size, so no operand.
        COp::Double => (layer::L7C, Op::Double, 0, 0, 0),
        // CR 707.2, 613.2a: the layer-1a part whose `p` and `t` name the
        // registers the effect's `COPY_VALUE` filled (D-M2).
        COp::Copy { p, t } => (layer::L1A, Op::Copy, 0, i16::from(p), i16::from(t)),
        // CR 113.10, 613.1f: a granted trigger of the card whose routine made
        // the effect (no effect table holds one yet).
        COp::GrantTrigger(i) => (
            layer::L6,
            Op::GrantTrigger,
            u64::from(trigger_routine(card_of(routine), i).unwrap_or(0)),
            0,
            0,
        ),
        // CR 113.10a, 602.2: a granted activated ability of the same card.
        COp::GrantActivated(i) => (
            layer::L6,
            Op::GrantActivated,
            u64::from(ABILITIES + card_of(routine) * 8 + u16::from(i)),
            0,
            0,
        ),
    };
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p,
        t,
        from_regs: e.from_regs,
        cda: false,
        filter: e.live.map_or(Filter::SELF, filter),
    }
}

/// The table of routine `routine` among `rows` (card id = index + 1).
fn table(rows: &[Row], routine: u16) -> Option<&Table> {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let e = |card: u16| row(card).map(|r| &r.effects);
    if routine < BASE {
        return e(routine).map(|x| &x.spell);
    }
    if routine >= TRIGGERS {
        let (c, i) = trigger_split(routine)?;
        return e(c)?.triggers.get(usize::from(i));
    }
    let k = routine.checked_sub(ABILITIES)?;
    e(k / 8)?.abilities.get(usize::from(k % 8))
}

/// Part `part` of the effects routine `routine` makes, if it has one.
pub fn part(rows: &[Row], routine: u16, part: u8) -> Option<Part> {
    Rows::part_ref(table(rows, routine)?, part).map(|e| part_of(e, routine))
}

/// The blocker filter of part `part` of the effects routine `routine`, when it
/// is a "can't be blocked by" part (CR 509.1b).
pub fn block(rows: &[Row], routine: u16, part: u8) -> Option<&gx_prog::combat::Check> {
    Rows::part_ref(table(rows, routine)?, part)?
        .block
        .as_deref()
}

/// The card whose routine `routine` is: the spell's id, or an ability's or
/// trigger's slot divided by the eight a card holds.
fn card_of(routine: u16) -> u16 {
    if routine < BASE {
        routine
    } else if routine >= TRIGGERS {
        trigger_split(routine).map_or(0, |(c, _)| c)
    } else {
        routine.saturating_sub(ABILITIES) / 8
    }
}

/// The five tests of a live effect's scope (CR 611.2c): the layer walk reads
/// them at each refresh, as for a static's part.
fn filter(s: Scope) -> Filter {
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
