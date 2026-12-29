//! `gx-scenario::run::engine::program::attach`: the attachment words
//! compiled: `aura` and `equipment` on the face, `equip`'s ability and
//! `control-enchanted`'s layer-2 static (CR 303.4, 301.5, 702.6a, 613.1b).

use super::super::mutant::Mutation;
use super::ability::{ABILITIES, AbilityRow};
use super::{pips, regs_of, routine, statics::STATIC_ROUTINES};
use crate::dsl::{AttachWords, EquipQuality};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp, sig};
use gx_prog::spell::{Target, Timing};
use gx_view::ce::part::{Face, Part, Static, zone_bit};

/// `control-enchanted`'s one layer part: the effect's controller controls
/// the object the source is attached to (CR 613.1b, 303.4m). Under
/// `AttachedBonusOnSource` it reads "attached" as the source itself, as
/// the `static` words do (`program::statics`).
pub(super) fn control_part(m: Mutation) -> Part {
    use gx_view::ce::part::Filter;
    Part {
        ext: 0,
        layer: gx_view::ce::part::layer::L2,
        op: gx_view::ce::part::Op::Control,
        arg: Part::EFFECT_CONTROLLER,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: if m == Mutation::AttachedBonusOnSource {
            Filter::SELF
        } else {
            Filter::ATTACHED
        },
    }
}

/// Target filter for an equip ability's optional quality (CR 702.6c).
fn equip_filter(quality: Option<EquipQuality>) -> Filter {
    let Some(EquipQuality::Legendary) = quality else {
        return Filter::ANY;
    };
    let bit = u128::from(super::LEGENDARY) << sig::SUPER;
    let mut f = Filter::ANY;
    f.n = 1;
    f.clauses[0] = Clause {
        mask: bit,
        want: bit,
        ..Clause::default()
    };
    f.with_reads()
}

