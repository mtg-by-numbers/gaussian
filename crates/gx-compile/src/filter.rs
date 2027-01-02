//! `gx-compile::filter`: filter to signature clauses + residual; read-sets.
//!
//! An IR [`Filter`] is pushed to negation normal form and expanded to its
//! disjunctive form (02 "Filter compile"). Each conjunction becomes one
//! [`Clause`]: type, supertype, colour, zone, status and keyword literals
//! set `mask` and `want` bits; "you control", "an opponent controls" and
//! their owner forms become the clause's context patch; power, toughness
//! and mana value comparisons become residual [`Atom`]s. A contradictory
//! conjunction is dropped. Literals the engine cannot test yet refuse the
//! filter with an `engine:` kind (a number that is neither a constant nor
//! the announced X, which an atom reads through the context), and
//! more than four clauses refuse with `compile:filter clauses`. A subtype
//! becomes a residual atom on its program id ([`Subtypes`], CR 205.3), and
//! "another" outside a spell's target an atom on the source (CR 109.2).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::filter::{
    CardType, ChosenQuality, Colour, ColourAmong, CombatHistory, Filter, ObjRef, PlayerRef, Prop,
    Relation, Supertype, TurnFact, Zone,
};
use gx_ir::keyword::Keyword;
use gx_ir::players::Quality;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{
    self as pf, Atom, Clause, MAX_ATOMS, MAX_CLAUSES, Operand, atom, cmp, defender, needs, patch,
    sig, status,
};

use crate::layout::keyword_bit;

mod arrived;
mod clause;
pub(crate) mod counters;
mod dnf;
pub(crate) mod family;
pub(crate) mod host;
use dnf::dnf;
pub use dnf::peel_types;
pub use family::KICKED_SITE;
pub use stack::TARGETS_SITE;
mod operand;
pub(crate) use operand::NUMBER;
mod operand_read;
pub(crate) use operand_read::declared as declared_number;
mod operand_reg;
mod operand_x;
pub(crate) mod relation;
pub mod sites;
pub(crate) use relation::{
    forward_ref, held, move_forward_exclusions, property_of, unmarked_body, word_places,
};
pub(crate) mod stack;
mod subtypes;
use clause::{clause, simplify};
mod word;
pub use subtypes::{EXTRA_NAME_BASE, EXTRA_NAME_CAP, RiderKey, Subtypes};

/// A compile refusal: an `engine:` or `compile:` kind name.
pub type Refusal = String;

/// Where a filter is tested: what "this object" can be there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Site {
    /// A spell's target: the source is on the stack, so "another" holds
    /// for any object outside the stack (CR 115.5).
    SpellTarget,
    /// A routine op's filter operand (a search, a choice, a test): its
    /// registers and the announced X are in the frame (CR 608.2h).
    Routine,
    /// A cost's object filter ("sacrifice a creature with mana value X").
    Cost,
    /// A static ability's scope, walked on every state change (CR 611.3a).
    Static,
    /// A trigger's subject filter (CR 603.2).
    TriggerSubject,
    /// A combat restriction or requirement (CR 508.1, 509.1).
    Combat,
    /// A cost modifier's spell filter, tested as a spell's cost is set (CR 601.2f): what
    /// [`Site::Other`] is, and the zone the spell is cast from is filled.
    SpellCost,
    /// A triggered ability's target, chosen once the ability is on the stack
    /// holding its event group (CR 603.3d, 603.2c): what [`Site::Other`] is, and
    /// the total over the event group is read.
    TriggerTarget,
    /// A watch of the spells cast (CR 601.2i): what [`Site::Other`] is, and the zone the spell
    /// was cast from and the cost it was cast for are read as it becomes cast.
    CastWatch,
    /// An object as it enters the battlefield (CR 614.12): what [`Site::Other`] is, and the zone
    /// its spell was cast from is read.
    Entering,
    /// An object of the event group of a trigger, as the event occurs (CR 603.2c, 603.4): only how it
    /// came to enter, the zone it came from, whether it was cast, from where and for what mana.
    EventGroup,
    /// An activated ability's target (CR 602.2b): what [`Site::Other`] is, and what the object has in
    /// common with a set is read.
    AbilityTarget,
    /// Anywhere else: a filter with no site of its own.
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Lit {
    /// `sig & mask == want` over these bits.
    Sig(u128, u128),
    /// A context patch.
    Patch(u8),
    /// A residual atom.
    Atom(u8, u8, i16),
    /// Always holds.
    True,
}

type Dnf = Vec<Vec<Lit>>;

/// What one filter's literals collect while the DNF is built: the subtype
/// sets its [`atom::SUBTYPE_IN`] literals name, by index until placement turns
/// each into a run of the filter (CR 205.3); the value operands its compares
/// read ([`operand`]); and the values a routine computed into registers
/// before its op, which a routine site's compares read (CR 608.2h).
#[derive(Default)]
pub(crate) struct Scratch<'a> {
    sets: std::cell::RefCell<Vec<Vec<u16>>>,
    ops: std::cell::RefCell<Vec<Operand>>,
    /// Whether an atom reads the announced X (an unstored operand 0).
    x: std::cell::Cell<bool>,
    /// `(value, register)` pairs a routine computed before the op.
    pub(crate) regs: &'a [(Value, u8)],
    /// The object the filter compares with that a routine holds, and its register (CR 608.2c).
    pub(crate) held: Option<(ObjRef, u8)>,
    /// Whether the filter asks for none of several sets ([`relation::joined`]).
    joined: std::cell::Cell<bool>,
    /// Whether the site is a meld set, where `Filter::Named` is the partner's name.
    pub(crate) partner: bool,
    /// Whether the site's object is a spell on the stack.
    spell: bool,
}

impl Scratch<'_> {
    /// Stores a set of ids or a descriptor for an atom's value to name and returns its index.
    pub(crate) fn set(&self, words: Vec<u16>) -> usize {
        let mut sets = self.sets.borrow_mut();
        sets.push(words);
        sets.len() - 1
    }
}

/// The literal of a card or token name: in a meld set (`partner`, CR 701.42b) the engine's meld
/// partner, else (CR 201.4, 111.4) the `NAME_IS` atom of the id the program's name table gives (allocating a
/// fresh non-card id when the table is active so absent cards match nothing and
/// tokens linked afterwards share the id), or a refusal when no name table was
/// given.
fn named_lit(table: &Subtypes, name: &str, neg: bool, partner: bool) -> Result<Lit, Refusal> {
    let op = if neg { cmp::NE } else { cmp::EQ };
    if partner {
        return Ok(Lit::Atom(atom::MELD_PARTNER, op, 1));
    }
    let id = table.resolve_card_name(name).ok_or("engine:name filter")?;
    // Wrong compiles, on purpose, for the scenario mutants: the name the source has now, and a
    // "not named" that takes a namesake too.
    if crate::toggle::on("card-name-is-the-sources-name") {
        return Ok(Lit::Atom(atom::SOURCE_NAME, op, 1));
    }
    if neg && crate::toggle::on("not-named-offers-namesakes") {
        return Ok(Lit::True);
    }
    Ok(Lit::Atom(atom::NAME_IS, op, id as i16))
}

/// The `needs` bits ([`needs::X`], [`needs::OPERANDS`], [`needs::TARGETS`])
/// the engine fills at each kind of site, so a filter compiled there may read
/// them. A filter that reads one its site does not fill refuses: `compile`
/// fills none. Each operand lane owns its own constant in its own file.
pub mod fills;

/// The refusal of "that player controls" (the triggering event's player, CR
/// 603.2) anywhere but a triggered ability's target.
pub const EVENT_PLAYER_SITE: &str = "engine:event player site";
/// The refusal of "they control" of the opponent who chooses a target, outside that target.
pub const NAMED_OPPONENT_SITE: &str = "engine:named opponent site";

/// The refusal of a filter that reads the object the source is attached to
/// (CR 301.5) at a site that does not fill it.
pub const ATTACHED_SITE: &str = "engine:attachment site";

/// The refusal of a filter that reads the card the source became (CR 400.7e)
/// at a site that does not fill it.
pub const SOURCE_CARD_SITE: &str = "engine:source card site";

