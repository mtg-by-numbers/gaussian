//! `gx-prog::repl`: the one code table of replacement and prevention entries
//! (CR 614.1, 615.1, 616.1), shared by `gx-view` and `gx-compile`.
//!
//! Design: [07-replacement.md](../../../docs/hld/07-replacement.md) ("Data");
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Every replacement class, flag bit, qualifier id, affected/source filter code,
//! program/player filter code, routine form and routine sub-code lives here once.
//! Event kinds (`gx_state::event::EventKind`) and zone-move class bits
//! (`gx_state::zone::ZoneClass`) stay in `gx-state` because `gx-prog` has no
//! `gx-state` edge (D3).

/// CR 616.1 replacement classes, the entry's 3-bit `class` (07 "Decisions").
pub mod class {
    /// "Can't" effects: they win over every replacement (CR 614.17c).
    pub const CANT: u8 = 0;
    /// Control of an entering object (CR 616.1b).
    pub const CONTROL: u8 = 1;
    /// Copy effects on an entering object (CR 616.1c).
    pub const COPY: u8 = 2;
    /// Back face up on entering (CR 616.1d).
    pub const BACK_FACE: u8 = 3;
    /// Every other replacement and prevention effect (CR 616.1e).
    pub const OTHER: u8 = 4;
}

/// The entry's 5-bit `flags` (07-repl-entry.toml).
pub mod flags {
    /// The affected player or controller may decline it.
    pub const OPTIONAL: u8 = 1;
    /// A prevention effect (CR 615).
    pub const PREVENTION: u8 = 2;
    /// Ends after one use (CR 615.8).
    pub const ONCE: u8 = 4;
    /// Sourced by the rules, not an object.
    pub const RULES: u8 = 8;
    /// An ETB replacement of the entering object itself (CR 614.12).
    pub const ETB: u8 = 16;
}

/// Qualifier ids (07 "Algorithms": `qual_test`): an entry's `qualifier` byte
/// is 0 for "any" or an id naming a cause, zone, or kind-specific test.
pub mod qual {
    /// No qualifier: every event of the bucket.
    pub const ANY: u8 = 0;
    /// "Would be destroyed" (CR 701.8): cause `Destroy`, any zones.
    pub const DESTROYED: u8 = 1;
    /// Cause `Create` only: a token creation (CR 111.1).
    pub const CREATED: u8 = 2;
    /// Every cause but `Create`.
    pub const NOT_CREATED: u8 = 3;
    /// `SeatLeaves` with cause `LOSE` only: "can't lose the game" does not stop
    /// a concession (CR 104.3a, 104.3b).
    pub const LOST: u8 = 4;
    /// Combat damage only (CR 510.2, 120.4): a `DamageDealt` row whose
    /// `flags` bit 0 is set.
    pub const COMBAT: u8 = 5;
    /// "Would win the game" (CR 104.2b, 101.2): a `GameOver` row.
    pub const WON: u8 = 6;
    /// Noncombat damage only (CR 120.2): a `DamageDealt` row whose combat
    /// flag is clear.
    pub const NONCOMBAT: u8 = 7;
    /// Cause `Discard` only, any zones: "if a player would discard this card"
    /// (CR 701.9a, 702.35a).
    pub const DISCARDED: u8 = 8;
    /// A spell's move to a graveyard as it resolves (CR 608.2n, 702.88a).
    pub const RESOLVED: u8 = 9;
    /// A die roll on `EventKind::Chance` (CR 706.2a, 706.2b).
    pub const DIE: u8 = 10;
    /// A coin flip on `EventKind::Chance` (CR 705.3).
    pub const COIN: u8 = 11;
    /// A seat getting energy (CR 107.14, 122.1): an `AddCounters` row of the
    /// seat energy counter.
    pub const ENERGY: u8 = 12;
    /// A move from a graveyard, any cause (CR 614.17d).
    pub const FROM_GRAVEYARD: u8 = 13;
    /// A move from a library, any cause (CR 614.17d).
    pub const FROM_LIBRARY: u8 = 14;
    /// Counters put on a permanent or player (CR 122.6): the routine argument
    /// packs the counter kind and a small number ([`super::put_counters`]).
    pub const PUT_COUNTERS: u8 = 15;
    /// Base qualifier id for a `StepBegin` step skip (CR 614.10):
    /// `STEP_BASE + step_id` (`0..=11`).
    pub const STEP_BASE: u8 = 16;
    /// Highest step qualifier id (`STEP_BASE + 11`, Cleanup).
    pub const STEP_LAST: u8 = STEP_BASE + 11;
    /// A draw that is not the first of its player in that player's own draw step (CR 121.1, 504.1).
    pub const LATER_DRAW: u8 = STEP_LAST + 1;
    /// A move to the battlefield of an object that wasn't cast (CR 601.2): from another zone than the
    /// stack, as a new token, or as the copy of a spell (CR 707.10).
    pub const UNCAST: u8 = LATER_DRAW + 1;
    /// [`UNCAST`] of a card: no token, nor the copy of a spell, which becomes one (CR 608.3f).
    pub const UNCAST_CARD: u8 = UNCAST + 1;
    /// A `Designate` of a permanent as suspected (CR 701.60a), no other designation.
    pub const SUSPECTED: u8 = UNCAST_CARD + 1;
    /// A draw of a player who has drawn a card this turn, in any step (CR 121.2b).
    pub const DRAWN_BEFORE: u8 = SUSPECTED + 1;
    /// A mill: a player's rows of one batch are one event, asked at the first of them (CR 701.17a, 614.5).
    pub const MILLED: u8 = DRAWN_BEFORE + 1;
    /// The start of an extra turn (CR 500.7, 614.10).
    pub const EXTRA_TURN: u8 = MILLED + 1;
    /// [`PUT_COUNTERS`] of an effect only: no cost, turn-based action or damage puts them (CR 614.16).
    pub const PUT_BY_EFFECT: u8 = EXTRA_TURN + 1;
    /// Cause `Sacrifice` only (CR 701.21a), any zones.
    pub const SACRIFICED: u8 = PUT_BY_EFFECT + 1;
    /// Cause `Exile` only (CR 701.13a), any zones.
    pub const EXILED: u8 = SACRIFICED + 1;
    /// A permanent would explore (CR 701.44a).
    pub const EXPLORES: u8 = 38;
    /// A permanent would connive (CR 701.50a).
    pub const CONNIVES: u8 = 39;
    /// A player would scry at least one card (CR 701.22a).
    pub const SCRIES: u8 = 40;
    /// [`CREATED`], of the first tokens the player creates in the turn (CR 614.1a, 111.2).
    pub const CREATED_FIRST: u8 = 41;
    /// A move from exile, or of a spell that was cast from exile, any cause (CR 400.7, 601.2a).
    pub const FROM_EXILE: u8 = 42;
    /// Any move but the discard that pays for the card's own cycling (CR 702.29a).
    pub const UNCYCLED: u8 = 43;
    /// A player is about to draw: once for all the cards of one instruction, before each draw (CR 121.2a, 616.1g).
    pub const DRAWS: u8 = 44;
}

