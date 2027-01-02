//! `gx-core::marks`: the engine's own link ids (the links pool's namespace)
//! and its inherent routine ids (the ability word's), in one registry
//! (D-ARCH1, the placement rule's row 3: an id is never picked by grep).
//!
//! Design: [01-store-identity-zones.md](../../../docs/hld/01-store-identity-zones.md#facts-word)
//! and [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md#linked-ability-record).
//!
//! Two namespaces, two lists:
//!
//! - [`link`] is a `LinkedAbilityRecord.link` value in the store's links pool
//!   (05 "Linked-ability record"). CR 607 card-ability ids come from the
//!   program; every id the engine mints lies in `ENGINE` (permanent for as
//!   long as the object it marks, CR 400.7) or `PER_TURN` (freed when any
//!   turn begins), or is `LOYALTY`; the once-each-turn key also sets
//!   `ACT_LIMIT_BIT`.
//! - [`routine`] is an ability word the engine mints for a built-in routine
//!   (`trig_index::ABILITY_RECORD` clear). Every id lies in `0x7E00..=0x7FFF`,
//!   the region D-1459-29 reserves for engine codes below
//!   `keyword::ENGINE_BASE`.
//!
//! A caller imports the id from the module that owns the mark
//! (`require::EXERT_LINK`, `inherent::MONARCH_STEAL_BASE`,
//! `keyword::WARD_BASE`); those names are re-exports of this registry, so this
//! module is the one place an id is written as a number.
//! `tests/marks_registry.rs` holds both lists to their ranges, rejects an
//! overlap, and scans the crate sources for a literal written anywhere else.

/// The links-pool namespace of `LinkedAbilityRecord.link` (05).
pub mod link {
    /// The 16-bit link-tag codec (`slot & 0x0FFF | (incarnation & 0x000F) << 12`).
    pub use crate::trigger::link::tag;

    /// CR 607 card-ability link ids, from the program's `LINK` and `HIDEAWAY`
    /// op immediates (CR 607.2a, 702.75a); both store a 16-bit object tag in
    /// `LinkedAbilityRecord.value` (`crate::trigger::link::tag`).
    pub const CARD: (u16, u16) = (0x0000, 0x00FF);
    /// Engine marks that live as long as the object they name (CR 400.7).
    pub const ENGINE: (u16, u16) = (0x7F00, 0x7FFF);
    /// Engine marks freed when any turn begins: this-turn classes only.
    pub const PER_TURN: (u16, u16) = (0x7E00, 0x7EFF);
    /// Engine marks the rest of the game (the rule of a seat, whose owner
    /// is a spell that has resolved and gone): never swept, never reclaimed.
    pub const GAME: (u16, u16) = (0x7C00, 0x7CFF);
    /// Bit 15 of `link`: the once-each-turn activation key
    /// (`ACT_LIMIT_BIT | routine`, CR 602.5b), disjoint from card ids and from
    /// `ENGINE`. A bit, not an id.
    pub const ACT_LIMIT_BIT: u16 = 0x8000;
    /// The card an ability comes from that its source has as one of "all activated abilities of" a set
    /// (`gx_prog::spell::LINK_ORIGIN`, CR 607.5): on the ability on the stack and on each card it exiles,
    /// `value` that card's tag. An object-lifetime mark (CR 400.7), freed by `control::links` with the link.
    pub const LINK_ORIGIN: u16 = gx_prog::spell::LINK_ORIGIN;
    /// The same beside a row of [`RESOLVED`], with the same owner. Per-turn.
    pub const RESOLVED_ORIGIN: u16 = 0x7E9A;
    /// The one id shared by every loyalty ability of one permanent (CR 606.3).
    pub const LOYALTY: u16 = 0xFFFF;

