//! `gx-front::lower::dedup`: ability pushing and redundant-keyword
//! deduplication (CR 702.9b, 702.21a, 113.2c).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, ability, anyof, mech, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::{AltCost, Casting};
use gx_ir::effect::{Body, Effect};
use gx_ir::keyword::Keyword;

/// Whether a second equal instance of keyword `k` is redundant and dropped
/// (CR 702.9b and the like). Not for ward, flanking, exalted, annihilator,
/// dethrone or myriad, whose every instance triggers (CR 702.21a, 702.25b,
/// 702.83b, 702.86b, 702.105b, 702.116b, 113.2c), nor toxic, whose instances
/// add up (CR 702.164b). Exhaustive on purpose (no catch-all): a new keyword
/// must be placed in one arm or the other.
fn keyword_redundant(k: &Keyword) -> bool {
    match k {
        Keyword::Myriad => crate::toggle::on("second-myriad-dropped"),
        #[rustfmt::skip]
        Keyword::Annihilator(_)
        | Keyword::Dethrone
        | Keyword::Exalted
        | Keyword::Flanking
        | Keyword::Toxic(_)
        | Keyword::Ward(_) | Keyword::WardLife(_) | Keyword::WardCost(_)
        | Keyword::Dredge(_)
        | Keyword::Splice { .. } => false,
        #[rustfmt::skip]
        Keyword::Flying
        | Keyword::Reach
        | Keyword::FirstStrike
        | Keyword::DoubleStrike
        | Keyword::Deathtouch
        | Keyword::Lifelink
        | Keyword::Trample
        | Keyword::Vigilance
        | Keyword::Haste
        | Keyword::Menace
        | Keyword::Defender
        | Keyword::Indestructible
        | Keyword::Infect
        | Keyword::Wither
        | Keyword::Fear
        | Keyword::Intimidate
        | Keyword::Shadow
        | Keyword::Horsemanship
        | Keyword::Skulk
        | Keyword::Decayed
        | Keyword::VentureOnlyByName
        | Keyword::Flash
        | Keyword::Hexproof
        | Keyword::Shroud
        | Keyword::Protection(_)
        | Keyword::Landwalk(_)
        | Keyword::Enchant(_) | Keyword::EnchantWhere(_) | Keyword::EnchantPlayer(_)
        | Keyword::Equip(_)
        | Keyword::Fortify(_)
        | Keyword::Devoid
        | Keyword::TrampleOverPlaneswalkers
        | Keyword::Morph(_)
        | Keyword::Disguise(_)
        | Keyword::Gift
        | Keyword::ProtectionFrom(_) | Keyword::ProtectionKeeps(..) | Keyword::ProtectionOutsideIdentity
        | Keyword::ReadAhead
        | Keyword::Fuse
        | Keyword::Aftermath
        | Keyword::Daybound
        | Keyword::Nightbound
        | Keyword::Mutate(_)
        | Keyword::Unearth(_)
        | Keyword::HexproofFrom(_)
        | Keyword::Changeling
        | Keyword::Partner
        | Keyword::PartnerText(_)
        | Keyword::PartnerWith(_)
        | Keyword::ChooseBackground
        | Keyword::DoctorsCompanion
        | Keyword::Madness(_) | Keyword::Miracle(_)
        | Keyword::Rebound
        | Keyword::Suspend(..)
        | Keyword::Bestow(_)
        | Keyword::Foretell(_)
        | Keyword::Plot(_)
        | Keyword::Phasing
        | Keyword::SplitSecond
        | Keyword::Megamorph(_)
        | Keyword::StartYourEngines
        | Keyword::Encore(_) | Keyword::EncoreCost(_)
        | Keyword::Kicker
        | Keyword::Prowess
        | Keyword::Cascade
        | Keyword::CumulativeUpkeep
        | Keyword::Reconfigure(_)
        | Keyword::EquipWhere { .. } | Keyword::Word(_)
        | Keyword::Banding => true,
    }
}

