//! `gx-compile::player_rule`: rules whose subject is a player, as player rules
//! (CR 402.2, 305.2, 601.3e, 702.11c).
//!
//! A static whose subject is a seat is not a layer part: it is one
//! [`PlayerRule`] of the face's [`Row::player_rules`](crate::layout::Row::player_rules),
//! which a program serves through `Program::player_rules` and the readers
//! collect from the battlefield (`gx-core` `control::player_rules`).
//!
//! | Change | Rule | CR | State |
//! |---|---|---|---|
//! | `Rule::NoMaxHandSize` | [`kind::HAND_SIZE`] | 402.2 | built |
//! | `Rule::HandSizeBy(n)` | [`kind::HAND_SIZE`], `n` | 402.2 | built |
//! | `Rule::HandSizeIs(v)` | [`kind::HAND_SIZE_IS`], `n`, or [`kind::HAND_SIZE_LESS`] a count | 402.2, 613.11 | built (0 to 31; a condition too; any other number refuses `engine:hand size number`) |
//! | `Rule::CantSearch`, `Rule::CantBecomeMonarch` | [`kind::CANT_SEARCH`], [`kind::CANT_BECOME_MONARCH`] | 101.2, 701.23a, 726.4 | built (a condition refuses `engine:player rule scope`) |
//! | `Rule::KeepsAtZeroLife` | [`kind::KEEPS_AT_ZERO_LIFE`] | 704.5a, 101.2 | built (a condition refuses `engine:player rule scope`) |
//! | `Rule::CantActivateSome(which, f)` | [`kind::CANT_ACTIVATE`], the sources in the filter | 602.5 | built (during combat too) |
//! | `Rule::LoyaltyMay(l, f)` | [`kind::LOYALTY_GRANT`], `n` a [`loyalty`], the permanents in the filter | 606.3, 702.6a | built (a condition too) |
//! | `Rule::CantBeCaused(act, by, of)` | a row of the can't class ([`crate::replace::cant::caused`]) | 101.2, 614.17 | built (a condition refuses `engine:rule on what is caused`) |
//! | `Rule::CantCrew` | [`kind::CANT_CREW`], the creatures in the filter | 702.122d | built |
//! | `Rule::CantBeamUp` | the same with `n` [`unpaid::BEAM_UP`] | 702.196b | built |
//! | `Rule::CrewsByToughness`, `Rule::SaddlesByToughness` | [`kind::TAPS_AS`], `n` a [`taps_as`], the creatures in the filter | 702.122a, 702.171a | built |
//! | `Rule::CrewBonus(2)`, `Rule::SaddleBonus(2)` | the same with `GREATER` | 702.122a, 702.171a, 609.4 | built (another number refuses `engine:tap power bonus`) |
//! | `Rule::CantBeAttached(a)` | [`kind::CANT_BE_ATTACHED`] | 301.5, 303.4c | built (of the permanent itself, or of what it is attached to) |
//! | `Rule::CantBeTargeted(f)` | [`kind::CANT_BE_TARGETED`], `f` in a condition row | 115.1, 101.2 | built |
//! | `Rule::DamageFloor(n)` | [`kind::DAMAGE_FLOOR`], `n` | 614.1, 120.3a | built (0 to 31, 0 for damage that takes no life; a condition on the seat too) |
//! | `Rule::UntapLimit(n, f)` | [`kind::UNTAP_LIMIT`], `n`, filter `f` | 502.3 | built (1 to 31; a condition on the source too) |
//! | `Rule::CantPlayLands` | [`kind::CANT_PLAY_LANDS`] | 305.2, 101.2 | built (a condition too) |
//! | `Rule::CantBeCountered`, over spells on the stack | [`kind::CANT_BE_COUNTERED`], the filter the spells; over the whole stack `n` [`NOR_ABILITIES`](gx_prog::player_rule::NOR_ABILITIES) | 101.2, 701.6a | built (a condition refuses `engine:player rule scope`) |
//! | `Rule::DespiteHexproof` | [`kind::TARGETABLE_DESPITE`], the filter the permanents, or `n` [`DESPITE_PLAYERS`] | 609.4 | built (a condition refuses) |
//! | `Rule::DespiteHexproofByAll`, over permanents | the same with `n` [`DESPITE_BY_ALL`] | 609.4 | built (as above) |
//! | `Rule::NoWardTriggers`, over permanents | [`kind::NO_WARD_TRIGGERS`], the filter the permanents | 702.21a | built (as above) |
//! | `Rule::NoLegendRule`, over permanents | [`kind::NO_LEGEND_RULE`], the filter the permanents | 704.5j | built (as above) |
//! | `Rule::DamageStays`, of the permanent itself | [`kind::DAMAGE_STAYS`], the filter the permanent | 514.2, 120.6 | built (as above) |
//! | `Rule::PositivePower`, of the permanent itself | [`kind::POSITIVE_POWER`], the filter the permanent | 510.1a | built (as above) |
//! | `Rule::KeepsAtZeroLoyalty`, over permanents | [`kind::KEEPS_AT_ZERO_LOYALTY`], the filter the permanents | 704.5i | built (as above) |
//! | `Rule::ExtraLands(n)` | [`kind::EXTRA_LANDS`], `n` more | 305.2 | built (zero refuses `engine:extra lands`) |
//! | `Change::FlashFor(f)` | [`kind::FLASH_FOR`], filter `f` | 601.3e, 702.8a | built; the filter's own `engine:filter ...` reason passes through |
//! | `Rule::Hexproof` | [`kind::HEXPROOF`] | 702.11c | built |
//! | `Rule::Shroud`, `Rule::PlayerProtection(f)` | [`kind::HEXPROOF`], `n` a [`ward`](gx_prog::player_rule::ward) and `f` the filter | 702.18a, 702.16a | built |
//! | `Rule::MayStayTapped`, of the permanent itself | [`kind::KEEP_TAPPED`] | 502.3 | built (a condition refuses `engine:player rule scope`) |
//! | `Change::RetainMana(c)` | [`kind::RETAIN_MANA`], `n` the colour's mana type | 500.5, 106.4 | built |
//! | `Rule::ManaBecomes(c)` | [`kind::RETAIN_MANA`], `n` the mana type over [`retain::BECOMES`] | 500.5, 106.4, 614.1a | built |
//! | `Rule::ManaCostsLife` | [`kind::RETAIN_MANA`], `n` [`retain::COSTS_LIFE`] | 106.4, 119.3 | built |
//! | `Rule::RevealFirstDraw` | [`kind::REVEAL_FIRST_DRAW`], `n` the bits of [`first_draw`] | 121.2, 701.20a | built (a condition refuses `engine:player rule scope`) |
//! | `Rule::AttacksWithOne { you }` | [`kind::ATTACKS_WITH_ONE`], `n` 1 if `you` | 508.1d | built (a condition refuses `engine:player rule scope`) |
//! | `Change::BoastCostLess { generic, each }` | [`kind::REDUCE_BOAST`] or [`kind::REDUCE_BOAST_EACH`] (the filter counts), `n` the generic mana | 702.142a, 601.2f, 118.7a | built |
//! | `PlayFromTop`, `CastFromHandFree`, `PlayFromGraveyardPerType` | the play permissions of [`crate::routine::m1p::permit`] | 601.3, 118.9 | built |
//! | `Change::PlayRevealed { hand, alone }`, for you, your opponents or every player | [`kind::SHOWN`], `n` the players and the cards | 401.5, 402.3, 701.20 | built; any other player set refuses `engine:revealed players` |
//! | `Change::LookFaceDown` | [`kind::SHOWN`], `n` `FACE_DOWN` with `ALONE` | 708.5 | built |
//! | `Change::LookExiled` | [`kind::SHOWN`], `n` `EXILED` with `ALONE`, the cards as a permission to play them has them | 406.3, 607.2a | built |
//! | [`Repl::CantCast`](gx_ir::ability::Repl::CantCast) | [`kind::CANT_CAST`], `n` the players it binds, the filter the spells | 101.2, 601.3 | built ([`ban`]); any other player set refuses `engine:cast ban players` |
//!
//! But for a cast ban and revealed cards the subject must be the source's controller ("you"): the reader walks the
//! permanents a seat controls, so a rule for another seat or for every seat
//! has no home and refuses as `engine:player rule scope`. A player rule under
//! an object scope refuses there too (`engine:player rule scope`).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::filter::{Refusal, Site, Subtypes};
use gx_ir::change::Change;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::rule::{Loyalty, Rule};
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::filter::needs;
use gx_prog::player_rule::{
    DESPITE_BY_ALL, DESPITE_PLAYERS, MAX_PER_FACE, NOR_ABILITIES, unpaid, unusable,
};
use gx_prog::player_rule::{
    PlayerRule, first_draw, from_exile, gate, kind, loyalty, plots, retain, taps_as, ward, whom,
};

