//! `gx-compile::enter`: how a permanent enters the battlefield (CR 614.1c,
//! 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`).
//!
//! Every `Ability::Enter` of a face folds into one [`Rows`]: tapped, and up
//! to two counter kinds, each a fixed amount or the X its spell was cast
//! with (CR 107.3m), or counting the cards of a graveyard you own that pass a
//! filter as it enters ("a +1/+1 counter for each Zombie card in your
//! graveyard", CR 122.6, 614.1c; [`Rows::counted`], counter pair 0). Two entries of one kind and amount form add up; a
//! third counter kind refuses `engine:enter counters`. An entry that chooses
//! a creature type, a colour (CR 614.1c, 205.3m, 105.1) or between two words
//! with no rules meaning (CR 614.12b, 607.2f) sets its choice flag; a face
//! that chooses two different things refuses `engine:enter choices`.
//!
//! A conditional counter amount (`Value::When`: "if it was kicked, it enters
//! with two +1/+1 counters", CR 702.33d, 608.2c) folds its condition the
//! same way into counter pair 1's test ([`Rows::pair1_if`]); the amount is a
//! constant.
//!
//! An entry that is tapped when a condition holds ("enters tapped unless you
//! control ...", CR 614.1c) folds its condition into one
//! [`gx_prog::spell::Cond`] exactly as a trigger's intervening "if" does
//! (`routine::trigger_cond`): a count of battlefield objects passing a
//! filter compared with a number, `Not` inverting the comparison. "Unless
//! you control A or B" is two such tests (both must hold for it to enter
//! tapped). A condition that does not fold refuses `engine:enter condition
//! <kind>`.

use crate::filter::{Refusal, Site, Subtypes, type_bit};
use crate::routine::{set_filter, trigger_cond};
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::{Choose, Entry, Grant as IrGrant};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::Value;
use gx_prog::enter::{Grant, copy, grant_flags};
use gx_prog::spell::{Cond, cond};

/// Maximum entering-counter grants compiled on one face.
const MAX_GRANTS: usize = 2;

/// A face's entry rows: tapped, (counter id, amount, amount is X) pairs,
/// and entering-counter grants for other permanents its controller puts onto
/// the battlefield (CR 614.1c, 614.12).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It enters tapped when both hold (CR 614.1c, 614.12).
    pub tapped_if: Option<[Cond; 2]>,
    /// A reveal land's test that a card can be revealed (CR 614.1c, 614.12,
    /// 701.20a; `gx_prog::enter::Entry::reveal`).
    pub reveal: Option<Cond>,
    /// Up to two counter pairs (CR 122.6); id 0 is an empty pair.
    pub counters: [(u8, u8, bool); 2],
    /// Counter pair 0's amount is the number of cards passing this test as it
    /// enters (CR 122.6, 614.1c, 614.12; `gx_prog::enter::Entry::counted`).
    pub counted: Option<Cond>,
    /// Entering-counter grants for other permanents its controller puts onto
    /// the battlefield (CR 614.1c, 614.12; at most two per face).
    pub grants: Vec<Grant>,
    /// Its controller chooses a creature type, a colour or between two words
    /// as it enters (CR 614.1c, 614.12, 614.12b):
    /// [`gx_prog::enter::flags::CHOOSE_TYPE`], `CHOOSE_COLOUR` or
    /// `CHOOSE_WORD`; at most one choice per face.
    pub choose: Option<Choose>,
    /// Counter pair 1 is added only when this test holds as it enters
    /// ([`gx_prog::enter::Entry::pair1_if`]; CR 608.2c, 614.1c, 614.12).
    pub pair1_if: Option<Cond>,
    /// It has an echo trigger ([`is_echo`]): its echo is due whenever it
    /// comes under a player's control (CR 702.30a,
    /// [`gx_prog::enter::flags::ECHO`]).
    pub echo: bool,
    /// It enters prepared (CR 723.3a, 614.1c; `Ability::EntersPrepared`).
    pub prepared: bool,
    /// Its day and night keyword ([`gx_prog::enter::bound`]; CR 702.145a).
    pub bound: u8,
    /// It may enter as a copy of a permanent that passes this test
    /// ([`gx_prog::enter::Entry::copy`]; CR 614.1c, 707.2).
    pub copy: Option<Cond>,
}

