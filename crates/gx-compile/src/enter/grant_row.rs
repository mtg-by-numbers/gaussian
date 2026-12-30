//! `gx-compile::enter::grant_row`: one battlefield entry grant (CR 614.1c, 614.12) as a
//! program record, its amount a constant, a count, a read of its granter or a this-turn
//! tally of its granter's controller (CR 500.4).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::spell_fact::{of_spell, player_fact};
use super::{Who, counter_id, counts, grant_filter};
use crate::filter::{Refusal, Subtypes};
use crate::replace::ProgFilters;
use gx_ir::arith::Expr;
use gx_ir::change::Change;
use gx_ir::enter::Grant as IrGrant;
use gx_ir::filter::{
    Filter, KeywordFamily, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone,
};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::enter::{Grant, grant_flags};
use gx_prog::spell::tally::Watch;
use gx_prog::spell::{Cond, cond};

/// Compiles one IR [`IrGrant`] into a program [`Grant`] (CR 614.1c, 614.12).
pub(super) fn compile_grant(
    g: &IrGrant,
    st: &Subtypes,
    filters: &mut Vec<gx_prog::filter::Filter>,
    watches: &mut Vec<Watch>,
) -> Result<Grant, Refusal> {
    let who = match grant_filter(&g.who, false, st) {
        Ok(who) if !who.other => who,
        Ok(_) => return Err("engine:entry grant".into()),
        Err(_) => filter_row(&g.who, st, filters)?,
    };
    let counter = counter_id(g.counter, st)?;
    let mut own = 0u8;
    let mut by = Cond::NONE;
    let (n, per_types, per_subtype) = match &g.amount {
        // CR 500.4, 614.12: a this-turn tally, read once before the batch is written.
        Value::Expr(e) if matches!(&**e, Expr::TurnHistory(..)) => {
            own = grant_flags::TALLY;
            (1, tally(&g.amount)?, 0)
        }
        // What an entry of its own counts too, over the granter's controller.
        Value::Expr(e) if !reads_granter(e, g.counter) => {
            by = counted(&g.amount, st, watches)?;
            (1, 0, 0)
        }
        Value::When(..) => {
            own = grant_flags::TALLY;
            (tally_n(&g.amount)?, tally(&g.amount)?, 0)
        }
        // CR 614.1c, 208.1, 122.1: the amount is read from the granting
        // permanent once, before the batch is written (CR 614.12).
        Value::Expr(e) => {
            own = match &**e {
                Expr::Of(Prop::Toughness, ObjRef::Source) => grant_flags::GRANTER_TOUGHNESS,
                // Only its own kind: the engine reads the kind the grant adds.
                Expr::CountersOn(Some(k), ObjRef::Source) if *k == g.counter => {
                    grant_flags::GRANTER_COUNTERS
                }
                _ => return Err("engine:entry grant".into()),
            };
            // Wrong compile (CR 614.1c): the amount is dropped, one counter.
            if crate::toggle::on("granter-amount-dropped") {
                own = 0;
            }
            (1, 0, 0)
        }
        Value::Fixed(n) => (
            u8::try_from(*n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or("engine:entry grant")?,
            0,
            0,
        ),
        Value::Count(set) => {
            let (types, subtype) = over_battlefield(set, st)?;
            (1, types, subtype)
        }
        _ => return Err("engine:entry grant".into()),
    };
    Ok(Grant {
        types_any: who.types_any,
        subtype: who.subtype,
        counter,
        n,
        per_types,
        per_subtype,
        by,
        becomes: None,
        flags: own
            | if who.chosen {
                grant_flags::CHOSEN_TYPE
            } else {
                0
            }
            // CR 111.1, 614.12: "nontoken creatures" skip a token as it enters.
            | if who.nontoken {
                grant_flags::NONTOKEN
            } else {
                0
            },
    })
}

/// The types and the subtype of the permanents `set` counts, those its controller controls (CR 614.12).
fn over_battlefield(set: &ObjSet, st: &Subtypes) -> Result<(u16, u16), Refusal> {
    let ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    } = set
    else {
        return Err("engine:entry grant".into());
    };
    let per = grant_filter(filter, true, st)?;
    // The counted permanent's test is a printed subtype or card type;
    // the chosen type is only the entering object's (CR 607.2).
    let none = per.subtype == 0 && per.types_any == 0;
    if per.nontoken || per.other || per.chosen || none {
        return Err("engine:entry grant".into());
    }
    Ok((per.types_any, per.subtype))
}

impl super::Rows {
    /// Adds the grants of what `x` makes of others as they enter, their effects added to `spell`, the
    /// table of the face's own effects (CR 614.1c, 614.12).
    pub(crate) fn others_become(
        &mut self,
        x: &gx_ir::enter::Entry,
        st: &Subtypes,
        (spell, filters): (
            &mut crate::effects::Table,
            &mut Vec<gx_prog::filter::Filter>,
        ),
    ) -> Result<(), Refusal> {
        for b in &x.becomes {
            let part = crate::effects::others_enter(&b.effect, st, spell)?;
            self.grant(becomes(b, part, st, filters)?)?;
        }
        Ok(())
    }

