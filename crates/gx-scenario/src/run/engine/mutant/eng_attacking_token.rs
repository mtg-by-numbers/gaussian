// group: EngAttackingToken + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_attacking_token`: the wrong engines of
//! tokens that enter attacking (CR 508.4): wrong compiles ([`toggle`]) and one
//! engine point ([`POINTS`], debug builds only).

group! {
    EngAttackingToken;
    /// The token enters and is never put onto the attack: the entering ops are
    /// dropped (wrong, CR 508.4).
    TokenStaysHome,
    /// The token was declared as an attacker, so "whenever attacks" abilities
    /// trigger for it (wrong, CR 508.4).
    DeclaredAttackerToken,
    /// The token attacks what the source does and its controller is never
    /// asked which player or planeswalker (wrong, CR 508.4, 508.7).
    TokenKeepsSourceDefender,
    /// A token copy made attacking enters and is never put onto the attack
    /// (wrong, CR 508.4, 707.2).
    CopyTokenStaysHome,
    /// A card put onto the battlefield attacking enters and is never put onto
    /// the attack (wrong, CR 508.4).
    PutCardStaysHome,
    /// A card put onto the battlefield attacking with an entering counter
    /// enters without the counter (wrong, CR 122.6).
    PutCardDropsCounter,
    /// "That player or a planeswalker they control": the token attacks the
    /// player and its controller is never offered their planeswalkers (wrong,
    /// CR 508.4, 508.7).
    WalkerNotOffered,
    /// Each opponent's token is created in its own batch, one after the
    /// other, so a "one or more tokens enter" watcher triggers for each (wrong,
    /// CR 603.2c, 508.4).
    EachOpponentTokenInTurn,
    /// A look-take's creature put onto the battlefield attacking asks its
    /// controller which defender it attacks, instead of the player the
    /// event names (wrong, CR 508.4, 508.3a).
    LookPutAttackingAsksDefender,
    /// A look-take's creature put onto the battlefield attacking enters and
    /// is never put onto the attack (wrong, CR 508.4).
    LookPutStaysHome,
    /// A token made attacking for the attacking player may attack only the
    /// opponents of the ability's controller, never that player (wrong, CR 508.4).
    TokenSparesAbilityController,
    /// The ability's controller says whom the attacking player's token attacks (wrong,
    /// CR 508.4).
    TokenDefenderByAbilityController,
}

const NO_DECLARED: &str = "a-token-entering-attacking-is-no-declared-attacker";
const TWO: &str = "two-tokens-entering-attacking-choose-two-different-players";
const ENCHANTMENT: &str = "an-enchantment-making-an-attacking-token-asks-for-the-defender";
const EACH: &str = "each-opponent-gets-one-token-attacking-that-opponent";
const COPY_ATK: &str = "a-token-copy-entering-attacking-chooses-its-defender";
const PUT_ATK_CTR: &str = "a-graveyard-card-returns-attacking-with-a-counter";
const PUT_ATK_TGT: &str = "a-targeted-graveyard-creature-returns-attacking";
const WALKER: &str = "an-attacking-token-for-an-opponent-may-attack-their-planeswalker";
const LOOK_ATK: &str = "a-real-attack-trigger-puts-a-looked-at-creature-attacking-that-player";
const THEIRS: &str = "a-real-creature-gives-its-attacker-a-token-attacking-it";
const ONE_BATCH: &str = "an-attacking-token-for-each-opponent-is-created-as-one-batch";

/// The `gx_state::mutant::on` name of each engine point.
pub const POINTS: &[(M, &str)] = &[(M::DeclaredAttackerToken, "attacking-token-was-declared")];

pub const ALL: &[(M, &[&str])] = &[];

/// Claim-scoped mutations: CR ids and the scenario stems that must fail on it.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::TokenStaysHome,
        &["508.4"],
        &[NO_DECLARED, TWO, ENCHANTMENT, EACH],
    ),
    (M::DeclaredAttackerToken, &["508.4"], &[NO_DECLARED, COPY_ATK]),
    (
        M::TokenKeepsSourceDefender,
        &["508.4", "508.7"],
        &[
            NO_DECLARED,
            TWO,
            ENCHANTMENT,
            COPY_ATK,
            PUT_ATK_CTR,
            PUT_ATK_TGT,
        ],
    ),
    (M::CopyTokenStaysHome, &["508.4"], &[COPY_ATK]),
    (
        M::PutCardStaysHome,
        &["508.4"],
        &[PUT_ATK_CTR, PUT_ATK_TGT],
    ),
    (M::PutCardDropsCounter, &["122.6"], &[PUT_ATK_CTR]),
    (M::WalkerNotOffered, &["508.4"], &[WALKER]),
    (M::EachOpponentTokenInTurn, &["508.4"], &[ONE_BATCH]),
    (M::LookPutAttackingAsksDefender, &["508.4", "508.3a"], &[LOOK_ATK]),
    (M::LookPutStaysHome, &["508.4"], &[LOOK_ATK]),
    (M::TokenSparesAbilityController, &["508.4"], &[THEIRS]),
    (M::TokenDefenderByAbilityController, &["508.4"], &[THEIRS]),
];

/// The module each wrong engine breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::TokenStaysHome, "gx-compile::routine::tokens"),
    (M::DeclaredAttackerToken, "gx-core::exec::turns"),
    (M::TokenKeepsSourceDefender, "gx-compile::routine::tokens"),
    (M::CopyTokenStaysHome, "gx-compile::routine::tokens"),
    (M::PutCardStaysHome, "gx-compile::routine::library"),
    (M::PutCardDropsCounter, "gx-compile::routine::library"),
    (M::WalkerNotOffered, "gx-compile::routine::players::attacking"),
    (M::EachOpponentTokenInTurn, "gx-compile::routine::players::attacking"),
    (M::LookPutAttackingAsksDefender, "gx-compile::routine::library::look"),
    (M::LookPutStaysHome, "gx-compile::routine::library::look"),
    (M::TokenSparesAbilityController, "gx-compile::routine::tokens"),
    (M::TokenDefenderByAbilityController, "gx-compile::routine::tokens"),
];

/// The wrong-compile toggle a variant turns on (`None` for an engine point).
pub const fn toggle(m: M) -> Option<&'static str> {
    match m {
        M::TokenStaysHome => Some("attacking-token-not-attacking"),
        M::DeclaredAttackerToken => None,
        M::TokenKeepsSourceDefender => Some("attacking-token-follows-source"),
        M::CopyTokenStaysHome => Some("copy-token-attacking-not-attacking"),
        M::PutCardStaysHome => Some("put-card-attacking-not-attacking"),
        M::PutCardDropsCounter => Some("put-attacking-drops-counters"),
        M::WalkerNotOffered => Some("attacking-walker-not-offered"),
        M::EachOpponentTokenInTurn => Some("each-opponent-token-in-turn"),
        M::LookPutAttackingAsksDefender => Some("look-put-attacking-asks-defender"),
        M::LookPutStaysHome => Some("look-put-attacking-not-attacking"),
        M::TokenSparesAbilityController => Some("attacking-token-spares-ability-controller"),
        M::TokenDefenderByAbilityController => Some("attacking-token-ability-controller-chooses"),
    }
}
