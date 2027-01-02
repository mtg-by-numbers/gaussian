//! The colours of the mana symbols in a card's abilities (CR 903.4), for
//! [`super::identity`], and a printed mana cost's colours and mana value
//! (CR 202.2d, 202.3f, 202.3g).

use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{CostPart, FlexList, FlexPip, ManaCost};
use gx_ir::effect::Body;
use gx_ir::keyword::Keyword;

use super::cost_colours;

/// The WUBRG bits of a mana cost: its coloured pips and every colour of its
/// hybrid and Phyrexian symbols (CR 202.2d).
pub(super) fn cost_mask(m: &ManaCost) -> u8 {
    if crate::toggle::on("hybrid-symbols-give-no-colour") {
        return ManaCost {
            flex: FlexList::EMPTY,
            ..*m
        }
        .colour_mask();
    }
    m.colour_mask()
}

/// A printed mana cost's mana value, X as 0: each hybrid symbol is its
/// largest component (CR 202.3f) and each Phyrexian symbol is 1 (CR 202.3g).
pub(super) fn mana_value(m: ManaCost) -> u8 {
    let of = |f: fn(&FlexPip) -> bool| u8::try_from(m.flex.iter().filter(f).count()).unwrap_or(0);
    if crate::toggle::on("hybrid-mana-value-smallest") {
        return m
            .value()
            .saturating_sub(of(|p| matches!(p, FlexPip::TwoGeneric(_))));
    }
    if crate::toggle::on("phyrexian-mana-value-zero") {
        return m.value().saturating_sub(of(|p| {
            !matches!(p, FlexPip::Hybrid(..) | FlexPip::TwoGeneric(_))
        }));
    }
    m.value()
}

/// The colours of a face, its multicoloured bit and [`gx_prog::cda::COLOURS_BY_ABILITY`]: those the card sets for
/// itself, else its colour indicator's, else its cost's (CR 604.3, 204.2, 202.2).
pub(super) fn of_face(c: &gx_ir::card::Card) -> u8 {
    let indicator = c.abilities.iter().find_map(|a| match a {
        Ability::ColourIndicator(b) => Some(*b & 0x1F),
        _ => None,
    });
    let own = set_by_itself(&c.abilities);
    let mut colours = own
        .or(indicator)
        .unwrap_or_else(|| c.cost.as_ref().map_or(0, cost_colours));
    // Wrong compiles for the rule-wide colour mutants (CR 105.2, 105.2c, 202.2).
    if crate::toggle::on("face-colours-dropped") {
        colours = 0;
    } else if colours == 0 && crate::toggle::on("colourless-is-white") {
        colours = 1;
    }
    if colours.count_ones() > 1 {
        colours |= 1 << 6;
    }
    if own.is_some() {
        colours |= gx_prog::cda::COLOURS_BY_ABILITY;
    }
    colours
}

/// The WUBRG bits a card sets as its own colours by a characteristic-defining
/// ability (CR 604.3, 105.2), 0 for "is colorless"; `None` with no such ability.
/// It works in every zone and outside the game and nothing earlier in layer 5
/// can override it (613.1e, 613.3), so its colours are the face's own.
pub(crate) fn set_by_itself(abilities: &[Ability]) -> Option<u8> {
    // Wrong compile (CR 604.3): the ability is dropped, the cost's colours stay.
    if crate::toggle::on("card-set-colours-dropped") {
        return None;
    }
    abilities.iter().find_map(|a| match a {
        Ability::Static(s) => card_colours(s),
        _ => None,
    })
}

