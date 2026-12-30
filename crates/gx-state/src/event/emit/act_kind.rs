//! `gx-state::event::emit::act_kind`: action ids carried in `EventKind::Act`'s
//! `cause` byte (03 catalogue).

/// A player manifested dread (CR 701.62b).
pub const MANIFEST_DREAD: u8 = 1;
/// The Ring tempted a player (CR 701.54d).
pub const RING_TEMPTS: u8 = 2;
/// Every blocker is declared (CR 509.1, 509.3e, 509.3g): one `Act` per
/// live attacking row, `a` the attacker's `ObjRef`, `c` the number of
/// creatures blocking it, `seat` the active seat, and `flags` bit 0 set
/// when the row is marked blocked (CR 509.1h), so 508.3f's "isn't
/// blocked" reads `c` 0 with that bit clear.
pub const BLOCKERS_DECLARED: u8 = 3;
/// A permanent becomes the target of a spell or ability (CR 115.1,
/// 603.2): one `Act` per targeted object once the targeting spell or
/// ability is put on the stack, `a` the object, `b` the stack object, `seat`
/// its controller.
pub const BECOMES_TARGET: u8 = 4;
/// A player commits a crime (CR 700.13): one `Act` per spell or ability put
/// on the stack that targets an opponent, an opponent's permanent, spell or
/// ability, or a card in an opponent's graveyard, however many targets
/// qualify. `seat` the criminal, the controller of the spell or ability; `b`
/// the stack object. Observed only, never emitted.
pub const CRIME: u8 = 5;
/// A permanent completed a connive of count at least 1 (CR 701.50e, 701.50f):
/// `a` the permanent (its last incarnation when departed, CR 701.50b) and
/// `seat` its controller.
pub const CONNIVED: u8 = 6;
/// A player exerted a permanent (CR 701.43a, 701.43b): `a` the permanent and
/// `seat` the exerting player.
pub const EXERTED: u8 = 7;
/// A creature fought (CR 701.14a): one `Act` for each creature of a fight that
/// both dealt damage to the other (CR 701.14b), `a` the creature and `seat` its
/// controller; a creature that fights itself is one (CR 701.14c).
pub const FOUGHT: u8 = 8;
/// A Vehicle became crewed (CR 702.122e): a crew ability of it resolved. `a` the
/// Vehicle and `seat` its controller.
pub const CREWED: u8 = 9;
/// A player's mana spent to cast spells this turn rose (CR 700.14): one `Act`
/// per paid cast, `seat` the spender, `b` the total before and `c` the total
/// after. Observed only, never emitted.
pub const EXPEND: u8 = 10;
/// A player faced a dilemma (CR 700.17): they chose one or more modes for a
/// spell or ability. `seat` the chooser. Observed only, never emitted.
pub const DILEMMA: u8 = 11;
/// A Room became fully unlocked (CR 709.5i): `a` the Room and `seat` its
/// controller. Observed only, never emitted: `gx-core::trigger::door` hears it
/// for the rows of other permanents.
pub const FULLY_UNLOCKED: u8 = 12;
/// A player scried (CR 701.22d): one `Act` once the scry is done, also when
/// the library held no card to look at; a scry of 0 is none (CR 701.22b).
/// `seat` the player, `b` how many cards they looked at. Appended.
pub const SCRIED: u8 = 13;
/// A player surveiled (CR 701.25d): as [`SCRIED`]; a surveil of 0 is none
/// (CR 701.25c). `seat` the player, `b` as there. Appended.
pub const SURVEILED: u8 = 14;
/// A permanent explored (CR 701.44b): one `Act` once the explore is done, also
/// when the library held no card to reveal. `a` the permanent (its last
/// incarnation when departed, CR 701.44c) and `seat` its controller. `b` is 1 when it revealed a land card, 2 for
/// another card, 0 for none. Appended.
pub const EXPLORED: u8 = 15;
/// A player amassed (CR 701.47b): one `Act` once the amass is done, also when
/// no Army could be chosen. `seat` the player. Appended.
pub const AMASSED: u8 = 16;
/// A prevention effect or protection prevented damage (CR 615.13, 702.16e): one
/// `Act` per prevention and source of damage in the batch, `a` the source, `b`
/// the amount and `c` which prevention it was ([`prevented`]). Written only in a
/// game with an ability that hears it. Appended.
pub const DAMAGE_PREVENTED: u8 = 17;
/// A creature exploited a creature (CR 702.110b): `a` the creature with exploit,
/// `b` the creature its controller sacrificed as the exploit ability resolved, and
/// `seat` that controller. In the sacrifice's own batch, so both are read as they
/// were right before it. Appended.
pub const EXPLOITED: u8 = 18;
/// A player became the target of a spell or ability (CR 115.1, 601.2c, 603.3d): `b` the spell or ability,
/// `c` the player, `seat` who controls the spell or ability. Never written: heard as
/// [`BECOMES_TARGET`] is, and only when a player is a target. Appended.
pub const PLAYER_TARGETED: u8 = 19;
/// An ability was activated (CR 602.2, 602.2b): `a` its source, `b` the ability on the stack, 0 for a mana
/// ability, `c` its sort (`gx_prog::spell::ability_sort`) and `seat` who activated it. Never written: heard once
/// its costs are paid, and only in a game with an ability that hears it. Appended.
pub const ACTIVATED: u8 = 20;
/// A routine is run in place of a draw (CR 121.6, 614.11): `a` the permanent whose effect it is, `b` the
/// routine, `c` how many rows follow it that name the effects applied to the draw (CR 614.5), `seat` who
/// would draw. Such a row: `a` the effect's source, `b` its shield row and routine, `c` its kind, qualifier
/// and class, the flags its place among equals. Never written: they stand in a waiting batch alone. Appended.
pub const DRAW_ROUTINE: u8 = 21;
/// A player proliferated (CR 701.34a): one `Act` once the counters are put, also when they chose nothing.
/// `seat` the player. Appended.
pub const PROLIFERATED: u8 = 22;
/// A player rolled one or more dice (CR 706.1): one `Act` for one instruction to roll, however many dice
/// it has, after the last of them; none when every roll was ignored (CR 706.6). `seat` the player who
/// rolled, `b` the highest result (CR 706.2). Appended.
pub const ROLLED: u8 = 31;
/// A player searched their own library (CR 701.23a), also a part of it alone (701.23f) and also when nothing was
/// found: `seat` the player. Written as the search begins, only in a program that hears it
/// (`gx_prog::side::ACTS_ON`). Appended.
pub const SEARCHED: u8 = 23;
/// A player discovered (CR 701.57b), once the whole process is done. `b` the number of it. Appended.
pub const DISCOVERED: u8 = 24;
/// A creature evolved (CR 702.100b): a +1/+1 counter was put on it as its evolve ability resolved. `a` the creature
/// and `seat` its ability's controller. Appended.
pub const EVOLVED: u8 = 25;
/// A player foraged (CR 701.61a), as an instruction or as a cost: one `Act` in the batch of what they gave, `seat` the
/// player. Written only in a program that hears it (`gx_prog::side::ACTS_ON`).
pub const FORAGED: u8 = 26;
/// A player investigated (CR 701.16a), once for each time. Appended.
pub const INVESTIGATED: u8 = 27;
/// A player won a clash (CR 701.30d), written once the clash ends. Appended.
pub const WON_CLASH: u8 = 28;
/// A player gave a gift (CR 702.174c): a spell with its gift cost paid, or the gift ability of a permanent,
/// resolved. Appended.
pub const GAVE_GIFT: u8 = 29;
/// A player chose a creature as their Ring-bearer (CR 701.54a), also the one that was. Appended.
pub const CHOSE_BEARER: u8 = 30;
/// A creature crewed a Vehicle (CR 702.122b): one `Act` for each creature tapped for the cost of a crew ability, in
/// the batch of the taps. `a` the creature, `b` the Vehicle and `seat` who activates it. As the other acts of one
/// object on another, written only in a program that hears one (`gx_prog::side::ACTS_ON`). Appended.
pub const CREWS: u8 = 32;
/// A creature saddled a permanent (CR 702.171c): as [`CREWS`], for the cost of a saddle ability. Appended.
pub const SADDLES: u8 = 33;
/// A creature enlisted another (CR 702.154c): `a` the attacker, `b` the creature tapped for its enlist cost and
/// `seat` the attacking player. Appended.
pub const ENLISTS: u8 = 34;
/// A player or a permanent is about to do a keyword action that an effect has something in place of (CR 614.1a):
/// `a` the permanent that would explore or connive, 0 for a player who would scry, `seat` its controller or that
/// player, and `c` the replacement qualifier of the action with the number of cards above its low byte. Never
/// written: it is staged alone, only where such an effect is there. Appended.
pub const ABOUT_TO: u8 = 36;
/// A player rolled to visit their Attractions (CR 701.52a), by the turn-based action or an effect: `seat` the player
/// and `b` the result. The [`VISITED`] rows of that roll follow it in its batch. Appended.
pub const ROLLED_TO_VISIT: u8 = 39;
/// An Attraction was visited (CR 701.52a): `a` the Attraction, `b` the result that is lit up on it and `seat` its
/// controller, who rolled. Its visit ability hears it (CR 702.159a). Appended.
pub const VISITED: u8 = 40;
/// A player opened an Attraction (CR 701.51c): `a` the permanent, `seat` the player. Only when the instruction put it
/// onto the battlefield, and written only in a program that hears it (`gx_prog::side::ACTS_ON`). Appended.
pub const OPENED: u8 = 41;
/// A player claimed the prize of an Attraction (CR 702.159b): `seat` the player. Written as [`OPENED`]. Appended.
pub const CLAIMED: u8 = 42;
/// A player collected evidence (CR 701.59a), as an instruction or as a cost: one `Act` in the batch that exiles
/// the cards, `seat` the player. Written only in a program that hears it (`gx_prog::side::ACTS_ON`). Appended.
pub const COLLECTED_EVIDENCE: u8 = 37;
/// A permanent had its controller reveal the first card they drew in a turn (CR 603.2, 607.2d): `a` the permanent,
/// `b` the card, `seat` the player; an `Act` for each such permanent, after the one `Reveal`. Written only in a
/// program that hears one (`gx_prog::side::ACTS_ON`). Appended.
pub const REVEALS_DRAWN: u8 = 38;
/// A player used the play permission of a permanent (CR 603.12): `a` the permanent, `b` the card played or cast and
/// `seat` the player. Written only in a program that hears one (`gx_prog::side::ACTS_ON`), for a permission whose
/// rule says so. Appended.
pub const PERMISSION_USED: u8 = 47;
/// A sticker was put on an object (CR 123.3): `a` the object, `b` the kind of sticker (0 name, 1 art, 2 ability, 3 a
/// power and toughness) and `seat` its owner, who put it. After its `StickerPut` in the batch, and only in a program
/// that hears it (`gx_prog::side::ACTS_ON`). Appended.
pub const STICKERED: u8 = 43;
/// That sticker was a name sticker: a row beside [`STICKERED`]. Appended.
pub const NAME_STICKERED: u8 = 44;
/// It was an art sticker: as [`NAME_STICKERED`]. Appended.
pub const ART_STICKERED: u8 = 45;
/// It was an ability sticker: as [`NAME_STICKERED`]. Appended.
pub const ABILITY_STICKERED: u8 = 46;

