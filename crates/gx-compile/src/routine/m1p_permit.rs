//! `gx-compile::routine::m1p_permit`: the M1P-4 lane's compile path (CR 601.3,
//! 118.9, 305.2, 401.5, 609.4b).
//!
//! Three statics whose subject is a seat grant a permission to play cards from
//! a zone other than the hand. Each is one player rule of the face
//! ([`crate::player_rule`]), read by the engine through
//! `control::player_rules`:
//!
//! | Change | Rule | CR | State |
//! |---|---|---|---|
//! | `PlayFromTop { filter, look, any_mana_type }` | [`kind::PLAY_FROM_TOP`], bits [`permit::LOOK`] and [`permit::ANY_MANA`] in `n`, the filter in `filter` | 601.3, 401.5, 609.4b | built |
//! | `PlayFromTopGrant { grant: Haste, .. }` | the same rule with bit [`permit::GRANT_HASTE`]; another keyword is `engine:play permission grants keyword` | 611.2c, 400.7 | built |
//! | `CastFromHandFree(filter)` | [`kind::CAST_FROM_HAND_FREE`], the filter in `filter` | 118.9, 601.3 | built |
//! | `PlayFromGraveyardPerType` | [`kind::PLAY_FROM_GRAVE_PER_TYPE`] | 305.2, 601.3, 205.2a | built |
//! | `PlayLandsFromGraveyard(filter)` | [`kind::PLAY_LANDS_FROM_GRAVE`], the filter in `filter` | 305.1, 305.2, 601.3 | built |
//! | `PlayLimited { from, filter, free, your_turn, any_number, lands }` | [`kind::PLAY_LIMITED`], the zone, free, your-turn and any-number bits in `n` ([`limited`]), the filter in `filter` | 118.9, 601.3, 514.2 | built |
//! | `PlayFromYards { filter, lands }` | [`kind::PLAY_FROM_YARDS`], for a land with [`yards::LAND`], the filter in `filter` | 305.1, 601.3, 514.2 | built |
//! | `PlayFromExile { cards, spells, lands, casts, any_mana_type, flash }` | [`kind::PLAY_FROM_EXILE`], or [`kind::CAST_EXILED`] for `spells` of some kind from among them, the terms in `n` ([`from_exile`]); the cards exiled with the source have no filter, others the filter that names them | 305.1, 601.3, 607.2a | built |
//! | `CostInstead { cost, spells, once, your_turn, first }` | [`kind::COST_INSTEAD`], the terms in `n` ([`instead`]), the spells in `filter`; the cost is a record of the face ([`crate::casting::given`]) | 118.9, 601.2b | built |
//! | `CastCost { cost, added }` | bit [`COST`](gx_prog::player_rule::enters::COST) of a rule beside the permission; the cost is a record of the face too | 118.8, 118.9 | built |
//!
//! Under a condition ("as long as this attacked this turn", CR 611.3a) the rule also names the row of
//! `repl_conds` it holds under (`gx_prog::player_rule::gate`; `crate::player_rule`).
//!
//! As a resolving effect's change none of them is built
//! ([`not_built`]: `engine:m1p permit not built`), and under an object
//! scope they refuse as `engine:player rule scope` ([`object_scope`]).

use crate::filter::{Refusal, Site, Subtypes};
use gx_ir::change::Change;
use gx_ir::keyword::Keyword;
use gx_prog::filter::needs;
use gx_prog::player_rule::{PlayerRule, from_exile, instead, kind, limited, permit, yards};

/// The M1P-4 lane's resolving-effect compile path: not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p permit not built".into())
}

/// A permission under an object scope: a permission names its seat, so the
/// layer walk has no home for it.
pub(crate) fn object_scope<T>() -> Result<T, Refusal> {
    Err("engine:player rule scope".into())
}

/// Whether `c` is one of the play permissions.
pub(crate) const fn is_permit(c: &Change) -> bool {
    matches!(
        c,
        Change::PlayFromTop { .. }
            | Change::PlayFromTopGrant { .. }
            | Change::CastFromHandFree(_)
            | Change::PlayFromGraveyardPerType
            | Change::PlayLandsFromGraveyard(_)
            | Change::PlayLimited { .. }
            | Change::PlayFromYards { .. }
            | Change::PlayFromExile { .. }
            | Change::CostInstead { .. }
    )
}

