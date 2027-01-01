//! `gx-compile::mech`: the parameterised keywords of a face expanded into
//! its row (02 "Keyword expansion").
//!
//! - Protection from colours (CR 702.16a) and landwalk (702.14a): the
//!   signature bit plus the face byte the engine reads with it
//!   ([`Mech::protection`], [`Mech::landwalk`]).
//! - Protection from a quality that is not a colour (702.16a): the same
//!   signature bit, bit 6 of the face byte ([`PROTECTED_BY_FILTER`], equal to
//!   `gx_view::chars::PROTECTION_FILTERED`), and the quality compiled to
//!   [`Row::protection_filters`] at [`Site::Other`] (matched in any zone), at
//!   most [`MAX_PROTECTION_FILTERS`] a face: a further one refuses
//!   `engine:protection quality`, as does a quality whose filter reads the
//!   ability's source, attachment or event group. A quality that reads the
//!   source's entry choice (607.2: "the creature type of your choice") also
//!   sets bit 7 ([`PROTECTED_BY_CHOSEN`]), because every protection check
//!   fills the choice before it tests. A quality matching every object sets
//!   [`PROTECTED_FROM_EVERYTHING`] instead (702.16j).
//! - Enchant (702.5a, 303.4a): the face is an Aura, its enchant restriction
//!   is the hosts' card types, and the Aura spell targets such a permanent
//!   (303.4a, 608.3c). A controller relation refuses `engine:enchant
//!   filter`: the attachment check (`gx_view::sba_cand::attach::host_fits`)
//!   reads card types only.
//! - Equip (702.6a) and fortify (702.67a): an activated ability of the
//!   mana cost, sorcery timing, one target "creature (land) you control",
//!   `ATTACH_TO` the source to it; the face is Equipment (Fortification).
//!   A face without that subtype refuses `engine:equip variant` (equip) or
//!   `engine:fortify variant` (fortify). `Keyword::EquipWhere` (a cost past
//!   plain mana, or a limit on the target; 702.6c) is the same row built by
//!   `layout::ability_row`: the cost's legs, and the limit beside "creature you
//!   control" on the one target. An `{X}` in its cost refuses `engine:equip variant`.
//! - Devoid (702.114a): a characteristic-defining ability, so the face's
//!   colours are none in every zone (604.3, 613.3); its bit is set for
//!   filters that ask.
//! - Morph (702.37a), megamorph (702.37b) and disguise (702.168a): records the
//!   turn-face-up cost and disguise flag in [`Mech::morph`] and the megamorph
//!   flag in [`Mech::megamorph`] (the face-down cast cost is always `{3}`,
//!   CR 708.4). A face of any card type may carry it (CR 702.37a: the card
//!   is cast face down whatever it is). An `{X}` cost or a duplicate morph
//!   refuses `engine:morph variant`. Its hybrid and Phyrexian symbols ride in
//!   `Row::morph_legs` (`Program::morph_flex`); more than eight refuse
//!   `engine:flex pip in ability cost`.
//! - Rebound (702.88a): [`Mech::rebound`] on an instant or sorcery face,
//!   which the engine reads (`Program::rebound`) as the spell resolves
//!   (`gx-core::control::cast::origin::rebound`); on any other face it
//!   refuses `engine:rebound type`.
//! - Ward (702.21a): the bit plus the ward cost in [`Mech::ward`] (mana) or
//!   [`Mech::ward_life`] (pay N life), which the engine's ward trigger reads
//!   (`Program::ward_cost`, `Program::ward_life`). A second ward on the face
//!   refuses `engine:ward twice` (702.21b: each triggers, the face holds one
//!   cost); a flex pip refuses `engine:flex pip in ability cost`, an `{X}`
//!   `engine:ward cost`, and a life amount over 15 `engine:ward life` (the
//!   ward code's low byte holds N). A cost with other parts is `Row::ward_legs`
//!   beside its mana (`Program::ward_parts`): a fixed amount of life, cards the
//!   payer picks to discard, permanents the payer picks to sacrifice. Any other
//!   part (a random discard, a choice of costs, blight) refuses by name.
//!
//! - Foretell (702.143a): the cost in [`Mech::foretell`] ([`foretell`]).
//!
//! - Plot (702.170a): the cost in [`Mech::plot`] ([`plot`]); its hybrid and
//!   Phyrexian symbols ride in `Row::plot_legs` (`Program::plot_flex`).
//!
//! - Suspend (702.62a): the time counters and the cost in [`Mech::suspend`]
//!   ([`suspend`]); its symbols ride in `Row::suspend_legs`
//!   (`Program::suspend_flex`).
//!
//! Every other keyword is a bit ([`crate::layout::keyword_bit`]).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::filter::{Filter, ObjRef, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_prog::filter::atom;
use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
use gx_prog::spell::{self, Pips, Target};

use crate::filter::{Refusal, Site, Subtypes, compile, compile_with, fills, zone_code};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row, keyword_bit, types};
use crate::routine;

pub(crate) mod annihilator;
pub(crate) mod dethrone;
pub(crate) mod dredge;
pub mod encore;
mod foretell;
pub mod myriad;
mod plot;
mod reconfigure;
mod splice;
mod suspend;

