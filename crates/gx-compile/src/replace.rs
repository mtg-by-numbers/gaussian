//! `gx-compile::replace`: a face's replacement and prevention definitions
//! (CR 614.1, 614.1a, 615.1) as `ReplDef` row codes, using `gx_prog::repl`.
//!
//! Event kind ordinals stay in [`kind`] (`gx-compile` has no `gx-state` edge);
//! `gx-bench::real::replace` maps them onto `EventKind` and asserts them equal.
//! `GainLifePlus(n)` is a `GainLife` modified amount, affected the source's controller; the
//! damage variants are [`dmgrepl`](crate::routine)'s.
//!
//! [`game_end`] compiles the two player prohibitions of CR 101.2, 104.3a and
//! 104.2b: a static whose only change is `Change::ProhibitGameEnd` is one
//! `SeatLeaves` (loss) or `GameOver` (win) row of the can't class, affected
//! its controller or their opponents (see [`game_end`]). [`cant::seat_event`] compiles "can't gain
//! life" and "can't draw cards" the same way (CR 119.7, 121.3).

use crate::filter::{Refusal, Subtypes};
use gx_ir::ability::{CounterRider, DamageClass, DamageThen, RedirectTo, Repl};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::shield::CreatedShield;
use gx_ir::statics::{Scope, StaticAbility};

pub(crate) mod body;
pub(crate) mod cant;
mod dies_rider;
pub mod drawn;
pub(crate) mod entering;
mod from;
pub mod less;
pub mod put_counters;
mod token_rows;
pub mod turn;

/// The event kind codes (`gx_state::event::EventKind` ordinals, D5).
pub mod kind {
    /// A damage event (`DamageDealt`).
    pub const DAMAGE_DEALT: u8 = 25;
    /// A permanent becomes untapped (`Untap`).
    pub const UNTAP: u8 = 8;
    /// A phased-out permanent phases in (`PhaseIn`).
    pub const PHASE_IN: u8 = 10;
    /// A permanent is turned face up (`TurnFaceUp`).
    pub const TURN_FACE_UP: u8 = 11;
    /// An object or a seat gets a designation (`Designate`).
    pub const DESIGNATE: u8 = 17;
    /// A life gain (`GainLife`).
    pub const GAIN_LIFE: u8 = 21;
    /// A loss of life (`LoseLife`): paid and lost to damage too.
    pub const LOSE_LIFE: u8 = 22;
    /// A counter put on an object or a seat (`AddCounters`).
    pub const ADD_COUNTERS: u8 = 19;
    /// A counter taken off an object or a seat (`RemoveCounters`).
    pub const REMOVE_COUNTERS: u8 = 20;
    /// A zone move (`ZoneMove`).
    pub const ZONE_MOVE: u8 = 0;
    /// A turn begins (`TurnBegin`, CR 500.1).
    pub const TURN_BEGIN: u8 = 38;
    /// A card draw (`Draw`, CR 121.2).
    pub const DRAW: u8 = 1;
    /// A seat's departure (`SeatLeaves`, CR 104.3).
    pub const SEAT_LEAVES: u8 = 58;
    /// A coin flip or die roll (`Chance`, CR 705, 706).
    pub const CHANCE: u8 = 57;
    /// An act (`Act`): here only one that is about to be done.
    pub const ACT: u8 = 62;
    /// The game's end (`GameOver`, CR 104.2).
    pub const GAME_OVER: u8 = 59;
}

pub use gx_prog::repl::{class, flags, qual};

/// The affected and source filters (`gx_prog::repl::filter` and `gx_prog::repl::program`).
pub mod filter {
    pub use gx_prog::repl::filter::*;
    pub use gx_prog::repl::program::{
        PLAYER_ANY, PLAYER_BIT, PLAYER_CHOSEN, PLAYER_ENCHANTED, PLAYER_OPPONENT, PLAYER_YOU,
        PROGRAM, UNION_BASE,
    };
}

/// The reads of a filter's [`needs`](gx_prog::filter::needs) the replacement probe
/// does not fill: the event's group, the protector and the printed face. The
/// object an ability is attached to, the new object a move makes and the
/// combat marks are facts of the site table (`fills::REPLACEMENT` fills none).
const UNFILLED: u16 = gx_prog::filter::needs::EVENT_GROUP
    | gx_prog::filter::needs::PROTECTOR
    | gx_prog::filter::needs::PRINTED;