/// Whether a triggered ability's body is an echo trigger (its leading
/// intervening "if" is `Cond::EchoDue`), so its face enters with
/// [`gx_prog::enter::flags::ECHO`] (CR 702.30a). A wrong compile (test-only
/// toggle) never sets the flag.
pub fn is_echo(b: &gx_ir::effect::Body) -> bool {
    matches!(
        b.effects.first(),
        Some(gx_ir::effect::Effect::Intervening(
            gx_ir::flow::Cond::EchoDue
        ))
    ) && !crate::toggle::on("echo-entry-flag-dropped")
}

impl Rows {
    /// The program record ([`gx_prog::enter::Entry`]).
    pub fn entry(&self) -> gx_prog::enter::Entry {
        use gx_prog::enter::flags;
        let [(i0, n0, x0), (i1, n1, x1)] = self.counters;
        let mut f = 0;
        let conds = match self.tapped_if {
            Some(c) if !self.tapped => {
                f |= flags::TAPPED_IF;
                c
            }
            _ => [Cond::NONE; 2],
        };
        for (on, bit) in [
            (self.tapped, flags::TAPPED),
            (x0, flags::X0),
            (x1, flags::X1),
            (self.echo, flags::ECHO),
        ] {
            if on {
                f |= bit;
            }
        }
        match self.choose {
            Some(Choose::CreatureType) => f |= flags::CHOOSE_TYPE,
            Some(Choose::Colour | Choose::ColourExcept(_)) => f |= flags::CHOOSE_COLOUR,
            Some(Choose::Word(_)) => f |= flags::CHOOSE_WORD,
            Some(Choose::Riot | Choose::Unleash | Choose::Devour(_) | Choose::Amplify(_))
            | None => {}
        }
        // A counted pair 0 is marked by `conds[1]` (`Entry::counted`).
        let mut conds = conds;
        if let Some(c) = self.counted {
            conds[1] = c;
        }
        gx_prog::enter::Entry {
            flags: f,
            counters: [(i0, n0), (i1, n1)],
            conds,
            // CR 208.2b: no gx_ir entry carries a size choice yet.
            sizes: [None; 2],
            riot: self.choose == Some(Choose::Riot),
            reveal: self.reveal.unwrap_or(Cond::NONE),
            unleash: self.choose == Some(Choose::Unleash),
            devour: pick_counters(self.choose).0,  // CR 702.82a
            amplify: pick_counters(self.choose).1, // CR 702.38a
            prepared: self.prepared,               // CR 723.3a
            bound: self.bound,                     // CR 702.145a
            copy: self.copy.unwrap_or(Cond::NONE),
            pair1_if: self.pair1_if.unwrap_or(Cond::NONE),
            // CR 105.1: the colour it may not choose, as its index plus 1.
            except: match self.choose {
                Some(Choose::ColourExcept(c))
                    if !crate::toggle::on("enter-excluded-colour-offered") =>
                {
                    c as u8 + 1
                }
                _ => 0,
            },
        }
    }
}

/// The counters each pick earns, as (devour, amplify) (CR 702.82a, 702.38a).
const fn pick_counters(c: Option<Choose>) -> (u8, u8) {
    match c {
        Some(Choose::Devour(n)) => (n, 0),
        Some(Choose::Amplify(n)) => (0, n),
        _ => (0, 0),
    }
}

/// CR 614.1c, 707.5: the "may enter as a copy" choice compiles to one filter row, once per card.
fn copy_row(c: &gx_ir::enter::CopyEntry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    if rows.copy.is_some() {
        return Err("engine:enter copy twice".into());
    }
    let filter = crate::filter::compile(&c.filter, Site::Other, st)?;
    if filter.reads_attached() || filter.reads_chosen() {
        return Err("engine:enter copy filter".into());
    }
    rows.copy = Some(Cond {
        kind: cond::COUNT,
        filter,
        value: (copy::TAPPED * i16::from(c.tapped))
            | (copy::HASTE * i16::from(c.haste))
            | (copy::UNTIL_END_OF_TURN * i16::from(c.until_end_of_turn)),
        ..Cond::NONE
    });
    Ok(())
}

