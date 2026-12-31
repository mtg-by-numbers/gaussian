//! Target and cost-leg compilation helpers for [`super::compile`].

use gx_ir::ability::{ActCond, Step};
use gx_ir::effect::{Body, Players, Target as IrTarget, TargetBase, TargetKind};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::modal::PickBy;
use gx_prog::spell::{self, On, seat, this};

use super::{MAX_TARGETS, Row, types};
use crate::filter::{self, Refusal, Site, Subtypes, zone_code};
use crate::routine;

pub(super) mod act_mode;
mod could;
mod craft_leg;
mod legs;
mod xtarget;
pub(crate) use legs::{
    ability_helpers, helpers, is_half_life, leg, leg_among, leg_x, mana_changes, part_reason,
    self_leaving_last, with_helpers, x_of,
};
pub(super) use legs::{
    announced, check_announced, check_counter_pick, check_group, check_untap, least_x,
};
pub(crate) use legs::{is_forage, sole};
pub(super) use xtarget::{ability_modal_targets, announces_x, has_x, records_x, trigger_targets};

pub(super) fn target(t: &IrTarget, site: Site, st: &Subtypes) -> Result<spell::Target, Refusal> {
    use types::{BATTLE, CREATURE, PLANESWALKER};
    let battlefield = 1u8 << zone_code(Zone::Battlefield);
    // "Target opponent" (CR 102.2, 115.1c): the flag bit in `types`.
    let opp = match t.players {
        Players::All => 0,
        Players::Opponents => spell::Target::OPPONENTS,
    };
    // CR 702.174m: a promised-only target is its plain base, marked.
    let (kind, gift_only) = match super::upto::plain(t.kind) {
        TargetKind::GiftOnly(b) => (base(b), true),
        k => (k, false),
    };
    // CR 702.33g: a kicked-only target is its plain base, marked.
    let (kind, kicked_only) = match kind {
        TargetKind::KickedOnly(b) => (base(b), true),
        k => (k, false),
    };
    // CR 702.33d: an unkicked-only target is its plain base, marked.
    let (kind, unkicked_only) = match kind {
        TargetKind::UnkickedOnly(b) => (base(b), true),
        k => (k, false),
    };
    // CR 118.9, 702.96a, 702.148a: an alternative-branch target compiles as its plain base.
    let kind = match kind {
        TargetKind::UnpaidAltOnly(b) | TargetKind::PaidAltOnly(b) => base(b),
        k => k,
    };
    let mut out = match kind {
        TargetKind::Player if t.filter == Filter::Any => spell::Target::plain(0, opp, true),
        TargetKind::Any if t.filter == Filter::Any => {
            spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        }
        // CR 115.1: "target permanent or player", whatever the permanent's type.
        TargetKind::Any if t.filter == Filter::Permanent => {
            spell::Target::plain(battlefield, opp, true)
        }
        // "Target player or planeswalker" and the like: a player, or an
        // any-target object that also passes the filter (CR 115.4, 115.1).
        TargetKind::Any => spell::Target {
            filter: filter::compile_with(&t.filter, site, st, filter::fills::TARGET)?,
            ..spell::Target::plain(battlefield, CREATURE | PLANESWALKER | BATTLE | opp, true)
        },
        TargetKind::Player => spell::Target {
            filter: super::quality::filter(&t.filter, site, st)?,
            ..spell::Target::plain(0, opp, true)
        },
        TargetKind::Object(_) | TargetKind::Either(..) | TargetKind::Among(_) => {
            let zones = match kind {
                TargetKind::Object(z) => 1 << zone_code(z),
                TargetKind::Either(a, b) => 1 << zone_code(a) | 1 << zone_code(b),
                TargetKind::Among(z) => z.iter().fold(0, |m, &z| m | 1 << zone_code(z)),
                _ => 0,
            };
            let (types, rem) = filter::peel_types(&t.filter);
            spell::Target {
                filter: filter::compile_with(&rem, site, st, filter::fills::TARGET)?,
                ..spell::Target::plain(zones, types, false)
            }
        }
        TargetKind::GiftOnly(_)
        | TargetKind::KickedOnly(_)
        | TargetKind::UnkickedOnly(_)
        | TargetKind::UnpaidAltOnly(_)
        | TargetKind::PaidAltOnly(_)
        | TargetKind::UpTo(..) => {
            unreachable!("unwrapped above")
        }
    };
    out.gift_only = gift_only;
    out.kicked_only = kicked_only;
    out.unkicked_only = unkicked_only;
    Ok(out)
}

/// The plain kind of a conditional target (CR 115.1).
fn base(b: TargetBase) -> TargetKind {
    match b {
        TargetBase::Player => TargetKind::Player,
        TargetBase::Object(z) => TargetKind::Object(z),
        TargetBase::Any => TargetKind::Any,
        TargetBase::Either(a, b) => TargetKind::Either(a, b),
    }
}

#[derive(Default)]
struct TargetOrder {
    gift: bool,
    unkicked: bool,
    kicked: bool,
    alt: bool,
}

impl TargetOrder {
    fn step(&mut self, x: &spell::Target, is_alt: bool, site: Site) -> Result<(), Refusal> {
        if is_alt && site != Site::SpellTarget {
            return Err("compile:alt target outside a spell".into());
        }
        self.alt |= is_alt;
        if (x.kicked_only || x.unkicked_only) && site != Site::SpellTarget {
            return Err("compile:kicked target outside a spell".into());
        }
        if x.kicked_only {
            self.kicked = true;
        } else if self.kicked {
            return Err("compile:kicked target order".into());
        }
        if x.unkicked_only {
            self.unkicked = true;
        } else if self.unkicked && !x.kicked_only && !x.gift_only && !is_alt {
            return Err("compile:kicked target order".into());
        }
        if x.gift_only {
            self.gift = true;
        } else if self.gift && !x.kicked_only {
            return Err("compile:gift target order".into());
        }
        Ok(())
    }