/// A face's compiled replacement filter rows, served by `Program::repl_filter`
/// and named by `gx_prog::repl::program::PROGRAM` codes (CR 614.1, 615.1).
pub struct ProgFilters<'a> {
    st: &'a Subtypes,
    rows: &'a mut Vec<gx_prog::filter::Filter>,
    conds: Option<&'a mut Vec<(gx_prog::spell::Cond, u16)>>,
    /// The body rows of the face or the routine; `None` for a site that has none.
    bodies: Option<&'a mut Vec<gx_prog::repl::body::Body>>,
    /// The rows are for an effect a routine makes ([`Self::made_affected`]).
    made: bool,
    /// The effect names one object, which each row keeps: "this object" is it ([`filter::SELF`]).
    pub(crate) keeps_one: bool,
    /// The place, among the abilities a face gives, of the row whose routine is run in place of a draw.
    pub(crate) run: Option<u8>,
}

impl<'a> ProgFilters<'a> {
    /// A builder appending to `rows`, filters read through the subtype numbering `st`.
    pub fn new(st: &'a Subtypes, rows: &'a mut Vec<gx_prog::filter::Filter>) -> Self {
        Self {
            st,
            rows,
            conds: None,
            bodies: None,
            made: false,
            keeps_one: false,
            run: None,
        }
    }

    /// A builder for the rows a routine makes, with `bodies` for their body rows.
    pub(crate) fn made(
        st: &'a Subtypes,
        rows: &'a mut Vec<gx_prog::filter::Filter>,
        bodies: &'a mut Vec<gx_prog::repl::body::Body>,
    ) -> Self {
        Self {
            bodies: Some(bodies),
            made: true,
            ..Self::new(st, rows)
        }
    }

    /// The code of `f` as an entry's affected or source filter: any filter is
    /// [`filter::ANY`]; the source itself [`filter::SELF`] and the object it is
    /// attached to [`filter::HOST`] keep their fixed codes; every other filter
    /// is compiled onto a new row (`crate::filter::compile`), refused by its
    /// own name when the compiler refuses it.
    pub fn code(&mut self, f: &Filter) -> Result<u16, Refusal> {
        let kept = self.keeps_one && *f == Filter::SameObject(ObjRef::Source);
        if self.made && *f != Filter::Any && !kept {
            return self.made_affected(f);
        }
        self.build(f, crate::filter::fills::REPLACEMENT)
    }

    /// [`code`](Self::code) for a damage source that may have left (CR 113.7a, 608.2h,
    /// 609.7): a fact a departed source does not keep is refused by name. The source of
    /// combat damage alone (`combat_only`) is in the combat then (CR 510.2), read as it is.
    pub fn source(&mut self, f: &Filter, combat_only: bool) -> Result<u16, Refusal> {
        use crate::filter::fills::{CHOICE, COMBAT_SOURCE, DAMAGE_SOURCE};
        // CR 301.5a, 303.4: the engine reads what a permanent with such words is attached to as it is now.
        let own = CHOICE | gx_prog::filter::needs::ATTACHED;
        if combat_only {
            return self.build(f, COMBAT_SOURCE | own);
        }
        crate::routine::m1p::dmgrepl_any::left_source(f)?;
        self.build(f, DAMAGE_SOURCE | own)
    }

    /// The code of `f` as the source filter of a row an effect makes (CR 611.2,
    /// 615.1). [`filter::SELF`] and [`filter::HOST`] name such a row's recipient,
    /// so "this object" is a filter row too. Combat damage is dealt by creatures
    /// that are in the combat then (CR 510.2), read as they are; any other source
    /// may have left ([`source`](Self::source)). The maker's own choice is refused:
    /// a maker that left no longer holds it (CR 608.2h).
    pub fn made_source(&mut self, f: &Filter, combat_only: bool) -> Result<u16, Refusal> {
        if *f == Filter::Any {
            return Ok(filter::ANY);
        }
        if combat_only {
            return self.push(f, crate::filter::fills::COMBAT_SOURCE);
        }
        crate::routine::m1p::dmgrepl_any::left_source(f)?;
        self.push(f, crate::filter::fills::DAMAGE_SOURCE)
    }