/// Compiles the entry `e` into `rows`.
pub fn row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    rows.tapped |= e.tapped;
    // CR 732.1, 614.1c: it names the designation as it enters, when neither.
    match e.neither_becomes {
        Some(gx_ir::flow::DayNight::Day) => rows.bound |= gx_prog::enter::bound::NEITHER_DAY,
        Some(gx_ir::flow::DayNight::Night) => rows.bound |= gx_prog::enter::bound::NEITHER_NIGHT,
        Some(gx_ir::flow::DayNight::Neither) => return Err("engine:enter becomes neither".into()),
        None => {}
    }
    if let Some(c) = e.choose {
        // CR 702.136b: each riot instance chooses separately; one mark holds
        // one choice, so a second instance refuses rather than folding in.
        if c == Choose::Riot && rows.choose == Some(Choose::Riot) {
            return Err("engine:enter riot twice".into());
        }
        // CR 702.38b: one pick list holds one instance, so a second refuses.
        let pick = matches!(c, Choose::Devour(_) | Choose::Amplify(_));
        if rows.choose.is_some_and(|x| x != c || pick) {
            return Err("engine:enter choices".into());
        }
        rows.choose = Some(c);
    }
    if let Some(c) = &e.copy {
        copy_row(c, st, rows)?;
    }
    if let Some(c) = &e.reveal {
        let [k, rest] = tests(c, st)?;
        if rest.kind != cond::NONE || k.kind != cond::COUNT {
            return Err("engine:enter reveal".into());
        }
        if rows.reveal.is_some() {
            return Err("engine:enter reveal twice".into());
        }
        rows.reveal = Some(k);
    }
    if let Some(c) = &e.tapped_if {
        let k = tests(c, st)?;
        if rows.counted.is_some() {
            return Err("engine:enter counted twice".into());
        }
        if rows.tapped_if.is_some_and(|x| x != k) {
            return Err("engine:enter condition twice".into());
        }
        rows.tapped_if = Some(k);
    }
    for (k, n) in &e.counters {
        let id = counter_id(*k)?;
        if let Value::When(c, n) = n {
            gated(rows, id, c, n, st)?;
            continue;
        }
        if let Value::Count(set) = n {
            counted(rows, id, set, st, gx_prog::enter::counted::COUNT)?;
            continue;
        }
        // CR 122.6, 614.1c: the sum of two counts, as "for each other Zombie you
        // control and each Zombie card in your graveyard".
        if let Value::Expr(x) = n
            && let gx_ir::arith::Expr::Add(Value::Count(a), Value::Count(b)) = &**x
        {
            counted_sets(rows, id, &[&**a, &**b], st, gx_prog::enter::counted::COUNT)?;
            continue;
        }
        // CR 208.1, 614.12: "the greatest power among other creatures you control".
        if let Value::Expr(x) = n
            && let gx_ir::arith::Expr::Most(gx_ir::filter::Prop::Power, set) = &**x
        {
            counted(rows, id, set, st, gx_prog::enter::counted::MAX_POWER)?;
            continue;
        }
        if let Some((mode, arg)) = spell_fact(n) {
            counted_mode(rows, id, mode, arg)?;
            continue;
        }
        let (n, x) = match n {
            Value::Fixed(n) => (
                u8::try_from(*n)
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or("engine:enter counter amount")?,
                false,
            ),
            Value::X => (0, true),
            _ => return Err("engine:enter counter amount".into()),
        };
        add(rows, id, n, x)?;
    }
    for g in &e.grants {
        if rows.grants.len() >= MAX_GRANTS {
            return Err("engine:entry grants".into());
        }
        rows.grants.push(compile_grant(g, st)?);
    }
    Ok(())
}

