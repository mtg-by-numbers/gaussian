//! The frame kinds of the control stack (04 "Frames").

/// A frame kind: the frame header's `kind` byte, an index into 04's frame
/// table in table order, then 15's reserved kinds appended after the last
/// (15 "Reserved frame kinds", D23).
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FrameKind {
    /// Start, mulligans, loop ring (CR 103, 104); always the bottom frame.
    Game = 0,
    /// Turn number, active seat (CR 500).
    Turn = 1,
    /// Step, phase, cleanup repeat (CR 500 to 514).
    Step = 2,
    /// Pass counter (CR 117).
    Priority = 3,
    /// Casting a spell (CR 601.2; 05).
    Cast = 4,
    /// Activating an ability (CR 602.2; 05).
    Activate = 5,
    /// Resolving a stack object (CR 608; 05).
    Resolve = 6,
    /// One player choice inside another frame.
    Choose = 7,
    /// Putting pending triggers on the stack (CR 603.3; 08).
    TriggerOrder = 8,
    /// One SBA check (CR 704; 09, D21).
    Sba = 9,
    /// A replacement choice over a staged batch (CR 616.1; 07).
    Replace = 10,
    /// One attacker per action (CR 508; 10, D16).
    DeclareAttackers = 11,
    /// One blocker per action, per defending seat (CR 509; 10).
    DeclareBlockers = 12,
    /// Combat damage assignment (CR 510; 10).
    CombatDamage = 13,
    /// A subgame (CR 730; 15, reserved).
    Subgame = 14,
    /// Grand Melee (CR 807; 15, reserved).
    Melee = 15,
}

impl FrameKind {
    /// Every kind, in table order.
    pub const ALL: [Self; 16] = [
        Self::Game,
        Self::Turn,
        Self::Step,
        Self::Priority,
        Self::Cast,
        Self::Activate,
        Self::Resolve,
        Self::Choose,
        Self::TriggerOrder,
        Self::Sba,
        Self::Replace,
        Self::DeclareAttackers,
        Self::DeclareBlockers,
        Self::CombatDamage,
        Self::Subgame,
        Self::Melee,
    ];

    /// The kind with this header byte.
    pub const fn from_u8(v: u8) -> Option<Self> {
        match Self::ALL.split_at_checked(v as usize) {
            Some((_, rest)) => match rest.first() {
                Some(k) => Some(*k),
                None => None,
            },
            None => None,
        }
    }

    /// Whether frames of this kind pose decisions themselves (04 frame table).
    pub const fn poses(self) -> bool {
        matches!(
            self,
            Self::Game
                | Self::Priority
                | Self::Resolve
                | Self::Choose
                | Self::TriggerOrder
                | Self::Replace
                | Self::Sba
                | Self::Cast
                | Self::DeclareAttackers
                | Self::DeclareBlockers
        )
    }
}

/// What a posed decision asks, past its [`super::DecisionKind`]: the kind
/// says it all for priority, declarations, mulligans and trigger order, and
/// a `Choose` decision names which choice it is (04 "Decisions"). It is read
/// from the posing frame's kind, stage and choice byte when the decision is
/// read, so the store holds nothing new and a caller tells a mana window
/// from a target without listing either (search-sim "Findings for the
/// engine API").
#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Topic {
    /// The decision kind says it all.
    Plain = 0,
    /// A cast's mana window (CR 601.2g): `MANA` codes, `DONE` once payable.
    Mana = 1,
    /// One target (CR 601.2c): seats, then slots + 16, ascending.
    Target = 2,
    /// A mode, an X or a divided share (CR 601.2b, 601.2d).
    Announce = 3,
    /// Cards from a hand (CR 701.9).
    Hand = 4,
    /// Permanents the chooser controls (CR 701.21).
    Permanent = 5,
    /// Yes or no (an optional action).
    YesNo = 6,
    /// Which replacement or prevention effect applies (CR 616.1).
    Replacement = 7,
    /// A state-based choice: the legend rule or a commander's return (CR
    /// 704.5j, 903.9a).
    StateBased = 8,
    /// Cards of a library (CR 701.23a, 701.22a): a search's finds, a scry's
    /// or surveil's cards; an object pick by slot, as a hand pick is.
    Library = 9,
}

/// The [`Topic`] of a decision posed by a frame of `kind` at stage `pc`;
/// `ckind` is a `Choose` frame's choice byte (unread for other kinds).
pub const fn topic_of(kind: FrameKind, pc: u16, ckind: u8) -> Topic {
    use super::cast::stage;
    use super::choose::kind as ck;
    match kind {
        FrameKind::Cast => match pc {
            stage::MANA => Topic::Mana,
            stage::TARGETS => Topic::Target,
            stage::ANNOUNCE | stage::DIVIDE => Topic::Announce,
            // CR 601.2h: an alternative cost's tap or a kick's sacrifice picks
            // permanents the caster controls (`cast::costs`), as an
            // activation's cost stage does.
            // CR 702.180b: so does the creature tapped for harmonize.
            stage::COSTS | stage::TOTAL => Topic::Permanent,
            _ => Topic::Plain,
        },
        FrameKind::Choose => match ckind & 0x0f {
            ck::HAND => Topic::Hand,
            ck::PERMANENT | ck::OBJECT => Topic::Permanent,
            ck::LIBRARY | ck::SET => Topic::Library,
            ck::YES_NO | ck::FLOW | ck::PAY => Topic::YesNo,
            _ => Topic::Plain,
        },
        FrameKind::Replace => Topic::Replacement,
        FrameKind::Sba => Topic::StateBased,
        // CR 603.3c, 700.2a: a modal trigger's mode, chosen as it is put
        // (`targets::MODE_PC`), then its targets (603.3d, `targets::BASE` up)
        // and any divided shares (601.2d, `targets::DIVIDE_BASE` up).
        FrameKind::TriggerOrder
            if pc == super::trigger::targets::MODE_PC
                || pc >= super::trigger::targets::DIVIDE_BASE =>
        {
            Topic::Announce
        }
        FrameKind::TriggerOrder if pc >= super::trigger::targets::BASE => Topic::Target,
        FrameKind::Activate if pc == super::activate::stage::TARGETS => Topic::Target,
        FrameKind::Activate
            if matches!(
                pc,
                super::activate::stage::ANNOUNCE
                    | super::activate::stage::MODE
                    | super::activate::stage::DIVIDE
            ) =>
        {
            Topic::Announce
        }
        FrameKind::Activate if pc == super::activate::stage::MANA => Topic::Mana,
        FrameKind::Activate if pc == super::activate::stage::COSTS => Topic::Permanent,
        FrameKind::DeclareAttackers => attack_topic(pc),
        FrameKind::DeclareBlockers
            if matches!(
                pc,
                super::combat::block::pc::MANA | super::combat::block::pc::ASK
            ) =>
        {
            Topic::Mana
        }
        _ => Topic::Plain,
    }
}

/// The topic of a `DeclareAttackers` frame at stage `pc`: the cost mana window
/// (CR 508.1i), the exert yes or no (CR 508.1g), the enlist pick (CR 702.154a).
const fn attack_topic(pc: u16) -> Topic {
    use super::combat::attack::pc as at;
    match pc {
        at::MANA => Topic::Mana,
        at::EXERT => Topic::YesNo,
        at::ENLIST => Topic::Permanent,
        _ => Topic::Plain,
    }
}