/// Entry routines: `form << 12 | arg` (4-bit form, 12-bit argument).
pub mod routine {
    /// No rewrite (an entry with no routine never applies).
    pub const NONE: u8 = 0;
    /// A [`NONE`] argument: the damage can't be prevented (CR 615.12), a [`class::CANT`](super::class::CANT)
    /// entry that says so of the event and leaves it as it is.
    pub const NOT_PREVENTED: u16 = 1;
    /// Drop the event: a skip or a "can't" (CR 614.10, 614.17).
    pub const DROP: u8 = 1;
    /// Prevent `arg` of the amount, `0xFFF` = all (CR 615.1).
    pub const PREVENT: u8 = 2;
    /// Multiply the amount by `arg` (modified event, CR 614.1a).
    pub const MULTIPLY: u8 = 3;
    /// Add `arg` to the amount (modified event).
    pub const ADD: u8 = 4;
    /// Send a `ZoneMove` to zone code `arg` instead (CR 614.1a).
    pub const REDIRECT: u8 = 5;
    /// Instead, `arg` copies of the event (CR 614.1a, "instead" form).
    pub const REPEAT: u8 = 6;
    /// Instead, the affected seat gains `arg` life ("instead" form), or a
    /// draw/life sub-code in [`super::drawn`] / [`super::less`].
    pub const GAIN_INSTEAD: u8 = 7;
    /// A shield row's use: prevent up to the row's remaining amount and
    /// stage a `ShieldUse` with the amount used (CR 615.7; 07 "Shields").
    pub const SHIELD: u8 = 8;
    /// A regeneration shield row's use: replace destruction (`ZoneMove`
    /// cause `Destroy`) with `Tap`, `ClearDamage`, `RemoveFromCombat` and
    /// `ShieldUse` (CR 614.8, 701.19; 07 "Shields").
    pub const REGENERATE: u8 = 9;
    /// Send a battlefield-to-graveyard `ZoneMove` to exile instead, and stage
    /// the creation of the rider token under the source's controller
    /// (CR 614.1a, 614.6, 111.1). `arg` is the rider index (plus [`super::reflex::REFLEX`]), or a body row
    /// that is done in its place ([`super::body::MOVED`]).
    pub const EXILE_RIDER: u8 = 10;
    /// Remove one counter of kind `arg` from the affected object instead of the
    /// event (CR 122.1c shield counter).
    pub const COUNTER_INSTEAD: u8 = 11;
    /// Zone-replacement rewrites by `arg` (CR 614.1a, 614.1c, 401.3, 701.24):
    /// [`SHUFFLED`], [`REVEALED_SHUFFLED`], [`TAPPED`], [`UNTAPPED`], or [`DREDGE`].
    pub const ZONE_REPL: u8 = 12;
    /// A discard of a card with madness (CR 702.35a) or rebound (with
    /// [`super::rebound::ARG`]): move goes to exile and marks the card.
    pub const MADNESS: u8 = 13;
    /// A [`SHIELD`] whose prevention carries a rider (CR 615.5): life gain
    /// (`arg` 0) or exile top ([`super::permanent::EXILE_TOP`]).
    pub const SHIELD_GAIN: u8 = 14;
    /// Umbra armor (CR 702.89a, 614.1a) at `arg` 0; `arg` 1..=6 are damage
    /// redirects ([`super::permanent`], CR 614.9).
    pub const UMBRA_ARMOR: u8 = 15;