/// Counter pair 0 of `rows` counts the cards of a graveyard its controller
/// owns that pass the set's filter, or the permanents of a battlefield set
/// (CR 122.6, 614.1c, 614.12); with `mode` [`gx_prog::enter::counted::MAX_POWER`]
/// (battlefield only) it is the greatest power among them (CR 208.1).
/// Another zone, another player's graveyard, an excluded object other than
/// the source on the battlefield, or a filter that reads the source's own
/// state refuses `engine:enter counted ...`.
fn counted(rows: &mut Rows, id: u8, set: &ObjSet, st: &Subtypes, mode: u8) -> Result<(), Refusal> {
    counted_sets(rows, id, &[set], st, mode)
}

/// One counted set's IR filter, zone included: a graveyard its controller
/// owns (only when `mode` counts objects) or a battlefield set, with the
/// source's own exclusion dropped there (CR 614.12: it is not on the
/// battlefield as it enters).
fn counted_part(set: &ObjSet, mode: u8) -> Result<Filter, Refusal> {
    let battlefield = match set {
        ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            ..
        } if mode == gx_prog::enter::counted::COUNT => false,
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        } => true,
        _ => return Err("engine:enter counted set".into()),
    };
    let (f, excluded) = set_filter(set)?;
    let source_only = excluded.iter().all(|o| *o == ObjRef::Source) && battlefield;
    if !excluded.is_empty() && !source_only {
        return Err("engine:enter counted filter".into());
    }
    Ok(f)
}

/// [`counted`] over one set or the sum of two ("for each other Zombie you
/// control and each Zombie card in your graveyard", CR 122.6, 614.1c): the
/// zones differ, so the two sets are one filter of two arms, each naming its
/// zone, and no object passes both.
fn counted_sets(
    rows: &mut Rows,
    id: u8,
    sets: &[&ObjSet],
    st: &Subtypes,
    mode: u8,
) -> Result<(), Refusal> {
    let mut arms = Vec::new();
    for set in sets {
        arms.push(counted_part(set, mode)?);
    }
    if rows.counted.is_some() || rows.counters[0].0 != 0 || rows.tapped_if.is_some() {
        return Err("engine:enter counted twice".into());
    }
    // Wrong on purpose under a toggle (CR 122.6): one arm of the sum is dropped.
    if crate::toggle::on("enter-sum-first-arm") {
        arms.truncate(1);
    } else if crate::toggle::on("enter-sum-second-arm") && arms.len() == 2 {
        arms.remove(0);
    }
    let f = if arms.len() == 1 {
        arms.remove(0)
    } else {
        Filter::AnyOf(arms)
    };
    let filter = crate::filter::compile(&f, Site::Other, st)?;
    if filter.reads_attached() || filter.reads_chosen() {
        return Err("engine:enter counted filter".into());
    }
    rows.counters[0] = (id, 0, false);
    rows.counted = Some(Cond {
        kind: cond::COUNT,
        filter,
        cmp: mode,
        ..Cond::NONE
    });
    Ok(())
}

/// The counted mode and mana query byte of an amount that reads a fact of the
/// entering permanent's spell or of the turn: times kicked (CR 702.33d), the
/// damage dealt to the opponents (CR 702.54b), or mana and colours spent
/// (CR 601.2h, 702.44a).
fn spell_fact(n: &Value) -> Option<(u8, u8)> {
    use gx_ir::arith::{Expr, History};
    use gx_prog::enter::counted;
    use gx_prog::filter::mana_spent;
    let Value::Expr(x) = n else {
        return matches!(n, Value::Kicks).then_some((counted::KICKS, 0));
    };
    match &**x {
        Expr::TurnHistory(PlayerSet::Opponents(PlayerRef::You), History::DamageTaken) => {
            Some((counted::OPP_DAMAGE, 0))
        }
        Expr::ManaSpent(ObjRef::Source, mask) => Some((counted::MANA_SPENT, *mask)),
        Expr::ManaSpentColours(ObjRef::Source) => Some((counted::MANA_SPENT, mana_spent::COLOURS)),
        Expr::ManaSpentMaxColour(ObjRef::Source) => {
            Some((counted::MANA_SPENT, mana_spent::MAX_COLOUR))
        }
        _ => None,
    }
}