/// The rule of kind `kind` with the number `n`, about every object or none.
const fn of_kind(kind: u8, n: u8) -> PlayerRule {
    PlayerRule {
        kind,
        n,
        ..PlayerRule::NONE
    }
}

/// What goes with a spell cast by the permission beside it: what its permanent enters with (CR 614.1c, 614.1d), and
/// that it has a cost ([`gx_prog::player_rule::names_cost`]).
fn enters_rule(c: &Change) -> PlayerRule {
    use gx_prog::player_rule::enters;
    if matches!(c, Change::CastCost { .. }) {
        return of_kind(kind::PLAY_LIMITED_ENTERS, enters::COST);
    }
    let Change::CastEnters {
        tapped,
        finality,
        plus,
        exiled,
        heard,
        flash,
    } = c
    else {
        return PlayerRule::NONE;
    };
    let bit = |on: bool, b: u8| if on { b } else { 0 };
    of_kind(
        kind::PLAY_LIMITED_ENTERS,
        bit(*tapped, enters::TAPPED)
            | bit(*finality, enters::FINALITY)
            | bit(*plus, enters::CREATURE_PLUS)
            | bit(*exiled, enters::INTO_EXILE)
            | bit(*heard, enters::HEARD)
            | bit(*flash, enters::FLASH),
    )
}

/// The rule `x` that changes what happens to the player: what their unspent mana becomes (CR 500.5, 106.4),
/// what radiation does (CR 122.1i), how much they see as they surveil (CR 701.25b), whether the first card
/// they draw is revealed (CR 121.2), whether they have to attack with a creature (CR 508.1d),
/// how often they vote (CR 701.38d), what they can't do (CR 101.2).
fn changed(x: &Rule) -> Result<PlayerRule, Refusal> {
    Ok(match x {
        Rule::ManaBecomes(Some(c)) => of_kind(kind::RETAIN_MANA, retain::BECOMES + *c as u8),
        Rule::ManaCostsLife => of_kind(kind::RETAIN_MANA, retain::COSTS_LIFE),
        // The type after the five colours: colourless.
        Rule::ManaBecomes(_) => of_kind(kind::RETAIN_MANA, retain::BECOMES + 5),
        Rule::SurveilMore(n) => of_kind(kind::SURVEIL_MORE, *n),
        Rule::RevealFirstDraw { own_turn, may } => of_kind(
            kind::REVEAL_FIRST_DRAW,
            (u8::from(*own_turn) * first_draw::OWN_TURN) | (u8::from(*may) * first_draw::MAY),
        ),
        Rule::AttacksWithOne { you } => of_kind(kind::ATTACKS_WITH_ONE, u8::from(*you)),
        Rule::AdditionalVote(may) => of_kind(kind::ADDITIONAL_VOTE, u8::from(*may)),
        Rule::CantSearch => of_kind(kind::CANT_SEARCH, 0),
        Rule::SearchTop(n) => of_kind(kind::SEARCH_TOP, *n),
        Rule::CantBecomeMonarch => of_kind(kind::CANT_BECOME_MONARCH, 0),
        _ => of_kind(kind::RADIATION_GAINS, 0),
    })
}

/// The top card of the library has plot, or with a filter may be plotted when it passes (CR 702.170a).
fn plots_top(f: Option<&gx_ir::filter::Filter>, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let Some(f) = f else {
        return Ok(of_kind(kind::PLOTS_TOP, plots::HAS));
    };
    Ok(PlayerRule {
        filter: crate::filter::compile(f, Site::Other, st)?,
        ..of_kind(kind::PLOTS_TOP, plots::MAY)
    })
}

/// The player rule a seat rule or a flash grant compiles to (CR 402.2, 305.2,
/// 601.3e, 702.11c).
fn one(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    Ok(match c {
        Change::Rule(x) => match &**x {
            Rule::NoMaxHandSize if crate::toggle::on("no-max-hand-grants-nothing") => {
                PlayerRule::NONE
            }
            Rule::NoMaxHandSize => of_kind(kind::HAND_SIZE, 0),
            Rule::HandSizeBy(n) => of_kind(kind::HAND_SIZE, *n as u8),
            Rule::HandSizeIs(v) => hand_size(v)?,
            Rule::DespiteHexproof => of_kind(kind::TARGETABLE_DESPITE, DESPITE_PLAYERS),
            Rule::KeepsAtZeroLife => of_kind(kind::KEEPS_AT_ZERO_LIFE, 0),
            Rule::ManaBecomes(_)
            | Rule::ManaCostsLife
            | Rule::RadiationGainsLife
            | Rule::SurveilMore(1..)
            | Rule::RevealFirstDraw { .. }
            | Rule::AttacksWithOne { .. }
            | Rule::AdditionalVote(_)
            | Rule::CantSearch
            | Rule::SearchTop(_)
            | Rule::CantBecomeMonarch => changed(x)?,
            Rule::PlotsTop(f) => plots_top(f.as_ref(), st)?,
            // The amount shares its byte with the condition (`gate`).
            Rule::DamageFloor(n) if *n < 32 => of_kind(kind::DAMAGE_FLOOR, *n),
            Rule::UntapLimit(n, f) if (1..32).contains(n) => PlayerRule {
                kind: kind::UNTAP_LIMIT,
                n: *n,
                filter: crate::filter::compile(f, Site::Other, st)?,
            },
            Rule::CantPlayLands => of_kind(kind::CANT_PLAY_LANDS, 0),
            Rule::CantPlayLandsFromHand => of_kind(kind::CANT_PLAY_LANDS, 1),
            // CR 509.1a: over the attacking player alone ([`row`]).
            Rule::DecidesBlocks => of_kind(kind::DECIDES_BLOCKS, 0),
            Rule::CantActivateSome(which, of) => unusable_rule(*which, of, st)?,
            Rule::LoyaltyMay(may, of) => loyalty_grant(*may, of, st)?,
            // The bits over the count hold the condition (`gate`): a count that reaches them refuses.
            Rule::ExtraLands(n) if *n > 0 && gx_prog::player_rule::gate::plain(*n) == *n => {
                of_kind(kind::EXTRA_LANDS, *n)
            }
            // Zero more lands is no rule: the compile refuses rather than
            // serve a row the reader would count.
            Rule::ExtraLands(_) => return Err("engine:extra lands".to_owned()),
            Rule::Hexproof => of_kind(kind::HEXPROOF, ward::HEXPROOF),
            Rule::Shroud => of_kind(kind::HEXPROOF, ward::SHROUD),
            Rule::PlayerProtection(f) => PlayerRule {
                filter: crate::filter::compile(f, Site::Other, st)?,
                ..of_kind(kind::HEXPROOF, ward::PROTECTION)
            },
            Rule::UntapEachOtherStep => of_kind(kind::UNTAP_OTHERS, 0),
            Rule::MayStayTapped => of_kind(kind::KEEP_TAPPED, 0),
            _ => return Err("engine:player rule scope".to_owned()),
        },
        Change::FlashFor(f) => PlayerRule {
            kind: kind::FLASH_FOR,
            n: 0,
            filter: crate::filter::refuse_face_down_spell(crate::filter::compile(
                f,
                Site::Other,
                st,
            )?)?,
        },
        // CR 500.5, 106.4: the mana type is the colour's pip order (W U B R G).
        Change::RetainMana(c) => of_kind(kind::RETAIN_MANA, *c as u8),
        // CR 702.142a, 601.2f, 118.7a: boast abilities cost generic mana less.
        Change::BoastCostLess { generic, each } => {
            if *generic == 0 {
                return Err("engine:boast reduction amount".to_owned());
            }
            match each {
                None => of_kind(kind::REDUCE_BOAST, *generic),
                Some(f) => PlayerRule {
                    kind: kind::REDUCE_BOAST_EACH,
                    n: *generic,
                    filter: crate::filter::compile(f, Site::Other, st)?,
                },
            }
        }
        Change::PlayRevealed { .. } | Change::LookFaceDown => shown_rule(c, whom::CONTROLLER),
        Change::LookExiled(cards) => PlayerRule {
            kind: kind::SHOWN,
            n: gx_prog::player_rule::shown::EXILED | gx_prog::player_rule::shown::ALONE,
            filter: crate::routine::m1p::permit::exiled(cards, st)?,
        },
        Change::CastEnters { .. } | Change::CastCost { .. } => enters_rule(c),
        // CR 601.3: the three play permissions (M1P-4).
        c if crate::routine::m1p::permit::is_permit(c) => crate::routine::m1p::permit::rule(c, st)?,
        _ => return Err("engine:player rule scope".to_owned()),
    })
}

