//! `gx-scenario::run::engine::program::faces`: `back`, `half` and `layout`
//! compiled: a row's layout and its other faces' rows (11 "Choosing a
//! face"; CR 709, 712, 715, 716). Under `FacesIgnored` every card has one
//! face of the normal layout.

use super::super::mutant::Mutation;
use super::{Row, ScenarioProgram};
use crate::dsl::{Def, FaceNames, LAYOUTS};
use gx_prog::spell::Spell;
use gx_view::ce::part::split;

/// The row's layout (gx-view `ce::part::layout`).
pub(super) fn layout(w: &FaceNames, mutation: Mutation) -> u8 {
    w.layout
        .as_deref()
        .filter(|_| mutation != Mutation::FacesIgnored)
        .map_or(0, |w| {
            LAYOUTS.iter().find(|(n, _)| *n == w).map_or(0, |(_, v)| *v)
        })
}

/// The row's `split` bits: fuse and aftermath on a split def (CR 702.102a,
/// 702.127a).
pub(super) fn split_flags(w: &FaceNames, layout: u8) -> u8 {
    if layout != gx_view::ce::part::layout::SPLIT {
        return 0;
    }
    (u8::from(w.fuse) * split::FUSE) | (u8::from(w.aftermath) * split::AFTERMATH)
}

/// Faces name other defs: resolved once every def has a row.
pub(super) fn link(
    p: &mut ScenarioProgram,
    defs: &[&Def],
    mutation: Mutation,
) -> Result<(), (usize, String)> {
    for (i, d) in defs.iter().enumerate() {
        let mut faces = Vec::new();
        for n in &d.faces.names {
            faces.push(p.def_of(n).ok_or((i, format!("face {n:?} has no def")))?);
        }
        let transforming =
            d.faces.layout.as_deref() == Some("transforming") && mutation != Mutation::FacesIgnored;
        let drop_back = mutation
            == Mutation::Cr2Pwbattle(super::mutant::cr2_pwbattle::M::SiegeBackFaceUncastable);
        if transforming && let Some(&back) = faces.first() {
            // CR 712.8a, 310.12b: a transforming back face has no mana cost
            // (`no_cost` stays true), but non-land back faces still have a
            // spell row so they can be cast transformed without paying mana.
            const LAND: u16 = 1 << 8;
            if let Some(br) = p.rows.get_mut(back)
                && br.face.types & LAND == 0
            {
                br.spell = !drop_back;
            }
        }
        if let Some(r) = p
            .rows
            .get_mut(i)
            .filter(|_| mutation != Mutation::FacesIgnored)
        {
            r.faces = faces;
        }
        if let Some((partner, melded)) = &d.faces.meld {
            let pr = p
                .def_of(partner)
                .ok_or((i, format!("meld partner {partner:?} has no def")))?;
            let mr = p
                .def_of(melded)
                .ok_or((i, format!("melded card {melded:?} has no def")))?;
            let mc = p
                .token_face(melded)
                .ok_or((i, "too many defs for meld cards".to_owned()))?;
            p.bind(mc, mr).map_err(|e| (i, e))?;
            if let Some(r) = p.rows.get_mut(i) {
                r.meld = Some((pr, mc));
            }
        }
        if let Some(melded) = &d.faces.melds {
            let mr = p
                .def_of(melded)
                .ok_or((i, format!("melded card {melded:?} has no def")))?;
            let mc = p
                .token_face(melded)
                .ok_or((i, "too many defs for meld cards".to_owned()))?;
            p.bind(mc, mr).map_err(|e| (i, e))?;
            let ops = super::routine::routine(Some(&format!("MELD r0, r1, #{mc}\nRET")))
                .map_err(|e| (i, e))?;
            if let Some(r) = p.rows.get_mut(i) {
                r.ops = ops;
                r.regs = 2;
            }
        }
    }
    fused(p, mutation);
    p.faced = p.rows.iter().any(|r| r.layout != 0);
    p.aftermath = p.rows.iter().any(|r| r.split != 0);
    Ok(())
}