/// [`Mech::attach`] codes, equal to `gx_view::ce::part::attach`.
pub mod attach {
    /// Not an attachment.
    pub const NONE: u8 = 0;
    /// An Aura (CR 303.4).
    pub const AURA: u8 = 1;
    /// Equipment (CR 301.5).
    pub const EQUIPMENT: u8 = 2;
    /// A Fortification (CR 301.6).
    pub const FORTIFICATION: u8 = 3;
    /// [`super::Mech::enchant`] bit of an Aura that enchants a player (CR 702.5d).
    pub const ENCHANT_PLAYER: u16 = 0x8000;
}

/// Bit 6 of a face's protection byte: the face also has protection from what
/// its [`Row::protection_filters`] match (CR 702.16a). Equal to
/// `gx_view::chars::PROTECTION_FILTERED`, which the engine tests.
pub const PROTECTED_BY_FILTER: u8 = 1 << 6;

/// Bit 7 of a face's protection byte: one of its [`Row::protection_filters`]
/// reads the source's entry choice, so a protection check fills its filter
/// context from the protected permanent's own choice (CR 607.2). Equal to
/// `gx_view::chars::PROTECTION_CHOSEN`.
pub const PROTECTED_BY_CHOSEN: u8 = 1 << 7;

/// Bit 5 of a face's protection byte: protection from everything (CR
/// 702.16j). Equal to `gx_view::chars::PROTECTION_EVERYTHING`.
pub const PROTECTED_FROM_EVERYTHING: u8 = 1 << 5;

/// How many compiled protection filters one face holds: a card with more
/// printed protection abilities than this refuses `engine:protection quality`.
pub const MAX_PROTECTION_FILTERS: usize = 4;

/// The face bytes a program serves in `Face` (`gx_view::ce::part::Face`
/// fields of the same names).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mech {
    /// What kind of attachment the face is ([`attach`]).
    pub attach: u8,
    /// An Aura's enchant restriction: host card type bits, 0 any permanent.
    pub enchant: u16,
    /// Who must control the Aura's host ([`spell::enchant`], CR 702.5a).
    pub enchant_controller: u8,
    /// The protection byte (CR 702.16a, 702.16j): the colours the face has
    /// protection from (W U B R G bits 0 to 4), plus bits 5 to 7
    /// ([`PROTECTED_FROM_EVERYTHING`], [`PROTECTED_BY_FILTER`],
    /// [`PROTECTED_BY_CHOSEN`]).
    pub protection: u8,
    /// Basic land types the face has landwalk for (Plains, Island, Swamp,
    /// Mountain, Forest bits 0 to 4).
    pub landwalk: u8,
    /// Printed total toxic value (CR 702.164b; instances add).
    pub toxic: u8,
    /// Printed trample over planeswalkers (CR 702.19c, 702.19e).
    pub trample_over_planeswalkers: bool,
    /// Rebound (CR 702.88a), on an instant or sorcery face, served by
    /// `Program::rebound`.
    pub rebound: bool,
    /// Some trigger condition or routine of the face reads the zone its spell
    /// was cast from (`Cond::SourceCast`, CR 601.2a), served by
    /// `Program::reads_cast_from`: set by `Row::reads_cast_from` as the face
    /// finishes.
    pub cast_from: bool,
    /// Face-down turn-face-up cost and whether it is Disguise (ward `{2}`,
    /// CR 702.37a, 702.37b, 702.168a). Not the face-down cast cost (`{3}`, CR 708.4).
    pub morph: Option<(Pips, bool)>,
    /// Whether `morph` is Megamorph (CR 702.37b): turning face up by paying
    /// the megamorph cost puts a +1/+1 counter on the permanent.
    pub megamorph: bool,
    /// Printed ward mana cost (CR 702.21a), served by `Program::ward_cost`.
    pub ward: Option<Pips>,
    /// Suspend's time counters and cost (CR 702.62a; [`suspend`]), served by
    /// `Program::suspend`.
    pub suspend: Option<(u8, Pips)>,
    /// Foretell's cost (CR 702.143a; [`foretell`]), served by
    /// `Program::foretell_cost`.
    pub foretell: Option<Pips>,
    /// Plot's cost (CR 702.170a; [`plot`]), served by `Program::plot_cost`.
    pub plot: Option<Pips>,
    /// Printed "ward - pay N life" (CR 702.21a, 119.4), 0 for none, served by
    /// `Program::ward_life`; the ward code carries N in its low byte.
    pub ward_life: u8,
    /// The colours the face has "hexproof from" (W U B R G bits 0 to 4,
    /// CR 702.11d), served by `Program::hexproof_from`.
    pub hexproof_colours: u8,
    /// The card types the face has "hexproof from" (02-signature bits).
    pub hexproof_types: u16,
}

/// Rebound (CR 702.88a), which appears on instants and sorceries only.
fn rebound(c: &Card, row: &mut Row) -> Result<(), Refusal> {
    use gx_ir::filter::CardType;
    if !c.is(CardType::Instant) && !c.is(CardType::Sorcery) {
        return Err("engine:rebound type".into());
    }
    // The wrong compile (`ReboundNotCompiled`) drops it.
    row.mech.rebound = !crate::toggle::on("rebound-not-compiled");
    Ok(())
}