    /// "All" for [`PREVENT`].
    pub const ALL: u16 = 0xFFF;
    /// A [`PREVENT`] of all damage that also removes one +1/+1 counter (CR 615.5).
    pub const ALL_REMOVE_COUNTER: u16 = 0xFFE;
    /// A [`PREVENT`] of all damage that also puts a +1/+1 counter for each 1 damage prevented (CR
    /// 615.5): none for damage that can't be prevented.
    pub const ALL_PUT_COUNTERS: u16 = 0xFFD;
    /// A [`PREVENT`] of all damage that also puts "that many" +1/+1 counters, whatever is prevented
    /// of it ([`that_many`]).
    pub const ALL_PUT_THAT_MANY: u16 = 0xFF8;
    /// A [`PREVENT`] of half the damage, rounded up (CR 615.1).
    pub const HALF_UP: u16 = 0xFFC;
    /// A [`PREVENT`] of half the damage, rounded down (CR 615.1).
    pub const HALF_DOWN: u16 = 0xFF7;
    /// A [`PREVENT`] of all but `n` of the damage: `ALL_BUT | n`, `n` in `1..=0xFF` (CR 615.1).
    pub const ALL_BUT: u16 = 0x100;
    /// The number routine id `id` leaves when it is a [`PREVENT`] of [`ALL_BUT`] so many.
    #[must_use]
    pub const fn all_but(id: u16) -> Option<u16> {
        let a = arg(id);
        if form(id) == PREVENT && a & !0xFF == ALL_BUT {
            Some(a & 0xFF)
        } else {
            None
        }
    }
    /// A [`PREVENT`] of all damage whose controller then gains that much life (CR 615.5).
    pub const ALL_GAIN_LIFE: u16 = 0xFFB;
    /// A [`PREVENT`] of all damage whose controller then exiles that many top cards.
    pub const ALL_EXILE_TOP: u16 = 0xFFA;
    /// A [`PREVENT`] of all damage that also removes one +1/+1 counter per damage (CR 615.5).
    pub const ALL_REMOVE_THAT_MANY: u16 = 0xFF9;
    /// A [`PREVENT`] of all damage whose controller then mills `n` times that many
    /// cards: `ALL_MILL + n`, `n` in `1..=9` (CR 701.17a).
    pub const ALL_MILL: u16 = 0xFE0;
    /// A [`PREVENT`] of all damage after which each opponent of the controller
    /// mills `n` times that many cards: `OPP_MILL + n`, `n` in `1..=9`.
    pub const OPP_MILL: u16 = 0xFD0;
    /// A [`PREVENT`] of all damage after which the controller creates that many
    /// of rider token face `i`: `TOKENS + i`, `TOKENS + i < TOKENS_END` (`i < 0x80`).
    pub const TOKENS: u16 = 0xF00;
    /// Exclusive upper bound of the [`TOKENS`] rider range.
    pub const TOKENS_END: u16 = 0xF80;

    /// Whether what follows prevention `id` counts the damage there was ("that many"), and so is
    /// done for damage that can't be prevented too (CR 615.12). The others count the damage
    /// "prevented this way", which is then none.
    #[must_use]
    pub const fn that_many(id: u16) -> bool {
        let a = arg(id);
        form(id) == PREVENT
            && (matches!(a, ALL_PUT_THAT_MANY | ALL_REMOVE_THAT_MANY | ALL_EXILE_TOP)
                || (a > ALL_MILL && a <= ALL_MILL + 9)
                || (a > OPP_MILL && a < OPP_MILL + 10))
    }