/// Whether a top permission's filter names land cards (CR 305.1): the front
/// lowers "play lands" to a filter that requires the land type, and a cast
/// permission's filter reads the spell, which a land card never is.
fn lands(f: &gx_ir::filter::Filter) -> bool {
    use gx_ir::filter::Filter;
    match f {
        Filter::Type(t) => *t == gx_ir::filter::CardType::Land,
        Filter::AllOf(v) => v.iter().any(lands),
        _ => false,
    }
}

/// The player rule a play permission compiles to (CR 601.3); the filter's own
/// `engine:filter ...` reason passes through, and any filter reading whether a
/// spell is face down refuses [`crate::filter::FACE_DOWN_SPELL`].
pub(crate) fn rule(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let mut r = raw_rule(c, st)?;
    r.filter = crate::filter::refuse_face_down_spell(r.filter)?;
    Ok(r)
}

fn raw_rule(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    Ok(match c {
        Change::PlayFromTop {
            filter,
            look,
            any_mana_type,
            any_colour,
        } => PlayerRule {
            kind: kind::PLAY_FROM_TOP,
            n: if *look { permit::LOOK } else { 0 }
                | if *any_mana_type { permit::ANY_MANA } else { 0 }
                | if *any_colour { permit::ANY_COLOUR } else { 0 }
                | if lands(filter) { permit::LANDS } else { 0 },
            filter: crate::filter::compile_with(
                filter,
                Site::Other,
                st,
                crate::filter::fills::CHOICE,
            )?,
        },
        // CR 611.2c: the haste a spell cast this way gains until end of turn.
        // The engine builds one grant: haste (`permit::GRANT_HASTE`).
        Change::PlayFromTopGrant {
            filter,
            look,
            any_mana_type,
            any_colour,
            grant,
        } => {
            if *grant != Keyword::Haste {
                return Err("engine:play permission grants keyword".into());
            }
            PlayerRule {
                kind: kind::PLAY_FROM_TOP,
                n: permit::GRANT_HASTE
                    | if *look { permit::LOOK } else { 0 }
                    | if *any_mana_type { permit::ANY_MANA } else { 0 }
                    | if *any_colour { permit::ANY_COLOUR } else { 0 }
                    | if lands(filter) { permit::LANDS } else { 0 },
                filter: crate::filter::compile_with(
                    filter,
                    Site::Other,
                    st,
                    crate::filter::fills::CHOICE,
                )?,
            }
        }
        Change::CastFromHandFree(filter) => PlayerRule {
            kind: kind::CAST_FROM_HAND_FREE,
            n: 0,
            filter: counting(filter, Site::Other, st, needs::OPERANDS)?,
        },
        Change::PlayFromGraveyardPerType => PlayerRule {
            kind: kind::PLAY_FROM_GRAVE_PER_TYPE,
            ..PlayerRule::NONE
        },
        // CR 305.1, 305.2: the lands the filter passes, no allowance row.
        Change::PlayLandsFromGraveyard(filter) => PlayerRule {
            kind: kind::PLAY_LANDS_FROM_GRAVE,
            n: 0,
            filter: crate::filter::compile(filter, Site::Other, st)?,
        },
        // CR 118.9, 601.3: one cast each turn, its zone and terms in `n`.
        Change::PlayLimited {
            from,
            filter,
            free,
            your_turn,
            any_number,
            lands,
        } => PlayerRule {
            kind: kind::PLAY_LIMITED,
            n: limited::bits(limited_zone(*from, (*lands, *free))?, *free, *your_turn)
                | if *any_number { limited::ANY_NUMBER } else { 0 },
            filter: limited_filter(filter, st)?,
        },
        Change::PlayFromYards { filter, lands } => PlayerRule {
            kind: kind::PLAY_FROM_YARDS,
            n: if *lands { yards::LAND } else { 0 },
            filter: limited_filter(filter, st)?,
        },
        c => return from_exile_rule(c, st),
    })
}