    /// The code of `f` as the affected filter of a row an effect makes (CR 611.2c, 614.1):
    /// always a filter row, since the fixed codes read such a row's recipient as the
    /// source. The maker's own choice is refused, as in [`made_source`](Self::made_source).
    pub fn made_affected(&mut self, f: &Filter) -> Result<u16, Refusal> {
        self.push(f, crate::filter::fills::MADE)
    }

    /// [`made_affected`](Self::made_affected) of a row that keeps the player its event names, "that player" in `f`
    /// (CR 603.2, 608.2c).
    pub(crate) fn made_of_player(&mut self, f: &Filter) -> Result<u16, Refusal> {
        use gx_prog::filter::needs::EVENT_PLAYER;
        self.push(f, crate::filter::fills::MADE | EVENT_PLAYER)
    }

    /// The row of `f` as the objects an entry grant of this face reaches (CR 614.1c), which the
    /// engine reads as they enter.
    pub(crate) fn entering(&mut self, f: &Filter) -> Result<u16, Refusal> {
        let f = crate::filter::compile_with(
            f,
            crate::filter::Site::Entering,
            self.st,
            crate::filter::fills::ENTERING,
        )?;
        self.add(f, UNFILLED & !gx_prog::filter::needs::PRINTED)
    }

    /// The row of `f` as the objects whose move to a graveyard is replaced, from any zone: read where the object
    /// still is, with the abilities it has there (CR 614.1a, 113.10).
    pub(crate) fn going(&mut self, f: &Filter) -> Result<u16, Refusal> {
        if self.made {
            return self.code(f);
        }
        let fills = crate::filter::fills::GOING;
        let f = crate::filter::compile_with(f, crate::filter::Site::Other, self.st, fills)?;
        self.add(f, UNFILLED & !gx_prog::filter::needs::PRINTED)
    }

    fn build(&mut self, f: &Filter, fills: u16) -> Result<u16, Refusal> {
        match f {
            Filter::Any => Ok(filter::ANY),
            Filter::SameObject(ObjRef::Source) => Ok(filter::SELF),
            Filter::SameObject(ObjRef::AttachedToSource) => Ok(filter::HOST),
            _ => self.push(f, fills),
        }
    }

    /// Compiles `f` onto a new row and names it.
    fn push(&mut self, f: &Filter, fills: u16) -> Result<u16, Refusal> {
        let row = crate::filter::compile_with(f, crate::filter::Site::Other, self.st, fills)?;
        self.add(row, UNFILLED)
    }

    /// The name of the new row `row`. What the engine does not fill for a replacement (`unfilled`)
    /// refuses by name; it never silently matches nothing (CR 614.1, 615.1).
    fn add(&mut self, row: gx_prog::filter::Filter, unfilled: u16) -> Result<u16, Refusal> {
        if row.needs & unfilled != 0 {
            return Err("engine:replacement filter reads".into());
        }
        let k = u16::try_from(self.rows.len()).map_err(|_| "engine:replacement filter rows")?;
        if k >= filter::PLAYER_BIT {
            return Err("engine:replacement filter rows".into());
        }
        self.rows.push(row);
        Ok(filter::PROGRAM | k)
    }
}

/// The entry routines (`gx_prog::repl::routine`) plus the compiler's rider count helpers.
pub mod routine {
    pub use gx_prog::repl::permanent::{DAMAGE_TO_CONTROLLER, DAMAGE_TO_HOST, DAMAGE_TO_SOURCE};
    pub use gx_prog::repl::reflex::REFLEX;
    pub use gx_prog::repl::routine::*;

    /// How many of the face's token faces the row of a routine word takes: the faces of a
    /// [`TOKEN_EACH`] row, one of any other rider, none of the rest.
    pub const fn riders(code: u16) -> usize {
        if let Some((_, more)) = each_faces(code) {
            1 + more as usize
        } else {
            (is_rider(code) || is_token_body(code)) as usize
        }
    }