    /// `LinkSet` id on an exerted permanent holding the seat bitmask whose
    /// next untap step skips untapping it (CR 701.43a).
    pub const EXERT: u16 = 0x7F43;
    /// Retired, never reused: the unearthed mark (CR 702.84a) is the
    /// `UNEARTHED` fact of the facts word (`gx_state::facts`, D-ARCH1).
    pub const UNEARTHED: u16 = 0x7F44;
    /// Retired, never reused: the echo mark (CR 702.30a) is the `ECHO_SEAT`
    /// and `ECHO_ASKED` facts of the facts word (`gx_state::facts`, D-ARCH1).
    pub const ECHO: u16 = 0x7F45;
    /// Id on an entering permanent holding its chosen creature type
    /// (CR 614.1c, 205.3m); M1L-4a's.
    pub const CHOSEN_TYPE: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::TYPE);
    /// Id on an entering permanent holding its chosen colour (CR 614.1c,
    /// 105.1); M1L-4a's.
    pub const CHOSEN_COLOUR: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::COLOUR);
    /// Id on an entering permanent holding the index of the word its
    /// controller chose for it (CR 614.1c, 614.12b, 607.2f); the abilities
    /// anchored to a word read it (CR 607.2m). CORE-3's.
    pub const CHOSEN_WORD: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::WORD);
    /// Id on an entering permanent holding the index of the size its
    /// controller chose for it as it entered (0 first; CR 208.2b, 614.12a);
    /// `gx_view::chars` reads it as the permanent's base power and toughness.
    pub const CHOSEN_SIZE: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::SIZE);
    /// Id on a permanent holding the player its controller chose as it entered
    /// (a seat; CR 607.2, 614.12).
    pub const CHOSEN_PLAYER: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::PLAYER);
    /// Id on a permanent, or on a spell or ability on the stack, holding the card name chosen for
    /// it (a name id; CR 201.4, 607.2d, 608.2d, 614.12).
    pub const CHOSEN_NAME: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::NAME);
    /// Id on a permanent holding the number its controller chose as it entered (CR 107.1, 607.2d,
    /// 614.12).
    pub const CHOSEN_NUMBER: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::NUMBER);
    /// The card type an entering permanent's controller chose for it (CR 205.2a, 607.2d), kept as
    /// the kinds above are; object lifetime.
    pub const CHOSEN_CARD_TYPE: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::CARD_TYPE);
    /// Odd or even, chosen as a permanent enters (CR 607.2d); object lifetime.
    pub const CHOSEN_PARITY: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::PARITY);
    /// The tag of the object that its source chose and keeps (CR 607.2d), until that object leaves the
    /// battlefield (CR 400.7).
    pub const CHOSEN_OBJECT: u16 = gx_prog::chosen::link(gx_prog::chosen::kind::OBJECT);
    /// Id on a spell on the stack holding how many +1/+1 counters effects had it enter with, over
    /// all of them (CR 614.1c, 614.12); read as it enters. An object-lifetime mark (CR 400.7).
    pub const ENTERS_WITH_PLUS: u16 = gx_prog::enter::ENTERS_WITH[0].link;
    /// The same of loyalty counters.
    pub const ENTERS_WITH_LOYALTY: u16 = gx_prog::enter::ENTERS_WITH[1].link;
    /// The same of a given sunburst's counters: charge, or +1/+1 on a creature (CR 702.44a).
    pub const ENTERS_WITH_CHARGE: u16 = gx_prog::enter::ENTERS_WITH[2].link;
    /// The same of finality counters (CR 122.1h).
    pub const ENTERS_WITH_FINALITY: u16 = gx_prog::enter::ENTERS_WITH[3].link;
    /// The same of +1/+1 counters under a condition, which the value holds too
    /// ([`gx_prog::enter::under`]; CR 702.54a).
    pub const ENTERS_WITH_UNDER: u16 = gx_prog::enter::ENTERS_WITH[4].link;
    /// Id on a spell on the stack whose permanent enters tapped because of how it was cast (CR
    /// 614.1d). An object-lifetime mark (CR 400.7).
    pub const ENTERS_TAPPED: u16 = gx_prog::enter::ENTERS_TAPPED_LINK;
    /// Id on an ability on the stack made while a copy effect gave its source its abilities
    /// (`gx_prog::spell::MADE_UNLINKED`, CR 607.5, 607.5a): no choice was made for it, whatever its source
    /// is or where it is as it resolves (CR 113.7a), and the cards exiled with its source before are none
    /// of its. On a card in exile: such an ability exiled it. `value` is the number of the copy effect
    /// (`gx_view::chars::chosen::EFFECT_NUMBER`); it is not read beside [`LINK_ORIGIN`]. An
    /// object-lifetime mark (CR 400.7).
    pub const MADE_UNLINKED: u16 = gx_prog::spell::MADE_UNLINKED;
    /// Id on a permanent that keeps a choice for the abilities a later copy effect gives it, one row for each such
    /// effect (`gx_prog::chosen::given`, CR 607.5): the choice, its kind and the number of the effect. An
    /// object-lifetime mark (CR 400.7).
    pub const GIVEN_CHOICE: u16 = gx_prog::chosen::given::LINK;
    /// Retired, never reused: the Ring's tempt count (CR 701.54c) is the seat
    /// fact `ring_level` (`gx_state::facts`, D-ARCH1).
    pub const RING_LEVEL: u16 = 0x7F54;
    /// The seat mask this source dealt combat damage to this turn, written by
    /// the settlement of a combat `DamageDealt` row (CR 510.2, 120.3a;
    /// D-M1S-1), only when `Program::reads_combat_seats`. Per-turn: the row's existence is the turn. The range's first
    /// id, `0x7E01`, stays free: `tests/link_turn_class.rs` holds it as the
    /// per-turn stand-in that equals no registered id.
    pub const DAMAGE_SEAT: u16 = 0x7E02;
    /// Retired, never reused: that a card with mayhem was discarded this turn (CR 702.187b) is the
    /// code of its arrival, `gx_state::facts::ARRIVED`.
    pub const DISCARDED: u16 = 0x7E90;
    /// Id on a permanent that a text asking for "another" counted as it entered this turn
    /// (`gx_prog::spell::tally::OWN_ENTRY`, which says what the value holds), written by
    /// `act::tally::another`. Per-turn; no row in a game without such a text.
    pub const OWN_ENTRY: u16 = gx_prog::spell::tally::OWN_ENTRY;
    /// Id on an object that counters were put on this turn, those it entered with included (CR
    /// 122.6): who put them (`gx_prog::spell::tally::COUNTERS_PUT`, which says what the value
    /// holds), written by `act::counters_put`. Per-turn; no row in a game that does not ask.
    pub const COUNTERS_PUT: u16 = gx_prog::spell::tally::COUNTERS_PUT;
    /// Id on one of two paired creatures (CR 702.95b): `value` is the other's 16-bit tag. Written by
    /// `exec::pair`, read by `gx_view::chars::pairs`, freed by `control::pairs` as the pair ends (CR
    /// 702.95e) and with its owner.
    pub const PAIRED: u16 = gx_prog::enter::PAIR_LINK;
    /// Id on a creature that was declared as an attacker in some player's last finished turn (CR
    /// 508.1): a bit for each such seat. Written by `control::last_attacks` as a turn ends, read by
    /// `gx_view::chars::last_attack`; freed with its object. No row in a game that does not ask.
    pub const LAST_ATTACKS: u16 = gx_prog::enter::LAST_ATTACKS_LINK;
    /// Id on a permanent that has dealt damage since it became the object it is (CR 120.2a, 400.7): the
    /// `gx_prog::enter::has_dealt` bits. Written by `replace::has_dealt` in the batch of the damage, read
    /// by `gx_view::chars::last_attack::dealt`. No row in a game that does not ask. A full pool takes the row
    /// of a permanent that is gone and never one of a permanent that is there (`emit::link`).
    pub const HAS_DEALT: u16 = gx_prog::enter::HAS_DEALT_LINK;
    /// Id on a token created by an ability of a permanent that another ability of it refers to ("created with
    /// this", CR 607.2c): that permanent's tag, there or gone. Written by `LINK` after the creation, read as a
    /// card link is (`gx_view::ce::linked`), freed with the token, or by `control::links` once nothing can ask.
    /// A full pool stalls the game; it gives up no row of a token that is there.
    pub const CREATED_WITH: u16 = gx_prog::enter::CREATED_WITH_LINK;
    /// Id on a Saga with read ahead holding the chapter number its controller
    /// chose as it entered (1 to its final chapter number; CR 702.155b,
    /// 715.3b). Per-turn: it lasts exactly the turn the Saga entered, the turn
    /// a chapter ability triggers only on that exact count (CR 702.155a).
    /// LAY-S5's.
    pub const READ_AHEAD: u16 = 0x7E04;
    /// Id on a permanent with the per-type play permission holding the bits of
    /// the permanent types it has spent this turn (CR 601.3, 205.2a): the cast
    /// operand's type index is the bit; bit 8 + `i` is the use of the `i`th rule
    /// of its face that casts one spell each turn (`top_permit::each_turn`).
    /// Per-turn: it lasts the turn it was
    /// written (`control::cast::origin::top_permit`). M1P-4's.
    pub const PERMIT_TYPES: u16 = 0x7E05;
    /// Id on the spell or ability that resolved and gave its controller a rule
    /// until end of turn (CR 611.2a, 305.2, 702.11c): the value packs the seat,
    /// the rule's kind and its number (`turn_rule::pack`). The owner is the
    /// object on the stack as its `GRANT_RULE` op runs (live then, as a
    /// `LinkSet` needs; the source may be gone, CR 113.7a), one for each
    /// resolution, so a permanent that gives the rule twice has two rows (CR
    /// 305.2). The rule is the seat's and read by seat alone: it stays when the
    /// owner leaves the stack (CR 400.7), and only the turn sweep frees it
    /// (a full pool reclaims engine marks and card links, never this id).
    /// Per-turn; CR 514.2 ends the effect in the cleanup step.
    pub const TURN_RULE: u16 = 0x7E08;
    /// The second page of [`TURN_RULE`]: the same rows for the rule kinds 16 to 31, the value
    /// holding the kind less 16 (`turn_rule::link_of`).
    pub const TURN_RULE_PAGE: u16 = 0x7E3C;
    /// Id beside a [`TURN_RULE_PAGE`] row about the next spell of a chosen creature type (CR 607.2d): the
    /// same owner, the value the type's subtype id. Each resolution owns its own pair, so two such rules of
    /// one player keep their two types. Per-turn as the row is, and cleared with it.
    pub const NEXT_SPELL_TYPE: u16 = 0x7E9B;
    /// Id on a spell a "next spell" rule covered as it was cast, or that mana was spent on which says so (CR 106.6): it can't be countered (CR 101.2,
    /// 611.2a). The value is 1. It goes with the object (CR 400.7) and no copy has it (CR 707.10).
    pub const SPELL_UNCOUNTERABLE: u16 = 0x7FBA;
    /// Retired, never written: a rule that lasts the rest of the game (CR 611.2a, 402.2) is an ability
    /// the player has (`control::player_rules::seat_records`).
    pub const GAME_RULE: u16 = 0x7C00;
    /// Id on the spell or ability that resolved and said that permanents of some types don't untap during
    /// a seat's next untap step (CR 502.3, 611.2a, 611.2c). The value is the seat in bits 0 to 2, the mask
    /// of card types from bit 3 and [`UNTAP_SKIP_ALL`]. In [`GAME`], for the step can be turns away: the
    /// dead owner does not end it, and no sweep and no full pool takes it. Every row of the seat goes at
    /// the end of its next untap step that happens (`control::step::untap`), its only reader.
    pub const UNTAP_SKIP: u16 = 0x7C02;
    /// Bit 15 of an [`UNTAP_SKIP`] value: the permanents of every player, not only the seat's own.
    pub const UNTAP_SKIP_ALL: u16 = 0x8000;
    /// The first of 64 ids, one for each `(ability index, controller seat)`
    /// pair (`once_taken_id(index, seat)`): the action "you may do it, but only
    /// once each turn" of a triggered ability was taken this turn by that seat
    /// (CR 603.2h, 400.7, 109.5). The value is the tag of the ability's source
    /// (`trigger::link::tag`), so a new object is a new source, a copy of the
    /// card has its own limit, and a new controller in the same turn has not
    /// taken the action. The owner is the ability on the stack as the action is
    /// taken (live then, as a `LinkSet` needs; the source may be gone as it
    /// resolves), one row for each (owner, id, value) (`LINK_BY_VALUE`);
    /// readers match id and value and never ask the owner, so the row outlives
    /// the ability that wrote it. Per-turn: the sweep frees it when the next
    /// turn begins. Tag-valued, so the canonical order rewrites the slot
    /// (`gx-blob::canon`).
    pub const ONCE_TAKEN: u16 = 0x7E40;
    /// How many controller seats [`ONCE_TAKEN`] reserves per ability index.
    pub const ONCE_TAKEN_SEATS: u8 = 8;
    /// The last id of [`ONCE_TAKEN`]'s 64-id block (`0x7E7F`).
    pub const ONCE_TAKEN_LAST: u16 =
        ONCE_TAKEN + (ONCE_TAKEN_N as u16) * (ONCE_TAKEN_SEATS as u16) - 1;
    /// The per-turn link id for ability `idx` (`0..ONCE_TAKEN_N`) and
    /// controller `seat` (`0..ONCE_TAKEN_SEATS`).
    #[inline]
    pub const fn once_taken_id(idx: u8, seat: u8) -> u16 {
        ONCE_TAKEN + (idx as u16) * (ONCE_TAKEN_SEATS as u16) + (seat as u16)
    }
    /// Eight ids (`RESOLVED + ability index`): one row for each resolution
    /// of the ability this turn (CR 603.7h), owned by the ability on the stack
    /// and valued with its source's tag (`exec::resolved`). Per-turn, tag-valued.
    pub const RESOLVED: u16 = 0x7E30;
    /// First of eight ids, one for each use of a granted activated ability this
    /// turn, "activate no more than N times each turn" (CR 602.5b, 602.5c):
    /// `ACT_COUNT_GRANT + k` valued with the grant key (`is_ts_valued`, top 3
    /// bits place 1..=7, low 13 bits effect timestamp, CR 613.7) says use `k`
    /// of that grant happened. The owner is the source's `ObjRef` (CR 400.7),
    /// one row for each `(owner, id, value)` (`LINK_BY_VALUE`). Per-turn.
    pub const ACT_COUNT_GRANT: u16 = 0x7E28;
    /// First of eight ids, one for each use of an activated ability this turn,
    /// "activate no more than N times each turn" (CR 602.5b): `ACT_COUNT + k`
    /// valued with the routine id says use `k` happened. The owner is the
    /// source's `ObjRef`, so a new object has none (CR 400.7), one row for each
    /// (owner, id, value) (`LINK_BY_VALUE`). Per-turn.
    pub const ACT_COUNT: u16 = 0x7E20;
    /// First of [`ACT_TALLY_BITS`] ids: `ACT_TALLY + b` valued with the routine id says bit `b` of how often
    /// that printed ability was activated this turn is set, for one whose uses are counted (CR 602.5b;
    /// `control::activate::costs::loyalty::tally`). The owner is the source's `ObjRef` (CR 400.7), one row for each
    /// `(owner, id, value)` (`LINK_BY_VALUE`). Per-turn.
    pub const ACT_TALLY: u16 = 0x7E10;
    /// The same of a given ability (CR 602.5c), valued with the grant key (`is_ts_valued`). Per-turn.
    pub const ACT_TALLY_GRANT: u16 = 0x7EB0;
    /// On an ability on the stack that was given and whose uses are counted: the grant key its rows of
    /// [`ACT_TALLY_GRANT`] have (`is_ts_valued`, CR 113.2c; `spell_legs::COUNT_ONLY`). Per-turn.
    pub const ACT_TALLY_OF: u16 = ACT_TALLY_GRANT + ACT_TALLY_BITS;
    /// How many bits a count of uses has.
    pub const ACT_TALLY_BITS: u16 = 16;
    /// How many ability indexes [`ONCE_TAKEN`] has an id for.
    pub const ONCE_TAKEN_N: u8 = gx_prog::spell::cond::ONCE_TAKEN_N;
    /// Id on a declared attacker holding the seats it was declared against as a
    /// player (bits 0 to 7, one bit a seat) and the turn plan's `step_no` of the
    /// declare attackers step that declared it (bits 8 to 15), so a second combat
    /// phase does not count the first (CR 508.1, 508.6, 601.3). Written with the
    /// declaration, on one attacker of each seat, and only in a program with a face cast only if its caster was attacked; an attack on a
    /// planeswalker or a battle (CR 508.1b) and a creature put onto the battlefield
    /// attacking (CR 508.4) write none. The reader matches id and value and
    /// never asks the owner, so the row stays when the attacker leaves
    /// the battlefield (CR 400.7); the turn sweep frees it. Per-turn.
    pub const ATTACKED_SEATS: u16 = 0x7E09;
    /// Id on a declared attacker chosen to be exerted as an optional attack
    /// cost (CR 701.43d, 508.1g): bit 15 marks the choice and the low byte
    /// holds the linked trigger index plus 1 (0 for none, CR 607.2h). Cleared
    /// when paid at declaration close, and rolled back on an unpayable attack
    /// tax (CR 508.1j). Per-turn.
    pub const EXERT_ATTACK: u16 = 0x7E0A;
    /// Id on a creature tapped to enlist (CR 702.154a): the value is the
    /// enlisting attacker's tag (`trigger::link::tag`). Written at the pick,
    /// cleared when the combat phase ends (and rolled back on an unpayable
    /// attack tax, CR 508.1j), so both the keyword trigger and "if it enlisted
    /// a creature this combat" (CR 702.154c) read it until combat ends. Per-turn.
    pub const ENLISTED_BY: u16 = 0x7E0D;
    /// Per-turn (source, recipient) damage pair (CR 120.3, 603.10a): owner is
    /// the permanent source's `ObjRef`, value is the recipient's 16-bit tag
    /// (`trigger::link::tag`), written with `LINK_BY_VALUE` in `damage_results`
    /// only when `Program::has_damage_pairs` is true. Freed at `TurnBegin`.
    pub const DAMAGE_PAIR: u16 = 0x7E0B;
    /// The seat mask this source dealt any damage to this turn (CR 120.3a):
    /// [`DAMAGE_SEAT`]'s twin, written only when `Program::has_damage_pairs`.
    pub const DAMAGE_SEAT_ANY: u16 = 0x7E0C;
    /// Per-turn use of a granted once-each-turn trigger (CR 113.2c, 602.5c):
    /// `value` is `place` (1..=6) in top 3 bits and effect timestamp in low 13 (`is_ts_valued`).
    pub const TRIG_ONCE_GRANT: u16 = 0x7E0E;
    /// Per-turn use of a granted "activate only once each turn" ability
    /// (CR 113.2c, 602.5c), one mark for each grant (`LINK_BY_VALUE`): `value`
    /// is the place among the effect's grants in its top three bits (1 to 7)
    /// and the effect's timestamp in the low 13 (`is_ts_valued`, CR 613.7).
    /// Per-turn: freed when the next turn begins.
    pub const ACT_ONCE_TURN_GRANT: u16 = 0x7E0F;

    /// Id on a card in exile or a graveyard that a player may play (CR 601.3, 611.2a): the seat in
    /// bits 0 to 2, the row of the program that says how and how long (`Program::permit`) in bits
    /// 3 to 14, and in bit 15 that its last turn has begun. `PERMIT` writes it, one row for each
    /// permission (`LINK_BY_VALUE`); `control::cast::origin::permit` is its one reader. An
    /// object-lifetime mark: CR 400.7 ends it when the card moves.
    /// Its id is within 64 of [`FORETOLD`]'s and the other marks of a playable card in exile, so that
    /// `exile_permit::any` tests a row for all of them at once.
    pub const PLAY_PERMIT: u16 = 0x7F58;
    /// The value of a [`PLAY_PERMIT`] mark: its player, its row, and whether its last turn has begun.
    pub const fn play_permit(seat: u8, row: u16, last: bool) -> u16 {
        (seat & 7) as u16 | (row & 0xFFF) << 3 | (last as u16) << 15
    }
    /// Id on the source of a modal trigger that remembers its chosen modes
    /// this game, holding the mode bits chosen (CR 700.2b, 603.3c): an
    /// object-lifetime mark, so CR 400.7 ends it with the object. M1P-12b's.
    pub const MODES_GAME: u16 = 0x7F59;
    /// The same for a modal trigger that remembers them this turn only.
    /// Per-turn. M1P-12b's.
    pub const MODES_TURN: u16 = 0x7E06;
    /// How many times this object was declared as an attacker this turn, and the watches that
    /// have counted it (CR 603.2, 508.1, 508.4, 514.2, 400.7): read and written through
    /// [`super::attacks`] alone.
    /// Put-attacking entries and reselects do not increment it. Per-turn:
    /// freed when the next turn begins.
    pub const ATTACKS_TURN: u16 = 0x7E07;
    /// Which seats controlled a spell or ability that targeted this permanent this turn, a bit each (CR
    /// 601.2c, 603.2). Per-turn; written where targets are heard (`trigger::becomes_target`), in a program
    /// that asks for the first one.
    pub const TARGETED_TURN: u16 = 0x7E91;
    /// What happened to this object this turn, a bit each: read and written through [`super::done`] alone.
    /// Per-turn. "Became tapped" is noted in the commit of the batch that taps it (`trigger::tapped::mark`),
    /// in a program that asks for the first time; "can't be regenerated" by the effect that says it.
    pub const DONE_THIS_TURN: u16 = 0x7E93;
    /// Id on a permanent holding the excess damage dealt to it this turn (CR 120.10), up to
    /// `u16::MAX`: written and read by `replace::excess` alone, in a program that reads excess
    /// damage (`gx_prog::rare::EXCESS`). It stays when the permanent leaves (CR 608.2h). Per-turn.
    pub const EXCESS_DAMAGE: u16 = 0x7E94;
    /// The first of [`gx_prog::spell::tally::MAX_SUMS`] ids on an object that keep the damage it was
    /// dealt this turn, or that it dealt (CR 120.4), one row for each player who controlled the source
    /// (`LINK_BY_VALUE`; `gx_prog::spell::tally::damage_sum`): written by `act::tally::sums` and read by
    /// `exec::tally`, in a program that reads such a sum. They stay when the object leaves (CR
    /// 608.2h). Per-turn.
    pub const DAMAGE_SUM: u16 = 0x7EA0;
    /// Which durations of this ability on the stack ended before their effect began (CR 611.2b); on a
    /// permanent, the same for a trigger of it that waits to be put there. Per-turn (the stack is empty
    /// as a turn begins); written and read by `act::while_over` alone.
    pub const WHILE_OVER: u16 = 0x7E95;
    /// Id on an object that was one of two targets that must share a creature type, as it left: a
    /// creature type it last had, one row for each (`LINK_BY_VALUE`), `u16::MAX` for every type and 0
    /// for none (CR 205.3m, 608.2h). Per-turn (the stack is empty as a turn begins); written and read
    /// by `act::left_types` alone.
    pub const LEFT_TYPES: u16 = 0x7E97;
    /// Id on a permanent tapped to crew another (CR 702.122b, 702.122c): the value is that
    /// one's tag (`trigger::link::tag`), one row for each pair (`LINK_BY_VALUE`). Its owner is the
    /// whole reference, so an object that left and came back has none (CR 400.7). Written as the
    /// cost is paid (`activate::costs::power`), in a program that asks (`gx_prog::rare::CREWED`),
    /// and read by `facts` alone. Per-turn.
    pub const CREWED: u16 = 0x7E98;
    /// [`CREWED`] for a permanent tapped to saddle another (CR 702.171c).
    pub const SADDLED: u16 = 0x7E99;
    /// Id on an object that was a target of a spell or ability whose target filter reads its
    /// controller (`ControllerOf(Target(i))`), as it left: the seat that last controlled it
    /// (`LINK_BY_VALUE`, CR 608.2b, 608.2h, 113.7a). Per-turn (the stack is empty as a turn
    /// begins); written and read by `act::left_types` alone.
    pub const LEFT_CONTROLLER: u16 = 0x7E9C;
    /// Id on a declared attacker holding the players it was declared against this turn, a bit a seat (CR 508.1b,
    /// 508.6): kept through its later combats, unlike [`ATTACKED_SEATS`], which one attacker holds for each seat of
    /// one step. An attack on a planeswalker or a battle, and a creature put onto the battlefield attacking (CR
    /// 508.4), add none. Written with the declaration (`control::combat::attack_tap`) and only in a program that
    /// asks ([`gx_prog::side::ATTACKED_PLAYERS`]). Its owner is the whole reference, so an object that left and came
    /// back has none (CR 400.7). Per-turn.
    pub const ATTACKED_PLAYERS: u16 = 0x7E9D;
    /// Ids on a creature declared as a blocker (CR 509.1g), one for each combat phase of the turn: the value is
    /// the tag of an attacker it blocked (`trigger::link::tag`), one row for each pair (`LINK_BY_VALUE`). Written
    /// and read by `control::combat::history` alone, in a program that asks (`gx_prog::side::COMBAT_HISTORY`). Per-turn.
    pub const BLOCKED_PAIR: (u16, u16) = (0x7E80, 0x7E8F);
    /// Id on a creature: the number of the combat phase it was last declared as an attacker in (low byte) and as
    /// a blocker (high byte; CR 508.1, 509.1g); on a card in a graveyard (a distinct object, CR 400.7), the combat
    /// phase it was put there in (low byte; CR 404.1, 506.1). Written and read as [`BLOCKED_PAIR`] is. Per-turn.
    pub const COMBAT_PHASES: u16 = 0x7E9E;
    /// Id on an entering permanent with riot holding the index its
    /// controller chose as it entered: 0 the additional +1/+1 counter, 1
    /// haste (CR 702.136a). An object-lifetime mark: the haste it carries
    /// (`gx_view::ce::riot`) lasts as long as the permanent (CR 400.7).
    pub const RIOT: u16 = 0x7F5C;
    /// Id of a staged optional life payment, or else tapped, (CR
    /// 614.1c, 119.4): its answer 0 pays, 1 enters it tapped. Taken out by the
    /// entry stage, so no permanent keeps it.
    pub const ENTER_PRICE: u16 = 0x7F57;
    /// Id on an entering permanent with unleash holding the index its
    /// controller chose as it entered: 0 the additional +1/+1 counter, 1 none
    /// (CR 702.98a). The restriction ("can't block as long as it has a +1/+1
    /// counter") is read from the ability, not from this. An object-lifetime mark (CR 400.7).
    pub const UNLEASH: u16 = 0x7F67;
    /// Id on a card a discard exiled by its own madness (CR 702.35a): the
    /// batch's `LinkSet` of it pends the madness trigger
    /// (`trigger::madness`). CR 400.7 ends it when the card leaves exile, and the next turn's
    /// beginning if it stays: what was discarded then was not discarded in that turn (701.9a).
    pub const MADNESS: u16 = 0x7F5E;
    /// Id on a card in exile that an effect gave suspend (CR 702.62a): value 1. Read only by
    /// `trigger::suspend`; an object-lifetime mark, so CR 400.7 ends it when the card leaves.
    pub const GIVEN_SUSPEND: u16 = 0x7FB1;
    /// Id of a staged gate: what follows it for the object holds only if that passes a filter as it
    /// enters (CR 614.12; `act::entering::when`). It is taken out of the batch and never emitted.
    pub const ENTERS_WHEN: u16 = 0x7FB6;
    /// Id on a permanent that entered with a keyword its card does not have ("and with flying",
    /// CR 614.1c, 702.33d): value one more than the keyword's bit number. `gx_view::ce::riot` reads
    /// it; an object-lifetime mark.
    pub const ENTERED_KEYWORD: u16 = 0x7FB7;
    /// Id of a staged "it enters with your choice of a flying counter or a first strike counter"
    /// (CR 614.1c, 614.12a): its row operand the counter kinds, one in each byte, and
    /// `chosen::ALL_BUT` in its flags. Staged only: the entry stage of a `Replace` frame takes it out.
    pub const COUNTER_CHOICE: u16 = 0x7FB8;
    /// Id of a staged "it enters under the control of an opponent of your choice" (CR 614.1c, 616.1b):
    /// value the seat. Staged only: the entry stage of a `Replace` frame takes it out and names the
    /// player in the move itself.
    pub const ENTERS_UNDER: u16 = 0x7FB9;
    /// Id on a resolving spell or ability of what a player secretly chose for it (CR 101.4): value the answer in
    /// bits 0 to 7, who chose it in 8 to 10, whose it is in 12 to 14, bit 15 once all are revealed
    /// (`gx_state::event::emit::secret`), a row for each answer (`LINK_APPEND`). `exec::secret` writes it, shows it and frees it as the resolution ends;
    /// the owner may be gone by then.
    pub const SECRET_CHOICE: u16 = gx_state::event::emit::SECRET_LINK;
    /// Id on a card its owner foretold (CR 702.143a, 702.143c): value
    /// `seat | turn << 3`, the seat that may cast it and the low 13 bits of
    /// the turn it was foretold in (`control::cast::origin::foretell`). Staged
    /// with the face-down move into exile (`exec` `FORETELL`); an
    /// object-lifetime mark, so CR 400.7 ends it when the card leaves exile.
    pub const FORETOLD: u16 = 0x7F5B;
    /// Id on a card its owner plotted (CR 702.170a, 702.170d): value
    /// `seat | turn << 3` as [`FORETOLD`]'s (`control::cast::origin::plot`).
    /// Staged with the face-up move into exile (`exec` `PLOT`); an
    /// object-lifetime mark, so CR 400.7 ends it when the card leaves exile.
    pub const PLOTTED: u16 = 0x7F5A;
    /// Id on a permanent its spell, cast for a dash or blitz cost, became
    /// (CR 702.109a, 702.152a): value 1, its haste for as long as it exists.
    /// Staged with the entering move. An object-lifetime mark. Rules sub-orch
    /// run 33's.
    pub const ALT_HASTE: u16 = 0x7F5D;
    /// Id on a permanent holding the routine id of an activated ability it has
    /// activated, "activate only once" (CR 602.5b): an object-lifetime mark, so
    /// CR 400.7 ends it with the object (`control::activate::costs::loyalty`).
    pub const ACT_ONCE: u16 = 0x7F65;
    /// Id on a permanent holding the routine id of a triggered ability that has triggered, "triggers only
    /// once" (CR 603.2h): an object-lifetime mark, so CR 400.7 ends it with the object (`trigger::pend`).
    pub const TRIG_ONCE_EVER: u16 = 0x7FC9;
    /// Id on a spell paid with rider mana whose creature filter it passed
    /// (CR 106.6, 601.2h): bit 0 for haste until end of turn, bit 1 for
    /// indefinite haste while on the battlefield. A permission that gives the spell haste writes bit 0
    /// too (CR 611.2c, `origin::top_permit::grant`). Read as the permanent enters
    /// (`mana::rider::entering`). An object-lifetime mark (CR 400.7).
    pub const MANA_RIDER: u16 = 0x7F68;
    /// Id on an object held by a delayed trigger record (CR 603.7c, 400.7):
    /// `owner` is the held object's `ObjRef`, `value` is the delayed record's
    /// row index. Written in `DELAY`'s batch and cleared when the record ends
    /// (`trigger::held`). An object-lifetime mark (CR 400.7).
    pub const HELD: u16 = 0x7F69;
    /// Id on a cast spell (carried to the permanent it becomes) holding the
    /// White (low byte) and Blue (high byte) mana spent to cast it (CR 601.2h,
    /// 207.2c; `mana::spent`).
    pub const SPENT_WU: u16 = 0x7F6A;
    /// Black (low byte) and Red (high byte) mana spent to cast it (`mana::spent`).
    pub const SPENT_BR: u16 = 0x7F6B;
    /// Green (low byte) and Colourless (high byte) mana spent to cast it (`mana::spent`).
    pub const SPENT_GC: u16 = 0x7F6C;
    /// Snow mana spent to cast it (`mana::spent`).
    pub const SPENT_SNOW: u16 = 0x7F6D;
    /// Id on a spell and the permanent it becomes, one `LINK_BY_VALUE` row for each question of
    /// `Program::mana_sources` some mana spent to cast it answers (CR 106.3, 601.2h): value `question << 13 |
    /// units` (`mana::spent`).
    pub const MANA_FROM: u16 = 0x7FC5;
    /// Id on the permanent whose mana answers a question about itself (`mana_rider::of_itself`) in a player's pool,
    /// the last one that made such mana for them (CR 106.3): value `question << 4 | seat + 1` (`mana::spent`).
    pub const PRODUCED: u16 = 0x7FC6;
    /// Id on a card exiled by its warp delayed trigger (CR 702.185a, 702.185b):
    /// value `owner | turn << 3` as [`FORETOLD`]'s (`control::cast::origin::exile_permit`),
    /// so its owner may cast it from exile on a later turn. Staged with the
    /// end-step move into exile (`trigger::inherent` `WARP_EXILE`); an
    /// object-lifetime mark, so CR 400.7 ends it when the card leaves exile.
    pub const WARPED: u16 = 0x7F6E;

    /// Id on the copy of a prepared permanent's prepare spell, in exile (CR 723.3c,
    /// 707.10), holding the link tag of the permanent: the copy stays only while
    /// that permanent is on the battlefield, phased in and prepared
    /// (`exec::prepare::holds`, spared by the 704.5e check). An object-lifetime
    /// mark: the owner is the copy, so CR 400.7 ends it with the copy.
    pub const PREPARED_COPY: u16 = 0x7F70;
    /// Id on a spell paid with rider mana whose row names a trigger (CR 106.6,
    /// 603.7a): `value` is the row in its low byte and the units spent on it in its
    /// high byte, one mark for each row (`LINK_BY_VALUE`), read as the spell becomes
    /// cast (`mana::rider::triggers`). An object-lifetime mark (CR 400.7).
    pub const MANA_WHEN_SPENT: u16 = 0x7F71;
    /// Id of a staged "may enter as a copy" choice (CR 614.1c, 707.2): `value` is the chosen
    /// permanent's slot plus 1, or 0 for none. The entry stage takes it out; it is never written.
    pub const ENTRY_COPY: u16 = 0x7F72;
    /// Id on a permanent holding the grant of an "activate only once" ability an
    /// effect gave it (CR 602.5c), one mark for each grant (`LINK_BY_VALUE`):
    /// `value` is the place among the effect's grants in its top three bits (1 to
    /// 7) and the effect's timestamp in the low 13 (CR 613.7). `gx-blob::canon`
    /// rewrites the timestamp to its rank ([`is_ts_valued`]). An object-lifetime
    /// mark (CR 400.7); a mana ability keeps [`ACT_ONCE`] (`activate::costs::grant`).
    pub const ACT_ONCE_GRANT: u16 = 0x7F73;
    /// Id on a permanent with devour (CR 702.82a, 702.82b): staged as a pending
    /// pick of creatures to sacrifice as it enters, then holding how many
    /// creatures it devoured, for the abilities that read it. An
    /// object-lifetime mark (CR 400.7).
    pub const DEVOUR: u16 = 0x7F74;
    /// Id of a staged amplify pick of cards to reveal (CR 702.38a): `value` is
    /// pending until the entry stage takes it out; it is never written.
    pub const AMPLIFY: u16 = 0x7F75;
    /// Id on a permanent with tribute (CR 702.104a, 702.104b): staged as a
    /// pending choice of an opponent as it enters, then holding the seat that
    /// was asked while it waits, then whether that player had it enter with the
    /// counters (`TRIBUTE_PAID` or `TRIBUTE_UNPAID` of `crate::chosen`).
    /// An object-lifetime mark (CR 400.7).
    pub const TRIBUTE: u16 = 0x7F76;
    /// Id on a spell (carried onto the permanent it becomes on entry) holding
    /// the 16-bit tag (`tag`) of each creature that convoked it, one
    /// `LINK_BY_VALUE` row per creature (CR 702.51c): written as the convoke
    /// pick list is delivered (CR 601.2h), counted as a permanent enters
    /// (`counted::CONVOKED`, CR 614.1c), and tested by `CONVOKED_SOURCE` for
    /// spells and abilities that read the set of convoking creatures. An
    /// object-lifetime mark (CR 400.7). Owner #4850's.
    pub const CONVOKED: u16 = 0x7F77;
    /// Ids on a spell, one per spliced card (CR 702.47b): `value` is the card
    /// id, `SPLICE.0 + i` the card whose text runs `i`-th after the spell's
    /// own; cleared as its part starts (CR 612.10). A copy of the spell has rows of its
    /// own (CR 707.10). Object-lifetime (CR 400.7).
    pub const SPLICE: (u16, u16) = (0x7F78, 0x7F7D);
    /// Id a replacement's `LinkSet` row carries when it makes a reflexive
    /// trigger (CR 603.12, 603.7a): `a` the card the move made in exile, `c` the
    /// source, `value` the token's card id, the cause (shifted left once) the
    /// seat that controls the trigger. The batch's row pends it
    /// (`trigger::repl_reflex`); the pool row it also writes is an
    /// object-lifetime mark (CR 400.7) nothing reads.
    pub const REPL_REFLEX: u16 = 0x7F7E;
    /// Id on the object that a permanent entered as a copy of, when the text that let it says "when you do" (CR
    /// 603.12, 707.9e): `c` the permanent, `value` the routine of that ability, the cause (shifted left once) the
    /// seat that controls it. The batch's row pends it (`trigger::repl_reflex`), as with [`REPL_REFLEX`].
    pub const COPIED_WHEN: u16 = 0x7FC2;
    /// Id on a spell or ability holding the 16-bit tag (`tag`) of each permanent
    /// tapped to pay its cost by improvise or waterbend, one `LINK_BY_VALUE` row
    /// per permanent, written beside [`CONVOKED`] (which holds the creatures that
    /// convoked). The payment window reads both: a permanent tapped
    /// to pay the total cost is never given up for mana afterwards (CR 601.2g,
    /// 601.2h, 701.67a, 702.51a, 702.126a). An object-lifetime mark (CR 400.7).
    pub const TAP_PAID: u16 = 0x7F7F;
    /// Id on a spell or ability on the stack whose text refers to an object its
    /// cost took ("the sacrificed creature"): `value` is that object's 16-bit tag
    /// (`tag`) as it was paid, one `LINK_BY_VALUE` row per object (CR 400.7j,
    /// `control::cast::paid_object`). Read by the choice of a source of damage (CR
    /// 609.7a) while the owner is on the stack; a copy of the owner gets its own
    /// (CR 707.10). An object-lifetime mark (CR 400.7).
    pub const PAID_OBJECT: u16 = 0x7F82;
    /// Ids on a token or copy that something waiting to act named as it ceased to exist
    /// (`act::gone_token`): `value` is the card it was, 0 for one that was face down, and how it
    /// looked (`control::choose::departed::looks`). Read by the choice of a source of damage (CR
    /// 609.7a, 608.2h). Object-lifetime marks (CR 400.7).
    pub const GONE_CARD: u16 = 0x7F83;
    pub const GONE_LOOKS: u16 = 0x7F84;
    /// Id on each card but the first of a melded or merged permanent that reached a public zone
    /// (`gx_state::event::emit::pile`, CR 713.8c, 731.3c): `value` is the 16-bit tag (`tag`) of
    /// the permanent's first card as it arrived in the same move. Read by `FOLLOW` alone.
    /// Object-lifetime mark (CR 400.7).
    pub const PILE_FIRST: u16 = 0x7F85;

    /// Ids on a resolving spell about to leave the stack with text still to run (CR
    /// 608.2m, 800.4a; `control::resolve::later`): `value` is the routine of a fused
    /// spell's right half (CR 702.102d). Freed as that text starts.
    pub const LATER_TEXT: u16 = 0x7F80;
    /// A player that text targets: `value` is the target's place from the end of the
    /// spell's targets (1 the last) and the seat shifted left by 8, one
    /// `LINK_BY_VALUE` row per target.
    pub const LATER_SEAT: u16 = 0x7F81;
    /// An object that text targets, `value` its 16-bit tag (`tag`): `LATER_OBJECT.0 + e`
    /// is the target `e + 1` places from the end of the spell's targets.
    pub const LATER_OBJECT: (u16, u16) = (0x7F88, 0x7F8F);

    /// Every link id, with the name the registry test prints.
    pub const ALL: &[(u16, &str)] = &[
        (ENTERS_WITH_PLUS, "ENTERS_WITH_PLUS"),
        (ENTERS_WITH_LOYALTY, "ENTERS_WITH_LOYALTY"),
        (ENTERS_WITH_CHARGE, "ENTERS_WITH_CHARGE"),
        (ENTERS_WITH_FINALITY, "ENTERS_WITH_FINALITY"),
        (ENTERS_WITH_UNDER, "ENTERS_WITH_UNDER"),
        (ENTERS_TAPPED, "ENTERS_TAPPED"),
        (PREPARED_COPY, "PREPARED_COPY"),
        (MANA_WHEN_SPENT, "MANA_WHEN_SPENT"),
        (ENTRY_COPY, "ENTRY_COPY"),
        (ACT_ONCE_GRANT, "ACT_ONCE_GRANT"),
        (DEVOUR, "DEVOUR"),
        (AMPLIFY, "AMPLIFY"),
        (TRIBUTE, "TRIBUTE"),
        (CONVOKED, "CONVOKED"),
        (SPLICE.0, "SPLICE_0"),
        (SPLICE.0 + 1, "SPLICE_1"),
        (SPLICE.0 + 2, "SPLICE_2"),
        (SPLICE.0 + 3, "SPLICE_3"),
        (SPLICE.0 + 4, "SPLICE_4"),
        (SPLICE.1, "SPLICE_5"),
        (EXERT, "EXERT"),
        (UNEARTHED, "UNEARTHED (retired)"),
        (ECHO, "ECHO (retired)"),
        (CHOSEN_TYPE, "CHOSEN_TYPE"),
        (CHOSEN_COLOUR, "CHOSEN_COLOUR"),
        (CHOSEN_WORD, "CHOSEN_WORD"),
        (CHOSEN_SIZE, "CHOSEN_SIZE"),
        (CHOSEN_PLAYER, "CHOSEN_PLAYER"),
        (CHOSEN_NAME, "CHOSEN_NAME"),
        (CHOSEN_NUMBER, "CHOSEN_NUMBER"),
        (CHOSEN_CARD_TYPE, "CHOSEN_CARD_TYPE"),
        (CHOSEN_PARITY, "CHOSEN_PARITY"),
        (CHOSEN_OBJECT, "CHOSEN_OBJECT"),
        (MADE_UNLINKED, "MADE_UNLINKED"),
        (RING_LEVEL, "RING_LEVEL (retired)"),
        (DAMAGE_SEAT, "DAMAGE_SEAT"),
        (READ_AHEAD, "READ_AHEAD"),
        (PLAY_PERMIT, "PLAY_PERMIT"),
        (PERMIT_TYPES, "PERMIT_TYPES"),
        (TURN_RULE, "TURN_RULE"),
        (TURN_RULE_PAGE, "TURN_RULE_PAGE"),
        (NEXT_SPELL_TYPE, "NEXT_SPELL_TYPE"),
        (SPELL_UNCOUNTERABLE, "SPELL_UNCOUNTERABLE"),
        (GAME_RULE, "GAME_RULE (retired)"),
        (UNTAP_SKIP, "UNTAP_SKIP"),
        (once_taken_id(0, 0), "ONCE_TAKEN_0_0"),
        (once_taken_id(0, 1), "ONCE_TAKEN_0_1"),
        (once_taken_id(0, 2), "ONCE_TAKEN_0_2"),
        (once_taken_id(0, 3), "ONCE_TAKEN_0_3"),
        (once_taken_id(0, 4), "ONCE_TAKEN_0_4"),
        (once_taken_id(0, 5), "ONCE_TAKEN_0_5"),
        (once_taken_id(0, 6), "ONCE_TAKEN_0_6"),
        (once_taken_id(0, 7), "ONCE_TAKEN_0_7"),
        (once_taken_id(1, 0), "ONCE_TAKEN_1_0"),
        (once_taken_id(1, 1), "ONCE_TAKEN_1_1"),
        (once_taken_id(1, 2), "ONCE_TAKEN_1_2"),
        (once_taken_id(1, 3), "ONCE_TAKEN_1_3"),
        (once_taken_id(1, 4), "ONCE_TAKEN_1_4"),
        (once_taken_id(1, 5), "ONCE_TAKEN_1_5"),
        (once_taken_id(1, 6), "ONCE_TAKEN_1_6"),
        (once_taken_id(1, 7), "ONCE_TAKEN_1_7"),
        (once_taken_id(2, 0), "ONCE_TAKEN_2_0"),
        (once_taken_id(2, 1), "ONCE_TAKEN_2_1"),
        (once_taken_id(2, 2), "ONCE_TAKEN_2_2"),
        (once_taken_id(2, 3), "ONCE_TAKEN_2_3"),
        (once_taken_id(2, 4), "ONCE_TAKEN_2_4"),
        (once_taken_id(2, 5), "ONCE_TAKEN_2_5"),
        (once_taken_id(2, 6), "ONCE_TAKEN_2_6"),
        (once_taken_id(2, 7), "ONCE_TAKEN_2_7"),
        (once_taken_id(3, 0), "ONCE_TAKEN_3_0"),
        (once_taken_id(3, 1), "ONCE_TAKEN_3_1"),
        (once_taken_id(3, 2), "ONCE_TAKEN_3_2"),
        (once_taken_id(3, 3), "ONCE_TAKEN_3_3"),
        (once_taken_id(3, 4), "ONCE_TAKEN_3_4"),
        (once_taken_id(3, 5), "ONCE_TAKEN_3_5"),
        (once_taken_id(3, 6), "ONCE_TAKEN_3_6"),
        (once_taken_id(3, 7), "ONCE_TAKEN_3_7"),
        (once_taken_id(4, 0), "ONCE_TAKEN_4_0"),
        (once_taken_id(4, 1), "ONCE_TAKEN_4_1"),
        (once_taken_id(4, 2), "ONCE_TAKEN_4_2"),
        (once_taken_id(4, 3), "ONCE_TAKEN_4_3"),
        (once_taken_id(4, 4), "ONCE_TAKEN_4_4"),
        (once_taken_id(4, 5), "ONCE_TAKEN_4_5"),
        (once_taken_id(4, 6), "ONCE_TAKEN_4_6"),
        (once_taken_id(4, 7), "ONCE_TAKEN_4_7"),
        (once_taken_id(5, 0), "ONCE_TAKEN_5_0"),
        (once_taken_id(5, 1), "ONCE_TAKEN_5_1"),
        (once_taken_id(5, 2), "ONCE_TAKEN_5_2"),
        (once_taken_id(5, 3), "ONCE_TAKEN_5_3"),
        (once_taken_id(5, 4), "ONCE_TAKEN_5_4"),
        (once_taken_id(5, 5), "ONCE_TAKEN_5_5"),
        (once_taken_id(5, 6), "ONCE_TAKEN_5_6"),
        (once_taken_id(5, 7), "ONCE_TAKEN_5_7"),
        (once_taken_id(6, 0), "ONCE_TAKEN_6_0"),
        (once_taken_id(6, 1), "ONCE_TAKEN_6_1"),
        (once_taken_id(6, 2), "ONCE_TAKEN_6_2"),
        (once_taken_id(6, 3), "ONCE_TAKEN_6_3"),
        (once_taken_id(6, 4), "ONCE_TAKEN_6_4"),
        (once_taken_id(6, 5), "ONCE_TAKEN_6_5"),
        (once_taken_id(6, 6), "ONCE_TAKEN_6_6"),
        (once_taken_id(6, 7), "ONCE_TAKEN_6_7"),
        (once_taken_id(7, 0), "ONCE_TAKEN_7_0"),
        (once_taken_id(7, 1), "ONCE_TAKEN_7_1"),
        (once_taken_id(7, 2), "ONCE_TAKEN_7_2"),
        (once_taken_id(7, 3), "ONCE_TAKEN_7_3"),
        (once_taken_id(7, 4), "ONCE_TAKEN_7_4"),
        (once_taken_id(7, 5), "ONCE_TAKEN_7_5"),
        (once_taken_id(7, 6), "ONCE_TAKEN_7_6"),
        (once_taken_id(7, 7), "ONCE_TAKEN_7_7"),
        (LINK_ORIGIN, "LINK_ORIGIN"),
        (RESOLVED_ORIGIN, "RESOLVED_ORIGIN"),
        (RESOLVED, "RESOLVED_0"),
        (RESOLVED + 1, "RESOLVED_1"),
        (RESOLVED + 2, "RESOLVED_2"),
        (RESOLVED + 3, "RESOLVED_3"),
        (RESOLVED + 4, "RESOLVED_4"),
        (RESOLVED + 5, "RESOLVED_5"),
        (RESOLVED + 6, "RESOLVED_6"),
        (RESOLVED + 7, "RESOLVED_7"),
        (ACT_COUNT, "ACT_COUNT_0"),
        (ACT_COUNT + 1, "ACT_COUNT_1"),
        (ACT_COUNT + 2, "ACT_COUNT_2"),
        (ACT_COUNT + 3, "ACT_COUNT_3"),
        (ACT_COUNT + 4, "ACT_COUNT_4"),
        (ACT_COUNT + 5, "ACT_COUNT_5"),
        (ACT_COUNT + 6, "ACT_COUNT_6"),
        (ACT_COUNT + 7, "ACT_COUNT_7"),
        (ACT_COUNT_GRANT, "ACT_COUNT_GRANT_0"),
        (ACT_COUNT_GRANT + 1, "ACT_COUNT_GRANT_1"),
        (ACT_COUNT_GRANT + 2, "ACT_COUNT_GRANT_2"),
        (ACT_COUNT_GRANT + 3, "ACT_COUNT_GRANT_3"),
        (ACT_COUNT_GRANT + 4, "ACT_COUNT_GRANT_4"),
        (ACT_COUNT_GRANT + 5, "ACT_COUNT_GRANT_5"),
        (ACT_COUNT_GRANT + 6, "ACT_COUNT_GRANT_6"),
        (ACT_COUNT_GRANT + 7, "ACT_COUNT_GRANT_7"),
        (ACT_TALLY, "ACT_TALLY_0"),
        (ACT_TALLY + 1, "ACT_TALLY_1"),
        (ACT_TALLY + 2, "ACT_TALLY_2"),
        (ACT_TALLY + 3, "ACT_TALLY_3"),
        (ACT_TALLY + 4, "ACT_TALLY_4"),
        (ACT_TALLY + 5, "ACT_TALLY_5"),
        (ACT_TALLY + 6, "ACT_TALLY_6"),
        (ACT_TALLY + 7, "ACT_TALLY_7"),
        (ACT_TALLY + 8, "ACT_TALLY_8"),
        (ACT_TALLY + 9, "ACT_TALLY_9"),
        (ACT_TALLY + 10, "ACT_TALLY_10"),
        (ACT_TALLY + 11, "ACT_TALLY_11"),
        (ACT_TALLY + 12, "ACT_TALLY_12"),
        (ACT_TALLY + 13, "ACT_TALLY_13"),
        (ACT_TALLY + 14, "ACT_TALLY_14"),
        (ACT_TALLY + 15, "ACT_TALLY_15"),
        (ACT_TALLY_GRANT, "ACT_TALLY_GRANT_0"),
        (ACT_TALLY_GRANT + 1, "ACT_TALLY_GRANT_1"),
        (ACT_TALLY_GRANT + 2, "ACT_TALLY_GRANT_2"),
        (ACT_TALLY_GRANT + 3, "ACT_TALLY_GRANT_3"),
        (ACT_TALLY_GRANT + 4, "ACT_TALLY_GRANT_4"),
        (ACT_TALLY_GRANT + 5, "ACT_TALLY_GRANT_5"),
        (ACT_TALLY_GRANT + 6, "ACT_TALLY_GRANT_6"),
        (ACT_TALLY_GRANT + 7, "ACT_TALLY_GRANT_7"),
        (ACT_TALLY_GRANT + 8, "ACT_TALLY_GRANT_8"),
        (ACT_TALLY_GRANT + 9, "ACT_TALLY_GRANT_9"),
        (ACT_TALLY_GRANT + 10, "ACT_TALLY_GRANT_10"),
        (ACT_TALLY_GRANT + 11, "ACT_TALLY_GRANT_11"),
        (ACT_TALLY_GRANT + 12, "ACT_TALLY_GRANT_12"),
        (ACT_TALLY_GRANT + 13, "ACT_TALLY_GRANT_13"),
        (ACT_TALLY_GRANT + 14, "ACT_TALLY_GRANT_14"),
        (ACT_TALLY_GRANT + 15, "ACT_TALLY_GRANT_15"),
        (ACT_TALLY_OF, "ACT_TALLY_OF"),
        (ATTACKED_SEATS, "ATTACKED_SEATS"),
        (EXERT_ATTACK, "EXERT_ATTACK"),
        (ENLISTED_BY, "ENLISTED_BY"),
        (DAMAGE_PAIR, "DAMAGE_PAIR"),
        (DAMAGE_SEAT_ANY, "DAMAGE_SEAT_ANY"),
        (TRIG_ONCE_GRANT, "TRIG_ONCE_GRANT"),
        (ACT_ONCE_TURN_GRANT, "ACT_ONCE_TURN_GRANT"),
        (MODES_GAME, "MODES_GAME"),
        (DISCARDED, "DISCARDED (retired)"),
        (OWN_ENTRY, "OWN_ENTRY"),
        (COUNTERS_PUT, "COUNTERS_PUT"),
        (PAIRED, "PAIRED"),
        (LAST_ATTACKS, "LAST_ATTACKS"),
        (HAS_DEALT, "HAS_DEALT"),
        (CREATED_WITH, "CREATED_WITH"),
        (GIVEN_CHOICE, "GIVEN_CHOICE"),
        (MODES_TURN, "MODES_TURN"),
        (ATTACKS_TURN, "ATTACKS_TURN"),
        (TARGETED_TURN, "TARGETED_TURN"),
        (DONE_THIS_TURN, "DONE_THIS_TURN"),
        (EXCESS_DAMAGE, "EXCESS_DAMAGE"),
        (DAMAGE_SUM, "DAMAGE_SUM_0"),
        (DAMAGE_SUM + 1, "DAMAGE_SUM_1"),
        (DAMAGE_SUM + 2, "DAMAGE_SUM_2"),
        (DAMAGE_SUM + 3, "DAMAGE_SUM_3"),
        (WHILE_OVER, "WHILE_OVER"),
        (LEFT_TYPES, "LEFT_TYPES"),
        (CREWED, "CREWED"),
        (SADDLED, "SADDLED"),
        (LEFT_CONTROLLER, "LEFT_CONTROLLER"),
        (ATTACKED_PLAYERS, "ATTACKED_PLAYERS"),
        (BLOCKED_PAIR.0, "BLOCKED_PAIR_0"),
        (BLOCKED_PAIR.0 + 1, "BLOCKED_PAIR_1"),
        (BLOCKED_PAIR.0 + 2, "BLOCKED_PAIR_2"),
        (BLOCKED_PAIR.0 + 3, "BLOCKED_PAIR_3"),
        (BLOCKED_PAIR.0 + 4, "BLOCKED_PAIR_4"),
        (BLOCKED_PAIR.0 + 5, "BLOCKED_PAIR_5"),
        (BLOCKED_PAIR.0 + 6, "BLOCKED_PAIR_6"),
        (BLOCKED_PAIR.0 + 7, "BLOCKED_PAIR_7"),
        (BLOCKED_PAIR.0 + 8, "BLOCKED_PAIR_8"),
        (BLOCKED_PAIR.0 + 9, "BLOCKED_PAIR_9"),
        (BLOCKED_PAIR.0 + 10, "BLOCKED_PAIR_10"),
        (BLOCKED_PAIR.0 + 11, "BLOCKED_PAIR_11"),
        (BLOCKED_PAIR.0 + 12, "BLOCKED_PAIR_12"),
        (BLOCKED_PAIR.0 + 13, "BLOCKED_PAIR_13"),
        (BLOCKED_PAIR.0 + 14, "BLOCKED_PAIR_14"),
        (BLOCKED_PAIR.1, "BLOCKED_PAIR_15"),
        (COMBAT_PHASES, "COMBAT_PHASES"),
        (RIOT, "RIOT"),
        (ENTER_PRICE, "ENTER_PRICE"),
        (UNLEASH, "UNLEASH"),
        (MADNESS, "MADNESS"),
        (REPL_REFLEX, "REPL_REFLEX"),
        (COPIED_WHEN, "COPIED_WHEN"),
        (TAP_PAID, "TAP_PAID"),
        (PAID_OBJECT, "PAID_OBJECT"),
        (GONE_CARD, "GONE_CARD"),
        (GONE_LOOKS, "GONE_LOOKS"),
        (PILE_FIRST, "PILE_FIRST"),
        (LATER_TEXT, "LATER_TEXT"),
        (LATER_SEAT, "LATER_SEAT"),
        (LATER_OBJECT.0, "LATER_OBJECT_0"),
        (LATER_OBJECT.0 + 1, "LATER_OBJECT_1"),
        (LATER_OBJECT.0 + 2, "LATER_OBJECT_2"),
        (LATER_OBJECT.0 + 3, "LATER_OBJECT_3"),
        (LATER_OBJECT.0 + 4, "LATER_OBJECT_4"),
        (LATER_OBJECT.0 + 5, "LATER_OBJECT_5"),
        (LATER_OBJECT.0 + 6, "LATER_OBJECT_6"),
        (LATER_OBJECT.1, "LATER_OBJECT_7"),
        (GIVEN_SUSPEND, "GIVEN_SUSPEND"),
        (ENTERS_WHEN, "ENTERS_WHEN"),
        (ENTERED_KEYWORD, "ENTERED_KEYWORD"),
        (COUNTER_CHOICE, "COUNTER_CHOICE"),
        (ENTERS_UNDER, "ENTERS_UNDER"),
        (SECRET_CHOICE, "SECRET_CHOICE"),
        (FORETOLD, "FORETOLD"),
        (PLOTTED, "PLOTTED"),
        (ALT_HASTE, "ALT_HASTE"),
        (ACT_ONCE, "ACT_ONCE"),
        (TRIG_ONCE_EVER, "TRIG_ONCE_EVER"),
        (MANA_RIDER, "MANA_RIDER"),
        (HELD, "HELD"),
        (SPENT_WU, "SPENT_WU"),
        (SPENT_BR, "SPENT_BR"),
        (SPENT_GC, "SPENT_GC"),
        (SPENT_SNOW, "SPENT_SNOW"),
        (MANA_FROM, "MANA_FROM"),
        (PRODUCED, "PRODUCED"),
        (WARPED, "WARPED"),
        (LOYALTY, "LOYALTY"),
    ];

    /// Link-id ranges whose `LinkedAbilityRecord.value` holds a 16-bit object
    /// tag (`crate::trigger::link::tag`: 12-bit slot plus low 4 incarnation
    /// bits), as `(first, last)` inclusive: `LINK` and `HIDEAWAY` both use
    /// [`CARD`]. `gx-blob::canon` mirrors this predicate (pinned equal by
    /// `crates/gx-scenario/tests/blob_link_tag.rs`) and rewrites `value`'s
    /// slot during canonical order.
    pub const TAG_VALUED: &[(u16, u16)] = &[
        CARD,
        (PREPARED_COPY, PREPARED_COPY),
        (DAMAGE_PAIR, DAMAGE_PAIR),
        (ENLISTED_BY, ENLISTED_BY),
        (CREWED, SADDLED),
        BLOCKED_PAIR,
        (CONVOKED, CONVOKED),
        (TAP_PAID, TAP_PAID),
        (PAID_OBJECT, PAID_OBJECT),
        (PAIRED, PAIRED),
        (CREATED_WITH, CREATED_WITH),
        (CHOSEN_OBJECT, CHOSEN_OBJECT),
        (PILE_FIRST, PILE_FIRST),
        (LINK_ORIGIN, LINK_ORIGIN),
        (RESOLVED_ORIGIN, RESOLVED_ORIGIN),
        LATER_OBJECT,
        (ONCE_TAKEN, ONCE_TAKEN_LAST),
        (RESOLVED, RESOLVED + ONCE_TAKEN_N as u16 - 1),
    ];

    mod classes;
    pub use classes::*;
}

