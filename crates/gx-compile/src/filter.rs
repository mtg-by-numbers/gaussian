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
    CardType, Colour, Filter, KeywordFamily, ObjRef, Prop, Relation, Supertype, Zone,
};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{
    self as pf, Atom, Clause, MAX_ATOMS, MAX_CLAUSES, Operand, atom, cmp, defender, needs, patch,
    sig, status,
};

use crate::layout::keyword_bit;

mod clause;
mod counters;
mod dnf;
mod family;
use dnf::dnf;
pub use dnf::peel_types;
mod operand;
pub(crate) use operand::NUMBER;
mod operand_read;
mod operand_reg;
mod operand_x;
mod relation;
pub mod sites;
pub(crate) use relation::{forward_ref, move_forward_exclusions};
mod subtypes;
use clause::{clause, simplify};
mod word;
pub use subtypes::{RiderKey, Subtypes};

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
    /// Anywhere else: an ability's target, or a filter with no site of its own.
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
    /// Whether the site is a meld set, where `Filter::Named` is the partner's name.
    pub(crate) partner: bool,
}

/// The `needs` bits ([`needs::X`], [`needs::OPERANDS`], [`needs::TARGETS`])
/// the engine fills at each kind of site, so a filter compiled there may read
/// them. A filter that reads one its site does not fill refuses: `compile`
/// fills none. Each operand lane owns its own constant in its own file.
pub mod fills {
    use super::{counters, family, needs, operand_read, operand_reg, operand_x, relation};

    /// A spell's or an ability's target spec, at choice, at castability and on
    /// resolution (CR 601.2c, 602.2b, 603.3d, 608.2b).
    pub const TARGET: u16 = operand_x::AT_TARGET
        | operand_read::AT_TARGET
        | relation::AT_TARGET
        | counters::AT_TARGET
        | family::AT_TARGET
        | needs::DEFENDING
        | needs::EVENT_PLAYER
        | needs::ATTACHED
        | needs::SOURCE_CARD
        | needs::MARK
        | needs::DEFENDER
        | needs::CHOSEN;
    /// A cost leg's object filter, at payment (CR 601.2h).
    pub const COST: u16 =
        operand_x::AT_COST | needs::ATTACHED | needs::SOURCE_CARD | needs::DEFENDER | needs::CHOSEN;
    /// A blocking restriction, as blockers are declared (CR 509.1b): the
    /// source's attachment is read (CR 301.5).
    pub const COMBAT: u16 = operand_read::AT_COMBAT | needs::ATTACHED;
    /// The blocker side of a blocking restriction: [`COMBAT`], and the
    /// blocker's counters are counted as blockers are declared (CR 122.1).
    pub const COMBAT_BLOCKER: u16 = COMBAT | counters::AT_COMBAT;
    /// A blocking restriction a resolving effect makes: it has no source
    /// permanent to read an attachment from.
    pub const COMBAT_EFFECT: u16 = operand_read::AT_COMBAT;
    /// A routine op's filter operand, once as the effect applies (CR 608.2h).
    pub const ROUTINE: u16 = needs::X
        | operand_reg::AT_ROUTINE
        | relation::AT_ROUTINE
        | counters::AT_ROUTINE
        | family::AT_ROUTINE
        | needs::ATTACHED
        | needs::SOURCE_CARD
        | needs::EVENT_PLAYER
        | needs::MARK
        | needs::DEFENDER
        | needs::CHOSEN;
    /// A trigger's subject filter, as the event is seen (CR 603.2, 603.4).
    pub const TRIGGER: u16 = operand_read::AT_TRIGGER
        | counters::AT_TRIGGER
        | family::AT_TRIGGER
        | needs::ATTACHED
        | needs::MARK
        | needs::DEFENDER
        | needs::CHOSEN;
    /// The attackers a trigger-time count tests (`cond::COUNT`; CR 508.3a, 603.2):
    /// each object's counters are read ("modified", CR 700.9).
    pub const TRIGGER_COUNT: u16 = counters::AT_TRIGGER;
    /// A static's program scope, as the layer walk tests a member (CR 611.3a).
    pub const SCOPE: u16 = counters::AT_SCOPE | needs::ATTACHED | needs::DEFENDER | needs::CHOSEN;
    /// A replacement's affected filter, as the event is probed (CR 614.1): the
    /// probe reads no attachment and no combat state.
    pub const REPLACEMENT: u16 = counters::AT_SCOPE | needs::CHOSEN;
    /// The source's entry choice (CR 607.2) and no more: a replacement's
    /// damage source, a cost modifier's spell, a play-from-the-top permission
    /// and a protection quality.
    pub const CHOICE: u16 = needs::CHOSEN;
    /// A trigger's intervening count (CR 603.4): `trigger::cond` fills whom
    /// each creature attacks, the source's choice and its own power or
    /// toughness ([`kind::PROP_OF`](gx_prog::filter::operand::kind) only).
    pub const COND: u16 = needs::DEFENDER | needs::CHOSEN | operand_read::AT_TRIGGER;
    /// The facts every site fills, so no `fills` word names them: the
    /// candidate builder (`gx-view::chars::candidate`) reads the subtype cells
    /// and the commander mark for any filter that asks (CR 205.3, 903.3).
    pub const EVERYWHERE: u16 = needs::SUBTYPES | needs::COMMANDER;
    /// An activation condition on the ability's own source (CR 602.5b).
    pub const ACTIVATION: u16 = counters::AT_ACTIVATION | needs::ATTACHED;
    /// A trigger's condition on its own source (CR 603.4, 603.8): it fills the
    /// source's damage seats and the candidate's own (`trigger::cond::holds`).
    pub const STATE: u16 = counters::AT_STATE | needs::MARK;
}