/// Whether `k` is an act that a program records with the one `DESIGNATE` id for the acts of a player:
/// the kinds from 23 to [`ROLLED`] and from [`ROLLED_TO_VISIT`] to [`CLAIMED`] that are listed. `seat` is the player, `b` the amount of the act, 0 for none.
pub fn recorded(k: u8) -> bool {
    let told = k > PROLIFERATED && k <= ROLLED || (ROLLED_TO_VISIT..=CLAIMED).contains(&k);
    told && ALL.iter().any(|&(id, _)| id == k)
}

/// Whether the amount of act `k` is its event's `b`: a scry's or surveil's cards (CR 701.22d, 701.25d), the
/// kind of a sticker (CR 123.1), or what [`recorded`] acts keep there.
pub fn counts(k: u8) -> bool {
    matches!(k, SCRIED | SURVEILED | STICKERED..=ABILITY_STICKERED) || recorded(k)
}

/// Which prevention a [`DAMAGE_PREVENTED`] row is about, for its `c`. Two rows of one batch
/// with the same number are one prevention of damage from two sources (CR 615.13); outside its
/// batch a number says nothing.
pub mod prevented {
    /// The `nth` effect of the object in `slot`: a static ability's, or its shield counters'.
    pub const fn effect(slot: u16, nth: u32) -> u32 {
        (nth & 0x7FF) << 11 | slot as u32 & 0x7FF
    }

