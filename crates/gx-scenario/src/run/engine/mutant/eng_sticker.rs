// group: EngSticker + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_sticker`: engine points for stickers (CR 123, 613.7k), each a one-line
//! wrong branch behind `gx_state::mutant::on("name")` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngSticker;
    /// A player has the stickers of all their sheets, not of three (CR 123.2a).
    EverySheetIsChosen,
    /// A sticker that is on an object can be put on another one too (CR 123.3).
    StickerUsedTwice,
    /// A sticker is offered to a player who lacks the tickets for it (CR 123.3c).
    StickerWithoutItsTickets,
    /// A sticker is put without paying its ticket cost (CR 123.3c).
    StickerIsFree,
    /// An object with an art sticker is one with a name sticker (CR 123.4).
    StickerOfAnyKindCounts,
    /// A melded permanent has none of the stickers of its cards (CR 123.5a).
    JoinedStickersLost,
    /// A sticker keeps the timestamp it was put on with when its object enters another zone (CR 613.7k).
    StickerStampStaysOld,
    /// The word of a name sticker goes to the end of the name whatever place was chosen (CR 123.6b).
    NameStickerAlwaysLast,
    /// An object with stickers that phases in has nothing of them until something else changes (CR 702.26c).
    PhasedInStickersLate,
    /// A card with a name sticker in the command zone or a graveyard has the name it is printed with (CR 123.6c).
    CardNameWithoutStickers,
    /// An object that left has no sticker for an ability that reads it as it last was (CR 608.2h).
    OwnSourceStickersLost,
    /// A sticker of any kind is heard as a name sticker (CR 123.1).
    EveryStickerIsAName,
    /// The total size of the stickers takes in those on the permanents of all players (CR 109.5).
    StickerTotalOfEveryone,
    /// The vowels are those of the first name on the sheet, not of the sticker that was put (CR 123.6).
    StickerVowelsOfTheFirst,
    /// A letter that is on a sticker more than once counts once (CR 123.6).
    StickerLetterCountsOnce,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::EverySheetIsChosen, "every-sheet-is-chosen"),
    (M::StickerUsedTwice, "sticker-used-twice"),
    (M::StickerWithoutItsTickets, "sticker-without-its-tickets"),
    (M::StickerIsFree, "sticker-is-free"),
    (M::StickerOfAnyKindCounts, "sticker-of-any-kind-counts"),
    (M::JoinedStickersLost, "joined-stickers-lost"),
    (M::StickerStampStaysOld, "sticker-stamp-stays-old"),
    (M::NameStickerAlwaysLast, "name-sticker-always-last"),
    (M::PhasedInStickersLate, "sticker-phased-in-is-quiet"),
    (M::CardNameWithoutStickers, "card-name-without-its-stickers"),
    (M::OwnSourceStickersLost, "departed-object-keeps-no-stickers"),
    (M::EveryStickerIsAName, "every-sticker-is-a-name"),
    (M::StickerTotalOfEveryone, "sticker-total-of-everyone"),
    (M::StickerVowelsOfTheFirst, "sticker-vowels-of-the-first"),
    (M::StickerLetterCountsOnce, "sticker-letter-counts-once"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped engine points: CR ids and the scenario file stems each must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::EverySheetIsChosen,
        &["123.2a"],
        &["a-real-game-starts-with-three-sheets-of-its-player"],
    ),
    (
        M::StickerUsedTwice,
        &["123.3"],
        &["a-real-wall-offers-no-sticker-that-is-on-a-permanent"],
    ),
    (
        M::StickerWithoutItsTickets,
        &["123.3c"],
        &["a-real-wall-offers-a-sticker-only-with-the-tickets-for-it"],
    ),
    (
        M::StickerIsFree,
        &["123.3c"],
        &[
            "a-real-wall-puts-an-ability-sticker-and-its-tickets-are-paid",
            "a-real-charm-gives-tickets-and-then-a-sticker",
        ],
    ),
    (
        M::StickerOfAnyKindCounts,
        &["123.4"],
        &[
            "a-real-angel-puts-a-name-sticker-and-counts-on-it",
            "a-real-sheep-gives-flying-to-another-creature-with-a-word",
        ],
    ),
    (
        M::JoinedStickersLost,
        &["123.5a"],
        &["a-real-melded-permanent-has-the-stickers-of-its-cards"],
    ),
    (
        M::StickerStampStaysOld,
        &["613.7k"],
        &["a-real-stickered-bear-keeps-its-stickers-in-the-graveyard-and-back"],
    ),
    (
        M::NameStickerAlwaysLast,
        &["123.6b"],
        &["a-real-word-goes-where-its-place-says"],
    ),
    (
        M::PhasedInStickersLate,
        &["702.26c"],
        &["a-real-stickered-bear-phases-in-with-its-stickers"],
    ),
    (
        M::CardNameWithoutStickers,
        &["123.6c"],
        &["a-real-stickered-captain-is-not-the-card-that-was-named"],
    ),
    (M::OwnSourceStickersLost, &["608.2h"], &["a-real-blaze-that-is-gone-counts-the-stickers-it-had"]),
    (M::EveryStickerIsAName, &["123.1"], &["a-real-spell-comes-back-for-its-own-kind-of-sticker"]),
    (M::StickerTotalOfEveryone, &["123.8a"], &["a-real-alien-has-the-total-size-of-the-stickers"]),
    (M::StickerVowelsOfTheFirst, &["123.6e"], &["a-real-bird-gains-life-for-the-vowels-of-its-word"]),
    (M::StickerLetterCountsOnce, &["123.6d"], &["a-real-blaze-counts-the-letter-in-its-stickers"]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::EverySheetIsChosen, "gx-core::control::game::setup"),
    (M::StickerUsedTwice, "gx-core::exec::sticker"),
    (M::StickerWithoutItsTickets, "gx-core::exec::sticker"),
    (M::StickerIsFree, "gx-core::exec::sticker"),
    (M::StickerOfAnyKindCounts, "gx-view::ce::sticker"),
    (M::JoinedStickersLost, "gx-state::event::emit::sticker"),
    (M::StickerStampStaysOld, "gx-view::ce::sticker"),
    (M::NameStickerAlwaysLast, "gx-view::ce::sticker"),
    (M::PhasedInStickersLate, "gx-view::ce::sticker"),
    (M::CardNameWithoutStickers, "gx-view::ce::sticker"),
    (M::OwnSourceStickersLost, "gx-state::event::emit::triggers::spill::attached"),
    (M::EveryStickerIsAName, "gx-core::exec::sticker"),
    (M::StickerTotalOfEveryone, "gx-core::exec::sticker"),
    (M::StickerVowelsOfTheFirst, "gx-core::exec::sticker"),
    (M::StickerLetterCountsOnce, "gx-core::exec::sticker"),
];