    /// [`ZONE_REPL`] argument: to the owner's library, then shuffle (CR 401.3, 701.24).
    pub const SHUFFLED: u16 = 0;
    /// [`ZONE_REPL`] argument: reveal first, then to the owner's library and shuffle (CR 701.20a).
    pub const REVEALED_SHUFFLED: u16 = 1;
    /// [`ZONE_REPL`] argument: the entering object enters tapped (CR 614.1d).
    pub const TAPPED: u16 = 2;
    /// [`ZONE_REPL`] argument: the entering object enters untapped (CR 614.1c, 614.12).
    pub const UNTAPPED: u16 = 3;
    /// [`ZONE_REPL`] argument: the spell goes to its owner's hand instead of the graveyard as it
    /// resolves (CR 702.27a, buyback): a zone replacement of the spell's own move. The object is on
    /// the stack, where no cost takes it, so nothing is left for a cost to find.
    pub const SPELL_TO_HAND: u16 = 4;
    /// `arg` of [`ZONE_REPL`]: the entering permanent enters tapped and attacking (CR 508.4, 614.1d).
    pub const ATTACKING: u16 = 5;
    /// `arg` of [`ZONE_REPL`]: on top of the owner's library (CR 401.4, 614.1a).
    pub const LIBRARY_TOP: u16 = 6;
    /// `arg` of [`ZONE_REPL`]: on the bottom of the owner's library (CR 401.4, 614.1a).
    pub const LIBRARY_BOTTOM: u16 = 7;
    /// `arg` of [`ZONE_REPL`]: revealed, then [`LIBRARY_BOTTOM`] (CR 701.20a).
    pub const REVEALED_BOTTOM: u16 = 8;
    /// `arg` of [`ZONE_REPL`]: revealed, then [`LIBRARY_TOP`] (CR 701.20a).
    pub const REVEALED_TOP: u16 = 9;
    /// `arg` of [`ZONE_REPL`]: the spell that was cast as an Adventure goes into exile, on an adventure (CR 716.3d).
    pub const ON_ADVENTURE: u16 = 10;
    /// `arg` of [`ZONE_REPL`]: the entering permanent enters under the replacement's controller's control instead (CR 614.1c, 616.1b).
    pub const UNDER_YOU: u16 = 11;
    /// A [`ZONE_REPL`] argument flag for dredge (CR 702.52a): low byte is N.
    pub const DREDGE: u16 = 0x100;

    /// A [`ZONE_REPL`] argument flag: the entering object enters with more counters (CR 614.1c, 122.6),
    /// the kind in the low byte and their number, less 1, from bit [`MORE_SHIFT`].
    pub const ENTERS_WITH: u16 = 0x200;
    const MORE_SHIFT: u16 = 10;

    /// The routine id of "enters with `n` more counters of `kind`", 1 to 4 of them.
    #[must_use]
    pub const fn enters_with(kind: u8, n: u8) -> Option<u16> {
        if n < 1 || n > 4 {
            return None;
        }
        let more = (n as u16 - 1) << MORE_SHIFT;
        Some(code(ZONE_REPL, ENTERS_WITH | more | kind as u16))
    }

    /// The kind and number of counters of a [`ZONE_REPL`] id that says so ([`enters_with`]).
    #[must_use]
    pub const fn more_counters(id: u16) -> Option<(u8, u16)> {
        let a = arg(id);
        if form(id) == ZONE_REPL && a & (ENTERS_WITH | DREDGE) == ENTERS_WITH {
            Some((a as u8, (a >> MORE_SHIFT) + 1))
        } else {
            None
        }
    }

    /// The exec zone code of the battlefield (`gx-core::exec::zone_code::BATTLEFIELD`),
    /// for [`REDIRECT`] (asserted equal in `gx-core::replace::values`).
    pub const ZONE_BATTLEFIELD: u16 = 2;
    /// The exec zone code of the owner's hand (`gx-core::exec::zone_code::HAND`), for
    /// [`REDIRECT`] (asserted equal in `gx-core::replace::values`).
    pub const ZONE_HAND: u16 = 1;
    /// The exec zone code of exile (`gx-core::exec::zone_code::EXILE`), for
    /// [`REDIRECT`] (asserted equal in `gx-core::replace::values`).
    pub const ZONE_EXILE: u16 = 5;
    /// The exec zone code of the owner's junkyard (`gx-core::exec::zone_code::JUNKYARD`; CR 718.6a), for
    /// [`REDIRECT`] (asserted equal in `gx-core::replace::values`).
    pub const ZONE_JUNKYARD: u16 = 7;