/// When, or how many times more, the seat may activate the abilities of the permanents `of` names (CR 606.3).
fn loyalty_grant(
    may: Loyalty,
    of: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<PlayerRule, Refusal> {
    let filter = crate::filter::compile_with(of, Site::Other, st, crate::filter::fills::UNUSABLE)?;
    Ok(PlayerRule {
        kind: match may {
            Loyalty::AsThoughHaste => kind::ACTIVATES_HASTY | whom::EACH,
            _ => kind::LOYALTY_GRANT,
        },
        n: match may {
            Loyalty::AsThoughHaste => 0,
            Loyalty::AnyTime => loyalty::ANY_TIME,
            Loyalty::Twice => loyalty::TWICE,
            Loyalty::EquipAnyTime => loyalty::EQUIP_ANY_TIME,
            Loyalty::PowerUpAgain => loyalty::POWER_UP_AGAIN,
            Loyalty::ExhaustUnused => loyalty::EXHAUST_UNUSED,
        },
        filter,
    })
}

/// Whether `s` is a rule of the seat although its subject is an object: [`untap_others`], or
/// "you may choose not to untap this" ([`Rule::MayStayTapped`]), which the untap step asks the
/// permanent's controller (CR 502.3).
pub fn of_the_seat(s: &StaticAbility) -> bool {
    untap_others(s) || stays_tapped(s) || over(s).is_some() || guards(s)
}

/// The kind of a rule about objects that the engine asks where it would matter, and those objects:
/// spells that can't be countered (CR 701.6a), permanents the legend rule passes over (CR 704.5j), the one
/// permanent whose damage stays (CR 514.2) or that assigns damage as with a positive power (CR 510.1a), planeswalkers
/// that stay with loyalty 0 (CR 704.5i).
fn over(s: &StaticAbility) -> Option<(u8, &gx_ir::filter::Filter)> {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
    const ITSELF: &Filter = &Filter::SameObject(ObjRef::Source);
    if let ([Change::Rule(r)], IrScope::This) = (s.changes.as_slice(), &s.scope) {
        return match **r {
            Rule::DamageStays => Some((kind::DAMAGE_STAYS, ITSELF)),
            Rule::PositivePower => Some((kind::POSITIVE_POWER, ITSELF)),
            _ => None,
        };
    }
    let (
        [Change::Rule(r)],
        IrScope::Objects(ObjSet::Zone {
            zone,
            players: None,
            filter,
        }),
    ) = (s.changes.as_slice(), &s.scope)
    else {
        return None;
    };
    match (&**r, zone) {
        (Rule::CantBeCountered | Rule::CantBeCounteredBySpells(_), Zone::Stack) => {
            Some((kind::CANT_BE_COUNTERED, filter))
        }
        (Rule::NoLegendRule, Zone::Battlefield) => Some((kind::NO_LEGEND_RULE, filter)),
        (Rule::KeepsAtZeroLoyalty, Zone::Battlefield) => {
            Some((kind::KEEPS_AT_ZERO_LOYALTY, filter))
        }
        (Rule::DespiteHexproof | Rule::DespiteHexproofByAll, Zone::Battlefield) => {
            Some((kind::TARGETABLE_DESPITE, filter))
        }
        (Rule::NoWardTriggers, Zone::Battlefield) => Some((kind::NO_WARD_TRIGGERS, filter)),
        _ => None,
    }
}

/// Colour mask of `Rule::CantBeCounteredBySpells(m)` on `s`, if present.
fn by_spell_colours(s: &StaticAbility) -> Option<u8> {
    match s.changes.as_slice() {
        [Change::Rule(r)] => match **r {
            Rule::CantBeCounteredBySpells(m) => Some(m),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the rule of `s` is of every player's spells and abilities (CR 609.4).
fn by_all(s: &StaticAbility) -> bool {
    matches!(s.changes.as_slice(), [Change::Rule(r)] if **r == Rule::DespiteHexproofByAll)
}

/// Whether `c`, said of objects, is a rule the engine asks of an object: what can't target it (CR 115.1)
/// which of its abilities can't be activated (CR 602.5), that it can't crew (CR 702.122d) or does so with
/// its toughness or a greater power (CR 702.122a), or what can't be attached to it (CR 303.4c).
pub(crate) const fn is_guard(c: &Change) -> bool {
    matches!(c, Change::Rule(r) if matches!(**r, Rule::CantBeTargeted(_)
            | Rule::CantActivateSome(..)
            | Rule::CantCrew
            | Rule::CantBeamUp
            | Rule::CrewsByToughness
            | Rule::SaddlesByToughness
            | Rule::StationsByToughness
            | Rule::CrewBonus(_)
            | Rule::SaddleBonus(_)
            | Rule::CantBeAttached(_)))
}

/// Whether `s` says only such rules of its objects.
fn guards(s: &StaticAbility) -> bool {
    !matches!(s.scope, IrScope::Players(_))
        && !s.changes.is_empty()
        && s.changes.iter().all(is_guard)
}

/// The rule that no attachment `a` can be on what `scope` names (CR 101.2, 301.5, 303.4c): the check of an
/// attachment asks its host and what is attached to it, so any other scope refuses.
fn attached_rule(a: gx_ir::rule::Attachment, scope: &IrScope) -> Result<PlayerRule, Refusal> {
    use gx_ir::rule::Attachment;
    use gx_prog::player_rule::attached;
    let what = match a {
        Attachment::Aura => attached::AURA,
        Attachment::Equipment => attached::EQUIPMENT,
    };
    let of = match scope {
        IrScope::This => 0,
        IrScope::Attached => attached::OF_HOST,
        _ => return Err("engine:player rule scope".to_owned()),
    };
    Ok(PlayerRule {
        kind: kind::CANT_BE_ATTACHED | whom::EACH,
        n: what | of,
        filter: gx_prog::filter::Filter::ANY,
    })
}

/// The rule that `which` abilities of the sources `of` can't be activated (CR 101.2, 602.5).
fn unusable_rule(
    which: gx_ir::rule::Activated,
    of: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<PlayerRule, Refusal> {
    use gx_ir::rule::Activated;
    let which = match which {
        // A payment asks the flag that [`whole`] makes, no rule.
        Activated::Every => return Err("engine:activation ban of mana abilities".to_owned()),
        Activated::NotMana => unusable::NOT_MANA,
        Activated::Loyalty => unusable::LOYALTY,
        Activated::Cycling => unusable::CYCLING,
        Activated::NotManaOrLoyalty => unusable::NOT_MANA_OR_LOYALTY,
        Activated::PowerUp => unusable::POWER_UP,
    };
    Ok(PlayerRule {
        kind: kind::CANT_ACTIVATE,
        n: unusable::pack(which),
        filter: crate::filter::compile_with(of, Site::Other, st, crate::filter::fills::UNUSABLE)?,
    })
}

/// "Your opponents can't activate abilities of creatures", mana abilities too (CR 602.5, 605.1a, 109.2): the mana
/// abilities of each such permanent of an opponent can't be activated, by the one player who could, which a payment
/// asks of every source; and the opponents can't activate the other abilities of any such permanent. The two
/// statics that say so, or `None` for a static with another subject or other changes.
pub(crate) fn whole(s: &StaticAbility) -> Option<[StaticAbility; 2]> {
    use gx_ir::filter::{Filter, Relation};
    use gx_ir::rule::Activated;
    let IrScope::Players(PlayerSet::Opponents(PlayerRef::You)) = &s.scope else {
        return None;
    };
    let [Change::Rule(r)] = s.changes.as_slice() else {
        return None;
    };
    let Rule::CantActivateSome(Activated::Every, of) = &**r else {
        return None;
    };
    let with = |scope: IrScope, r: Rule| StaticAbility {
        scope,
        changes: vec![Change::Rule(Box::new(r))],
        ..s.clone()
    };
    let theirs = Filter::AllOf(vec![of.clone(), Filter::Controller(Relation::Opponent)]);
    let all = IrScope::Objects(gx_ir::filter::ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: theirs,
    });
    // Wrong compile (scenario mutant): mana abilities can be activated all the same.
    let theirs = match crate::toggle::on("whole-ban-spares-mana-abilities") {
        true => Rule::IgnoreDefender,
        false => Rule::CantMakeMana,
    };
    Some([
        with(all, theirs),
        with(
            s.scope.clone(),
            Rule::CantActivateSome(
                Activated::NotMana,
                Filter::AllOf(vec![Filter::Permanent, of.clone()]),
            ),
        ),
    ])
}

/// `f`, of a spell or ability on the stack, as a filter of the spell or of the ability's source (CR
/// 113.7): that is the object the engine tests.
pub(crate) fn of_source(f: &gx_ir::filter::Filter) -> Result<gx_ir::filter::Filter, Refusal> {
    use gx_ir::filter::Filter;
    Ok(match f {
        Filter::AbilityOf(x) => {
            Filter::AllOf(vec![Filter::Not(Box::new(Filter::Spell)), (**x).clone()])
        }
        Filter::AllOf(fs) => Filter::AllOf(fs.iter().map(of_source).collect::<Result<_, _>>()?),
        Filter::AnyOf(fs) => Filter::AnyOf(fs.iter().map(of_source).collect::<Result<_, _>>()?),
        // "Not from such a source" would also be said of every spell.
        Filter::Not(x) if matches!(**x, Filter::AbilityOf(_)) => {
            return Err("engine:target ban source".to_owned());
        }
        f => f.clone(),
    })
}

/// The kind and number of a rule of what a creature tapped to crew or saddle counts as (CR 702.122a,
/// 702.122d, 702.171a); `None` for any other rule. What it is said of, "crews Vehicles" and "saddles
/// Mounts", stands in `rows`, the face's condition rows ([`taps_as::host`]).
fn tapped_as(
    r: &Rule,
    st: &Subtypes,
    rows: &mut Vec<(gx_prog::spell::Cond, u16)>,
) -> Result<Option<(u8, u8)>, Refusal> {
    use gx_prog::spell::{Cond, cond};
    let (kind, n) = match r {
        Rule::CantCrew => (kind::CANT_CREW, unpaid::CREW),
        Rule::CantBeamUp => (kind::CANT_CREW, unpaid::BEAM_UP),
        Rule::CrewsByToughness => (kind::TAPS_AS, taps_as::CREW),
        Rule::SaddlesByToughness => (kind::TAPS_AS, taps_as::SADDLE),
        Rule::StationsByToughness => (kind::TAPS_AS, taps_as::STATION),
        Rule::CrewBonus(2) => (kind::TAPS_AS, taps_as::CREW | taps_as::GREATER),
        Rule::SaddleBonus(2) => (kind::TAPS_AS, taps_as::SADDLE | taps_as::GREATER),
        Rule::CrewBonus(_) | Rule::SaddleBonus(_) => {
            return Err("engine:tap power bonus".to_owned());
        }
        _ => return Ok(None),
    };
    if kind != kind::TAPS_AS || n & (taps_as::CREW | taps_as::SADDLE) == taps_as::STATION {
        return Ok(Some((kind, n)));
    }
    let at = u8::try_from(rows.len())
        .ok()
        .filter(|at| u16::from(*at) < taps_as::HOSTS)
        .ok_or("engine:conditional replacement rows")?;
    let host = if n & taps_as::CREW != 0 {
        "Vehicle"
    } else {
        "Mount"
    };
    let by = Cond {
        kind: cond::SOURCE,
        filter: crate::filter::compile(
            &gx_ir::filter::Filter::Subtype(host.into()),
            Site::Other,
            st,
        )?,
        ..Cond::NONE
    };
    rows.push((by, crate::replace::filter::YOU));
    Ok(Some((kind, n | at << 3)))
}

/// Compiles the rules of [`guards`] into `face`: [`PlayerRule::filter`] is the objects, and what may
/// not target them stands in `repl_conds` ([`gx_prog::player_rule::guard`]).
fn guard_rules(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
    use gx_prog::player_rule::guard;
    use gx_prog::spell::{Cond, cond};
    if s.cond.is_some() {
        return Err("engine:player rule scope".to_owned());
    }
    let (objects, zone) = match &s.scope {
        IrScope::This => (Filter::SameObject(ObjRef::Source), 0),
        IrScope::Attached => (Filter::SameObject(ObjRef::AttachedToSource), 0),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => (filter.clone(), 0),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Graveyard,
            players: None | Some(PlayerSet::All),
            filter: Filter::Any | Filter::Card,
        }) => (Filter::Any, guard::GRAVEYARDS),
        _ => return Err("engine:player rule scope".to_owned()),
    };
    let filter =
        crate::filter::compile_with(&objects, Site::Other, st, crate::filter::fills::GUARD)?;
    for c in &s.changes {
        let Change::Rule(r) = c else { continue };
        if face.player_rules.len() >= MAX_PER_FACE {
            return Err("engine:player rules".to_owned());
        }
        if zone == 0
            && let Some((kind, n)) = tapped_as(r, st, &mut face.repl_conds)?
        {
            face.player_rules.push(PlayerRule {
                kind: kind | whom::EACH,
                n,
                filter,
            });
            continue;
        }
        let by = match &**r {
            Rule::CantBeTargeted(by) => by,
            Rule::CantBeAttached(a) => {
                face.player_rules.push(attached_rule(*a, &s.scope)?);
                continue;
            }
            // CR 109.2: said of permanents, so of no card in another zone.
            Rule::CantActivateSome(which, of) if zone == 0 => {
                let of = Filter::AllOf(vec![Filter::Permanent, objects.clone(), of.clone()]);
                let r = unusable_rule(*which, &of, st)?;
                face.player_rules.push(PlayerRule {
                    kind: r.kind | whom::EACH,
                    ..r
                });
                continue;
            }
            _ => return Err("engine:player rule scope".to_owned()),
        };
        let n = u8::try_from(face.repl_conds.len())
            .ok()
            .filter(|n| n & guard::GRAVEYARDS == 0)
            .ok_or("engine:conditional replacement rows")?;
        let by = Cond {
            kind: cond::SOURCE,
            filter: crate::filter::compile(&of_source(by)?, Site::Other, st)?,
            ..Cond::NONE
        };
        face.repl_conds.push((by, crate::replace::filter::YOU));
        face.player_rules.push(PlayerRule {
            kind: kind::CANT_BE_TARGETED | whom::EACH,
            n: n | zone,
            filter,
        });
    }
    Ok(())
}

fn stays_tapped(s: &StaticAbility) -> bool {
    s.scope == IrScope::This
        && matches!(s.changes.as_slice(), [Change::Rule(r)] if **r == Rule::MayStayTapped)
}

/// Whether `s` is "untap these during each other player's untap step" (CR 502.3), said of the
/// permanent itself or of permanents its controller controls ([`untapped_by`]): a rule of the
/// seat rather than of the layer walk.
pub fn untap_others(s: &StaticAbility) -> bool {
    untapped_by(s).is_some()
}

/// Which permanents of its controller a static of [`untap_others`] untaps; the controller is the
/// seat whose rule it is, so the filter does not ask for it.
fn untapped_by(s: &StaticAbility) -> Option<gx_ir::filter::Filter> {
    use gx_ir::filter::{Filter, ObjRef, ObjSet, Relation, Zone};
    let [Change::Rule(r)] = s.changes.as_slice() else {
        return None;
    };
    if **r != Rule::UntapEachOtherStep {
        return None;
    }
    let f = match &s.scope {
        IrScope::This => return Some(Filter::SameObject(ObjRef::Source)),
        IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        }) => filter,
        _ => return None,
    };
    let mut parts = Vec::new();
    conjuncts(f, &mut parts);
    let yours = &Filter::Controller(Relation::You);
    let all = parts.len();
    parts.retain(|p| *p != yours);
    (parts.len() < all).then(|| Filter::AllOf(parts.into_iter().cloned().collect()))
}

