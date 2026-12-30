//! `gx-ir::effect::counter`: [`Counter`], moved out of [`super`] (the file-length cap).

mod names;
pub use names::{
    KEYWORD_COUNTERS, PLAIN_COUNTER_BASE, PLAIN_COUNTER_END, PLAIN_COUNTER_HIGH, PLAIN_COUNTERS,
    RARE_COUNTERS, RARE_PLACES, plain_counter_id,
};

/// A counter kind (CR 122.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Counter {
    /// +1/+1 (CR 122.1a).
    PlusOne,
    /// -1/-1 (CR 122.1a).
    MinusOne,
    /// Stun (CR 122.1d).
    Stun,
    /// Page (CR 122.1: a counter with no rules meaning of its own).
    Page,
    // SEAM-LAY-1 (LAY-S1, seam 12-04)
    /// Lore (CR 122.1, 715.3): a Saga's progress.
    Lore,
    // SEAM-LAY-1 (LAY-X1, seam 12-04)
    /// Level (CR 122.1, 711.2): a leveler's progress.
    Level,
    /// Charge (CR 122.1: a counter with no rules meaning of its own; a
    /// Spacecraft's station counters are charge counters, 722.2).
    Charge,
    // M1P-0b (seam M1P)
    /// Gold (CR 122.1: no rules meaning of its own).
    Gold,
    /// Soul (CR 122.1: no rules meaning of its own).
    Soul,
    /// Incubation (CR 122.1: no rules meaning of its own).
    Incubation,
    /// Fellowship (CR 122.1: no rules meaning of its own).
    Fellowship,
    /// Divinity (CR 122.1: no rules meaning of its own).
    Divinity,
    /// Revival (CR 122.1: no rules meaning of its own).
    Revival,
    /// Wish (CR 122.1: no rules meaning of its own).
    Wish,
    /// Bait (CR 122.1: no rules meaning of its own).
    Bait,
    /// Stash (CR 122.1: no rules meaning of its own).
    Stash,
    /// Loyalty (CR 122.1, 306.5b).
    Loyalty,
    // SB-PLAIN (single-blocker run 11)
    /// A counter with no rules meaning of its own (CR 122.1), named by its
    /// index in [`PLAIN_COUNTERS`].
    Plain(u8),
    // SB-KWCOUNTER (single-blocker run 12)
    /// A keyword counter (CR 122.1b): its object has the keyword while it
    /// has the counter, named by its index in [`KEYWORD_COUNTERS`].
    Keyword(u8),
    // #3950 (D-LABEL append)
    /// Poison (CR 122.1f, 704.5c): a player counter.
    Poison,
    /// Defense (CR 122.1, 310.4b).
    Defense,
    // #4986 (D-LABEL append)
    /// Energy (CR 107.14, 122.1): a player counter.
    Energy,
    // SIGN: #4969 part 1 (D-LABEL append)
    /// Time (CR 122.1, 702.63a, 702.62a): vanishing and suspend count down with
    /// them.
    Time,
    // #5626 (D-LABEL append)
    /// Non-±1/±1 power/toughness counter (CR 122.1a, 613.4c), named by its
    /// `gx-view` counter-pool id (`0x70..=0x7E`).
    Pt(u8),
    // SIGN: gx-d99c #4390 (appended)
    /// Every kind an object or player has. `Effect::CountersWhole` takes each by its own number
    /// (CR 701.10e); a put of `n` puts `n` more of each kind that is there (CR 122.1).
    EachKind,
    // SIGN: gx-d99c #7309 (appended)
    /// Shield (CR 122.1c): removed in place of a destruction or damage.
    Shield,
    // SIGN: gx-d99c #7309 (appended)
    /// Finality (CR 122.1h): its permanent is exiled in place of going to a graveyard.
    Finality,
    // #7309 (appended)
    /// Hone (CR 122.1j): an Equipment gives the creature it is attached to +1/+0 for each.
    Hone,
    // #7309 (appended)
    /// Rad (CR 122.1i): a player counter.
    Rad,
    /// Experience (CR 122.1): a player counter with no rules meaning of its own.
    Experience,
    /// A ticket (CR 107.17): a player counter that pays for stickers.
    Ticket,
    /// A counter with no rules meaning of its own (CR 122.1) that few cards use, named by its index in
    /// [`RARE_COUNTERS`]. Each program gives the ones its cards name a number.
    Rare(u8),
}

impl Counter {
    /// Whether only a player has this kind (CR 122.1, 122.1f, 122.1g, 122.1i).
    pub const fn on_player(self) -> bool {
        matches!(
            self,
            Self::Poison | Self::Energy | Self::Rad | Self::Experience | Self::Ticket
        )
    }
}

/// One counter of a kind that the controller picks, as the spell or ability resolves, among
/// those on one object or player (CR 122.1, 608.2d). With one kind there it is that one, with
/// none nothing happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PickedCounter {
    /// What the counters are on.
    pub on: CounterHolder,
    /// What happens to one counter of the kind.
    pub act: CounterAct,
}

/// Counters of which the controller picks how many, for each object and each kind there, as the spell or ability
/// resolves (CR 122.1, 107.1, 608.2d).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PickedCounters {
    /// The objects they are on.
    pub from: crate::filter::ObjSet,
    /// Where they are moved (CR 122.5); `None` removes them.
    pub to: Option<crate::filter::ObjSet>,
    /// The one kind meant, or `None` for any kinds.
    pub kind: Option<Counter>,
    /// "Up to" how many in all, or `None` for any number.
    pub most: Option<crate::value::Value>,
}

/// A number of counters that the controller shares out among any number of objects as the spell or ability
/// resolves, at least one for each object chosen (CR 608.2d, 601.2d). Nothing is targeted.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SharedCounters {
    /// The objects they may be put on.
    pub on: crate::filter::ObjSet,
    /// Their kind.
    pub kind: Counter,
    /// How many in all.
    pub total: crate::value::Value,
    /// The one object among them that gets at least one, if it is there.
    pub always: Option<crate::filter::ObjRef>,
}

/// What counters are on (CR 122.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CounterHolder {
    /// An object.
    Object(crate::filter::ObjRef),
    /// A player.
    Player(crate::filter::PlayerRef),
}

/// What a [`PickedCounter`] does with its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CounterAct {
    /// Another counter of the kind is put on the same object or player.
    Another,
    /// One counter of the kind is removed.
    Remove,
    /// One counter of the kind moves onto this object (CR 122.5).
    Move(crate::filter::ObjRef),
    /// One counter of the kind is put on this object, if it has none of that kind (CR 122.1).
    Missing(crate::filter::ObjRef),
}