/// The rule of a [`Change::CostInstead`] (CR 118.9, 601.2b); any other change is no such rule.
fn instead_rule(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let Change::CostInstead {
        spells,
        once,
        your_turn,
        first,
        ..
    } = c
    else {
        return not_built();
    };
    let bit = |on: &bool, bit: u8| if *on { bit } else { 0 };
    Ok(PlayerRule {
        kind: kind::COST_INSTEAD,
        n: bit(once, instead::ONCE)
            | bit(your_turn, instead::YOUR_TURN)
            | bit(first, instead::FIRST),
        filter: counting(spells, Site::SpellCost, st, needs::OPERANDS)?,
    })
}

/// Compiles the cost of each [`Change::CostInstead`] and [`Change::CastCost`] of `changes` into a record of the face
/// (CR 118.8, 118.9), in the order of the rules that name them ([`gx_prog::player_rule::names_cost`]).
pub(crate) fn given_costs(
    changes: &[Change],
    st: &Subtypes,
    rows: &mut crate::casting::Rows,
) -> Result<(), Refusal> {
    for c in changes {
        match c {
            Change::CostInstead { cost, .. } => crate::casting::given((cost, false), st, rows)?,
            Change::CastCost { cost, added } => crate::casting::given((cost, *added), st, rows)?,
            _ => {}
        }
    }
    Ok(())
}

/// The rule of a [`Change::PlayFromExile`] (CR 305.1, 601.3); any other change is [`instead_rule`]'s.
fn from_exile_rule(c: &Change, st: &Subtypes) -> Result<PlayerRule, Refusal> {
    let Change::PlayFromExile {
        cards,
        spells,
        lands,
        casts,
        any_mana_type,
        flash,
    } = c
    else {
        return instead_rule(c, st);
    };
    let bit = |on: &bool, bit: u8| if *on { bit } else { 0 };
    let (kind, filter) = match &**spells {
        gx_ir::filter::Filter::Any => (kind::PLAY_FROM_EXILE, exiled(cards, st)?),
        // Wrong compile (CR 601.3e): every card of them can be cast.
        _ if crate::toggle::on("exile-permit-spells-unread") => {
            (kind::PLAY_FROM_EXILE, exiled(cards, st)?)
        }
        // CR 305.9: a land is no spell of some kind.
        _ if *lands => return Err("engine:play permission cards".into()),
        f => (kind::CAST_EXILED, exiled(&narrowed(cards, f)?, st)?),
    };
    Ok(PlayerRule {
        kind,
        n: bit(lands, from_exile::LANDS)
            | bit(casts, from_exile::CASTS)
            | bit(any_mana_type, from_exile::ANY_MANA)
            | bit(flash, from_exile::FLASH),
        filter,
    })
}

/// Those of `cards` that pass `spells` too (CR 601.3e); a set that no zone gives has no filter to join, and refuses.
fn narrowed(
    cards: &gx_ir::filter::ObjSet,
    spells: &gx_ir::filter::Filter,
) -> Result<gx_ir::filter::ObjSet, Refusal> {
    use gx_ir::filter::{Filter, ObjSet};
    let mut out = cards.clone();
    let ObjSet::Zone { filter, .. } = &mut out else {
        return Err("engine:play permission cards".into());
    };
    let mut all = match core::mem::replace(filter, Filter::Any) {
        Filter::Any => Vec::new(),
        Filter::AllOf(all) => all,
        f => vec![f],
    };
    all.push(spells.clone());
    *filter = Filter::AllOf(all);
    Ok(out)
}

/// The cards in exile a permission or a look names (CR 607.2a): [`Filter::ANY`](gx_prog::filter::Filter::ANY)
/// for all those exiled with the source, else the filter of the others (which may include
/// `ExiledWith` alongside other card tests). A face whose abilities each have a link of their own
/// (CR 607.2h), and every card in exile, refuse.
pub(crate) fn exiled(
    cards: &gx_ir::filter::ObjSet,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    use crate::routine::linked;
    use gx_ir::filter::{Filter, ObjSet, Zone};
    let other = || Err("engine:play permission cards".into());
    if let Some((link, rest)) = linked::picked(cards) {
        if linked::mapped(link) != 0 {
            return other();
        }
        if rest == Filter::Any {
            return Ok(gx_prog::filter::Filter::ANY);
        }
        // Verify `rest` uses only facts `exile_rule` fills, then compile with `EXILED_WITH`.
        crate::filter::compile_with(&rest, Site::Other, st, crate::filter::fills::EXILED)?;
        let both = Filter::AllOf(vec![Filter::ExiledWith { link }, rest]);
        return crate::filter::compile_with(
            &both,
            Site::Other,
            st,
            crate::filter::fills::EXILED | gx_prog::filter::needs::MARK,
        );
    }
    let ObjSet::Zone {
        zone: Zone::Exile,
        players: None,
        filter,
    } = cards
    else {
        return other();
    };
    let f = crate::filter::compile_with(filter, Site::Other, st, crate::filter::fills::EXILED)?;
    if f.is_any() { other() } else { Ok(f) }
}

