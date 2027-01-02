//! `gx-prog::spell::cond`: the [`Cond`](super::Cond) kinds of a trigger's
//! intervening "if" (CR 603.4).

/// No condition.
pub const NONE: u8 = 0;
/// The number of battlefield objects passing the filter, compared with the value.
pub const COUNT: u8 = 1;
/// The source passes the filter.
pub const SOURCE: u8 = 2;
/// The source is on the battlefield under the controller's control and has
/// the Ring-bearer designation (CR 701.54e); with value 1, another creature is.
pub const RING_BEARER: u8 = 3;
/// The object the source is attached to now passes the filter (CR 301.5, 303.4).
pub const ATTACHED: u8 = 4;
/// The source is on the battlefield under the controller's control and its
/// echo is due for that controller (CR 702.30a, 603.4).
pub const ECHO: u8 = 5;
/// The source is a live object whose spell was kicked at least once (CR
/// 702.33d); with a non-zero [`super::Cond::value`], kicked with a kicker
/// cost whose kick bit (`casting::kick::bit`) is in that mask (CR 702.33f).
/// A non-zero [`super::Cond::cmp`] negates the test ("if it wasn't
/// kicked", CR 603.4).
pub const KICKED: u8 = 6;
/// The source's spell had its gift promised (CR 702.174b, 603.4).
pub const GIFT_PROMISED: u8 = 7;
/// The controller's life against that of its opponents still in the game
/// (CR 603.4, 119.1, 800.4a), as `value` says: [`AHEAD`] (some opponent has
/// more), [`BEHIND`], [`NONE_AHEAD`], [`NONE_LEVEL`], [`SOME_LEADS`] or [`EVENT_LEADS`].
pub const OPP_MORE_LIFE: u8 = 8;
/// The controller's number of objects passing the filter against that of its
/// opponents still in the game, each count read with that seat as the
/// filter's "you" (CR 603.4), as `value` says, like [`OPP_MORE_LIFE`].
pub const OPP_MORE_COUNT: u8 = 9;
/// The `value` of [`OPP_MORE_LIFE`] and [`OPP_MORE_COUNT`]: some opponent has more.
pub const AHEAD: i16 = 0;
/// Some opponent has less: "if you have more life than an opponent".
pub const BEHIND: i16 = 1;
/// No opponent has more: "if you have the most life or are tied for most life".
/// True with no opponent left.
pub const NONE_AHEAD: i16 = 2;
/// No opponent has as many: "if you have more cards in hand than each opponent".
/// True with no opponent left.
pub const NONE_LEVEL: i16 = 3;
/// Some one player in the game has more than each other player.
pub const SOME_LEADS: i16 = 4;
/// The player the event names has more than each other player.
pub const EVENT_LEADS: i16 = 5;
/// No other player has more than the source's defending player (CR 506.2, 508.5). False while there
/// is no such player.
pub const DEFENDER_UNBEATEN: i16 = 6;
/// The controller controls an object passing the filter whose property
/// (`value`, a `filter::prop` code: power, toughness or mana value) is the
/// greatest among all objects passing it, ties included (CR 603.4, 202.3).
pub const HIGHEST_OF: u8 = 10;
/// Beside the property of a [`HIGHEST_OF`] row: the object that the event moves has it, whoever controls that
/// one, not some object of the controller's (CR 603.10a). Tested when the event occurs, on a look-back event alone.
pub const OF_SUBJECT: i16 = 0x100;
/// The total power of the battlefield objects passing the filter compares
/// by `cmp` with `value` (CR 603.4, 208.1): "creatures you control have
/// total power 8 or greater".
pub const SUM_POWER_AT_LEAST: u8 = 11;
/// The controller's this-turn tally (the filter slot's id) equals `value`
/// after the event (first and nth each turn, CR 603.2); see [`tally_nth`].
pub const TALLY_NTH: u8 = 12;
/// The object the event names had a counter as it last existed (CR 603.10a,
/// 603.4): tested when the event occurs, on a look-back event ([`On::moves_subject`]).
pub const SUBJECT_HAD_COUNTERS: u8 = 13;
/// The number of counters of one kind on the object the event names, as
/// it last existed, compares by `cmp` with a threshold (CR 603.10a,
/// 603.4, 122.1): `value` packs the counter-pool id in its high byte and
/// the threshold in its low byte. Tested when the event occurs, on a
/// look-back event ([`On::moves_subject`]); last-known information never
/// changes, so it is not tested again on resolution.
pub const SUBJECT_COUNTERS: u8 = 26;
/// The controller's life total compares by `cmp` with `value` (CR 119.1, 603.4).
pub const LIFE: u8 = 14;
/// The life total of the seat the event names ("that player") compares by
/// `cmp` with `value` (CR 119.1, 603.4).
pub const EVENT_LIFE: u8 = 15;
/// The number of the controller's opponents still in the game (CR 102.2,
/// 102.3, 800.4a), compared with the value: "unless you have two or more
/// opponents".
pub const OPPONENTS: u8 = 16;
/// Like [`COUNT`], with the seat the event names ("that player"; a step
/// names the active seat) as the filter's "you" (CR 603.4): "if that
/// player has two or fewer cards in hand".
pub const EVENT_COUNT: u8 = 17;
/// The source's word choice as it entered is `value` (CR 607.2m, 614.12b,
/// 607.2f), tested when the event occurs and never at resolution (CR 603.4).
pub const CHOSEN_WORD: u8 = 18;
/// The event's own count (`c`) compares by `cmp` with `value` (CR 509.3e: the
/// number of creatures blocking the attacker), tested when the event occurs;
/// at resolution the count rides in `ctx.event_n`.
pub const EVENT_N: u8 = 19;
/// The current step is `value` (a `gx-core::control::step::id`, CR
/// 500.1), tested when the event occurs and never at resolution (CR
/// 603.4): "when this enters during the declare attackers step". Unused
/// until M1Z-8; the trigger path reads it as false until then.
pub const STEP: u8 = 20;
/// With [`STEP`], beside a timing window code in the low byte
/// ([`crate::casting::combat_window`]): the controller is in that window
/// (CR 500.1, 506.1, 102.1), tested as any step.
pub const IN_WINDOW: i16 = 0x100;
/// The controller holds the monarch designation (CR 726.2, 603.4): "if
/// you're the monarch", tested when the event occurs; the routine tests
/// it again on resolution with a `GET` of `filter::prop::MONARCH`.
pub const MONARCH: u8 = 21;
/// Whose monarchy a [`MONARCH`] row asks, in the low byte of its `value`; the high byte is the id of
/// the designation asked (CR 727.2: 1 the initiative); its `cmp` 1 negates the row (CR 726.2).
pub mod monarch {
    /// The controller's.
    pub const YOU: i16 = 0;
    /// Some player's.
    pub const ANY: i16 = 1;
    /// That of some opponent of the controller.
    pub const OPPONENT: i16 = 2;