    /// The bits of a [`REPEAT`] argument that make it a token rider: no copy
    /// count reaches them (a `u8`). The rest of the argument is the source
    /// card's rider index, as for [`EXILE_RIDER`].
    pub const TOKEN_MASK: u16 = 0xC00;
    /// A [`REPEAT`] argument that changes the creator/controller of an opponent's created token
    /// to the replacement's controller instead (CR 614.1a, 111.2, 616.1b).
    pub const TOKEN_UNDER_YOU: u16 = 0x400;
    /// A [`REPEAT`] argument that adds the rider token to a creation row
    /// ("plus an additional token", CR 614.1a).
    pub const TOKEN_PLUS: u16 = 0x800;
    /// A [`REPEAT`] argument that makes a creation row that token instead
    /// ("that many ... instead", CR 614.1a).
    pub const TOKEN_SWAP: u16 = 0xC00;
    /// With [`TOKEN_PLUS`]: the rider adds one token for each creation row the
    /// entry meets in the batch (`that many`, CR 614.1a), not one.
    pub const TOKEN_THAT_MANY: u16 = 0x200;
    /// The bits of a token rider's argument that are the rider index.
    pub const TOKEN_INDEX: u16 = 0x1FF;
    /// A [`TOKEN_SWAP`] index that is no face: a copy of the permanent the source is attached to (CR 707.2).
    pub const COPY_OF_HOST: u16 = 0x1FF;
    /// [`TOKEN_SWAP`] with [`TOKEN_THAT_MANY`]: "instead create one of each" of
    /// several faces, one replacement effect (CR 614.1a, 614.5). The low six bits
    /// are the first face's rider index, the three above them how many follow.
    pub const TOKEN_EACH: u16 = TOKEN_SWAP | TOKEN_THAT_MANY;
    /// The bits of a [`TOKEN_EACH`] argument above the first face's rider index.
    pub const EACH_MORE: u16 = 6;

    /// How a replacement routine acts on `DamageDealt` (CR 614.1, 614.9, 615.1, 616.1):
    /// one classification shared by dispatch, protection, and shield contests.
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum DamageKind {
        Amount,
        Shield,
        ShieldRider,
        Redirect,
        PreventRider,
    }

    /// Classifies routine `id` for `DamageDealt` handling.
    #[must_use]
    pub const fn damage_kind(id: u16) -> DamageKind {
        let a = arg(id);
        match form(id) {
            SHIELD => DamageKind::Shield,
            SHIELD_GAIN => DamageKind::ShieldRider,
            UMBRA_ARMOR if super::permanent::is_damage_to(id) => DamageKind::Redirect,
            COUNTER_INSTEAD => DamageKind::PreventRider,
            PREVENT
                if matches!(
                    a,
                    ALL_REMOVE_COUNTER
                        | ALL_PUT_COUNTERS
                        | ALL_PUT_THAT_MANY
                        | ALL_REMOVE_THAT_MANY
                        | ALL_GAIN_LIFE
                        | ALL_EXILE_TOP
                ) || (a > ALL_MILL && a <= ALL_MILL + 9)
                    || (a > OPP_MILL && a < OPP_MILL + 10)
                    || (a >= TOKENS && a < TOKENS_END)
                    || super::body::row(id).is_some() =>
            {
                DamageKind::PreventRider
            }
            _ => DamageKind::Amount,
        }
    }

    /// The rider index of the first face of routine id `id` and how many follow
    /// it, when it is a [`TOKEN_EACH`] rider.
    pub const fn each_faces(id: u16) -> Option<(u16, u16)> {
        let (at, low) = (arg(id) & TOKEN_INDEX, (1 << EACH_MORE) - 1);
        if is_token_rider(id) && arg(id) & TOKEN_EACH == TOKEN_EACH {
            Some((at & low, at >> EACH_MORE))
        } else {
            None
        }
    }
    /// Whether routine id `id` swaps in copies of the source's host ([`COPY_OF_HOST`]): it takes no face.
    pub const fn copies_host(id: u16) -> bool {
        form(id) == REPEAT && arg(id) == TOKEN_SWAP | COPY_OF_HOST
    }
    /// Whether routine id `id` is a [`REPEAT`] token rider.
    pub const fn is_token_rider(id: u16) -> bool {
        form(id) == REPEAT && arg(id) & TOKEN_PLUS != 0
    }
    /// Whether routine id `id` is a [`PREVENT`] that creates rider tokens.
    pub const fn is_token_prevent(id: u16) -> bool {
        let a = arg(id);
        form(id) == PREVENT && a >= TOKENS && a < TOKENS_END
    }
    /// The routine id of `form` with `arg` (12 bits).
    pub const fn code(form: u8, arg: u16) -> u16 {
        (form as u16) << 12 | (arg & 0xFFF)
    }
    /// The form of a routine id.
    pub const fn form(id: u16) -> u8 {
        (id >> 12) as u8
    }
    /// The argument of a routine id.
    pub const fn arg(id: u16) -> u16 {
        id & 0xFFF
    }
}

