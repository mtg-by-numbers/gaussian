//! `gx-scenario::dsl::ast`: the statement types of the scenario language
//! (docs/hld/16-scenarios.md, "Grammar"), re-exported by `dsl`.

use super::{Seat, TapeEntry, Zone};

/// An argument of an action or a card flag list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    Handle(String),
    Seat(Seat),
    Int(i64),
    Word(String),
    Name(String),
    Mana(String),
}

/// A setup statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setup {
    Life(Seat, i64),
    /// `rad SEAT N`: the seat's rad counters (CR 122.1i), as a starting fact.
    Rad(Seat, u32),
    /// `poison SEAT N`: the seat's poison counters (CR 122.1f).
    Poison(Seat, u32),
    /// `energy SEAT N`: the seat's energy counters (CR 122.1).
    Energy(Seat, u32),
    /// `experience SEAT N`: the seat's experience counters (CR 122.1).
    Experience(Seat, u32),
    /// `tickets SEAT N`: the seat's ticket counters (CR 107.17).
    Tickets(Seat, u32),
    /// `spells-cast SEAT N`: spells the seat has already cast this turn (CR 601.2i).
    SpellsCast(Seat, u16),
    /// `lands-played SEAT N`: lands the seat has already played this turn (CR 305.2).
    LandsPlayed(Seat, u8),
    /// `card SEAT ZONE "Name" [xN] [as @h] {flag}`. Library cards are listed top first.
    Card {
        owner: Seat,
        zone: Zone,
        name: String,
        copies: u32,
        handle: Option<String>,
        flags: Vec<Flag>,
    },
    /// `commander SEAT "Name" [ZONE] [chooses C...] [as @h]`: the card with
    /// the commander marker, in the command zone unless a zone is named. The
    /// colours it chooses before the game join its identity (CR 903.4b).
    Commander {
        owner: Seat,
        name: String,
        handle: Option<String>,
        zone: Zone,
        chosen: u8,
    },
    /// `turn SEAT STEP [number N]`: the active seat and step.
    Turn {
        seat: Seat,
        step: String,
        number: u32,
    },
    /// `priority SEAT [passed N]`: priority holder and consecutive passes (CR 117.4).
    Priority(Seat, u8),
    /// A `tape` result in `[setup]`: queued before the engine's setup runs.
    Tape(TapeEntry),
    /// `mana SEAT MANA`: units in the seat's pool, `{N}` as N colourless.
    Mana(Seat, String),
    /// A wave-2 lane's setup word (`dsl::ext`).
    Ext(ExtFact),
}

/// A word of a wave-2 lane's group (`dsl::ext`), parsed: the group (a
/// `run::engine::ext` file name), the word and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtFact {
    pub group: &'static str,
    pub word: &'static str,
    pub args: Vec<Arg>,
}

/// A flag on a `card` statement.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flag {
    Tapped,
    FaceDown,
    Sick,
    /// `counter KIND N`.
    Counter(String, u32),
    /// `controller SEAT`, when it differs from the owner.
    Controller(Seat),
    /// `damage N`: damage marked on the permanent (CR 120.3).
    Damage(u32),
    /// `deathtouched`: dealt damage by a source with deathtouch (CR 704.5h).
    Deathtouched,
    /// `token`: the object is a token (CR 111.1).
    Token,
    /// `attached @h`: attached to the handle's permanent, bound on an
    /// earlier setup line, through an `Attach` event (CR 701.3a).
    Attached(String),
    /// `commander`: the owner's commander (CR 903.3).
    Commander,
    /// `phased-out`: phased out on the battlefield (CR 702.26).
    PhasedOut,
    /// `back-face`: back face up on the battlefield (CR 712.9, 712.11).
    BackFace,
}

/// An action at a decision: `SEAT VERB {ARG}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub seat: Seat,
    pub verb: Verb,
    pub args: Vec<Arg>,
}

