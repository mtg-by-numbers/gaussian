//! `gx-compile::effects::seat`: a static ability about players that an effect gives a player for a
//! time (`Effect::SeatAbility`; CR 611.2a, 611.2c).
//!
//! "Your opponents can't cast spells this turn" changes no object, so it locks no set: it is asked
//! whenever a spell would be cast, until the effect ends. The ability is compiled by the owner of the
//! printed one (`crate::player_rule`, `crate::costred`) to a row among the statics the card gives, and
//! the effect is a record of no object whose one part names that row; the readers of a permanent's
//! rules read the record's after them (`gx-core` `control::player_rules::seat_records`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) ("Player rules").

use super::EffectPart;
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::{Granted, push_static};
use crate::routine::{Compiled, Text};
use crate::statics::{Op, StaticRow};
use gx_ir::ability::{Ability, Repl};
use gx_ir::arith::Expr;
use gx_ir::costred::Scale;
use gx_ir::effect::{Effect, SeatAbility};
use gx_ir::filter::{Filter, ObjRef, Prop};
use gx_ir::statics::Scope;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::Casting;
use gx_prog::player_rule::{ban, enters, kept, kind, ward};

/// The ability of `x` in two: the events that it says can't happen to the players ("can't gain life", "can't
/// lose the game", CR 101.2, 104.3a, 119.7), and what else it says. The engine asks no static for the first, so
/// `crate::routine::made::event_ban` makes its rows; the second is a part of the effect record.
pub(crate) fn split(x: &SeatAbility) -> (Option<SeatAbility>, Option<SeatAbility>) {
    use gx_ir::change::Change;
    let event = |c: &Change| {
        matches!(
            c,
            Change::NoLifeGain
                | Change::NoLifeLoss
                | Change::NoDraws(0)
                | Change::ProhibitGameEnd { .. }
        )
    };
    let Ability::Static(s) = &x.ability else {
        return (None, Some(x.clone()));
    };
    if !matches!(s.scope, Scope::Players(_)) {
        return (None, Some(x.clone()));
    }
    let (events, rest): (Vec<_>, Vec<_>) = s.changes.iter().cloned().partition(event);
    let with = |changes: Vec<Change>| {
        (!changes.is_empty()).then(|| SeatAbility {
            ability: Ability::Static(gx_ir::statics::StaticAbility {
                changes,
                ..s.clone()
            }),
            ..x.clone()
        })
    };
    (with(events), with(rest))
}

/// The ability that `e` gives a player as a part of its effect record ([`split`]).
pub(super) fn given(e: &Effect) -> Option<SeatAbility> {
    match e {
        Effect::SeatAbility(x) => split(x).1,
        _ => None,
    }
}

/// Whether the static says only that its controller chooses how creatures block (CR 509.1a).
fn decides_blocks(s: &gx_ir::statics::StaticAbility) -> bool {
    use gx_ir::change::Change;
    let rule = |c: &Change| matches!(c, Change::Rule(r) if **r == gx_ir::rule::Rule::DecidesBlocks);
    let you = gx_ir::filter::PlayerSet::One(gx_ir::filter::PlayerRef::You);
    s.cond.is_none() && matches!(&s.changes[..], [c] if rule(c)) && s.scope == Scope::Players(you)
}

/// What a ban on casting or a change of costs asks about that is found once, as the effect is made (CR 608.2h, 611.2d): the
/// record keeps it (`gx_prog::player_rule::kept`), so the object or the choice may be gone later.
#[derive(Clone, Copy)]
enum Kept {
    /// The card name chosen before it in the resolution (CR 201.4).
    ChosenName,
    /// Each name of an object (CR 201.2a): one effect for each, as a Room has two (CR 709.5).
    NamesOf(ObjRef),
    /// The mana value of an object (CR 202.3).
    ManaValueOf(ObjRef),
    /// The number that a cost modifier is counted by (CR 601.2f).
    Amount,
}

