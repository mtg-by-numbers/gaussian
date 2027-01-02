//! `gx-compile::dmgtrig`: damage as a trigger event (CR 603.2, 120.1, 510.2) as the face's trigger rows.
//!
//! One row `On::Damage`. The row's `seat` byte carries what a damage event adds to
//! the player relation: the recipient class, the combat bit and which object the
//! row's `this` and `filter` test ([`bits`]; `gx-core::trigger::dmgtrig` reads the
//! same bits). Three object tests are expressible; for any other pair of tests the row is about
//! the source and the recipient's test is the row's condition ([`recipient_beside`]:
//! `cond::BLOCK_PAIR_OTHER`), one trigger for each source and recipient
//! (`engine:damage object tests` for damage grouped by either).
//!
//! | Source | Recipient | `this` and `filter` test | Bits |
//! |---|---|---|---|
//! | any test | players, anything, or any object | the source | none |
//! | any | objects the filter accepts | the recipient | `ON_RECIPIENT` |
//! | "this" | objects the filter accepts | the recipient | `ON_RECIPIENT`, `SRC_SELF` |
//! | any other test | objects the filter accepts | the source | none, and the condition |
//!
//! Damage grouped by recipient (one trigger per recipient of a batch for every
//! source that passes, CR 603.2, 510.2) sets [`this::PER_RECIPIENT`] on the row's
//! `this` byte ([`this_bits`]), and damage grouped by source (one trigger per
//! source of a batch for every recipient that passes, CR 603.2c, 510.2) sets
//! [`this::PER_SOURCE`]: the `seat` byte has no free bit. Either body's
//! `Expr::EventAmount` reads the group's summed damage (CR 120.3).
//!
//! Design: [08-triggers.md](../../../docs/hld/08-triggers.md#algorithms); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::Refusal;
use gx_ir::ability::TriggerEvent;
use gx_ir::dmgtrig::{DamageEvent, DamageKind, Per, Recipients, Subject};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_prog::filter::cmp;
use gx_prog::spell::{Cond, On, cond, seat, this};

/// Whether the event is about excess damage (CR 120.10).
pub fn is_excess(x: &DamageEvent) -> bool {
    matches!(x.kind, DamageKind::Excess | DamageKind::ExcessNoncombat)
}

/// The extra bits of a damage row's `seat` byte (bits 0 and 1 are the
/// [`seat`] relation of a player recipient). `gx-core::trigger::dmgtrig` has the same values.
pub mod bits {
    /// The recipient class is in bits 2 and 3: a player.
    pub const PLAYER: u8 = 0;
    /// The recipient class: an object.
    pub const OBJECT: u8 = 1 << 2;
    /// The recipient class: a player or an object.
    pub const EITHER: u8 = 2 << 2;
    /// Combat damage only (CR 510.2).
    pub const COMBAT: u8 = 1 << 4;
    /// The row's `this` and `filter` test the recipient, not the source.
    pub const ON_RECIPIENT: u8 = 1 << 5;
    /// The source must be the row's own source (with `ON_RECIPIENT`).
    pub const SRC_SELF: u8 = 1 << 6;
    /// The source must be the object the row's source is attached to now (with `ON_RECIPIENT`).
    pub const SRC_ATTACHED: u8 = 1 << 7;
    /// Only damage that is not combat damage (CR 120.2), from any source: both source bits at
    /// once, which no source meets (nothing is attached to itself, CR 301.5c).
    pub const NONCOMBAT: u8 = SRC_SELF | SRC_ATTACHED;
}

/// The program event, the `seat` byte ([`bits`]) and the filter on the
/// event's object of a damage event `x` (CR 603.2).
pub fn row(x: &DamageEvent) -> Result<(On, u8, &Filter), Refusal> {
    let this = Filter::SameObject(ObjRef::Source);
    let attached = Filter::SameObject(ObjRef::AttachedToSource);
    let (class, rel, rec) = match &x.recipients {
        Recipients::Players(p) => (bits::PLAYER, relation(p)?, None),
        Recipients::Either => (bits::EITHER, seat::ANY, None),
        // The object the ability is about is the one that is dealt the damage (CR 120.3).
        Recipients::Objects(f)
            if *f == Filter::Any
                && x.sources == Filter::Any
                && x.subject == gx_ir::dmgtrig::Subject::Recipient =>
        {
            (bits::OBJECT, seat::ANY, Some(f))
        }
        Recipients::Objects(f) if *f == Filter::Any => (bits::OBJECT, seat::ANY, None),
        Recipients::Objects(f) => (bits::OBJECT, seat::ANY, Some(f)),
    };
    let (extra, objects) = match rec {
        None => (0, &x.sources),
        Some(f) if x.sources == Filter::Any => (bits::ON_RECIPIENT, f),
        Some(f) if x.sources == this => (bits::ON_RECIPIENT | bits::SRC_SELF, f),
        Some(f) if x.sources == attached => (bits::ON_RECIPIENT | bits::SRC_ATTACHED, f),
        Some(_) if recipient_beside(x).is_some() => (0, &x.sources),
        Some(_) => return Err("engine:damage object tests".into()),
    };
    let kind = match x.kind {
        DamageKind::Any | DamageKind::Excess => 0,
        DamageKind::Combat => bits::COMBAT,
        DamageKind::Noncombat | DamageKind::ExcessNoncombat if extra & bits::NONCOMBAT != 0 => {
            return Err("engine:noncombat damage of one source to a tested object".into());
        }
        DamageKind::Noncombat | DamageKind::ExcessNoncombat => bits::NONCOMBAT,
    };
    Ok((On::Damage, rel | class | kind | extra, objects))
}

