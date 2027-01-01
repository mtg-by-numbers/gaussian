//! `gx-compile::casting::yard`: the keywords that let a card be cast from its
//! owner's graveyard for an extra cost: retrace (CR 702.81a), jump-start (CR
//! 702.133a) and escape (CR 702.138a); and the card's own permission in no
//! keyword ([`permission`], CR 601.3).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md#algorithms).

use super::{Refusal, Rows, alternative, flag, leg, prog, push_unique};
use crate::filter::Subtypes;
use gx_ir::casting::Casting;
use gx_ir::cost::CostPart;
use gx_ir::filter::Zone;
use gx_ir::flow::Cond;

/// CR 702.34a, 118.3, 601.2h: a flashback cost of mana (`FlashCost::Cost`), or of one supported
/// non-mana leg and optional mana, never beside another non-alternative casting leg.
pub(super) fn flashback_cost(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    use gx_prog::spell_legs as sl;
    let conflict = rows
        .records
        .iter()
        .any(|r| !r.alternative() && (r.alt.kind != 0 || r.retrace() || r.jump_start()));
    let r = alternative(c, st)?;
    let mana = r.alt.kind == 0;
    let ok = matches!(
        r.alt.kind,
        leg::LIFE
            | leg::SACRIFICE
            | leg::DISCARD
            | leg::TAP_UNTAPPED
            | leg::MOVE
            | leg::MOVE_EXILE
            | sl::BEHOLD
            | sl::EXILE_FROM_HAND
            | sl::EXILE_FROM_GRAVEYARD
            | sl::RETURN_FROM_GRAVEYARD
    );
    if !mana && (conflict || !ok || r.alt.n == 0) {
        return Err("engine:flashback cost".into());
    }
    Ok(prog::Casting {
        flags: flag::FLASHBACK,
        ..r
    })
}

/// CR 702.196a: beam me up's permission: [`flashback_cost`]'s record with the
/// name of its own keyword, so that no filter reads it as flashback.
pub(super) fn beam_me_up(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    let r = flashback_cost(c, st, rows)?;
    if r.alt.kind == 0 {
        return Err("engine:flashback cost".into());
    }
    // Wrong compile (CR 702.196a): the mana alone is paid.
    let alt = if crate::toggle::on("beam-up-return-dropped") {
        prog::Casting::NONE.alt
    } else {
        r.alt
    };
    Ok(prog::Casting {
        alt,
        subtype: prog::Casting::BEAM_ME_UP,
        ..r
    })
}

/// CR 702.180a: harmonize's permission: flashback's way to cast for a cost of mana alone, with a
/// name of its own, by which the engine asks for the creature to tap. Beside any other way to cast
/// from the graveyard, or a part of the cost that taps or gives up a permanent, it refuses
/// `engine:harmonize cost`.
pub(super) fn harmonize(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &Rows,
) -> Result<prog::Casting, Refusal> {
    let r = alternative(c, st)?;
    let beside = rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.flashback() || r.legged() || r.tap_pay());
    if beside || r.alt.kind != 0 {
        return Err("engine:harmonize cost".into());
    }
    Ok(prog::Casting {
        flags: flag::FLASHBACK,
        subtype: prog::Casting::HARMONIZE,
        ..r
    })
}

/// CR 702.138a: escape's one graveyard permission. The cost is mana and one
/// move of other graveyard cards to exile; its mana is the record's `pips`, the
/// move its one `alt` leg. Beside any other way to cast with a leg, or a
/// second permission from the graveyard, it refuses `engine:escape cost`.
pub(super) fn escape(c: &gx_ir::cost::Cost, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let bad = || "engine:escape cost".to_owned();
    if rows.records.iter().any(|r| {
        r.alternative() || r.alt.kind != 0 || r.flashback() || r.retrace() || r.jump_start()
    }) {
        return Err(bad());
    }
    let mut r = alternative(c, st)?;
    if r.alt.kind != gx_prog::spell_legs::EXILE_FROM_GRAVEYARD {
        return Err(bad());
    }
    // Wrong compile (CR 702.138a): the exile leg takes any card, the escaping
    // card too, not only the others.
    if crate::toggle::on("escape-exiles-any-card") {
        r.alt.filter = gx_prog::filter::Filter::ANY;
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::ESCAPE,
            ..r
        },
    )
}