/// The ability-word namespace of the engine's inherent routine ids (08).
pub mod routine {
    /// Base code of a Ward trigger (CR 702.21a): the low byte holds the cost.
    pub const WARD_BASE: u16 = 0x7E00;
    /// The Ward trigger block (`WARD_BASE..=0x7EFF`).
    pub const WARD: (u16, u16) = (WARD_BASE, 0x7EFF);
    /// The monarch's end-step draw (CR 726.2).
    pub const MONARCH_DRAW: u16 = 0x7F01;
    /// Base of the monarch's combat-damage trigger (CR 726.2): the low 3 bits
    /// hold the attacking creature's controller seat.
    pub const MONARCH_STEAL_BASE: u16 = 0x7F10;
    /// The monarch's steal block (`MONARCH_STEAL_BASE..=0x7F17`).
    pub const MONARCH_STEAL: (u16, u16) = (MONARCH_STEAL_BASE, 0x7F17);
    /// Base of the initiative's combat-damage trigger (CR 727.2): the low 3
    /// bits hold the attacker's controller seat.
    pub const INITIATIVE_STEAL_BASE: u16 = 0x7F20;
    /// The initiative's steal block (`INITIATIVE_STEAL_BASE..=0x7F27`).
    pub const INITIATIVE_STEAL: (u16, u16) = (INITIATIVE_STEAL_BASE, 0x7F27);
    /// The initiative holder's venture, at its upkeep and as it takes the
    /// initiative (CR 727.2).
    pub const INITIATIVE_VENTURE: u16 = 0x7F28;
    /// Ring level 2, the Ring-bearer's attack loot (CR 701.54c).
    pub const RING_ATTACK_LOOT: u16 = 0x7F30;
    /// Ring level 4, the Ring-bearer's combat damage (CR 701.54c).
    pub const RING_DAMAGE_LOSE3: u16 = 0x7F31;
    /// Ring level 3, the Ring-bearer's blocked trigger (CR 701.54c).
    pub const RING_BLOCKED_SAC: u16 = 0x7F32;
    /// The Ring level 3 delayed end-of-combat sacrifice (CR 701.54c).
    pub const RING_EOC_SAC: u16 = 0x7F33;
    /// Exalted pump (CR 702.83a).
    pub const EXALTED_PUMP: u16 = 0x7F34;
    /// Flanking debuff (CR 702.25a).
    pub const FLANKING_DEBUFF: u16 = 0x7F35;
    /// Enlist pump (CR 702.154a): `stack_source` is the attacker, the event
    /// group's one member the tapped creature whose power is X.
    pub const ENLIST_PUMP: u16 = 0x7F4C;
    /// Decayed's attack trigger (CR 702.147a): `stack_source` is the attacker;
    /// resolving it makes the delayed end-of-combat sacrifice.
    pub const DECAYED_ATTACK: u16 = 0x7F43;
    /// Decayed's delayed end-of-combat sacrifice (CR 702.147a): the permanent
    /// the delayed record names is sacrificed if the ability's controller
    /// controls it (CR 701.21a).
    pub const DECAYED_SAC: u16 = 0x7F4D;
    /// The delayed end-step exile `UNEARTH` creates (CR 702.84a, 603.7);
    /// CEN-4b's.
    pub const UNEARTH_EXILE: u16 = 0x7F36;
    /// The rad counters' inherent triggered ability (CR 122.1i): mill one card
    /// per rad counter at the beginning of the seat's precombat main phase,
    /// then lose 1 life and remove a rad counter per nonland milled.
    pub const RAD_MILL: u16 = 0x7F37;
    /// The "until" return of a real card's exile (CR 610.3, 610.3c): the
    /// object the delayed record names returns under its owner's control,
    /// run by `control::trigger::until` (`until::UNTIL_RETURN_OPS`).
    pub const UNTIL_RETURN: u16 = 0x7F3C;
    /// The "until" return of a card exiled from a hand (CR 610.3): the exiled
    /// card returns to its owner's hand, run by `control::trigger::until`
    /// (`until::UNTIL_RETURN_HAND_OPS`).
    pub const UNTIL_RETURN_HAND: u16 = 0x7F3F;
    /// The "until" return of a permanent that phased out and is tapped as it phases in this way
    /// (CR 610.4), run by `control::trigger::until`.
    pub const UNTIL_PHASE_IN_TAPPED: u16 = 0x7F51;
    /// Myriad's end-of-combat exile (CR 702.116a, 603.7): the token the delayed
    /// record names is exiled.
    pub const MYRIAD_EXILE: u16 = 0x7F44;
    /// Encore's end-step sacrifice of the tokens its record holds (CR 702.141a).
    pub const ENCORE_SAC: u16 = 0x7F4A;
    /// The Siege defeat trigger (CR 310.12b).
    pub const SIEGE_DEFEAT: u16 = 0x7F40;
    /// The madness trigger (CR 702.35a): its owner may cast the exiled card
    /// for its madness cost, else puts it into their graveyard.
    pub const MADNESS: u16 = 0x7F41;
    /// The miracle trigger (CR 702.94a): the player who revealed the card may cast it from their
    /// hand for its miracle cost.
    pub const MIRACLE: u16 = 0x7F4F;
    /// The rebound trigger (CR 702.88a): at the beginning of its controller's
    /// next upkeep, they may cast the exiled card without paying its mana cost.
    pub const REBOUND: u16 = 0x7F42;
    /// A replacement's reflexive trigger (CR 603.12, 603.7a): its controller
    /// creates the token the amount names.
    pub const REPL_REFLEX: u16 = 0x7F4B;
    /// Dash's end-step return (CR 702.109a): the permanent the delayed record
    /// names returns to its owner's hand.
    pub const DASH_RETURN: u16 = 0x7F3A;
    /// Blitz's end-step sacrifice (CR 702.152a): the permanent the delayed
    /// record names is sacrificed.
    pub const BLITZ_SAC: u16 = 0x7F3B;
    /// The sacrifice of a permanent whose spell was cast by its own permission as though it had flash (CR 601.3, 603.7), at
    /// the next cleanup step: whoever controls the permanent the delayed record names sacrifices it.
    pub const OWN_FLASH_SAC: u16 = 0x7F50;
    /// Warp's end-step exile (CR 702.185a): the permanent the delayed record
    /// names is exiled and marked [`super::link::WARPED`] for a later-turn
    /// cast from exile by its owner.
    pub const WARP_EXILE: u16 = 0x7F3D;
    /// Speed's inherent triggered ability (CR 702.179d): "Whenever one or more
    /// opponents lose life during your turn, if your speed is less than 4,
    /// your speed increases by 1. This ability triggers only once each turn."
    pub const SPEED_UP: u16 = 0x7F3E;
    /// Suspend's upkeep trigger, "remove a time counter from it" (CR 702.62a).
    pub const SUSPEND_UPKEEP: u16 = 0x7F38;
    /// Suspend's last-counter trigger, "you may play it without paying its
    /// mana cost" (CR 702.62a).
    pub const SUSPEND_CAST: u16 = 0x7F39;
    /// Synthetic cost-ability key of a turn-face-up special action (CR 708.7).
    pub const COST_KEY: u16 = 0x7F60;
    /// Synthetic cost-ability key of turning a cloaked card with morph or
    /// disguise face up by its mana cost, the cloak's way (CR 701.58c,
    /// 701.58d).
    pub const COST_KEY_MANA: u16 = 0x7F61;
    /// Synthetic cost-ability key of suspend's special action (CR 116.2f,
    /// 702.62a).
    pub const COST_KEY_SUSPEND: u16 = 0x7F62;
    /// Synthetic cost-ability key of foretell's special action (CR 116.2h,
    /// 702.143a).
    pub const COST_KEY_FORETELL: u16 = 0x7F63;
    /// Synthetic cost-ability key of plot's special action (CR 116.2k,
    /// 702.170a).
    pub const COST_KEY_PLOT: u16 = 0x7F64;
    /// Synthetic cost-ability keys of unlocking a Room's left and right door
    /// (CR 116.2m, 709.5e).
    pub const COST_KEY_DOOR: (u16, u16) = (0x7F65, 0x7F66);
    /// Synthetic cost-ability key of paying for the end of an effect (CR 116.2c).
    pub const COST_KEY_END_EFFECT: u16 = 0x7F67;
    /// Synthetic cost-ability key of plotting the top card of a library for its
    /// mana cost, the plot cost a rule gives it (CR 116.2k, 702.170a).
    pub const COST_KEY_GIVEN_PLOT: u16 = 0x7F68;
    /// Mask of a routine operand: a routine id is 15 bits (below
    /// `trig_index::ABILITY_RECORD`).
    pub const ROUTINE: u16 = 0x7FFF;