/// The conjuncts of `f`, nested `AllOf`s flattened and the plain permanent test left out.
fn conjuncts<'a>(f: &'a gx_ir::filter::Filter, out: &mut Vec<&'a gx_ir::filter::Filter>) {
    match f {
        gx_ir::filter::Filter::AllOf(xs) => xs.iter().for_each(|x| conjuncts(x, out)),
        gx_ir::filter::Filter::Permanent => {}
        x => out.push(x),
    }
}

/// Compiles a static ability whose subject is a seat into `row`: a game-end
/// prohibition is a replacement row ([`crate::replace::game_end`], CR 101.2,
/// 104.3a, 104.2b), so is "can't gain life" or "can't draw cards"
/// ([`crate::replace::cant::seat_event`], CR 119.7, 121.3), and everything else a player rule.
pub fn seat_static(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    if !crate::replace::game_end(s, &mut face.repl)?
        && !crate::replace::cant::seat_event(s, &mut face.repl)?
    {
        if crate::replace::cant::caused(s, st, face)? {
            return Ok(());
        }
        if guards(s) {
            return guard_rules(s, st, face);
        }
        if of_the_seat(s) {
            return untap_rule(s, st, face);
        }
        crate::routine::m1p::permit::given_costs(&s.changes, st, &mut face.casting)?;
        if s.cond.is_some() {
            return permit_while(s, st, face);
        }
        if let Some(c) = first_each_turn(s, st, face)? {
            face.repl_conds.push((c, crate::replace::filter::YOU));
            return Ok(());
        }
        row(s, st, &mut face.player_rules)?;
        // The count that is taken away stands in the condition ([`counts`]), and there is none.
        if (face.player_rules.iter())
            .any(|r| r.what() == kind::HAND_SIZE_LESS && gate::of(r).is_none())
        {
            return Err(HAND_SIZE_NUMBER.to_owned());
        }
    }
    Ok(())
}

