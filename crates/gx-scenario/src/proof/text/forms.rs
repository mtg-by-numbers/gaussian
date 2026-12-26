//! The small forms a text is read into: players, numbers, objects, and what is done with them.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use crate::proof::cost::Cost;

/// Players, as a text names them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Opponents,
    Others,
    All,
    /// The chosen player of target word `n`.
    Target(usize),
    /// The controller of the chosen object of target word `n`.
    ControllerOf(usize),
    /// Its owner.
    OwnerOf(usize),
    /// The player a `for each player` named `n` is at.
    Bound(usize),
}

/// A number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Num {
    Is(i64),
    X,
    Count(Box<Sel>),
    /// A measure of one object: `Power`, `Toughness` or `ManaValue`.
    Of(String, Box<Sel>),
    /// The largest (`true`) or the sum of a measure over objects.
    Over(bool, String, Box<Sel>),
    Times(Vec<Num>),
    Plus(Vec<Num>),
    /// How many players.
    Players(Who),
    /// How many different card types, colours, names, powers or basic land types.
    Distinct(String, Box<Sel>),
    /// Mana symbols of these colours in mana costs (CR 700.5).
    Symbols(Vec<char>, Box<Sel>),
    /// Counters of a kind, or of any, on objects.
    On(Option<String>, Box<Sel>),
    /// Counters of a kind a player has.
    Has(String, Who),
    /// A value read before under that name.
    Named(usize),
    /// Divided, rounded up (`true`) or down.
    Part(Box<Num>, i64, bool),
    Life(Who),
    /// The number of creatures in a party (CR 700.8).
    Party(Who),
    /// How often it happened this turn, or how much life it was in all.
    Past(Past, bool),
}

/// Objects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sel {
    /// Every object chosen for target word `n`.
    Target(usize),
    This,
    /// What the source is attached to.
    Host,
    /// Permanents that match.
    Field(Filt),
    /// Cards that match in the graveyards of those players.
    Yard(Who, Filt),
    /// Cards in the hands of those players.
    Hand(Who, Filt),
    /// Cards in the libraries of those players.
    Deck(Who, Filt),
    /// The objects of the instruction with result `n`.
    Of(Note, u32),
    /// The one at that place in a list.
    Nth(Box<Sel>, usize),
    /// Those of a list that match.
    Which(Box<Sel>, Filt),
    /// Those of the first list that are not in the second.
    Less(Box<Sel>, Box<Sel>),
    /// Those of a list that are still in that zone.
    Still(Box<Sel>, String),
    Union(Vec<Sel>),
    /// The top cards of a library.
    Top(Who, Box<Num>),
}

/// What an instruction leaves to refer to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Note {
    /// Objects chosen or found.
    Chosen,
    /// Cards looked at or revealed.
    Seen,
    /// Objects that changed zones, as they were before.
    Gone,
    /// The same as they are after.
    Come,
    /// Tokens made.
    Made,
}

/// How many objects are chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Many {
    /// That many, or all when there are fewer.
    Can(Num),
    UpTo(Num),
    Any,
}

/// What an object must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filt {
    Any,
    All(Vec<Filt>),
    Some(Vec<Filt>),
    Not(Box<Filt>),
    Type(String),
    Subtype(String),
    Supertype(String),
    Colour(char),
    Colourless,
    Keyword(String),
    Controlled(Who),
    Owned(Who),
    Same(Box<Sel>),
    /// A measure compared with a number: `GreaterOrEqual`, `LessOrEqual`, `Equal`, ...
    Measure(String, String, Num),
    Tapped,
    Attacking,
    Blocking,
    Token,
    YardOf(Who),
    /// Counters of a kind, or of any, compared with a number.
    Counters(Option<String>, String, Num),
    /// Equipped or enchanted: nothing on the board is.
    Attached,
}