/// [`set_by_itself`] of one static ability.
pub(crate) fn card_colours(s: &gx_ir::statics::StaticAbility) -> Option<u8> {
    use gx_ir::cda::{CdaChange, Mode};
    match (&s.scope, s.changes.as_slice(), &s.cond) {
        (gx_ir::statics::Scope::This, [gx_ir::change::Change::Cda(x)], None) if x.cda => {
            match &x.change {
                CdaChange::Colors {
                    mode: Mode::Set,
                    colours,
                } => Some(crate::cda::colour_mask(colours)),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn parts_colours(parts: &[CostPart]) -> u8 {
    parts
        .iter()
        .filter_map(|p| match p {
            CostPart::Mana(m)
            | CostPart::ManaCounted { mana: m, .. }
            | CostPart::Helped { mana: m, .. } => Some(cost_colours(m)),
            // CR 903.4: the symbols of every cost in a choice of costs.
            CostPart::OneOf(costs) => {
                Some(costs.iter().fold(0, |id, c| id | parts_colours(&c.parts)))
            }
            _ => None,
        })
        .fold(0, |a, b| a | b)
}

/// Whether a triggered ability is the lowering of extort (CR 702.101a): a cast
/// trigger whose first effect is one payment of {W/B}. No card prints that
/// trigger outside extort's reminder text.
fn is_extort(event: &gx_ir::ability::TriggerEvent, body: &Body) -> bool {
    use gx_ir::effect::Effect as E;
    matches!(event, gx_ir::ability::TriggerEvent::Cast { .. })
        && matches!(body.effects.first(), Some(E::Pay(p))
            if matches!(p.cost.parts.as_slice(), [CostPart::Mana(m)]
                if m.value() == 1 && m.flex.len() == 1 && m.colour_mask() == 0b101))
}

/// The colours of the mana symbols in an ability's cost and inline pays (CR 903.4).
pub(super) fn ability_colours(a: &Ability) -> u8 {
    fn pay(b: &Body) -> u8 {
        crate::walk::all(&b.effects).iter().fold(0, |id, e| {
            let extra = match e {
                gx_ir::effect::Effect::Pay(p) => parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::PayMust(p) => parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::PayPerCounter(p, _) => parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::PayBy(p) => parts_colours(&p.pay.cost.parts),
                gx_ir::effect::Effect::ModalPick(p) => cost_colours(&p.surcharge),
                gx_ir::effect::Effect::ModalWeighted(w) => w
                    .costs
                    .iter()
                    .fold(cost_colours(&w.pick.surcharge), |m, c| m | cost_colours(c)),
                gx_ir::effect::Effect::Continuous(x) => granted_colours(&x.changes),
                // CR 903.4: the text of a trigger this ability makes is the card's.
                gx_ir::effect::Effect::DelayedTrigger(d) => pay(&d.body),
                gx_ir::effect::Effect::Reflexive { body, .. } => pay(body),
                _ => 0,
            };
            id | extra | effect_mana_spent_colours(e)
        })
    }
    match a {
        Ability::Activated { cost, body, .. } => parts_colours(&cost.parts) | pay(body),
        // CR 903.4c: extort's symbol is reminder text, so the lowering's payment
        // adds no colour to the identity.
        Ability::Triggered { event, body } if is_extort(event, body) => 0,
        Ability::Spell(body) | Ability::Triggered { body, .. } => pay(body),
        // CR 903.4: the coloured symbols a cost change prints count.
        Ability::CostMod(m) => m
            .pips
            .iter()
            .filter_map(|(c, _)| *c)
            .filter(|c| (*c as u8) < 5)
            .fold(0, |b, c| b | 1u8 << (c as u8)),
        Ability::Enter(e) => {
            let mut bits = e.copy.as_ref().map_or(0, |c| copied_colours(&c.except));
            for (_, v) in &e.counters {
                bits |= value_mana_spent_colours(v);
            }
            if let Some(c) = &e.tapped_if {
                bits |= cond_mana_spent_colours(c);
            }
            bits
        }
        Ability::Keyword(
            Keyword::Equip(m)
            | Keyword::Fortify(m)
            | Keyword::Ward(m)
            | Keyword::Mutate(m)
            | Keyword::Unearth(m)
            | Keyword::Encore(m)
            | Keyword::Foretell(m)
            | Keyword::Plot(m)
            | Keyword::Madness(m)
            | Keyword::Miracle(m)
            | Keyword::Suspend(_, m),
        ) => cost_colours(m),
        // CR 903.4: the mana symbols of an equip, ward or morph cost with more than mana.
        Ability::Keyword(Keyword::EquipWhere { cost, .. }) => parts_colours(&cost.parts),
        Ability::Keyword(
            Keyword::WardCost(cost)
            | Keyword::Morph(cost)
            | Keyword::Megamorph(cost)
            | Keyword::Disguise(cost),
        ) => parts_colours(&cost.parts),
        Ability::Scoped(x) => ability_colours(&x.ability),
        Ability::Casting(x) => casting_colours(x),
        Ability::Prototype { cost, .. } => cost_colours(cost),
        // CR 204.2, 903.4: a colour indicator's colours count.
        Ability::ColourIndicator(bits) => *bits & 0x1F,
        // CR 903.4: the colours the card sets for itself count.
        Ability::Static(s) => match card_colours(s) {
            Some(_) if crate::toggle::on("card-set-colours-outside-identity") => 0,
            Some(bits) => bits,
            None => granted_colours(&s.changes),
        },
        _ => 0,
    }
}

/// The colours of single-colour mana-spent symbols in an effect (CR 903.4:
/// "if {U} was spent to cast this spell").
fn effect_mana_spent_colours(e: &gx_ir::effect::Effect) -> u8 {
    use gx_ir::effect::Effect as E;
    match e {
        E::If { cond, .. } | E::Intervening(cond) => cond_mana_spent_colours(cond),
        E::Damage { amount, .. }
        | E::DamageFrom { amount, .. }
        | E::DamageExcess { amount, .. }
        | E::GainLife(_, amount)
        | E::LoseLife(_, amount)
        | E::Draw(_, amount)
        | E::Mill(_, amount)
        | E::BindValue(_, amount)
        | E::AddCounters { count: amount, .. }
        | E::Repeat(amount, _)
        | E::Again(Some(amount))
        | E::RemoveCounters(_, _, amount) => value_mana_spent_colours(amount),
        E::Discard(d) => match &**d {
            gx_ir::discard::Discard::Cards { count: n, .. }
            | gx_ir::discard::Discard::AllBut { keep: n, .. } => value_mana_spent_colours(n),
            gx_ir::discard::Discard::ChosenFromShown { shown, count, .. } => {
                value_mana_spent_colours(count) | shown.as_ref().map_or(0, value_mana_spent_colours)
            }
            _ => 0,
        },
        E::CreateTokens(t) => value_mana_spent_colours(&t.count),
        E::CreateTokensSized(t, (p, n)) => {
            value_mana_spent_colours(&t.count)
                | value_mana_spent_colours(p)
                | value_mana_spent_colours(n)
        }
        E::CreateTokenCopies(t) => value_mana_spent_colours(&t.count) | copied_colours(&t.except),
        E::CreateTokenCopiesEach(t) => copied_colours(&t.except),
        E::CopySpell(t) => copied_colours(&t.except),
        E::Continuous(x) => x.changes.iter().fold(0, |b, c| match c {
            gx_ir::change::Change::PumpExpr { power, toughness } => {
                b | value_mana_spent_colours(power) | value_mana_spent_colours(toughness)
            }
            gx_ir::change::Change::SetBasePtExpr { power, toughness } => power
                .iter()
                .chain(toughness)
                .fold(b, |b, v| b | value_mana_spent_colours(v)),
            gx_ir::change::Change::CopyOf(_, except) => b | copied_colours(except),
            _ => b,
        }),
        _ => 0,
    }
}

fn cond_mana_spent_colours(c: &gx_ir::flow::Cond) -> u8 {
    use gx_ir::flow::Cond as C;
    match c {
        C::Compare(a, _, b) => value_mana_spent_colours(a) | value_mana_spent_colours(b),
        C::Not(x) | C::OnEvent(x) => cond_mana_spent_colours(x),
        C::All(v) | C::Any(v) => v.iter().fold(0, |b, x| b | cond_mana_spent_colours(x)),
        _ => 0,
    }
}

fn value_mana_spent_colours(v: &gx_ir::value::Value) -> u8 {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value as V;
    match v {
        V::When(c, n) => cond_mana_spent_colours(c) | value_mana_spent_colours(n),
        V::Expr(e) => match &**e {
            Expr::ManaSpent(_, mask) if mask & !0x1F == 0 && (mask & 0x1F).count_ones() == 1 => {
                mask & 0x1F
            }
            Expr::Mul(a, b)
            | Expr::Add(a, b)
            | Expr::Sub(a, b)
            | Expr::Div(a, b, _)
            | Expr::Max(a, b)
            | Expr::Min(a, b)
            | Expr::Pow(a, b) => value_mana_spent_colours(a) | value_mana_spent_colours(b),
            _ => 0,
        },
        _ => 0,
    }
}

/// The colours of the mana symbols in the abilities an exception gives a copy (CR 903.4).
fn copied_colours(e: &gx_ir::tokens::CopyExcept) -> u8 {
    e.add_abilities
        .iter()
        .fold(0, |id, a| id | ability_colours(a))
}

/// The colours of the mana symbols in the abilities `changes` grant (CR
/// 903.4: a granted ability's text is the granting card's rules text).
fn granted_colours(changes: &[gx_ir::change::Change]) -> u8 {
    changes.iter().fold(0, |id, c| match c {
        gx_ir::change::Change::GrantAbility(a) => id | ability_colours(a),
        gx_ir::change::Change::CostInstead {
            cost: gx_ir::change::GivenCost::Parts(c),
            ..
        }
        | gx_ir::change::Change::CastCost {
            cost: gx_ir::change::GivenCost::Parts(c),
            ..
        }
        | gx_ir::change::Change::CostInstead {
            cost: gx_ir::change::GivenCost::Keyword(_, c),
            ..
        } => id | parts_colours(&c.parts),
        _ => id,
    })
}

/// The colours of a way to cast's mana symbols (CR 903.4).
fn casting_colours(c: &Casting) -> u8 {
    match c {
        Casting::Flashback(FlashCost::Mana(m))
        | Casting::ReduceSelf(m)
        | Casting::ReducePerOpponent(m)
        | Casting::AdditionalMana(m)
        | Casting::Kicker(m)
        | Casting::Multikicker(m)
        | Casting::FlashFor(m)
        | Casting::Overload(m)
        | Casting::Cleave(m) => m
            .iter()
            .filter_map(|(c, _)| c.filter(|m| (*m as u8) < 5))
            .fold(0, |b, m| b | 1 << (m as u8)),
        Casting::Flashback(FlashCost::Cost(c)) => parts_colours(&c.parts),
        Casting::Flashback(FlashCost::Printed)
        | Casting::Affinity(_)
        | Casting::AffinitySubtype(_)
        | Casting::ReduceByPower(_)
        | Casting::ReduceByCount(_)
        | Casting::ReduceByValue(_)
        | Casting::Convoke
        | Casting::Improvise
        | Casting::Delve
        | Casting::OnlyAfterTurn(_)
        | Casting::OnlyWhenAttacked
        | Casting::OnlyCombatWindow(_)
        | Casting::OnlyIf(_)
        | Casting::Noted(_)
        | Casting::YardMutate
        | Casting::YardAlt
        | Casting::DashRider
        | Casting::BlitzRider
        | Casting::BuybackRider
        | Casting::WarpRider
        | Casting::SneakRider
        | Casting::FlashUntilCleanup
        | Casting::FlashWith(_)
        | Casting::XAtMostToughness
        | Casting::AltKeyword(_)
        | Casting::Retrace
        | Casting::JumpStart
        | Casting::MayhemLand => 0,
        // CR 903.4: the alternative cost's mana symbols count, as they do
        // in the other cast costs above (the Bringer cycle's five colours).
        Casting::AlternativeCost(c)
        | Casting::KickerCost(c)
        | Casting::OptionalOr(c, _)
        | Casting::OptionalEach(c, _)
        | Casting::AdditionalCost(c)
        | Casting::Entwine(c)
        | Casting::Escape(c)
        | Casting::YardCost(c)
        | Casting::OwnFrom(_, c)
        | Casting::BeamMeUp(c)
        | Casting::Mayhem(c)
        | Casting::Disturb(c)
        | Casting::MoreThanMeetsTheEye(c)
        | Casting::Harmonize(c)
        | Casting::PerTarget { cost: c, .. } => parts_colours(&c.parts),
        // M1P-13b: a condition on a way to cast adds no symbol.
        Casting::If(_, inner) => casting_colours(inner),
    }
}

/// Whether ability `a` is the intrinsic mana ability of one of the basic
/// land types in `lands` (CR 305.6): `{T}` for one mana of that type's
/// colour, which is reminder text and gives no identity (CR 903.4c).
pub(super) fn intrinsic(a: &Ability, lands: u8) -> bool {
    if crate::toggle::on("reminder-mana-ability-counts") {
        return false;
    }
    use gx_ir::effect::Effect;
    let Ability::Activated { cost, body, .. } = a else {
        return false;
    };
    match body.effects.as_slice() {
        [Effect::AddMana(v)] if cost.parts == [CostPart::Tap] => match v.as_slice() {
            [(m, 1)] => (*m as u8) < 5 && lands & 1 << (*m as u8) != 0,
            _ => false,
        },
        _ => false,
    }
}