/// The signature bit of a parameterised keyword, 0 for one with none.
pub fn bit(k: Keyword) -> u64 {
    match k {
        Keyword::Protection(_)
        | Keyword::ProtectionFrom(_)
        | Keyword::ProtectionKeeps(..)
        | Keyword::ProtectionOutsideIdentity => kw::PROTECTION,
        Keyword::Landwalk(_) => kw::LANDWALK,
        Keyword::Devoid => kw::DEVOID,
        Keyword::Toxic(_) => kw::TOXIC,
        Keyword::Ward(_) => kw::WARD,
        Keyword::WardLife(_) | Keyword::WardCost(_) => kw::WARD,
        // CR 702.73a: the face's signature bit; layer 4 reads it in every zone.
        Keyword::Changeling => kw::CHANGELING,
        Keyword::HexproofFrom(_) => kw::HEXPROOF_FROM,
        // CR 702.168a: disguise is a static ability of the card, so the face
        // up permanent has it; the face-down face has no keywords (708.2a).
        // The wrong compile leaves the bit off.
        Keyword::Disguise(_) if !crate::toggle::on("disguise-bit-not-compiled") => kw::DISGUISE,
        _ => 0,
    }
}

fn subtype(c: &Card, s: &str) -> bool {
    c.subtypes.iter().any(|x| x == s)
}

fn pips(m: &gx_ir::cost::ManaCost) -> Pips {
    crate::layout::pips(m)
}

/// Converts a mana cost's optional flex-pip side-list into program [`spell::FlexPip`]s
/// (CR 107.4e, 107.4f). Empty for ordinary cards.
pub(crate) fn flex_pips(m: &gx_ir::cost::ManaCost) -> Vec<spell::FlexPip> {
    use gx_ir::cost::FlexPip as Ir;
    m.flex
        .iter()
        .map(|p| match p {
            Ir::Hybrid(a, b) => spell::FlexPip::hybrid(a as u8, b as u8),
            Ir::TwoGeneric(c) => spell::FlexPip::two_generic(c as u8),
            Ir::Phyrexian(c) => spell::FlexPip::phyrexian(c as u8),
            Ir::HybridPhyrexian(a, b) => spell::FlexPip::hybrid_phyrexian(a as u8, b as u8),
        })
        .collect()
}

/// The mana cost's flex pips as `FLEX_PIP` legs in printed order; more than
/// [`crate::layout::MAX_FLEX`] refuses `engine:flex pip in ability cost`.
pub(crate) fn flex_legs(m: &gx_ir::cost::ManaCost) -> Result<Vec<spell::Leg>, Refusal> {
    let legs: Vec<_> = flex_pips(m)
        .iter()
        .map(|f| spell::Leg {
            kind: spell::leg::FLEX_PIP,
            n: f.pack(),
            filter: gx_prog::filter::Filter::ANY,
        })
        .collect();
    if legs.len() > crate::layout::MAX_FLEX {
        return Err("engine:flex pip in ability cost".into());
    }
    Ok(legs)
}

/// The equip or fortify ability (CR 702.6a, 702.67a): sorcery speed, one
/// target of `host` types its controller controls, attach the source. With
/// `not_self` the source is not a legal target (fortify's).
fn attach_row(
    m: &gx_ir::cost::ManaCost,
    host: u16,
    not_self: bool,
    st: &Subtypes,
) -> Result<AbilityRow, Refusal> {
    // CR 107.4e, 107.4f, 602.2b: each symbol is announced, as any ability's.
    let legs = flex_legs(m)?;
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    let mut target = Target::plain(battlefield | Target::YOURS, host, false);
    // CR 702.6a, 115.4: equip targets a creature its controller controls, and
    // an Equipment that is a creature is one; CR 301.5c stops the attaching at
    // resolution (`ATTACH_TO` refuses it), not the targeting.
    if not_self {
        // CR 701.3b: a Fortification can't be attached to itself.
        target.filter = compile(
            &Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            Site::Other,
            st,
        )?;
    }
    Ok(AbilityRow {
        cost: pips(m),
        mana: spell::mana_bit(true, false, false, false),
        ops: routine::assemble_text("ATTACH_TO ctx.self, r0\nRET")?,
        targets: vec![target],
        regs: 1,
        sorcery: true,
        legs,
        ..AbilityRow::default()
    })
}

/// Compiles an equip ability row (CR 702.6a, 702.6c) for printed or granted equip.
pub(crate) fn equip_row(
    cost: &gx_ir::cost::Cost,
    target: Option<&Filter>,
    once_each_turn: bool,
    st: &Subtypes,
) -> Result<AbilityRow, Refusal> {
    use gx_ir::cost::CostPart;
    use gx_ir::effect::{Body, Effect, Target as IrTarget, TargetKind};
    if cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Mana(m) if m.x > 0))
    {
        return Err("engine:equip variant".into());
    }
    // CR 702.6a: "creature you control" holds beside every limit.
    let mut parts = vec![
        Filter::Type(gx_ir::filter::CardType::Creature),
        Filter::Controller(Relation::You),
    ];
    // Wrong (CR 702.6c): the limit on the target is dropped.
    if let Some(t) = target
        && !crate::toggle::on("equip-limit-ignored")
    {
        parts.push(t.clone());
    }
    let body = Body {
        targets: vec![IrTarget {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::AllOf(parts),
            players: Default::default(),
        }],
        effects: vec![Effect::Attach {
            what: ObjRef::Source,
            to: ObjRef::Target(0),
        }],
        ..Body::default()
    };
    let limits = gx_ir::ability::Limits {
        sorcery: true,
        // Wrong compile (CR 602.5b): it may be activated again this turn.
        once_each_turn: once_each_turn && !crate::toggle::on("equip-again-this-turn"),
        ..Default::default()
    };
    crate::layout::ability_row(cost, &limits, &body, st, 0).map(equip_sort)
}