/// The refusal of a filter that reads the seats the source dealt damage to
/// (CR 510.2) at a site that does not fill them.
pub const MARK_SITE: &str = "engine:damage history site";

/// The refusal of a read of the source's entry choice (CR 607.2) at a site that does not fill it.
pub const CHOSEN_SITE: &str = "engine:chosen value site";

/// The refusal of a read of whom the object attacks (CR 508.1b) at a site that does not fill it.
pub const DEFENDER_SITE: &str = "engine:attacked player site";
/// The refusal of "attacking alone" where the engine does not work it out (CR 506.5).
pub const ALONE_SITE: &str = "engine:attacking or blocking alone site";
/// The refusal of "is goaded" where the engine does not work it out (CR 701.15b).
pub const GOADED_SITE: &str = "engine:goaded site";

/// The refusal of a counters atom at a site that does not count them.
pub(crate) const COUNTER_SITE: &str = counters::SITE;

/// A residual atom before placement: kind, comparison, constant.
type RawAtom = (u8, u8, i16);

/// One conjunction's clause and its residual atoms.
type Conj = (Clause, Vec<RawAtom>);

/// The 02-signature bit of a card type.
pub const fn type_bit(t: CardType) -> u32 {
    t as u32
}

fn bit(at: u32) -> u128 {
    1u128 << at
}

fn sig_lit(at: u32, neg: bool) -> Lit {
    Lit::Sig(bit(at), if neg { 0 } else { bit(at) })
}

const fn supertype_bit(s: Supertype) -> u32 {
    s as u32
}

const fn colour_bit(c: Colour) -> u32 {
    c as u32
}

/// The zone code of the 02-signature `zone` byte.
pub const fn zone_code(z: Zone) -> u32 {
    z as u32
}

pub(crate) fn invert(c: Cmp) -> Cmp {
    match c {
        Cmp::Eq => Cmp::Ne,
        Cmp::Ne => Cmp::Eq,
        Cmp::Lt => Cmp::Ge,
        Cmp::Le => Cmp::Gt,
        Cmp::Gt => Cmp::Le,
        Cmp::Ge => Cmp::Lt,
    }
}

pub(crate) fn cmp_code(c: Cmp) -> u8 {
    match c {
        Cmp::Eq => cmp::EQ,
        Cmp::Ne => cmp::NE,
        Cmp::Lt => cmp::LT,
        Cmp::Le => cmp::LE,
        Cmp::Gt => cmp::GT,
        Cmp::Ge => cmp::GE,
    }
}

/// The residual atom kind of a compared property.
fn prop_atom(p: Prop) -> Result<u8, Refusal> {
    Ok(match p {
        Prop::Power => atom::POWER,
        Prop::Toughness => atom::TOUGHNESS,
        Prop::ManaValue => atom::MANA_VALUE,
        // No filter atom reads a colour count (CR 105.2): a routine `GET` does.
        Prop::ColorCount => return Err("engine:colour count filter".into()),
        Prop::StationPower => return Err("engine:station power filter".into()),
    })
}

/// Compiles a `Controller(r)` or `Owner(r)` filter literal (CR 109.5, 115.1c,
/// 506.2, 603.2).
fn relation_lit(owner: bool, r: Relation, neg: bool) -> Result<Lit, Refusal> {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    match (owner, r) {
        // CR 108.3, 115.1: an object a chosen player owns.
        (true, Relation::TargetPlayer(k)) => relation::owned_by_target(k, neg),
        (false, Relation::TargetPlayer(k)) => relation::controlled_by_target(k, neg),
        (false, Relation::DefendingPlayerOfSource) => Ok(Lit::Atom(atom::DEFENDING_PLAYER, op, 1)),
        (true, Relation::DefendingPlayerOfSource) => Err("engine:defending player owner".into()),
        // CR 303.4, 701.3a: the player the source Aura is attached to.
        // Wrong compile (CR 303.4, 109.5): the Aura's controller.
        (false, Relation::EnchantedPlayer) if crate::toggle::on("enchanted-controls-reads-you") => {
            Ok(Lit::Patch(relation_patch(Relation::You, false, neg)))
        }
        (false, Relation::EnchantedPlayer) => Ok(Lit::Atom(atom::ENCHANTED_PLAYER, op, 1)),
        // Wrong compile (CR 303.4, 109.5): the Aura's controller.
        (true, Relation::EnchantedPlayer) if crate::toggle::on("enchanted-owns-reads-you") => {
            Ok(Lit::Patch(relation_patch(Relation::You, true, neg)))
        }
        // CR 108.3: the player owns it.
        (true, Relation::EnchantedPlayer) => {
            Ok(Lit::Atom(atom::ENCHANTED_PLAYER, op, atom::OF_OWNER))
        }
        // CR 607.2d: the player the source chose as it entered.
        (false, Relation::ChosenPlayer) => Ok(Lit::Atom(atom::CHOSEN_PLAYER, op, 1)),
        (true, Relation::ChosenPlayer) => Err("engine:chosen player owner".into()),
        (false, Relation::EventSubject) => Ok(Lit::Atom(atom::EVENT_PLAYER, op, 1)),
        (true, Relation::EventSubject) => Err(EVENT_PLAYER_SITE.into()),
        // CR 601.2c: met by every permanent till an opponent is named.
        (false, Relation::NamedOpponent) if !neg => Ok(Lit::Atom(atom::EVENT_PLAYER, cmp::GE, 1)),
        (_, Relation::NamedOpponent) => Err(NAMED_OPPONENT_SITE.into()),
        (false, Relation::OpponentSeat(i)) => {
            Ok(Lit::Atom(atom::SEAT_OFFSET, op, i16::from(i) + 1))
        }
        // CR 109.4, 608.2h: the controller of an earlier target.
        (false, Relation::ControllerOf(ObjRef::Target(k))) => {
            relation::controlled_with_target(k, neg)
        }
        // CR 506.2, 508.5: the player the event's attacker attacks.
        (false, Relation::DefendingPlayerOf(ObjRef::EventSubject)) => {
            Ok(Lit::Atom(atom::DEFENDING_PLAYER, op, atom::OF_EVENT_OBJECT))
        }
        (_, Relation::ControllerOf(_)) => Err("engine:filter controller of object".into()),
        (_, Relation::DefendingPlayerOf(_)) => Err("engine:defending player of object".into()),
        (true, Relation::OpponentSeat(_)) => Err("engine:opponent seat relation".into()),
        // CR 608.2c: only a loop body's count reads the seat; the loop
        // compiler (`routine::players`) turns it into a register first.
        (_, Relation::Bound(_)) => Err("engine:bound player relation".into()),
        _ => Ok(Lit::Patch(relation_patch(r, owner, neg))),
    }
}

fn relation_patch(r: Relation, owner: bool, neg: bool) -> u8 {
    let you = (r == Relation::You) != neg;
    match (owner, you) {
        (false, true) => patch::CTRL_EQ,
        (false, false) => patch::CTRL_NE,
        (true, true) => patch::OWNER_EQ,
        (true, false) => patch::OWNER_NE,
    }
}

fn keyword_at(k: Keyword) -> Result<u32, Refusal> {
    let m = keyword_bit(k);
    if m == 0 {
        return Err("engine:keyword bit".into());
    }
    Ok(sig::KEYWORDS + m.trailing_zeros())
}

/// Compiles `Filter::AttachedTo(o)` (CR 301.5, 303.4, 608.2c): permanent
/// attached to the ability's source or an earlier/resolving target.
fn attached_to_lit(o: ObjRef, neg: bool, site: Site) -> Result<Lit, Refusal> {
    let neg = neg ^ crate::toggle::on("attached-to-filter-inverted");
    match o {
        ObjRef::Source => Ok(Lit::Atom(
            atom::ATTACHED_TO_SOURCE,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            1,
        )),
        ObjRef::Target(i) => relation::attached_to(i, neg),
        // CR 509.3a, 603.2: attached to the object the event names.
        ObjRef::EventSubject => Ok(Lit::Atom(
            if crate::toggle::on("attached-to-event-object-any") {
                atom::ATTACHED_ANY
            } else {
                atom::ATTACHED_TO_EVENT_OBJECT
            },
            [cmp::EQ, cmp::NE][usize::from(neg)],
            1,
        )),
        // CR 303.4, 608.2h: attached to the host the source has or last had.
        ObjRef::AttachedToSourceLki if site == Site::Routine => {
            let op = [cmp::EQ, cmp::NE][usize::from(neg)];
            Ok(if crate::toggle::on("attached-to-host-any") {
                Lit::Atom(atom::ATTACHED_ANY, op, 1)
            } else {
                Lit::Atom(atom::HOST_REF, op, pf::host_ref::ATTACHED_TO_HOST)
            })
        }
        _ => Err("engine:filter attached to atom".into()),
    }
}