/// CR 601.3, 118.9: a graveyard cast for a cost of mana and one other part
/// (a sacrifice, say) that is no escape: its mana is the record's `pips`, the
/// part its one `alt` leg, and what enters is not marked. Beside any other way
/// to cast with a leg, or a second permission from the graveyard, it refuses
/// `engine:yard cost`. A `mayhem` cost (CR 702.187b) is mana alone, and its record says that
/// the card has to have been discarded this turn; so is a `disturb` cost (CR 702.146a), whose
/// record says that the card is cast as its back face. `keyword` is the record's `subtype`.
pub(super) fn yard_cost(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &mut Rows,
    keyword: u16,
) -> Result<(), Refusal> {
    let bad = || "engine:yard cost".to_owned();
    if rows.records.iter().any(|r| {
        r.alternative()
            || r.alt.kind != 0
            || r.flashback()
            || r.retrace()
            || r.jump_start()
            || r.escape()
            || r.yard_cost()
    }) {
        return Err(bad());
    }
    let mut r = alternative(c, st)?;
    if (r.alt.kind == 0) != (keyword != 0) {
        return Err(bad());
    }
    // Wrong compile (CR 118.9, 601.2h): the cost's non-mana leg is dropped.
    if crate::toggle::on("yard-cost-leg-dropped") {
        r.alt = prog::Casting::NONE.alt;
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::YARD_COST,
            subtype: keyword,
            ..r
        },
    )
}

/// Mayhem without a cost (CR 702.187c): the permission to play the card, a mayhem record with nothing to pay.
pub(super) fn mayhem_land(rows: &mut Rows) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant, CR 702.187c): the card has no mayhem.
    if crate::toggle::on("mayhem-land-dropped") {
        return Ok(());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::YARD_COST,
            subtype: prog::Casting::MAYHEM,
            ..Default::default()
        },
    )
}

/// CR 702.162a: More Than Meets the Eye — mana-only alternative cost to cast the card converted
/// (back face up). Stored with `flags: 0, subtype: CONVERTED` so it is never mistaken for a
/// graveyard cast or a front-face alternative cost.
pub(super) fn converted(
    c: &gx_ir::cost::Cost,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    let bad = || "engine:mechanic MoreThanMeetsTheEye".to_owned();
    let r = alternative(c, st).map_err(|_| bad())?;
    if r.alt.kind != 0 {
        return Err(bad());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: 0,
            subtype: prog::Casting::CONVERTED,
            ..r
        },
    )
}

/// CR 601.3, 113.6: the permission `x` to cast the card from its owner's graveyard, or from exile,
/// for its own mana cost `own`, `None` when `x` is another way to cast. A bare one is a record of its own,
/// which holds while the condition of a `Casting::If` around it does; one with more parts to pay
/// (CR 118.8) is [`yard_cost`]'s record for the mana cost and those parts together, so the one
/// cost reader prices it, and has no condition.
pub(super) fn permission(
    x: &Casting,
    own: Option<&gx_ir::cost::ManaCost>,
    st: &Subtypes,
    rows: &mut Rows,
) -> Option<Result<(), Refusal>> {
    let (when, from, added) = match x {
        Casting::OwnFrom(z, c) => (None, *z, c),
        Casting::If(k, x) => match &**x {
            Casting::OwnFrom(z, c) => (Some(&**k), *z, c),
            _ => return None,
        },
        _ => return None,
    };
    Some(if added.parts.is_empty() {
        bare(when, from, st, rows)
    } else if from == Zone::Graveyard {
        priced(when, (own, added), st, rows)
    } else {
        Err("engine:exile cost".into())
    })
}

/// [`permission`] with nothing more to pay than the mana cost.
fn bare(when: Option<&Cond>, from: Zone, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    // CR 118.9a: which of its costs such a cast pays is not asked.
    if rows.records.iter().any(|r| r.alternative() || r.legged()) {
        return Err("engine:yard cost".into());
    }
    let record = prog::Casting {
        yard_own: from == Zone::Graveyard,
        exile_own: from == Zone::Exile,
        ..Default::default()
    };
    // Wrong compile (CR 601.3): the permission holds always.
    match when.filter(|_| !crate::toggle::on("yard-condition-dropped")) {
        Some(k) => crate::routine::m1p::castcond::yard(record, k, st, rows),
        None => push_unique(rows, record),
    }
}