/// The zone bits of a once-each-turn permission over the cards of `from`, whose use is for a land too
/// when `lands`: from the graveyard alone.
fn limited_zone(from: gx_ir::filter::Zone, (lands, free): (bool, bool)) -> Result<u8, Refusal> {
    Ok(match from {
        gx_ir::filter::Zone::Graveyard if lands => limited::GRAVE_LANDS,
        gx_ir::filter::Zone::Library if lands && !free => limited::TOP_LANDS,
        _ if lands => return Err("engine:play permission zone".into()),
        gx_ir::filter::Zone::Hand => limited::HAND,
        gx_ir::filter::Zone::Library => limited::TOP,
        gx_ir::filter::Zone::Graveyard => limited::GRAVE,
        _ => return Err("engine:play permission zone".into()),
    })
}

/// Compiles a `PlayLimited` filter, admitting what [`counting`] does and what happened to the card this
/// turn (CR 404.1; `top_permit::passes_at` fills those).
fn limited_filter(
    filter: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    counting(filter, Site::Other, st, crate::filter::fills::PERMITTED)
}

/// Compiles a permission's filter, or that of the spells a cost is for, at a site that fills `fills`, whose numbers are the counters of the
/// permission's source or one count of objects (CR 122.1, 107.1a, 601.3): `top_permit::passes_as` reads no other.
fn counting(
    filter: &gx_ir::filter::Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
) -> Result<gx_prog::filter::Filter, Refusal> {
    use gx_prog::filter::operand::kind;
    let f = crate::filter::compile_with(filter, site, st, fills)?;
    let ops = || f.ops.iter().take(usize::from(f.ops_n));
    if ops().any(|o| !matches!(o.kind, kind::COUNTERS_OF | kind::COUNT))
        || ops().filter(|o| o.kind == kind::COUNT).count() > 1
    {
        return Err(crate::filter::NUMBER.into());
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::change::GivenCost;
    use gx_ir::filter::{CardType, Filter};

    /// CR 118.9, 601.2b: the rule holds how often and when, and the face the cost, in the rules' order.
    #[test]
    fn a_cost_instead_is_a_rule_and_a_record_that_is_no_cost_of_the_card() {
        let of = |cost, once, your_turn| Change::CostInstead {
            cost,
            spells: Box::new(Filter::Type(CardType::Enchantment)),
            once,
            your_turn,
            first: false,
        };
        let life = of(GivenCost::LifeOfManaValue, true, true);
        let free = of(GivenCost::Parts(Box::default()), false, false);
        let st = Subtypes::default();
        let r = rule(&life, &st).expect("a rule");
        assert_eq!(
            (r.kind, r.n),
            (kind::COST_INSTEAD, instead::ONCE | instead::YOUR_TURN)
        );
        assert_ne!(r.filter, gx_prog::filter::Filter::ANY);
        assert_eq!(rule(&free, &st).expect("a rule").n, 0);

        let mut rows = crate::casting::Rows::default();
        for c in [&life, &free] {
            let Change::CostInstead { cost, .. } = c else {
                panic!("a cost")
            };
            crate::casting::given((cost, false), &st, &mut rows).expect("a record");
        }
        let got: Vec<_> = (rows.records.iter())
            .map(|c| (c.given(), c.alternative(), c.alt.kind, c.of_mana_value()))
            .collect();
        let leg = gx_prog::spell::leg::LIFE;
        assert_eq!(got, [(true, false, leg, true), (true, false, 0, false)]);
        let mut rows = crate::casting::Rows::default();
        given_costs(&[life, free], &st, &mut rows).expect("the records");
        assert_eq!(rows.records.len(), 2);
    }
}
