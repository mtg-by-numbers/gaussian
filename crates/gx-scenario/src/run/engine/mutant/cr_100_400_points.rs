// group: Cr100400Points + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::cr_100_400_points`: engine points for
//! the rules of battles (CR 310: who attacks, blocks and protects one), of
//! zones (CR 400: public and hidden zones, owners' zones, new objects, zone
//! actions), of drawing (CR 121) and of random results (CR 100.3) that only
//! a store-rewriting wrong engine still proved (#6230). Each variant turns on
//! one `gx_state::mutant` point, a wrong branch where the rule is carried
//! out. A variant that replaces a fixture of the same mistake keeps that
//! fixture's name and rows. Compiled in a debug build only.

group! {
    Cr100400Points;
    /// A battle cannot be attacked (CR 310.5).
    BattleNotAttackable,
    /// A protector may attack the battle it protects, as though it were not
    /// the defending player (CR 310.9b).
    ProtectorMayAttack,
    /// The seat after a battle's protector blocks for it (CR 310.9c).
    BattleBlockedByNextSeat,
    /// A battle's controller is the defending player (CR 310.9d).
    BattleControllerDefends,
    /// "The player who protects it" is the source's controller (CR 310.9e).
    ProtectorAtomReadsController,
    /// A battle that has a protector keeps it; a new choice is not written
    /// (CR 310.9f).
    ProtectorKeptOldest,
    /// A permanent that is no longer a battle has its protector checked as a
    /// non-Siege battle's, so it moves to its controller (CR 310.9g).
    ProtectorFollowsCopy,
    /// A battle with no legal protector takes the first legal seat; its
    /// controller does not choose (CR 310.11).
    ProtectorChosenUnasked,
    /// A Siege's controller may protect it (CR 310.12a).
    SiegeProtectedByController,
    /// Only a sorcery card is barred from the battlefield; an instant card
    /// enters (CR 400.4).
    InstantCardEnters,
    /// Every zone is public (CR 400.2).
    EveryZonePublic,
    /// A card bound for a library, hand or graveyard goes to its last
    /// controller's, not its owner's (CR 400.3).
    MoveToController,
    /// A permanent forgets the choices its spell made, its kicker among them:
    /// the carry from the stack drops them (CR 400.7d).
    PermanentForgetsItsKicks,
    /// A spell cast by a granted permission drops the permission on the new
    /// stack object (CR 400.7g).
    CastPermissionDroppedOnStack,
    /// A move from exile to exile keeps the object (CR 400.8).
    ExileSameZoneKeeps,
    /// A command-zone object put into the command zone keeps its identity
    /// (CR 400.10).
    CommandSameZoneKeeps,
    /// An action on a zone acts on its first card only (CR 400.12).
    ZoneActionFirstCardOnly,
    /// A draw from an empty library is not proposed to the replacement
    /// probe: no draw replacement is applied to it (CR 121.6a).
    EmptyDrawNotProposed,
    /// A coin flip or a die roll sets its drawn result aside for a fixed one
    /// (CR 100.3).
    ChanceNotRandom,
    /// Every draw takes the library's bottom card (CR 121.1).
    DrawTakesBottomCard,
    /// A draw from an empty library is not offered (CR 121.3, 121.3a).
    EmptyDrawNotOffered,
    /// A card put into its owner's hand from the library is drawn (CR 121.5).
    MoveToHandIsDraw,
    /// A draw from an empty library leaves no mark (CR 121.4).
    EmptyDrawForgotten,
    /// A replaced draw from an empty library ends a draw of several cards, as
    /// an unreplaced one does: the later draws are never replaced (CR 121.2,
    /// 121.6a, 614.11). No ledger row: only the `draw-sac` template's cases kill
    /// it (`template::SPECS`).
    ReplacedEmptyDrawEndsDraws,
}

/// The `gx_state::mutant::on` name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::BattleNotAttackable, "battle-not-attackable"),
    (M::ProtectorMayAttack, "protector-may-attack"),
    (M::BattleBlockedByNextSeat, "battle-blocked-by-next-seat"),
    (M::BattleControllerDefends, "battle-controller-defends"),
    (M::ProtectorAtomReadsController, "protector-reads-controller"),
    (M::ProtectorKeptOldest, "protector-kept-oldest"),
    (M::ProtectorFollowsCopy, "protector-needs-battle-type"),
    (M::ProtectorChosenUnasked, "protector-rechosen-unasked"),
    (M::SiegeProtectedByController, "siege-protected-by-controller"),
    (M::InstantCardEnters, "instant-card-enters"),
    (M::EveryZonePublic, "every-zone-public"),
    (M::MoveToController, "move-to-controllers-zone"),
    (M::PermanentForgetsItsKicks, "permanent-forgets-its-kicks"),
    (M::CastPermissionDroppedOnStack, "cast-permission-dropped-on-stack"),
    (M::ExileSameZoneKeeps, "exile-to-exile-same-object"),
    (M::CommandSameZoneKeeps, "command-to-command-same-object"),
    (M::ZoneActionFirstCardOnly, "zone-action-first-card-only"),
    (M::EmptyDrawNotProposed, "empty-draw-not-proposed"),
    (M::ChanceNotRandom, "chance-not-random"),
    (M::DrawTakesBottomCard, "draw-takes-bottom-card"),
    (M::EmptyDrawNotOffered, "empty-draw-not-offered"),
    (M::MoveToHandIsDraw, "move-to-hand-is-draw"),
    (M::EmptyDrawForgotten, "empty-draw-forgotten"),
    (M::ReplacedEmptyDrawEndsDraws, "replaced-empty-draw-ends-draws"),
];