/// "You may cast the first creature spell you cast each turn as though it had flash" (CR 601.3e, 601.2i),
/// compiled into `face`: the rule for each such spell while its controller has cast none this turn, whether
/// or not the permanent was there. The condition it holds under counts in the watches of the face's cost
/// modifiers, which count the same. `None` for any other static.
fn first_each_turn(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<Option<gx_prog::spell::Cond>, Refusal> {
    use gx_ir::filter::Filter;
    let ([Change::FlashFor(f)], IrScope::Players(PlayerSet::One(PlayerRef::You))) =
        (s.changes.as_slice(), &s.scope)
    else {
        return Ok(None);
    };
    let Filter::NthCast(spells, 1) = &**f else {
        return Ok(None);
    };
    // Wrong compile (scenario mutant): any spell cast before is the first one.
    let counted = match crate::toggle::on("first-flash-counts-every-spell") {
        true => &Filter::Any,
        false => &**spells,
    };
    let of = &mut face.cost_mods.watches;
    let tally = crate::routine::m1p::history::cast_tally(counted, of, st)?;
    let rule = one(&Change::FlashFor(spells.clone()), st)?;
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    face.player_rules.push(PlayerRule {
        n: gate::with(rule.n, face.repl_conds.len())
            .ok_or("engine:conditional replacement rows")?,
        ..rule
    });
    // Wrong compile (scenario mutant): every such spell is the first one.
    let cmp = match crate::toggle::on("first-flash-is-every-spell") {
        true => gx_prog::filter::cmp::GE,
        false => gx_prog::filter::cmp::EQ,
    };
    let none = gx_prog::spell::turn_history(tally, cmp, 0);
    Ok(Some(none))
}

/// Whether the engine asks a condition of the rule `c` makes ([`gx_prog::player_rule::gate::takes`]).
fn takes_condition(c: &Change) -> bool {
    match c {
        Change::Rule(r) => matches!(
            **r,
            Rule::Hexproof
                | Rule::Shroud
                | Rule::PlayerProtection(_)
                | Rule::ExtraLands(_)
                | Rule::DamageFloor(_)
                | Rule::UntapLimit(..)
                | Rule::LoyaltyMay(..)
                | Rule::HandSizeIs(_)
                | Rule::CantPlayLands
                | Rule::CantPlayLandsFromHand
        ),
        Change::FlashFor(_) => true,
        c => crate::routine::m1p::permit::is_permit(c),
    }
}

/// The bit of the bans on activating abilities of `s` that says when they hold ([`unusable`]; CR 102.1, 506.1).
/// During combat no other rule can (`ban_while` refuses it).
fn ban_bit(s: &StaticAbility) -> Option<u8> {
    use gx_ir::statics::StaticCond;
    let ban =
        |c: &Change| matches!(c, Change::Rule(r) if matches!(**r, Rule::CantActivateSome(..)));
    match &s.cond {
        Some(StaticCond::DuringCombat) => Some(unusable::IN_COMBAT),
        Some(StaticCond::DuringYourTurn) if s.changes.iter().all(ban) => Some(unusable::YOUR_TURN),
        _ => None,
    }
}

/// Compiles bans on activating abilities that hold during combat or in their controller's turn (CR 506.1,
/// 602.5) into `face`: the bit `when` of each ([`unusable`]). No other rule keeps that condition so.
fn ban_while(
    free: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
    when: u8,
) -> Result<(), Refusal> {
    let from = face.player_rules.len();
    row(free, st, &mut face.player_rules)?;
    for r in face.player_rules.iter_mut().skip(from) {
        if r.what() != kind::CANT_ACTIVATE {
            return Err("engine:player rule scope".to_owned());
        }
        r.n |= when;
    }
    Ok(())
}

/// The conditions that hold together when `c` does.
fn in_all(c: &gx_ir::statics::StaticCond) -> Vec<&gx_ir::statics::StaticCond> {
    match c {
        gx_ir::statics::StaticCond::All(v) => v.iter().flat_map(in_all).collect(),
        c => vec![c],
    }
}

/// Whether `r` is a permission that a cost beside it, or what its spells enter with, goes with (CR 118.8, 614.1c).
fn one_permission(r: &PlayerRule) -> bool {
    r.what() == kind::PLAY_LIMITED || kind::is_from_exile(r.what())
}

/// Compiles player rules that hold under a condition ("as long as this attacked this turn, you
/// may play the top card of your library"; CR 611.3a, 601.3) into `face`, each with the place of the
/// condition in `repl_conds` ([`gx_prog::player_rule::gate`]).
fn permit_while(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_ir::statics::StaticCond;
    let refused = || Err("engine:player rule scope".to_owned());
    let mut free = StaticAbility {
        cond: None,
        ..s.clone()
    };
    if let Some(when) = ban_bit(s) {
        return ban_while(&free, st, face, when);
    }
    let rider = |c: &Change| matches!(c, Change::CastEnters { .. } | Change::CastCost { .. });
    if !free.changes.iter().all(|c| rider(c) || takes_condition(c)) {
        return refused();
    }
    // "Once during each of your turns" is a bit of the limited permission.
    if s.cond == Some(StaticCond::DuringYourTurn)
        && let [Change::PlayLimited { your_turn, .. }, riders @ ..] = free.changes.as_mut_slice()
        && riders.iter().all(rider)
    {
        *your_turn = true;
        row(&free, st, &mut face.player_rules)?;
        return Ok(());
    }
    let from = face.player_rules.len();
    row(&free, st, &mut face.player_rules)?;
    // What goes with a permission's spells is read through it, for the face: its rule needs no gate, and one
    // permission alone.
    let limited = face.player_rules.iter().filter(|r| one_permission(r));
    if free.changes.iter().any(rider) && limited.count() != 1 {
        return refused();
    }
    let made = face.player_rules.get_mut(from..).unwrap_or_default();
    // "During your turn" is a bit of a permission over exile, beside another condition or alone.
    let own = |r: &PlayerRule| r.kind == kind::PLAY_LIMITED_ENTERS;
    let own_turn = made.iter().all(|r| kind::is_from_exile(r.kind) || own(r))
        && s.cond
            .as_ref()
            .is_some_and(|c| in_all(c).contains(&&StaticCond::DuringYourTurn));
    let rest: Vec<_> = (s.cond.iter().flat_map(in_all))
        .filter(|c| !own_turn || **c != StaticCond::DuringYourTurn)
        .collect();
    if own_turn {
        let made = made.iter_mut().filter(|r| !own(r));
        made.for_each(|r| r.n |= from_exile::YOUR_TURN);
    }
    // Whom the source attacks is no fact of a rule about a player.
    if rest.iter().any(|c| crate::combat::gated::of_defender(c)) {
        return refused();
    }
    let mut all = Vec::new();
    for c in &rest {
        all.push(while_cond(c, st, &mut face.cost_mods.watches)?);
    }
    let Some(c) = all.first() else {
        return if own_turn { Ok(()) } else { refused() };
    };
    for x in free.changes.iter().filter(|c| !rider(c)) {
        if !counts(x, c, st)? {
            return Err(HAND_SIZE_NUMBER.to_owned());
        }
    }
    let gated = face.player_rules.iter_mut().skip(from);
    for r in gated.filter(|r| r.what() != kind::PLAY_LIMITED_ENTERS) {
        r.n = gx_prog::player_rule::gate::with(r.n, face.repl_conds.len())
            .ok_or("engine:conditional replacement rows")?;
    }
    if all.len() > 1 {
        let value = i16::try_from(all.len()).map_err(|_| "engine:conditional replacement rows")?;
        let head = gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::ALL_OF,
            value,
            ..gx_prog::spell::Cond::NONE
        };
        all.insert(0, head);
    }
    let rows = all.into_iter().map(|c| (c, crate::replace::filter::YOU));
    face.repl_conds.extend(rows);
    Ok(())
}