impl Kept {
    /// What the ability `x` asks about, `None` for one that says it all itself.
    fn of(x: &SeatAbility) -> Option<Self> {
        if let Ability::CostMod(m) = &x.ability {
            return matches!(m.scale, Scale::Number(_)).then_some(Self::Amount);
        }
        let Ability::Replacement(Repl::CantCast { spells, .. }) = &x.ability else {
            return None;
        };
        match spells {
            Filter::ChosenName => Some(Self::ChosenName),
            Filter::SharesNameWith(o) => Some(Self::NamesOf(*o)),
            Filter::Compare(Prop::ManaValue, Cmp::Eq, Value::Expr(e)) => match **e {
                Expr::Of(Prop::ManaValue, o) => Some(Self::ManaValueOf(o)),
                _ => None,
            },
            _ => None,
        }
    }

    /// The codes of its effects, one record each.
    fn codes(self) -> &'static [u8] {
        match self {
            Self::ChosenName => &[kept::NAME],
            // Wrong compile (CR 709.5): the second name of a Room is not read.
            Self::NamesOf(_) if crate::toggle::on("ban-of-names-keeps-the-first") => &[kept::NAME],
            Self::NamesOf(_) => &[kept::NAME, kept::SECOND_NAME],
            Self::ManaValueOf(_) | Self::Amount => &[kept::NUMBER],
        }
    }

    /// Writes the operand that holds what `x` keeps, as the effect is made.
    fn load(self, x: &SeatAbility, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
        match self {
            Self::Amount => match &x.ability {
                Ability::CostMod(m) if let Scale::Number(v) = &m.scale => {
                    crate::routine::value::amount(v, c, t)
                }
                _ => Err("engine:seat ability".into()),
            },
            Self::ChosenName => {
                let r = crate::routine::choose_type::name_reg(t);
                r.map(|r| format!("r{r}"))
                    .ok_or(crate::filter::CHOSEN_SITE.into())
            }
            // CR 608.2h: the copy holds the object as it was before it moved.
            Self::NamesOf(ObjRef::Target(i)) => {
                let (src, d) = (t.copy(i), t.reg()?);
                let names = gx_prog::filter::prop::NAMES;
                t.lines.push(format!("GET r{d}, r{src}, #{names}"));
                Ok(format!("r{d}"))
            }
            Self::NamesOf(_) => Err("engine:seat ability of a name".into()),
            Self::ManaValueOf(o) => {
                let v = Value::Expr(Box::new(Expr::Of(Prop::ManaValue, o)));
                crate::routine::value::amount(&v, c, t)
            }
        }
    }
}

/// The row of a player who skips their combat phases, or the `next` one alone (CR 614.10).
fn skips_combat(next: bool) -> gx_prog::player_rule::PlayerRule {
    use gx_prog::player_rule::{PlayerRule, skip};
    let step = crate::layout::parts::step_id(gx_ir::ability::Step::BeginCombat);
    PlayerRule {
        kind: kind::SKIP_STEP,
        n: skip::encode(step) | if next { skip::ONCE } else { 0 },
        ..PlayerRule::NONE
    }
}

