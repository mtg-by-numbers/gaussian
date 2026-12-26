//! `gx-compile::replace`: a face's replacement and prevention definitions
//! (CR 614.1, 614.1a, 615.1) as `ReplDef` row codes, the shape
//! `gx-view::repl_index` reads.
//!
//! The codes here mirror `gx_view::repl_index::{kind, class, flags, qual,
//! filter, routine}`, because `gx-compile` has no `gx-view` edge (02's
//! module map); `gx-bench::real::replace` maps one table onto the other and
//! asserts every code equal. The two variants carry the two M1 shapes:
//! `PreventCombatDamageToSelf` is a `DamageDealt` row of the prevention
//! class, combat damage only, affected the source; `GainLifePlus(n)` is a
//! `GainLife` modified amount, affected the source's controller.
//!
//! [`game_end`] compiles the two player prohibitions of CR 101.2, 104.3a and
//! 104.2b: a static whose only change is `Change::ProhibitGameEnd` is one
//! `SeatLeaves` (loss) or `GameOver` (win) row of the can't class, affected
//! its controller or their opponents (see [`game_end`]). [`cant::seat_event`] compiles "can't gain
//! life" and "can't draw cards" the same way (CR 119.7, 121.3).

use crate::filter::{Refusal, Subtypes};
use gx_ir::ability::{CounterRider, DamageClass, DamageThen, RedirectTo, Repl};
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, PlayerRef, PlayerSet, Relation};
use gx_ir::shield::CreatedShield;
use gx_ir::statics::{Scope, StaticAbility};

pub(crate) mod cant;
mod dies_rider;
pub mod drawn;
mod from;
pub mod less;
pub mod put_counters;
mod token_rows;
pub mod turn;

/// The event kind codes (`gx_state::event::EventKind` ordinals, D5).
pub mod kind {
    /// A damage event (`DamageDealt`).
    pub const DAMAGE_DEALT: u8 = 25;
    /// A life gain (`GainLife`).
    pub const GAIN_LIFE: u8 = 21;
    /// A counter put on an object or a seat (`AddCounters`).
    pub const ADD_COUNTERS: u8 = 19;
    /// A counter taken off an object or a seat (`RemoveCounters`).
    pub const REMOVE_COUNTERS: u8 = 20;
    /// A zone move (`ZoneMove`).
    pub const ZONE_MOVE: u8 = 0;
    /// A card draw (`Draw`, CR 121.2).
    pub const DRAW: u8 = 1;
    /// A seat's departure (`SeatLeaves`, CR 104.3).
    pub const SEAT_LEAVES: u8 = 58;
    /// The game's end (`GameOver`, CR 104.2).
    pub const GAME_OVER: u8 = 59;
}

/// The replacement classes (`gx_view::repl_index::class`).
pub mod class {
    /// "Can't": the event does not happen (CR 614.17c, 101.2).
    pub const CANT: u8 = 0;
    /// Every other replacement and prevention effect (CR 616.1e).
    pub const OTHER: u8 = 4;
}

/// The entry flags (`gx_view::repl_index::flags`).
pub mod flags {
    /// The controller may decline it.
    pub const OPTIONAL: u8 = 1;
    /// A prevention effect (CR 615).
    pub const PREVENTION: u8 = 2;
}

/// The qualifier rows (`gx_view::repl_index::qual`).
pub mod qual {
    /// No qualifier: every event of the bucket.
    pub const ANY: u8 = 0;
    /// "Would be destroyed" (CR 701.8): cause `Destroy`, any zones.
    pub const DESTROYED: u8 = 1;
    /// Cause `Create` only: a token creation (CR 111.1).
    pub const CREATED: u8 = 2;
    /// `SeatLeaves` with cause `LOSE` only: "can't lose the game" does not
    /// stop a concession (CR 104.3a, 104.3b).
    pub const LOST: u8 = 4;
    /// Combat damage only (CR 510.2): a `DamageDealt` row with its flag set.
    pub const COMBAT: u8 = 5;
    /// "Would win the game" (CR 104.2b, 101.2): a `GameOver` row whose
    /// affected filter names a seat the winner mask includes.
    pub const WON: u8 = 6;
    /// Noncombat damage only (CR 120.2): a `DamageDealt` row with the combat
    /// flag clear.
    pub const NONCOMBAT: u8 = 7;
    /// The energy a seat gets (`gx_view::repl_index::energy::QUAL`): an
    /// `AddCounters` row of the seat energy counter (CR 107.14, 122.1).
    pub const ENERGY: u8 = 12;
    /// Counters put on a permanent (`gx_view::repl_index::put_counters::QUAL`): the
    /// routine argument names their kind (CR 122.6).
    pub const PUT_COUNTERS: u8 = 15;
}