/// An equip ability (CR 702.6a, 702.6c): `cost`, sorcery timing, one target (a
/// creature its controller controls, optionally restricted by `quality`) and
/// `ATTACH_TO` the source to it.
fn equip_row(
    cost: &str,
    quality: Option<EquipQuality>,
    mutation: Mutation,
) -> Result<AbilityRow, String> {
    let does = match mutation {
        Mutation::AttachIgnored => "RET",
        _ => "ATTACH_TO ctx.self, r0; RET",
    };
    let mut filter = equip_filter(quality);
    if mutation == Mutation::Attach(crate::run::engine::mutant::attach::M::EquipExcludesSource) {
        // Mutant: the source is not one of its own equip's targets.
        filter.atoms[0] = Atom {
            kind: atom::SOURCE,
            cmp: cmp::NE,
            value: 1,
            clauses: 0,
        };
        filter.atoms_n = 1;
        filter = filter.with_reads();
    }
    Ok(AbilityRow {
        cost: pips(cost, false)?,
        targets: vec![Target {
            zones: zone_bit::BATTLEFIELD | Target::YOURS,
            types: 1 << 3,
            filter,
            ..Target::default()
        }],
        timing: if mutation == Mutation::EquipAnyTime {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        ops: routine(Some(does))?,
        regs: regs_of(None),
        ..AbilityRow::default()
    })
}

/// A fortify ability (CR 702.67a, 301.6): `cost`, sorcery timing, one target
/// (a land its controller controls) and `ATTACH_TO` the source to it.
fn fortify_row(cost: &str, mutation: Mutation) -> Result<AbilityRow, String> {
    Ok(AbilityRow {
        cost: pips(cost, false)?,
        targets: vec![Target {
            zones: zone_bit::BATTLEFIELD | Target::YOURS,
            types: if mutation == Mutation::FortifyTargetsCreature {
                (1 << 8) | (1 << 3)
            } else {
                1 << 8
            },
            ..Target::default()
        }],
        timing: if mutation == Mutation::FortifyAnyTime {
            Timing::Instant
        } else {
            Timing::Sorcery
        },
        ops: routine(Some("ATTACH_TO ctx.self, r0; RET"))?,
        regs: regs_of(None),
        ..AbilityRow::default()
    })
}

/// `equip` and `fortify` abilities, after the activated ones (CR 702.6a, 702.67a).
pub(super) fn abilities(
    a: &AttachWords,
    m: Mutation,
    out: &mut Vec<AbilityRow>,
) -> Result<(), String> {
    let first = |only: bool| if only { 1 } else { usize::MAX };
    let first_quality = a.equip.first().and_then(|(_, q)| *q);
    for (c, q) in a.equip.iter().take(first(m == Mutation::EquipFirstOnly)) {
        let quality = if m == Mutation::EquipRestrictionShared {
            first_quality
        } else {
            *q
        };
        out.push(equip_row(c, quality, m)?);
    }
    for c in a
        .fortify
        .iter()
        .take(first(m == Mutation::FortifyFirstOnly))
    {
        let cost = if m == Mutation::FortifySharedCost {
            a.fortify.first().unwrap_or(c)
        } else {
            c
        };
        out.push(fortify_row(cost, m)?);
    }
    Ok(())
}

/// The face's unmutated attachment kind (`face::mutate` applies
/// `AuraNotAura` and `EquipmentAsAura` afterwards). An Aura's enchant
/// restriction is its target's card types, or a player (CR 303.4a, 303.4b).
pub(super) fn face(face: &mut Face, a: &AttachWords, targets: &[Target]) {
    use gx_view::ce::part::attach;
    face.attach = match a.kind {
        1 => attach::AURA,
        2 => attach::EQUIPMENT,
        3 => attach::FORTIFICATION,
        _ => attach::NONE,
    };
    let player = |t: &Target| u16::from(t.players) * attach::ENCHANT_PLAYER;
    face.enchant = targets.first().map_or(0, |t| t.types | player(t));
}

/// `control-enchanted`'s static, the row's first (routine `i` 0).
pub(super) fn statics(a: &AttachWords, row: usize) -> Result<Vec<Static>, String> {
    if !a.control {
        return Ok(Vec::new());
    }
    Ok(vec![Static {
        routine: STATIC_ROUTINES + u16::try_from(row * ABILITIES).map_err(|e| e.to_string())?,
        parts: 1,
        ..Static::default()
    }])
}

/// Who must control what an Aura enchants, read off its spell target's
/// `where` word (CR 702.5a, 303.4a: "enchant creature you control"); under
/// `AuraHostControllerIgnored` the Aura may enchant anyone's.
pub(super) fn enchant_controller(target: Option<&Target>, mutation: Mutation) -> u8 {
    use gx_prog::filter::patch;
    use gx_prog::spell::enchant;
    if mutation
        == Mutation::Attach(crate::run::engine::mutant::attach::M::AuraHostControllerIgnored)
    {
        return enchant::ANY;
    }
    let first = target.and_then(|t| t.filter.clauses.get(..usize::from(t.filter.n)));
    match first.and_then(|c| c.first()).map(|c| c.patch) {
        Some(patch::CTRL_EQ) => enchant::YOU,
        Some(patch::CTRL_NE) => enchant::OPPONENT,
        _ => enchant::ANY,
    }
}

/// What an Aura may enchant beyond its card types, read off its spell
/// target's filter (`Program::enchant_filter`, CR 702.5a, 303.4a: "enchant
/// tapped creature"); none when the target adds nothing, and under
/// `AuraHostControllerIgnored` (which drops the controller clause it reads).
pub(super) fn enchant_filter(
    target: Option<&Target>,
    mutation: Mutation,
) -> Option<&gx_prog::filter::Filter> {
    if mutation
        == Mutation::Attach(crate::run::engine::mutant::attach::M::AuraHostControllerIgnored)
    {
        return None;
    }
    target
        .map(|t| &t.filter)
        .filter(|f| **f != gx_prog::filter::Filter::ANY)
}