    /// The `value` that asks `who` about designation `id`.
    pub const fn of(who: i16, id: u8) -> i16 {
        who | (id as i16) << 8
    }
}
/// A this-turn tally (the id in the filter slot, as [`TALLY_NTH`] carries
/// it; with [`super::tally::EVERY_SEAT`] summed over every seat, else the
/// controller's) compares by `cmp` with `value` (CR 603.4, 500.4): "if a
/// creature died this turn"; build it with [`super::turn_history`].
pub const TURN_HISTORY: u8 = 22;
/// The controller declared an attacker this turn (CR 508.1, 508.4, 603.4:
/// "if you attacked this turn"), tested when the event occurs; with a
/// `value` of 0 the test is inverted ("if you didn't attack this turn").
/// The routine tests it again on resolution with a `GET` of
/// `filter::prop::ATTACKED_THIS_TURN`.
pub const ATTACKED_THIS_TURN: u8 = 23;
/// Whose turn it is when the event occurs (CR 102.1, 603.4): `value` bit 0
/// is "is / is not"; bit 1 clear compares the controller (1 / 0), and bit 1
/// set compares the event's seat ("that player", CR 603.2: 3 / 2).
pub const ACTIVE: u8 = 24;
/// The stack object the event names (a cast spell, CR 601.2i) has at
/// least one target object passing the filter (CR 115.9b, 603.2): "a
/// spell that targets this creature", tested when the event occurs and
/// never at resolution. A player target never passes.
pub const SPELL_TARGETS: u8 = 25;
/// The [`SPELL_TARGETS`] row's `value` for "a spell that targets only a
/// single ..." (CR 707.10d): the spell's targets are all one object, and it
/// passes the filter. Without this bit it is "at least one target passes".
pub const ONLY_TARGET: i16 = 2;
/// The [`SPELL_TARGETS`] row's `value` bit for an ability that says "those creatures" of the spell's
/// targets (CR 603.2, 608.2c): its event group is the targets that pass the filter as it triggers, not
/// the spell.
pub const TARGETS_ARE_GROUP: i16 = 4;
/// The [`SPELL_TARGETS`] row's `value` bit for "that targets a creature or player": a target player passes
/// as well (CR 115.9b).
pub const OR_A_PLAYER: i16 = 8;
/// The source's spell, or the permanent it became, was cast for the
/// alternative cost `value` (`casting::alt`): the `facts` word's `ALT` (CR 118.9,
/// 702.74a, 603.4).
pub const ALT_PAID: u8 = 27;
/// Some one of the two member conditions of the row holds (CR 603.4):
/// "if A or B". The members sit beside the row
/// (`gx_view::ce::part::Program::trigger_cond_members`); a member of kind
/// [`NONE`] is no member and never holds.
pub const ANY_OF: u8 = 28;
/// Both member conditions of the row hold (CR 603.4): "if A and B"; a
/// member of kind [`NONE`] is no member and holds. Among the conditions of a face's replacements and player
/// rules (`Program::repl_cond`), the `value` rows after it hold together (CR 611.3a).
pub const ALL_OF: u8 = 29;
/// The source's renowned designation (0 or 1) compares by `cmp` with
/// `value` (CR 702.112a, 603.4): "if it isn't renowned" is `EQ 0`.
pub const RENOWNED: u8 = 30;
/// The seat the event names ("that player") has `cmp` of the controller's
/// own count of objects passing the filter (CR 603.4, 603.2): "if that
/// player controls more creatures than you". The filter carries "you";
/// it is read once with the event's seat as "you" and once with the
/// controller, and the two counts compare (the event's count `cmp` the
/// controller's).
pub const COUNT_VS_EVENT: u8 = 31;
/// As [`COUNT_VS_EVENT`] with the source's defending player (CR 506.2) in
/// the event's place: "if defending player controls more lands than you".
/// It holds only while the source attacks a player's side.
pub const COUNT_VS_DEFENDING: u8 = 32;
/// The objects passing the filter (counted as for [`COUNT`]) compare by
/// `cmp` with the number of counters of kind `value` (a counter id) on
/// the source (CR 603.4, 122.1): "if the number of attacking creatures is
/// greater than the number of quest counters on it".
pub const COUNT_VS_COUNTERS: u8 = 33;
/// The source's defending player (CR 506.2) has the most life of the
/// players still in the game, or is tied for it (CR 702.105a, 119.1). It
/// holds only while the source attacks a player's side.
pub const DEFENDER_MOST_LIFE: u8 = 34;
/// The event's object's per-turn count, under the link id in the filter slot,
/// compares by `cmp` with `value`, read after the event (CR 603.2); build it
/// with [`super::obj_turn_nth`].
pub const OBJ_TURN_NTH: u8 = 35;
/// Mana spent to cast the source (or with `mana_spent::EVENT_SUBJECT`, the
/// event's subject) compares by `cmp` with `value` (CR 601.2h, 207.2c, 603.4):
/// the query byte and subject flag sit in the filter slot (`tally_id`); build
/// it with [`super::mana_spent`].
pub const MANA_SPENT: u8 = 36;
/// The tested seat has max speed (`speed >= 4`, CR 702.179e, 603.4): `value` 0
/// tests the controller, 1 tests the event's seat ("that player"), 2 tests the
/// active player; a non-zero `cmp` negates the test.
pub const MAX_SPEED: u8 = 37;
/// The source's spell, or the permanent it became, was cast (CR 601.2a,
/// 603.4): `value` 0 holds when the `facts` word's cast-from zone is not 0,
/// else when it is `value` (the zone code + 1). `cmp == cmp::NE` negates the test.
pub const CAST_FROM: u8 = 38;
/// Flag bit on [`CAST_FROM`]'s `value` requiring the source to have been cast by
/// its controller (`facts::CAST_BY_OTHER == 0`, CR 601.2a, 603.4).
pub const CAST_FROM_BY_YOU: i16 = 0x100;
/// The attackers of the event's player: the creatures passing the filter that
/// were declared as attacking the player the `DeclareAttacker` event names
/// (CR 508.1b, 508.3b; never a planeswalker or a battle, never one that
/// entered attacking, CR 508.4) compare by `cmp` with `value`. It fails on an
/// event that attacks a permanent: "whenever one or more creatures you
/// control attack a player".
pub const ATTACKERS_ON_PLAYER: u8 = 39;
/// The event's attacker is the only creature declared as an attacker in its
/// declaration (CR 506.5, 508.4; one that entered attacking was never
/// declared): "whenever a creature you control attacks alone".
pub const ATTACKS_ALONE: u8 = 40;
/// The action of "you may do it, but only once each turn" was not taken this
/// turn by the source (CR 603.2h, 400.7), when the event occurs: [`super::Cond::value`]
/// is the ability index of the face (0 to 7), the mark `marks::link::ONCE_TAKEN`
/// plus that index holding the source's tag. The routine tests it again as the
/// ability resolves (`ONCE_TAKEN`), for two such abilities may be on the stack.
/// Not the row's `once` flag, which limits the triggering.
pub const ONCE_NOT_TAKEN: u8 = 41;

