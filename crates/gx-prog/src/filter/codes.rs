//! `gx-prog::filter::codes`: the `GET` `prop` codes and the `FOR_EACH_SEAT`
//! `filter` codes, kept out of `filter.rs` so the record has room.

/// `GET`'s `prop` codes (02 "Op catalogue"): the residual atom kinds, then
/// an object's controller and owner as a seat.
pub mod prop {
    pub use crate::filter::atom::{MANA_VALUE, POWER, TOUGHNESS};
    /// Its controller after layer 2 (CR 108.4, 613.1b).
    pub const CONTROLLER: u8 = 4;
    /// Its owner (CR 108.3).
    pub const OWNER: u8 = 5;
    /// A seat's life total (CR 119.1); the operand is a seat.
    pub const LIFE: u8 = 6;
    /// Total times a spell (or permanent it became) was kicked (CR 702.33d, 702.33e).
    pub const KICKS: u8 = 7;
    /// 1 if kicked with its first kicker cost, else 0 (CR 702.33f).
    pub const KICK_0: u8 = 8;
    /// 1 if kicked with its second kicker cost, else 0 (CR 702.33f).
    pub const KICK_1: u8 = 9;
    /// The object this permanent is attached to now (CR 301.5, 303.4): live
    /// only, with no last-known fallback when unattached or departed.
    pub const ATTACHED: u8 = 10;
    /// 1 if the object's spell had its gift promised, else 0 (CR 702.174b).
    pub const GIFT_PROMISED: u8 = 11;
    /// The gifted seat (the facts word's `ref_seat` less 1), `SEAT_NONE` when
    /// none (CR 702.174a).
    pub const GIFTED: u8 = 12;
    /// The mana symbols of the colours in the mask the operand's high byte
    /// holds, among the object's mana cost (CR 700.5, devotion).
    pub const PIPS: u8 = 13;
    /// The seat or planeswalker the object attacks now, nothing for a battle
    /// or a non-attacker (CR 120.3, 506.3, 508.1b, 608.2b).
    pub const ATTACKED: u8 = 14;
    /// 1 if the seat the operand names holds the monarch designation, else 0
    /// (CR 726.2, 726.3): no monarch at all reads 0 for every seat. The high
    /// byte of `GET` names another designation by its id (CR 727.2).
    pub const MONARCH: u8 = 15;
    /// 1 if the seat the operand names declared an attacker this turn, else
    /// 0 (CR 508.1, 508.4: "if you attacked this turn"; a creature put onto
    /// the battlefield attacking does not count). Read from the combat
    /// header's `attacked_seats`, cleared as each turn begins.
    pub const ATTACKED_THIS_TURN: u8 = 16;
    /// 1 if the object's spell was cast for its alternative cost (the
    /// `facts` word's `ALT` is not 0), else 0 (CR 118.9, 702.74a); a departed
    /// object reads its held word.
    pub const ALT_PAID: u8 = 17;
    /// How many of the five colours the object is (CR 105.2, 202.2): 0 for
    /// a colourless object (CR 105.2c); a departed object reads its held
    /// characteristics (CR 608.2h).
    pub const COLOR_COUNT: u8 = 18;
    /// The defending player of the attacking object (CR 506.2, 508.1b): the
    /// seat it attacks, the controller of the planeswalker it attacks or the
    /// protector of the battle it attacks; nothing for a non-attacker.
    pub const DEFENDING: u8 = 19;
    /// 1 if the object has the renowned designation (the `facts` word's
    /// `RENOWNED` is not 0), else 0 (CR 702.112b); a departed object reads
    /// its held word.
    pub const RENOWNED: u8 = 20;
    /// Mana spent to cast the object (CR 601.2h, 207.2c, 105.4): the operand's
    /// high byte is a [`super::mana_spent`] query code (a 6-bit type mask with
    /// optional [`super::mana_spent::SNOW`], [`super::mana_spent::COLOURS`], or
    /// [`super::mana_spent::MAX_COLOUR`]).
    pub const MANA_SPENT: u8 = 21;
    /// A seat's current speed (CR 702.179b, 702.179f): 0 when the seat has no
    /// speed, else 1 to 4; the operand is a seat.
    pub const SPEED: u8 = 22;
    /// 1 if the seat the operand names has max speed (`speed >= 4`, CR
    /// 702.179e), else 0.
    pub const MAX_SPEED: u8 = 23;
    /// The zone the object's spell was cast from + 1 (the `facts` word's
    /// `ZONE`, CR 601.2a), 0 when it was never cast (CR 707.10, 400.7); a
    /// departed object reads its held word.
    pub const CAST_FROM: u8 = 24;
    /// The size of a seat's party, 0 to 4 (CR 700.8a-c): the most creatures
    /// it controls that fill distinct roles among Cleric, Rogue, Warrior and
    /// Wizard; the operand is a seat.
    pub const PARTY: u8 = 25;
    /// 1 if the object has the monstrous designation (the `facts` word's
    /// `MONSTROUS` is not 0), else 0 (CR 701.37b); a departed object reads its
    /// held word.
    pub const MONSTROUS: u8 = 26;
    /// The step or main phase the turn is in now (CR 500.1): the id the
    /// turn plan's cursor holds, as `spell::cond::STEP` compares it. The
    /// operand is any seat and is ignored. With a code in `GET`'s high byte
    /// (`crate::casting::combat_window`): 1 if the seat is in that timing
    /// window now, else 0.
    pub const STEP: u8 = 27;
    /// The times a seat cast a commander of its own from the command zone this
    /// game, both commanders added (CR 903.8, 601.2i); the operand is a seat.
    pub const CMDR_CASTS: u8 = 28;
    /// 1 if a layer-2 control effect that can end reaches the object (a
    /// static's, or a lasting effect with a duration), else 0 (CR 613.1b,
    /// 611.2a): the ability that hands a permanent to its owner must also
    /// cover one its owner holds only through such an effect, whose end gives
    /// it back to an earlier holder. Over-reads a static with a filter.
    pub const CONTROL_ENDS: u8 = 29;
    /// The game's day and night designation (CR 732.1): 0 neither, 1 day, 2
    /// night, as the header byte holds it. The operand is any seat and is
    /// ignored.
    pub const DAY_NIGHT: u8 = 30;
    /// The damage marked on the object now (CR 120.3e, 120.6): 0 when none; a
    /// departed object reads nothing.
    pub const DAMAGE: u8 = 31;
    /// The most spells any one player cast in the turn before this one (CR
    /// 603.4, 601.2i; countered spells count, copies do not): 0 on the first
    /// turn. The operand is any seat and is ignored.
    pub const SPELLS_PREV_MAX: u8 = 32;
    /// A seat when the operand is a seat still in the game, else the object's
    /// controller as [`CONTROLLER`] (CR 115.4, 608.2h: "that player or that
    /// permanent's controller" for an any-target slot).
    pub const PLAYER_OR_CONTROLLER: u8 = 33;
    /// The seat the object is attached to as a player host (CR 303.4, 701.3a,
    /// 702.5d): "enchanted player"; no value when it is attached to an object
    /// or to nothing, or is gone.
    pub const ENCHANTED_PLAYER: u8 = 34;
    /// 1 when the seat the operand names controls a creature that attacks the
    /// player the resolving ability's source is attached to, else 0 (CR 508.1b,
    /// 303.4, 701.3a): "each opponent attacking that player". A seat with none,
    /// or an ability whose source is attached to no player, reads 0.
    pub const ATTACKS_ENCHANTED: u8 = 35;
    /// How many dungeons the seat has completed this game (CR 309.7, 701.49c),
    /// the seat fact `DUNGEONS_DONE`; the operand is a seat.
    pub const DUNGEONS_DONE: u8 = 36;
    /// The bit `1 << seat` of the seat the operand names, so a routine can
    /// keep an answer for each seat in a mask that holds whoever leaves the
    /// game meanwhile (CR 104.3a, 800.4a); the operand is a seat. With 1 + a seat set
    /// ([`seats`](super::seats)) in the high byte: the seats of that set now, one bit each, and the
    /// set above them ([`seats::KEPT`](super::seats::KEPT)).
    pub const SEAT_BIT: u8 = 37;
    /// The owner of the object the operand is attached to or, once that object left while the
    /// ability waited, of the object it was (CR 108.3, 608.2h).
    pub const HOST_OWNER: u8 = 38;
    /// 1 if the seat the operand names has the city's blessing, else 0 (CR
    /// 702.131c, 702.131d): any number of seats may have it.
    pub const CITYS_BLESSING: u8 = 39;
    /// The object the operand is attached to now or, once it left, the one it
    /// was attached to as it left, even if that host also left while the
    /// ability waited (CR 603.10a, 608.2h).
    pub const HOST_LKI: u8 = 40;
    /// The life total the seat the operand names started the game with (CR 103.4, 119.1).
    pub const START_LIFE: u8 = 41;
    /// The value the operand keeps of the kind in `GET`'s high byte
    /// ([`crate::chosen::kind`]; CR 607.2): what was chosen as the ability
    /// resolves, else what its source chose. No value when none was chosen, or
    /// when it is a player who left the game (CR 800.4a).
    pub const CHOSEN: u8 = 42;
    /// The excess damage dealt this turn to the object the operand names, also when it is gone,
    /// or to every permanent together when it names a seat (CR 120.10).
    pub const EXCESS: u8 = 43;
    /// The source of the ability on the stack the operand names (CR 113.7a), a reference that may be
    /// gone (CR 400.7); no value for a spell, an ability with no source or one that left the stack.
    pub const SOURCE_OF: u8 = 44;
    /// 1 if the seat the operand names has an enduring story, else 0 (CR 702.195b).
    pub const ENDURING_STORY: u8 = 52;
    /// The object that gave the resolving ability to its source (CR 113.10, 201.5a), a reference
    /// that may be gone (CR 400.7); the operand is not read ([`crate::spell::names_giver`]).
    pub const GIVEN_BY: u8 = 53;
    /// The other object of the event the resolving triggered ability is about (CR 603.2, 608.2h),
    /// such as the spell or ability a permanent became the target of: a reference that may be gone
    /// (CR 400.7); the operand is not read ([`crate::spell::names_other`]).
    pub const EVENT_OTHER: u8 = 54;
    /// The operand's Ring-bearer (CR 701.54a, 701.54e): the operand is a seat, the value the object
    /// on the battlefield under its control that has the designation; none when there is none.
    pub const RING_BEARER: u8 = 55;
    /// How many times the resolving activated ability was activated this turn (CR 602.2, 602.5b);
    /// the operand is not read ([`crate::spell::names_activations`]).
    pub const ACTIVATED_THIS_TURN: u8 = 56;
    /// What the players secretly chose for the resolving object, once revealed (CR 101.4): the high byte says what
    /// is asked ([`super::secret`]). No value when there is no such answer.
    pub const SECRET: u8 = 57;
    /// The names of the object in one word ([`crate::table::name::both`]; CR 201.2, 709.5), as it is or
    /// as it last existed (CR 608.2h); 0 for an object without a name.
    pub const NAMES: u8 = 58;
    /// How many creatures crewed the permanent this turn (CR 702.122b, 702.122c), those that have left
    /// the battlefield too (CR 608.2h).
    pub const CREWED_BY: u8 = 59;
    /// What the last damage step this routine collected (`COLLECT_NEXT` with `COLLECT_DAMAGED`) dealt
    /// (CR 120.3, 608.2c), by `GET`'s high byte: 0 the sum of the damage, any seat, not read; 1
    /// whether it dealt any to the seat the operand names; 2 how many seats, the operand not read.
    /// 0 in a routine that collected none. It is kept in the routine's own frame, so what resolves
    /// in a frame above it changes nothing here, and reads 0 there.
    pub const DEALT: u8 = 60;
    /// How many creatures the permanent devoured as it entered (CR 702.82b), read once it has left too (CR
    /// 608.2h): the mark its devour keeps.
    pub const DEVOURED: u8 = 61;
    /// How often the operand, a permanent, has mutated (CR 702.140c, 731.2): the spells merged with
    /// it. One that is a copy of a merged permanent has not.
    pub const TIMES_MUTATED: u8 = 62;
    /// How many doors of the permanent are unlocked (CR 709.5c), 0 for one that is no Room; one that has left
    /// the battlefield has none.
    pub const DOORS: u8 = 63;
    /// How many votes beyond the first the seat the operand names has in one vote (CR 701.38d): all of them, or
    /// with 1 in the high byte those that it has to cast.
    pub const MORE_VOTES: u8 = 64;
    /// The counters a station cost puts on its permanent (CR 702.184a, 702.184c): the tapped creature's
    /// toughness where a static rule makes it station by toughness, else its power.
    pub const STATION_POWER: u8 = 45;
    /// How many modes the controller of the spell on the stack chose for it, one chosen twice counted
    /// twice (CR 700.2, 700.2d): 0 when another player chose them (CR 700.2e).
    pub const MODES_CHOSEN: u8 = 46;
    /// Flag bit in `GET`'s operand high byte (`c >> 8`): read the member's
    /// last-known image captured by `MOVE_SET` (cause bit 8) for set register
    /// `(c >> 8) & 0x7F` (CR 608.2h, 400.7j).
    pub const MOVED_LKI: u8 = 0x80;
    /// With [`MOVED_LKI`] only: 1 if the member's last-known image has card
    /// type bit `code - LKI_TYPE` (02-signature order, 16 codes from here),
    /// else 0 (CR 608.2h).
    pub const LKI_TYPE: u8 = 0x40;
    /// 0 if the card left the battlefield beside another card of its permanent that is found first, else 1: one
    /// melded or merged permanent is one object that moved (CR 713.8e, 731.3). With [`MOVED_LKI`]: whether the
    /// image that the move kept is this card's own, so also for a card that went to a hidden zone.
    pub const LEADS: u8 = LKI_TYPE + 16;
    /// The properties whose operand is a seat, read by `GET` from the seat's
    /// own fields or the game's header (`gx-core::exec::each`).
    pub const SEAT_PROPS: [u8; 14] = [
        LIFE,
        MONARCH,
        ATTACKED_THIS_TURN,
        SPEED,
        MAX_SPEED,
        STEP,
        CMDR_CASTS,
        DAY_NIGHT,
        SPELLS_PREV_MAX,
        DUNGEONS_DONE,
        SEAT_BIT,
        CITYS_BLESSING,
        ENDURING_STORY,
        START_LIFE,
    ];
}

