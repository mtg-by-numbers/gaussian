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
    /// Bit 15 of `link`: the once-each-turn activation key
    /// (`ACT_LIMIT_BIT | routine`, CR 602.5b), disjoint from card ids and from
    /// `ENGINE`. A bit, not an id.
    pub const ACT_LIMIT_BIT: u16 = 0x8000;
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
    pub const CHOSEN_TYPE: u16 = 0x7F46;
    /// Id on an entering permanent holding its chosen colour (CR 614.1c,
    /// 105.1); M1L-4a's.
    pub const CHOSEN_COLOUR: u16 = 0x7F47;
    /// Id on an entering permanent holding the index of the word its
    /// controller chose for it (CR 614.1c, 614.12b, 607.2f); the abilities
    /// anchored to a word read it (CR 607.2m). CORE-3's.
    pub const CHOSEN_WORD: u16 = 0x7F48;
    /// Id on an entering permanent holding the index of the size its
    /// controller chose for it as it entered (0 first; CR 208.2b, 614.12a);
    /// `gx_view::chars` reads it as the permanent's base power and toughness.
    pub const CHOSEN_SIZE: u16 = 0x7F49;
    /// Retired, never reused: the Ring's tempt count (CR 701.54c) is the seat
    /// fact `ring_level` (`gx_state::facts`, D-ARCH1).
    pub const RING_LEVEL: u16 = 0x7F54;
    /// The seat mask this source dealt combat damage to this turn, written by
    /// the settlement of a combat `DamageDealt` row (CR 510.2, 120.3a;
    /// D-M1S-1). Per-turn: the row's existence is the turn. The range's first
    /// id, `0x7E01`, stays free: `tests/link_turn_class.rs` holds it as the
    /// per-turn stand-in that equals no registered id.
    pub const DAMAGE_SEAT: u16 = 0x7E02;
    /// Id on a card its controller may cast from the graveyard until the turn
    /// ends, holding that controller's seat (CR 601.3): the `MAY_CAST` op
    /// writes it and the cast listing (`control::cast::origin::turn_permit`)
    /// reads it. M1T-7's.
    pub const CAST_THIS_TURN: u16 = 0x7E03;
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
    /// `LinkSet` needs; the ability's source may be gone, CR 113.7a), one for
    /// each resolution, so a permanent that gives the rule twice has two rows
    /// (CR 305.2). The rule is the seat's and the row is read by seat alone:
    /// it stays when the owner leaves the stack (CR 400.7), and nothing frees
    /// it but the turn sweep, which does not ask the owner, and a full pool
    /// reclaims only engine marks and card links, never this id. Per-turn: the
    /// sweep frees it when the next turn begins, and CR 514.2 ends the effect
    /// in the cleanup step, after which nothing reads it.
    pub const TURN_RULE: u16 = 0x7E08;
    /// The first of eight ids, one for each ability index of a face (the id is
    /// `ONCE_TAKEN + index`): the action "you may do it, but only once each
    /// turn" of a triggered ability was taken this turn (CR 603.2h, 400.7).
    /// The value is the tag of the ability's source (`trigger::link::tag`), so
    /// a new object is a new source, a copy of the card has its own limit, and
    /// the row is the object's, not its controller's. The owner is the ability
    /// on the stack as the action is taken (live then, as a `LinkSet` needs;
    /// the source may be gone as it resolves), one row for each (owner, id,
    /// value) (`LINK_BY_VALUE`); readers match id and value and never ask the
    /// owner, so the row outlives the ability that wrote it. Per-turn: the
    /// sweep frees it when the next turn begins. Tag-valued, so the canonical
    /// order rewrites the slot (`gx-blob::canon`).
    pub const ONCE_TAKEN: u16 = 0x7E10;
    /// First of eight ids, one for each use of an activated ability this turn,
    /// "activate no more than N times each turn" (CR 602.5b): `ACT_COUNT + k`
    /// valued with the routine id says use `k` happened. The owner is the
    /// source's `ObjRef`, so a new object has none (CR 400.7), one row for each
    /// (owner, id, value) (`LINK_BY_VALUE`). Per-turn.
    pub const ACT_COUNT: u16 = 0x7E20;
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

    /// Id on a card in exile its controller may play for a time (CR 601.2, 305.1,
    /// 611.2a), holding the seat, the window and the turn it opened in
    /// (`control::cast::origin::exile_permit`): the `IMPULSE_EXILE` op writes
    /// it, the cast and land listings read it and the turn sweep ends or
    /// promotes it. An object-lifetime mark: the owner is the card's `ObjRef`,
    /// so CR 400.7 ends it when the card leaves exile. M1P-1's.
    pub const EXILE_PERMIT: u16 = 0x7F58;
    /// Id on a card in exile its player may play for as long as it stays there
    /// (CR 611.2a, 400.7), holding the seat (3 bits), "cast only" (bit 3) and
    /// "mana of any type" (bit 4; CR 609.4b); bits 5 to 7 are for a condition,
    /// and no window is kept: `EXILE_PERMIT` has no bit left for these.
    /// `IMPULSE_EXILE` with window 3 writes it
    /// (`control::cast::origin::exile_permit`); an object-lifetime mark, so
    /// CR 400.7 ends it when the card leaves exile and the turn sweep frees
    /// the row. M1P-1b's.
    pub const EXILE_HELD: u16 = 0x7F6F;
    /// Id on the source of a modal trigger that remembers its chosen modes
    /// this game, holding the mode bits chosen (CR 700.2b, 603.3c): an
    /// object-lifetime mark, so CR 400.7 ends it with the object. M1P-12b's.
    pub const MODES_GAME: u16 = 0x7F59;
    /// The same for a modal trigger that remembers them this turn only.
    /// Per-turn. M1P-12b's.
    pub const MODES_TURN: u16 = 0x7E06;
    /// How many times this object was declared as an attacker this turn,
    /// saturating at `u16::MAX` (CR 603.2, 508.1, 508.4, 514.2, 400.7).
    /// Put-attacking entries and reselects do not increment it. Per-turn:
    /// freed when the next turn begins.
    pub const ATTACKS_TURN: u16 = 0x7E07;
    /// Id on an entering permanent with riot holding the index its
    /// controller chose as it entered: 0 the additional +1/+1 counter, 1
    /// haste (CR 702.136a). An object-lifetime mark: the haste it carries
    /// (`gx_view::ce::riot`) lasts as long as the permanent (CR 400.7).
    pub const RIOT: u16 = 0x7F5C;
    /// Id on a reveal land (CR 701.20a, 118.12) holding the index its
    /// controller chose as it entered: 0 reveal a card from hand, 1 enter
    /// tapped. Asked only when a card can be revealed. An object-lifetime mark.
    pub const REVEAL: u16 = 0x7F66;
    /// Id on an entering permanent with unleash holding the index its
    /// controller chose as it entered: 0 the additional +1/+1 counter, 1 none
    /// (CR 702.98a). Kept either way: it records that the permanent has the
    /// restriction ("can't block as long as it has a +1/+1 counter"), which
    /// `control::combat::block` reads. An object-lifetime mark (CR 400.7).
    pub const UNLEASH: u16 = 0x7F67;
    /// Id on a card a discard exiled by its own madness (CR 702.35a): the
    /// batch's `LinkSet` of it pends the madness trigger
    /// (`trigger::madness`). An object-lifetime mark, so CR 400.7 ends it
    /// when the card leaves exile. Rules sub-orch run 27's.
    pub const MADNESS: u16 = 0x7F5E;
    /// Id on a permanent its controller cast as a creature spell by suspend
    /// (CR 702.62a): value 1 while it has haste. Staged with the entering
    /// move; a control change sets it to 0 ("until you lose control of the
    /// spell or the permanent it becomes"). An object-lifetime mark.
    pub const SUSPEND_HASTE: u16 = 0x7F5F;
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
    /// Id on a spell paid with rider mana whose creature filter it passed
    /// (CR 106.6, 601.2h): bit 0 for haste until end of turn, bit 1 for
    /// indefinite haste while on the battlefield. Read as the permanent enters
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

    /// Every link id, with the name the registry test prints.
    pub const ALL: &[(u16, &str)] = &[
        (PREPARED_COPY, "PREPARED_COPY"),
        (MANA_WHEN_SPENT, "MANA_WHEN_SPENT"),
        (ENTRY_COPY, "ENTRY_COPY"),
        (ACT_ONCE_GRANT, "ACT_ONCE_GRANT"),
        (DEVOUR, "DEVOUR"),
        (AMPLIFY, "AMPLIFY"),
        (TRIBUTE, "TRIBUTE"),
        (EXERT, "EXERT"),
        (UNEARTHED, "UNEARTHED (retired)"),
        (ECHO, "ECHO (retired)"),
        (CHOSEN_TYPE, "CHOSEN_TYPE"),
        (CHOSEN_COLOUR, "CHOSEN_COLOUR"),
        (CHOSEN_WORD, "CHOSEN_WORD"),
        (CHOSEN_SIZE, "CHOSEN_SIZE"),
        (RING_LEVEL, "RING_LEVEL (retired)"),
        (DAMAGE_SEAT, "DAMAGE_SEAT"),
        (CAST_THIS_TURN, "CAST_THIS_TURN"),
        (READ_AHEAD, "READ_AHEAD"),
        (EXILE_PERMIT, "EXILE_PERMIT"),
        (EXILE_HELD, "EXILE_HELD"),
        (PERMIT_TYPES, "PERMIT_TYPES"),
        (TURN_RULE, "TURN_RULE"),
        (ONCE_TAKEN, "ONCE_TAKEN_0"),
        (ONCE_TAKEN + 1, "ONCE_TAKEN_1"),
        (ONCE_TAKEN + 2, "ONCE_TAKEN_2"),
        (ONCE_TAKEN + 3, "ONCE_TAKEN_3"),
        (ONCE_TAKEN + 4, "ONCE_TAKEN_4"),
        (ONCE_TAKEN + 5, "ONCE_TAKEN_5"),
        (ONCE_TAKEN + 6, "ONCE_TAKEN_6"),
        (ONCE_TAKEN + 7, "ONCE_TAKEN_7"),
        (ACT_COUNT, "ACT_COUNT_0"),
        (ACT_COUNT + 1, "ACT_COUNT_1"),
        (ACT_COUNT + 2, "ACT_COUNT_2"),
        (ACT_COUNT + 3, "ACT_COUNT_3"),
        (ACT_COUNT + 4, "ACT_COUNT_4"),
        (ACT_COUNT + 5, "ACT_COUNT_5"),
        (ACT_COUNT + 6, "ACT_COUNT_6"),
        (ACT_COUNT + 7, "ACT_COUNT_7"),
        (ATTACKED_SEATS, "ATTACKED_SEATS"),
        (EXERT_ATTACK, "EXERT_ATTACK"),
        (MODES_GAME, "MODES_GAME"),
        (MODES_TURN, "MODES_TURN"),
        (ATTACKS_TURN, "ATTACKS_TURN"),
        (RIOT, "RIOT"),
        (REVEAL, "REVEAL"),
        (UNLEASH, "UNLEASH"),
        (MADNESS, "MADNESS"),
        (SUSPEND_HASTE, "SUSPEND_HASTE"),
        (FORETOLD, "FORETOLD"),
        (PLOTTED, "PLOTTED"),
        (ALT_HASTE, "ALT_HASTE"),
        (ACT_ONCE, "ACT_ONCE"),
        (MANA_RIDER, "MANA_RIDER"),
        (HELD, "HELD"),
        (SPENT_WU, "SPENT_WU"),
        (SPENT_BR, "SPENT_BR"),
        (SPENT_GC, "SPENT_GC"),
        (SPENT_SNOW, "SPENT_SNOW"),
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
        (ONCE_TAKEN, ONCE_TAKEN + ONCE_TAKEN_N as u16 - 1),
    ];

    /// Every named link id in [`ALL`] whose `value` is not an object tag
    /// (seat masks, choice indices, counters, modes, permits, delayed row
    /// indices, activation limits). `tests/marks_registry.rs` requires every
    /// id in [`ALL`] to be classified here or in [`TAG_VALUED`].
    pub const NON_TAG_VALUED: &[u16] = &[
        EXERT,
        ACT_COUNT,
        ACT_COUNT + 1,
        ACT_COUNT + 2,
        ACT_COUNT + 3,
        ACT_COUNT + 4,
        ACT_COUNT + 5,
        ACT_COUNT + 6,
        ACT_COUNT + 7,
        MANA_WHEN_SPENT,
        ENTRY_COPY,
        DEVOUR,
        AMPLIFY,
        TRIBUTE,
        UNEARTHED,
        ECHO,
        CHOSEN_TYPE,
        CHOSEN_COLOUR,
        CHOSEN_WORD,
        CHOSEN_SIZE,
        RING_LEVEL,
        DAMAGE_SEAT,
        CAST_THIS_TURN,
        READ_AHEAD,
        EXILE_PERMIT,
        EXILE_HELD,
        PERMIT_TYPES,
        TURN_RULE,
        ATTACKED_SEATS,
        EXERT_ATTACK,
        MODES_GAME,
        MODES_TURN,
        ATTACKS_TURN,
        RIOT,
        REVEAL,
        UNLEASH,
        MADNESS,
        SUSPEND_HASTE,
        FORETOLD,
        PLOTTED,
        ALT_HASTE,
        ACT_ONCE,
        ACT_ONCE_GRANT,
        MANA_RIDER,
        HELD,
        // Mana counts spent to cast the object (`mana::spent`).
        SPENT_WU,
        SPENT_BR,
        SPENT_GC,
        SPENT_SNOW,
        WARPED,
        LOYALTY,
    ];

    /// Whether a link row with id `id` holds a timestamp in the low 13 bits of
    /// `value` (`gx-blob::canon` mirrors this, pinned by `blob_link_tag`).
    #[inline]
    pub const fn is_ts_valued(id: u16) -> bool {
        id == ACT_ONCE_GRANT
    }

    /// Whether `id` is a per-turn mark, freed when any turn begins.
    #[inline]
    pub const fn is_per_turn(id: u16) -> bool {
        id >= PER_TURN.0 && id <= PER_TURN.1
    }

    /// Whether a link row with id `id` stores a 16-bit object tag in `value`
    /// (`crate::trigger::link::tag`).
    #[inline]
    pub const fn is_tag_valued(id: u16) -> bool {
        let mut s = TAG_VALUED;
        while let Some((&(lo, hi), rest)) = s.split_first() {
            if id >= lo && id <= hi {
                return true;
            }
            s = rest;
        }
        false
    }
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
    /// Decayed's attack trigger (CR 702.147a): `stack_source` is the attacker;
    /// resolving it makes the delayed end-of-combat sacrifice.
    pub const DECAYED_ATTACK: u16 = 0x7F43;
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
    /// The rebound trigger (CR 702.88a): at the beginning of its controller's
    /// next upkeep, they may cast the exiled card without paying its mana cost.
    pub const REBOUND: u16 = 0x7F42;
    /// Dash's end-step return (CR 702.109a): the permanent the delayed record
    /// names returns to its owner's hand.
    pub const DASH_RETURN: u16 = 0x7F3A;
    /// Blitz's end-step sacrifice (CR 702.152a): the permanent the delayed
    /// record names is sacrificed.
    pub const BLITZ_SAC: u16 = 0x7F3B;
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
        (DECAYED_ATTACK, DECAYED_ATTACK, "DECAYED_ATTACK"),
        (UNEARTH_EXILE, UNEARTH_EXILE, "UNEARTH_EXILE"),
        (RAD_MILL, RAD_MILL, "RAD_MILL"),
        (UNTIL_RETURN, UNTIL_RETURN, "UNTIL_RETURN"),
        (MYRIAD_EXILE, MYRIAD_EXILE, "MYRIAD_EXILE"),
        (ENCORE_SAC, ENCORE_SAC, "ENCORE_SAC"),
        (SIEGE_DEFEAT, SIEGE_DEFEAT, "SIEGE_DEFEAT"),
        (MADNESS, MADNESS, "MADNESS"),
        (REBOUND, REBOUND, "REBOUND"),
        (DASH_RETURN, DASH_RETURN, "DASH_RETURN"),
        (BLITZ_SAC, BLITZ_SAC, "BLITZ_SAC"),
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
        (ROUTINE, ROUTINE, "ROUTINE"),
    ];

    /// The first and last id the region above the reserved keyword codes holds.
    pub const REGION: (u16, u16) = (0x7E00, 0x7FFF);
}