/// Dispatches object-identity, attachment, blocking, and `ControllerHas` literals.
fn attached_or_controller_has(
    f: &Filter,
    neg: bool,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    match f {
        Filter::SameObject(o) => same_object_lit(*o, neg, site, sx.held),
        Filter::WordPlace(k) => same_object_lit(ObjRef::Target(*k), neg, site, sx.held),
        Filter::AttachedTo(o) => attached_to_lit(*o, neg, site),
        Filter::AttachedToPlayer(p) => attached_to_player_lit(*p, neg),
        Filter::AttachedToMatching(inner) => host::attached_to_matching(inner, neg),
        Filter::BlockedBy(o) => blocked_by_lit(*o, neg),
        Filter::BlockingObject(o) => blocking_lit(*o, neg),
        Filter::ControllerHas { cmp, count, filter } => {
            controller_has_lit(*cmp, *count, filter, neg, table, sx)
        }
        _ => Err("compile:filter literal".into()),
    }
}

/// Compiles `Filter::AttachedToPlayer(p)` (CR 303.4, 603.2): permanent attached to a player.
fn attached_to_player_lit(p: PlayerRef, neg: bool) -> Result<Lit, Refusal> {
    let PlayerRef::EventSubject = p else {
        return Err("engine:filter attached to player".into());
    };
    let kind = if crate::toggle::on("attached-to-player-is-any") {
        atom::ATTACHED_ANY
    } else {
        atom::ATTACHED_TO_PLAYER
    };
    Ok(Lit::Atom(kind, [cmp::EQ, cmp::NE][usize::from(neg)], 1))
}

/// Compiles `Filter::ControllerHas { cmp, count, filter }` (CR 109.4, 611.3a):
/// `value` packs count in bits 0..=6, kind bit in bit 7 (0 = card type bit, 1 = subtype index),
/// and type or subtype index in bits 8..=15.
fn controller_has_lit(
    c: Cmp,
    count: u8,
    filter: &Filter,
    neg: bool,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    if count > 127 {
        return Err("engine:filter controller has".into());
    }
    let op = turned(c, neg);
    let val = match filter {
        Filter::Type(t) => i16::from(count) | ((type_bit(*t) as i16) << 8),
        Filter::Subtype(s) => {
            let id = table.id(s)?;
            let mut sets = sx.sets.borrow_mut();
            let idx = sets.len();
            sets.push(vec![id]);
            i16::from(count) | 0x80 | ((idx as i16) << 8)
        }
        _ => return Err("engine:filter controller has".into()),
    };
    Ok(Lit::Atom(atom::CONTROLLER_HAS, op, val))
}

/// Compiles `Filter::BlockingObject(o)` (CR 509.1g, 603.2): a creature blocking the
/// ability's source, a target, or the object the event names.
fn blocking_lit(o: ObjRef, neg: bool) -> Result<Lit, Refusal> {
    let one = |kind| Ok(Lit::Atom(kind, [cmp::EQ, cmp::NE][usize::from(neg)], 1));
    match o {
        ObjRef::Source => one(atom::BLOCKING_SOURCE),
        ObjRef::EventSubject => one(atom::BLOCKING_EVENT_OBJECT),
        ObjRef::Target(i) => relation::blocking(i, neg),
        _ => Err("engine:filter blocking atom".into()),
    }
}

/// Compiles `Filter::BlockedBy(o)` (CR 509.1h, 509.2, 608.2h): attacking
/// creature blocked by the ability's source or an earlier/resolving target.
fn blocked_by_lit(o: ObjRef, neg: bool) -> Result<Lit, Refusal> {
    match o {
        ObjRef::Source => Ok(Lit::Atom(
            atom::BLOCKED_BY_SOURCE,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            1,
        )),
        ObjRef::Target(i) => relation::blocked_by(i, neg),
        _ => Err("engine:filter blocked by atom".into()),
    }
}

/// A fact of an object in this turn.
fn turn_fact_lit(fact: TurnFact, neg: bool) -> Lit {
    let status = |b, off| sig_lit(sig::STATUS + b, off);
    match fact {
        // CR 302.6: the bit says that they did not. Wrong toggle: whenever it came.
        TurnFact::ControlledSinceItBegan if crate::toggle::on("since-turn-began-is-always") => {
            status(status::PERMANENT, neg)
        }
        TurnFact::ControlledSinceItBegan => status(status::SICK, !neg),
    }
}

/// Compiles a per-object this-turn history filter literal (CR 120.2a, 120.3,
/// 120.3d, 400.7, 403.4, 508.4, 508.6, 701.15a).
fn turn_history_lit(f: &Filter, neg: bool) -> Option<Result<Lit, Refusal>> {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    let kind = match f {
        Filter::WasDealtDamageThisTurn => atom::WAS_DEALT_DAMAGE_THIS_TURN,
        Filter::AttackedThisTurn => atom::ATTACKED_THIS_TURN,
        Filter::DealtDamageThisTurn => atom::DEALT_DAMAGE_THIS_TURN,
        // CR 700.10: the permanent's activated-this-turn bit.
        Filter::ActivatedThisTurn => atom::ACTIVATED_THIS_TURN,
        // CR 120.3, 603.10a: creature dealt damage by the ability's source this turn.
        Filter::WasDealtDamageBy(ObjRef::Source) => atom::WAS_DEALT_DAMAGE_BY_SOURCE,
        // CR 120.3, 603.2: the candidate dealt damage to the event's object.
        Filter::DealtDamageTo(ObjRef::EventSubject) => atom::DEALT_DAMAGE_TO_EVENT_OBJECT,
        Filter::DealtDamageTo(_) => return Some(Err("engine:filter damage pair atom".into())),
        Filter::WasDealtDamageBy(_) => return Some(Err("engine:filter damage pair atom".into())),
        Filter::Crewed(..) | Filter::CrewedBy(..) => return Some(crewed_lit(f, neg)),
        // CR 510.2: controller dealt combat damage by source this turn.
        Filter::DealtDamageToControllerBySource => atom::DEALT_TO_CONTROLLER,
        // CR 702.51c: creatures that convoked the source spell.
        Filter::ConvokedSource => atom::CONVOKED_SOURCE,
        // CR 120.3a, 510.2, 102.2: damage to "you" or to an opponent this turn.
        Filter::DealtDamageToPlayer { players, combat } => {
            use atom::player_damage as pd;
            let rel = match players {
                Relation::You => pd::YOU,
                Relation::Opponent => pd::OPPONENT,
                _ => return Some(Err("engine:filter player damage relation".into())),
            };
            let value = rel | if *combat { pd::COMBAT } else { 0 };
            return Some(Ok(Lit::Atom(atom::DEALT_DAMAGE_TO_PLAYER, op, value)));
        }
        // CR 122.6, 102.2: counters put on it by "you", an opponent or anyone this turn.
        Filter::CountersPut { by, plus_one } => {
            use atom::counters_put as cp;
            let who = match by {
                Some(Relation::You) => cp::YOU,
                Some(Relation::Opponent) => cp::OPPONENT,
                None => cp::ANYONE,
                Some(_) => return Some(Err("engine:filter counters put relation".into())),
            };
            let value = who | if *plus_one { cp::PLUS_ONE } else { 0 };
            return Some(Ok(Lit::Atom(atom::COUNTERS_PUT, op, value)));
        }
        // CR 508.1, 611.3a.
        Filter::AttackedLastTurn { yours } => {
            use atom::last_turn as t;
            return Some(Ok(Lit::Atom(
                atom::ATTACKED_LAST_TURN,
                op,
                if *yours { t::YOURS } else { t::ITS_CONTROLLERS },
            )));
        }
        // CR 123.4.
        Filter::Stickered(kinds) => {
            return Some(Ok(Lit::Atom(atom::STICKERED, op, i16::from(*kinds))));
        }
        // CR 120.2a, 510.2.
        Filter::HasDealtDamage { combat } => {
            use gx_prog::enter::has_dealt as h;
            return Some(Ok(Lit::Atom(
                atom::HAS_DEALT,
                op,
                [h::ANY, h::COMBAT][usize::from(*combat)] as i16,
            )));
        }
        Filter::ThisTurn(fact) => return Some(Ok(turn_fact_lit(*fact, neg))),
        Filter::CombatHistory(f) => return Some(combat_history_lit(*f, neg)),
        // CR 702.95b.
        Filter::Paired { with_source } => {
            let bit = if *with_source {
                atom::worn::PAIRED_WITH_SOURCE
            } else {
                atom::worn::PAIRED
            };
            return Some(Ok(Lit::Atom(atom::PAIRED, op, i16::from(bit))));
        }
        _ => return None,
    };
    Some(Ok(Lit::Atom(kind, op, 1)))
}

