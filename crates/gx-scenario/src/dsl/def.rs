//! `gx-scenario::dsl::def`: the scenario card table, `def` header lines
//! (docs/hld/16-scenarios.md, Data: "Card table").
//!
//! A `def` gives an invented card name its characteristics: card types
//! and supertypes in 02-signature bit order, power and toughness, a stub
//! ability by its stub name (gx-view `repl_index::stub`, `trig_index::stub`)
//! and, for an instant or sorcery, a spell: its mana cost, its targets and
//! its effect as `gx-prog::op` assembly. The engine serves the table as its
//! `Program`, so `chars`, filters and `cast` read real characteristics.

pub use super::words::ability::{Activated, Owner, Triggered};
pub use super::words::faces::LAYOUTS;
pub use super::words::player_rule::RuleWord;
use super::words::saga::SagaWords;
use super::words::{self, ability::FilterWords};
use super::words::{attach::AttachWords, effects::EffectWords, face::FaceWords};
use super::words::{
    cr2_choose::Cr2ChooseWords, cr2_combat::Cr2CombatWords, cr2_costs::Cr2CostsWords,
    cr2_delayed::Cr2DelayedWords, cr2_game::Cr2GameWords, cr2_keywords::Cr2KeywordsWords,
    cr2_layers::Cr2LayersWords, cr2_layouts::Cr2LayoutsWords, cr2_objects::Cr2ObjectsWords,
    cr2_pwbattle::Cr2PwbattleWords, cr2_queries::Cr2QueriesWords, cr2_status::Cr2StatusWords,
    cr2_tokens::Cr2TokensWords, cr2_turns::Cr2TurnsWords,
};
use super::words::{faces::FaceNames, mana::ManaWords, repl::ReplWords, statics::StaticWords};
use super::{Cur, Problem, err};

/// Card types, in 02-signature bit order (docs/hld/layouts/02-signature.toml).
pub const TYPES: [&str; 15] = [
    "artifact",
    "battle",
    "conspiracy",
    "creature",
    "dungeon",
    "enchantment",
    "instant",
    "kindred",
    "land",
    "phenomenon",
    "plane",
    "planeswalker",
    "scheme",
    "sorcery",
    "vanguard",
];

/// Supertypes, in 02-signature bit order.
pub const SUPERTYPES: [&str; 5] = ["basic", "legendary", "ongoing", "snow", "world"];

/// What a target may be (CR 115.1): `player`, `creature` (a creature
/// permanent), `permanent`, `any` (CR 115.4) or `player-or-planeswalker`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Player,
    /// "Target opponent" (CR 102.2, 115.1c).
    Opponent,
    Creature,
    Permanent,
    /// A spell or ability on the stack (CR 115.1a).
    Spell,
    /// A spell on the stack or a permanent on the battlefield (CR 115.1, 707.10c).
    SpellOrPermanent,
    /// A player, or a creature, planeswalker or battle permanent (CR 115.4).
    Any,
    /// A player or a planeswalker permanent.
    PlayerOrPlaneswalker,
    /// A card in its owner's graveyard (CR 400.1, 404.1): a target filter's
    /// type and owner words narrow it, as "target artifact card in your
    /// graveyard" does.
    GraveyardCard,
}

/// The value a `power<=` word reads from the game (CR 107.1a, 113.7a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Read {
    /// The number of lands its controller controls (`power<=lands`).
    Lands,
    /// The source's power, now or as it last existed (`power<=source`).
    SourcePower,
    /// The number the routine computed into register `r`, before its op
    /// (`power<=r1`, CR 608.2h).
    Reg(u8),
}