/// Counter pair 0 of `rows` reads a fact of the entering permanent's spell:
/// mana spent (`counted::MANA_SPENT`, CR 601.2h, 614.1c, 702.44a) or times
/// kicked (`counted::KICKS`, CR 702.33d), `arg` the mana query byte.
fn counted_mode(rows: &mut Rows, id: u8, mode: u8, arg: u8) -> Result<(), Refusal> {
    if rows.counted.is_some() || rows.counters[0].0 != 0 || rows.tapped_if.is_some() {
        return Err("engine:enter counted twice".into());
    }
    rows.counters[0] = (id, 0, false);
    rows.counted = Some(Cond {
        kind: cond::COUNT,
        filter: gx_prog::filter::Filter::ANY,
        cmp: mode,
        value: i16::from(arg),
    });
    Ok(())
}

fn counter_id(k: Counter) -> Result<u8, Refusal> {
    crate::routine::counter::of(k)
}

/// What a grant's filter names: the entering object's card types, its subtype,
/// and whether that subtype is the granter's chosen creature type (CR 607.2,
/// 205.3m) rather than a printed one.
struct Who {
    types_any: u16,
    subtype: u16,
    chosen: bool,
    /// "That aren't tokens": a card entering only (CR 111.1).
    nontoken: bool,
    /// "Other than this": the granter itself, which is never entering as the
    /// grant is read (CR 614.12), so it adds no test.
    other: bool,
}

/// Collects atoms of an entry-grant filter (`AllOf` of at most one `Type`,
/// at most one `Subtype` or `ChosenType`, and `Controller(You)`, plus optional
/// `Permanent` when `allow_permanent`).
fn collect_grant_atoms(
    items: &[Filter],
    allow_permanent: bool,
    st: &Subtypes,
    who: &mut Who,
    you: &mut bool,
) -> Result<(), Refusal> {
    for atom in items {
        match atom {
            Filter::AllOf(inner) => {
                collect_grant_atoms(inner, allow_permanent, st, who, you)?;
            }
            Filter::Permanent if allow_permanent => {}
            Filter::Type(t) => {
                if who.types_any != 0 {
                    return Err("engine:entry grant".into());
                }
                who.types_any = 1u16 << type_bit(*t);
            }
            Filter::Subtype(s) => {
                if who.subtype != 0 || who.chosen {
                    return Err("engine:entry grant".into());
                }
                who.subtype = st.id(s)?;
            }
            // "Other creatures of the chosen type" (CR 614.1c): the grant
            // names no subtype, so the engine reads the granter's mark
            // (`gx_prog::enter::grant_flags::CHOSEN_TYPE`, CR 607.2).
            Filter::ChosenType => {
                if who.subtype != 0 || who.chosen {
                    return Err("engine:entry grant".into());
                }
                who.chosen = true;
            }
            Filter::Controller(Relation::You) => *you = true,
            Filter::Not(n) if matches!(**n, Filter::Token) => who.nontoken = true,
            Filter::Not(n) if matches!(**n, Filter::SameObject(ObjRef::Source)) => {
                who.other = true;
            }
            // A grant's program record carries a creature type, never the
            // granter's chosen colour: refused until it can.
            Filter::ChosenColour => {
                return Err("engine:entry grant chosen".into());
            }
            _ => return Err("engine:entry grant".into()),
        }
    }
    Ok(())
}

/// Extracts the [`Who`] of a grant's `AllOf` filter.
fn grant_filter(f: &Filter, allow_permanent: bool, st: &Subtypes) -> Result<Who, Refusal> {
    let Filter::AllOf(items) = f else {
        return Err("engine:entry grant".into());
    };
    let mut who = Who {
        types_any: 0,
        subtype: 0,
        chosen: false,
        nontoken: false,
        other: false,
    };
    let mut you = false;
    collect_grant_atoms(items, allow_permanent, st, &mut who, &mut you)?;
    if !you {
        return Err("engine:entry grant".into());
    }
    Ok(who)
}