/// Whether `f` asks for the owner and not the controller (CR 108.3, 108.4).
const fn owned(f: &Filter) -> bool {
    matches!(f, Filter::Owner(_))
}

/// The signature bit past those of the five colours: no colour, or more than one (CR 105.2).
const fn colours_bit(f: &Filter) -> u32 {
    sig::COLOURS
        + if matches!(f, Filter::Colourless) {
            5
        } else {
            6
        }
}

/// Compiles what a creature did in combat (CR 508.1, 509.1g, 509.1h, 702.154c) or a card's
/// arrival in a graveyard during this combat (CR 404.1, 506.1).
fn combat_history_lit(f: CombatHistory, neg: bool) -> Result<Lit, Refusal> {
    use atom::combat_history as v;
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    let combat_only = CombatHistory::ENLISTED | CombatHistory::PUT_IN_YARD;
    let (value, target) = match f.with {
        // CR 509.1g: the turn's mark says it. Wrong toggle: only a creature that is blocking now.
        None if !f.this_combat && f.did & (CombatHistory::ATTACKED | combat_only) == 0 => {
            if crate::toggle::on("blocked-this-turn-is-blocking") {
                return Ok(sig_lit(sig::STATUS + status::BLOCKING, neg));
            }
            let bit = |did, bit| if f.did & did == 0 { 0 } else { bit };
            let bits = bit(CombatHistory::BLOCKED, gx_prog::spell::BLOCKED)
                | bit(CombatHistory::WAS_BLOCKED, gx_prog::spell::WAS_BLOCKED);
            return Ok(Lit::Atom(atom::DONE_THIS_TURN, op, bits as i16));
        }
        None if f.this_combat && f.did & CombatHistory::WAS_BLOCKED == 0 => (v::ANY, 0),
        None => return Err("engine:filter was blocked this combat".into()),
        Some(ObjRef::Source) => (v::SOURCE, 0),
        Some(ObjRef::EventSubject) => (v::EVENT_OBJECT, 0),
        Some(ObjRef::Target(i)) if usize::from(i) < gx_prog::filter::MAX_TARGET_REFS => {
            (v::TARGET, i)
        }
        Some(_) => return Err("engine:filter combat history with".into()),
    };
    if f.with.is_some() && f.did & (CombatHistory::ATTACKED | combat_only) != 0 {
        return Err("engine:filter combat history with".into());
    }
    let mut bits = i16::from(
        f.did & (CombatHistory::ATTACKED | CombatHistory::BLOCKED | CombatHistory::WAS_BLOCKED),
    );
    if f.did & CombatHistory::ENLISTED != 0 {
        bits |= v::ENLISTED;
    }
    if f.did & CombatHistory::PUT_IN_YARD != 0 {
        bits |= v::PUT_IN_YARD;
    }
    let combat = if f.this_combat { v::THIS_COMBAT } else { 0 };
    let value = bits | combat | value | i16::from(target) << v::TARGET_SHIFT;
    Ok(Lit::Atom(atom::COMBAT_HISTORY, op, value))
}

/// Compiles who crewed or saddled what this turn (CR 702.122c, 702.171c).
fn crewed_lit(f: &Filter, neg: bool) -> Result<Lit, Refusal> {
    use atom::crewed as c;
    use gx_ir::cost::PowerTap;
    let (how, pair) = match f {
        Filter::Crewed(how, ObjRef::Source) => (how, c::SOURCE),
        Filter::Crewed(how, ObjRef::EventSubject) => (how, c::EVENT_OBJECT),
        Filter::CrewedBy(how, ObjRef::Source) => (how, c::BY_SOURCE),
        _ => return Err("engine:filter crewed pair".into()),
    };
    let value = match how {
        PowerTap::Crew => pair,
        PowerTap::Saddle => pair | c::SADDLED,
        PowerTap::Neither => return Err("engine:filter crewed pair".into()),
    };
    Ok(Lit::Atom(
        atom::CREWED,
        [cmp::EQ, cmp::NE][usize::from(neg)],
        value,
    ))
}

/// Compiles `Filter::SameObject(o)` (CR 109.2, 115.1, 301.5, 400.7e, 603.2).
fn same_object_lit(
    o: ObjRef,
    neg: bool,
    site: Site,
    held: Option<(ObjRef, u8)>,
) -> Result<Lit, Refusal> {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    Ok(match o {
        // "Another": the spell is on the stack, its target is not (115.5).
        ObjRef::Source if neg && site == Site::SpellTarget => Lit::True,
        ObjRef::Source => Lit::Atom(atom::SOURCE, op, 1),
        ObjRef::AttachedToSource => Lit::Atom(atom::ATTACHED, op, 1),
        // CR 608.2h, 303.4: the host the source has or last had.
        ObjRef::AttachedToSourceLki if site == Site::Routine => {
            Lit::Atom(atom::HOST_REF, op, pf::host_ref::IS_HOST)
        }
        ObjRef::SourceCard | ObjRef::SourceBecame => Lit::Atom(atom::SOURCE_CARD, op, 1),
        ObjRef::Target(i) => relation::compile(i, neg, site)?,
        ObjRef::HostOfTarget(i) => relation::host_of_target(i, neg)?,
        ObjRef::EventSubject => Lit::Atom(atom::EVENT_OBJECT, op, 1),
        // CR 113.10, 201.5a: an activation has no event, so its cost keeps the giver there.
        ObjRef::GrantingObject if site == Site::Cost => Lit::Atom(atom::EVENT_OBJECT, op, 1),
        // CR 400.7e, 603.3d: the card the event's object became.
        ObjRef::EventDestination if site == Site::TriggerTarget => {
            Lit::Atom(atom::EVENT_OBJECT, op, atom::BECAME)
        }
        // CR 608.2c, 400.7, 113.10: the object an earlier instruction moved, or the giver
        // named in a given trigger's body, in its routine register.
        ObjRef::Moved(_) | ObjRef::GrantingObject if site == Site::Routine => {
            let Some((_, r)) = held.filter(|(h, _)| *h == o) else {
                return Err("engine:filter same object atom".into());
            };
            let of = if o == ObjRef::GrantingObject && crate::toggle::on("giver-body-is-the-source")
            {
                pf::host_ref::of::SOURCE
            } else {
                pf::host_ref::of::REGISTER + r
            };
            Lit::Atom(
                atom::HOST_REF,
                op,
                pf::host_ref::shares(pf::host_ref::share::IDENTITY, of),
            )
        }
        _ => return Err("engine:filter same object atom".into()),
    })
}

/// The code of comparison `c`, or of its opposite under a "not".
fn turned(c: Cmp, neg: bool) -> u8 {
    cmp_code(if neg { invert(c) } else { c })
}