/// One word of a target's `where` filter (02 "Filter form"): a context
/// patch or a residual atom of the target's compiled filter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Where {
    /// "You control" (CR 109.5): the clause's `CTRL_EQ` patch.
    YouControl,
    /// "An opponent controls": the `CTRL_NE` patch.
    OpponentControls,
    /// "With power N or less": a residual atom (`power<=N`).
    PowerAtMost(i16),
    /// "With power N or greater": a residual atom (`power>=N`).
    PowerAtLeast(i16),
    /// "You own" (CR 108.3): the `OWNER_EQ` patch.
    YouOwn,
    /// "Another": not the ability's source (the `SOURCE` atom, `NE`).
    Another,
    /// Has that subtype (CR 205.3): the `SUBTYPE` atom, `EQ`.
    Subtype(String),
    /// Lacks that subtype: the `SUBTYPE` atom, `NE`.
    NotSubtype(String),
    /// The object the source is attached to now (CR 301.5f, 303.4m): the `ATTACHED` atom, `EQ`.
    Attached,
    /// Not the object chosen for the earlier target N (CR 115.3, 601.2c): the
    /// `TARGET_REF` atom, `NE`, read from the stack object's chosen targets.
    AnotherTarget(u8),
    /// Not the object the source is attached to now: the `ATTACHED` atom, `NE`.
    NotAttached,
    /// Is a commander (CR 903.3d, 903.3a): the `COMMANDER` atom, `EQ`.
    Commander,
    /// Has the creature type the filter's source chose as it entered
    /// (CR 607.2, 205.3m): the `CHOSEN_TYPE` atom, `EQ`.
    ChosenType,
    /// Is the colour the filter's source chose as it entered (CR 607.2,
    /// 105.1): the `CHOSEN_COLOUR` atom, `EQ`.
    ChosenColour,
    /// Is not the source's card in whatever zone it is now (CR 400.7): the
    /// `SOURCE_CARD` atom, `NE`, which compares slots and not incarnations.
    NotSourceCard,
    /// Is the source's card in the zone it is in now (CR 400.7, 603.10a): the
    /// `SOURCE_CARD` atom, `EQ`.
    SourceCard,
    /// Is attacking the ability's controller (CR 508.1b): the `ATTACKING_SEAT`
    /// atom, `EQ`, read from the combat table. A creature attacking a
    /// planeswalker that player controls is not attacking the player.
    AttackingYou,
    /// Attacked the ability's controller this combat, as declared (CR 508.7a,
    /// 506.4): the `ATTACKED_CONTROLLER_THIS_COMBAT` atom, `EQ`, read from the
    /// attacker's declared-defender field, not from its current target.
    AttackedYou,
    /// An ability of it was activated this turn (CR 700.10): the
    /// `ACTIVATED_THIS_TURN` atom, `EQ`, read from its facts word.
    ActivatedThisTurn,
    /// Is the meld partner of the source's card, as `Program::meld_pair` names it
    /// (CR 701.42b, 201.2a): the `MELD_PARTNER` atom, `EQ`.
    MeldPartner,
    /// Has the source's own name (CR 201.2a, 201.5): the `SOURCE_NAME` atom, `EQ`.
    SameName,
    /// Is an attacking creature (CR 506.4, 611.3a): the signature's
    /// attacking status bit.
    Attacking,
    /// Is a blocking creature (CR 506.4, 611.3a): the signature's
    /// blocking status bit.
    Blocking,
    /// Is tapped (CR 110.5, 611.3a): the signature's tapped status bit.
    Tapped,
    /// Is untapped (CR 110.5, 611.3a): the signature's tapped status bit, clear.
    Untapped,
    /// Is a transformed permanent (CR 701.27h): the signature's transformed
    /// status bit, set only while a double-faced permanent has its back face up.
    Transformed,
    /// Has at least one +1/+1 counter (CR 122.1a): the `COUNTERS` atom, `GE`, 1.
    WithPlusOne,
    /// Has power at most the spell's announced X (CR 107.3a): the `POWER`
    /// atom, `LE`, flagged [`cmp::X`](gx_prog::filter::cmp::X).
    PowerAtMostX,
    /// Has mana value equal to the announced X (CR 107.3a, 202.3): the
    /// `MANA_VALUE` atom, `EQ`, flagged `cmp::X`.
    ManaValueIsX,
    /// Has power compared (a [`cmp`](gx_prog::filter::cmp) code) with a value
    /// read from the game when the filter is tested (CR 601.2c, 608.2b,
    /// 509.1b): a `POWER` atom flagged for a stored operand.
    PowerRead(u8, Read),
    /// Has that keyword ability (CR 702.1d): signature keyword bitmask.
    HasKeyword(u64),
    /// Has cycling, in any zone (CR 702.29b): the `PRINTED` atom, `EQ`, read
    /// from `Program::printed_abilities`.
    HasCycling,
    /// Has reinforce, in any zone (CR 702.77b): the `PRINTED` atom, `EQ`, read
    /// from `Program::printed_abilities`.
    HasReinforce,
    /// Is controlled by the player who protects the filter's source
    /// (CR 310.9e): the `PROTECTOR` atom, `EQ`, which reads the source
    /// battle's stored protector (CR 310.9).
    ProtectorControls,
    /// Is controlled by the defending player of the filter's source, an
    /// attacking creature (CR 506.2, 508.1b): the `DEFENDING_PLAYER` atom,
    /// `EQ`, which reads the seat the source's combat-table row attacks.
    DefendingControls,
}

