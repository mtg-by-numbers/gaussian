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
pub const COST: u16 = operand_x::AT_COST
    | counters::AT_COST
    | needs::ATTACHED
    | needs::SOURCE_CARD
    | needs::DEFENDER
    | needs::CHOSEN;
/// A blocking restriction, as blockers are declared (CR 509.1b): the
/// source's attachment is read (CR 301.5), and the choice it made as it entered (CR 607.2d).
pub const COMBAT: u16 = operand_read::AT_COMBAT | needs::ATTACHED | needs::CHOSEN;
/// The blocker side of a blocking restriction: [`COMBAT`], and the
/// blocker's counters are counted as blockers are declared (CR 122.1), and its abilities read (CR 113.10).
pub const COMBAT_BLOCKER: u16 = COMBAT | counters::AT_COMBAT | family::AT_SCOPE;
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
/// The objects a number of a spell's cost counts (CR 601.2f): the same ops ask as in [`ROUTINE`], and
/// before the cast there is no X, no target, no event and no permanent that made a choice.
pub const NUMBER: u16 = counters::AT_ROUTINE | family::AT_ROUTINE | needs::DEFENDER;
/// A trigger's subject filter, as the event is seen (CR 603.2, 603.4).
pub const TRIGGER: u16 = operand_read::AT_TRIGGER
    | counters::AT_TRIGGER
    | family::AT_TRIGGER
    | needs::ATTACHED
    | needs::MARK
    | needs::DEFENDER
    | needs::CHOSEN;
/// A watch of the spells cast (CR 601.2i): the spell's face is read as it becomes cast.
pub const CAST_WATCH: u16 = family::AT_TRIGGER;
/// A watch of the creatures that died (CR 700.4): what was on each as it died is read.
pub const DIED_WATCH: u16 = counters::AT_TRIGGER;
/// The spells a player can't cast (CR 601.3), asked as each would be on the stack: its face, and what
/// was chosen for the permanent with the ban (CR 607.2).
pub const CAST_BAN: u16 = family::AT_TRIGGER | needs::CHOSEN;
/// The spells and the sources that restricted mana may be spent on (CR 106.6): the face and the abilities of
/// each as it is paid for.
pub const MANA_ONLY: u16 = family::AT_TRIGGER;
/// The attackers a trigger-time count tests (`cond::COUNT`; CR 508.3a, 603.2):
/// each object's counters are read ("modified", CR 700.9), and whom it attacks (CR 508.1b).
pub const TRIGGER_COUNT: u16 = counters::AT_TRIGGER | needs::DEFENDER;
/// A static's program scope, as the layer walk tests a member (CR 611.3a).
pub const SCOPE: u16 =
    counters::AT_SCOPE | family::AT_SCOPE | needs::ATTACHED | needs::DEFENDER | needs::CHOSEN;
/// A replacement's affected filter, as the event is probed (CR 614.1): the
/// probe reads what the source is attached to (CR 303.4) and no combat state.
pub const REPLACEMENT: u16 = MADE | needs::CHOSEN | needs::ATTACHED;
/// What a grant to an object that enters asks of it (CR 614.1c, 614.12): the kind of card too.
pub const ENTERING: u16 = REPLACEMENT | family::AT_COUNT;
/// What is asked of an object about to go to a graveyard: the abilities it has where it is, too (CR 113.10).
/// The MARK of [`REPLACEMENT`] tells it from [`PERMITTED`].
pub const GOING: u16 = REPLACEMENT | needs::PRINTED;
/// The spell of a permission to cast from a zone, as that spell would be (CR 601.3e): the choices and counters of
/// the permission's source, what happened to the card this turn, and whether the spell has cycling.
pub const PERMITTED: u16 = CHOICE | needs::OPERANDS | needs::DEFENDER | needs::PRINTED;
/// What a permanent may enter as a copy of (CR 614.12a, 707.5): a number read as the choice is made, "the mana spent to
/// cast it" among them (CR 601.2h).
pub const ENTRY_COPY: u16 = needs::OPERANDS;
/// The same of a replacement an effect made, whose maker may be gone with its choice.
pub const MADE: u16 = counters::AT_SCOPE | needs::MARK;
/// The source of combat damage, live as it is dealt (CR 510.2): its counters,
/// its attachments and its place in the combat.
pub const COMBAT_SOURCE: u16 = counters::AT_SCOPE | needs::DEFENDER;
/// The source of any damage, which may have left (CR 608.2h): its counters, whether it is in the
/// combat and whether it entered this turn. What a source that left doesn't keep is refused before
/// (`left_source`).
pub const DAMAGE_SOURCE: u16 = counters::AT_SCOPE | needs::DEFENDER;
/// The source's entry choice (CR 607.2) and no more: a cost modifier's spell, a play-from-the-top permission
/// and a protection quality.
pub const CHOICE: u16 = needs::CHOSEN;
/// A trigger's intervening count (CR 603.4): `trigger::cond` fills whom
/// each creature attacks, the source's defending player (CR 506.2), its choice and its own power or
/// toughness ([`kind::PROP_OF`](gx_prog::filter::operand::kind) only), and
/// counts each permanent's counters ("a creature with a counter on it", CR 122.1), its base size and
/// its abilities (CR 208.4b, 113.10), with what the link rows say of it ("another unpaired creature",
/// CR 702.95a).
pub const COND: u16 = needs::DEFENDER
    | needs::MARK
    | needs::DEFENDING
    | needs::CHOSEN
    | operand_read::AT_TRIGGER
    | family::AT_COUNT
    | counters::AT_COUNT;