/// How many abilities of one face may carry the once-each-turn action
/// ([`ONCE_NOT_TAKEN`]): the value is the face's ability index below this, and
/// `gx_core::marks::link::ONCE_TAKEN` has one id for each.
pub const ONCE_TAKEN_N: u8 = 8;
/// The spell the event names was cast from the zone whose code + 1 is in the
/// low byte of `value` (CR 601.2a, 603.2): the `CastCommitted` event's cast
/// zone. When [`EVENT_CAST_CASTER_OWNS`] is set in `value`, also requires the
/// cast spell's owner to be its caster (its controller on the stack, CR 108.3,
/// 401.1, 402.1, 404.1). `cmp == cmp::NE` negates the combined test ("from
/// anywhere other than its caster's hand"). Fails on any other event.
pub const EVENT_CAST_FROM: u8 = 42;
/// Flag bit on [`EVENT_CAST_FROM`]'s `value` requiring the cast spell's owner
/// to equal its caster (CR 601.2a, 108.3).
pub const EVENT_CAST_CASTER_OWNS: i16 = 0x100;
/// The lowest life total among the seats still in the game (CR 119.1, 800.4a)
/// compared by `cmp` with `value`: "a player has N or less life". A seat that
/// has left the game has no life total and is skipped.
pub const LOWEST_LIFE: u8 = 43;
/// Some opponent of the controller, still in the game, has a count of objects
/// passing the filter (read for that seat as "you") that compares by `cmp`
/// with `value` (CR 102.2, 402.3, 800.4a): "an opponent has N or more cards in
/// their graveyard". One opponent's count, never the sum of them.
pub const OPP_COUNT: u8 = 44;
/// The X the source's spell was cast with (CR 107.3m; 0 for a permanent that
/// was not cast) compares by `cmp` with `value` (CR 603.4): "if X is 5 or
/// more" on an enters trigger.
pub const CAST_X: u8 = 45;
/// The other creature of the block pair the event names passes the filter
/// (CR 509.3a, 509.3d, 603.2): "whenever this creature blocks or becomes
/// blocked by a white creature". `value` 0 reads the attacker (the row's own
/// creature blocked), 1 the blocker (the row's own creature was blocked),
/// [`PAIR_DAMAGE_SOURCE`] the source of the damage the row's own object was dealt,
/// [`PAIR_DAMAGE_RECIPIENT`] the object the row's own object dealt damage to,
/// [`PAIR_DAMAGE_SOLE_TARGET`] the same one as its only target. No other
/// value is written; one the engine does not know reads no object and never holds.
pub const BLOCK_PAIR_OTHER: u8 = 46;
/// The [`BLOCK_PAIR_OTHER`] `value` of a damage row about its recipient: the
/// other object of the pair is the source of the damage (CR 120.3, 603.2).
pub const PAIR_DAMAGE_SOURCE: i16 = 2;
/// The [`BLOCK_PAIR_OTHER`] `value` of a damage row about its source: the other
/// object of the pair is the one dealt the damage (CR 120.3, 603.2).
pub const PAIR_DAMAGE_RECIPIENT: i16 = 3;
/// The [`BLOCK_PAIR_OTHER`] `value` of a damage row about its source, a spell: the
/// object dealt the damage is the spell's only target (CR 115.9c, 603.2); no filter is read.
pub const PAIR_DAMAGE_SOLE_TARGET: i16 = 4;
/// At least `value` (by `cmp`) creatures passing the filter were declared as
/// attacking the defending player of the `DeclareAttacker` event, a seat or the
/// controller of a planeswalker (CR 508.1b, 508.3b; never a battle, never one
/// that entered attacking, CR 508.4): "whenever one or more creatures attack
/// one of your opponents or a planeswalker they control". The row's seat bits
/// say which defenders it hears; this counts the same ones.
pub const ATTACKERS_ON_DEFENDER: u8 = 47;
/// The source entered with tribute and the opponent it chose did not have it
/// enter with the counters (CR 702.104a, 702.104b, 603.4): the source's tribute
/// mark is not "paid".
pub const TRIBUTE_UNPAID: u8 = 48;
/// The most spells any one player cast in the turn before this one (CR 603.4,
/// 601.2i; the header's `spells_prev_max`) compared by `cmp` with `value`: "if
/// no spells were cast last turn", "if a player cast two or more spells last
/// turn".
pub const SPELLS_LAST_TURN_MAX: u8 = 49;
/// The player the source directly attacks (CR 508.1b, 506.2; never a
/// planeswalker's controller or a battle's protector) has a count of objects
/// passing the filter (read for that seat as "you") comparing by `cmp` with
/// `value` (CR 508.3a, 603.2). False when the source attacks no player.
pub const DEFENDER_COUNT: u8 = 50;
/// The controller has the city's blessing (CR 702.131c, 702.131d, 603.4): "if
/// you have the city's blessing", tested when the event occurs; the routine
/// tests it again on resolution with a `GET` of `filter::prop::CITYS_BLESSING`.
pub const CITYS_BLESSING: u8 = 51;
/// The creature sacrificed to an exploit, which the event names beside the
/// exploiter, passes the filter as it was on the battlefield (CR 702.110b,
/// 603.2): "whenever a creature you control exploits a nontoken creature".
pub const EXPLOITED_OTHER: u8 = 52;