/// The abilities one printed ability `a` lowers to when it is one of the
/// families that split it, `None` otherwise: a replacement on several events
/// (CR 614.1, 614.6), several statics under one condition (CR 611.3a), several rules about players, a
/// counter band (CR 722.2), a partner ability at deck construction
/// (CR 702.124a).
fn split(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    super::lanes::core_word::anchored_split(a)
        .or_else(|| super::lanes::exert::split(a))
        .or_else(|| super::replace::abilities(a))
        .or_else(|| super::statics::conditional_list(a))
        .or_else(|| super::casting::when::flash_while(a))
        .or_else(|| super::statics::protection_from_colours(a))
        .or_else(|| super::player_rule::apart(a))
        .or_else(|| super::yard_cast::with_entry(a))
        .or_else(|| super::stages::abilities(a))
        .or_else(|| super::cmdr::deck_abilities(a))
        .or_else(|| mech::kw2::impending::abilities(a))
}

/// Lowers one printed ability `a` and appends it to `card.abilities`,
/// rejecting spell abilities on permanents, duplicate spell abilities, and
/// dropping redundant equal keyword instances.
pub(crate) fn push_printed(card: &mut Card, one_shot: bool, a: &Value) -> Result<(), Refusal> {
    push_ability(card, one_shot, a)?;
    // The marker of a printed kicker, prowess, cascade or cumulative upkeep,
    // after the abilities it expands to (CR 702.33a, 702.108a, 702.85a,
    // 702.24a). Each instance has its own expansion; the marker is one.
    if let Some(m) = printed_marker(a).map(Ability::Keyword)
        && !card.abilities.contains(&m)
    {
        card.abilities.push(m);
    }
    // The keyword of the alternative cost just pushed (CR 118.9); one with a rider has its name
    // from that.
    if let Some(k) = mechanic_name(a).and_then(mech::alt_cost)
        && k != AltCost::Sneak
    {
        card.abilities
            .push(Ability::Casting(Box::new(Casting::AltKeyword(k))));
    }
    Ok(())
}

/// The name of a printed mechanic ability `a`.
fn mechanic_name(a: &Value) -> Option<&str> {
    use super::{args, kind};
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Mechanic")).then(|| args(a).get("mechanic").and_then(Value::str))?
}

/// The marker keyword of a printed or given ability `a` that the IR carries as an
/// expansion with no keyword of its own, or `None`: only the printed word
/// has the keyword, never an equal ability printed without it (CR 702.108b).
pub(super) fn printed_marker(a: &Value) -> Option<Keyword> {
    use super::{args, kind};
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    let name = match kind(a)? {
        "Keyword" => kind(super::ability::keyword_node(x))?,
        "Mechanic" => x.get("mechanic").and_then(Value::str)?,
        "CostBranch" => x.get("keyword").and_then(Value::str)?,
        "CounterStages" if !super::null(x.get("level_up")) => "LevelUp",
        _ => return None,
    };
    if let Some(w) = super::family_filter::word(name) {
        return Some(Keyword::Word(w));
    }
    Some(match (kind(a)?, name) {
        ("Keyword", "Prowess") => Keyword::Prowess,
        ("Mechanic", "Cascade") => Keyword::Cascade,
        ("Mechanic", "CumulativeUpkeep") => Keyword::CumulativeUpkeep,
        ("Mechanic", "Kicker" | "Multikicker") | ("CostBranch", "Kicker") => Keyword::Kicker,
        // Wrong lowering: any optional additional cost is a kicker (CR 702.33d).
        ("CostBranch", "AdditionalCost") if crate::toggle::on("optional-cost-is-a-kicker") => {
            Keyword::Kicker
        }
        _ => return None,
    })
}

