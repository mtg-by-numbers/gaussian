//! Which buffer a capacity stall names (03 "Undo marks", D6).

/// Which capacity ran out.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Capacity {
    /// The mark buffer's record bytes (`CapacityExceeded{undo}`, D6).
    Undo,
    /// The four-deep mark stack.
    Marks,
    /// One record's prior bytes or keep events (at most 255).
    Record,
    /// The caller's keep output is shorter than the keep records to re-emit.
    KeepOut,
    /// The counter spill pool (01, "counter cell": a fourth kind past the inline cells).
    Counters,
    /// The control stack's `6 x S` frame bytes, or its depth (04, D7).
    Frames,
    /// The turn plan's eight inserted steps or eight queued extra turns (04, CR 500.7 to 500.10).
    TurnPlan,
    /// Every slot is live: a new object (a token, a copy, an ability on the
    /// stack) has no free slot (01 "Failure modes": more than S objects).
    Slots,
    /// A mana pool's 12 unit cells or a cell's u16 count (05 "Data",
    /// CR 106.6), or the targets pool (05).
    Pool,
    /// A slot's u16 incarnation would wrap, so an old ObjRef would resolve again (01 "Failure modes", CR 400.7).
    Incarnation,
    /// A derived view's pool ran out (06 "Cost and allocation"); `need` is
    /// the view's id.
    View,
    /// The patch pool ran out or a patch's `refs` count reached 255 (11 "Patch lifetime").
    Patch,
    /// The pile pool ran out (11 "Failure modes", CR 713, 731).
    Pile,
    /// A transition's staged rows (`Scratch`'s event batch or the
    /// replacement staging) are full (03 "Event batches", 07).
    Staging,
    /// One keep record's events or words are over `MAX_PRIOR` (03 "Undo marks", CR 734.1).
    KeepRecord,
    /// The link pool has no free row (01, links).
    Links,
    /// A copy's lasting-information row would hold more than 254 references.
    CopyRefs,
    /// The combat rows (combatants or block pairs) are full (10).
    CombatRows,
    /// The trigger mark rows are full (08).
    TrigRecords,
    /// The pending-trigger rows are full (08).
    Pending,
    /// The delayed-trigger rows are full (08).
    Delayed,
    /// The last-known-information rows are full, or one row's references are (08, CR 400.7).
    Lki,
    /// The hold slots of one trigger group are full (08).
    GroupHold,
    /// A free-row bitmap word is out of range (08).
    FreeWords,
    /// One batch of events matched more pending triggers than `trigger::MAX_MATCHES` (08, CR 603.3).
    Matches,
    /// A trigger put on the stack has no free object slot (08, CR 603.3).
    TrigSlot,
    /// A decision's list is longer than `u16::MAX - 1` entries (04).
    ListSize,
    /// One transition stages more rows than the staged batch holds (03, 04).
    StagedRows,
    /// The rows a leaving permanent sets off are more than the leave buffer holds (04, CR 400.7).
    LeaveRows,
    /// The state-based-action rows are more than the buffer holds (09, CR 704).
    SbaRows,
    /// The typed-mana places of one ability are full (05, CR 106).
    TypedMana,
    /// The merged special-action listing is full (04, CR 116.2).
    Listing,
    /// More "tapped for mana" rows heard one tap than one run holds (05, CR 605.3b).
    ManaRun,
    /// The replacement staging is full (07).
    ReplStaging,
    /// An op of a routine found the staging full (05): the op index is not kept.
    ExecStaging,
    /// Every tag for an extra turn that a delayed trigger waits for is taken (04, CR 500.7, 603.7a).
    TurnTags,
    /// A number a player may choose is larger than the routine that asks can keep (CR 608.2d).
    ChosenNumber,
    /// Every sticker row is taken: more than eight stickers a player on objects at once (15, CR 123.3).
    Stickers,
}

impl Capacity {
    /// The buffer's name, as a stall report and the pair runner's count show it.
    pub const fn name(self) -> &'static str {
        match self {
            Capacity::Undo => "undo",
            Capacity::Marks => "marks",
            Capacity::Record => "record",
            Capacity::KeepOut => "keep-out",
            Capacity::Counters => "counters",
            Capacity::Frames => "frames",
            Capacity::TurnPlan => "turn-plan",
            Capacity::Slots => "slots",
            Capacity::Pool => "pool",
            Capacity::Incarnation => "incarnation",
            Capacity::View => "view",
            Capacity::Patch => "patch",
            Capacity::Pile => "pile",
            Capacity::Staging => "staging",
            Capacity::KeepRecord => "keep-record",
            Capacity::Links => "links",
            Capacity::CopyRefs => "copy-refs",
            Capacity::CombatRows => "combat-rows",
            Capacity::TrigRecords => "trig-records",
            Capacity::Pending => "pending",
            Capacity::Delayed => "delayed",
            Capacity::Lki => "lki",
            Capacity::GroupHold => "group-hold",
            Capacity::FreeWords => "free-words",
            Capacity::Matches => "matches",
            Capacity::TrigSlot => "trig-slot",
            Capacity::ListSize => "list-size",
            Capacity::StagedRows => "staged-rows",
            Capacity::LeaveRows => "leave-rows",
            Capacity::SbaRows => "sba-rows",
            Capacity::TypedMana => "typed-mana",
            Capacity::Listing => "listing",
            Capacity::ManaRun => "mana-run",
            Capacity::ReplStaging => "repl-staging",
            Capacity::ExecStaging => "exec-staging",
            Capacity::TurnTags => "turn-tags",
            Capacity::ChosenNumber => "chosen-number",
            Capacity::Stickers => "stickers",
        }
    }
}