/// One condition of a player rule (CR 611.3a) as the row the engine asks: a count of this turn that no tally
/// keeps is one of `watches` (CR 500.4), those of the face's cost modifiers, or it is not reached.
fn while_cond(
    c: &gx_ir::statics::StaticCond,
    st: &Subtypes,
    watches: &mut Vec<gx_prog::spell::tally::Watch>,
) -> Result<gx_prog::spell::Cond, Refusal> {
    use gx_ir::statics::StaticCond;
    use gx_prog::filter::cmp;
    let (of, is) = match c {
        StaticCond::Not(x) => (&**x, cmp::LT),
        x => (x, cmp::GE),
    };
    let StaticCond::Watched(edge, f, n) = of else {
        return crate::combat::gated::condition(c, st);
    };
    let id = crate::routine::m1p::history::watch_of_source(*edge, f, watches, st)?;
    Ok(gx_prog::spell::turn_history(id, is, (*n).into()))
}

/// How many permanents on the battlefield pass `f`, which says whose they are.
fn on_battlefield(f: &gx_ir::filter::Filter) -> gx_ir::value::Value {
    gx_ir::value::Value::Count(Box::new(gx_ir::filter::ObjSet::Zone {
        zone: gx_ir::filter::Zone::Battlefield,
        players: None,
        filter: f.clone(),
    }))
}

/// The condition of a player rule as a row `gx-core` reads outside a trigger (CR 611.3a): the state
/// of the static's source, or whose turn it is.
pub(crate) fn seat_cond(
    c: &gx_ir::statics::StaticCond,
    st: &Subtypes,
) -> Result<gx_prog::spell::Cond, Refusal> {
    use gx_ir::arith::Expr;
    use gx_ir::filter::{Filter, ObjSet, Zone};
    use gx_ir::flow::Cond as IrCond;
    use gx_ir::statics::StaticCond;
    use gx_ir::value::{Cmp, Value};
    use gx_prog::spell::{Cond, cond};
    match c {
        // `holds_view` reads the source's state and counters (CR 122.1).
        StaticCond::SourceMatches(f) => Ok(Cond {
            kind: cond::SOURCE,
            filter: crate::filter::compile_with(f, Site::Other, st, crate::filter::fills::STATE)?,
            ..Cond::NONE
        }),
        // The source is there while its static is, so what is not so of it is so of its opposite.
        StaticCond::Not(x) if matches!(**x, StaticCond::SourceMatches(_)) => {
            let StaticCond::SourceMatches(f) = &**x else {
                return Err("engine:player rule scope".to_owned());
            };
            seat_cond(
                &StaticCond::SourceMatches(Box::new(Filter::Not(f.clone()))),
                st,
            )
        }
        // CR 607.2f, 607.2m: the rule of the one word that was chosen.
        StaticCond::ChosenWord(word) => Ok(crate::anchor::anchored_cond(*word)),
        StaticCond::SourceUntapped => {
            let untapped = Filter::Not(Box::new(Filter::Tapped));
            seat_cond(&StaticCond::SourceMatches(Box::new(untapped)), st)
        }
        StaticCond::DuringYourTurn => {
            crate::replace::turn::repl_cond(&IrCond::ActivePlayerIs(PlayerRef::You), st, false)
        }
        StaticCond::DuringWindow(p, t) => Ok(gx_prog::spell::Cond {
            kind: gx_prog::spell::cond::STEP,
            value: crate::casting::during_row(*p, *t),
            ..gx_prog::spell::Cond::NONE
        }),
        StaticCond::ControlsWhere { filter, n } => at_least(on_battlefield(filter), *n, st),
        // "Unless you control one": fewer than so many (CR 611.3a).
        StaticCond::Not(x) if let StaticCond::ControlsWhere { filter, n } = &**x => {
            let n = Value::Fixed(i32::from(*n));
            let fewer = IrCond::Compare(on_battlefield(filter), Cmp::Lt, n);
            crate::replace::turn::repl_cond(&fewer, st, false)
        }
        StaticCond::SomePlayer(PlayerSet::Opponents(PlayerRef::You), one) => match &**one {
            StaticCond::TurnHistory(h, n) => {
                let least = Value::Fixed(i32::from(*n));
                let some = IrCond::OpponentHistory(*h, Cmp::Ge, least);
                crate::replace::turn::repl_cond(&some, st, false)
            }
            _ => Err("engine:player rule scope".to_owned()),
        },
        // CR 109.4, 611.3a: asked of each opponent still in the game, whenever the rule is.
        StaticCond::OpponentHasMore(m) => {
            // Wrong compile (scenario mutant `RuleWithNobodyAhead`): the rule holds always.
            if crate::toggle::on("rule-with-nobody-ahead") {
                return Ok(gx_prog::spell::Cond::NONE);
            }
            crate::replace::turn::repl_cond(&IrCond::OpponentHasMore(m.clone()), st, false)
        }
        StaticCond::LifeAtLeast(n) => {
            at_least(Value::Expr(Box::new(Expr::Life(PlayerRef::You))), *n, st)
        }
        StaticCond::ControlsAtLeast(t, n) => {
            let yours = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Type(*t),
            };
            at_least(Value::Count(Box::new(yours)), *n, st)
        }
        // CR 205.2a: "four or more card types among cards in your graveyard".
        StaticCond::YardTypesAtLeast(n) => {
            let yard = ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Card,
            };
            let types = Expr::Distinct(yard, gx_ir::arith::DistinctProp::CardTypes);
            at_least(Value::Expr(Box::new(types)), *n, st)
        }
        _ => Err("engine:player rule scope".to_owned()),
    }
}

/// "`what` is `n` or more" as [`seat_cond`]'s row (CR 611.3a).
fn at_least(
    what: gx_ir::value::Value,
    n: u8,
    st: &Subtypes,
) -> Result<gx_prog::spell::Cond, Refusal> {
    use gx_ir::value::{Cmp, Value};
    let c = gx_ir::flow::Cond::Compare(what, Cmp::Ge, Value::Fixed(n.into()));
    crate::replace::turn::repl_cond(&c, st, false)
}

/// Compiles the rule of [`of_the_seat`] into `face`: `n` is 0, or 1 plus the
/// place in `repl_conds` of the condition on the static's source that it holds under
/// (CR 611.3a, "as long as there are four or more counters on this").
fn untap_rule(
    s: &StaticAbility,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    let mut rule = match over(s) {
        // The filter names "you" itself, so the rule is asked for every object.
        Some((k, f)) => PlayerRule {
            kind: k | whom::EACH,
            // Everything on the stack is spells and abilities; "spells" is a filter of its own.
            n: match k {
                kind::CANT_BE_COUNTERED if by_spell_colours(s).is_some() => {
                    gx_prog::player_rule::BY_SPELL_COLOURS | by_spell_colours(s).unwrap_or(0)
                }
                kind::CANT_BE_COUNTERED if *f == gx_ir::filter::Filter::Any => NOR_ABILITIES,
                kind::TARGETABLE_DESPITE if by_all(s) => DESPITE_BY_ALL,
                _ => 0,
            },
            filter: crate::filter::compile(f, Site::Other, st)?,
        },
        None => unconditional(s, st)?,
    };
    match &s.cond {
        None => {}
        // Only the rule that untaps in other players' steps is read with a condition.
        Some(_) if rule.kind != kind::UNTAP_OTHERS => {
            return Err("engine:player rule scope".to_owned());
        }
        Some(c @ gx_ir::statics::StaticCond::SourceMatches(_)) => {
            let c = seat_cond(c, st)?;
            face.repl_conds.push((c, crate::replace::filter::YOU));
            rule.n = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&n| n <= 8)
                .ok_or("engine:conditional replacement rows")?;
        }
        Some(_) => return Err("engine:player rule scope".to_owned()),
    }
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    face.player_rules.push(rule);
    Ok(())
}

/// The rule of [`of_the_seat`], its condition aside.
fn unconditional(s: &StaticAbility, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let mut rule = one(&s.changes[0], st)?;
    if let Some(f) = untapped_by(s) {
        rule.filter =
            crate::filter::compile_with(&f, Site::Other, st, crate::filter::fills::STATE)?;
        // The untap step fills no operand of a filter and no attachment of its source.
        if rule.filter.needs & (needs::OPERANDS | needs::ATTACHED) != 0 {
            return Err("engine:player rule scope".to_owned());
        }
    }
    Ok(rule)
}