    /// Adds the ability that the object enters with, its row to `granted` and its effect to `spell`, the table of the
    /// face's own effects; then puts each of the entry's two clauses where its test is read (CR 614.1c, 702.33d).
    pub(crate) fn enters_with(
        &mut self,
        x: &gx_ir::enter::Entry,
        st: &Subtypes,
        (spell, granted): (
            &mut crate::effects::Table,
            &mut Vec<crate::layout::granted::Granted>,
        ),
    ) -> Result<(), Refusal> {
        let ability = |(when, a): &(Option<gx_ir::flow::Cond>, Box<gx_ir::ability::Ability>)| {
            crate::routine::linked::refuse_given(a, st)?;
            let test = when.as_ref().map(|c| super::tests(c, st)).transpose();
            test.map(|t| (t, Change::GrantAbility(a.clone())))
        };
        let mut gains: Vec<_> = x.with.iter().map(ability).collect::<Result<_, _>>()?;
        if let (Some(k), Some(test)) = (&x.gives, super::clause(x, st)?)
            && self.gives_if != Some(test)
        {
            gains.push((Some([test, Cond::NONE]), Change::GrantKeyword(k.clone())));
        }
        // "If you do, it gains haste until end of turn": of the copy alone, which is under no other test.
        let of_copy = x.copy.iter().flat_map(|c| &c.gains);
        gains.extend(of_copy.map(|c| (None, Change::GrantKeyword(c.clone()))));
        for (test, change) in gains {
            let test = match test {
                Some([k, Cond::NONE]) => Some(k),
                None => None,
                Some(_) => return Err("engine:enter ability".into()),
            };
            let part = crate::effects::enters_with(change, st, spell, granted)?;
            if self.with.replace((test, part)).is_some() {
                return Err("engine:enter ability twice".into());
            }
        }
        self.clauses()
    }

    /// The entry reads the ability's test with pair 0 if that has one of its own, and the keyword's with pair 1.
    fn clauses(&mut self) -> Result<(), Refusal> {
        let refuse = || Err("engine:enter ability".into());
        if self.copy.is_some() && self.with.is_none_or(|w| w.0.is_none()) {
            return Ok(());
        }
        let own = [&self.counted, &self.counted_too, &self.devours, &self.copy];
        let alone = own.iter().all(|c| c.is_none()) && self.tapped_if.is_none();
        let Some(first) = self.pair0_test else {
            let Some((test, _)) = self.with else {
                return Ok(());
            };
            // With no counter under it, the test is the ability's alone.
            if self.pair1_if.is_none() && self.counters[1].0 == 0 && self.either.is_none() {
                self.pair1_if = test;
            }
            return if alone && self.pair1_if == test {
                Ok(())
            } else {
                refuse()
            };
        };
        if !alone || self.either.is_some() {
            return refuse();
        }
        if self.with.is_some_and(|w| w.0 != Some(first)) || self.gives_if == Some(first) {
            self.counters.swap(0, 1);
            self.pair0_test = self.pair1_if.replace(first);
        }
        let with = self.with.is_none_or(|w| w.0 == self.pair0_test);
        let gives = self.gives_if.is_none() || self.gives_if == self.pair1_if;
        if with && gives { Ok(()) } else { refuse() }
    }
}