/// Adds a spell's later paragraph `more`, printed as `said`, to its text so far (CR 608.2c: the instructions are
/// followed in the order written). One that has targets beside another's, a choice of its own beyond them, or words
/// about what was done before refuses `shape:two spell abilities`.
fn one_text(text: &mut Body, more: &Body, said: &Value) -> Result<(), Refusal> {
    let has = |k: &str| super::players::took::has_kind(said, k);
    let earlier = ["Selected", "Transition", "Result", "Affected", "Created"];
    let plain = Body {
        targets: more.targets.clone(),
        effects: more.effects.clone(),
        ..Body::default()
    };
    // The places of a modal text are its modes'.
    let modes = !matches!(&text.effects[..], [Effect::If { .. }]);
    let places = !more.targets.is_empty() && (modes || !text.targets.is_empty());
    if plain != *more || places || earlier.into_iter().any(has) {
        return Err(shape("two spell abilities"));
    }
    text.targets.extend(more.targets.iter().cloned());
    // Wrong lowerings (scenario mutants): the later paragraph is left out, or comes first.
    if crate::toggle::on("later-paragraph-lost") {
        return Ok(());
    }
    let at = match crate::toggle::on("later-paragraph-first") {
        true => 0,
        false => text.effects.len(),
    };
    text.effects.splice(at..at, more.effects.iter().cloned());
    Ok(())
}

fn push_ability(card: &mut Card, one_shot: bool, a: &Value) -> Result<(), Refusal> {
    // A Saga's chapters, one triggered ability each (CR 715.2).
    if let Some(r) = super::saga::push(card, one_shot, a) {
        return r;
    }
    // A family that splits one printed ability into several (CR 603.2).
    if let Some(abs) = super::gift::abilities(a, one_shot) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    if let Some(abs) = super::kicker_branch::abilities(a, one_shot, &card.abilities) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Bushido: two triggers of one printed ability (CR 702.45a); casualty: an
    // optional sacrifice cost and a cast trigger (CR 702.153a); conspire: a tap
    // cost of the face's colours and the same trigger (CR 702.78a).
    if let Some(abs) = mech::kw3::cost_and_triggers(a, card.cost.as_ref()) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Cascade or storm given to spells (CR 702.85a, 702.85c); a once-a-turn play and its "when you do" (CR 603.12).
    let given = mech::kw3::cast_grant::given(a);
    if let Some(abs) = given.or_else(|| super::player_rule::permit::when_you_do(a)) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Graft: entry counters and an enters trigger (CR 702.58a); sunburst: entry
    // counters of a kind the face's types decide (CR 702.44a).
    if let Some(abs) = mech::kw3::graft_or_sunburst(a, &card.types) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Evoke: an alternative cost and an enters trigger (CR 702.74a).
    if let Some(abs) = mech::kw2::evoke::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Dash and blitz: an alternative cost and its rider (CR 702.109a, 702.152a).
    if let Some(abs) = mech::kw2::dash::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Buyback: an optional additional cost and its rider (CR 702.27a).
    if let Some(abs) = mech::kw2::buyback::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Squad: an optional repeatable cost and an enters trigger that makes
    // token copies (CR 702.157a).
    if let Some(abs) = mech::kw2::squad::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Offspring: an optional cost and an enters trigger that makes a 1/1 token
    // copy (CR 702.175a).
    if let Some(abs) = mech::kw2::offspring::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    // Modular: entry counters and a dies trigger (CR 702.43a).
    if let Some(abs) = mech::kw3::kw4::modular::abilities(a) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    if let Some(abs) = anyof::abilities(a).or_else(|| split(a)) {
        card.abilities.extend(abs?);
        return Ok(());
    }
    let ab = mech::ability(a).unwrap_or_else(|| ability::ability(a))?;
    match &ab {
        Ability::Spell(_) if !one_shot => return Err(shape("spell ability on a permanent")),
        Ability::Spell(more) => {
            let texts = card.abilities.iter_mut().find_map(|x| match x {
                Ability::Spell(text) => Some(text),
                _ => None,
            });
            if let Some(text) = texts {
                return one_text(text, more, a);
            }
        }
        // CR 702.85c, 702.108b: each cascade or prowess instance triggers
        // separately.
        Ability::Triggered { .. }
            if (crate::toggle::on("cascade-instances-merged")
                || crate::toggle::on("prowess-instances-merged"))
                && card.abilities.contains(&ab) =>
        {
            return Ok(());
        }
        Ability::Keyword(k) if keyword_redundant(k) && card.abilities.contains(&ab) => {
            return Ok(());
        }
        _ => {}
    }
    card.abilities.push(ab);
    Ok(())
}