/// The number of different powers among the objects the filter names compares by
/// `cmp` with `value` (CR 208.1, 603.4): "if you control creatures with three or
/// more different powers".
pub const DISTINCT_POWERS: u8 = 53;
/// The number of card types among the cards the filter names compares by `cmp`
/// with `value` (CR 205.2a, 603.4): "if there are four or more card types among
/// cards in your graveyard".
pub const DISTINCT_TYPES: u8 = 54;
/// The number of different names among the objects the filter names compares by
/// `cmp` with `value` (CR 201.2, 603.4); an object without a name adds none.
pub const DISTINCT_NAMES: u8 = 55;
/// Some opponent still in the game has a number of poison counters that compares by
/// `cmp` with `value` (CR 122.1f, 102.2, 603.4, 800.4a): "if an opponent has three or
/// more poison counters".
pub const OPP_POISON: u8 = 56;
/// The damage one source deals one recipient in the event compares by `cmp` with `value`
/// (CR 120.3, 603.2): "whenever a source you control deals 5 or more damage to a player".
pub const EVENT_DAMAGE: u8 = 57;
/// All the damage the event's recipient is dealt at once (CR 510.2, 603.2c), by GE or GT.
pub const EVENT_DAMAGE_TO: u8 = 58;
/// All the damage the event's source deals at once (CR 510.2, 603.2c), by GE or GT.
pub const EVENT_DAMAGE_BY: u8 = 59;
/// The game is in the combat phase, from beginning of combat through end of combat (CR 506.1).
pub const DURING_COMBAT: u8 = 60;
/// The number of creatures in the controller's party (CR 700.8a) compares by `cmp` with
/// `value`: "if you have a full party".
pub const PARTY_SIZE: u8 = 64;
/// The controller's devotion to the colours of the high byte of `value` (WUBRG from bit 0;
/// CR 700.5) compares by `cmp` with its low byte.
pub const DEVOTION: u8 = 65;
/// The number of different mana values among the objects the filter names compares by `cmp`
/// with `value` (CR 202.3, 603.4).
pub const DISTINCT_MANA_VALUES: u8 = 61;
/// The most objects the filter names that have one name compares by `cmp` with `value`
/// (CR 201.2, 603.4).
pub const ONE_NAME: u8 = 62;
/// The most objects the filter names that have one creature type compares by `cmp` with
/// `value` (CR 205.3m, 603.4).
pub const ONE_CREATURE_TYPE: u8 = 63;
/// The total toughness of the objects the filter names compares by `cmp` with `value`
/// (CR 208.1, 603.4).
pub const SUM_TOUGHNESS: u8 = 66;
/// The number of colours among the objects the filter names compares by `cmp` with `value`
/// (CR 105.2, 603.4).
pub const DISTINCT_COLOURS: u8 = 67;
/// The controller's life total less the one they started with compares by `cmp` with `value`
/// (CR 103.4, 119.1, 603.4).
pub const LIFE_OVER_START: u8 = 68;
/// The counters the event puts on its object take that object's number of counters of the
/// event's kind from below `value` to `value` or more (CR 122.7, 603.2): "when the fourth plan
/// counter is put on this enchantment". Tested when the event occurs, never at resolution.
pub const COUNTER_NTH: u8 = 69;
/// The condition the row's own routine starts with, run when the event occurs by the ops the
/// ability runs again as it resolves: the general intervening "if" (CR 603.4). The value names the
/// ops ([`super::tested::span`]).
pub const TESTED: u8 = 70;
/// The delayed trigger still holds something: an object it was made with is where it was then, "if
/// the player hasn't played the card" (CR 603.4, 603.7c, 400.7). Read of the record's held set, so
/// only a delayed trigger that holds one has it.
pub const HOLDS: u8 = 71;
/// A spell or ability causes the event: its cost or its effect does it (CR 608.2, 601.2h, 614.6), read of
/// the control stack as the event occurs, and `value` is what is asked of it.
pub const CAUSED: u8 = 72;
/// The [`CAUSED`] row's `value` bits of who controls the cause: [`super::seat::ANY`], `YOU`, `OPPONENT`,
/// or all of them for the player the event names.
pub const CAUSED_BY: i16 = 3;
/// The [`CAUSED`] row's `value` bit: the filter is read of the cause, which must be on the stack.
pub const CAUSED_IS: i16 = 4;
/// The [`CAUSED`] row's `value` bit: whatever causes the event, or nothing does, but no player plays the land it moves
/// (CR 305.4, 701.18a).
pub const CAUSED_UNPLAYED: i16 = 8;