/// The seat mask `source` dealt combat damage to this turn (CR 510.2, 120.3a;
/// D-M1S-1), read from its [`link::DAMAGE_SEAT`] run. Zero when it dealt none
/// or has no such row — every game before the record existed, and any game
/// whose turn has swept it. One pass over the pool's used rows, no allocation;
/// a game with no live link row pays a bitmap word test only.
#[inline]
pub fn damage_seats<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    for i in used_rows(r.links_free, r.links.len()) {
        if let Some(rec) = r.links.get(i)
            && rec.owner == source
            && rec.link == link::DAMAGE_SEAT
        {
            return rec.value;
        }
    }
    0
}

/// Whether `seat` was declared as a player against by an attacker of the step
/// whose turn plan `step_no` is `step` (any step for `None`; CR 508.1, 508.6), from the rows of
/// [`link::ATTACKED_SEATS`]: matched by id and value, never by owner, so an
/// attacker that has left the battlefield still counts. One bitmap test when
/// the pool holds no row.
pub fn attacked_in_step<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    seat: u8,
    step: Option<u8>,
) -> bool {
    let r = g.regions();
    if seat > 7 || crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| {
            rec.link == link::ATTACKED_SEATS
                && step.is_none_or(|t| rec.value >> 8 == u16::from(t))
                && rec.value & (1 << seat) != 0
        })
}