/// CR 702.102b-d: the spell row of a split def with fuse is the fused spell
/// a fused cast puts on the stack: the left half's target specs then the
/// right's, a lone `RET` (the engine runs each half's own routine) and the
/// larger of the halves' scalar and set register counts, so the `Resolve`
/// frame has room for either half. Its cost and types are the def's own.
fn fused(p: &mut ScenarioProgram, mutation: Mutation) {
    let (fuse, none) = (
        gx_view::ce::part::split::FUSE,
        super::routine::routine(None),
    );
    for i in 0..p.rows.len() {
        let r = &p.rows[i];
        let [Some(l), Some(h)] = [0, 1].map(|k| r.faces.get(k).and_then(|&f| p.rows.get(f))) else {
            continue;
        };
        if r.split & fuse == 0 {
            continue;
        }
        let targets: Vec<_> = l.targets.iter().chain(&h.targets).copied().collect();
        let regs = (l.regs & 0xf).max(h.regs & 0xf) | ((l.regs >> 4).max(h.regs >> 4) << 4);
        let Ok(ops) = none.clone() else { continue };
        let one_half = l.face.mana_value;
        let row = &mut p.rows[i];
        if mutation == Mutation::FusedOneHalfChars {
            row.face.mana_value = one_half;
        }
        (row.targets, row.regs, row.ops, row.consts, row.spell) =
            (targets, regs, ops, Vec::new(), true);
    }
}

/// The spell of face `face` of `card`. Under `FusedRightFirst` the halves of
/// a card with fuse swap routines (CR 702.102d); under `FusedSharedDeadMask`
/// the left half reports no targets (CR 608.2b).
pub(super) fn spell(p: &ScenarioProgram, card: u16, face: u8) -> Option<Spell<'_>> {
    let s = p.spell_row(p.face_row(card, face)?)?;
    let fuse = p.at(card).is_some_and(|r| r.split & split::FUSE != 0);
    Some(match p.mutation {
        Mutation::FusedRightFirst if fuse && (1..=2).contains(&face) => {
            let o = p.spell_row(p.face_row(card, 3 - face)?)?;
            Spell {
                ops: o.ops,
                consts: o.consts,
                regs: o.regs,
                ..s
            }
        }
        Mutation::FusedSharedDeadMask if fuse && face == 1 => Spell { targets: &[], ..s },
        _ => s,
    })
}

impl ScenarioProgram {
    pub(super) fn at(&self, card: u16) -> Option<&Row> {
        self.rows.get(*self.bound.get(&card)?)
    }

    /// The row of face `face` of `card`, if it has one.
    pub(super) fn face_at(&self, card: u16, face: u8) -> Option<&Row> {
        self.rows.get(self.face_row(card, face)?)
    }

    /// The row of face `face` of `card`: its own for face 0, else the def
    /// its `back` or `half` names; none for a face it does not have.
    pub(super) fn face_row(&self, card: u16, face: u8) -> Option<usize> {
        let row = *self.bound.get(&card)?;
        match face {
            0 => Some(row),
            f => self.rows.get(row)?.faces.get(usize::from(f) - 1).copied(),
        }
    }

    /// Whether `card` was defined with `ascend` (CR 702.131b).
    pub(crate) fn is_ascend_card(&self, card: u16) -> bool {
        self.at(card).is_some_and(|r| r.ascend)
    }
}

/// `Program::has_rooms`: some def has the Room layout (CR 709.5).
pub(super) fn has_room(p: &ScenarioProgram) -> bool {
    p.rows
        .iter()
        .any(|r| r.layout == gx_view::ce::part::layout::ROOM)
}

/// `Program::trigger_door` (CR 709.5h): a half's unlock row belongs to that
/// half's own door.
pub(super) fn trigger_door(p: &ScenarioProgram, card: u16, face: u8, i: u8) -> u8 {
    let unlock = p
        .trigger_row(p.face_row(card, face).unwrap_or(usize::MAX), usize::from(i))
        .is_some_and(|t| t.on == gx_prog::spell::On::Unlock);
    if unlock && matches!(face, 1 | 2) {
        face
    } else {
        0
    }
}

/// The hybrid and Phyrexian symbols of face `face` of `card` (CR 107.4e, 107.4f).
pub(super) fn flex(p: &ScenarioProgram, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
    p.face_at(card, face).map_or(&[], |r| &r.flex)
}

/// `Program::meld_pair`: partner card id and melded card id of a meld card (CR 713).
pub(super) fn meld_pair(p: &ScenarioProgram, card: u16) -> Option<(u16, u16)> {
    let (partner_row, melded_card) = p.at(card)?.meld?;
    let (&partner_card, _) = p.bound.iter().find(|&(_, &row)| row == partner_row)?;
    Some((partner_card, melded_card))
}