    /// Protection of the permanent in `slot`.
    pub const fn protection(slot: u16) -> u32 {
        1 << 22 | slot as u32
    }

    /// The shield in row `row`.
    pub const fn shield(row: u16) -> u32 {
        2 << 22 | row as u32
    }

    /// Whether `c` is a shield's.
    pub const fn is_shield(c: u32) -> bool {
        c >> 22 == 2
    }

    const _: () = assert!(crate::store::n8::S <= 0x800);
}

/// Every action id, with its name: the registry `tests/act_kind_ids.rs` checks (no id
/// twice, every id listed).
pub const ALL: &[(u8, &str)] = &[
    (MANIFEST_DREAD, "MANIFEST_DREAD"),
    (RING_TEMPTS, "RING_TEMPTS"),
    (BLOCKERS_DECLARED, "BLOCKERS_DECLARED"),
    (BECOMES_TARGET, "BECOMES_TARGET"),
    (CRIME, "CRIME"),
    (CONNIVED, "CONNIVED"),
    (EXERTED, "EXERTED"),
    (FOUGHT, "FOUGHT"),
    (CREWED, "CREWED"),
    (EXPEND, "EXPEND"),
    (DILEMMA, "DILEMMA"),
    (FULLY_UNLOCKED, "FULLY_UNLOCKED"),
    (SCRIED, "SCRIED"),
    (SURVEILED, "SURVEILED"),
    (EXPLORED, "EXPLORED"),
    (AMASSED, "AMASSED"),
    (DAMAGE_PREVENTED, "DAMAGE_PREVENTED"),
    (EXPLOITED, "EXPLOITED"),
    (PLAYER_TARGETED, "PLAYER_TARGETED"),
    (ACTIVATED, "ACTIVATED"),
    (DRAW_ROUTINE, "DRAW_ROUTINE"),
    (PROLIFERATED, "PROLIFERATED"),
    (ROLLED, "ROLLED"),
    (SEARCHED, "SEARCHED"),
    (DISCOVERED, "DISCOVERED"),
    (EVOLVED, "EVOLVED"),
    (FORAGED, "FORAGED"),
    (INVESTIGATED, "INVESTIGATED"),
    (WON_CLASH, "WON_CLASH"),
    (GAVE_GIFT, "GAVE_GIFT"),
    (CHOSE_BEARER, "CHOSE_BEARER"),
    (CREWS, "CREWS"),
    (SADDLES, "SADDLES"),
    (ENLISTS, "ENLISTS"),
    (ABOUT_TO, "ABOUT_TO"),
    (COLLECTED_EVIDENCE, "COLLECTED_EVIDENCE"),
    (REVEALS_DRAWN, "REVEALS_DRAWN"),
    (ROLLED_TO_VISIT, "ROLLED_TO_VISIT"),
    (VISITED, "VISITED"),
    (OPENED, "OPENED"),
    (CLAIMED, "CLAIMED"),
    (PERMISSION_USED, "PERMISSION_USED"),
    (STICKERED, "STICKERED"),
    (NAME_STICKERED, "NAME_STICKERED"),
    (ART_STICKERED, "ART_STICKERED"),
    (ABILITY_STICKERED, "ABILITY_STICKERED"),
];