/// The rules a resolving effect gave a seat until end of turn (CR 611.2a), the
/// rows of [`link::TURN_RULE`].
pub mod turn_rule {
    use super::{link, used_rows};

    /// Bit 15 of a row's value: the rule lasts until its seat's next turn begins
    /// (CR 611.2a, 500.1), so the per-turn sweep spares the row and the seat's
    /// turn beginning ends it ([`ends_at_turn_start`]).
    pub const UNTIL_TURN: u16 = 0x8000;

    /// The value of a row: the seat in bits 0 to 2, the rule's kind
    /// (`gx_prog::player_rule::kind`) in bits 3 to 6, its number in bits 7 to 14.
    pub const fn pack(seat: u8, kind: u8, n: u8) -> u16 {
        (seat as u16 & 7) | (kind as u16 & 15) << 3 | (n as u16) << 7
    }

    /// Whether `rec` is a rule row that lasts until its seat's next turn.
    pub const fn lasts(rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord) -> bool {
        rec.link == super::link::TURN_RULE && rec.value & UNTIL_TURN != 0
    }

    /// Whether `rec` is a rule row of `seat` that lasts until its next turn:
    /// the row that ends as that seat's turn begins (CR 611.2a, 500.1).
    pub const fn ends_at_turn_start(
        rec: &gx_state::store::d05_cast_resolve::LinkedAbilityRecord,
        seat: u8,
    ) -> bool {
        lasts(rec) && (rec.value & 7) as u8 == seat
    }