/// The high byte of `GET ... #SECRET` ([`prop::SECRET`]), and `REVEAL_ANSWERS`' operand.
pub mod secret {
    /// The answer of the seat the operand names; its first, had it more than one.
    pub const OF_SEAT: u8 = 0;
    /// The highest answer; the operand isn't read.
    pub const MOST: u8 = 1;
    /// The lowest answer; the operand isn't read.
    pub const LEAST: u8 = 2;
    /// How many answers are the one the operand holds.
    pub const HOW_MANY: u8 = 3;
    /// `REVEAL_ANSWERS`: every player sees every answer now.
    pub const SHOW: u16 = 0;
    /// `REVEAL_ANSWERS`: the resolution is done with them.
    pub const FORGET: u16 = 1;
}

/// Query codes carried in `GET #MANA_SPENT`'s high byte and in
/// [`crate::spell::cond::MANA_SPENT`] (CR 601.2h, 207.2c, 105.4).
pub mod mana_spent {
    /// Any mana type: W, U, B, R, G or C (bits 0 to 5).
    pub const ANY: u8 = 0x3F;
    /// Any coloured mana: W, U, B, R or G (bits 0 to 4).
    pub const COLOURED: u8 = 0x1F;
    /// Colourless mana only (bit 5).
    pub const COLOURLESS: u8 = 1 << 5;
    /// Snow mana only (bit 6, combined with [`ANY`]).
    pub const SNOW: u8 = 1 << 6;
    /// Number of distinct colours (WUBRG, 0 to 5) spent to cast the spell.
    pub const COLOURS: u8 = 0x80;
    /// Greatest number of mana of any single colour (WUBRG) spent to cast it.
    pub const MAX_COLOUR: u8 = 0x81;
    /// Mana made by the sources of question `k` of `Program::mana_sources`: `FROM + k`, `k` below
    /// [`crate::mana_rider::SOURCES`] (CR 106.3, 601.2h).
    pub const FROM: u8 = 0x82;
    /// Flag in [`crate::spell::Cond::tally_id`] high byte: read the event's
    /// subject object rather than the ability's source (CR 603.2).
    pub const EVENT_SUBJECT: u16 = 0x0100;
    /// Flag in the same id: compare with the source's power instead of the
    /// row's number (CR 702.191a); a noncreature source has none, so the
    /// test fails (CR 208.3).
    pub const VS_POWER: u16 = 0x0200;
    /// Flag in the same id: compare with the source's toughness (CR 702.191a).
    pub const VS_TOUGHNESS: u16 = 0x0400;
    /// Flag in the same id: compare with the mana value of the spell itself, its X counted (CR 202.3e).
    pub const VS_MANA_VALUE: u16 = 0x0800;
    /// Flag in the same id, with a [`FROM`] code: only when the ability's source is the permanent whose mana of that
    /// question its controller had (CR 106.3: "using mana produced by this").
    pub const BY_ITSELF: u16 = 0x1000;
}

