//! `gx-bench::real::effects`: the layer parts of the continuous effects a
//! card's routines make (CR 611.2), served by `Program::part` for the
//! records `ADD_EFFECT` writes (`gx-core::exec::effect`).
//!
//! A record names the routine that made it: the spell's (the card id), an
//! activated ability's (`ability_routine(card, i)`) or a triggered
//! ability's (`TRIGGERS + card * 8 + i`); its part index is the effect's
//! slot in that routine's `gx_compile::effects::Table`. A part is scoped by
//! its record (a locked object or set, CR 611.2c), so its filter is the
//! source's and never read; a live part (a rules-only effect over a set read
//! at each walk) carries its scope's five tests. Nothing here runs per event:
//! the walk asks for a record's parts when `ce` is rebuilt.

use gx_compile::effects::{EffectPart, Rows, Table};
use gx_compile::layout::Row;
use gx_compile::rule::{Ring, Suspect};
use gx_compile::statics::Op as COp;
use gx_view::ce::part::{Filter, Op, Part, layer};

use super::layer_op::{self, Grants};
use super::statics::{BASE, Statics};
use super::{ability_routine, ability_split, trigger_routine, trigger_split};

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

/// The layer part of `e`, a part of an effect a routine of the card of `g` makes.
fn part_of(e: &EffectPart, g: Grants) -> Part {
    if e.trigger_again {
        return Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: 0,
            p: gx_core::control::combat::require::TRIGGERS_AGAIN,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        };
    }
    let (layer, op, arg, p, t) = match e.op {
        COp::Rule(b)
            if b & gx_compile::rule::GRANTED == 0
                && marked_rule(b, e.block.is_some()).is_some() =>
        {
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
        // CR 205.3m, 608.2d: "the creature type of your choice" reads the X registers.
        COp::SetCreatureTypes(a) if e.from_regs => (
            layer::L4,
            Op::SetCreatureSubtypes,
            a,
            i16::from(gx_compile::effects::X_REGS.0),
            i16::from(gx_compile::effects::X_REGS.1),
        ),
        op => layer_op::of(op, g),
    };
    Part {
        ext: e.op.found_at(),
        layer,
        op,
        arg,
        p,
        t,
        from_regs: e.from_regs,
        cda: false,
        filter: e.live.map_or(Filter::SELF, layer_op::filter),
    }
}

/// The program filters of the live scopes among `rows`, by the key of their part
/// (side table `PART`; CR 611.2c).
pub(super) fn scopes(rows: &[Row]) -> Vec<(u32, gx_prog::filter::Filter)> {
    let mut out = Vec::new();
    for (card, r) in (1u16..).zip(rows) {
        let e = &r.effects;
        let spell = std::iter::once((Some(card), &e.spell));
        let abilities = (0u8..).map(|i| ability_routine(card, i)).zip(&e.abilities);
        let triggers = (0u8..).map(|i| trigger_routine(card, i)).zip(&e.triggers);
        for (routine, t) in spell.chain(abilities).chain(triggers) {
            let Some(routine) = routine else { continue };
            out.extend((0..=u8::MAX).filter_map(|k| {
                let f = Rows::part_ref(t, k)?.live?.prog?;
                Some((gx_prog::side::key(routine, k, 0), f))
            }));
        }
    }
    out
}

/// The table of routine `routine` among `rows` (card id = index + 1).
fn table(rows: &[Row], routine: u16) -> Option<&Table> {
    let row = |card: u16| rows.get(usize::from(card).checked_sub(1)?);
    let e = |card: u16| row(card).map(|r| &r.effects);
    if routine < BASE {
        return e(routine).map(|x| &x.spell);
    }
    if let Some((c, i)) = ability_split(routine) {
        return e(c)?.abilities.get(usize::from(i));
    }
    let (c, i) = trigger_split(routine)?;
    e(c)?.triggers.get(usize::from(i))
}

/// Part `part` of the effects routine `routine` makes, if it has one.
pub fn part(rows: &[Row], statics: &Statics, routine: u16, part: u8) -> Option<Part> {
    Rows::part_ref(table(rows, routine)?, part)
        .map(|e| part_of(e, statics.grants(card_of(routine))))
}

/// The blocker filter of part `part` of the effects routine `routine`, when it
/// is a "can't be blocked by" part (CR 509.1b).
pub fn block(rows: &[Row], routine: u16, part: u8) -> Option<&gx_prog::combat::Check> {
    Rows::part_ref(table(rows, routine)?, part)?
        .block
        .as_deref()
}

/// What its controller pays to end the effect of routine `routine` that begins at part `part` (CR 116.2c).
pub fn end_cost(rows: &[Row], routine: u16, part: u8) -> Option<gx_prog::spell::Pips> {
    Rows::part_ref(table(rows, routine)?, part)?.end_cost
}

/// Whether a payment ends an effect of some row (`Program::has_end_costs`, CR 116.2c).
pub fn end_costs(rows: &[Row]) -> bool {
    let tables = rows.iter().flat_map(|r| {
        let e = &r.effects;
        std::iter::once(&e.spell)
            .chain(&e.abilities)
            .chain(&e.triggers)
    });
    tables.flatten().flatten().any(|p| p.end_cost.is_some())
}

/// The card whose routine `routine` is: the spell's id, or an ability's or
/// trigger's (`super::windows`).
fn card_of(routine: u16) -> u16 {
    if routine < BASE {
        routine
    } else {
        let of = ability_split(routine).or_else(|| trigger_split(routine));
        of.map_or(0, |(c, _)| c)
    }
}