/// One `def` line: an invented card's characteristics and abilities.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Def {
    pub name: String,
    /// `oracle ID`: the card is the real card of that Oracle id, lowered and
    /// compiled by the real producer (`run::engine::oracle`); no other word
    /// follows it.
    pub oracle: Option<String>,
    /// Card type bits (02-signature order).
    pub types: u16,
    /// Supertype bits (02-signature order).
    pub supertypes: u8,
    /// Printed power and toughness, `P/T`.
    pub pt: Option<(i16, i16)>,
    /// `chooses-colour`: a static ability that makes a player choose a
    /// colour before the game, so the choice joins its identity (CR 903.4b).
    pub chooses_colour: bool,
    // The spell's words (`words::spell`).
    /// A stub ability by its stub name: the card takes that stub's id.
    pub ability: Option<String>,
    /// The spell's mana cost, `{1}{R}`.
    pub cost: Option<String>,
    /// The spell's targets, in order.
    pub targets: Vec<TargetKind>,
    /// `where` words, each for the target before it (index, word).
    pub wheres: Vec<(u8, Where)>,
    /// The spell's effect: `gx-prog::op` assembly, statements split by `;`.
    pub does: Option<String>,
    /// The spell's cost has `{X}`, announced at 601.2b (CR 107.3).
    pub x: bool,
    /// The spell's mode count, one chosen at 601.2b (CR 700.2); 0: not modal.
    pub modes: u8,
    /// The amount the spell divides among its targets at 601.2d; 0: none.
    pub divide: u16,
    /// The spell's up-to target mask (`Program::up_to_targets`): bit `i`
    /// when target `i` may be left unchosen (CR 601.2c); 0: every target.
    pub up_to: u16,
    /// The spell's target-count mask (`Program::target_counts`): bits `i` and
    /// `8 + i` when target `i` is a place of a word of exactly X (CR 107.3a).
    pub counts: u16,
    // Abilities (`words::ability`).
    /// Its activated abilities in printed order (CR 602.1).
    pub activated: Vec<Activated>,
    /// Its triggered abilities in printed order (CR 603.1).
    pub triggered: Vec<Triggered>,
    /// The triggered abilities it can grant another object in layer 6, in
    /// printed order (CR 113.10, 613.1f); a Role Aura holds these and
    /// `static grant-trigger K` names the `K`th.
    pub granted_triggers: Vec<Triggered>,
    /// `filter "WORDS"` before any ability word: the spell's pool.
    pub filters: Vec<FilterWords>,
    /// The routine the last ability word opened.
    pub last: Owner,
    // One field per group of words (`words::<group>`): its struct, or for
    // `token` the `tokens` group's own.
    /// `keywords`, `colour`, `protection`, `landwalk`.
    pub face: FaceWords,
    /// `aura`, `equipment`, `equip`, `control-enchanted`.
    pub attach: AttachWords,
    /// `back`, `half`, `layout`.
    pub faces: FaceNames,
    /// `subtype`, `static`.
    pub statics: StaticWords,
    /// `effect`.
    pub effects: EffectWords,
    /// `token N|x "NAME"`: the spell creates tokens of that def (CR 701.7a).
    pub token: Option<super::TokenWords>,
    /// `mana-choice`.
    pub mana: ManaWords,
    /// `if`, `may`, `intervening`.
    pub flow: super::words::flow::FlowWords,
    /// The `game` lane's words (`words::cr2_game`).
    pub cr2_game: Cr2GameWords,
    /// The `turns` lane's words (`words::cr2_turns`).
    pub cr2_turns: Cr2TurnsWords,
    /// The `combat` lane's words (`words::cr2_combat`).
    pub cr2_combat: Cr2CombatWords,
    /// `triggers-again` (`words::again`).
    pub again: super::words::again::AgainWords,
    /// `player-rule` (`words::player_rule`).
    pub player_rule: super::words::player_rule::PlayerRuleWords,
    /// The `pwbattle` lane's words (`words::cr2_pwbattle`).
    pub cr2_pwbattle: Cr2PwbattleWords,
    /// The `status` lane's words (`words::cr2_status`).
    pub cr2_status: Cr2StatusWords,
    /// The `choose` lane's words (`words::cr2_choose`).
    pub cr2_choose: Cr2ChooseWords,
    /// The `objects` lane's words (`words::cr2_objects`).
    pub cr2_objects: Cr2ObjectsWords,
    /// The `delayed` lane's words (`words::cr2_delayed`).
    pub cr2_delayed: Cr2DelayedWords,
    /// The `layers` lane's words (`words::cr2_layers`).
    pub cr2_layers: Cr2LayersWords,
    /// The `costs` lane's words (`words::cr2_costs`).
    pub cr2_costs: Cr2CostsWords,
    /// The `queries` lane's words (`words::cr2_queries`).
    pub cr2_queries: Cr2QueriesWords,
    /// The `tokens` lane's words (`words::cr2_tokens`).
    pub cr2_tokens: Cr2TokensWords,
    /// The `keywords` lane's words (`words::cr2_keywords`).
    pub cr2_keywords: Cr2KeywordsWords,
    /// The `layouts` lane's words (`words::cr2_layouts`).
    pub cr2_layouts: Cr2LayoutsWords,
    /// `counter-limit` (CR 704.5r): a counter kind and the most the card carries.
    pub counter_limit: Option<(u8, u16)>,
    /// `chapter` (CR 715.2): a Saga's chapter abilities (`words::saga`).
    pub saga: SagaWords,
    /// `replacement` (CR 614.1, 615.1): its replacement definitions.
    pub repl: ReplWords,
}