/// The decisions a scenario can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Pass,
    Play,
    Cast,
    Activate,
    Choose,
    Attack,
    Block,
    Order,
    Keep,
    Mulligan,
    Concede,
    /// Pass priority until the named step of the named seat's turn.
    PassTo,
    /// Run one op directly, as from a resolving effect this seat controls.
    Op,
    /// Open convoke/improvise's pick list in the mana window (CR 702.51a, 702.126a).
    Convoke,
    /// Open delve's pick list in the mana window: the caster's graveyard
    /// cards, picked with `choose @h` and closed with `choose done`
    /// (CR 702.66a).
    Delve,
    /// A verb no lane builds, so the engine always answers it not-impl: the
    /// guard that a path with no frame reads not-impl, never pass, keeps
    /// something to check whatever the lanes build (`engine_core.rs`).
    Unbuilt,
}

impl Verb {
    pub(super) fn parse(s: &str) -> Option<Verb> {
        Some(match s {
            "pass" => Verb::Pass,
            "play" => Verb::Play,
            "cast" => Verb::Cast,
            "activate" => Verb::Activate,
            "choose" => Verb::Choose,
            "attack" => Verb::Attack,
            "block" => Verb::Block,
            "order" => Verb::Order,
            "keep" => Verb::Keep,
            "mulligan" => Verb::Mulligan,
            "concede" => Verb::Concede,
            "pass-to" => Verb::PassTo,
            "op" => Verb::Op,
            "convoke" => Verb::Convoke,
            "delve" => Verb::Delve,
            "unbuilt" => Verb::Unbuilt,
            _ => return None,
        })
    }
}

/// An expected fact, checked at the point it appears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    Life(Seat, i64),
    /// `count SEAT ZONE N`.
    Count(Seat, Zone, u32),
    /// `zone @h ZONE`: where the card the handle named is now.
    Zone(String, Zone),
    /// `stale @h`: the handle's object reference no longer resolves (CR 400.7).
    Stale(String),
    /// `live @h`: it still resolves.
    Live(String),
    /// `events KIND N`: events of this kind since the first action.
    Events(String, u32),
    /// `decision SEAT KIND [STEP]`: the pending decision, its kind and,
    /// when given, the step it is posed in.
    Decision(Seat, String, Option<String>),
    /// `decision none`: no decision is pending (the game is over).
    NoDecision,
    /// `pool SEAT N`: mana units in the seat's pool.
    Pool(Seat, u32),
    Lost(Seat),
    Alive(Seat),
    Tapped(String),
    Untapped(String),
    Counter(String, String, u32),
    Damage(String, u32),
    Power(String, i64),
    Toughness(String, i64),
    /// `loyalty @h N`: the planeswalker's loyalty, its counters on the
    /// battlefield and its printed number in every other zone (CR 306.5a,
    /// 306.5c).
    Loyalty(String, i64),
    /// `defense @h N`: the battle's defense, its counters on the battlefield
    /// and its printed number in every other zone (CR 310.4a, 310.4c).
    Defense(String, i64),
    /// `tape-empty`: every recorded random result was consumed.
    TapeEmpty,
    /// `mode @h N...`: the modes the spell the handle's card became
    /// announced, as a mask with bit N for each (CR 601.2b, 700.2).
    Mode(String, u32),
    /// `share @h I N`: that spell's share for target I, from 0 (CR 601.2d).
    Share(String, u32, u32),
    /// `library SEAT @h...`: the seat's library starts with these cards, top first.
    Library(Seat, Vec<String>),
    /// `attacking @h`, `blocking @h`, `blocked @h`, `out-of-combat @h`:
    /// the permanent's combat role (CR 506.4, 509.1h).
    Combat(String, CombatFact),
    /// `castable @h`, `not-castable @h`: whether the pending priority
    /// decision lists casting the handle's card (CR 117.1a, 307.1).
    Castable(String, bool),
    /// `offered VERB ARG...`, `not-offered VERB ARG...`: whether the pending
    /// decision lists that answer: `attack @h SEAT|@w`, `block @b @a`,
    /// `activate @h [N]` or `target @h`, a candidate of the pending target
    /// decision (CR 302.6, 508.1a, 509.1a, 702, 115.1, 115.5).
    Offered(bool, Verb, Vec<Arg>),
    /// `poison SEAT N`: the seat's poison counters (CR 122.1f, 120.3b).
    Poison(Seat, u32),
    /// `rad SEAT N`: the seat's rad counters (CR 122.1i).
    Rad(Seat, u32),
    /// `energy SEAT N`: the seat's energy counters (CR 107.14, 122.1).
    Energy(Seat, u32),
    /// `experience SEAT N`: the seat's experience counters (CR 122.1).
    Experience(Seat, u32),
    /// `tickets SEAT N`: the seat's ticket counters (CR 107.17).
    Tickets(Seat, u32),
    /// `cmd-damage SEAT @h N`: combat damage the seat was dealt by that
    /// commander this game, its damage-matrix cell (CR 903.10a).
    CmdDamage(Seat, String, u32),
    /// `winner SEAT`, `winner none`: the game's winners are that seat, or
    /// none (a draw, CR 104.4a); read from the seat header's `winners`.
    Winner(Option<Seat>),
    /// `attached @a @h`: the first handle's permanent is attached to the
    /// second's (CR 701.3a, 303.4b, 301.5a).
    AttachedTo(String, String),
    /// `unattached @a`: the handle's permanent is attached to nothing
    /// (CR 701.3d, 704.5n, 704.5p).
    Unattached(String),
    /// `deck SEAT VERDICT`: the seat's deck check, `legal` or its first
    /// failure (`size`, `copies`, `identity`, `commander`; CR 903.5).
    Deck(Seat, String),
    /// `controller @h SEAT`: the store's controller of the handle's card,
    /// wherever it is now, is that seat (CR 108.4, 110.2a, 613.1b).
    Controller(String, Seat),
    /// `subtype @h NAME`, `not-subtype @h NAME`: whether the permanent has
    /// that subtype now, after layer 4 (CR 205.3a, 613.1d).
    Subtype(String, String, bool),
    /// `token @h "NAME"`: names `@h` the newest token on the battlefield that no handle names and
    /// that `NAME` describes, `"P/T"`, `"P/T Subtype"` or `"Subtype"` as it is now (CR 111.1).
    /// There being none is a difference.
    Token(String, String),
    /// `chosen-type @h NAME`: the creature type the permanent chose as it
    /// entered (CR 614.1c, 614.12, 205.3m).
    ChosenType(String, String),
    /// `chosen-colour @h W|U|B|R|G`: the colour it chose as it entered
    /// (CR 614.1c, 614.12, 105.1).
    ChosenColour(String, String),
    /// `chosen-word @h N`: the index of the word it chose as it entered, 0
    /// first (CR 614.12b, 607.2f).
    ChosenWord(String, u8),
    /// `chosen-player @h pN`: the player it chose as it entered (CR 614.12,
    /// 607.2).
    ChosenPlayer(String, Seat),
    /// A wave-2 lane's expectation (`dsl::ext`).
    Ext(ExtFact),
    /// `picked @h...|hidden...`: the objects an open APNAP round has picked
    /// so far, as the pending decision's seat sees them (CR 101.4b): a
    /// handle for a card it knows, `hidden` for one it does not (CR 101.4a).
    /// `picked @h N` where the picks are votes, `picked N...` the votes for
    /// each word (CR 701.38).
    Picked(Vec<Pick>),
}