/// `FOR_EACH_SEAT`'s `filter` codes: which seats the loop visits, in turn
/// order from the active seat (CR 101.4).
pub mod seats {
    /// Every seat still in the game (CR 102.1).
    pub const ALL: u16 = 0;
    /// Every opponent of the ability's controller (CR 102.2, 102.3).
    pub const OPPONENTS: u16 = 1;
    /// The same, and those who left the game: for what a player did (CR 800.4i).
    pub const EVERY_OPPONENT: u16 = 2;
    /// Every seat still in the game, the ability's controller first (CR 701.38a). Every other set
    /// is visited from the active player (CR 101.4).
    pub const FROM_YOU: u16 = 3;
    /// The players the resolving object's run word still names as targets (CR 115.4, 608.2b); the high byte is the entry
    /// of its targets run the picks start at, as `RUN_WORD` names it.
    pub const PICKED: u16 = 4;
    /// Every opponent of the ability's controller, the next player in turn order after that controller first
    /// (CR 101.4): "starting with the next opponent in turn order, each opponent ...". SLOTS: 12-29 bugs 1 `PICKED` = 4,
    /// next free 5.
    pub const OPPONENTS_FROM_YOU: u16 = 5;
    /// Where the set stands in a word that keeps who was in it, one bit a seat below: a
    /// `FOR_EACH_SEAT` over a register visits those, whoever leaves meanwhile (CR 800.4g).
    pub const KEPT: u32 = 8;
}

