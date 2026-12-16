//! `gx-compile::routine::m1p_addcost`: the M1P-13a lane's compile path: a
//! spell's required additional cost paid one way of two (CR 601.2b, 118.8).
//!
//! `Casting::AdditionalCost` whose one part is `CostPart::OneOf` of two
//! options, one a sacrifice of permanents its caster controls and the other
//! mana only ("sacrifice a creature or pay {3}{B}"), becomes one
//! [`flag::CHOICE`] record: the sacrifice as its `alt` leg, the mana as its
//! `pips`; a behold of one object with a quality ("behold a Goblin or pay
//! {2}", CR 701.4a) is the leg the same way (`spell_legs::BEHOLD`), and so is
//! "blight N or pay {M}" (CR 701.68a, `spell_legs::BLIGHT`) and "forage or pay
//! {M}" (CR 701.61a, `spell_legs::FORAGE`). The
//! caster chooses as the spell is announced; stage `TOTAL` adds
//! the pips when the mana was chosen, stage `COSTS` pays the leg when the
//! sacrifice was (`gx-core::control::cast::required_cost`).
//!
//! Refused by name, never read wrongly: any other choice (more options, a
//! discard, a part past mana in the mana option, X or a hybrid pip:
//! `engine:additional cost choice`), and a choice beside another way to cast
//! that pays a leg or a kicker (`engine:additional cost count`).
//! `CostPart::OneOf` and `CostPart::Behold` anywhere else keep
//! [`not_built`].

use crate::filter::{Refusal, Subtypes};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::ObjSet;
use gx_prog::casting::{self as prog, flag};
use gx_prog::spell::leg;

/// The M1P-13a lane's compile path for a cost part outside a spell's
/// additional cost: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p addcost not built".into())
}

/// The [`flag::CHOICE`] record of a required additional cost whose one part
/// is a choice of `opts` (CR 601.2b, 118.8), beside the face's earlier
/// `records`.
pub(crate) fn choice(
    opts: &[Cost],
    st: &Subtypes,
    records: &[prog::Casting],
) -> Result<prog::Casting, Refusal> {
    let bad = || "engine:additional cost choice".to_owned();
    if records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.is_kick())
    {
        return Err("engine:additional cost count".into());
    }
    let [a, b] = opts else {
        return Err(bad());
    };
    let (sac, mana) = match (&a.parts[..], &b.parts[..]) {
        (
            [
                s @ (CostPart::Sacrifice { .. }
                | CostPart::Behold(_)
                | CostPart::Blight(_)
                | CostPart::OneOf(_)),
            ],
            [CostPart::Mana(m)],
        )
        | (
            [CostPart::Mana(m)],
            [
                s @ (CostPart::Sacrifice { .. }
                | CostPart::Behold(_)
                | CostPart::Blight(_)
                | CostPart::OneOf(_)),
            ],
        ) => (s, m),
        _ => return Err(bad()),
    };
    if m_unplain(mana) {
        return Err(bad());
    }
    let l = match sac {
        // CR 701.4a: behold one object with the quality, a permanent its
        // caster controls or a card in their hand (`gx-core`
        // `cast::costs`, the leg's candidates).
        CostPart::Behold(f) => gx_prog::spell::Leg {
            kind: gx_prog::spell_legs::BEHOLD,
            n: 1,
            filter: crate::filter::compile(f, crate::filter::Site::Other, st)?,
        },
        CostPart::Sacrifice {
            set: ObjSet::Zone { .. },
            count,
        } if *count > 0 => crate::layout::parts::leg_x(sac, st)?,
        // CR 701.68a: blight N, N counters on one creature the caster controls.
        CostPart::Blight(n) if *n > 0 => crate::layout::parts::leg(sac, st)?,
        // CR 701.61a: forage, three graveyard cards or a Food (`legs::forage_leg`).
        CostPart::OneOf(_) => crate::layout::parts::leg(sac, st)?,
        _ => return Err(bad()),
    };
    if !matches!(
        l.kind,
        leg::SACRIFICE
            | gx_prog::spell_legs::BEHOLD
            | gx_prog::spell_legs::BLIGHT
            | gx_prog::spell_legs::FORAGE
    ) {
        return Err(bad());
    }
    Ok(prog::Casting {
        flags: flag::CHOICE,
        pips: crate::layout::pips(mana),
        alt: l,
        ..Default::default()
    })
}

/// Whether mana cost `m` holds an X or a flexible pip, which the record's
/// pips cannot carry.
fn m_unplain(m: &gx_ir::cost::ManaCost) -> bool {
    m.x != 0 || !m.flex.is_empty()
}