/// The rule that sets a maximum hand size to `v` (CR 402.2): a number, or one less a count that the
/// condition of the rule makes too ([`counts`]).
fn hand_size(v: &gx_ir::value::Value) -> Result<PlayerRule, Refusal> {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value;
    let (kind, n) = match v {
        Value::Fixed(n) => (kind::HAND_SIZE_IS, *n),
        Value::Expr(e) => match &**e {
            Expr::Sub(Value::Fixed(n), Value::Expr(x)) if matches!(**x, Expr::Distinct(..)) => {
                (kind::HAND_SIZE_LESS, *n)
            }
            _ => return Err(HAND_SIZE_NUMBER.to_owned()),
        },
        _ => return Err(HAND_SIZE_NUMBER.to_owned()),
    };
    let n = u8::try_from(n).ok().filter(|&n| gate::plain(n) == n);
    Ok(of_kind(kind, n.ok_or(HAND_SIZE_NUMBER)?))
}

/// The reason for a maximum hand size of a number no row holds.
const HAND_SIZE_NUMBER: &str = "engine:hand size number";

/// Whether the condition row `c` compares the number that the change `x` takes away from a maximum hand
/// size ([`kind::HAND_SIZE_LESS`]), or `x` takes none away: "as long as there are four or more card types
/// among cards in your graveyard, seven minus the number of those card types".
fn counts(x: &Change, c: &gx_prog::spell::Cond, st: &Subtypes) -> Result<bool, Refusal> {
    use gx_ir::arith::Expr;
    use gx_ir::value::Value;
    let Change::Rule(r) = x else {
        return Ok(true);
    };
    let Rule::HandSizeIs(Value::Expr(e)) = &**r else {
        return Ok(true);
    };
    let Expr::Sub(_, taken) = &**e else {
        return Ok(false);
    };
    let own = at_least(taken.clone(), 1, st)?;
    Ok((own.kind, &own.filter) == (c.kind, &c.filter))
}

/// The bits of the players `who` ([`whom`]), relative to the controller of the rule's source.
fn bound(who: PlayerSet) -> Option<u8> {
    match who {
        PlayerSet::One(PlayerRef::You) => Some(whom::CONTROLLER),
        PlayerSet::Opponents(PlayerRef::You) => Some(whom::OPPONENTS),
        PlayerSet::All => Some(whom::EACH),
        PlayerSet::One(p) if named(p) => Some(whom::NAMED),
        _ => None,
    }
}

/// Whether `p` is a player the source of a rule names ([`whom::NAMED`]): the one it is attached to, the
/// controller of what it is attached to, or the one it chose (CR 303.4b, 607.2d).
fn named(p: PlayerRef) -> bool {
    use gx_ir::filter::ObjRef;
    matches!(
        p,
        PlayerRef::EnchantedBy(ObjRef::Source)
            | PlayerRef::ControllerOf(ObjRef::AttachedToSource)
            | PlayerRef::Chosen
    )
}

/// Refuses a face that can be attached and has a rule about the player it chose: a rule keeps only that its
/// source names the player, and what the source is attached to comes first.
pub fn one_named(
    c: &gx_ir::card::Card,
    attached: bool,
    rules: &[PlayerRule],
) -> Result<(), Refusal> {
    use gx_ir::ability::Ability;
    let chosen = |s: &IrScope| *s == IrScope::Players(PlayerSet::One(PlayerRef::Chosen));
    if rules.iter().any(PlayerRule::names_player)
        && attached
        && (c.abilities.iter()).any(|a| matches!(a, Ability::Static(s) if chosen(&s.scope)))
    {
        return Err("engine:player rule of a chosen player on an attachment".to_owned());
    }
    Ok(())
}

/// The rules of a static that says only that players play with cards revealed (CR 401.5, 402.3), or
/// `None` for any other.
fn shown(s: &StaticAbility) -> Option<Result<Vec<PlayerRule>, Refusal>> {
    let IrScope::Players(who) = &s.scope else {
        return None;
    };
    let all = |c: &Change| matches!(c, Change::PlayRevealed { .. });
    if s.changes.is_empty() || !s.changes.iter().all(all) {
        return None;
    }
    let Some(who) = bound(*who) else {
        return Some(Err("engine:revealed players".to_owned()));
    };
    Some(Ok(s.changes.iter().map(|c| shown_rule(c, who)).collect()))
}

/// "`who` play with cards revealed" as a rule.
fn shown_rule(c: &Change, who: u8) -> PlayerRule {
    use gx_prog::player_rule::shown;
    let n = match c {
        Change::PlayRevealed { hand, alone } => {
            (if *hand { shown::HAND } else { 0 }) | if *alone { shown::ALONE } else { 0 }
        }
        _ => shown::FACE_DOWN | shown::ALONE,
    };
    PlayerRule {
        kind: kind::SHOWN | who,
        n,
        ..PlayerRule::NONE
    }
}

/// The spells of "can't cast more than one [such] spell each turn" (CR 101.2): `x` is those, and that it is
/// not the first of them the player casts this turn.
fn not_the_first(x: &[gx_ir::filter::Filter]) -> Option<&gx_ir::filter::Filter> {
    use gx_ir::filter::Filter;
    let [kind, Filter::Not(first)] = x else {
        return None;
    };
    matches!(&**first, Filter::NthCast(of, 1) if **of == *kind).then_some(kind)
}

/// Whether `spells` are those with the name of a card exiled with the permanent (CR 201.2a, 607.2a). Another
/// set of objects to share a name with refuses.
fn names_of_exiled(spells: &gx_ir::filter::Filter) -> Result<bool, Refusal> {
    use gx_ir::filter::{Filter, ObjSet, SetProp, Zone};
    let Filter::SharesWithSet(SetProp::Name, set) = spells else {
        return Ok(false);
    };
    match &**set {
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::ExiledWith { link: 0 },
        } => Ok(true),
        _ => Err("engine:cast ban on the names of a set".to_owned()),
    }
}

/// Compiles "`who` can't cast `spells`" (CR 101.2, 601.3), optionally gated on
/// a `Program::repl_cond` condition (`Repl::When`), into `face`.
pub fn ban(
    (who, spells): (PlayerSet, &gx_ir::filter::Filter),
    cond: Option<&gx_ir::flow::Cond>,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use gx_prog::player_rule::ban;
    let who_code = bound(who).ok_or("engine:cast ban players")?;
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    let (spells, later) = match spells {
        gx_ir::filter::Filter::AllOf(x) => not_the_first(x).map_or((spells, false), |f| (f, true)),
        _ => (spells, false),
    };
    // CR 201.2a: "with the same name as the exiled card" is a name the permanent has for itself, as one chosen.
    let exiled = names_of_exiled(spells)?;
    let spells = if exiled {
        &gx_ir::filter::Filter::ChosenName
    } else {
        spells
    };
    let filter = crate::filter::refuse_face_down_spell(crate::filter::compile_with(
        spells,
        Site::SpellCost,
        st,
        crate::filter::fills::CAST_BAN,
    )?)?;
    let shut = |c: &gx_ir::flow::Cond| {
        use gx_ir::filter::PlayerRef::EventSubject;
        use gx_ir::flow::Cond;
        matches!(c, Cond::Not(x) if **x == Cond::SorceryTime(EventSubject))
    };
    if cond.is_some_and(shut) && !later {
        face.player_rules.push(PlayerRule {
            kind: kind::CANT_CAST | who_code,
            n: ban::NOT_SORCERY_TIME,
            filter,
        });
        return Ok(());
    }
    let cond = match cond {
        // CR 601.2i: the player has cast one this turn, whether or not the permanent was there.
        None if later => {
            let id = crate::routine::m1p::history::cast_tally(
                // Wrong compile (scenario mutant): any spell counts.
                match crate::toggle::on("cast-limit-counts-every-spell") {
                    true => &gx_ir::filter::Filter::Any,
                    false => spells,
                },
                &mut face.cost_mods.watches,
                st,
            )?;
            let id = id | gx_prog::spell::tally::EVENT_SEAT;
            Some(gx_prog::spell::turn_history(
                id,
                gx_prog::filter::cmp::GE,
                1,
            ))
        }
        None => None,
        Some(_) if later => return Err("engine:cast limit under a condition".to_owned()),
        Some(gx_ir::flow::Cond::PlayerAttackedYou { walkers: true }) => {
            Some(attacked_defenders_cond(&mut face.cost_mods.watches)?)
        }
        Some(c) => Some(crate::replace::turn::repl_cond(c, st, true)?),
    };
    let n = match cond {
        None => 0,
        Some(c) => {
            let k = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&k| k < 8)
                .ok_or("engine:conditional replacement rows")?;
            face.repl_conds.push((c, crate::replace::filter::ANY));
            ban::encode_cond(k)
        }
    };
    face.player_rules.push(PlayerRule {
        kind: kind::CANT_CAST | who_code,
        n: n | if exiled { ban::EXILED } else { 0 },
        filter,
    });
    Ok(())
}