/// It is one of the controller's own first `value` turns of the game (CR 500.1, 102.1): their turn
/// now, and of the turns they have begun at most so many. `cmp` [`super::cmp::NE`] negates it.
pub const FIRST_TURNS: u8 = 73;
/// The permanent the event taps is being declared as an attacker (CR 508.1, 508.1f; `value` 1), or
/// isn't (0). Tested when the event occurs, never at resolution.
pub const DECLARED_ATTACKER: u8 = 75;
/// The turn is the one the delayed trigger waits for (CR 603.7a, 603.7b): of `value`
/// [`EXTRA_TURN`] the extra turn that was added as it was made, of [`NEXT_TURN`] the next turn of its
/// controller, of [`NEXT_TURN_OF_ANY`] the next turn. Read of the number the record keeps (`gx_prog::delayed::TURN`), so only a delayed
/// trigger of such a key has it.
pub const ITS_TURN: u8 = 74;
/// The `value` of [`ITS_TURN`] for the extra turn that the op before the `DELAY` added.
pub const EXTRA_TURN: i16 = 0;
/// The `value` of [`ITS_TURN`] for the next turn of the trigger's controller.
pub const NEXT_TURN: i16 = 1;
/// The `value` of [`ITS_TURN`] for the next turn, whoever's it is.
pub const NEXT_TURN_OF_ANY: i16 = 2;
/// The `value` of [`ITS_TURN`] for a turn of the player the record keeps, this one or a later one.
pub const TURN_OF_KEPT: i16 = 3;
/// The `value` of [`ITS_TURN`] for the next turn of the player the record keeps.
pub const NEXT_TURN_OF_KEPT: i16 = 4;
/// The draw is not the first of its player in that player's own draw step (CR 504.1, 121.2, 603.2),
/// read as the card is drawn. `cmp` [`super::cmp::NE`] negates it.
pub const LATER_DRAW: u8 = 76;