    /// Whether a routine word names a body row that creates a token: it takes one too.
    const fn is_token_body(code: u16) -> bool {
        use gx_prog::repl::body::{BODY_TOKENS, row};
        row(code).is_some() && arg(code) >= BODY_TOKENS
    }

    /// Whether a routine word is an exile rider, a [`REPEAT`] token rider, or a
    /// [`PREVENT`] token rider: each takes the next index of the face's token faces.
    pub const fn is_rider(code: u16) -> bool {
        form(code) == EXILE_RIDER && !gx_prog::repl::body::is_moved(code)
            || is_token_rider(code) && !copies_host(code)
            || is_token_prevent(code)
    }
}

/// One replacement definition of a face: an entry without its source,
/// field for field `gx_view::repl_index::ReplDef`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ReplDef {
    /// The event kind it replaces ([`kind`]).
    pub kind: u8,
    /// For a zone move: the zone-move classes it can hit (0 here).
    pub zq: u16,
    /// Its [`qual`] row id, 0 = any.
    pub qualifier: u8,
    /// Its [`class`].
    pub class: u8,
    /// Its [`flags`].
    pub flags: u8,
    /// Its [`routine`].
    pub routine: u16,
    /// Its affected [`filter`].
    pub affected: u16,
    /// Its source [`filter`].
    pub source: u16,
}

/// The zone-move class bit of battlefield to graveyard (`ZoneClass::Die`,
/// CR 700.4).
pub const DIE: u16 = 1 << 1;

/// The zone-move class bits of every move off the battlefield but to exile: to a graveyard, a hand, a
/// library, the stack or the command zone (`repl_index::unearth::UNEARTH_ZQ`).
pub const LEAVES: u16 = 1 << 1 | 1 << 3 | 1 << 4 | 1 << 5;
/// The class bit of the battlefield to exile (`ZoneClass::LeaveExile`).
pub const LEAVE_EXILE: u16 = 1 << 2;
/// The class bit of any other zone to a graveyard (`ZoneClass::ToGraveyard`): a discard.
pub const TO_GRAVEYARD: u16 = 1 << 7;

/// The zone-move class bit of any zone to the battlefield, a token creation
/// included (`ZoneClass::Enter`, CR 111.1).
pub const ENTER: u16 = 1;

/// WUBRG offset from [`filter::COLOUR_W`] (CR 105.1).
pub(crate) const fn colour_index(c: Colour) -> u16 {
    match c {
        Colour::W => 0,
        Colour::U => 1,
        Colour::B => 2,
        Colour::R => 3,
        Colour::G => 4,
    }
}

/// The definition of a shield a resolution creates (CR 615.1, 615.3;
/// [`gx_ir::effect::Effect::CreateShield`]): one body shield row
/// (`gx_state`'s `shield_flag::BODY`), served by the creating routine's id
/// (`Program::repl_routine`, D-M1S-3).
///
/// Its event is a damage event of any recipient; the combat qualifier is the
/// shield's `combat_only`, and the source clause is `sources`: creatures that
/// are not `Spider` are `filter::NON_SUBTYPE_CREATURE` with the subtype id in
/// the routine's argument, no source clause is `filter::ANY`, and one object the
/// routine names is `filter::SELF` (the row's recorded object). Any other source
/// filter is a row of `pf`, the routine's own (side table `SHIELD_ROW`).
pub fn created(x: &CreatedShield, pf: &mut ProgFilters<'_>) -> Result<ReplDef, Refusal> {
    // CR 615.1, 611.2c: "damage [target creature | this creature] would deal":
    // the row records that object (`SHIELD`'s recipient operand), and the
    // source clause is that object itself.
    if matches!(&x.sources, Filter::SameObject(_)) {
        return Ok(ReplDef {
            source: filter::SELF,
            ..created_row(x, 0)
        });
    }
    let (source, arg) = match &x.sources {
        Filter::Any => (filter::ANY, 0),
        // "Damage dealt by creatures" (CR 615.2).
        Filter::Type(CardType::Creature) => (filter::CREATURE, 0),
        // "Damage that sources of a colour would deal" (CR 105.2, 615.1).
        Filter::Colour(c) => (filter::COLOUR_W + colour_index(*c), 0),
        Filter::AllOf(parts) if let Some(id) = not_subtype(parts, pf.st)? => {
            (filter::NON_SUBTYPE_CREATURE, id)
        }
        // Every other description names permanents (CR 109.2): a card or a spell
        // that deals damage is no "creature".
        f => {
            let f = Filter::AllOf(vec![f.clone(), Filter::Zone(Zone::Battlefield)]);
            (pf.made_source(&f, x.combat_only)?, 0)
        }
    };
    Ok(ReplDef {
        source: if arg == 0 && source == filter::NON_SUBTYPE_CREATURE {
            filter::ANY
        } else {
            source
        },
        ..created_row(x, arg)
    })
}