/// Compiles one IR [`IrGrant`] into a program [`Grant`] (CR 614.1c, 614.12).
fn compile_grant(g: &IrGrant, st: &Subtypes) -> Result<Grant, Refusal> {
    let who = grant_filter(&g.who, false, st)?;
    if who.nontoken || who.other {
        return Err("engine:entry grant".into());
    }
    let counter = counter_id(g.counter)?;
    let (n, per_types, per_subtype) = match &g.amount {
        Value::Fixed(n) => (
            u8::try_from(*n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or("engine:entry grant")?,
            0,
            0,
        ),
        Value::Count(set) => {
            let ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            } = &**set
            else {
                return Err("engine:entry grant".into());
            };
            let per = grant_filter(filter, true, st)?;
            if per.nontoken || per.other {
                return Err("engine:entry grant".into());
            }
            // The counted permanent's test is a printed subtype or card type;
            // the chosen type is only the entering object's (CR 607.2).
            if per.chosen || (per.subtype == 0 && per.types_any == 0) {
                return Err("engine:entry grant".into());
            }
            (1, per.types_any, per.subtype)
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
        flags: if who.chosen {
            grant_flags::CHOSEN_TYPE
        } else {
            0
        },
    })
}

/// The [`grant_flags`] bit of a granted "as it enters" choice (riot, unleash,
/// read ahead), `None` for any other change.
fn choice_flag(c: &gx_ir::change::Change) -> Option<u8> {
    use gx_ir::ability::Ability;
    use gx_ir::change::Change;
    use gx_ir::keyword::Keyword;
    let Change::GrantAbility(a) = c else {
        return None;
    };
    match &**a {
        Ability::Enter(e)
            if **e
                == Entry {
                    choose: e.choose,
                    ..Entry::default()
                } =>
        {
            match e.choose {
                Some(Choose::Riot) => Some(grant_flags::RIOT),
                Some(Choose::Unleash) => Some(grant_flags::UNLEASH),
                _ => None,
            }
        }
        Ability::Keyword(Keyword::ReadAhead) => Some(grant_flags::READ_AHEAD),
        _ => None,
    }
}

/// A static giving the objects its controller puts onto the battlefield an
/// "as it enters" choice (CR 113.10, 614.1c): riot, unleash or read ahead, as
/// one entry grant of the granter's face. `None` when `s` is no such static.
pub fn choice_grant(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    (rows, combat): (&mut Rows, &mut Vec<gx_prog::combat::Check>),
) -> Option<Result<(), Refusal>> {
    let gx_ir::statics::Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }) = &s.scope
    else {
        return None;
    };
    let flags: Vec<u8> = s.changes.iter().map_while(choice_flag).collect();
    if flags.is_empty() || flags.len() != s.changes.len() {
        return None;
    }
    Some((|| {
        if s.cond.is_some() {
            return Err("engine:entry grant".into());
        }
        let who = grant_filter(filter, true, st)?;
        if who.chosen {
            return Err("engine:entry grant".into());
        }
        for f in flags {
            // Wrong compile (CR 113.10, 614.1c): the grant is dropped.
            if crate::toggle::on("granted-choice-dropped") {
                continue;
            }
            if rows.grants.len() >= MAX_GRANTS {
                return Err("engine:entry grants".into());
            }
            // Riot and unleash add the +1/+1 counter their answer may drop; read
            // ahead adds none (the Saga's lore counter is raised).
            let (counter, n) = if f == grant_flags::READ_AHEAD {
                (0, 1)
            } else {
                (counter_id(Counter::PlusOne)?, 1)
            };
            // Wrong compile (CR 702.98a): the bar on blocking is dropped.
            if f == grant_flags::UNLEASH && !crate::toggle::on("granted-unleash-bar-dropped") {
                combat.push(crate::combat::unleash_bar(
                    filter,
                    counter_id(Counter::PlusOne)?,
                    st,
                )?);
            }
            rows.grants.push(Grant {
                types_any: who.types_any,
                subtype: who.subtype,
                counter,
                n,
                per_types: 0,
                per_subtype: 0,
                flags: f | if who.nontoken {
                    grant_flags::NONTOKEN
                } else {
                    0
                },
            });
        }
        Ok(())
    })())
}