/// `COUNT_DISTINCT`'s index codes: the property whose different values are counted, or (the
/// `ONE_` codes) the property the objects of the largest group share.
pub mod values {
    /// The different powers (CR 208.1).
    pub const POWERS: u8 = 0;
    /// The basic land types (CR 305.6).
    pub const LAND_TYPES: u8 = 1;
    /// The card types (CR 205.2a).
    pub const CARD_TYPES: u8 = 2;
    /// The colours (CR 105.2).
    pub const COLOURS: u8 = 3;
    /// The names (CR 201.2).
    pub const NAMES: u8 = 4;
    /// The mana values (CR 202.3).
    pub const MANA_VALUES: u8 = 5;
    /// The creature types (CR 205.3m).
    pub const CREATURE_TYPES: u8 = 6;
    /// The size of the largest group with one name (CR 201.2).
    pub const ONE_NAME: u8 = 7;
    /// The size of the largest group with a creature type in common (CR 205.3m).
    pub const ONE_CREATURE_TYPE: u8 = 8;
    /// The colour pairs among the objects that are exactly two colours (CR 105.5).
    pub const COLOUR_PAIRS: u8 = 9;
    /// The kinds of counters on them (CR 122.1).
    pub const COUNTER_KINDS: u8 = 10;
    /// The planeswalker types (CR 205.3j).
    pub const PLANESWALKER_TYPES: u8 = 11;
    /// The names of their unlocked doors (CR 709.5, 709.5j).
    pub const DOOR_NAMES: u8 = 12;
    /// The size of the largest group with a card type in common (CR 205.2a).
    pub const ONE_CARD_TYPE: u8 = 13;
    /// The size of the largest group whose sets of card types are equal (CR 205.2a).
    pub const ONE_TYPE_SET: u8 = 14;
    /// The permanent types among the objects (CR 110.4): the six, one object can have several.
    pub const PERMANENT_TYPES: u8 = 15;
    /// Set beside a code: the routine's own source is left out ("other").
    pub const OTHER: u8 = 0x80;
    /// Set beside a code: the members of a set register are counted, not the objects a filter
    /// names; bits 8 to 10 are the register's number.
    pub const SET: u8 = 0x40;
    /// The set registers a routine has.
    const REGISTERS: u8 = 6;

    /// What an index word asks for.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub struct Asked {
        /// The property code.
        pub prop: u8,
        /// The routine's own source is left out.
        pub other: bool,
        /// The set register counted.
        pub set: Option<u8>,
    }

    /// The index word of `code` over set register `reg`.
    pub const fn over(code: u8, reg: u8) -> u16 {
        (code | SET) as u16 | (reg as u16) << 8
    }

    /// Reads index word `w`; `None` for an unknown property, a register a routine does not
    /// have, and a register's number without [`SET`].
    pub const fn read(w: u16) -> Option<Asked> {
        let (code, reg) = (w as u8, (w >> 8) as u8);
        let prop = code & !(OTHER | SET);
        let set = match code & SET != 0 {
            true => Some(reg),
            false => None,
        };
        let most = if set.is_some() { REGISTERS } else { 1 };
        if prop > PERMANENT_TYPES || reg >= most {
            return None;
        }
        Some(Asked {
            prop,
            other: code & OTHER != 0,
            set,
        })
    }
}
