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
    /// A subgame (CR 729; 15, reserved).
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