/// The refusal of "that player controls" (the triggering event's player, CR
/// 603.2) anywhere but a triggered ability's target.
pub const EVENT_PLAYER_SITE: &str = "engine:event player site";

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

fn cmp_code(c: Cmp) -> u8 {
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
        (false, Relation::EventSubject) => Ok(Lit::Atom(atom::EVENT_PLAYER, op, 1)),
        (true, Relation::EventSubject) => Err(EVENT_PLAYER_SITE.into()),
        (false, Relation::OpponentSeat(i)) => {
            Ok(Lit::Atom(atom::SEAT_OFFSET, op, i16::from(i) + 1))
        }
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
fn attached_to_lit(o: ObjRef, neg: bool) -> Result<Lit, Refusal> {
    let neg = neg ^ crate::toggle::on("attached-to-filter-inverted");
    match o {
        ObjRef::Source => Ok(Lit::Atom(
            atom::ATTACHED_TO_SOURCE,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            1,
        )),
        ObjRef::Target(i) => relation::attached_to(i, neg),
        _ => Err("engine:filter attached to atom".into()),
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

/// The [`atom::family`] bit of a keyword family.
fn family_bit(f: KeywordFamily) -> u8 {
    match f {
        KeywordFamily::Convoke => atom::family::CONVOKE,
    }
}

/// The attachment-state atom for `mask` (`neg`: the opposite).
fn worn_lit(mask: u8, neg: bool) -> Lit {
    Lit::Atom(
        atom::WORN,
        [cmp::EQ, cmp::NE][usize::from(neg)],
        i16::from(mask),
    )
}

/// Compiles a per-object this-turn history filter literal (CR 120.2a, 120.3,
/// 120.3d, 400.7, 403.4, 508.4, 508.6, 701.15a).
fn turn_history_lit(f: &Filter, neg: bool) -> Option<Result<Lit, Refusal>> {
    let kind = match f {
        Filter::EnteredThisTurn => atom::ENTERED_THIS_TURN,
        Filter::WasDealtDamageThisTurn => atom::WAS_DEALT_DAMAGE_THIS_TURN,
        Filter::AttackedThisTurn => atom::ATTACKED_THIS_TURN,
        Filter::DealtDamageThisTurn => atom::DEALT_DAMAGE_THIS_TURN,
        // CR 700.10: the permanent's activated-this-turn bit.
        Filter::ActivatedThisTurn => atom::ACTIVATED_THIS_TURN,
        // CR 120.3, 603.10a: creature dealt damage by the ability's source this turn.
        Filter::WasDealtDamageBy(ObjRef::Source) => atom::WAS_DEALT_DAMAGE_BY_SOURCE,
        Filter::WasDealtDamageBy(_) => return Some(Err("engine:filter damage pair atom".into())),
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
            return Some(Ok(Lit::Atom(
                atom::DEALT_DAMAGE_TO_PLAYER,
                [cmp::EQ, cmp::NE][usize::from(neg)],
                value,
            )));
        }
        _ => return None,
    };
    Some(Ok(Lit::Atom(kind, [cmp::EQ, cmp::NE][usize::from(neg)], 1)))
}

/// Compiles `Filter::SameObject(o)` (CR 109.2, 115.1, 301.5, 400.7e, 603.2).
fn same_object_lit(o: ObjRef, neg: bool, site: Site) -> Result<Lit, Refusal> {
    let op = [cmp::EQ, cmp::NE][usize::from(neg)];
    Ok(match o {
        // "Another": the spell is on the stack, its target is not (115.5).
        ObjRef::Source if neg && site == Site::SpellTarget => Lit::True,
        ObjRef::Source => Lit::Atom(atom::SOURCE, op, 1),
        ObjRef::AttachedToSource => Lit::Atom(atom::ATTACHED, op, 1),
        ObjRef::SourceCard | ObjRef::SourceBecame => Lit::Atom(atom::SOURCE_CARD, op, 1),
        ObjRef::Target(i) => relation::compile(i, neg, site)?,
        ObjRef::EventSubject => Lit::Atom(atom::EVENT_OBJECT, op, 1),
        _ => return Err("engine:filter same object atom".into()),
    })
}

pub(super) fn literal(
    f: &Filter,
    neg: bool,
    site: Site,
    table: &Subtypes,
    sx: &Scratch<'_>,
) -> Result<Lit, Refusal> {
    if let Some(lit) = turn_history_lit(f, neg) {
        return lit;
    }
    let st = |b: u32| sig_lit(sig::STATUS + b, neg);
    Ok(match f {
        Filter::Type(t) => sig_lit(sig::TYPES + type_bit(*t), neg),
        Filter::Supertype(s) => sig_lit(sig::SUPER + supertype_bit(*s), neg),
        Filter::Colour(c) => sig_lit(sig::COLOURS + colour_bit(*c), neg),
        Filter::Colourless => sig_lit(sig::COLOURS + 5, neg),
        Filter::Multicoloured => sig_lit(sig::COLOURS + 6, neg),
        Filter::Zone(z) => sig_lit(sig::ZONE + zone_code(*z), neg),
        Filter::Tapped => st(status::TAPPED),
        Filter::Token => st(status::TOKEN),
        Filter::Attacking => st(status::ATTACKING),
        Filter::Blocking => st(status::BLOCKING),
        // CR 508.1b, 506.4c: the seat the attacker's combat-table row names, or
        // a planeswalker of that player's (`Candidate::defender`).
        Filter::AttackingPlayer(r) => attacking(atom::ATTACKING_SEAT, *r, neg)?,
        Filter::AttackingPlayerOrWalker(r) => attacking(atom::ATTACKING_SEAT_OR_WALKER, *r, neg)?,
        // CR 122.1: a count of counters, read where the engine fills it.
        Filter::Counters { kind, cmp, value } => counters::compile(*kind, *cmp, value, neg)?,
        // CR 607.2a: built by CORE-2 (`routine::linked::exiled_with`).
        Filter::ExiledWith { link } => crate::routine::linked::exiled_with(*link)?,
        // CR 508.7a, 506.4: the creature was declared against the controller.
        Filter::AttackedControllerThisCombat => relation::attacked_you(neg),
        // CR 712.6, 701.27: the slot's TRANSFORMED bit.
        Filter::Transformed => st(status::TRANSFORMED),
        // CR 509.1h, 702.49c: unblocked attacking creature (declare blockers through end of combat).
        Filter::Unblocked => Lit::Atom(atom::UNBLOCKED, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 506.7: the combat row's had-to-attack bit.
        Filter::HadToAttack => {
            Lit::Atom(atom::HAD_TO_ATTACK, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        // CR 700.9, 301.5, 303.4: the candidate's attachment state, read where the
        // engine fills it (it shares the counters' sites).
        Filter::Modified => worn_lit(atom::worn::MODIFIED, neg),
        Filter::Equipped => worn_lit(atom::worn::EQUIPPED, neg),
        Filter::Enchanted => worn_lit(atom::worn::ENCHANTED, neg),
        // CR 301.5, 303.4, 702.151a: the candidate is attached to some object
        // (its own slot's attachment, read where the attachment is filled).
        Filter::IsAttached => {
            Lit::Atom(atom::ATTACHED_ANY, [cmp::EQ, cmp::NE][usize::from(neg)], 1)
        }
        // CR 702.51a: a fact of the face the candidate has, read where the engine
        // fills it (it shares the printed kinds' sites).
        Filter::HasFamily(f) => Lit::Atom(
            atom::FAMILY,
            [cmp::EQ, cmp::NE][usize::from(neg)],
            i16::from(family_bit(*f)),
        ),
        // Handled by `turn_history_lit` above.
        Filter::EnteredThisTurn
        | Filter::WasDealtDamageThisTurn
        | Filter::AttackedThisTurn
        | Filter::DealtDamageThisTurn
        | Filter::ActivatedThisTurn
        | Filter::WasDealtDamageBy(_)
        | Filter::DealtDamageToControllerBySource
        | Filter::ConvokedSource
        | Filter::DealtDamageToPlayer { .. } => return Err("compile:filter literal".into()),
        Filter::Card => st(status::CARD),
        Filter::Permanent => st(status::PERMANENT),
        Filter::Spell => st(status::SPELL),
        // CR 701.42b, 201.2a: in a meld set a name in the IR is the name of the
        // source's meld partner, so the compiler names no card id: the engine reads
        // the partner through `Program::meld_pair` (`FilterCx::meld_name`). At any
        // other site the name has no atom (#3940).
        Filter::Named(_) if !sx.partner => return Err("engine:name filter".into()),
        Filter::Named(_) => Lit::Atom(atom::MELD_PARTNER, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 903.3, 903.3d: the slot's commander marker, never a characteristic.
        Filter::Commander => Lit::Atom(atom::COMMANDER, if neg { cmp::NE } else { cmp::EQ }, 1),
        // CR 607.2, 614.1c: the source's own entry choice, read through the
        // filter context (`FilterCx::chosen_type`, `chosen_colour`).
        Filter::ChosenType => Lit::Atom(atom::CHOSEN_TYPE, if neg { cmp::NE } else { cmp::EQ }, 1),
        Filter::ChosenColour => {
            Lit::Atom(atom::CHOSEN_COLOUR, if neg { cmp::NE } else { cmp::EQ }, 1)
        }
        Filter::Keyword(k) => sig_lit(keyword_at(k.clone())?, neg),
        Filter::Controller(r) => relation_lit(false, *r, neg)?,
        Filter::Owner(r) => relation_lit(true, *r, neg)?,
        Filter::Compare(p, c, Value::Fixed(n)) => {
            let k = prop_atom(*p)?;
            let c = if neg { invert(*c) } else { *c };
            let v = i16::try_from(*n).map_err(|_| "compile:filter constant".to_owned())?;
            Lit::Atom(k, cmp_code(c), v)
        }
        // A right side that is not a constant: an operand the site reads
        // through the filter context ([`cmp::OPND0`], CR 107.3a, 601.2b).
        Filter::Compare(p, c, v) => {
            let c = if neg { invert(*c) } else { *c };
            let (flag, k) = operand::place(v, site, table, sx)?;
            Lit::Atom(prop_atom(*p)?, cmp_code(c) | flag, k)
        }
        // CR 205.3: a residual atom on the subtype's program id.
        Filter::Subtype(s) => {
            let id = i16::try_from(table.id(s)?).map_err(|_| "compile:subtype ids".to_owned())?;
            Lit::Atom(atom::SUBTYPE, if neg { cmp::NE } else { cmp::EQ }, id)
        }
        Filter::SameObject(o) => same_object_lit(*o, neg, site)?,
        Filter::AttachedTo(o) => attached_to_lit(*o, neg)?,
        Filter::BlockedBy(o) => blocked_by_lit(*o, neg)?,
        Filter::SharesNameWith(o) => relation::shares_name(*o, neg)?,
        // CR 601.2a, 601.2f: the zone a spell is cast from, read only where a cost is set.
        Filter::CastFrom(z) if site == Site::SpellCost => {
            sig_lit(sig::CAST_FROM + zone_code(*z), neg)
        }
        Filter::CastFrom(_) => return Err("engine:cast from filter site".into()),
        Filter::Any | Filter::AllOf(_) | Filter::AnyOf(_) | Filter::Not(_) => {
            return Err("compile:filter literal".into());
        }
    })
}

/// The atom of "attacking" a seat (`atom::ATTACKING_SEAT`: [`defender::YOU`] or
/// [`defender::OTHER`]) or of "attacking you or a planeswalker you control"
/// (`atom::ATTACKING_SEAT_OR_WALKER`: `You` only; CR 508.1b, 506.4c).
fn attacking(kind: u8, r: Relation, neg: bool) -> Result<Lit, Refusal> {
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
    if missing & needs::PRINTED != 0 {
        return Err(family::SITE.into());
    }
    if missing & needs::TARGETS != 0 {
        return Err("engine:filter same object site".into());
    }
    // CR 506.2: only a target spec's engine fills the defending player.
    if missing & needs::DEFENDING != 0 {
        return Err("engine:defending player site".into());
    }
    // CR 603.2: only a triggered ability's target fills the event's player.
    if missing & needs::EVENT_PLAYER != 0 {
        return Err(EVENT_PLAYER_SITE.into());
    }
    // CR 301.5: the object the source is attached to is read only where the
    // engine fills it.
    if missing & needs::ATTACHED != 0 {
        return Err(ATTACHED_SITE.into());
    }
    // CR 400.7e: the card the source became is read only where the engine fills it.
    if missing & needs::SOURCE_CARD != 0 {
        return Err(SOURCE_CARD_SITE.into());
    }
    // CR 510.2: the seats the source dealt damage to are read only where the
    // engine fills them.
    if missing & needs::MARK != 0 {
        return Err(MARK_SITE.into());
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
/// one reads its register.
pub fn compile_regs(
    f: &Filter,
    st: &Subtypes,
    regs: &[(Value, u8)],
) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        regs,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

/// [`compile_regs`] for the set an `Effect::Meld` chooses from (CR 701.42a): the
/// one site where `Filter::Named` compiles, to the meld-partner atom.
pub fn compile_partner(f: &Filter, st: &Subtypes) -> Result<pf::Filter, Refusal> {
    let sx = Scratch {
        partner: true,
        ..Scratch::default()
    };
    compile_in(f, Site::Routine, st, fills::ROUTINE, &sx)
}

fn build(f: &Filter, site: Site, st: &Subtypes, sx: &Scratch<'_>) -> Result<pf::Filter, Refusal> {
    let mut raw = Vec::new();
    for lits in dnf(f, false, site, st, sx)? {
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
        for (kind, cmp, mut value) in a {
            if kind == atom::SUBTYPE_IN {
                let ids = sx
                    .sets
                    .borrow()
                    .get(value as usize)
                    .cloned()
                    .unwrap_or_default();
                value = out
                    .push_subs(&ids)
                    .ok_or_else(|| "compile:filter subtypes".to_owned())?;
            }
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
    for (slot, o) in out.ops.iter_mut().zip(ops.iter()) {
        *slot = *o;
    }
    out.ops_n = ops.len() as u8;
    out.n = n as u8;
    out.atoms_n = atoms.len() as u8;
    Ok(out.with_reads())
}