/// Counter pair 1 of `rows` is `n` counters of `id` added only when `c`
/// holds as it enters ("if it was kicked, it enters with two +1/+1
/// counters", CR 702.33d, 608.2c, 614.1c, 614.12). The test is the
/// intervening "if" fold ([`tests`]) and must be one test. Two conditional
/// amounts of one kind and test add up; another test, kind or a taken pair 1
/// refuses `engine:enter counters`, an amount other than a constant
/// `engine:enter counter amount`.
fn gated(rows: &mut Rows, id: u8, c: &C, n: &Value, st: &Subtypes) -> Result<(), Refusal> {
    let n = match n {
        Value::Fixed(n) => u8::try_from(*n).ok().filter(|&n| n > 0),
        _ => None,
    }
    .ok_or("engine:enter counter amount")?;
    let [k, rest] = tests(c, st)?;
    if rest != Cond::NONE {
        return refuse("Any");
    }
    let p = &mut rows.counters[1];
    match rows.pair1_if {
        Some(x) if x == k && p.0 == id && !p.2 => {
            p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        }
        None if p.0 == 0 => {
            *p = (id, n, false);
            rows.pair1_if = Some(k);
        }
        _ => return Err("engine:enter counters".into()),
    }
    Ok(())
}

/// Adds `n` (or X) counters of `id` to the first pair of that id and form,
/// else to the first empty pair; a conditional pair 1 ([`gated`]) is never
/// one of them.
fn add(rows: &mut Rows, id: u8, n: u8, x: bool) -> Result<(), Refusal> {
    // A counted pair 0 takes no fixed amount (`Rows::counted`).
    let skip = usize::from(rows.counted.is_some());
    let take = if rows.pair1_if.is_some() { 1 } else { 2 };
    if let Some(p) = rows
        .counters
        .iter_mut()
        .take(take)
        .skip(skip)
        .find(|p| !x && !p.2 && p.0 == id)
    {
        p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        return Ok(());
    }
    let free = rows
        .counters
        .iter_mut()
        .take(take)
        .skip(skip)
        .find(|p| p.0 == 0)
        .ok_or("engine:enter counters")?;
    *free = (id, n, x);
    Ok(())
}

/// The refusal for a condition `kind` an entry cannot test.
fn refuse<T>(kind: &str) -> Result<T, Refusal> {
    Err(format!("engine:enter condition {kind}"))
}

/// `c` as the tests an entry takes together (every one holds): the intervening
/// "if" fold for each ([`trigger_cond`]). "Unless you control A or B" is
/// `Not` of an `Any`, which holds exactly when no part does: one test per
/// part, each `Not` of the part. A filter's clauses are tried in order and
/// the first whose signature fits picks the atoms (`gx_prog::filter::test`),
/// so one filter cannot or together two subtype atoms of one signature ("an Island or
/// a Plains"): hence a test per part, two at most.
fn tests(c: &C, st: &Subtypes) -> Result<[Cond; 2], Refusal> {
    let one = |c: &C| {
        let b = Body {
            targets: Vec::new(),
            effects: vec![Effect::Intervening(c.clone())],
            ..Default::default()
        };
        trigger_cond(&b, st)
            .and_then(|row| {
                // A compound row keeps its members beside the row, which an
                // enter test has no place for (CR 603.4).
                match row.kind {
                    cond::ANY_OF => Err("engine:intervening if Any".to_string()),
                    cond::ALL_OF => Err("engine:intervening if All".to_string()),
                    _ => Ok(row),
                }
            })
            .map_err(|r| match r.strip_prefix("engine:intervening if ") {
                Some(kind) => format!("engine:enter condition {kind}"),
                None => r,
            })
    };
    if let C::Not(x) = c
        && let C::Any(v) = &**x
        && v.len() > 1
    {
        let [a, b] = v.as_slice() else {
            return refuse("Any");
        };
        let not = |x: &C| one(&C::Not(Box::new(x.clone())));
        return Ok([not(a)?, not(b)?]);
    }
    Ok([one(c)?, Cond::NONE])
}