/// The source's defending player (CR 506.2, 508.5: also the controller of the planeswalker it
/// attacks) has a number of counters that compares by `cmp` with the low byte of `value`; the
/// high byte is the seat counter's id (CR 122.1). False while there is no such player.
pub const DEFENDER_COUNTERS: u8 = 77;

/// The player the damage event was dealt to is the defending player (CR 506.2, 508.5) of the source, or with
/// `value` 1 of what it is attached to. Read as the event occurs.
pub const DAMAGED_DEFENDER: u8 = 78;

/// The damage of the event compares by `cmp` with the toughness that the creature it was dealt to had as it was dealt,
/// whatever damage was marked on it (CR 120.3, 603.2).
pub const DAMAGE_VS_TOUGHNESS: u8 = 79;
/// The ability's controller is activating a craft ability (CR 602.2, 702.167a), read as the event occurs.
pub const CRAFTING: u8 = 80;

/// The kinds answered for a condition read outside a trigger, where no event
/// stands: a cast's, a cast ban's, a player rule's and a replacement's
/// (`gx-core::trigger::cond::view::holds_view_for`). That evaluator answers no
/// other, so a compiler refuses by name a row of any other kind for those
/// positions: a false there would read as "the condition is not met".
pub const OUTSIDE_TRIGGER: &[u8] = &[
    NONE,
    COUNT,
    SOURCE,
    ATTACHED,
    OPP_MORE_LIFE,
    OPP_MORE_COUNT,
    HIGHEST_OF,
    SUM_POWER_AT_LEAST,
    LIFE,
    OPPONENTS,
    MONARCH,
    CHOSEN_WORD,
    TURN_HISTORY,
    ATTACKED_THIS_TURN,
    ACTIVE,
    DEFENDER_MOST_LIFE,
    RENOWNED,
    MAX_SPEED,
    LOWEST_LIFE,
    OPP_COUNT,
    DEFENDER_COUNT,
    CITYS_BLESSING,
    DURING_COMBAT,
    STEP,
    PARTY_SIZE,
    DISTINCT_COLOURS,
    FIRST_TURNS,
    DISTINCT_POWERS,
    DEFENDER_COUNTERS,
    DISTINCT_TYPES,
];