/// The affected and source filters (`gx_view::repl_index::filter`).
pub mod filter {
    /// Anything.
    pub const ANY: u16 = 0;
    /// The source object itself.
    pub const SELF: u16 = 1;
    /// The source's controller.
    pub const YOU: u16 = 2;
    /// A player other than the source's controller.
    pub const OPPONENT: u16 = 3;
    /// A nontoken creature a player other than the source's controller controls.
    pub const OPPONENT_NONTOKEN_CREATURE: u16 = 4;
    /// A creature with none of the subtype the entry's routine names in its
    /// 12-bit argument (CR 205.3, 615.2): [`created`]'s source clause.
    pub const NON_SUBTYPE_CREATURE: u16 = 5;
    /// A creature its controller controls, as a damage source.
    pub const CREATURE_YOU: u16 = 6;
    /// Another creature the source's controller controls, as the affected object.
    pub const OTHER_CREATURE_YOU: u16 = 7;
    /// A creature, as a damage source, in whatever zone it is (CR 609.7c).
    pub const CREATURE: u16 = 8;
    // M1P-8b: 10 to 13 are the zone-replacement lane's.
    /// A creature entering under a player other than the source's controller
    /// (CR 614.1c, 614.12).
    pub const ENTERING_OPPONENT_CREATURE: u16 = 10;
    /// An instant or sorcery card that is not a token, in any zone (CR 108.2).
    pub const SPELL_CARD: u16 = 11;
    /// The source itself in whatever zone it is (CR 113.6): the index lists it there.
    pub const SELF_ANYWHERE: u16 = 12;
    /// A source of one colour, wherever it is: `COLOUR_W + i` for the WUBRG
    /// index `i` (CR 105.2, 609.7c).
    pub const COLOUR_W: u16 = 14;
    /// An artifact, as a damage source, wherever it is (CR 609.7c).
    pub const ARTIFACT: u16 = 19;
    /// The object the source is attached to, as the affected object (CR 301.5, 303.4).
    pub const HOST: u16 = 20;
    /// The owner of a source card in a graveyard, as the drawing seat (CR 702.52a).
    pub const GRAVEYARD_OWNER: u16 = 28;
    /// Bit 15 names row `code & 0x3FFF` of the card's compiled replacement
    /// filters (`Program::repl_filter`); with [`PLAYER_BIT`] also set, a player
    /// relation instead. Same values as `gx_view::repl_index::program`.
    pub const PROGRAM: u16 = 0x8000;
    /// The bit that makes a [`PROGRAM`] code a player-only relation.
    pub const PLAYER_BIT: u16 = 0x4000;
    /// The source's controller, as a player only.
    pub const PLAYER_YOU: u16 = 0xC000;
    /// An opponent of the source's controller, as a player only.
    pub const PLAYER_OPPONENT: u16 = 0xC001;
    /// Any player.
    pub const PLAYER_ANY: u16 = 0xC002;
    /// Base code of an object-and-player recipient pair (the view's
    /// `program::UNION_BASE`; CR 614.5).
    pub const UNION_BASE: u16 = 0xD000;
    /// A creature an opponent controls, token or not, as the affected object.
    pub const OPPONENT_CREATURE: u16 = 21;
    /// A permanent the source's controller controls, never the player.
    pub const YOUR_OBJECT: u16 = 22;
    /// A nontoken creature card owned by an opponent (CR 614.1a, 614.6).
    pub const OPPONENT_OWNED_NONTOKEN_CREATURE: u16 = 23;
    /// A red instant or sorcery spell you control (CR 112.1, 105.2, 614.1a).
    pub const RED_SPELL_YOU: u16 = 26;
    /// A red planeswalker permanent you control (CR 306.1, 105.2, 614.1a).
    pub const RED_PLANESWALKER_YOU: u16 = 27;
}

/// The reads of a filter's [`needs`](gx_prog::filter::needs) the replacement probe
/// does not fill: the event's group, the protector and the printed face. The
/// object an ability is attached to, the new object a move makes and the
/// combat marks are facts of the site table (`fills::REPLACEMENT` fills none).
const UNFILLED: u16 = gx_prog::filter::needs::EVENT_GROUP
    | gx_prog::filter::needs::PROTECTOR
    | gx_prog::filter::needs::PRINTED;

