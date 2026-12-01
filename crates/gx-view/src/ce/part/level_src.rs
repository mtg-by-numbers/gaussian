//! The lists of a face whose records are Class level gated one by one
//! (`Program::record_min_level`, CR 717.2a). Statics, triggers and activated
//! abilities have their own hooks.

/// A face's cost modifiers (`Program::cost_mods`).
pub const COST_MOD: u8 = 0;
/// A face's characteristic-defining abilities (`Program::cda`).
pub const CDA: u8 = 1;
/// A face's casting records (`Program::casting`).
pub const CASTING: u8 = 2;
/// A face's entry (`Program::entry`; record 0).
pub const ENTRY: u8 = 3;