    fn finish(&self) -> Result<(), Refusal> {
        if self.gift && self.kicked {
            return Err("compile:kicked target with gift".into());
        }
        if self.alt && (self.gift || self.kicked || self.unkicked) {
            return Err("compile:alt target with conditional target".into());
        }
        Ok(())
    }
}

/// Compiles a target list, refusing a gift-only target before a plain one
/// (CR 702.174m, 601.2c), a kicked-only or unkicked-only target out of
/// `plain* -> unkicked_only* -> kicked_only*` order (a gift's for `kicked_only`) or outside a spell,
/// and a body mixing conditional kinds (CR 702.33d, 702.33g). Returns the compiled
/// targets and any extra continuation bits promoted from required
/// pairwise-distinct words (`upto::promote_fixed_distinct`).
pub(super) fn targets(
    ts: &[IrTarget],
    site: Site,
    in_modal: bool,
    st: &Subtypes,
) -> Result<(Vec<spell::Target>, u16), Refusal> {
    let mut out = Vec::with_capacity(ts.len());
    let mut order = TargetOrder::default();
    // #6522: a later place of one fixed word reads its earlier places as "another target"
    // does, and is marked so a copy knows the word (CR 115.3, 707.10c).
    let (unmarked, word) = filter::word_places(ts);
    let ts = unmarked.as_deref().unwrap_or(ts);
    let moved = filter::move_forward_exclusions(ts);
    let ts = moved.as_deref().unwrap_or(ts);
    let (promoted, extra) = super::upto::promote_fixed_distinct(
        ts,
        in_modal,
        |t| matches!(target(t, site, st), Err(ref e) if e == "compile:filter atoms"),
    );
    let ts = promoted.as_deref().unwrap_or(ts);
    for (k, t) in ts.iter().enumerate() {
        // CR 601.2c: "another target" names an earlier one.
        if filter::forward_ref(&t.filter, k) {
            return Err("engine:filter same object forward target".into());
        }
        let is_alt = matches!(
            t.kind,
            TargetKind::UnpaidAltOnly(_) | TargetKind::PaidAltOnly(_)
        );
        let mut x = target(t, site, st)?;
        order.step(&x, is_alt, site)?;
        // A promoted word's places continue it by their bits, and hold no exclusion.
        if let Some(&w) = word.get(k).filter(|_| extra >> (8 + k) & 1 == 0) {
            filter::relation::mark_word(&mut x.filter, w);
        }
        out.push(x);
    }
    order.finish()?;
    Ok((out, extra))
}

/// The activation leg of condition `cond` (CR 602.5b): never paid, tested when
/// the ability is begun. Seam M1-IR2: each lane (M1T-2, M1R-7, M1L-17)
/// replaces its own arm.
pub(super) fn act_cond(cond: &ActCond, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    match cond {
        // CR 602.5b: the engine counts the activator's phased-in permanents
        // that pass `filter` (the source counts when it passes) when the
        // ability is offered, filling each one's counters and attachments
        // (CR 700.9); the cost stage passes the leg by.
        ActCond::Controls { n, filter: f } => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: u16::from(*n),
            filter: filter::compile_with(f, Site::Other, st, filter::fills::ACTIVATION)?,
        }),
        // CR 602.5b, 201.2: `n` permanents that share one name.
        ActCond::SharedName { n, filter: f } => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_SAME_NAME,
            n: u16::from(*n),
            filter: filter::compile(f, Site::Other, st)?,
        }),
        // CR 602.5b: the engine tests the ability's own source against the
        // filter when the ability is offered (`n` is the mode bit alone).
        ActCond::SourceMatches(f) => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: spell::leg::SOURCE_MATCHES,
            filter: filter::compile_with(f, Site::Other, st, filter::fills::ACTIVATION)?,
        }),
        // CR 602.5b, 303.4: the permanent the source is attached to is untapped.
        ActCond::HostUntapped => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: spell::leg::SOURCE_MATCHES | spell::leg::HOST_UNTAPPED,
            filter: gx_prog::filter::Filter::ANY,
        }),
        // CR 702.142a: boast activates only if the source attacked this turn
        // (paired with `leg::ONCE_PER_TURN` from `limits.once_each_turn`);
        // `leg::BOAST` tags the leg for boast-scoped keyword cost reductions.
        ActCond::Boast => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: spell::leg::SOURCE_MATCHES | spell::leg::BOAST,
            filter: filter::compile(&Filter::AttackedThisTurn, Site::Other, st)?,
        }),
        // CR 702.193a, 702.193b: less by the source's own mana cost while it entered this turn;
        // paired with `spell_legs::ONCE_EVER` from `limits.once`.
        ActCond::PowerUp => Ok(spell::Leg {
            kind: spell::leg::LESS_BY_OWN_COST,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        }),
        ActCond::LifeAtLeastAboveStart(n) => Ok(spell::Leg {
            kind: spell::leg::REQUIRES_CONTROL,
            n: spell::leg::LIFE_ABOVE_START | u16::from(*n),
            filter: gx_prog::filter::Filter::ANY,
        }),
        // CR 602.5b, 102.1, 404.1, 402.1, 702.178a: turn, card-count, history and max-speed modes.
        // CR 602.5b, 208.1, 404.1: the powers of the activator's permanents, or cards in their graveyard.
        ActCond::TotalPower { n, filter: f } => Ok(spell::Leg {
            kind: gx_prog::spell_legs::REQUIRES_POWER_SUM,
            n: *n,
            filter: filter::compile(f, Site::Other, st)?,
        }),
        ActCond::DifferentPowers { n, filter: f } => Ok(spell::Leg {
            kind: gx_prog::spell_legs::REQUIRES_POWERS,
            n: u16::from(*n),
            filter: filter::compile(f, Site::Other, st)?,
        }),
        ActCond::YardWhere { n, filter: f } => Ok(spell::Leg {
            kind: gx_prog::spell_legs::REQUIRES_YARD,
            n: u16::from(*n),
            filter: yard_where_filter(f, st)?,
        }),
        // CR 602.5b, 205.2a, 110.4: delirium, the card or permanent types among every card of
        // the activator's graveyard.
        ActCond::YardTypes { prop, n } => yard_types(*prop, *n),
        // CR 602.5, 602.5b: "activate no more than `n` times each turn".
        ActCond::MaxPerTurn(n)
            if (1..=gx_prog::spell_legs::MAX_PER_TURN_N).contains(&u16::from(*n)) =>
        {
            Ok(spell::Leg {
                kind: gx_prog::spell_legs::MAX_PER_TURN,
                n: u16::from(*n),
                filter: gx_prog::filter::Filter::ANY,
            })
        }
        ActCond::MaxPerTurn(_) => Err("engine:max-per-turn count".into()),
        // CR 602.5b, 102.2: the test read for each opponent.
        ActCond::Opponent(c) => act_mode::opponent(c, st),
        // CR 106.7: the leg needs the type the body adds: [`condition`].
        ActCond::CouldProduce(_) | ActCond::ColourAmong { .. } => act_mode::leg(cond),
        c @ (ActCond::YourTurn
        | ActCond::YourUpkeep
        | ActCond::CombatWindow(_)
        | ActCond::CardsIn { .. }
        | ActCond::TurnHistory { .. }
        | ActCond::Watched { .. }
        | ActCond::MaxSpeed
        | ActCond::CitysBlessing
        | ActCond::DungeonCompleted
        | ActCond::ByAnOpponent) => act_mode::leg(c),
        // CR 602.5b: names or colours, both zones, "fewer than", a life
        // total, two conditions; anything else refuses by name.
        c => act_mode::more(c, st),
    }
}