fn pt(w: &str) -> Option<(i16, i16)> {
    let (p, t) = w.split_once('/')?;
    Some((p.parse().ok()?, t.parse().ok()?))
}

/// The rest of a `def` line after the keyword.
pub(super) fn def(c: &mut Cur<'_>) -> Result<Def, Problem> {
    let line = c.line;
    let mut d = Def {
        name: c.string("a card name")?,
        ..Def::default()
    };
    if c.peek_word() == Some("oracle") {
        c.i += 1;
        d.oracle = Some(c.word("an Oracle id")?.to_string());
        if !c.done() {
            return err(
                line,
                format!(
                    "def {:?} oracle takes no other word: the card brings them",
                    d.name
                ),
            );
        }
        return Ok(d);
    }
    while !c.done() {
        let w = c.word("a def word")?;
        if let Some(i) = TYPES.iter().position(|t| *t == w) {
            d.types |= 1 << i;
        } else if let Some(i) = SUPERTYPES.iter().position(|t| *t == w) {
            d.supertypes |= 1 << i;
        } else if let Some(v) = pt(w) {
            d.pt = Some(v);
        } else if let Some(word) = words::find(w) {
            (word.parse)(c, &mut d)?;
        } else {
            return err(line, format!("unknown def word {w:?}"));
        }
    }
    if d.types == 0 {
        return err(line, format!("def {:?} has no card type", d.name));
    }
    words::check(line, &d)?;
    Ok(d)
}