/// The row of the ability of `x`, by the owner of the printed one.
fn row(x: &SeatAbility, kept: Option<Kept>, st: &Subtypes) -> Result<StaticRow, Refusal> {
    let a = &x.ability;
    // CR 601.2i, 611.2a: only a change of a cost is used up by a cast; the others are rows of the turn.
    if x.next_spell && !matches!(a, Ability::CostMod(_)) {
        return Err("engine:seat ability of the next spell".into());
    }
    let mut face = crate::layout::Row::default();
    match a {
        Ability::Replacement(Repl::CantCast { who, .. }) if kept.is_some() => {
            let number = matches!(kept, Some(Kept::ManaValueOf(_)));
            // The name kept is read as a chosen one (CR 201.4).
            let spells = if number {
                Filter::Any
            } else {
                Filter::ChosenName
            };
            crate::player_rule::ban((*who, &spells), None, st, &mut face)?;
            face.player_rules.iter_mut().for_each(|r| r.n |= ban::KEPT);
        }
        Ability::Replacement(Repl::CantCast { who, spells }) => {
            crate::player_rule::ban((*who, spells), None, st, &mut face)?;
        }
        // CR 500.11, 614.10: read among the effects alone (`gx-core` `control::turn`).
        Ability::Replacement(Repl::SkipCombat { next }) => {
            face.player_rules.push(skips_combat(*next));
        }
        // CR 509.1a: read among the effects alone, so a printed one has no place.
        Ability::Static(s) if decides_blocks(s) => {
            face.player_rules.push(gx_prog::player_rule::PlayerRule {
                kind: kind::DECIDES_BLOCKS,
                ..gx_prog::player_rule::PlayerRule::NONE
            });
        }
        // A rule about objects, which the engine asks of an object (CR 704.5j).
        Ability::Static(s) if crate::player_rule::of_the_seat(s) => {
            crate::player_rule::seat_static(s, st, &mut face)?;
        }
        Ability::Static(s) => {
            crate::routine::m1p::permit::given_costs(&s.changes, st, &mut face.casting)?;
            crate::player_rule::row(s, st, &mut face.player_rules)?;
        }
        // CR 608.2h, 611.2d: a number is found once, as the effect is made ([`Kept::Amount`]).
        Ability::CostMod(m) => crate::costred::seat_row(m, x.next_spell, st, &mut face.cost_mods)?,
        _ => return Err("engine:seat ability".into()),
    }
    let rules = &face.player_rules;
    if !face.repl_conds.is_empty()
        || !rules.iter().all(known_rule)
        // An effect has no permanent that names a player.
        || rules.iter().any(|r| r.names_player())
        || rules.is_empty() == face.cost_mods.mods.is_empty()
    {
        return Err("engine:seat ability".into());
    }
    // A tally the row counts would be a watch of the face, which a given ability has not.
    if !face.cost_mods.watches.is_empty() || face.cost_mods.mods.iter().any(|m| m.nth != 0) {
        return Err("engine:seat ability tally".into());
    }
    Ok(StaticRow {
        casting: given_cost(&face.casting.records)?,
        player_rules: face.player_rules,
        cost_mods: face.cost_mods.mods,
        ..StaticRow::default()
    })
}

/// Whether `r` is a player rule that an effect record (`gx-core` `control::player_rules::seat_records`)
/// reads. A use each turn is written on the permanent that has the rule (CR 514.2), which an effect is not.
fn known_rule(r: &gx_prog::player_rule::PlayerRule) -> bool {
    match r.kind {
        _ if matches!(
            r.what(),
            kind::CANT_CAST | kind::CANT_ACTIVATE | kind::CANT_SEARCH | kind::CANT_BECOME_MONARCH
        ) =>
        {
            true
        }
        // CR 611.2c: asked of a permanent as the legend rule looks at it (`names_object`).
        _ if matches!(r.what(), kind::NO_LEGEND_RULE | kind::TARGETABLE_DESPITE) => true,
        _ if r.what() == kind::CANT_BE_COUNTERED
            && r.n & gx_prog::player_rule::BY_SPELL_COLOURS != 0 =>
        {
            true
        }
        kind::HAND_SIZE
        | kind::CANT_PLAY_LANDS
        | kind::RETAIN_MANA
        | kind::DECIDES_BLOCKS
        | kind::SKIP_STEP => true,
        // CR 601.3e, 611.2a: a permission to cast spells as though they had flash, under no condition.
        kind::FLASH_FOR => r.n == 0,
        // Hexproof is a row of the turn (`crate::routine::turn_rule`).
        kind::HEXPROOF => r.n == ward::SHROUD || r.n == ward::PROTECTION,
        kind::DAMAGE_FLOOR => gx_prog::player_rule::gate::index(r.n).is_none(),
        // CR 606.3, 611.2a: a temporary loyalty-ability timing grant, under no condition.
        kind::LOYALTY_GRANT => gx_prog::player_rule::gate::index(r.n).is_none(),
        kind::EXTRA_LANDS | kind::PLAY_FROM_TOP | kind::PLAY_LANDS_FROM_GRAVE => true,
        // CR 601.3, 607.2a, 611.2a: a temporary permission to play cards exiled with the source.
        kind::PLAY_FROM_EXILE => gx_prog::player_rule::gate::index(r.n).is_none(),
        // "You may look at the top card of your library any time" (CR 401.5), the seat's own card alone; and a
        // temporary permission to look at others' face-down creatures (CR 708.5, 611.2a).
        kind::SHOWN => {
            r.n == gx_prog::player_rule::shown::ALONE
                || r.n & gx_prog::player_rule::shown::FACE_DOWN != 0
        }
        // What its spells cost is the ability's one record; a finality counter is kept with the spell, and nothing else
        // goes with a permission here.
        kind::PLAY_LIMITED_ENTERS => r.n & !(enters::COST | enters::FINALITY) == 0,
        kind::PLAY_LIMITED => r.n & gx_prog::player_rule::limited::ANY_NUMBER != 0,
        _ => false,
    }
}