/// The definition of a created damage shield with every source (`filter::ANY`);
/// `arg` is the routine's 12-bit argument. Its rider (CR 615.5) makes the
/// routine `SHIELD_GAIN`: its controller gains life equal to what it prevents.
fn created_row(x: &CreatedShield, arg: u16) -> ReplDef {
    let combat_only = x.combat_only;
    // Wrong compile (scenario mutant `PreventRiderDropped`): the rider is
    // dropped, so the prevention gains nothing.
    let form = if x.gain_prevented && !crate::toggle::on("prevent-rider-dropped") {
        routine::SHIELD_GAIN
    } else {
        routine::SHIELD
    };
    ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: if combat_only { qual::COMBAT } else { qual::ANY },
        class: class::OTHER,
        flags: flags::PREVENTION,
        routine: routine::code(form, arg),
        affected: filter::ANY,
        source: filter::ANY,
    }
}

/// Finishes an activated or triggered ability's created shield definitions
/// (CR 614.1, 615.1, 602.2, 603.3). A mana ability never uses the stack
/// (CR 605.3b, 605.4a), so one that creates a shield refuses.
pub(crate) fn finish_ability(
    mut created: Vec<ReplDef>,
    mana: bool,
) -> Result<Vec<ReplDef>, Refusal> {
    if mana && !created.is_empty() {
        return Err("engine:created shield in a mana ability".into());
    }
    // Wrong compile (scenario mutant `AbilityCreatedShieldDropped`): drops
    // ability-row definitions so the program serves none for ability shields.
    if crate::toggle::on("ability-created-shield-dropped") {
        created.clear();
    }
    Ok(created)
}

/// The subtype id of "creatures that are not `<subtype>`" (CR 205.3,
/// 615.2), or `0` for a filter that names no subtype; `None` for any other part or shape.
fn not_subtype(parts: &[Filter], st: &Subtypes) -> Result<Option<u16>, Refusal> {
    let mut id = 0;
    for part in parts {
        match part {
            // CR 205.2a, 110.4a: every damage source a shield names is a
            // permanent, and a permanent that is not a creature deals no
            // combat damage (CR 510.2).
            Filter::Type(CardType::Creature) => {}
            Filter::Not(inner) => match inner.as_ref() {
                Filter::Subtype(name) if id == 0 => id = st.id(name)?,
                _ => return Ok(None),
            },
            _ => return Ok(None),
        }
    }
    // The routine's argument holds 12 bits, and a subtype id is never 0.
    if id > routine::ALL {
        return Err("engine:created shield subtype".into());
    }
    Ok(Some(id))
}