/// Compiles an `ActCond::YardWhere` filter, granting `needs::MARK` for `ExiledWith` (CR 607.2a).
fn yard_where_filter(
    f: &gx_ir::filter::Filter,
    st: &Subtypes,
) -> Result<gx_prog::filter::Filter, Refusal> {
    if matches!(f, gx_ir::filter::Filter::ExiledWith { .. }) {
        filter::compile_with(f, Site::Other, st, gx_prog::filter::needs::MARK)
    } else {
        filter::compile(f, Site::Other, st)
    }
}

/// What a mana ability refuses by name: any player activating it (CR 602.2,
/// 605.3b: the listing offers other seats only a stack ability, class
/// `ACTIVATE`) and a per-turn use count (CR 602.5b: the mana potential knows
/// none).
pub(super) fn check_mana_limits(
    legs: &[spell::Leg],
    mana: bool,
    limits: &gx_ir::ability::Limits,
) -> Result<(), Refusal> {
    if mana && limits.any_player {
        return Err("engine:any-player mana ability".into());
    }
    if mana
        && legs
            .iter()
            .any(|l| l.kind == gx_prog::spell_legs::MAX_PER_TURN)
    {
        return Err("engine:max-per-turn mana ability".into());
    }
    // CR 702.193a: the mana potential reads a cost as it is written.
    if mana && legs.iter().any(|l| l.kind == spell::leg::LESS_BY_OWN_COST) {
        return Err("engine:power up mana ability".into());
    }
    Ok(())
}

/// A mana ability's amount may count only what the mana potential can count: the seat's and the source's
/// name (`gx_prog::filter::parts::MANA_COUNT`, CR 601.2g, 605.3a). A count of the type the source chose is
/// "not known" there, so no spell would be offered for that mana. One that a card in exile passes would
/// count the copies that wait there to be cast, which are no cards (CR 108.2, 707.12; #7828).
pub(super) fn check_mana_counts(mana: bool, c: &routine::Compiled) -> Result<(), Refusal> {
    use gx_prog::filter::{Filter as Counted, parts::MANA_COUNT};
    use gx_prog::op::{Arg, Instr, Opcode};
    if !mana {
        return Ok(());
    }
    for ins in c.ops.iter().filter_map(|&o| Instr::decode(o).ok()) {
        let Some(&Arg::Imm(k)) = ins.args.get(1) else {
            continue;
        };
        if !matches!(ins.op, Opcode::Count | Opcode::ForEachObj) {
            continue;
        }
        // The filter words follow the mana words ([`routine::Compiled::words`]).
        let off = usize::from(k).checked_sub(c.adds.len());
        let f = off
            .and_then(|o| c.words.get(o..))
            .and_then(Counted::decode)
            .filter(|f| f.parts() & !MANA_COUNT == 0)
            .ok_or("engine:count in a mana ability")?;
        if f.admits_zone(gx_prog::static_cond::zone_bit::EXILE) {
            return Err("engine:mana counted in exile".into());
        }
    }
    Ok(())
}