/// Registers the `edge::ATTACKED_DEFENDERS` watch on `watches` and returns the event-seat condition.
fn attacked_defenders_cond(
    watches: &mut Vec<gx_prog::spell::tally::Watch>,
) -> Result<gx_prog::spell::Cond, Refusal> {
    use gx_prog::spell::tally::{self, MAX_WATCHES, WATCH_FROM, Watch, edge};
    let w = Watch {
        edge: edge::ATTACKED_DEFENDERS,
        filter: gx_prog::filter::Filter::ANY,
        batches: false,
        span: 0,
    };
    let idx = match watches.iter().position(|x| x == &w) {
        Some(i) => i,
        None if watches.len() < MAX_WATCHES => {
            watches.push(w);
            watches.len() - 1
        }
        None => return Err("engine:history watches".to_owned()),
    };
    let id = (WATCH_FROM + idx as u16) | tally::EVENT_SEAT;
    Ok(gx_prog::spell::turn_history(
        id,
        gx_prog::filter::cmp::GE,
        1,
    ))
}

/// Compiles "`who` skips their `step` step" (CR 614.10), optionally gated on a
/// pure game-state condition (`Repl::When`), into `face.player_rules` (and
/// `face.repl_conds` when conditional).
pub fn skip_step(
    (who, step): (PlayerSet, gx_ir::ability::Step),
    cond: Option<&gx_ir::flow::Cond>,
    st: &Subtypes,
    face: &mut crate::layout::Row,
) -> Result<(), Refusal> {
    use crate::replace::filter as rf;
    use gx_ir::ability::Step;
    use gx_prog::player_rule::skip;

    if !matches!(step, Step::Untap | Step::Upkeep | Step::Draw) {
        return Err("engine:skip step section".to_owned());
    }
    let step_id = crate::layout::parts::step_id(step);
    let (who_code, affected) = match who {
        PlayerSet::One(PlayerRef::You) => (whom::CONTROLLER, rf::YOU),
        PlayerSet::Opponents(PlayerRef::You) => (whom::OPPONENTS, rf::OPPONENT),
        PlayerSet::All => (whom::EACH, rf::ANY),
        _ => return Err("engine:skip step players".to_owned()),
    };
    if face.player_rules.len() >= MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    let n = match cond {
        None => skip::encode(step_id),
        Some(ir_cond) => {
            let c = crate::replace::turn::repl_cond(ir_cond, st, false)?;
            let k = u8::try_from(face.repl_conds.len())
                .ok()
                .filter(|&k| k < 8)
                .ok_or("engine:conditional replacement rows")?;
            face.repl_conds.push((c, affected));
            skip::encode_cond(k, step_id)
        }
    };
    face.player_rules.push(PlayerRule {
        kind: kind::SKIP_STEP | who_code,
        n,
        ..PlayerRule::NONE
    });
    Ok(())
}

/// `rule` for the players `who` ([`whom`]). A play permission, a boast discount and the untap rules
/// are read for the controller alone, and a filter that speaks of a player means the controller of the
/// source, not the player who is bound (CR 109.5).
fn for_players(mut rule: PlayerRule, who: u8) -> Result<PlayerRule, Refusal> {
    let read = matches!(
        rule.kind,
        kind::HAND_SIZE
            | kind::HAND_SIZE_IS
            | kind::HAND_SIZE_LESS
            | kind::KEEPS_AT_ZERO_LIFE
            | kind::EXTRA_LANDS
            | kind::CANT_PLAY_LANDS
            | kind::CANT_SEARCH
            | kind::SEARCH_TOP
            | kind::UNTAP_LIMIT
            | kind::FLASH_FOR
            | kind::HEXPROOF
            | kind::RETAIN_MANA
            | kind::CANT_ACTIVATE
            | kind::ATTACKS_WITH_ONE
            | kind::DECIDES_BLOCKS
            | kind::COST_INSTEAD
    );
    // CR 607.2d, 109.5: the reader of these rules fills what the filter asks of the permanent.
    let filled = rule.kind == kind::CANT_ACTIVATE;
    // The other readers have no store to ask whom the source names.
    let asked = matches!(
        rule.kind,
        kind::HAND_SIZE | kind::HAND_SIZE_IS | kind::HAND_SIZE_LESS | kind::CANT_ACTIVATE
    );
    let read = read && (asked || who != whom::NAMED);
    if who != whom::CONTROLLER {
        if !read || rule.filter.ctx_reads != 0 && !filled {
            return Err("engine:player rule scope".to_owned());
        }
        rule.kind |= who;
    }
    Ok(rule)
}

/// Compiles a static ability whose subject is a player into `out`: `Ok(true)`
/// when it is one (every change a player rule), `Ok(false)` when its subject
/// is an object and it belongs to the layer walk.
pub fn row(s: &StaticAbility, st: &Subtypes, out: &mut Vec<PlayerRule>) -> Result<bool, Refusal> {
    let players = match &s.scope {
        IrScope::Players(p) => Some(*p),
        _ if untap_others(s) => None,
        _ => return Ok(false),
    };
    if s.cond.is_some() {
        return Err("engine:player rule scope".to_owned());
    }
    let Some(players) = players else {
        out.push(unconditional(s, st)?);
        return Ok(true);
    };
    if let Some(rules) = shown(s) {
        out.extend(rules?);
        return if out.len() > MAX_PER_FACE {
            Err("engine:player rules".to_owned())
        } else {
            Ok(true)
        };
    }
    // CR 506.2, 509.1a: the attacking player chooses the blocks of each player, so the rule is about them all.
    let blocks = |c: &Change| matches!(c, Change::Rule(r) if **r == Rule::DecidesBlocks);
    let attacker = players == PlayerSet::One(PlayerRef::ActivePlayer);
    if attacker != s.changes.iter().any(blocks) || attacker && !s.changes.iter().all(blocks) {
        return Err("engine:player rule scope".to_owned());
    }
    let who = match attacker {
        true => whom::EACH,
        false => bound(players).ok_or("engine:player rule scope")?,
    };
    if s.changes.is_empty() {
        return Err("engine:player rule scope".to_owned());
    }
    let from = out.len();
    for c in &s.changes {
        let rule = for_players(one(c, st)?, who)?;
        match out[from..].last_mut() {
            // CR 305.9, 601.3: "play lands and cast spells from among those cards" is one permission.
            Some(was)
                if matches!(s.changes[0], Change::LookExiled(_))
                    && was.kind == kind::PLAY_FROM_EXILE
                    && (was.kind, was.filter) == (rule.kind, rule.filter) =>
            {
                was.n |= rule.n;
            }
            _ => out.push(rule),
        }
    }
    if out.len() > MAX_PER_FACE {
        return Err("engine:player rules".to_owned());
    }
    goes_with_one(out)?;
    Ok(true)
}

/// Refuses a face where "as though it had flash" or a cost would reach more than its own permission: what goes with a
/// spell cast by a permission is read for the face (CR 118.8, 601.3e). A cost beside a free cast is refused too.
fn goes_with_one(rules: &[PlayerRule]) -> Result<(), Refusal> {
    use gx_prog::player_rule::enters;
    let goes = |r: &&PlayerRule| r.what() == kind::PLAY_LIMITED_ENTERS;
    let permits = |r: &&PlayerRule| matches!(r.what(), kind::PLAY_FROM_TOP | kind::PLAY_LIMITED);
    let flash = rules.iter().filter(goes).any(|r| r.n & enters::FLASH != 0);
    if flash
        && (
            rules.iter().filter(goes).count(),
            rules.iter().filter(permits).count(),
        ) != (1, 1)
    {
        return Err("engine:flash beside another play permission".to_owned());
    }
    let limited = |r: &&PlayerRule| one_permission(r);
    let costs = (rules.iter().filter(goes))
        .filter(|r| gx_prog::player_rule::names_cost(r))
        .count();
    let free = |r: &PlayerRule| {
        r.what() == kind::PLAY_LIMITED && r.n & gx_prog::player_rule::limited::FREE != 0
    };
    if costs != 0
        && (costs, rules.iter().filter(limited).count()) != (1, 1)
        // CR 118.9a: only one other cost is paid for a spell.
        || costs != 0 && rules.iter().filter(limited).any(free)
    {
        return Err("engine:cost of a play permission".to_owned());
    }
    Ok(())
}