/// A face's compiled replacement filter rows, served by `Program::repl_filter`
/// and named by [`filter::PROGRAM`] codes (CR 614.1, 615.1).
pub struct ProgFilters<'a> {
    st: &'a Subtypes,
    rows: &'a mut Vec<gx_prog::filter::Filter>,
    conds: Option<&'a mut Vec<(gx_prog::spell::Cond, u16)>>,
}

impl<'a> ProgFilters<'a> {
    /// A builder appending to `rows`, filters read through the subtype numbering `st`.
    pub fn new(st: &'a Subtypes, rows: &'a mut Vec<gx_prog::filter::Filter>) -> Self {
        Self {
            st,
            rows,
            conds: None,
        }
    }

    /// The code of `f` as an entry's affected or source filter: any filter is
    /// [`filter::ANY`]; the source itself [`filter::SELF`] and the object it is
    /// attached to [`filter::HOST`] keep their fixed codes; every other filter
    /// is compiled onto a new row (`crate::filter::compile`), refused by its
    /// own name when the compiler refuses it.
    pub fn code(&mut self, f: &Filter) -> Result<u16, Refusal> {
        self.build(f, crate::filter::fills::REPLACEMENT)
    }

    /// [`code`](Self::code) for a damage source that may have left (CR 113.7a, 608.2h,
    /// 609.7): a fact a departed source does not keep is refused by name.
    pub fn source(&mut self, f: &Filter) -> Result<u16, Refusal> {
        crate::routine::m1p::dmgrepl_any::left_source(f)?;
        self.build(f, crate::filter::fills::CHOICE)
    }