/// Pushes the legs of the activation condition `cond` onto `legs`. Where it is what a choice of types depends
/// on (CR 106.1, 106.7), the leg asks for the type that `body` adds, one of those the choice was split into.
pub(super) fn condition(
    cond: &ActCond,
    body: &gx_ir::effect::Body,
    legs: &mut Vec<spell::Leg>,
    st: &Subtypes,
) -> Result<(), Refusal> {
    legs.push(match cond {
        ActCond::CouldProduce(f) => could::leg(f, body, st)?,
        ActCond::ColourAmong { zone, filter } => could::among((*zone, filter), body, st)?,
        _ => return act_mode::push(cond, legs, st),
    });
    Ok(())
}

/// Whether `effects` (or any nested effect) holds an [`gx_ir::effect::Effect::ModalPick`].
#[rustfmt::skip]
pub(super) fn has_modal_pick(effects: &[gx_ir::effect::Effect]) -> bool {
    use gx_ir::effect::Effect as E;
    crate::walk::all(effects).iter().any(|e| matches!(e, E::ModalPick(_) | E::ModalWeighted(_)))
}

/// Populates a spell row's `modes`, `mode_targets` and `mode_pick` from `b`,
/// refusing `ModalPick` outside a top-level spell effect (`engine:modes pick`)
/// or a surcharge with `{X}` or flex pips (`engine:modes surcharge`).
pub(super) fn spell_modes(
    row: &mut super::Row,
    b: &gx_ir::effect::Body,
    st: &Subtypes,
) -> Result<(), Refusal> {
    use gx_ir::effect::Effect;
    let modal = modal_part(&b.effects);
    if b.modes_by_other {
        if !matches!(modal, [Effect::Modal(_)]) {
            return Err("engine:modes chooser".into());
        }
        row.mode_chooser = spell::mode_chooser::ANOTHER;
    }
    match modal {
        [Effect::Modal(m)] => {
            if m.modes.iter().any(|(_, v)| has_modal_pick(v)) {
                return Err("engine:modes pick".into());
            }
            row.modes = u8::try_from(m.modes.len()).map_err(|_| "engine:modes")?;
            row.mode_targets = m.modes.iter().map(|(first, _)| *first).collect();
            row.mode_targets.push(row.targets.len() as u8);
        }
        [Effect::ModalPick(p)] if p.by == PickBy::AsCast => {
            // The answer is the one word of the spell's choices.
            if row.divide > 0 {
                return Err("engine:modes pick".into());
            }
            row.mode_when = Some(as_cast(p, st)?);
        }
        [Effect::ModalPick(p)] => {
            pick_modes(row, p, 0)?;
            row.mode_when = pick_when(p, st)?;
            // The cast is listed before a cost is declared: for the count of a spell without it. A paid "any
            // number" can choose none, so that cast is asked about too (`gx-core`'s `kick::easier`).
            if let Some(w) = row.mode_when.filter(|w| w.cond.kind == spell::cond::KICKED) {
                row.mode_pick.min = w.otherwise.min;
            }
            // Only a triggered ability's modes are drawn or declined.
            let named = |k: &spell::ModePick| k.by == spell::PickBy::Choice;
            if !row
                .mode_when
                .iter()
                .all(|w| named(&w.then) && named(&w.otherwise))
            {
                return Err("engine:modes pick".into());
            }
        }
        [Effect::ModalWeighted(w)] => {
            pick_modes(row, &w.pick, w.budget)?;
            if w.costs.iter().any(|c| c.x > 0 || !c.flex.is_empty()) {
                return Err("engine:modes cost".into());
            }
            let same = (0..w.pick.modal.modes.len()).filter(|&m| w.same.get(m) == Some(&true));
            row.mode_extra = (
                w.weights.clone(),
                w.costs.iter().map(super::pips).collect(),
                same.fold(0u32, |a, m| a | 1 << m),
            );
        }
        _ if has_modal_pick(&b.effects) => return Err("engine:modes pick".into()),
        // Modes that are not the first thing the spell says would never be chosen as it is cast.
        e if super::kicked::has_modes(e) => return Err("engine:modes".into()),
        _ => {}
    }
    Ok(())
}

/// Fills `row`'s modes, offsets and pick from `p` under `budget` (0: none).
fn pick_modes(
    row: &mut super::Row,
    p: &gx_ir::modal::ModalPick,
    budget: u8,
) -> Result<(), Refusal> {
    if p.modal.modes.iter().any(|(_, v)| has_modal_pick(v)) {
        return Err("engine:modes pick".into());
    }
    // Only a triggered ability's modes are drawn or declined (`gx-core::control::trigger::modes`).
    if p.by != PickBy::Choice {
        return Err("engine:modes pick".into());
    }
    if p.surcharge.x > 0 || !p.surcharge.flex.is_empty() {
        return Err("engine:modes surcharge".into());
    }
    let n = u8::try_from(p.modal.modes.len()).map_err(|_| "engine:modes")?;
    if n < 2 {
        return Err("engine:modes".into());
    }
    if p.min > p.max || p.max > n {
        return Err("engine:modes pick".into());
    }
    let surcharge = super::pips(&p.surcharge);
    if (p.min != 1 || p.max == 1) && surcharge != [0; 8] {
        return Err("engine:modes surcharge".into());
    }
    row.modes = n;
    row.mode_targets = p.modal.modes.iter().map(|(first, _)| *first).collect();
    row.mode_targets.push(row.targets.len() as u8);
    row.mode_pick = spell::ModePick {
        min: p.min,
        max: p.max,
        surcharge,
        budget,
        by: spell::PickBy::Choice,
    };
    Ok(())
}