    /// Every routine id and block, as `(first, last, name)`; a single id is a
    /// block of one. The registry test rejects an overlap.
    pub const ALL: &[(u16, u16, &str)] = &[
        (WARD.0, WARD.1, "WARD"),
        (MONARCH_DRAW, MONARCH_DRAW, "MONARCH_DRAW"),
        (MONARCH_STEAL.0, MONARCH_STEAL.1, "MONARCH_STEAL"),
        (INITIATIVE_STEAL.0, INITIATIVE_STEAL.1, "INITIATIVE_STEAL"),
        (INITIATIVE_VENTURE, INITIATIVE_VENTURE, "INITIATIVE_VENTURE"),
        (RING_ATTACK_LOOT, RING_ATTACK_LOOT, "RING_ATTACK_LOOT"),
        (RING_DAMAGE_LOSE3, RING_DAMAGE_LOSE3, "RING_DAMAGE_LOSE3"),
        (RING_BLOCKED_SAC, RING_BLOCKED_SAC, "RING_BLOCKED_SAC"),
        (RING_EOC_SAC, RING_EOC_SAC, "RING_EOC_SAC"),
        (EXALTED_PUMP, EXALTED_PUMP, "EXALTED_PUMP"),
        (FLANKING_DEBUFF, FLANKING_DEBUFF, "FLANKING_DEBUFF"),
        (ENLIST_PUMP, ENLIST_PUMP, "ENLIST_PUMP"),
        (DECAYED_ATTACK, DECAYED_ATTACK, "DECAYED_ATTACK"),
        (DECAYED_SAC, DECAYED_SAC, "DECAYED_SAC"),
        (UNEARTH_EXILE, UNEARTH_EXILE, "UNEARTH_EXILE"),
        (RAD_MILL, RAD_MILL, "RAD_MILL"),
        (UNTIL_RETURN, UNTIL_RETURN, "UNTIL_RETURN"),
        (UNTIL_RETURN_HAND, UNTIL_RETURN_HAND, "UNTIL_RETURN_HAND"),
        (
            UNTIL_PHASE_IN_TAPPED,
            UNTIL_PHASE_IN_TAPPED,
            "UNTIL_PHASE_IN_TAPPED",
        ),
        (MYRIAD_EXILE, MYRIAD_EXILE, "MYRIAD_EXILE"),
        (ENCORE_SAC, ENCORE_SAC, "ENCORE_SAC"),
        (SIEGE_DEFEAT, SIEGE_DEFEAT, "SIEGE_DEFEAT"),
        (MADNESS, MADNESS, "MADNESS"),
        (MIRACLE, MIRACLE, "MIRACLE"),
        (REBOUND, REBOUND, "REBOUND"),
        (REPL_REFLEX, REPL_REFLEX, "REPL_REFLEX"),
        (DASH_RETURN, DASH_RETURN, "DASH_RETURN"),
        (BLITZ_SAC, BLITZ_SAC, "BLITZ_SAC"),
        (OWN_FLASH_SAC, OWN_FLASH_SAC, "OWN_FLASH_SAC"),
        (WARP_EXILE, WARP_EXILE, "WARP_EXILE"),
        (SPEED_UP, SPEED_UP, "SPEED_UP"),
        (SUSPEND_UPKEEP, SUSPEND_UPKEEP, "SUSPEND_UPKEEP"),
        (SUSPEND_CAST, SUSPEND_CAST, "SUSPEND_CAST"),
        (COST_KEY, COST_KEY, "COST_KEY"),
        (COST_KEY_MANA, COST_KEY_MANA, "COST_KEY_MANA"),
        (COST_KEY_SUSPEND, COST_KEY_SUSPEND, "COST_KEY_SUSPEND"),
        (COST_KEY_FORETELL, COST_KEY_FORETELL, "COST_KEY_FORETELL"),
        (COST_KEY_PLOT, COST_KEY_PLOT, "COST_KEY_PLOT"),
        (COST_KEY_DOOR.0, COST_KEY_DOOR.1, "COST_KEY_DOOR"),
        (
            COST_KEY_END_EFFECT,
            COST_KEY_END_EFFECT,
            "COST_KEY_END_EFFECT",
        ),
        (
            COST_KEY_GIVEN_PLOT,
            COST_KEY_GIVEN_PLOT,
            "COST_KEY_GIVEN_PLOT",
        ),
        (ROUTINE, ROUTINE, "ROUTINE"),
    ];

    /// The first and last id the region above the reserved keyword codes holds.
    pub const REGION: (u16, u16) = (0x7E00, 0x7FFF);
}

pub mod attacks;
pub mod done;
pub mod read;
pub mod turn_rule;

pub use read::*;