/// One pick in a `picked` expectation: the card the seat sees, or a card
/// 101.4a leaves face down (shown as a card, never by its name).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The card, and how many votes it has: 0 where the picks are no votes.
    Card(String, u32),
    Hidden,
    /// How many votes the next word has.
    Word(u32),
}

/// A combat fact a scenario checks (10-combat).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatFact {
    /// An attacking creature (CR 508.1).
    Attacking,
    /// A blocking creature (CR 509.1).
    Blocking,
    /// An attacking creature that is blocked, even with no blocker left (CR 509.1h).
    Blocked,
    /// Neither attacking nor blocking (CR 506.4, 511.3).
    OutOfCombat,
    /// An attacking creature in a band (CR 508.1e, 702.22c).
    Banded,
    /// An attacking creature in no band.
    Unbanded,
}

impl CombatFact {
    /// The fact an expectation word names (`blocked`, `banded`, ...).
    pub fn of(word: &str) -> Self {
        match word {
            "blocking" => Self::Blocking,
            "blocked" => Self::Blocked,
            "out-of-combat" => Self::OutOfCombat,
            "banded" => Self::Banded,
            "unbanded" => Self::Unbanded,
            _ => Self::Attacking,
        }
    }
}

/// One body statement, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Act(Action),
    Tape(TapeEntry),
    Expect(Expect),
}