/// Affected and source fixed filter codes (`0..=30`); codes with bit 15 set
/// live in [`program`].
pub mod filter {
    /// Anything.
    pub const ANY: u16 = 0;
    /// The source object itself.
    pub const SELF: u16 = 1;
    /// The source's controller, the player alone (CR 615.1, 120.3); only an
    /// entering permanent's own counters read it as an object that player
    /// controls (CR 614.1c). See [`YOUR_OBJECT`].
    pub const YOU: u16 = 2;
    /// A player other than the source's controller, or their object.
    pub const OPPONENT: u16 = 3;
    /// A nontoken creature a player other than the source's controller
    /// controls (CR 111.1, 205.2, 109.4).
    pub const OPPONENT_NONTOKEN_CREATURE: u16 = 4;
    /// A creature that has none of the subtype the entry's routine names in
    /// its 12-bit argument (CR 205.3, 615.2): a created prevention's source
    /// clause for creatures not of a named subtype.
    pub const NON_SUBTYPE_CREATURE: u16 = 5;
    /// A creature on the battlefield the source's controller controls, as the
    /// affected object (CR 614.1a, 110.4).
    pub const CREATURE_YOU: u16 = 6;
    /// A creature on the battlefield the source's controller controls other
    /// than the source itself, as the affected object (CR 615.1a).
    pub const OTHER_CREATURE_YOU: u16 = 7;
    /// A creature, as a damage source, in whatever zone it is (CR 609.7c).
    pub const CREATURE: u16 = 8;
    // 9 is unused.
    /// A creature entering under a player other than the source's controller,
    /// read as it would exist on the battlefield (CR 614.1c, 614.12).
    pub const ENTERING_OPPONENT_CREATURE: u16 = 10;
    /// An instant or sorcery card that is not a token, in any zone (CR 108.2).
    pub const SPELL_CARD: u16 = 11;
    /// The source itself in whatever zone it is (CR 113.6). An entry with this
    /// affected filter is listed while its source is in any zone.
    pub const SELF_ANYWHERE: u16 = 12;
    // 13 is unused.
    /// White damage source, in any zone (CR 105.2, 609.7c); U/B/R/G follow in WUBRG order.
    pub const COLOUR_W: u16 = 14;
    /// A blue damage source.
    pub const COLOUR_U: u16 = 15;
    /// A black damage source.
    pub const COLOUR_B: u16 = 16;
    /// A red damage source.
    pub const COLOUR_R: u16 = 17;
    /// A green damage source.
    pub const COLOUR_G: u16 = 18;
    /// An artifact damage source, in any zone (CR 609.7c).
    pub const ARTIFACT: u16 = 19;
    /// Object the source is attached to (CR 301.5, 303.4): equipped/enchanted creature.
    pub const HOST: u16 = 20;
    /// A creature an opponent controls, token or not (CR 614.1a, 700.4).
    pub const OPPONENT_CREATURE: u16 = 21;
    /// An object the source's controller controls, never the player (CR 615.1, 109.4).
    pub const YOUR_OBJECT: u16 = 22;
    /// A nontoken creature card owned by an opponent (CR 614.1a, 614.6).
    pub const OPPONENT_OWNED_NONTOKEN_CREATURE: u16 = 23;
    /// Chosen damage source in `Shield::source`, fixed recipient (CR 615.6).
    pub const SHIELD_SOURCE: u16 = 24;
    /// Chosen damage source in `Shield::source`, any recipient (CR 615.6).
    pub const SHIELD_SOURCE_ANY: u16 = 25;
    // 26 and 27 are unused.
    /// Source's owner drawing while the source is in a graveyard (CR 702.52a).
    pub const GRAVEYARD_OWNER: u16 = 28;
    /// Static granting dredge to land cards in its controller's graveyard (CR 702.52a).
    pub const GRANT_GRAVEYARD_LAND: u16 = 29;
    /// Commander draw replacement: the `Draw` whose card is the source (CR 121.1, 903.9b).
    pub const DRAWN_SELF: u16 = 30;

    /// The code of a plain shield row's source filter `f`, without the source
    /// properties a chosen-source row keeps above it (CR 615.9;
    /// `crate::op::SHIELD_PROPS_SHIFT`). A program code is left whole.
    pub const fn shield_code(f: u16) -> u16 {
        if f & super::program::PROGRAM == 0 {
            f & 0xFF
        } else {
            f
        }
    }

    /// The WUBRG bit a colour source filter names, if `f` is one.
    pub const fn colour_bit(f: u16) -> Option<u8> {
        if f >= COLOUR_W && f <= COLOUR_G {
            Some(1 << (f - COLOUR_W))
        } else {
            None
        }
    }
}