/// The atom of a state the candidate is in: its combat row, stored facts,
/// attachment and keyword families; `None` for any other filter.
fn state_lit(f: &Filter, neg: bool) -> Option<Lit> {
    let st = |b: u32| sig_lit(sig::STATUS + b, neg);
    let eq = |kind, v| Lit::Atom(kind, [cmp::EQ, cmp::NE][usize::from(neg)], v);
    Some(match f {
        // CR 509.1h, 702.49c: unblocked attacking creature (declare blockers through end of combat).
        Filter::Unblocked => Lit::Atom(atom::UNBLOCKED, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 506.7: the combat row's had-to-attack bit.
        Filter::HadToAttack => eq(atom::HAD_TO_ATTACK, 1),
        Filter::Blocked => eq(atom::BLOCKED, 1),
        Filter::Goaded => eq(atom::GOADED, 1),
        // CR 208.1: "power less than its toughness" is a difference below 0.
        Filter::PowerVsToughness(c) => Lit::Atom(atom::POWER_OVER_TOUGHNESS, turned(*c, neg), 0),
        Filter::TotalSize(c, n) => {
            let n = i16::try_from(*n).ok()?;
            Lit::Atom(atom::POWER_PLUS_TOUGHNESS, turned(*c, neg), n)
        }
        // CR 208.4b.
        Filter::BaseSize(p, c, n) => {
            let kind = match (p, n) {
                (Prop::Power, None) => atom::POWER_OVER_BASE,
                (Prop::Power, _) => atom::BASE_POWER,
                (Prop::Toughness, Some(_)) => atom::BASE_TOUGHNESS,
                _ => return None,
            };
            Lit::Atom(kind, turned(*c, neg), i16::try_from(n.unwrap_or(0)).ok()?)
        }
        // CR 109.3: a stored fact of the object, by number.
        Filter::EnteredThisTurn | Filter::Designated(_) | Filter::Alone => Lit::Atom(
            atom::FACT,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            family::fact(f),
        ),
        // CR 301.5, 303.4, 702.151a: the candidate is attached to some object
        // (its own slot's attachment, read where the attachment is filled).
        Filter::IsAttached => eq(atom::ATTACHED_ANY, 1),
        // CR 601.2a, 707.10: the cast-from fact of the facts word (`1` cast by another, `2` by controller).
        Filter::WasCast => Lit::Atom(atom::WAS_CAST, [cmp::GE, cmp::LT][usize::from(neg)], 1),
        Filter::WasCastByYou => eq(atom::WAS_CAST, 2),
        // CR 702.51a: a fact of the face the candidate has, read where the engine
        // fills it (it shares the printed kinds' sites).
        Filter::HasFamily(f) => {
            let (kind, bit) = family::asks(*f);
            eq(kind, bit)
        }
        Filter::Tapped => st(status::TAPPED),
        Filter::Token => st(status::TOKEN),
        Filter::Attacking => st(status::ATTACKING),
        Filter::Blocking => st(status::BLOCKING),
        // CR 701.27h: the signature says it.
        Filter::Transformed => st(status::TRANSFORMED),
        // CR 708.2, 406.3: the slot's FACE_DOWN bit.
        Filter::FaceDown => st(status::FACE_DOWN),
        // Wrong compile (CR 201.2a, 707.2): only what is face down has no name.
        Filter::Nameless if crate::toggle::on("no-name-is-face-down") => st(status::FACE_DOWN),
        Filter::Nameless => eq(atom::NAME_IS, atom::NO_NAME),
        Filter::Card => st(status::CARD),
        Filter::Permanent => st(status::PERMANENT),
        Filter::Spell => st(status::SPELL),
        // CR 903.3, 903.3d: the slot's commander marker, never a characteristic.
        Filter::Commander => Lit::Atom(atom::COMMANDER, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 607.2, 614.1c: the source's own entry choice, read through the
        // filter context (`FilterCx::chosen_type`, `chosen_colour`).
        Filter::ChosenType => Lit::Atom(atom::CHOSEN_TYPE, if neg { cmp::NE } else { cmp::EQ }, 1),
        Filter::ChosenColour => eq(atom::CHOSEN_COLOUR, 1),
        Filter::ChosenQuality(q) => match q {
            // CR 205.3i: the value says that a land type is asked for.
            ChosenQuality::LandType => Lit::Atom(
                atom::CHOSEN_TYPE,
                if neg { cmp::NE } else { cmp::EQ },
                atom::LAND_TYPE,
            ),
            ChosenQuality::CardType => {
                eq(atom::CHOSEN_QUALITY, i16::from(atom::quality::CARD_TYPE))
            }
            ChosenQuality::Parity => eq(atom::CHOSEN_QUALITY, i16::from(atom::quality::PARITY)),
            ChosenQuality::Object => {
                // Wrong compile (CR 607.2d): every object but the chosen one.
                let neg = neg != crate::toggle::on("chosen-object-is-any-other");
                let op = if neg { cmp::NE } else { cmp::EQ };
                Lit::Atom(atom::CHOSEN_QUALITY, op, i16::from(atom::quality::OBJECT))
            }
        },
        Filter::ChosenName => {
            let op = if neg { cmp::NE } else { cmp::EQ };
            // Wrong compile (CR 201.4, 607.2d): the source's own name for the chosen one.
            let own = crate::toggle::on("chosen-name-is-the-sources-own");
            Lit::Atom(
                atom::SOURCE_NAME,
                op,
                if own { 1 } else { atom::NAME_CHOSEN },
            )
        }
        _ => return None,
    })
}

/// A test of how a spell on the stack was cast or of what it targets.
fn cast_or_targets(f: &Filter, neg: bool, site: Site) -> Result<Lit, Refusal> {
    Ok(match f {
        // CR 601.2a, 601.2f, 601.2i: the zone a spell is cast from, read only where a cost is set and
        // as the spell becomes cast.
        Filter::CastFrom(z) => {
            if !matches!(
                site,
                Site::SpellCost
                    | Site::CastWatch
                    | Site::Entering
                    | Site::EventGroup
                    | Site::TriggerSubject
            ) {
                return Err("engine:cast from filter site".into());
            }
            sig_lit(sig::CAST_FROM + zone_code(*z), neg)
        }
        // CR 601.2f: read only as a cost modifier's whole spell filter (`costred`).
        // CR 115.9b: some target passes the clauses `build` adds for it.
        Filter::HasTargetMatching(_) => stack::fact(stack::matched(), neg),
        Filter::HasTargetPlayer(r) => stack::fact(stack::player(*r)?, neg),
        // CR 601.2i: a count, read only as a cost modifier's whole spell filter (`costred`).
        Filter::NthCast(..) => return Err("engine:nth spell cast".into()),
        // CR 702.185a: read of a spell only as it becomes cast.
        Filter::Warped if site == Site::CastWatch => stack::fact(atom::stack_fact::WARPED, neg),
        Filter::Warped => return Err("engine:cast for its warp cost site".into()),
        Filter::SingleTarget => stack::single(neg),
        Filter::OneSameTarget => stack::fact(stack::only(), neg),
        // CR 115.1, 506.2: a creature whose controller is a possible defending player.
        Filter::Player(q)
            if matches!(**q, Quality::PossibleDefender)
                && matches!(
                    site,
                    Site::SpellTarget | Site::AbilityTarget | Site::TriggerTarget
                ) =>
        {
            Lit::Atom(
                atom::SEAT_QUALITY,
                [cmp::EQ, cmp::NE][usize::from(neg)],
                atom::seat_quality::POSSIBLE_DEFENDER,
            )
        }
        // CR 115.1: only the filter of a target that is a player (`layout::quality`).
        Filter::Player(_) => return Err("engine:player quality site".into()),
        _ => return Err("compile:filter literal".into()),
    })
}

/// `p` is odd, or it is even, zero among them (CR 107.1).
fn parity(p: Prop, odd: bool) -> Result<Lit, Refusal> {
    // Wrong on purpose (test-only): odd and even change places.
    let odd = odd != crate::toggle::on("odd-and-even-swapped");
    Ok(Lit::Atom(
        prop_atom(p)?,
        if odd { cmp::ODD } else { cmp::EVEN },
        0,
    ))
}

/// How an object of the event group came to enter; `None` for any other filter.
fn how_it_entered(f: &Filter, neg: bool, site: Site) -> Option<Result<Lit, Refusal>> {
    let lit = match f {
        // CR 603.6a: the zone it came from, which the event says and nothing keeps.
        Filter::EnteredFrom(z) => sig_lit(sig::ZONE + zone_code(*z), neg),
        // CR 601.2h.
        Filter::ManaWasSpent => Lit::Atom(
            atom::FACT,
            if neg { cmp::NE } else { cmp::EQ },
            atom::fact::MANA_SPENT,
        ),
        _ => return None,
    };
    Some(match site {
        Site::EventGroup | Site::TriggerSubject => Ok(lit),
        _ => Err("engine:how it entered filter site".into()),
    })
}

pub(super) fn literal(
    f: &Filter,
    neg: bool,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let known = turn_history_lit(f, neg).or_else(|| state_lit(f, neg).map(Ok));
    if let Some(lit) = known.or_else(|| how_it_entered(f, neg, site)) {
        return lit;
    }
    Ok(match f {
        Filter::Type(t) => sig_lit(sig::TYPES + type_bit(*t), neg),
        Filter::Supertype(s) => sig_lit(sig::SUPER + supertype_bit(*s), neg),
        Filter::Colour(c) => sig_lit(sig::COLOURS + colour_bit(*c), neg),
        Filter::Colourless | Filter::Multicoloured => sig_lit(colours_bit(f), neg),
        Filter::Zone(z) => sig_lit(sig::ZONE + zone_code(*z), neg),
        // CR 508.1b, 506.4c: the seat the attacker's combat-table row names, or
        // a planeswalker of that player's (`Candidate::defender`).
        Filter::AttackingPlayer(r) => attacking(atom::ATTACKING_SEAT, *r, neg)?,
        Filter::AttackingPlayerOrWalker(r) => attacking(atom::ATTACKING_SEAT_OR_WALKER, *r, neg)?,
        // CR 122.1: a count of counters, read where the engine fills it.
        Filter::Counters { kind, cmp, value } => counters::compile(*kind, *cmp, value, neg, table)?,
        Filter::ExiledWith { .. } | Filter::CreatedWith => crate::routine::linked::lit(f, neg),
        // CR 508.7a, 506.4: the creature was declared against the controller.
        Filter::AttackedControllerThisCombat => relation::attacked_you(neg),
        // CR 113.1c, 113.3: an ability on the stack, of either sort or of one (`stack`).
        Filter::StackAbility(a) => stack::sort(*a, neg)?,
        Filter::Named(_)
        | Filter::Keyword(_)
        | Filter::Controller(_)
        | Filter::Owner(_)
        | Filter::Parity(..)
        | Filter::CounterParity(..)
        | Filter::Compare(..)
        | Filter::Subtype(_) => basic_lit(f, neg, site, table, sx)?,
        Filter::SameObject(_)
        | Filter::WordPlace(_)
        | Filter::AttachedTo(_)
        | Filter::AttachedToPlayer(_)
        | Filter::AttachedToMatching(_)
        | Filter::BlockedBy(_)
        | Filter::BlockingObject(_)
        | Filter::ControllerHas { .. } => attached_or_controller_has(f, neg, site, table, sx)?,
        // CR 700.9, 301.5, 303.4: the candidate's attachment state, read where the
        // engine fills it (it shares the counters' sites).
        Filter::Modified | Filter::Equipped | Filter::Enchanted | Filter::HasAttached(_) => {
            host::worn(f, neg, table, sx)?
        }
        Filter::SharesNameWith(_)
        | Filter::SharesWith(..)
        | Filter::Alike { .. }
        | Filter::SharesWithSet(..)
        | Filter::SharesWithOther(..) => relation::shares(f, (neg, site), table, sx)?,
        Filter::SharesColourAmong(a) => colour_among_lit(*a, neg),
        Filter::CastFrom(_)
        | Filter::HasTargetMatching(_)
        | Filter::HasTargetPlayer(_)
        | Filter::NthCast(..)
        | Filter::Warped
        | Filter::SingleTarget
        | Filter::Player(_)
        | Filter::OneSameTarget => cast_or_targets(f, neg, site)?,
        Filter::ArrivedThisTurn(from) => arrived::lit(*from, neg)?,
        // Handled by `turn_history_lit`, `state_lit`, or `how_it_entered` above, or no one literal.
        _ => return Err("compile:filter literal".into()),
    })
}

/// Compiles basic name, keyword, controller/owner, parity, compare, and subtype literals.
fn basic_lit(
    f: &Filter,
    neg: bool,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    match f {
        Filter::Named(n) => named_lit(table, n, neg, sx.partner),
        Filter::Keyword(k) => Ok(sig_lit(keyword_at(k.clone())?, neg)),
        Filter::Controller(r) | Filter::Owner(r) => relation_lit(owned(f), *r, neg),
        Filter::Parity(p, odd) => parity(*p, *odd != neg),
        Filter::CounterParity(odd) => Ok(counters::parity(*odd != neg)),
        Filter::Compare(p, c, v) => compare_lit((*p, turned(*c, neg)), v, site, table, sx),
        Filter::Subtype(s) => subtype_lit(table.id(s)?, neg),
        _ => Err("compile:filter literal".into()),
    }
}

/// The property `p` compared by `op` with `v` ([`compared_with`]).
fn compare_lit(
    (p, op): (Prop, u8),
    v: &Value,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    let (flag, k) = compared_with(v, site, table, sx)?;
    Ok(Lit::Atom(prop_atom(p)?, op | flag, k))
}

/// What a filter compares with: a constant, or an operand the site reads through the filter context
/// ([`cmp::OPND0`], CR 107.3a, 601.2b), with its flag.
fn compared_with(
    v: &Value,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<(u8, i16), Refusal> {
    let Value::Fixed(n) = v else {
        return operand::place(v, site, table, sx);
    };
    let n = i16::try_from(*n).map_err(|_| "compile:filter constant".to_owned())?;
    Ok((0, n))
}

/// CR 205.3: a residual atom on the subtype's program id.
fn subtype_lit(id: u16, neg: bool) -> Result<Lit, Refusal> {
    let id = i16::try_from(id).map_err(|_| "compile:subtype ids".to_owned())?;
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(atom::SUBTYPE, op, id))
}

/// CR 105.1, 105.2: the colours tied for most common among permanents, read as tested.
fn colour_among_lit(a: ColourAmong, neg: bool) -> Lit {
    Lit::Atom(
        atom::COMMON_COLOUR,
        if neg { cmp::NE } else { cmp::EQ },
        match a {
            ColourAmong::MostCommonPermanents => atom::colour_among::MOST_COMMON,
            ColourAmong::YourCreatures => atom::colour_among::YOUR_CREATURES,
        },
    )
}

/// The atom of "attacking" a seat (`atom::ATTACKING_SEAT`: [`defender::YOU`] or
/// [`defender::OTHER`]) or of "attacking you or a planeswalker you control"
/// (`atom::ATTACKING_SEAT_OR_WALKER`: `You` only; CR 508.1b, 506.4c).
fn attacking(kind: u8, r: Relation, neg: bool) -> Result<Lit, Refusal> {
    // CR 603.2, 607.2d: the player the event names has an atom of its own, and the chosen player.
    let named = match r {
        _ if kind != atom::ATTACKING_SEAT => None,
        Relation::EventSubject => Some(atom::ATTACKING_EVENT_PLAYER),
        Relation::ChosenPlayer => Some(atom::ATTACKING_CHOSEN_PLAYER),
        _ => None,
    };
    if let Some(of) = named {
        let op = if neg { cmp::NE } else { cmp::EQ };
        return Ok(Lit::Atom(of, op, 1));
    }
    let code = match (r, kind) {
        (Relation::You, _) => defender::YOU,
        (Relation::Opponent, atom::ATTACKING_SEAT_OR_WALKER) => defender::OTHER,
        (Relation::Opponent, atom::ATTACKING_SEAT) => defender::OTHER,
        // A target player's seat is not a code the atom has.
        (_, atom::ATTACKING_SEAT) => return Err("engine:attacking player relation".into()),
        _ => return Err("engine:attacking player or planeswalker relation".into()),
    };
    let op = if neg { cmp::NE } else { cmp::EQ };
    Ok(Lit::Atom(kind, op, i16::from(code)))
}

/// Refusal when a pre-cast spell site (cost change, cast ban, flash grant, or
/// library/cast permission) tests whether a spell is face down: `face_candidate`
/// does not set `status::FACE_DOWN` while cost/payment changes are frozen (CR 708.4).
pub const FACE_DOWN_SPELL: &str = "engine:face down spell filter";

/// Whether any clause of `f` tests the `FACE_DOWN` status bit (CR 708.2).
pub(crate) fn reads_face_down(f: &pf::Filter) -> bool {
    let bit = 1u128 << (sig::STATUS + status::FACE_DOWN);
    f.clauses
        .iter()
        .take(usize::from(f.n))
        .any(|c| c.mask & bit != 0)
}

/// Returns `f` unchanged unless a clause tests whether a spell is face down,
/// in which case it refuses [`FACE_DOWN_SPELL`].
pub(crate) fn refuse_face_down_spell(f: pf::Filter) -> Result<pf::Filter, Refusal> {
    if reads_face_down(&f) {
        Err(FACE_DOWN_SPELL.into())
    } else {
        Ok(f)
    }
}

/// Compiles one filter for `site`, numbering subtypes in `st`, at a site
/// whose engine fills nothing beyond the object: a compare against a value
/// that is not a constant refuses (`engine:filter number`), and so does a
/// relation to an earlier target (`engine:filter same object`).
pub fn compile(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    compile_with(f, site, st, 0)
}

/// [`compile`] for a routine's filter operand, which reads `ctx.x` (a search,
/// a choice, a test; CR 107.3a, 601.2b) and what else [`fills::ROUTINE`] names.
pub fn compile_x(f: &Filter, site: Site, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    compile_with(f, site, st, fills::ROUTINE)
}

/// [`compile`] at a site whose engine fills the [`needs`] bits `fills` (one
/// of the [`fills`] constants): a filter that reads anything else refuses.
pub fn compile_with(
    f: &Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
) -> Result<pf::Filter, Refusal> {
    compile_in(f, site, st, fills, &Scratch::default())
}

/// The refusal of an object or a player the filter reads and the site does not fill.
fn unfilled(missing: u16) -> Option<&'static str> {
    // CR 506.2: only a target spec's engine fills the defending player.
    if missing & needs::DEFENDING != 0 {
        return Some("engine:defending player site");
    }
    // CR 603.2: only a triggered ability's target fills the event's player.
    if missing & needs::EVENT_PLAYER != 0 {
        return Some(EVENT_PLAYER_SITE);
    }
    // CR 301.5: the object the source is attached to is read only where the engine fills it.
    if missing & needs::ATTACHED != 0 {
        return Some(ATTACHED_SITE);
    }
    // CR 400.7e: the card the source became is read only where the engine fills it.
    if missing & needs::SOURCE_CARD != 0 {
        return Some(SOURCE_CARD_SITE);
    }
    // CR 510.2: the seats the source dealt damage to are read only where the
    // engine fills them.
    if missing & needs::MARK != 0 {
        return Some(MARK_SITE);
    }
    None
}

/// Refuses what only the filter of a `target` may ask, anywhere else.
/// What a spell targets is also read of the spell a trigger's row hears (`layout::trigger`).
fn of_a_target(pf: &pf::Filter, fills: u16) -> Result<(), Refusal> {
    let target = fills == fills::TARGET;
    // CR 601.2c: only the later target of a word compares with the word's first; the two
    // share the context's cell with the event's object.
    if pf.alike().is_some() && (!target || pf.reads_event_ref()) {
        return Err("engine:filter targets alike".into());
    }
    // CR 109.4, 611.3a: controller-count filter atoms are tested in target legality and static scopes.
    if pf.holds(atom::CONTROLLER_HAS)
        && fills != fills::TARGET
        && fills | needs::MARK != fills::SCOPE | needs::MARK
    {
        return Err("engine:filter controller has".into());
    }
    if target {
        return Ok(());
    }
    // CR 601.2c: only a target's chooser is a named opponent.
    if pf.reads_named_opponent() {
        return Err(NAMED_OPPONENT_SITE.into());
    }
    // CR 113.7: an ability's source is read where a target is judged and nowhere else.
    if pf.reads_ability_source() {
        return Err(stack::SITE.into());
    }
    if pf.reads_targets_of_stack() && fills != fills::TRIGGER {
        return Err(stack::TARGETS_SITE.into());
    }
    Ok(())
}

/// Refuses a filter that asks for two of the marks one bit of a candidate holds, and a trigger's for the one it
/// can't have.
fn one_mark(pf: &pf::Filter, site: Site) -> Result<(), Refusal> {
    // CR 508.1: one bit says that it attacked in the last turn of the player the filter names.
    if pf.last_attack().is_some_and(|of| pf.last_attack_of(of ^ 1)) {
        return Err("engine:filter last turns of two players".into());
    }
    // CR 123.4: the same bit says that it has a sticker of a kind the filter names.
    let asks = |a: &&pf::Atom| a.kind == atom::STICKERED;
    let stickers = pf.atoms.iter().filter(asks).count() as u32;
    // CR 120.2a, 510.2: the same bit says that it has dealt the damage the filter names.
    // CR 607.2a, 607.2c, 509.1g: and that the filter's source exiled or created it, or that it blocked.
    // CR 509.1: one test may name more than one thing a creature did, and any of them is enough.
    let fought = |a: &&pf::Atom| matches!(a.kind, atom::DONE_THIS_TURN | atom::COMBAT_HISTORY);
    let used = &pf.atoms[..usize::from(pf.atoms_n).min(pf.atoms.len())];
    if pf.has_dealt().count_ones()
        + used.iter().filter(fought).count() as u32
        + u32::from(pf.last_attack().is_some())
        + pf.links_asked()
        + stickers
        > 1
    {
        return Err("engine:filter two marks of one bit".into());
    }
    // CR 607.2c, 400.7: the row that says what created a token goes with it, and comes after it entered.
    if site == Site::TriggerSubject && pf.exiled_with() == Some(gx_prog::enter::CREATED_WITH_LINK) {
        return Err("engine:a trigger on a token created with the source".into());
    }
    Ok(())
}

/// [`compile_with`] with `sx` holding what the caller computed beforehand
/// (a routine's registers, CR 608.2h).
pub(crate) fn compile_in(
    f: &Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
    sx: &Scratch<'_>,
) -> Result<pf::Filter, Refusal> {
    let pf = build(f, site, st, sx)?;
    // CR 509.1g, 603.2, 607.2d: the source's pairs, the event object's and the attacks on the
    // event's player or the chosen one share one bit.
    let shared = [
        pf.holds(atom::BLOCKING_SOURCE) || pf.holds(atom::BLOCKED_BY_SOURCE),
        pf.holds(atom::BLOCKING_EVENT_OBJECT),
        pf.holds(atom::ATTACKING_EVENT_PLAYER),
        pf.holds(atom::ATTACKING_CHOSEN_PLAYER),
    ];
    if shared.iter().filter(|x| **x).count() > 1 {
        return Err("engine:filter blocking two objects".into());
    }
    // CR 611.3a: only the layer walk sees whom a creature attacks beside what the source chose.
    if pf.holds(atom::ATTACKING_CHOSEN_PLAYER) && fills | needs::MARK != fills::SCOPE | needs::MARK
    {
        return Err("engine:attacking the chosen player outside a static".into());
    }
    one_mark(&pf, site)?;
    // CR 608.2c: one place holds the event's object or the one a register names, never both.
    if pf.held_register().is_some() && pf.reads_event_ref() {
        return Err("engine:filter shares with two objects".into());
    }
    // CR 400.7e: one word holds the event's object or what it became, never both.
    let names = |v| {
        pf.atoms
            .iter()
            .take(usize::from(pf.atoms_n))
            .any(|a| a.kind == atom::EVENT_OBJECT && a.value == v)
    };
    if pf.reads_event_became() && (names(1) || pf.reads_event_defending()) {
        return Err("engine:filter event object and what it became".into());
    }
    let missing = pf.needs
        & (needs::X
            | needs::OPERANDS
            | needs::TARGETS
            | needs::DEFENDING
            | needs::COUNTERS
            | needs::PRINTED
            | needs::EVENT_PLAYER
            | needs::ATTACHED
            | needs::SOURCE_CARD
            | needs::MARK)
        & !fills;
    // CR 122.1: only a site that counts counters may test a count of them, and
    // one count serves one kind.
    if missing & needs::COUNTERS != 0 {
        return Err(counters::SITE.into());
    }
    if !pf.counter_kinds() {
        return Err(counters::KINDS.into());
    }
    // CR 702.51a: the face's keyword families are read only where the engine fills them.
    family::check(&pf, fills)?;
    if missing & needs::TARGETS != 0 {
        return Err("engine:filter same object site".into());
    }
    of_a_target(&pf, fills)?;
    // CR 702.33d: a trigger's row says itself which events are about a spell.
    if pf.reads_paid_option() && !sx.spell && fills != fills::TRIGGER {
        return Err(family::KICKED_SITE.into());
    }
    // CR 701.15b: only a trigger's subject is asked whether it is goaded.
    if pf.reads_goaded() && fills != fills::TRIGGER {
        return Err(GOADED_SITE.into());
    }
    // CR 506.5: a target, live, and what a trigger's event names, before the event is written.
    if pf.reads_alone() && ![fills::TRIGGER, fills::TARGET].contains(&fills) {
        return Err(ALONE_SITE.into());
    }
    if let Some(site) = unfilled(missing) {
        return Err(site.into());
    }
    // CR 607.2: the source's entry choice is read only where the engine fills it.
    if pf.needs & needs::CHOSEN & !fills != 0 {
        return Err(CHOSEN_SITE.into());
    }
    // CR 508.1b: only a combat read counts; the bit is shared with the history atoms.
    if fills & needs::DEFENDER == 0 && pf.reads_combat_defender() {
        return Err(DEFENDER_SITE.into());
    }
    if missing != 0 {
        return Err(operand::NUMBER.into());
    }
    Ok(pf)
}

/// [`compile_x`] at a routine site whose values `regs` (`(value, register)`
/// pairs) the routine computed before its op (CR 608.2h): a compare against
/// one reads its register. `held`: the object of the resolution the filter compares with, in its
/// register ([`relation::held`]).
pub fn compile_regs(
    f: &Filter,
    st: &Subtypes,
    regs: &[(Value, u8)],
    held: Option<(ObjRef, u8)>,
) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        regs,
        held,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

/// [`compile_regs`] of a test of a target that is a spell on the stack.
pub fn compile_spell(f: &Filter, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        spell: true,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

/// [`compile_regs`] for the set an `Effect::Meld` chooses from (CR 701.42a):
/// `Filter::Named` compiles to the meld-partner atom.
pub fn compile_partner(f: &Filter, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        partner: true,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

/// [`compile_with`] for a meld card's condition filter naming its own meld
/// partner (CR 701.42b): `Filter::Named` compiles to the meld-partner atom.
pub fn compile_partner_with(
    f: &Filter,
    site: Site,
    st: &Subtypes,
    fills: u16,
) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        partner: true,
        ..Scratch::default()
    };
    compile_in(f, site, st, fills, &sx)
}

fn build(f: &Filter, site: Site, st: &Subtypes, sx: &Scratch<'_>) -> Result<pf::Filter, Refusal> {
    let mut raw = Vec::new();
    sx.joined.set(relation::joined(f));
    let mut all = dnf(f, false, site, st, sx)?;
    if let Some(x) = stack::aimed(f)? {
        // A target is read as it is now, with nothing else filled (CR 115.9b).
        compile_in(x, site, st, 0, sx)?;
        for mut lits in dnf(x, false, site, st, sx)? {
            lits.push(stack::fact(atom::stack_fact::TARGET, false));
            all.push(lits);
        }
    }
    for lits in all {
        if let Some(conj) = clause(&lits)? {
            if conj.0.mask == 0 && conj.0.patch == patch::NONE && conj.1.is_empty() {
                return Ok(pf::Filter::ANY);
            }
            raw.push(conj);
        }
    }
    let simplified = simplify(raw);
    let mut out = pf::Filter::ANY;
    let mut atoms: Vec<Atom> = Vec::new();
    let mut n = 0usize;
    for (c, a) in simplified {
        if c.mask == 0 && c.patch == patch::NONE && a.is_empty() {
            return Ok(pf::Filter::ANY);
        }
        let slot = out
            .clauses
            .get_mut(n)
            .ok_or_else(|| "compile:filter clauses".to_owned())?;
        *slot = c;
        for (kind, cmp, value) in a {
            let value = place_subs(kind, value, sx, &mut out)?;
            if let Some(x) = atoms
                .iter_mut()
                .find(|x| (x.kind, x.cmp, x.value) == (kind, cmp, value))
            {
                x.clauses |= 1 << n;
            } else {
                atoms.push(Atom {
                    kind,
                    cmp,
                    value,
                    clauses: 1 << n,
                });
            }
        }
        n += 1;
    }
    if n == 0 {
        return Err("compile:filter matches nothing".into());
    }
    if atoms.len() > MAX_ATOMS || n > MAX_CLAUSES {
        return Err("compile:filter atoms".into());
    }
    for (slot, a) in out.atoms.iter_mut().zip(&atoms) {
        *slot = *a;
    }
    // Operand 0 unstored is the announced X: a filter reads X or computed
    // values, never both (no card compares the two).
    let ops = sx.ops.borrow();
    if sx.x.get() && !ops.is_empty() {
        return Err(operand::NUMBER.into());
    }
    relation::set_beside_stack(&atoms, &ops)?;
    for (slot, o) in out.ops.iter_mut().zip(ops.iter()) {
        *slot = *o;
    }
    out.ops_n = ops.len() as u8;
    if atoms
        .iter()
        .filter(|a| a.kind == atom::HAS_ATTACHED)
        .count()
        > 1
    {
        return Err("engine:attached permanent filter".into());
    }
    out.n = n as u8;
    out.atoms_n = atoms.len() as u8;
    Ok(out.with_reads())
}

/// Resolves any subtype-set index carried by `SUBTYPE_IN` or `CONTROLLER_HAS` into `out.subs`.
fn place_subs(
    kind: u8,
    value: i16,
    sx: &Scratch<'_>,
    out: &mut pf::Filter,
) -> Result<i16, Refusal> {
    if kind == atom::SUBTYPE_IN {
        let ids = sx
            .sets
            .borrow()
            .get(value as usize)
            .cloned()
            .unwrap_or_default();
        return out
            .push_subs(&ids)
            .ok_or_else(|| "compile:filter subtypes".to_owned());
    }
    if kind == atom::HAS_ATTACHED {
        let words = sx
            .sets
            .borrow()
            .get(value as usize)
            .cloned()
            .ok_or_else(|| "engine:attached permanent filter".to_owned())?;
        let used = usize::from(out.subs_n);
        if let Some(start) = out
            .subs
            .get(..used)
            .and_then(|u| u.windows(words.len()).position(|w| w == words.as_slice()))
        {
            return Ok((start | words.len() << 8) as i16);
        }
        let dest = out
            .subs
            .get_mut(used..used + words.len())
            .ok_or_else(|| "compile:filter subtypes".to_owned())?;
        dest.copy_from_slice(&words);
        out.subs_n = (used + words.len()) as u8;
        return Ok((used | words.len() << 8) as i16);
    }
    if kind == atom::CONTROLLER_HAS && value & 0x80 != 0 {
        let idx = ((value as u16) >> 8) as usize;
        let ids = sx.sets.borrow().get(idx).cloned().unwrap_or_default();
        let run = out
            .push_subs(&ids)
            .ok_or_else(|| "compile:filter subtypes".to_owned())?;
        let start = (run as u16) & 0xff;
        return Ok((value & 0xff) | ((start as i16) << 8));
    }
    Ok(value)
}