/// The condition that names what a spell does as it is cast (CR 601.2i; [`PickBy::AsCast`]),
/// refusing `engine:modes pick` unless `p` is the two ways that take the spell's own targets.
fn as_cast(p: &gx_ir::modal::ModalPick, st: &Subtypes) -> Result<spell::ModeWhen, Refusal> {
    let two = matches!(p.modal.modes.as_slice(), [(0, _), (0, _)]);
    let Some(w) = p
        .when
        .as_deref()
        .filter(|_| two && (p.min, p.max) == (1, 1))
    else {
        return Err("engine:modes pick".into());
    };
    Ok(spell::ModeWhen {
        cond: crate::routine::flow::row::cond_of_ir(&w.cond, st)?,
        then: spell::ModePick::ONE,
        otherwise: spell::ModePick::ONE,
    })
}

/// The counts `p` takes by a condition (CR 700.2), refusing one beside a surcharge or
/// past its modes (`engine:modes pick`), and a condition no row holds by its own name.
fn pick_when(
    p: &gx_ir::modal::ModalPick,
    st: &Subtypes,
) -> Result<Option<spell::ModeWhen>, Refusal> {
    let Some(w) = p.when.as_deref() else {
        return Ok(None);
    };
    let fits = |(min, max): (u8, u8)| p.min <= min && min <= max && max <= p.max;
    if !fits(w.then) || !fits(w.otherwise) || p.surcharge != Default::default() {
        return Err("engine:modes pick".into());
    }
    let of = |(min, max), by| -> Result<spell::ModePick, Refusal> {
        Ok(spell::ModePick {
            min,
            max,
            by: decider(by, (min, max))?,
            ..spell::ModePick::ONE
        })
    };
    Ok(Some(spell::ModeWhen {
        cond: crate::routine::flow::row::cond_of_ir(&w.cond, st)?,
        then: of(w.then, w.by.0)?,
        otherwise: of(w.otherwise, w.by.1)?,
    }))
}

/// Lists in `watches` the count of the turn's events that the condition of the modes of `b` reads
/// ("if you discarded a card this turn"), and names it in the row's `when`.
pub(super) fn mode_watch(
    b: &Body,
    when: Option<&mut spell::ModeWhen>,
    watches: &mut Vec<spell::tally::Watch>,
    st: &Subtypes,
) -> Result<(), Refusal> {
    if let ([gx_ir::effect::Effect::ModalPick(p)], Some(row)) = (b.effects.as_slice(), when)
        && let Some(w) = &p.when
    {
        crate::routine::flow::row::compound::name_watch(&w.cond, &mut row.cond, watches, st)?;
    }
    Ok(())
}

/// Who decides `count` modes of a trigger (CR 700.2b): chance draws one alone.
fn decider(by: PickBy, count: (u8, u8)) -> Result<spell::PickBy, Refusal> {
    Ok(match by {
        // Scoped wrong compiles (CR 700.2b): the controller names the mode chance should, and may
        // not decline.
        PickBy::Random if count != (1, 1) => return Err("engine:modes pick".into()),
        PickBy::Random if !crate::toggle::on("random-mode-is-named") => spell::PickBy::Random,
        PickBy::MayDecline if !crate::toggle::on("modes-may-not-be-declined") => {
            spell::PickBy::MayDecline
        }
        PickBy::AsCast => return Err("engine:modes pick".into()),
        PickBy::Choice | PickBy::Random | PickBy::MayDecline => spell::PickBy::Choice,
    })
}

/// The modes, their target offsets and how many are chosen of a triggered ability's
/// body (CR 603.3c, 700.2d), refusing a pick that is not the whole body, or one
/// with a budget or a cost (`engine:modes pick`).
pub(super) fn trigger_modes(
    body: &gx_ir::effect::Body,
    targets: usize,
    st: &Subtypes,
) -> Result<TriggerModes, Refusal> {
    use gx_ir::effect::Effect;
    let one = (spell::ModePick::ONE, None);
    let (m, pick) = match body.effects.as_slice() {
        [Effect::Modal(m)]
        | [Effect::Intervening(_), Effect::Modal(m)]
        | [Effect::ModesUnchosen { .. }, Effect::Modal(m)] => (&**m, one),
        [Effect::ModalPick(p)] | [Effect::Intervening(_), Effect::ModalPick(p)]
            if p.min <= p.max
                && usize::from(p.max) <= p.modal.modes.len()
                && p.surcharge == Default::default()
                && (p.by == PickBy::Choice || p.when.is_none()) =>
        {
            let (min, max) = (p.min, p.max);
            let pick = spell::ModePick {
                min,
                max,
                by: decider(p.by, (min, max))?,
                ..spell::ModePick::ONE
            };
            (&p.modal, (pick, pick_when(p, st)?))
        }
        e if has_modal_pick(e) => return Err("engine:modes pick".into()),
        _ => return Ok((0, Vec::new(), one)),
    };
    if m.modes.iter().any(|(_, v)| has_modal_pick(v)) {
        return Err("engine:modes pick".into());
    }
    let n = u8::try_from(m.modes.len()).map_err(|_| "engine:modes")?;
    let mut mt: Vec<u8> = m.modes.iter().map(|(first, _)| *first).collect();
    mt.push(targets as u8);
    Ok((n, mt, pick))
}

/// The modes, their target offsets, how many are chosen and by which condition others.
type TriggerModes = (u8, Vec<u8>, (spell::ModePick, Option<spell::ModeWhen>));

/// The step id of a step (16's `STEP` words; `gx-core::control::step::id`).
pub(crate) const fn step_id(s: Step) -> u8 {
    match s {
        Step::Untap => 0,
        Step::Upkeep => 1,
        Step::Draw => 2,
        Step::PrecombatMain => 3,
        Step::BeginCombat => 4,
        Step::PostcombatMain => 9,
        Step::End => 10,
        Step::DeclareAttackers => 5,
        Step::DeclareBlockers => 6,
        Step::EndCombat => 8,
        Step::Cleanup => 11,
        // `StepBegin`'s qualifier is the id plus 1.
        Step::NextMain => gx_prog::delayed::EITHER_MAIN - 1,
        Step::SecondMain => gx_prog::delayed::SECOND_MAIN - 1,
    }
}