/// What the spells cast by a permission given to a player cost, rather than their mana cost or beside their own, the one
/// record of its ability (CR 118.8, 118.9).
fn given_cost(records: &[Casting]) -> Result<Option<Casting>, Refusal> {
    match records {
        [] => Ok(None),
        [c] => Ok(Some(*c)),
        _ => Err("engine:seat ability with a cost".into()),
    }
}

/// The one part of each of its effects' records: the row they name, appended to the statics the card
/// gives. One effect, but for an ability about the names of an object ([`Kept`]).
pub(super) fn parts(
    x: &SeatAbility,
    chooses: bool,
    st: &Subtypes,
    granted: &mut Vec<Granted>,
) -> Result<Vec<EffectPart>, Refusal> {
    let kept = Kept::of(x);
    let r = row(x, kept, st)?;
    // The effect would have to keep the choice of this resolution, which goes with its object
    // (CR 608.2c, 611.2a).
    if chooses
        && kept.is_none()
        && (r.cost_mods.iter().any(|m| m.filter.reads_chosen())
            || r.player_rules.iter().any(|p| p.filter.reads_chosen()))
    {
        return Err(crate::filter::CHOSEN_SITE.into());
    }
    let k = push_static(r, granted)?;
    let codes = kept.map_or(&[kept::NUMBER][..], Kept::codes);
    let one = |&code: &u8| EffectPart::new(Op::SeatStatic(k, code), kept.is_some());
    Ok(codes.iter().map(one).collect())
}

/// `ADD_EFFECT` of no object, its operand the player who has the ability; what the record keeps
/// ([`Kept`]) is in the first X register.
pub(crate) fn line(x: &SeatAbility, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if x.until == gx_ir::continuous::Duration::DuringExtraTurn {
        let Some(turn) = t
            .lines
            .iter_mut()
            .rev()
            .find(|l| l.starts_with("ADD_TURN "))
        else {
            return Err("engine:effect of an extra turn".into());
        };
        if !turn.ends_with(", #1") {
            turn.push_str(", #1");
        }
    }
    let dur = super::live::duration(x.until, None, c, t)?;
    let kept = Kept::of(x);
    let value = kept.map(|k| k.load(x, c, t)).transpose()?;
    let seat = crate::routine::player(&x.seat, t)?;
    if let Some(v) = &value {
        let reg = super::X_REGS.0;
        if t.held(c) > reg || t.next > reg {
            return Err("engine:effect X registers".into());
        }
        t.lines.push(format!("ADD r{reg}, {v}, #0"));
        c.regs = c.regs.max(reg + 1);
    }
    for _ in kept.map_or(&[kept::NUMBER][..], Kept::codes) {
        let a = super::next_part(t)? as u16 | super::LIVE_SCOPE;
        t.lines.push(format!("ADD_EFFECT #{a}, {seat}, #{dur}"));
    }
    Ok(())
}