/// The name of `kind` in [`ALL`].
pub fn name(kind: u8) -> &'static str {
    ALL.iter()
        .find(|(k, _)| *k == kind)
        .map_or("unknown", |(_, n)| n)
}

/// Every kind with its name: a new kind takes its line here and the next unused
/// number (`tests/id_registry.rs`).
pub const ALL: &[(u8, &str)] = &[
    (NONE, "NONE"),
    (COUNT, "COUNT"),
    (SOURCE, "SOURCE"),
    (RING_BEARER, "RING_BEARER"),
    (ATTACHED, "ATTACHED"),
    (ECHO, "ECHO"),
    (KICKED, "KICKED"),
    (GIFT_PROMISED, "GIFT_PROMISED"),
    (OPP_MORE_LIFE, "OPP_MORE_LIFE"),
    (OPP_MORE_COUNT, "OPP_MORE_COUNT"),
    (HIGHEST_OF, "HIGHEST_OF"),
    (SUM_POWER_AT_LEAST, "SUM_POWER_AT_LEAST"),
    (TALLY_NTH, "TALLY_NTH"),
    (SUBJECT_HAD_COUNTERS, "SUBJECT_HAD_COUNTERS"),
    (LIFE, "LIFE"),
    (EVENT_LIFE, "EVENT_LIFE"),
    (OPPONENTS, "OPPONENTS"),
    (EVENT_COUNT, "EVENT_COUNT"),
    (CHOSEN_WORD, "CHOSEN_WORD"),
    (EVENT_N, "EVENT_N"),
    (STEP, "STEP"),
    (MONARCH, "MONARCH"),
    (TURN_HISTORY, "TURN_HISTORY"),
    (ATTACKED_THIS_TURN, "ATTACKED_THIS_TURN"),
    (ACTIVE, "ACTIVE"),
    (SPELL_TARGETS, "SPELL_TARGETS"),
    (SUBJECT_COUNTERS, "SUBJECT_COUNTERS"),
    (ALT_PAID, "ALT_PAID"),
    (ANY_OF, "ANY_OF"),
    (ALL_OF, "ALL_OF"),
    (RENOWNED, "RENOWNED"),
    (COUNT_VS_EVENT, "COUNT_VS_EVENT"),
    (COUNT_VS_DEFENDING, "COUNT_VS_DEFENDING"),
    (COUNT_VS_COUNTERS, "COUNT_VS_COUNTERS"),
    (DEFENDER_MOST_LIFE, "DEFENDER_MOST_LIFE"),
    (OBJ_TURN_NTH, "OBJ_TURN_NTH"),
    (MANA_SPENT, "MANA_SPENT"),
    (MAX_SPEED, "MAX_SPEED"),
    (CAST_FROM, "CAST_FROM"),
    (ATTACKERS_ON_PLAYER, "ATTACKERS_ON_PLAYER"),
    (ATTACKS_ALONE, "ATTACKS_ALONE"),
    (ONCE_NOT_TAKEN, "ONCE_NOT_TAKEN"),
    (EVENT_CAST_FROM, "EVENT_CAST_FROM"),
    (LOWEST_LIFE, "LOWEST_LIFE"),
    (OPP_COUNT, "OPP_COUNT"),
    (CAST_X, "CAST_X"),
    (BLOCK_PAIR_OTHER, "BLOCK_PAIR_OTHER"),
    (ATTACKERS_ON_DEFENDER, "ATTACKERS_ON_DEFENDER"),
    (TRIBUTE_UNPAID, "TRIBUTE_UNPAID"),
    (SPELLS_LAST_TURN_MAX, "SPELLS_LAST_TURN_MAX"),
    (DEFENDER_COUNT, "DEFENDER_COUNT"),
    (CITYS_BLESSING, "CITYS_BLESSING"),
    (EXPLOITED_OTHER, "EXPLOITED_OTHER"),
    (DISTINCT_POWERS, "DISTINCT_POWERS"),
    (DISTINCT_TYPES, "DISTINCT_TYPES"),
    (DISTINCT_NAMES, "DISTINCT_NAMES"),
    (OPP_POISON, "OPP_POISON"),
    (EVENT_DAMAGE, "EVENT_DAMAGE"),
    (EVENT_DAMAGE_TO, "EVENT_DAMAGE_TO"),
    (EVENT_DAMAGE_BY, "EVENT_DAMAGE_BY"),
    (DURING_COMBAT, "DURING_COMBAT"),
    (PARTY_SIZE, "PARTY_SIZE"),
    (DEVOTION, "DEVOTION"),
    (DISTINCT_MANA_VALUES, "DISTINCT_MANA_VALUES"),
    (ONE_NAME, "ONE_NAME"),
    (ONE_CREATURE_TYPE, "ONE_CREATURE_TYPE"),
    (SUM_TOUGHNESS, "SUM_TOUGHNESS"),
    (DISTINCT_COLOURS, "DISTINCT_COLOURS"),
    (LIFE_OVER_START, "LIFE_OVER_START"),
    (COUNTER_NTH, "COUNTER_NTH"),
    (TESTED, "TESTED"),
    (HOLDS, "HOLDS"),
    (CAUSED, "CAUSED"),
    (FIRST_TURNS, "FIRST_TURNS"),
    (DECLARED_ATTACKER, "DECLARED_ATTACKER"),
    (ITS_TURN, "ITS_TURN"),
    (LATER_DRAW, "LATER_DRAW"),
    (DEFENDER_COUNTERS, "DEFENDER_COUNTERS"),
    (DAMAGED_DEFENDER, "DAMAGED_DEFENDER"),
    (DAMAGE_VS_TOUGHNESS, "DAMAGE_VS_TOUGHNESS"),
    (CRAFTING, "CRAFTING"),
];