/// A trigger's player relation ("you", "an opponent", "a player").
pub(super) fn seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    Ok(match p {
        PlayerSet::One(PlayerRef::You) => seat::YOU,
        PlayerSet::All => seat::ANY,
        PlayerSet::Opponents(PlayerRef::You) => seat::OPPONENT,
        _ => return Err("engine:trigger player".into()),
    })
}

/// A step trigger's player relation: [`seat_of`]'s, or "the controller of
/// the object this is attached to" (CR 303.4, 603.2), which only a step row
/// reads (`gx-core::trigger::program`).
pub(super) fn step_seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::ControllerOf(ObjRef::AttachedToSource)) => {
            Ok(seat::HOST_CONTROLLER)
        }
        _ => player_event_seat_of(p),
    }
}

/// The player relation of a step, draw or life-change row: [`seat_of`]'s, or
/// "enchanted player" (CR 303.4, 701.3a) or "the chosen player" (CR 607.2d), which only these rows read
/// (`gx-core::trigger::program`).
pub(super) fn player_event_seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) => Ok(seat::HOST_PLAYER),
        PlayerSet::One(PlayerRef::Chosen) => Ok(seat::CHOSEN_PLAYER),
        _ => seat_of(p),
    }
}

/// The player relation of a row about a player who loses the game: [`seat_of`]'s, or "enchanted
/// player" (CR 303.4, 603.10f).
pub(super) fn lost_seat_of(p: &PlayerSet) -> Result<u8, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::EnchantedBy(ObjRef::Source)) => Ok(seat::HOST_PLAYER),
        _ => seat_of(p),
    }
}

/// The seat byte `seat` of a row about a player, checked: a step, draw or life row holds a whole
/// relation and none of the bits other rows put above it, so [`seat::CHOSEN_PLAYER`] can use bit 3.
pub(super) fn player_row(on: &On, seat: u8) -> Result<u8, Refusal> {
    let player = matches!(on, On::Step(_) | On::Draw | On::GainLife | On::LoseLife);
    let whole =
        seat <= seat::HOST_CONTROLLER || matches!(seat, seat::HOST_PLAYER | seat::CHOSEN_PLAYER);
    if player && !whole {
        return Err("engine:trigger seat byte".into());
    }
    Ok(seat)
}

/// Splits "this" (`SameObject(Source)`) or "another" (its negation) off
/// the top of a trigger's object filter (CR 109.2, 603.6a): the relation
/// and the rest.
pub(super) fn this_of(f: &Filter) -> (u8, Filter) {
    let me = |x: &Filter| *x == Filter::SameObject(ObjRef::Source);
    let not_me = |x: &Filter| matches!(x, Filter::Not(b) if me(b));
    match f {
        x if me(x) => (this::SOURCE, Filter::Any),
        x if not_me(x) => (this::OTHER, Filter::Any),
        Filter::AllOf(v) => {
            let rel = if v.iter().any(me) {
                this::SOURCE
            } else if v.iter().any(not_me) {
                this::OTHER
            } else {
                this::ANY
            };
            let mut rest: Vec<Filter> =
                v.iter().filter(|x| !me(x) && !not_me(x)).cloned().collect();
            let rest = match rest.len() {
                0 => Filter::Any,
                1 => rest.pop().unwrap_or(Filter::Any),
                _ => Filter::AllOf(rest),
            };
            (rel, rest)
        }
        x => (this::ANY, x.clone()),
    }
}

/// The event of a zone change (from, to), if the engine buckets it (03
/// "Bucket keys").
pub(super) fn zone_change(
    from: Option<Zone>,
    to: Zone,
    objects: &gx_ir::filter::Filter,
) -> Result<On, Refusal> {
    use Zone::{Battlefield, Command, Exile, Graveyard, Hand, Library};
    // CR 508.4: "enters attacking" is the attack row that follows the entry.
    let attacking = super::library::attacking(objects);
    Ok(match (from, to) {
        (None, Battlefield) if attacking => On::EntersAttacking,
        (None, Battlefield) => On::Enter,
        // CR 603.6a: an enter row; `trigger_row` sets `this::FROM_ZONE` and names the zone in the filter.
        (Some(Graveyard | Exile | Hand), Battlefield) => On::Enter,
        (Some(Battlefield), Graveyard) => On::Die,
        (Some(Battlefield), Hand) => On::LeaveToHand,
        (Some(Battlefield), Command) => On::LeaveToCommand,
        (Some(Graveyard), Hand) | (None, Library) | (_, Exile) => {
            super::library::into_zone(from, to, objects)?
        }
        (None, Graveyard) => On::ToGraveyard,
        // CR 701.17a: a milled card is put into a graveyard from a library; the
        // row hears the graveyard bucket and `trigger_row` adds the zone test.
        // CR 702.55a: a haunt instant/sorcery put into a graveyard from the stack during resolution.
        (Some(Library | Zone::Stack), Graveyard) => On::ToGraveyard,
        // The program's `On` has no event for a move into a library or out of
        // one to anywhere but a graveyard.
        (_, Library) => return Err("engine:zone change trigger to library".into()),
        (Some(Library), _) => return Err("engine:zone change trigger from library".into()),
        _ => return Err("engine:zone change trigger".into()),
    })
}