/// Compiles the player prohibitions of a game's end (CR 101.2, 104.3a,
/// 104.2b): a static whose only change is `Change::ProhibitGameEnd` over a
/// player scope is one row of the can't class that drops the event.
///
/// `win: false` is a `SeatLeaves` drop with qualifier [`qual::LOST`] and
/// `win: true` a `GameOver` drop with qualifier [`qual::WON`]; the affected
/// filter is [`filter::YOU`] for the source's controller and
/// [`filter::OPPONENT`] for their opponents. `Ok(false)` when the static's
/// changes name no prohibition (the player-rule path reads it); any other
/// subject or condition refuses.
pub fn game_end(s: &StaticAbility, out: &mut Vec<ReplDef>) -> Result<bool, Refusal> {
    if !s
        .changes
        .iter()
        .any(|c| matches!(c, Change::ProhibitGameEnd { .. }))
    {
        return Ok(false);
    }
    if s.cond.is_some() {
        return Err("engine:prohibit game end condition".into());
    }
    let [Change::ProhibitGameEnd { win }] = s.changes.as_slice() else {
        return Err("engine:prohibit game end change".into());
    };
    let (kind, affected) = match (&s.scope, win) {
        (Scope::Players(PlayerSet::One(PlayerRef::You)), false) => (kind::SEAT_LEAVES, filter::YOU),
        (Scope::Players(PlayerSet::Opponents(PlayerRef::You)), false) => {
            (kind::SEAT_LEAVES, filter::OPPONENT)
        }
        (Scope::Players(PlayerSet::One(PlayerRef::You)), true) => (kind::GAME_OVER, filter::YOU),
        (Scope::Players(PlayerSet::Opponents(PlayerRef::You)), true) => {
            (kind::GAME_OVER, filter::OPPONENT)
        }
        _ => return Err("engine:prohibit game end scope".into()),
    };
    out.push(ReplDef {
        kind,
        zq: 0,
        qualifier: if *win { qual::WON } else { qual::LOST },
        class: class::CANT,
        flags: 0,
        routine: routine::code(routine::DROP, 0),
        affected,
        source: filter::ANY,
    });
    Ok(true)
}

/// "If a source would deal damage to you, it deals that damage to this
/// permanent instead" (CR 614.9), or the same of this permanent's damage onto
/// its controller: one row of the other class whose routine is form
/// `UMBRA_ARMOR` with the sub-code of the destination. Any other recipients,
/// source or kind refuse by name.
fn redirect(
    sources: &Filter,
    objects: &Filter,
    players: Option<&PlayerSet>,
    dk: DamageClass,
    to: RedirectTo,
) -> Result<ReplDef, Refusal> {
    let none = Filter::Not(Box::new(Filter::Any));
    let me = Filter::SameObject(ObjRef::Source);
    let (affected, sub) = match (to, players) {
        (RedirectTo::Source, Some(PlayerSet::One(PlayerRef::You))) if *objects == none => {
            // Wrong compile (scenario mutant `RedirectAffectsEveryRecipient`):
            // the affected clause is dropped, so every player's damage goes to
            // the permanent.
            let wide = crate::toggle::on("redirect-affects-every-recipient");
            (
                if wide { filter::ANY } else { filter::YOU },
                routine::DAMAGE_TO_SOURCE,
            )
        }
        (RedirectTo::AttachedHost, Some(PlayerSet::One(PlayerRef::You))) if *objects == none => {
            (filter::YOU, routine::DAMAGE_TO_HOST)
        }
        (RedirectTo::Controller, None) if *objects == me => {
            (filter::SELF, routine::DAMAGE_TO_CONTROLLER)
        }
        _ => return Err("engine:damage redirect recipients".into()),
    };
    if *sources != Filter::Any {
        return Err("engine:damage redirect sources".into());
    }
    Ok(ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: match dk {
            DamageClass::Any => qual::ANY,
            DamageClass::Combat => qual::COMBAT,
            DamageClass::Noncombat => qual::NONCOMBAT,
        },
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::UMBRA_ARMOR, sub),
        affected,
        source: filter::ANY,
    })
}

/// "If damage would be dealt to this (the object it is attached to, another
/// creature you control), prevent it and change its +1/+1 counters" (CR 615.1,
/// 615.5): one prevention row of the damaged object, whose routine argument
/// names the counters. The row is of any source; "while it has a counter" is a program row.
fn prevent_counters(
    objects: &Filter,
    dk: DamageClass,
    rider: CounterRider,
    pf: &mut ProgFilters<'_>,
) -> Result<ReplDef, Refusal> {
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let affected = match objects {
        Filter::SameObject(ObjRef::Source) => filter::SELF,
        Filter::SameObject(ObjRef::AttachedToSource) => filter::HOST,
        o if *o == others => filter::OTHER_CREATURE_YOU,
        Filter::AllOf(v)
            if matches!(
                v.as_slice(),
                [Filter::SameObject(ObjRef::Source), Filter::Counters { .. }]
            ) =>
        {
            pf.code(objects)?
        }
        _ => return Err("engine:prevention counters recipients".into()),
    };
    let arg = match rider {
        CounterRider::RemoveOne => routine::ALL_REMOVE_COUNTER,
        CounterRider::PutPerPrevented => routine::ALL_PUT_COUNTERS,
        CounterRider::RemoveThatMany => routine::ALL_REMOVE_THAT_MANY,
        CounterRider::PutThatMany => routine::ALL_PUT_THAT_MANY,
    };
    Ok(ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: match dk {
            DamageClass::Any => qual::ANY,
            DamageClass::Combat => qual::COMBAT,
            DamageClass::Noncombat => qual::NONCOMBAT,
        },
        class: class::OTHER,
        flags: flags::PREVENTION,
        routine: routine::code(routine::PREVENT, arg),
        affected,
        source: filter::ANY,
    })
}