/// The rule-wide engine points, each with the CR ids whose scenarios must
/// fail on it (a replaced fixture's rows, kept).
pub const ALL: &[(M, &[&str])] = &[
    (M::BattleNotAttackable, &["310.5"]),
    (M::BattleControllerDefends, &["310.9d"]),
    (M::ProtectorKeptOldest, &["310.9f"]),
    (M::EveryZonePublic, &["400.2"]),
    (M::MoveToController, &["400.3"]),
    (M::ExileSameZoneKeeps, &["400.8"]),
    (M::ZoneActionFirstCardOnly, &["400.12"]),
    (M::ChanceNotRandom, &["100.3"]),
    (M::DrawTakesBottomCard, &["121.1"]),
    (M::MoveToHandIsDraw, &["121.5"]),
    (M::EmptyDrawForgotten, &["121.4"]),
];

/// Claim-scoped engine points: CR ids and the scenario file stems each must
/// kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ProtectorMayAttack,
        &["310.9b"],
        &["the-protector-cannot-attack-its-battle"],
    ),
    // Scoped: the other citer proves 310.9c only through a row shared with
    // another id it cites.
    (
        M::BattleBlockedByNextSeat,
        &["310.9c"],
        &["the-protector-alone-blocks-attackers-of-its-battle"],
    ),
    (
        M::ProtectorAtomReadsController,
        &["310.9e"],
        &["the-player-who-protects-it-means-its-protector"],
    ),
    (
        M::ProtectorFollowsCopy,
        &["310.9g"],
        &["a-battle-keeps-its-protector-when-it-stops-being-a-battle"],
    ),
    // Scoped: the other citer proves no CR 310.11 on the base; a row there
    // would change the id's pass column.
    (
        M::ProtectorChosenUnasked,
        &["310.11"],
        &["battle-protector-leaves-rechosen-by-sba"],
    ),
    // Scoped: the other citer's choice is the resolving Siege's, not the
    // state-based action's.
    (
        M::SiegeProtectedByController,
        &["310.12a"],
        &["battle-with-illegal-protector-rechooses"],
    ),
    // Scoped: the other citers prove 400.4 only through a row shared with
    // 400.4a.
    (
        M::InstantCardEnters,
        &["400.4"],
        &["an-instant-or-sorcery-card-from-any-zone-cannot-enter-the-battlefield"],
    ),
    (
        M::PermanentForgetsItsKicks,
        &["400.7d"],
        &["a-permanent-reads-the-kicker-its-spell-paid"],
    ),
    (
        M::CastPermissionDroppedOnStack,
        &["400.7g"],
        &["a-granted-cast-permission-follows-the-card-to-the-stack"],
    ),
    (
        M::CommandSameZoneKeeps,
        &["400.10"],
        &["a-card-moved-to-its-own-zone-is-a-new-object"],
    ),
    (
        M::EmptyDrawNotProposed,
        &["121.6a"],
        &["a-draw-replacement-applies-with-no-cards-in-the-library"],
    ),
    // Scoped: only these citers offer a draw from an empty library.
    (
        M::EmptyDrawNotOffered,
        &["121.3", "121.3a"],
        &[
            "draw-from-empty-library",
            "an-optional-draw-op-is-offered-on-an-empty-library",
            "a-seat-chooses-whether-another-seat-draws",
            "another-seat-may-be-offered-an-empty-draw",
        ],
    ),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::BattleNotAttackable, "gx-core::control::combat"),
    (M::ProtectorMayAttack, "gx-core::control::combat"),
    (M::BattleBlockedByNextSeat, "gx-core::control::combat"),
    (M::BattleControllerDefends, "gx-core::control::combat"),
    (M::ProtectorAtomReadsController, "gx-core::chosen"),
    (M::ProtectorKeptOldest, "gx-core::control::sba"),
    (M::ProtectorFollowsCopy, "gx-view::sba_cand"),
    (M::ProtectorChosenUnasked, "gx-core::control::sba"),
    (M::SiegeProtectedByController, "gx-core::control::sba"),
    (M::InstantCardEnters, "gx-core::act::entering"),
    (M::EveryZonePublic, "gx-state::zone"),
    (M::MoveToController, "gx-core::exec"),
    (M::PermanentForgetsItsKicks, "gx-state::zone"),
    (M::CastPermissionDroppedOnStack, "gx-state::event"),
    (M::ExileSameZoneKeeps, "gx-state::zone"),
    (M::CommandSameZoneKeeps, "gx-state::zone"),
    (M::ZoneActionFirstCardOnly, "gx-core::exec"),
    (M::EmptyDrawNotProposed, "gx-core::exec"),
    (M::ChanceNotRandom, "gx-core::exec"),
    (M::DrawTakesBottomCard, "gx-state::zone"),
    (M::EmptyDrawNotOffered, "gx-core::exec"),
    (M::MoveToHandIsDraw, "gx-core::exec"),
    (M::EmptyDrawForgotten, "gx-state::zone"),
    (M::ReplacedEmptyDrawEndsDraws, "gx-core::exec"),
];