/// Affected and source filter codes that name a compiled filter row, player
/// relation, union, or conditional replacement row (CR 614.1, 615.1).
pub mod program {
    /// Bit 15: the code names a compiled filter row, or a player relation.
    pub const PROGRAM: u16 = 0x8000;
    /// Bit 14, with [`PROGRAM`]: a player-only relation.
    pub const PLAYER_BIT: u16 = 0x4000;
    /// Base code of a damage or counter row whose recipients are objects and players in one
    /// effect ([`union_parts`]): one entry, so it applies once (CR 614.5).
    pub const UNION_BASE: u16 = 0xD000;
    /// Base code of a conditional replacement row (`Program::repl_cond`; CR 614.1, 615.1, 611.3a).
    pub const COND_BASE: u16 = 0xE000;
    /// The source's controller, as a player only (CR 109.5).
    pub const PLAYER_YOU: u16 = 0xC000;
    /// A player other than the source's controller, as a player only.
    pub const PLAYER_OPPONENT: u16 = 0xC001;
    /// Any player.
    pub const PLAYER_ANY: u16 = 0xC002;
    /// The source's controller, as a player only, while it is their turn (CR 102.1, 500.1).
    pub const PLAYER_YOU_ACTIVE: u16 = 0xC003;
    /// The source object itself, while it is its controller's turn (CR 102.1, 500.1).
    pub const SELF_ACTIVE: u16 = 0xC004;
    /// The player the source chose as it entered (CR 607.2d), as a player only; in a row that an effect made, the
    /// player that row keeps (CR 611.2c).
    pub const PLAYER_CHOSEN: u16 = 0xC005;
    /// The player the source is attached to now (CR 303.4b), as a player only.
    pub const PLAYER_ENCHANTED: u16 = 0xC006;

    /// Whether `f` is a program or player code.
    #[inline(always)]
    pub const fn is_program(f: u16) -> bool {
        f & PROGRAM != 0
    }

    /// The compiled filter row `f` names; `None` for a fixed code or a player relation.
    #[inline(always)]
    pub const fn row(f: u16) -> Option<u16> {
        if f & (PROGRAM | PLAYER_BIT) == PROGRAM {
            Some(f & !PROGRAM)
        } else {
            None
        }
    }

    /// The conditional replacement row `f` names (`Program::repl_cond`), else `None`.
    #[inline(always)]
    pub const fn cond_row(f: u16) -> Option<u16> {
        if f & COND_BASE == COND_BASE {
            Some(f & !COND_BASE)
        } else {
            None
        }
    }

    /// Whether `f` is a fixed relation under the player bit ([`PLAYER_YOU`] to [`PLAYER_ENCHANTED`]).
    #[inline(always)]
    pub const fn is_player(f: u16) -> bool {
        f & 0xF000 == PROGRAM | PLAYER_BIT
    }

    /// The player code and the object code of a union code: [`UNION_BASE`], the
    /// player relation's offset from [`PLAYER_YOU`] in bits 10 and 11, 3 for
    /// [`PLAYER_CHOSEN`] (no union is only for a turn), the object
    /// code in bits 0 to 9 (bit 9 set: a compiled filter row).
    #[inline]
    pub const fn union_parts(f: u16) -> Option<(u16, u16)> {
        if f & 0xF000 != UNION_BASE {
            return None;
        }
        let object = f & 0x1FF;
        let object = if f & 0x200 != 0 {
            PROGRAM | object
        } else {
            object
        };
        let player = match (f >> 10) & 3 {
            3 => PLAYER_CHOSEN,
            n => PLAYER_YOU + n,
        };
        Some((player, object))
    }
}

/// Routine arguments of a replacement that makes less of an event (CR 107.1a, 614.1a).
pub mod less {
    use super::routine;

    /// The bit of an argument whose number is taken away or divided by.
    pub const LESS: u16 = 0x100;
    /// The argument of a gain of life that becomes a loss of that much.
    pub const LOSE_THAT_MUCH: u16 = 0xFFF;

    /// What a damage row's routine `id` leaves of `n`; `None` when `id` is no such routine.
    #[must_use]
    pub const fn left(id: u16, n: u32) -> Option<u32> {
        let arg = routine::arg(id);
        if arg & LESS == 0 {
            return None;
        }
        let by = (arg & 0xFF) as u32;
        match routine::form(id) {
            routine::ADD => Some(n.saturating_sub(by)),
            routine::MULTIPLY => n.checked_div(by),
            _ => None,
        }
    }
}

/// Routine arguments of a `GAIN_INSTEAD` on a draw (CR 121.6, 614.11).
pub mod drawn {
    /// The player wins the game instead (CR 104.2b).
    pub const WIN: u16 = 0xFFE;
    /// The bit of cards drawn and life lost: the cards from bit 4, the life below it.
    pub const AND_LOSE: u16 = 0x800;