/// "If damage would be dealt to you (this creature), prevent it" and then gain
/// life, mill or exile cards by the amount prevented (CR 615.1, 615.5): one
/// prevention row of the recipient whose routine argument names what follows.
fn prevent_then(you: bool, dk: DamageClass, then: DamageThen) -> Result<ReplDef, Refusal> {
    let arg = match then {
        DamageThen::GainLife => routine::ALL_GAIN_LIFE,
        DamageThen::ExileTop => routine::ALL_EXILE_TOP,
        DamageThen::Mill(n @ 1..=9) => routine::ALL_MILL + u16::from(n),
        DamageThen::Mill(_) => return Err("engine:prevention then mill".into()),
    };
    Ok(ReplDef {
        kind: kind::DAMAGE_DEALT,
        zq: 0,
        qualifier: match dk {
            DamageClass::Any => qual::ANY,
            DamageClass::Combat => qual::COMBAT,
            DamageClass::Noncombat => qual::NONCOMBAT,
        },
        class: class::OTHER,
        flags: flags::PREVENTION,
        routine: routine::code(routine::PREVENT, arg),
        affected: if you { filter::YOU } else { filter::SELF },
        source: filter::ANY,
    })
}

/// CR 706.2b, 706.6: roll an additional die and ignore the lowest roll before
/// numerical modifiers apply (`CLASS_REROLL = 3`, `EXTRA_KEEP_HIGH_ARG = 0xFFE`).
fn roll_extra_die_lowest() -> ReplDef {
    ReplDef {
        kind: kind::CHANCE,
        zq: 0,
        qualifier: qual::DIE,
        class: 3,
        flags: 0,
        routine: routine::code(routine::ADD, 0xFFE),
        affected: filter::YOU,
        source: filter::ANY,
    }
}

/// CR 702.89a, 614.1a: if the enchanted permanent would be destroyed, instead remove all damage marked on it
/// and destroy this Aura.
fn umbra_armor() -> ReplDef {
    ReplDef {
        kind: kind::ZONE_MOVE,
        zq: DIE,
        qualifier: qual::DESTROYED,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(routine::UMBRA_ARMOR, 0),
        affected: filter::HOST,
        source: filter::ANY,
    }
}

/// The replacements of an amount: "you gain twice that much life instead"
/// (sb-run16, CR 614.1a), "that much plus `n`", and "you get twice that many
/// {E} instead" (CR 107.14), the seat's energy row.
fn amount_def(r: &Repl) -> ReplDef {
    let (kind, qualifier, form, n) = match r {
        Repl::GainLifeTimes(n) => (kind::GAIN_LIFE, qual::ANY, routine::MULTIPLY, *n),
        Repl::GainLifePlus(n) => (kind::GAIN_LIFE, qual::ANY, routine::ADD, *n),
        _ => unreachable!("amount_def: not an amount replacement"),
    };
    ReplDef {
        kind,
        zq: 0,
        qualifier,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(form, u16::from(n)),
        affected: filter::YOU,
        source: filter::ANY,
    }
}