/// [`permission`] with `added` to pay beside the mana cost `own` (CR 601.2f, 118.8).
fn priced(
    when: Option<&Cond>,
    (own, added): (Option<&gx_ir::cost::ManaCost>, &gx_ir::cost::Cost),
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    // CR 118.6: a card with no mana cost has none to pay.
    let (Some(own), None) = (own, when) else {
        return Err("engine:yard cost".into());
    };
    // CR 601.2h: life beside another part is a part of its own.
    let life = |p: &CostPart| matches!(p, CostPart::PayLife(_));
    let (lives, mut one): (Vec<_>, Vec<_>) = added.parts.iter().cloned().partition(life);
    let second = match (&lives[..], &one[..]) {
        ([life], [_, ..]) => Some(life.clone()),
        _ => {
            one.clone_from(&added.parts);
            None
        }
    };
    let mut parts = vec![CostPart::Mana(*own)];
    // Wrong compile (CR 118.8): the parts are paid in place of the mana cost.
    if crate::toggle::on("yard-own-cost-dropped") {
        parts.clear();
    }
    parts.extend(one);
    yard_cost(&gx_ir::cost::Cost { parts }, st, rows, 0)?;
    // Wrong compile (CR 601.2h): the life is not paid.
    match second.filter(|_| !crate::toggle::on("yard-cost-second-part-dropped")) {
        Some(p) => {
            let c = gx_ir::cost::Cost { parts: vec![p] };
            let r = prog::Casting {
                flags: flag::YARD_COST,
                subtype: prog::Casting::BESIDE,
                ..alternative(&c, st)?
            };
            push_unique(rows, r)
        }
        None => Ok(()),
    }
}

/// CR 601.3, 702.140a: the permission to cast the card from its owner's graveyard for its mutate cost. The
/// spell is the card's mutating face (`crate::bestow::mutating`), which has that cost.
pub(super) fn mutate(rows: &mut Rows) -> Result<(), Refusal> {
    // Wrong compile (CR 118.9): the permission is for the mana cost.
    let subtype = if crate::toggle::on("yard-mutate-at-the-mana-cost") {
        0
    } else {
        prog::Casting::MUTATE
    };
    push_unique(
        rows,
        prog::Casting {
            yard_own: true,
            subtype,
            ..Default::default()
        },
    )
}

/// CR 601.3, 702.152a, 702.185a: the permission to cast the card from its owner's graveyard for its
/// blitz or warp alternative cost alone.
pub(super) fn alt_only(rows: &mut Rows) -> Result<(), Refusal> {
    push_unique(
        rows,
        prog::Casting {
            yard_own: true,
            subtype: prog::Casting::ALT_ONLY,
            ..Default::default()
        },
    )
}

/// CR 702.81a: retrace grants a graveyard cast permission with a required
/// discard-a-land additional cost. Multiple instances are redundant; never
/// combined with an alternative cost or another non-mana cost leg (stage
/// `COSTS` pays one leg per cast).
pub(super) fn retrace(rows: &mut Rows) -> Result<(), Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0)
    {
        return Err("engine:retrace cost".into());
    }
    if crate::toggle::on("retrace-not-compiled") {
        return Ok(());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::RETRACE,
            ..Default::default()
        },
    )
}

/// CR 702.133a: jump-start grants a graveyard cast permission with a required
/// discard-a-card additional cost, like retrace's; refused beside an
/// alternative cost or another leg, and a second instance is redundant.
pub(super) fn jump_start(rows: &mut Rows) -> Result<(), Refusal> {
    if rows
        .records
        .iter()
        .any(|r| r.alternative() || r.alt.kind != 0 || r.retrace())
    {
        return Err("engine:jump-start cost".into());
    }
    if crate::toggle::on("jump-start-not-compiled") {
        return Ok(());
    }
    push_unique(
        rows,
        prog::Casting {
            flags: flag::JUMP_START,
            ..Default::default()
        },
    )
}