/// The target players a "may" decider reads, outside the gift's own targets.
fn gift_decider(p: gx_ir::filter::PlayerRef, in_gift: bool, outside: &mut u8) {
    if !in_gift {
        *outside |= routine::targets::player_mask(p);
    }
}

/// Walks `list` collecting the target indexes read outside a gift then-branch (CR 702.174m).
fn walk_gift_targets(list: &[gx_ir::effect::Effect], in_gift: bool, outside: &mut u8) {
    use gx_ir::effect::Effect;
    use gx_ir::flow::Cond;
    for e in list {
        match e {
            Effect::If {
                cond,
                then,
                otherwise,
            } => {
                let gift = in_gift || matches!(cond, Cond::GiftPromised);
                if !in_gift && !matches!(cond, Cond::GiftPromised) {
                    *outside |= routine::targets::cond_mask(cond);
                }
                walk_gift_targets(then, gift, outside);
                walk_gift_targets(otherwise, in_gift, outside);
            }
            Effect::May(v) | Effect::MayOnceEachTurn(v) => walk_gift_targets(v, in_gift, outside),
            Effect::MayBy(p, v) => {
                gift_decider(*p, in_gift, outside);
                walk_gift_targets(v, in_gift, outside);
            }
            Effect::MayByElse(p, a) => {
                gift_decider(*p, in_gift, outside);
                a.iter()
                    .for_each(|v| walk_gift_targets(v, in_gift, outside));
            }
            Effect::ChooseAmongBy(p, a) => {
                gift_decider(*p, in_gift, outside);
                a.iter()
                    .for_each(|v| walk_gift_targets(v, in_gift, outside));
            }
            Effect::GainControlThen(p, o, v) => {
                gift_decider(*p, in_gift, outside);
                if !in_gift
                    && let gx_ir::filter::ObjRef::Target(i) = *o
                    && i < 8
                {
                    *outside |= 1u8 << i;
                }
                walk_gift_targets(v, in_gift, outside);
            }
            Effect::ChooseOne(a) | Effect::MayElse(a) | Effect::MayCast(a) => a
                .iter()
                .for_each(|v| walk_gift_targets(v, in_gift, outside)),
            Effect::ChooseAmong(a) | Effect::ChooseSubset(a) => a
                .iter()
                .for_each(|v| walk_gift_targets(v, in_gift, outside)),
            Effect::ForEachPlayer(x) => walk_gift_targets(&x.body, in_gift, outside),
            Effect::Modal(m) => {
                for (_, v) in &m.modes {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            Effect::ModalPick(p) => {
                for (_, v) in &p.modal.modes {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            Effect::ModalWeighted(p) => {
                for (_, v) in &p.pick.modal.modes {
                    walk_gift_targets(v, in_gift, outside);
                }
            }
            other => {
                if !in_gift {
                    *outside |= routine::targets::mask(core::slice::from_ref(other));
                }
            }
        }
    }
}

/// Promotes trailing `UpTo` slots referenced only inside `Cond::GiftPromised`
/// to [`TargetKind::GiftOnly`] (CR 702.174m, 601.2c) so `Row::up_to` (read from
/// `&b.targets` beforehand) keeps their optional and continuation bits while
/// `Target::gift_only` gates them on the promise.
fn promote_gift(b: &Body) -> Option<Vec<gx_ir::effect::Target>> {
    if b.targets.is_empty() {
        return None;
    }
    let mut outside = 0u8;
    walk_gift_targets(&b.effects, false, &mut outside);
    let all = routine::targets::mask(&b.effects);
    let gated = all & !outside;
    let first = (0..b.targets.len().min(8)).find(|i| gated & (1 << i) != 0)?;
    let mut changed = false;
    let mut out = b.targets.clone();
    for (i, t) in out.iter_mut().enumerate().skip(first) {
        if i >= 8 || gated & (1 << i) == 0 {
            return None;
        }
        match t.kind {
            TargetKind::UpTo(base, _) => {
                t.kind = TargetKind::GiftOnly(base);
                changed = true;
            }
            TargetKind::GiftOnly(_) => {}
            _ => return None,
        }
    }
    changed.then_some(out)
}

/// Refuses a gift-only target read outside a gift-promised branch: the slot
/// exists only when the promise was made (CR 702.174m).
pub(super) fn check_gift_targets(b: &Body) -> Result<(), Refusal> {
    let mut gift = 0u8;
    for (i, t) in b.targets.iter().enumerate() {
        if i < 8 && matches!(t.kind, gx_ir::effect::TargetKind::GiftOnly(_)) {
            gift |= 1 << i;
        }
    }
    if gift == 0 {
        return Ok(());
    }
    let mut outside = 0u8;
    walk_gift_targets(&b.effects, false, &mut outside);
    if outside & gift != 0 {
        return Err("compile:gift target outside promise".into());
    }
    Ok(())
}

/// The modal choice alone of a spell that says more after its modes, followed whichever was chosen (CR 608.2c);
/// else all of `effects`.
fn modal_part(effects: &[gx_ir::effect::Effect]) -> &[gx_ir::effect::Effect] {
    match effects.split_first() {
        Some((first, more))
            if super::kicked::has_modes(core::slice::from_ref(first))
                && !super::kicked::has_modes(more) =>
        {
            core::slice::from_ref(first)
        }
        _ => effects,
    }
}

/// Whether the targets of spell body `b` are its modes'.
fn in_modes(b: &Body) -> bool {
    use gx_ir::effect::Effect as E;
    match modal_part(&b.effects) {
        [E::Modal(_) | E::ModalWeighted(_)] => true,
        [E::ModalPick(p)] => p.by != PickBy::AsCast,
        _ => false,
    }
}

/// Fills `row`'s targets and spell routine from the spell ability `b`.
pub(super) fn spell_routine(row: &mut Row, b: &Body, st: &Subtypes) -> Result<(), Refusal> {
    if b.targets.len() > MAX_TARGETS {
        return Err("compile:targets".into());
    }
    let in_modal = in_modes(b);
    let promoted = super::kicked::promote(b).or_else(|| promote_gift(b));
    let tgts = promoted.as_deref().unwrap_or(&b.targets);
    // The wrong lowering (`cr_keywords_4`) leaves the slot plain, so an unbargained cast asks for it.
    let built = if crate::toggle::on("bargained-target-always-chosen") {
        &b.targets
    } else {
        tgts
    };
    let (ts, extra) = xtarget::spell_targets(built, in_modal, st)?;
    // CR 700.2c: the targets of a mode are the controller's to choose.
    row.picks = super::upto::picks(b, &ts, (u8::from(in_modal), false))?;
    if (row.picks).is_some_and(|p| p.chooser == gx_prog::side::chooser::AT_RANDOM) {
        return Err("engine:target chooser".into());
    }
    row.targets = ts;
    // Read `up_to` from `&b.targets` before `kicked::promote` turned kicked-only
    // `UpTo` slots into `KickedOnly`, so kicked optional words keep their mask.
    row.up_to = super::upto::mask(&b.targets) & !super::upto::needed(b) | extra;
    row.counts = super::upto::counts(b)?;
    row.run_word = crate::routine::run_index(b);
    row.totals = super::upto::totals(b)?;
    // An X no mana symbol shows (CR 107.3a) bounds a count as well.
    let lx = crate::casting::xlife::of_row(row)?;
    if row.counts != 0 && row.x == 0 && !lx {
        return Err("compile:target count without {X}".into());
    }
    super::kicked::check(row, b, tgts)?;
    super::alt_targets::apply(row, b)?;
    row.divide = super::upto::divide(b)?;
    let paid = super::paid::mark_spell(row, b, st)?;
    check_gift_targets(b)?;
    let x = own_routine(row, b, st)?;
    if x && row.x == 0 && !paid && !lx && row.madness_x == 0 {
        return Err("compile:X without {X}".into());
    }
    spell_modes(row, b, st)?;
    mode_watch(b, row.mode_when.as_mut(), &mut row.watches, st)
}

/// Fills `row`'s own routine from the spell ability `b`, and behind its end the numbers its cost asks
/// for (CR 601.2f); whether the routine reads X.
pub(super) fn own_routine(row: &mut Row, b: &Body, st: &Subtypes) -> Result<bool, Refusal> {
    let numbers: Vec<_> = row.casting.numbers.iter().map(|n| n.1.clone()).collect();
    let reveal_power =
        u16::from(gx_prog::part::REVEAL) << 8 | u16::from(gx_prog::filter::prop::POWER);
    let shown_hand = row.casting.records.iter().any(|c| {
        c.flags == 0 && c.alt.kind == gx_prog::spell_legs::RECORD_PAID && c.alt.n == reveal_power
    });
    let r = routine::compile_spell(
        b,
        &numbers,
        shown_hand.then_some(gx_ir::filter::Zone::Hand),
        st,
    )?;
    if usize::from(r.targets) > row.targets.len() {
        return Err("compile:target register".into());
    }
    if r.reads_group {
        return Err("engine:event group outside batch trigger".into());
    }
    row.casting.reads = r.numbers;
    row.count_read = r.count_read;
    row.tally = r.tally;
    row.ops = r.ops;
    row.adds = r.adds;
    row.words = r.words;
    row.regs = r.regs.max(row.targets.len() as u8).max(1);
    row.created = r.created;
    row.created_filters = r.created_filters;
    row.created_bodies = r.created_bodies;
    row.permits = r.permits;
    row.copy_excepts = r.copy_excepts;
    row.copy_names = r.copy_names;
    if row.watches.is_empty() {
        row.watches = r.watches;
    } else {
        let shift = r.watches.len();
        if shift + row.watches.len() > gx_prog::spell::tally::MAX_WATCHES {
            return Err("engine:watched filters in one routine".into());
        }
        if shift > 0 {
            for c in &mut row.casting.records {
                if c.tally() && c.subtype & gx_prog::spell::tally::WATCH_LOCAL != 0 {
                    c.subtype += shift as u16;
                }
            }
        }
        let mut all = r.watches;
        all.append(&mut row.watches);
        row.watches = all;
    }
    Ok(r.x)
}

/// Whether `cost` is a loyalty ability's (CR 605.1a: never a mana ability).
pub(super) fn loyalty(cost: &gx_ir::cost::Cost) -> bool {
    use gx_ir::cost::CostPart;
    cost.parts
        .iter()
        .any(|p| matches!(p, CostPart::Loyalty(_) | CostPart::LoyaltyX))
}

/// The delirium leg: `n` card types (`CardTypes`, CR 205.2a) or permanent types
/// (`PermanentTypes`, CR 110.4) among every card of the activator's graveyard.
fn yard_types(prop: gx_ir::arith::DistinctProp, n: u8) -> Result<spell::Leg, Refusal> {
    let permanent = match prop {
        gx_ir::arith::DistinctProp::CardTypes => 0,
        gx_ir::arith::DistinctProp::PermanentTypes => gx_prog::spell_legs::YARD_PERMANENT_TYPES,
        _ => return Err("compile:activation yard types".into()),
    };
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::REQUIRES_YARD,
        n: gx_prog::spell_legs::YARD_TYPES | permanent | u16::from(n),
        filter: gx_prog::filter::Filter::ANY,
    })
}