    /// The sum of the numbers of `seat`'s rows of `kind` (zero when it has none;
    /// a rule with no number counts one), from one pass over the used rows or
    /// one bitmap test when the pool holds no row at all.
    pub fn sum<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, seat: u8, kind: u8) -> u16 {
        let r = g.regions();
        if crate::control::step::none_used(r.links_free, r.links.len()) {
            return 0;
        }
        let want = pack(seat, kind, 0) & 0x7F;
        let rows = used_rows(r.links_free, r.links.len())
            .filter_map(|i| r.links.get(i))
            .filter(|rec| rec.link == link::TURN_RULE && rec.value & 0x7F == want)
            .map(|rec| ((rec.value >> 7) & 0xFF).max(1));
        // Wrong on purpose under a mutant: two grants count as the larger one.
        if gx_state::mutant::on("turn-rule-counts-once") {
            return rows.max().unwrap_or(0);
        }
        rows.sum()
    }
}

/// The link id holding the modes a modal trigger with mode memory `hist`
/// (`gx_prog::spell::mode_history`) has chosen for its source, `None` for a
/// trigger with no memory (CR 700.2b, 603.3c).
pub const fn modes_link(hist: u8) -> Option<u16> {
    use gx_prog::spell::mode_history as h;
    match hist {
        h::THIS_TURN => Some(link::MODES_TURN),
        h::THIS_GAME => Some(link::MODES_GAME),
        _ => None,
    }
}

