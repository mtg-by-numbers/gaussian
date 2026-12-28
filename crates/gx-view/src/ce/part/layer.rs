//! Layer and sublayer codes (06 "Layers and sublayers", CR 613.1, 613.4),
//! the `layer` byte of `CeRecord` and `CeEntry`, in walk order.

/// 1a: copy effects (CR 613.2a; 11 "Sublayers 1a and 1b").
pub const L1A: u8 = 1;
/// 1b: face-down profiles (CR 613.2b). Not built.
pub const L1B: u8 = 2;
/// 2: control (CR 613.1b).
pub const L2: u8 = 3;
/// 3: text (CR 613.1c): the names an effect sets alone (612.8). Its entries sort before layer 4's and
/// ride that layer's sweep, so the walk has no pass for them.
pub const L3: u8 = 4;
/// 4: types (CR 613.1d).
pub const L4: u8 = 5;
/// 5: colours (CR 613.1e).
pub const L5: u8 = 6;
/// 6: abilities (CR 613.1f).
pub const L6: u8 = 7;
/// 7a: characteristic-defining P/T (CR 613.4a).
pub const L7A: u8 = 8;
/// 7b: set P/T (CR 613.4b).
pub const L7B: u8 = 9;
/// 7c: modify P/T (CR 613.4c).
pub const L7C: u8 = 10;
/// 7d: switch P/T (CR 613.4d).
pub const L7D: u8 = 11;
/// Player effects (CR 613.10): a record of no object, read by the readers of player rules and
/// never by the walk.
pub const PLAYER: u8 = 12;
/// Rules effects (CR 613.11): the walk's last sweep, run when the
/// program has a rule (`Program::has_rules`).
pub const RULES: u8 = 13;
/// Every layer the walk runs, in order.
pub const WALK: [u8; 8] = [L2, L4, L5, L6, L7A, L7B, L7C, L7D];
/// Whether the walk applies parts of this layer (1b is not
/// built as entries: it is the store's face-down profile, 11).
/// 1a runs before [`WALK`], over the leading entries only (they sort
/// first), so a game with no copy effect pays one entry read.
pub const fn built(l: u8) -> bool {
    matches!(
        l,
        L1A | L2 | L3 | L4 | L5 | L6 | L7A | L7B | L7C | L7D | RULES
    )
}