/// Compiles `r` into `out`, a face's replacement definitions in printed
/// order (CR 614.1, 615.1). A [`Repl::DiesExileInstead`] takes the next rider
/// index, the order of the face's token faces (`crate::tokens::Rows::repl`).
pub fn row(r: &Repl, out: &mut Vec<ReplDef>, pf: &mut ProgFilters<'_>) -> Result<(), Refusal> {
    let def = match r {
        // M1P-0d: each lane builds its own rows; refused by name until it does.
        Repl::DamageMultiply { .. }
        | Repl::DamagePlus { .. }
        | Repl::PreventDamage { .. }
        | Repl::PreventDamageAmount { .. }
        | Repl::DamageEdit(_) => return crate::routine::m1p::dmgrepl::row(r, out, pf),
        Repl::Entering(x) => entering::def(x, pf)?,
        Repl::ToGraveyardInstead { .. }
        | Repl::Revealed(_)
        | Repl::DiesInstead { .. }
        | Repl::LeavesExiled
        | Repl::AsResolves(..)
        | Repl::SelfToLibraryShuffled { .. }
        | Repl::SelfDiscardedInstead { .. }
        | Repl::MayDiscardOnTop { .. }
        | Repl::RegenerateSelf
        | Repl::CantEnter { .. } => return crate::routine::m1p::zonerepl::row(r, out, pf),
        // A player's rule, not an event's (`player_rule::ban`, `player_rule::skip_step`):
        // a face compiles it itself, so one that comes here is inside another ability.
        Repl::CantCast { .. } => return Err("engine:cast ban site".into()),
        Repl::SkipStep { .. } => return Err("engine:skip step site".into()),
        // Only an effect gives it (`crate::effects::seat`).
        Repl::SkipCombat { .. } => return Err("engine:skip combat site".into()),
        Repl::RedirectDamage {
            sources,
            objects,
            players,
            kind: dk,
            to,
        } => match redirect(sources, objects, players.as_ref(), *dk, *to) {
            Ok(d) => d,
            Err(_) => return crate::routine::m1p::dmgrepl_any::row(r, out, pf),
        },
        Repl::DiesExileInstead { objects, .. } => dies_rider::def(objects, false, out)?,
        Repl::DiesExileInsteadReflexive { objects, .. } => dies_rider::def(objects, true, out)?,
        Repl::PreventDamageCounters {
            objects,
            kind: dk,
            rider,
        } => prevent_counters(objects, *dk, *rider, pf)?,
        Repl::PreventDamageThen {
            you,
            kind: dk,
            then,
        } => prevent_then(*you, *dk, *then)?,
        Repl::PreventDamageFrom { .. } => return from::row(r, out, pf),
        Repl::DamageBody(b) => return body::rows(b, out, pf),
        Repl::MovedThen { moved, then } => return body::behind_move(moved, then, out, pf),
        Repl::OnYourTurn(inner) => return turn::on_your_turn(inner, out, pf),
        Repl::When { cond, repl } => return turn::when_cond(cond, repl, out, pf),
        // CR 614.1a, 111.1: each creation row under your control gains the
        // rider token, or becomes it.
        Repl::TokensChange { instead, .. } => token_rows::token_rider(*instead, false, out)?,
        Repl::TokensOf { .. } => return token_rows::tokens_of(r, out, pf),
        Repl::TokensMay(faces) => return token_rows::tokens_may(faces.len(), out),
        Repl::FirstTokensCopyHost => token_rows::first_copy_host(),
        Repl::TokensEach { kind, tokens } => {
            return token_rows::tokens_each(kind, tokens.len(), out, pf);
        }
        Repl::GainLifeTimes(_) | Repl::GainLifePlus(_) => amount_def(r),
        Repl::GainLifeInstead { .. } | Repl::LoseLifeTimes { .. } | Repl::Deed { .. } => {
            less::def(r)?
        }
        Repl::PutCounters(p) => put_counters::def(p, pf)?,
        Repl::DrawInstead { .. } | Repl::TextInstead(..) => drawn::def(r, out, pf)?,
        Repl::TokensTimes(n) => token_rows::times(*n, filter::YOU),
        Repl::AnyTokensTimes(n) if crate::toggle::on("any-tokens-times-is-yours") => {
            token_rows::times(*n, filter::YOU)
        }
        Repl::AnyTokensTimes(n) => token_rows::times(*n, filter::ANY),
        Repl::TokensUnderYou => token_rows::under_you(),
        Repl::UmbraArmor if crate::toggle::on("umbra-armor-dropped") => return Ok(()),
        Repl::UmbraArmor => umbra_armor(),
        Repl::RollExtraDieLowest => roll_extra_die_lowest(),
    };
    out.push(def);
    Ok(())
}