/// Whether the action "you may do it, but only once each turn" of the ability
/// at index `idx` of the face of `source` was taken this turn (CR 603.2h): a
/// live row of `ONCE_TAKEN + idx` holding the tag of `source`. The owner is not
/// asked (it was the ability on the stack, long gone), so a source that left and
/// came back is another object with no row (CR 400.7). One bitmap test when the
/// pool holds no row at all, else one pass over the used rows.
pub fn once_taken<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32, idx: u8) -> bool {
    if idx >= link::ONCE_TAKEN_N {
        return false;
    }
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    let (id, want) = (
        link::ONCE_TAKEN + u16::from(idx),
        crate::trigger::link::tag(source),
    );
    // Wrong on purpose under a mutant: every copy of the card shares one limit.
    let any = gx_state::mutant::on("do-once-shared-by-copies");
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .any(|rec| rec.link == id && (any || rec.value == want))
}

/// The value of `source`'s live link row `id`, zero when it has none (one
/// pass over the pool's used rows; one bitmap test when the pool is empty).
pub fn link_value<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, source: u32, id: u16) -> u16 {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    used_rows(r.links_free, r.links.len())
        .filter_map(|i| r.links.get(i))
        .find(|rec| rec.owner == source && rec.link == id)
        .map_or(0, |rec| rec.value)
}

/// Whether any live link row carries `id` (one bitmap test when the pool holds
/// no row at all, else one pass over the used rows).
pub fn any_mark<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, id: u16) -> bool {
    let r = g.regions();
    if crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    used_rows(r.links_free, r.links.len()).any(|i| r.links.get(i).is_some_and(|rec| rec.link == id))
}

/// The rows of a pool free mask that are in use, lowest first (05, 01: a pool
/// finder walks the used rows, never every row). `rows` is the pool's row
/// count; a mask that stops short of it leaves the rest unused.
#[inline]
pub fn used_rows(free: &[u32], rows: usize) -> impl Iterator<Item = usize> + '_ {
    let words = rows.div_ceil(32).min(free.len());
    let mut rest = free.get(..words).unwrap_or(&[]);
    // `live` is the used rows left of the word that starts at row `at - 32`.
    let (mut live, mut at) = (0u32, 0usize);
    core::iter::from_fn(move || {
        while live == 0 {
            let (&w, tail) = rest.split_first()?;
            (live, rest) = (!w, tail);
            at += 32;
        }
        let i = at - 32 + live.trailing_zeros() as usize;
        live &= live - 1;
        // The last word may name rows past the pool's count.
        (i < rows).then_some(i)
    })
}
