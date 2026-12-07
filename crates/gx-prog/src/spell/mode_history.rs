//! `gx-prog::spell::mode_history`: how long a modal trigger remembers the modes
//! chosen for its source, a mode so remembered not being offered again:
//! "choose one that hasn't been chosen [this turn]" (CR 700.2b, 603.3c;
//! `Program::mode_history`).

/// Every mode is offered: no memory.
pub const NONE: u8 = 0;
/// The modes chosen this turn are not offered.
pub const THIS_TURN: u8 = 1;
/// The modes chosen this game (for this object, CR 400.7) are not offered.
pub const THIS_GAME: u8 = 2;