/// `row` marked as an equip ability (CR 702.6a), for a rule about those abilities.
fn equip_sort(row: AbilityRow) -> AbilityRow {
    AbilityRow {
        sort: gx_prog::spell::ability_sort::EQUIP,
        ..row
    }
}

/// CR 702.6a, 702.6c: equip whose cost has more than mana, or whose target has
/// a limit. It is the row of any activated ability "attach this to target X",
/// at sorcery speed: the cost legs are the ones an activated ability has, the
/// target filter is tested as it is activated and as it resolves (CR 608.2b),
/// and the attaching does nothing when the target is gone, as a creature
/// sacrificed to pay the cost (CR 601.2c, 602.2b). An `{X}` refuses. A cost paid
/// one way of several is a row for each way (`layout::split::ways`).
fn equip_where(
    (cost, target, once): (&gx_ir::cost::Cost, &Filter, bool),
    (c, row): (&Card, &mut Row),
    st: &Subtypes,
) -> Result<(), Refusal> {
    if !subtype(c, "Equipment") {
        return Err("engine:equip variant".into());
    }
    let ways = crate::layout::split::ways(cost, st);
    if once && ways.is_some() {
        return Err("engine:uses of a split ability".into());
    }
    for cost in ways.as_deref().unwrap_or(core::slice::from_ref(cost)) {
        let r = equip_row(cost, Some(target), once, st)?;
        if crate::toggle::on("equip-falls-off-without-the-quality") {
            // Wrong (CR 702.6c): the limit is the attachment's own, tested every
            // time state-based actions are checked.
            row.mech.attach = attach::AURA;
            row.mech.enchant = types::CREATURE;
            row.enchant_filter = r.targets.first().map(|t| t.filter);
            row.targets = r.targets.clone();
        }
        if row.abilities.len() == MAX_ABILITIES {
            return Err("engine:ability count".into());
        }
        row.abilities.push(r);
    }
    Ok(())
}

/// The attachment kind a card's subtypes give it: an Equipment (CR 301.5) or a
/// Fortification (CR 301.6) is one with or without an equip or fortify ability.
/// An Aura's kind comes from its enchant ability ([`Keyword::Enchant`]).
pub(crate) fn attach_kind(c: &Card) -> u8 {
    // Wrong (CR 301.5): only an equip ability makes a card an Equipment.
    let bare = crate::toggle::on("equipment-only-with-an-equip-ability")
        && !c.abilities.iter().any(|a| {
            matches!(
                a,
                Ability::Keyword(
                    Keyword::Equip(_) | Keyword::EquipWhere { .. } | Keyword::Reconfigure(_)
                )
            )
        });
    if subtype(c, "Equipment") && !bare {
        attach::EQUIPMENT
    } else if subtype(c, "Fortification") {
        attach::FORTIFICATION
    } else {
        attach::NONE
    }
}

/// CR 702.83b, 702.25b: each instance of exalted or flanking triggers
/// separately, and one signature bit cannot count two.
fn check_instances(k: &Keyword, bits: u64) -> Result<(), Refusal> {
    if matches!(k, Keyword::Exalted | Keyword::Flanking) && bits & keyword_bit(k.clone()) != 0 {
        return Err("engine:keyword instances".into());
    }
    Ok(())
}

/// CR 702.21a, 702.21b: records a face's printed ward mana cost.
fn ward(m: gx_ir::cost::ManaCost, row: &mut Row) -> Result<(), Refusal> {
    if !m.flex.is_empty() {
        return Err("engine:flex pip in ability cost".into());
    }
    if m.x > 0 {
        return Err("engine:ward cost".into());
    }
    // CR 702.21b: each ward triggers; the face holds one cost.
    if row.mech.ward.is_some() || row.mech.ward_life != 0 {
        return Err("engine:ward twice".into());
    }
    row.mech.ward = Some(pips(&m));
    Ok(())
}

/// CR 702.21a, 119.4: records a face's printed "ward - pay N life".
fn ward_life(n: u8, row: &mut Row) -> Result<(), Refusal> {
    // The ward code holds N in its low byte: 1..=15 (0 is the "no life ward"
    // sentinel; 15 is the compact form's generic room).
    if !(1..=15).contains(&n) {
        return Err("engine:ward life".into());
    }
    // CR 702.21b: each ward triggers; the face holds one cost.
    if row.mech.ward.is_some() || row.mech.ward_life != 0 {
        return Err("engine:ward twice".into());
    }
    row.mech.ward_life = n;
    Ok(())
}