/// One thing a resolving ability does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Draw(Who, Num),
    Gain(Who, Num),
    Lose(Who, Num),
    Mill(Who, Num),
    /// The object that deals it, to whom, and how much.
    Damage(Sel, Aim, Num),
    Destroy(Sel),
    /// Counters these spells.
    Counter(Sel),
    /// Moves objects to `hand`, `exile`, `graveyard`, `top`, `bottom` or `battlefield`.
    Move(Sel, Place),
    Tap(Sel, bool),
    /// Until end of turn.
    Pump(Sel, Num, Num),
    Grant(Sel, String),
    Counters(Sel, String, Num),
    Tokens(Who, Num, Token),
    Discard(Who, Num),
    /// Those players each sacrifice that many of these, of their own choice.
    Edict(Who, Num, Filt),
    /// The source's controller sacrifices these.
    Sacrifice(Sel),
    /// Looks at the top cards and puts some on the bottom, or (`true`) into the graveyard.
    Sort(bool, Num),
    If(Cond, Vec<Op>, Vec<Op>),
    /// The next instructions are the controller's choice; the case says yes.
    May(Vec<Op>),
    /// Instructions whose results later ones refer to by that number.
    Noted(u32, Vec<Op>),
    /// Looks at cards, or reveals them.
    See(Sel),
    /// A player chooses objects.
    Choose(Who, Many, Sel),
    /// A player searches their library for cards.
    Search(Who, Many, Filt),
    /// Shuffles; `true`: the chosen cards of that result stay out of it.
    Shuffle(Who, Option<Sel>),
    /// Puts cards of a library on its top (`true`) or bottom, in any or (`true`) a random order.
    Order(Sel, bool, bool),
    /// Their owners discard these.
    Drop(Sel),
    /// Gives a value a name: the result of the instruction.
    Value(Num),
    /// A player pays a cost, or may.
    Pay(Who, Cost, bool),
    /// Each of these players in turn order, bound to that name.
    Each(Who, usize, Vec<Op>),
    /// Until end of turn, or longer.
    Control(Sel, Who),
    Become(Sel, Change),
    Take(Sel, Option<String>, Many),
    /// Counters players get.
    Give(Who, String, Num),
    Do(Act),
    /// The source becomes attached to it (CR 701.3a).
    Attach(Sel),
    Regenerate(Sel),
    /// Damage to these is prevented this turn: from one source or any, that much or all of it.
    Prevent(Aim, Option<Sel>, Option<Num>),
    /// These are exiled if they would go to a graveyard this turn.
    ExileInstead(Sel),
    /// These instructions are followed as the next end step begins, or as the next turn's upkeep
    /// does (CR 603.7a, 603.7b).
    Later(bool, Vec<Op>),
    /// These come back as the source leaves the battlefield (CR 610.3).
    Return(Sel),
}

/// A characteristic an effect sets or adds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Type(String),
    /// Adds creature or other subtypes, or (`true`) replaces all creature types.
    Subtypes(Vec<String>, bool),
    /// Sets the colours, or (`true`) adds them.
    Colours(Vec<char>, bool),
    Size(Num, Num),
    /// Loses a keyword.
    Without(String),
}

/// A keyword action (CR 701).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Investigate(Num),
    Proliferate(Num),
    Fight(Sel, Sel),
    TapOrUntap(Sel),
    Explore(Sel),
    Amass(String, Num),
    Populate,
    Connive(Sel, Num),
    Monstrosity(Num),
    /// Ends the game: the winner, or a loser.
    Win(Who),
    Monarch(Who),
}

/// Something that is so or not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Compare(Num, String, Num),
    Is(Sel, Filt),
    Not(Box<Cond>),
    All(Vec<Cond>),
    Any(Vec<Cond>),
    YourTurn,
    /// The payment of that result was made.
    Paid(u32),
    /// The source was kicked as it was cast (CR 702.33d).
    Kicked,
    /// One of these players, bound to that name, is so.
    Exists(Who, usize, Box<Cond>),
    /// It is that player's turn.
    TurnOf(Who),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Hand,
    Exile,
    Yard,
    Top,
    Bottom,
    /// Into the library, which is then shuffled.
    Shuffled,
    /// This many from the top.
    Under(i64),
    /// Tapped or not, and whether its owner (not the ability's controller) controls it.
    Field(bool, bool),
}

/// What damage is dealt to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    Players(Who),
    Objects(Sel),
    /// Whatever target word `n` chose.
    Target(usize),
    Several(Vec<Aim>),
}

/// A token's characteristics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub types: Vec<String>,
    pub subtypes: Vec<String>,
    pub supertypes: Vec<String>,
    pub colours: Vec<char>,
    pub size: Option<(i64, i64)>,
    pub keywords: Vec<String>,
    pub tapped: bool,
    /// It has abilities besides its keywords (a way to use it later).
    pub more: bool,
}

/// What a target word may choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Permanent,
    YardCard,
    /// A spell on the stack.
    Spell,
    Player(Who),
    /// A creature, a planeswalker, a battle or a player.
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    pub filter: Filt,
    pub min: i64,
    pub max: i64,
}

/// The ways a modal text can be chosen: how many modes, and what each asks for and does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    pub min: usize,
    /// More modes could be chosen: the choice is ended by a word of its own.
    pub more: bool,
    pub each: Vec<Text>,
}

/// What happened earlier in the turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Past {
    /// Permanents like these were put into a graveyard.
    Died(Box<Filt>),
    /// Permanents one of these players controlled left the battlefield.
    Left(Who),
    Gained(Who),
    Lost(Who),
}

/// What an ability asks for and does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub targets: Vec<Target>,
    pub ops: Vec<Op>,
    /// What must be so for the ability to be activated or to trigger (CR 602.5b, 603.4).
    pub when: Option<Cond>,
}

impl Text {
    /// The same text with its target words numbered from `by`; `None` when it reads its targets
    /// and is not the first.
    pub fn shifted(&self, by: usize) -> Option<Text> {
        (by == 0 || self.targets.is_empty() && !format!("{:?}", self.ops).contains("Target("))
            .then(|| self.clone())
    }
}

impl Filt {
    /// Whether this quality is one the filter asks for.
    pub fn says(&self, f: &Filt) -> bool {
        self == f || matches!(self, Filt::All(all) if all.iter().any(|x| x.says(f)))
    }
}