/// The test of the recipient a row about the source leaves to its condition (CR 603.2, 120.3):
/// "whenever a creature you control deals damage to a planeswalker" tests both ends.
/// `None` when the row's own bits and filter say it all, or when the damage is grouped.
pub fn recipient_beside(x: &DamageEvent) -> Option<&Filter> {
    let own = [ObjRef::Source, ObjRef::AttachedToSource].map(Filter::SameObject);
    match &x.recipients {
        Recipients::Objects(f)
            if *f != Filter::Any
                && x.per == Per::SourceRecipient
                && x.sources != Filter::Any
                && !own.contains(&x.sources) =>
        {
            Some(f)
        }
        _ => None,
    }
}

/// The extra bits of a damage row's `this` byte: [`this::PER_RECIPIENT`] for
/// damage grouped by recipient (CR 603.2, 510.2), [`this::PER_SOURCE`] for
/// damage grouped by source (CR 603.2c, 510.2), else none.
/// Excess damage is asked of all the damage of the batch (CR 120.10): [`this::EXCESS`].
pub fn this_bits(x: &DamageEvent) -> u8 {
    // Wrong compile (scenario mutant): any damage is excess damage.
    let excess = is_excess(x) && !crate::toggle::on("excess-event-is-any-damage");
    let excess = if excess { this::EXCESS } else { 0 };
    excess
        | match x.per {
            Per::Recipient => this::PER_RECIPIENT,
            Per::Source => this::PER_SOURCE,
            Per::SourceRecipient => 0,
        }
}

/// The row `c` of the trigger on `ev`, a test of the event's damage ([`cond::EVENT_DAMAGE`])
/// made one of all the damage its group is (CR 510.2, 603.2c). A group's test holds for its
/// first row alone when it is "at least"; any other one is refused.
pub(crate) fn amount_row(ev: &TriggerEvent, c: Cond) -> Result<Cond, Refusal> {
    if c.kind == cond::DAMAGE_VS_TOUGHNESS {
        return toughness_row(ev, c);
    }
    if c.kind != cond::EVENT_DAMAGE
        || matches!(
            ev,
            TriggerEvent::Explores(_) | TriggerEvent::Does(..) | TriggerEvent::Activated { .. }
        )
    {
        return Ok(c);
    }
    let TriggerEvent::Damage(x) = ev else {
        return Err("engine:damage amount of a batch".into());
    };
    let kind = match x.per {
        Per::SourceRecipient => return Ok(c),
        Per::Recipient => cond::EVENT_DAMAGE_TO,
        Per::Source => cond::EVENT_DAMAGE_BY,
    };
    if !matches!(c.cmp, cmp::GE | cmp::GT) {
        return Err("engine:damage amount of a batch".into());
    }
    Ok(Cond { kind, ..c })
}

/// The row `c` that compares the damage of `ev` with a toughness: that of the object the event is about, which has to
/// be the one it was dealt to, by one source at a time (CR 120.3, 603.2).
fn toughness_row(ev: &TriggerEvent, c: Cond) -> Result<Cond, Refusal> {
    match ev {
        TriggerEvent::Damage(x)
            if x.per == Per::SourceRecipient && x.subject == Subject::Recipient =>
        {
            Ok(c)
        }
        _ => Err("engine:damage against a toughness".into()),
    }
}

/// Whether a damage row can read its event group, "that creature" (CR 603.2, 120.3):
/// one occurrence names one object, the source or the recipient, and damage grouped
/// by recipient names the sources that hit it, one member each (CR 510.2, 608.2c).
/// Damage grouped by source with the recipient side has several recipients in one
/// record; no group of objects is built for it, so the caller refuses it.
pub fn groups(x: &DamageEvent) -> bool {
    match (x.per, row(x)) {
        (Per::SourceRecipient, _) => true,
        // The source side's group is the batch's sources that hit this recipient
        // (`gx-core::trigger::dmgtrig::member`); the recipient side names one object.
        (Per::Recipient, Ok(_)) => true,
        (Per::Source, Ok((_, seat, _))) => seat & bits::ON_RECIPIENT == 0,
        (Per::Recipient | Per::Source, Err(_)) => false,
    }
}

/// The player relation of a recipient set.
fn relation(p: &PlayerSet) -> Result<u8, Refusal> {
    Ok(match p {
        PlayerSet::One(PlayerRef::You) => seat::YOU,
        // The one player a delayed trigger keeps is asked of its record (CR 603.7c).
        PlayerSet::All | PlayerSet::One(PlayerRef::Held) => seat::ANY,
        PlayerSet::Opponents(PlayerRef::You) => seat::OPPONENT,
        // CR 303.4, 701.3a: "to enchanted player".
        PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) => seat::ENCHANTED_RECIPIENT,
        _ => return Err("engine:trigger player".into()),
    })
}