/// The count of a condition a permanent enters by (CR 614.12): the same count
/// (`trigger::cond::tally`), taken before the permanent is there.
pub const ENTRY_COND: u16 = counters::AT_COUNT;
/// The permanents an "as long as you control" gate counts in the layer walk
/// (CR 611.3a, `gx-view::chars::scope::count`), with what the static's own source has chosen (CR 607.2d;
/// nothing, when nothing was chosen).
pub const GATE: u16 = COUNTERS_THERE | needs::CHOSEN;
/// The host, or the permanents whose colours a gate counts: their counters alone, and no choice.
pub const COUNTERS_THERE: u16 = counters::AT_SCOPE;
/// The cards in exile such a gate counts: the keywords and the Adventure of the face each has (CR 406.1,
/// 702.51a, 716.1), and nothing else of its abilities
/// ([`Filter::reads_abilities_printed`](gx_prog::filter::Filter::reads_abilities_printed)).
pub const EXILE_GATE: u16 = family::AT_COUNT;
/// The permanents a static's size counts, in the same walk ([`GATE`]), with what is attached to
/// its source (CR 301.5, 303.4) and the choice the source made as it entered (CR 105.3, 607.2d).
pub const SIZE: u16 = GATE | needs::ATTACHED;
/// The cards in exile a permission names (CR 601.3): their counters (CR 122.1).
pub const EXILED: u16 = counters::AT_COUNT;
/// The facts every site fills, so no `fills` word names them: the
/// candidate builder (`gx-view::chars::candidate`) reads the subtype cells
/// and the commander mark for any filter that asks (CR 205.3, 903.3).
pub const EVERYWHERE: u16 = needs::SUBTYPES | needs::COMMANDER;
/// An activation condition on the ability's own source (CR 602.5b).
pub const ACTIVATION: u16 = counters::AT_ACTIVATION | needs::ATTACHED;
/// A trigger's condition on its own source (CR 603.4, 603.8): it fills the
/// source's damage seats and the candidate's own (`trigger::cond::holds`).
pub const STATE: u16 = counters::AT_STATE | needs::MARK;
/// A trigger row's intervening condition on its own source (CR 603.4): [`STATE`]
/// and the player and object the event names, with whom that object or the source attacks (CR 508.5,
/// `trigger::cond::holds`).
pub const INTERVENING: u16 = STATE | needs::EVENT_PLAYER | needs::DEFENDING;
/// The sources whose abilities can't be activated (CR 602.5): [`GUARD`], and what was chosen for the
/// permanent that says so (CR 607.2).
pub const UNUSABLE: u16 = GUARD | needs::CHOSEN;
/// The objects a permanent says can't be the targets of something (CR 115.1, 301.5, 303.4):
/// `gx_core::control::player_rules` fills what the permanent is attached to.
pub const GUARD: u16 = needs::ATTACHED;