/// One life for each point of what a ward's trigger reads (CR 119.4).
const fn leg_of_power() -> gx_prog::spell::Leg {
    gx_prog::spell::Leg {
        kind: gx_prog::spell_legs::LIFE_VALUE,
        n: 1,
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// CR 702.37a, 702.37b, 702.168a: records a face's printed morph, megamorph or
/// disguise turn-face-up cost: mana in `Mech::morph`, flex/X/non-mana parts in
/// `Row::morph_legs` (`Program::morph_flex`, at most eight legs).
fn morph_cost(
    cost: &gx_ir::cost::Cost,
    disguise: bool,
    megamorph: bool,
    row: &mut Row,
    st: &Subtypes,
) -> Result<(), Refusal> {
    use gx_ir::cost::{CostPart, ManaCost};
    use gx_prog::{part, spell::leg};
    if row.mech.morph.is_some() || cost.parts.is_empty() {
        return Err("engine:morph variant".into());
    }
    let mut mana = None;
    let mut legs = Vec::new();
    for p in &cost.parts {
        match p {
            CostPart::Mana(m) if mana.is_none() => {
                mana = Some(*m);
                legs.extend(flex_legs(m)?);
                if m.x > 0 {
                    legs.push(gx_prog::spell::Leg {
                        kind: leg::X_MANA,
                        n: u16::from(m.x),
                        filter: gx_prog::filter::Filter::ANY,
                    });
                }
            }
            _ => {
                let l = crate::routine::pay_leg(p, st)?;
                if !matches!(
                    l.kind,
                    leg::LIFE
                        | leg::DISCARD
                        | leg::SACRIFICE
                        | leg::SACRIFICE_OTHER
                        | leg::MOVE
                        | part::REVEAL
                ) || l.n == 0
                    || l.filter.reads_x()
                {
                    return Err("engine:morph variant".into());
                }
                legs.push(l);
            }
        }
    }
    if legs.len() > 8 {
        return Err("engine:morph variant".into());
    }
    row.morph_legs = legs;
    row.mech.morph = Some((pips(&mana.unwrap_or(ManaCost::default())), disguise));
    row.mech.megamorph = megamorph;
    Ok(())
}

/// CR 702.21a: records a face's printed ward cost of other parts than mana or life
/// alone: the mana in `Mech::ward`, each other part a leg the payment asks its
/// payer for (`crate::routine::pay_leg`, as "unless they discard a card" does).
fn ward_cost(cost: &gx_ir::cost::Cost, row: &mut Row, st: &Subtypes) -> Result<(), Refusal> {
    use gx_ir::arith::Expr;
    use gx_ir::cost::{CostPart, ManaCost};
    use gx_ir::filter::{ObjRef, Prop};
    use gx_ir::value::Value;
    use gx_prog::{spell::leg, spell_legs};
    let mut mana = None;
    let mut legs = Vec::new();
    for part in &cost.parts {
        match part {
            CostPart::Mana(m) | CostPart::Helped { mana: m, .. } if mana.is_none() => {
                mana = Some(*m);
                legs.extend(crate::routine::pay::helpers(part, &cost.parts)?);
            }
            // CR 702.21a, 608.2h: life equal to the power of the permanent, which the trigger reads as
            // it resolves (`gx-core::trigger::keyword`).
            CostPart::PayLife(Value::Expr(e)) if **e == Expr::Of(Prop::Power, ObjRef::Source) => {
                legs.push(leg_of_power());
            }
            _ => {
                let l = crate::routine::pay_leg(part, st)?;
                // A leg over the source or a choice was never played.
                if !matches!(
                    l.kind,
                    leg::LIFE
                        | leg::DISCARD
                        | leg::DISCARD_RANDOM
                        | leg::SACRIFICE
                        | spell_legs::BLIGHT
                        | spell_legs::GET_COUNTERS
                        | spell_legs::COLLECT_EVIDENCE
                ) || l.n == 0
                    || l.filter.reads_x()
                {
                    return Err("engine:ward cost".into());
                }
                legs.push(l);
            }
        }
    }
    ward(mana.unwrap_or(ManaCost::default()), row)?;
    row.ward_legs = legs;
    Ok(())
}

/// Bit 5 of `hexproof_colours`: colourless (CR 702.11d, 105.2c; `gx_view::chars::HEXPROOF_COLOURLESS`).
pub const HEXPROOF_COLOURLESS: u8 = 1 << 5;
/// Bit 6 of `hexproof_colours`: multicoloured (CR 702.11d, 105.2b; `gx_view::chars::HEXPROOF_MULTICOLOURED`).
pub const HEXPROOF_MULTICOLOURED: u8 = 1 << 6;
/// Bit 7 of `hexproof_colours`: monocoloured (CR 702.11d, 105.2a; `gx_view::chars::HEXPROOF_MONOCOLOURED`).
pub const HEXPROOF_MONOCOLOURED: u8 = 1 << 7;

/// Whether `v` is the lowering of "monocoloured" (CR 105.2a): neither
/// multicoloured nor colourless.
fn is_monocoloured(v: &[gx_ir::filter::Filter]) -> bool {
    use gx_ir::filter::Filter as F;
    matches!(
        v,
        [F::Not(a), F::Not(b)]
            if (matches!(a.as_ref(), F::Multicoloured) && matches!(b.as_ref(), F::Colourless))
                || (matches!(a.as_ref(), F::Colourless) && matches!(b.as_ref(), F::Multicoloured))
    )
}

/// The colour and card-type masks of a "hexproof from" quality (CR 702.11d):
/// a colour, a colour-count quality (monocoloured, multicoloured, colourless;
/// CR 105.2a-c), a card type, or a union of them; `None` for any other quality.
pub(crate) fn hexproof_masks(f: &gx_ir::filter::Filter) -> Option<(u8, u16)> {
    use gx_ir::filter::Filter as F;
    match f {
        F::Colour(c) => Some((1 << *c as u8, 0)),
        F::Colourless => Some((HEXPROOF_COLOURLESS, 0)),
        F::Multicoloured => Some((HEXPROOF_MULTICOLOURED, 0)),
        F::AllOf(v) if is_monocoloured(v) => Some((HEXPROOF_MONOCOLOURED, 0)),
        F::Type(t) => Some((0, 1u16 << crate::filter::type_bit(*t))),
        F::AnyOf(v) if !v.is_empty() => v.iter().try_fold((0, 0), |(c, t), x| {
            hexproof_masks(x).map(|(xc, xt)| (c | xc, t | xt))
        }),
        _ => None,
    }
}

/// CR 702.11d: "hexproof from [quality]" ORs its quality into the face's
/// masks (each instance is a separate ability, 702.11f); a quality the masks
/// cannot hold refuses by name.
fn hexproof_from(f: &gx_ir::filter::Filter, row: &mut Row) -> Result<(), Refusal> {
    let (c, t) = hexproof_masks(f).ok_or("engine:hexproof quality")?;
    row.mech.hexproof_colours |= c;
    row.mech.hexproof_types |= t;
    Ok(())
}

/// Whether a protection quality's atoms read more than the object and the
/// protected permanent's controller and entry choice (CR 702.16a): the source,
/// an attachment or the event group, which a protection check does not fill.
pub(crate) fn contextual(compiled: &gx_prog::filter::Filter) -> bool {
    compiled
        .atoms
        .iter()
        .take(usize::from(compiled.atoms_n))
        .any(|a| {
            !matches!(
                a.kind,
                atom::POWER
                    | atom::TOUGHNESS
                    | atom::MANA_VALUE
                    | atom::SUBTYPE
                    | atom::TYPE_ANY
                    | atom::COMMANDER
                    | atom::CHOSEN_TYPE
                    | atom::CHOSEN_COLOUR
                    | atom::CHOSEN_PLAYER
                    | atom::CHOSEN_QUALITY
            )
        })
}

/// CR 702.16a, 702.16j: a printed "protection from [quality]" that is not a
/// colour. A quality that matches every object is protection from everything
/// ([`PROTECTED_FROM_EVERYTHING`], tested inline, no filter). Any other
/// quality is compiled onto [`Row::protection_filters`] with bit 6 set; one
/// whose atoms read the ability's source, attachment or event group refuses,
/// because every protection check fills only the protected permanent's
/// controller and its entry choice (`FilterCx::controller`, `chosen_*`). One
/// whose atoms read the entry choice sets bit 7 as well
/// ([`PROTECTED_BY_CHOSEN`]), so a check reads the choice before it tests. A
/// face past [`MAX_PROTECTION_FILTERS`] refuses.
fn protection_from(f: &gx_ir::filter::Filter, row: &mut Row, st: &Subtypes) -> Result<(), Refusal> {
    let compiled = compile_with(f, Site::Other, st, fills::CHOICE)?;
    if compiled == gx_prog::filter::Filter::ANY {
        row.mech.protection |= PROTECTED_FROM_EVERYTHING;
        return Ok(());
    }
    if contextual(&compiled)
        || compiled.reads_chosen_name()
        || row.protection_filters.len() == MAX_PROTECTION_FILTERS
    {
        return Err("engine:protection quality".into());
    }
    row.mech.protection |= PROTECTED_BY_FILTER;
    if compiled.reads_chosen() {
        row.mech.protection |= PROTECTED_BY_CHOSEN;
    }
    row.protection_filters.push(compiled);
    Ok(())
}

/// `Keyword::Enchant(h)` (CR 702.5a, 303.4a): the Aura's attachment, what it
/// may enchant and its spell's one target. Moved out of [`keyword`]
/// unchanged (clippy's `too_many_lines`).
fn enchant(
    h: &gx_ir::keyword::Hosts,
    c: &Card,
    row: &mut Row,
    st: &Subtypes,
) -> Result<(), Refusal> {
    if !subtype(c, "Aura") || !row.targets.is_empty() {
        return Err("engine:enchant filter".into());
    }
    row.mech.attach = attach::AURA;
    // Compile toggle (CR 303.4): wrong, an Aura's enchant keyword drops its
    // host type restriction and accepts any permanent.
    let types = if crate::toggle::on("aura-enchant-any-permanent") {
        0
    } else {
        h.types
    };
    row.mech.enchant = types;
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    let mut t = Target::plain(battlefield, types, false);
    // CR 702.5a, 303.4a: the enchant ability restricts the Aura
    // spell's target, and what the Aura may enchant (704.5m).
    if let Some(r) = h.controller {
        row.mech.enchant_controller = match r {
            Relation::You => spell::enchant::YOU,
            Relation::Opponent => spell::enchant::OPPONENT,
            Relation::TargetPlayer(_)
            | Relation::DefendingPlayerOfSource
            | Relation::EventSubject
            | Relation::NamedOpponent
            | Relation::OpponentSeat(_)
            | Relation::EnchantedPlayer
            | Relation::ChosenPlayer
            | Relation::ControllerOf(_)
            | Relation::DefendingPlayerOf(_)
            | Relation::Bound(_) => {
                return Err("engine:enchant filter".into());
            }
        };
        t.filter = compile(&Filter::Controller(r), Site::SpellTarget, st)?;
    }
    row.targets = vec![t];
    Ok(())
}

/// `Keyword::EnchantPlayer(r)` (CR 702.5d, 303.4a): the Aura's one spell target
/// is a player (an opponent of its controller for "enchant opponent"), and it
/// may be attached only to one (`ENCHANT_PLAYER`, which the state-based check
/// and the attach op read, 704.5m).
fn enchant_player(r: Option<Relation>, c: &Card, row: &mut Row) -> Result<(), Refusal> {
    if !subtype(c, "Aura") || !row.targets.is_empty() {
        return Err("engine:enchant filter".into());
    }
    let (code, opponents) = match r {
        None => (spell::enchant::ANY, false),
        Some(Relation::Opponent) => (spell::enchant::OPPONENT, true),
        Some(_) => return Err("engine:enchant filter".into()),
    };
    row.mech.attach = attach::AURA;
    row.mech.enchant = attach::ENCHANT_PLAYER;
    row.mech.enchant_controller = code;
    // Compile toggle (CR 303.4a): wrong, "enchant opponent" may target its
    // own controller.
    let types = if opponents && !crate::toggle::on("enchant-opponent-targets-self") {
        Target::OPPONENTS
    } else {
        0
    };
    row.targets = vec![Target::plain(0, types, true)];
    Ok(())
}

/// `Keyword::EnchantWhere(f)` of an Equipment that can be attached only to some creatures (CR 301.5): the same
/// filter without a target. Its equip ability may target another creature, and does nothing then (CR 701.3b).
///
/// `Keyword::EnchantWhere(f)` (CR 702.5a, 303.4a): one compiled filter is the
/// Aura spell's target and what the Aura may stay attached to (704.5m, 303.4f),
/// served by `Program::enchant_filter`. A filter that reads more than the host
/// object (the Aura's source or attachment, a chosen value, a printed ability)
/// refuses: the attachment test fills only the host's entry and the Aura's
/// controller.
fn enchant_where(
    f: &gx_ir::filter::Filter,
    c: &Card,
    row: &mut Row,
    st: &Subtypes,
) -> Result<(), Refusal> {
    let refused = || Refusal::from("engine:enchant filter");
    let equipment = subtype(c, "Equipment");
    if subtype(c, "Aura") == equipment || !row.targets.is_empty() || row.enchant_filter.is_some() {
        return Err(refused());
    }
    let compiled = compile(f, Site::SpellTarget, st)?;
    if compiled.reads_chosen()
        || compiled.reads_printed()
        || compiled.reads_attached()
        || compiled.reads_source_card()
        || compiled.reads_protector()
        || compiled.reads_mark()
        || compiled
            .atoms
            .iter()
            .take(usize::from(compiled.atoms_n))
            .any(|a| a.kind == atom::SOURCE)
    {
        return Err(refused());
    }
    row.enchant_filter = Some(compiled);
    if equipment {
        return Ok(());
    }
    row.mech.attach = attach::AURA;
    let mut t = Target::plain(1u8 << zone_code(Zone::Battlefield), 0, false);
    t.filter = compiled;
    row.targets = vec![t];
    Ok(())
}

/// CR 702.145a: daybound or nightbound `b` ([`gx_prog::enter::bound`]) on the
/// face's entry row, which the day and night rules read
/// (`gx_core::control::daynight`). A face carries one of the two.
fn day_night(b: u8, row: &mut Row) -> Result<(), Refusal> {
    use gx_prog::enter::bound::KEYWORDS;
    if row.enter.bound & KEYWORDS != 0 && row.enter.bound & KEYWORDS != b {
        return Err("engine:daybound both".into());
    }
    row.enter.bound |= b;
    Ok(())
}

/// CR 702.179a: Start your engines! as a 0-part static row checked by SBAs.
fn start_your_engines(row: &mut Row) -> Result<(), Refusal> {
    if crate::toggle::on("start-engines-not-compiled") {
        return Ok(());
    }
    if row.statics.len() == crate::statics::MAX_STATICS {
        return Err("engine:static count".into());
    }
    row.statics.push(crate::statics::StaticRow {
        cond: crate::statics::cond::START_YOUR_ENGINES,
        ..Default::default()
    });
    Ok(())
}

/// Landwalk of the byte `m` (CR 702.14a): one quality beside basic land types fits a face.
fn landwalk(m: u8, row: &mut Row) -> Result<(), Refusal> {
    let (cur, new) = (row.mech.landwalk >> 5, m >> 5);
    if m == 0 || cur != 0 && new != 0 && cur != new {
        return Err("engine:landwalk variant".into());
    }
    row.mech.landwalk |= m;
    Ok(())
}

/// Applies one keyword of card `c` to its row: the bit, then what the
/// parameterised ones expand into. `st` numbers the subtypes a filter names
/// (CR 205.3).
pub fn keyword(k: Keyword, c: &Card, row: &mut Row, st: &Subtypes) -> Result<(), Refusal> {
    check_instances(&k, row.keywords)?;
    row.keywords |= keyword_bit(k.clone());
    let ability = match &k {
        Keyword::Protection(m) => {
            row.mech.protection |= *m;
            return Ok(());
        }
        Keyword::ProtectionFrom(f) => return protection_from(f, row, st),
        // CR 702.16n: only an Aura's grant says it.
        // CR 702.16a: a printed one would read who controls it at each check.
        Keyword::ProtectionKeeps(..) | Keyword::ProtectionOutsideIdentity => {
            return Err("engine:protection quality".into());
        }
        Keyword::Landwalk(m) => return landwalk(*m, row),
        Keyword::Devoid => {
            row.colours = 0;
            return Ok(());
        }
        Keyword::TrampleOverPlaneswalkers => {
            row.keywords |= kw::TRAMPLE;
            row.mech.trample_over_planeswalkers = true;
            return Ok(());
        }
        Keyword::Toxic(n) => {
            row.mech.toxic = row.mech.toxic.saturating_add(*n);
            return Ok(());
        }
        Keyword::Enchant(h) => return enchant(h, c, row, st),
        Keyword::EnchantPlayer(r) => return enchant_player(*r, c, row),
        Keyword::Equip(m) if subtype(c, "Equipment") => {
            equip_sort(attach_row(m, types::CREATURE, false, st)?)
        }
        Keyword::Fortify(m) if subtype(c, "Fortification") => {
            row.mech.attach = attach::FORTIFICATION;
            attach_row(m, types::LAND, true, st)?
        }
        Keyword::Equip(_) => return Err("engine:equip variant".into()),
        Keyword::EquipWhere {
            cost,
            target,
            once_each_turn,
        } => return equip_where((cost, target, *once_each_turn), (c, row), st),
        Keyword::Fortify(_) => return Err("engine:fortify variant".into()),
        Keyword::Morph(cost) | Keyword::Megamorph(cost) | Keyword::Disguise(cost) => {
            return morph_cost(
                cost,
                matches!(k, Keyword::Disguise(_)),
                matches!(k, Keyword::Megamorph(_)),
                row,
                st,
            );
        }
        Keyword::Ward(m) => return ward(*m, row),
        Keyword::WardLife(n) => return ward_life(*n, row),
        Keyword::WardCost(x) => return ward_cost(x, row, st),
        // CR 702.174a: the spell may promise a gift at 601.2b.
        Keyword::Gift => {
            row.gift = true;
            return Ok(());
        }
        // Seam 12-04 (SEAM-LOW-1, D-FILT-1): built by their lanes.
        // CR 702.155a: the engine asks for the chapter as the Saga enters.
        Keyword::ReadAhead => {
            row.read_ahead = true;
            return Ok(());
        }
        Keyword::Fuse => return Err("engine:fuse".into()),
        Keyword::Aftermath => return Err("engine:aftermath".into()),
        // CR 702.145a: the face's entry row names the keyword.
        Keyword::Daybound => return day_night(gx_prog::enter::bound::DAY, row),
        Keyword::Nightbound => return day_night(gx_prog::enter::bound::NIGHT, row),
        Keyword::Foretell(m) => return foretell::keyword(m, row),
        Keyword::Plot(m) => return plot::keyword(m, row),
        Keyword::Mutate(m) => return crate::bestow::mutate(m, c, row),
        Keyword::Unearth(_) => return Err("engine:unearth".into()),
        Keyword::Encore(_) | Keyword::EncoreCost(_) => return Err("engine:encore".into()),
        // CR 702.52a: a graveyard-listed optional draw replacement.
        Keyword::Dredge(n) => return dredge::keyword(*n, row),
        // CR 702.47a: one splice casting record the cast path reads.
        Keyword::Splice { onto, cost } => return splice::keyword(onto, cost, st, row),
        Keyword::Madness(m) => return crate::cycling::madness::keyword(m, row),
        Keyword::Miracle(m) => return crate::cycling::madness::miracle(m, row),
        Keyword::Suspend(n, m) => return suspend::keyword(*n, m, row),
        Keyword::Bestow(m) => return crate::bestow::keyword(m, c, row),
        Keyword::EnchantWhere(f) => return enchant_where(f, c, row, st),
        // M1P-0b (seam M1P): the keywords lane builds the first three (no compile
        // stub of its own); myriad belongs to the combat lane.
        Keyword::HexproofFrom(f) => return hexproof_from(f, row),
        // CR 702.105a, 702.105b: one trigger row per instance.
        Keyword::Dethrone => return dethrone::keyword(row, st),
        // CR 702.86a, 702.86b: one attack trigger row per instance.
        Keyword::Annihilator(n) => return annihilator::keyword(*n, row),
        // CR 702.179a: 0-part static row checked by SBAs to set speed 0 -> 1.
        Keyword::StartYourEngines => return start_your_engines(row),
        Keyword::Myriad => return myriad::keyword(row),
        Keyword::Rebound => return rebound(c, row),
        // CR 702.151a, 702.151b: two abilities and a type-loss static row.
        Keyword::Reconfigure(m) => return reconfigure::keyword(m, c, row, st),
        _ => return Ok(()),
    };
    if row.abilities.len() == MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    row.abilities.push(ability);
    Ok(())
}