    fn build(&mut self, f: &Filter, fills: u16) -> Result<u16, Refusal> {
        match f {
            Filter::Any => return Ok(filter::ANY),
            Filter::SameObject(ObjRef::Source) => return Ok(filter::SELF),
            Filter::SameObject(ObjRef::AttachedToSource) => return Ok(filter::HOST),
            _ => {}
        }
        let row = crate::filter::compile_with(f, crate::filter::Site::Other, self.st, fills)?;
        // What the engine does not fill for a replacement refuses by name; it never
        // silently matches nothing (CR 614.1, 615.1).
        if row.needs & UNFILLED != 0 {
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

/// The entry routines (`gx_view::repl_index::routine`).
pub mod routine {
    /// Drop the event (CR 614.17c).
    pub const DROP: u8 = 1;
    /// Prevent `arg` of the amount, `ALL` = all (CR 615.1).
    pub const PREVENT: u8 = 2;
    /// Multiply the amount by `arg` (a modified event, CR 614.1a).
    pub const MULTIPLY: u8 = 3;
    /// Add `arg` to the amount (a modified event, CR 614.1a).
    pub const ADD: u8 = 4;
    /// Send a `ZoneMove` to zone code `arg` instead (CR 614.1a); the arg is
    /// [`ZONE_EXILE`] for a created "exile it instead" row.
    pub const REDIRECT: u8 = 5;
    /// Instead, `arg` copies of the event: a creation row becomes `arg`
    /// tokens (CR 614.1a, 111.1).
    pub const REPEAT: u8 = 6;
    /// The event becomes another one; with `less::LOSE_THAT_MUCH`, a gain of life
    /// becomes a loss of as much.
    pub const GAIN_INSTEAD: u8 = 7;
    /// [`REPEAT`] argument bits that make a creation row take a rider token
    /// (`gx_view::repl_index::routine::TOKEN_PLUS`, `TOKEN_SWAP`).
    pub const TOKEN_PLUS: u16 = 0x800;
    /// See [`TOKEN_PLUS`]: the token takes the place of the row's.
    pub const TOKEN_SWAP: u16 = 0xC00;
    /// With [`TOKEN_PLUS`]: one token for each creation row the entry meets.
    pub const TOKEN_THAT_MANY: u16 = 0x200;
    /// "One of each" of several faces, one row: the low six bits of the argument are the rider
    /// index of the first face, the three above them how many follow it
    /// (`gx_view::repl_index::routine::TOKEN_EACH`).
    pub const TOKEN_EACH: u16 = TOKEN_SWAP | TOKEN_THAT_MANY;
    /// The bits of a [`TOKEN_EACH`] argument above the first face's rider index.
    pub const EACH_MORE: u16 = 6;
    /// How many of the face's token faces the row of a routine word takes: the faces of a
    /// [`TOKEN_EACH`] row, one of any other rider, none of the rest.
    pub const fn riders(code: u16) -> usize {
        let (form, arg) = ((code >> 12) as u8, code & 0xFFF);
        if form == REPEAT && arg & TOKEN_EACH == TOKEN_EACH {
            1 + ((arg & (TOKEN_THAT_MANY - 1)) >> EACH_MORE) as usize
        } else {
            is_rider(code) as usize
        }
    }
    /// Whether a routine word is an exile rider or a [`REPEAT`] token rider:
    /// each takes the next index of the face's token faces.
    pub const fn is_rider(code: u16) -> bool {
        let (form, arg) = ((code >> 12) as u8, code & 0xFFF);
        form == EXILE_RIDER || (form == REPEAT && arg & 0x800 != 0) || super::from::is_token(code)
    }
    /// The exile zone code (`gx_core::exec::zone_code::EXILE`).
    pub const ZONE_EXILE: u16 = 5;
    /// Exile instead and create the rider's token (CR 614.1a, 614.6, 111.1).
    pub const EXILE_RIDER: u8 = 10;
    /// An [`EXILE_RIDER`] argument bit: the token is a reflexive trigger's
    /// (CR 603.12); the rider index is the bits below it.
    pub const REFLEX: u16 = 0x800;
    /// The zone-replacement lane's rewrites (M1P-8b; `arg` names which).
    pub const ZONE_REPL: u8 = 12;
    /// A [`ZONE_REPL`] argument flag for dredge (CR 702.52a); the low byte is N.
    pub const DREDGE: u16 = 0x100;
    /// A shield row's use (07 "Body shield rows", D-M1S-3): the entry a
    /// created prevention is served by. Its 12-bit argument is the source
    /// clause's subtype id for [`filter::NON_SUBTYPE_CREATURE`], and unused
    /// otherwise (the row's `remaining` is the amount).
    pub const SHIELD: u8 = 8;
    /// A [`SHIELD`] whose prevention carries the rider "you gain life equal to
    /// the damage prevented this way" (CR 615.5).
    pub const SHIELD_GAIN: u8 = 14;
    /// Umbra armor (CR 702.89a, 614.1a): remove all damage from the enchanted
    /// permanent and destroy the source Aura instead.
    pub const UMBRA_ARMOR: u8 = 15;
    /// The [`UMBRA_ARMOR`] sub-code that deals the damage to the entry's source
    /// permanent instead (CR 614.9; `gx_view::repl_index::permanent`).
    pub const DAMAGE_TO_SOURCE: u16 = 1;
    /// The sub-code that deals it to the entry's controller instead.
    pub const DAMAGE_TO_CONTROLLER: u16 = 2;
    /// The sub-code that deals it to the permanent the source is attached to.
    pub const DAMAGE_TO_HOST: u16 = 3;
    /// "All" for [`PREVENT`].
    pub const ALL: u16 = 0xFFF;
    /// A [`PREVENT`] of all the damage that also removes one +1/+1 counter
    /// from the damaged permanent, as one replacement (CR 615.5).
    pub const ALL_REMOVE_COUNTER: u16 = 0xFFE;
    /// A [`PREVENT`] of all the damage that also puts a +1/+1 counter on the
    /// damaged permanent for each 1 damage prevented (CR 615.5).
    pub const ALL_PUT_COUNTERS: u16 = 0xFFD;
    /// A [`PREVENT`] of all the damage that also removes one +1/+1 counter for
    /// each damage prevented (CR 615.5).
    pub const ALL_REMOVE_THAT_MANY: u16 = 0xFF9;
    /// A [`PREVENT`] of half the damage, rounded up (CR 615.1).
    pub const HALF_UP: u16 = 0xFFC;
    /// A [`PREVENT`] of all the damage whose controller then gains that much
    /// life (CR 615.5).
    pub const ALL_GAIN_LIFE: u16 = 0xFFB;
    /// A [`PREVENT`] of all the damage whose controller then exiles that many
    /// cards from the top of their library.
    pub const ALL_EXILE_TOP: u16 = 0xFFA;
    /// A [`PREVENT`] of all the damage whose controller then mills `n` times
    /// that many cards: `ALL_MILL + n`, `n` from 1 to 9 (CR 701.17a).
    pub const ALL_MILL: u16 = 0xFE0;

    /// The routine id of `form` with `arg` (12 bits).
    pub const fn code(form: u8, arg: u16) -> u16 {
        (form as u16) << 12 | (arg & 0xFFF)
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
/// the routine's argument, no source clause is `filter::ANY`, and one of the
/// routine's targets is `filter::SELF` (the row's recorded object). Any other
/// source filter has no code in the table yet, so the shield refuses.
pub fn created(x: &CreatedShield, st: &Subtypes) -> Result<ReplDef, Refusal> {
    // CR 615.1, 611.2c: "damage [target creature | this creature] would deal":
    // the row records that object (`SHIELD`'s recipient operand), and the
    // source clause is that object itself.
    if matches!(
        &x.sources,
        Filter::SameObject(ObjRef::Target(_) | ObjRef::Source)
    ) {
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
        Filter::AllOf(parts) => (filter::NON_SUBTYPE_CREATURE, not_subtype(parts, st)?),
        _ => return Err("engine:created shield sources".into()),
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
/// 615.2), or `0` for a filter that names no subtype. Every other part, and
/// any other shape, refuses.
fn not_subtype(parts: &[Filter], st: &Subtypes) -> Result<u16, Refusal> {
    let mut id = 0;
    for part in parts {
        match part {
            // CR 205.2a, 110.4a: every damage source a shield names is a
            // permanent, and a permanent that is not a creature deals no
            // combat damage (CR 510.2).
            Filter::Type(CardType::Creature) => {}
            Filter::Not(inner) => match inner.as_ref() {
                Filter::Subtype(name) if id == 0 => id = st.id(name)?,
                _ => return Err("engine:created shield sources".into()),
            },
            _ => return Err("engine:created shield sources".into()),
        }
    }
    // The routine's argument holds 12 bits, and a subtype id is never 0.
    if id > routine::ALL {
        return Err("engine:created shield subtype".into());
    }
    Ok(id)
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

/// The replacements of an amount: "you gain twice that much life instead"
/// (sb-run16, CR 614.1a), "that much plus `n`", and "you get twice that many
/// {E} instead" (CR 107.14), the seat's energy row.
fn amount_def(r: &Repl) -> ReplDef {
    let (kind, qualifier, form, n) = match r {
        Repl::GainLifeTimes(n) => (kind::GAIN_LIFE, qual::ANY, routine::MULTIPLY, *n),
        Repl::GetEnergyTimes(n) => (kind::ADD_COUNTERS, qual::ENERGY, routine::MULTIPLY, *n),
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
        Repl::EntersTapped(_)
        | Repl::EntersUntapped(_)
        | Repl::ToGraveyardInstead { .. }
        | Repl::DiesInstead { .. }
        | Repl::SelfToLibraryShuffled { .. }
        | Repl::SelfDiscardedInstead { .. }
        | Repl::RegenerateSelf
        | Repl::CantEnter { .. } => return crate::routine::m1p::zonerepl::row(r, out, pf),
        // A player's rule, not an event's (`player_rule::ban`, `player_rule::skip_step`):
        // a face compiles it itself, so one that comes here is inside another ability.
        Repl::CantCast { .. } => return Err("engine:cast ban site".into()),
        Repl::SkipStep { .. } => return Err("engine:skip step site".into()),
        Repl::RedirectDamage {
            sources,
            objects,
            players,
            kind: dk,
            to,
        } => redirect(sources, objects, players.as_ref(), *dk, *to)?,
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
        Repl::OnYourTurn(inner) => return turn::on_your_turn(inner, out, pf),
        Repl::When { cond, repl } => return turn::when_cond(cond, repl, out, pf),
        Repl::PreventCombatDamageToSelf => ReplDef {
            kind: kind::DAMAGE_DEALT,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        },
        // CR 614.1a, 111.1: each creation row under your control gains the
        // rider token, or becomes it.
        Repl::TokensChange { instead, .. } => token_rows::token_rider(*instead, false, out)?,
        Repl::TokensOf { .. } => return token_rows::tokens_of(r, out, pf),
        Repl::TokensMay(faces) => return token_rows::tokens_may(faces.len(), out),
        Repl::TokensEach { kind, tokens } => {
            return token_rows::tokens_each(kind, tokens.len(), out, pf);
        }
        Repl::GainLifeTimes(_) | Repl::GainLifePlus(_) | Repl::GetEnergyTimes(_) => amount_def(r),
        Repl::PutCounters(p) => put_counters::def(p, pf)?,
        Repl::GainLifeInstead { players, lose } => less::gain_def(players, *lose)?,
        Repl::DrawInstead { players, instead } => drawn::def(players, *instead)?,
        // CR 614.1a, 111.1: each creation row under your control is repeated.
        Repl::TokensTimes(n) => ReplDef {
            kind: kind::ZONE_MOVE,
            zq: ENTER,
            qualifier: qual::CREATED,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::REPEAT, u16::from(*n)),
            affected: filter::YOU,
            source: filter::ANY,
        },
        // CR 702.89a, 614.1a: if enchanted permanent would be destroyed,
        // instead remove all damage marked on it and destroy this Aura.
        Repl::UmbraArmor => {
            if crate::toggle::on("umbra-armor-dropped") {
                return Ok(());
            }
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
    };
    out.push(def);
    Ok(())
}