/// The grant of `b`, its effect the one that starts at part `part` of the face's own routine, whose number
/// the program's link writes (CR 614.1c, 614.12).
fn becomes(
    b: &gx_ir::enter::Becomes,
    part: u8,
    st: &Subtypes,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<Grant, Refusal> {
    let who = match grant_filter(&b.who, false, st) {
        Ok(who) if !who.other && !who.chosen => who,
        _ => filter_row(&b.who, st, filters)?,
    };
    Ok(Grant {
        types_any: who.types_any,
        subtype: who.subtype,
        flags: grant_flags::NONTOKEN * u8::from(who.nontoken),
        becomes: Some((0, part)),
        ..Grant::NONE
    })
}

/// Whether `e` is the granter's toughness or its counters of the kind it gives, which the flags of a
/// grant say.
fn reads_granter(e: &Expr, kind: gx_ir::effect::Counter) -> bool {
    match e {
        Expr::Of(Prop::Toughness, ObjRef::Source) => true,
        Expr::CountersOn(Some(k), ObjRef::Source) => *k == kind,
        _ => false,
    }
}

/// The amount `n` as an entry of its own counts it ([`gx_prog::enter::counted`]; CR 614.1c, 614.12),
/// over the granter's controller, and the granter's own power as the greatest of that one object (CR 208.1).
fn counted(n: &Value, st: &Subtypes, watches: &mut Vec<Watch>) -> Result<Cond, Refusal> {
    let row = |mode, filter, value| Cond {
        kind: cond::COUNT,
        cmp: mode,
        filter,
        value,
    };
    if let Value::Expr(e) = n
        && **e == Expr::Of(Prop::Power, ObjRef::Source)
    {
        let own = Filter::SameObject(ObjRef::Source);
        let f = crate::filter::compile(&own, crate::filter::Site::Other, st)?;
        return Ok(row(counts::MAX_POWER, f, 0));
    }
    if let Some(c) = super::over_objects(n, 1, true, st) {
        return c;
    }
    // CR 601.2h, 614.12: a fact of the spell that what enters was, else one of the granter's controller.
    let (mode, arg) = match of_spell(n, ObjRef::EventSubject, st)? {
        Some(f) => f,
        None => player_fact(n, watches, st)?.ok_or("engine:entry grant")?,
    };
    Ok(row(mode, gx_prog::filter::Filter::ANY, arg as i16))
}

/// What a type and a subtype can't say, as a filter row of the face (CR 614.1c, 614.12): the
/// objects its controller will control only, and no choice its granter made (CR 607.2).
fn filter_row(
    f: &Filter,
    st: &Subtypes,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<Who, Refusal> {
    if !yours(f) {
        return Err("engine:entry grant".into());
    }
    if !as_it_enters(f) {
        return Err("engine:entry grant filter".into());
    }
    let code = ProgFilters::new(st, filters).entering(f)?;
    if filters
        .last()
        .is_none_or(gx_prog::filter::Filter::reads_chosen)
    {
        return Err("engine:entry grant chosen".into());
    }
    Ok(Who {
        types_any: 0,
        subtype: code,
        chosen: false,
        nontoken: false,
        other: false,
    })
}

/// Whether `f` holds only for what its controller controls.
fn yours(f: &Filter) -> bool {
    match f {
        Filter::AllOf(all) => all.iter().any(yours),
        f => *f == Filter::Controller(Relation::You),
    }
}

/// Whether every part of `f` is one the engine reads for an object that is still to enter: its
/// characteristics, who will control it, whether it is a token or face down, and the zone its spell was
/// cast from (CR 614.12, 601.2a).
fn as_it_enters(f: &Filter) -> bool {
    match f {
        Filter::AllOf(all) | Filter::AnyOf(all) => all.iter().all(as_it_enters),
        Filter::Not(f) => as_it_enters(f),
        // What enters the battlefield is a permanent.
        Filter::Permanent
        | Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        // A choice its granter made refuses by its own name in `filter_row`.
        | Filter::ChosenColour
        | Filter::Token
        | Filter::FaceDown
        | Filter::CastFrom(_)
        // A card's own, which no effect gives or takes (CR 716.2).
        | Filter::HasFamily(KeywordFamily::Adventure)
        | Filter::Owner(Relation::You)
        | Filter::Controller(Relation::You)
        | Filter::SameObject(ObjRef::Source)
        | Filter::Compare(Prop::ManaValue, _, Value::Fixed(_)) => true,
        _ => false,
    }
}

/// The tally a grant reads: the creatures that died under the controller's
/// control, or the life lost or the damage taken (these only beside an opponent).
fn tally_id(h: gx_ir::arith::History) -> Result<u16, Refusal> {
    use gx_ir::arith::History;
    match h {
        History::CreatureDiedControlled | History::LifeLost | History::DamageTaken => {
            crate::routine::m1p::history::id(h)
        }
        _ => Err("engine:entry grant".into()),
    }
}

/// The tally id a grant's amount reads (CR 500.4): the controller's own tally of the creatures that
/// died under their control, or, for "as long as an opponent lost life this turn" (CR 102.2, 119.3),
/// the life lost by some opponent, as `Value::When` of a count at least 1.
fn tally(v: &Value) -> Result<u16, Refusal> {
    match v {
        Value::Expr(e) => match &**e {
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), h) => tally_id(*h),
            _ => Err("engine:entry grant".into()),
        },
        Value::When(c, _) => match &**c {
            C::OpponentHistory(h, Cmp::Ge, Value::Fixed(1)) => {
                Ok(tally_id(*h)? | gx_prog::spell::tally::ANY_OPPONENT)
            }
            _ => Err("engine:entry grant".into()),
        },
        _ => Err("engine:entry grant".into()),
    }
}

/// The number of [`gx_prog::enter::under`] for the counters `v` that a spell is given to enter with, when
/// they stand under a condition (CR 614.12, 702.54a); `None` for any other amount.
pub(crate) fn under(v: &Value) -> Result<Option<u16>, Refusal> {
    if !matches!(v, Value::When(..)) {
        return Ok(None);
    }
    let packed = gx_prog::enter::under::pack(tally_n(v)?, tally(v)?);
    packed.map(Some).ok_or_else(|| "engine:entry grant".into())
}

/// The counters a `Value::When` grant adds while its condition holds.
fn tally_n(v: &Value) -> Result<u8, Refusal> {
    match v {
        Value::When(_, n) => match **n {
            Value::Fixed(n) => u8::try_from(n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| "engine:entry grant".into()),
            _ => Err("engine:entry grant".into()),
        },
        _ => Err("engine:entry grant".into()),
    }
}