    /// The cards drawn and the life lost by argument `arg`, `None` for any other.
    #[must_use]
    pub const fn and_lose(arg: u16) -> Option<(u8, u8)> {
        if arg & AND_LOSE == 0 || arg >= WIN {
            return None;
        }
        Some(((arg >> 4 & 0x7F) as u8, (arg & 0xF) as u8))
    }
}

/// Packing of a counter-placement replacement's routine argument (CR 122.6, 614.1a).
pub mod put_counters {
    /// The number of an `ADD` that takes one away (CR 107.1b).
    pub const MINUS_ONE: u16 = 15;
    /// The number of a `MULTIPLY` that halves, rounded down (CR 107.1a).
    pub const HALF: u16 = 15;
    /// The largest plain number an argument holds.
    pub const MAX: u16 = 9;

    /// The routine argument of counter kind `kind` (0 for every kind) and number `n`.
    #[must_use]
    pub const fn arg(kind: u8, n: u16) -> u16 {
        (kind as u16) << 4 | (n & 0xF)
    }

    /// The counter kind of a routine argument, 0 for every kind.
    #[must_use]
    pub const fn kind(arg: u16) -> u8 {
        (arg >> 4) as u8
    }

    /// The number of a routine argument.
    #[must_use]
    pub const fn number(arg: u16) -> u16 {
        arg & 0xF
    }
}

pub mod body;

/// `EXILE_RIDER` argument bits for a reflexive rider (CR 603.12, 603.7a).
pub mod reflex {
    /// The argument bit: the token is a reflexive trigger's.
    pub const REFLEX: u16 = 0x800;
    /// The bits of the argument that are the rider index.
    pub const INDEX: u16 = 0x3FF;
}

/// Sub-codes of routine form [`routine::UMBRA_ARMOR`] and [`routine::SHIELD_GAIN`]
/// (CR 702.89a, 614.9, 615.5).
pub mod permanent {
    use super::routine;

    /// Damage redirected to the entry's source permanent (CR 614.9).
    pub const DAMAGE_TO_SOURCE: u16 = 1;
    /// Damage redirected to the entry's controller (CR 614.9).
    pub const DAMAGE_TO_CONTROLLER: u16 = 2;
    /// Damage redirected to the permanent the entry's source is attached to (CR 614.9).
    pub const DAMAGE_TO_HOST: u16 = 3;
    /// Damage redirected to the controller of the damage source (CR 614.9, 113.7a).
    pub const DAMAGE_TO_DEALER: u16 = 4;
    /// Damage redirected to the object or seat recorded in `Shield::source` (CR 614.9).
    pub const DAMAGE_TO_DEST: u16 = 5;
    /// Damage redirected to the object a body shield row keeps as its recipient (CR 614.9).
    pub const DAMAGE_TO_KEPT: u16 = 6;
    /// Damage redirected to the controller of the permanent the entry's source is attached to (CR
    /// 614.9).
    pub const DAMAGE_TO_HOST_CONTROLLER: u16 = 7;
    /// Argument of a `SHIELD_GAIN` that exiles top cards instead of gaining life (CR 615.5).
    pub const EXILE_TOP: u16 = 1;

    /// The routine id of a damage redirect with sub-code `sub`.
    pub const fn damage_to(sub: u16) -> u16 {
        routine::code(routine::UMBRA_ARMOR, sub)
    }

    /// Whether routine id `id` is a damage redirect (form 15, sub-code 1 to 7).
    pub const fn is_damage_to(id: u16) -> bool {
        routine::form(id) == routine::UMBRA_ARMOR
            && matches!(
                routine::arg(id),
                DAMAGE_TO_SOURCE..=DAMAGE_TO_HOST_CONTROLLER
            )
    }
}

/// Dredge sub-code helpers on [`routine::ZONE_REPL`] (CR 702.52a).
pub mod everywhere {
    use super::routine;

    /// Whether routine id `id` is a dredge `ZONE_REPL` rewrite (CR 702.52a).
    pub const fn is_dredge(id: u16) -> bool {
        routine::form(id) == routine::ZONE_REPL && routine::arg(id) & routine::DREDGE != 0
    }

    /// The dredge count N carried in a dredge routine id (`DREDGE | N`).
    pub const fn dredge_n(id: u16) -> usize {
        (routine::arg(id) & 0xFF) as usize
    }
}

/// Rebound [`routine::MADNESS`] argument (CR 702.88a, 608.2n).
pub mod rebound {
    /// The [`super::routine::MADNESS`] argument that makes the entry rebound's.
    pub const ARG: u16 = 1;
}
