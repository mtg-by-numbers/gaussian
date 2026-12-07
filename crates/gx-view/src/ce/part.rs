//! The program input `ce` and `chars` read: base faces, static abilities and
//! layer parts (06 "Algorithms"; 02 owns the full `Face`, routine and filter
//! records, which gx-prog does not hold yet).
//!
//! [`Program`] is the narrow read the layer walk needs. A card definition
//! table implements it; tests implement it over hand-built arrays. A layer
//! part is one layer's effect of one routine part: its layer code, what it
//! does ([`Op`]) and whom it affects ([`Filter`]).

mod codes;
pub use codes::{attach, case_gate, layout, linked, split, static_cond, zone_bit};

mod face;
pub use face::{Face, copy_val, face_down};
mod forward;
mod no_program;
pub use no_program::NoProgram;

mod op;
pub use op::{
    COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_HAND_HOST, COUNT_KEYWORD_SHIFT,
    COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE, COUNT_PLUS_YARD, COUNT_TYPES_NOT_SHIFT,
    COUNT_UNTAPPED, COUNT_YARD, COUNT_YARDS, Filter, Op, Part, Rel, Static,
};

pub mod layer;
pub mod level_src;
mod printed;
pub use printed::printed_counter;
mod program;

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`. The trait body is assembled from the
/// per-area groups under `program/` (invoked at its end) plus the methods
/// below.
pub trait Program {
    /// Face `face` of card `card`, layer 0.
    fn face(&self, card: u16, face: u8) -> Face;
    /// Face-down profile `profile` (11; CR 708.2, 701.58a): 0 the plain 2/2
    /// of 708.2a, `face_down::CLOAK` the 2/2 with ward {2} of 701.58a.
    fn face_down(&self, profile: u8) -> Face {
        Face::of_profile(profile)
    }
    /// The subtype ids of that face (CR 205.3), empty cells 0: the program's
    /// own cells, never in the store (02 "Subtypes in faces"). None by default.
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        let _ = (card, face);
        [0; gx_prog::filter::SUBTYPE_CELLS]
    }
    /// The card types subtype id `id` belongs to, as 02-signature type bits
    /// (CR 205.3g to 205.3q; a creature type is also kindred); 0 by default.
    fn subtype_types(&self, id: u16) -> u16 {
        let _ = id;
        0
    }
    /// The printed name of subtype id `id` (CR 205.3); `None` by default.
    fn subtype_name(&self, id: u16) -> Option<&str> {
        let _ = id;
        None
    }
    /// The static abilities of that face, in printed order. Empty by default.
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        let _ = (card, face);
        &[]
    }
    /// The card's [`layout`] (02-card-def `layout`); a program without one has only normal cards.
    fn layout(&self, card: u16) -> u8 {
        let _ = card;
        layout::NORMAL
    }
    /// The [`split`] bits of split card `card`: fuse (CR 702.102a), aftermath
    /// half (CR 702.127a). Split cards only; zero by default.
    fn split_flags(&self, card: u16) -> u8 {
        let _ = card;
        0
    }
    /// Whether some card has an aftermath half (CR 702.127a); false by default.
    fn has_aftermath(&self) -> bool {
        false
    }
    /// The loop fingerprint's tally caps (04 "Loop detection"); masked by default.
    fn tally_clamp(&self) -> &gx_prog::spell::tally::Clamp {
        &gx_prog::spell::tally::Clamp::MASKED
    }
    /// Whether any card has a non-normal layout (split, flip, double-faced, meld,
    /// Adventurer) or face-down cast ([`Self::has_face_down_cast`]): precomputed.
    fn has_faces(&self) -> bool {
        false
    }
    /// Part `part` of routine `routine`, if a layer part. None by default.
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let _ = (routine, part);
        None
    }
    /// The spell ability of face `face` of card `card` (05; the `Cast` and
    /// `Resolve` frames). None by default.
    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        let _ = (card, face);
        None
    }
    /// The spell whose effect routine is `routine` (`Resolve`). None by default.
    fn spell_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        let _ = routine;
        None
    }
    /// Activated ability `i` of face `face` of card `card`, in printed order
    /// (05; `gx-core`'s `Activate` frame). None by default.
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = (card, face, i);
        None
    }
    /// The activated ability whose effect routine is `routine`. None by default.
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = routine;
        None
    }
    /// Whether any card of the program has a triggered ability: a flag the
    /// program keeps, so a game with none never asks [`trigger`](Self::trigger)
    /// per slot (`trig_index`'s rebuild and quiet test). False by default.
    fn has_triggers(&self) -> bool {
        false
    }
    /// Whether any card of the program has a static ability: a flag the
    /// program keeps, so a game with none never asks [`statics`](Self::statics)
    /// per slot (`ce`'s rebuild and quiet test, CR 604.5, 604.6). True by
    /// default, so a program that keeps no such flag answers every slot.
    fn has_statics(&self) -> bool {
        true
    }
    /// Whether some face has landwalk ([`Face::landwalk`]): the block check
    /// reads faces for it only when this is true (10 "Landwalk"). False by default.
    fn has_landwalk(&self) -> bool {
        false
    }
    /// The program's subtype ids (02 "Subtypes in faces and filters") of
    /// the basic land types Plains, Island, Swamp, Mountain, Forest; 0 for
    /// one the program never names. Read only with [`has_landwalk`](Self::has_landwalk).
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0; 5]
    }
    /// One past the highest subtype id, ids numbered from 1 (02 "Subtypes in
    /// faces and filters"): a creature-type choice walks `1..subtype_id_end()`
    /// (CR 205.3m, 614.1c). 0 by default: no subtype list, no creature type.
    fn subtype_id_end(&self) -> u16 {
        0
    }
    /// The program's subtype id (02 "Subtypes in faces and filters") of
    /// `Siege` (CR 310.12), or `0` when the program names no Siege subtype.
    fn siege_subtype(&self) -> u16 {
        0
    }
    /// The program's subtype id (02 "Subtypes in faces and filters") of
    /// `Role` (CR 111.10j, 704.5z), or `0` when the program names no Role subtype.
    fn role_subtype(&self) -> u16 {
        0
    }
    /// Triggered ability `i` of face `face` of card `card`, in printed
    /// order (08; `trig_index` and the observe step). None by default.
    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
        let _ = (card, face, i);
        None
    }
    /// The triggered ability whose effect routine is `routine` (the pending
    /// row's and stack object's `ability`). None by default.
    fn trigger_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        let _ = routine;
        None
    }
    /// Whether some face has an entry ([`entry`](Self::entry)), so entering
    /// reads none when false (CR 614.1c). False by default.
    fn has_entries(&self) -> bool {
        false
    }
    /// How face `face` of card `card` enters the battlefield (CR 614.1c).
    /// [`gx_prog::enter::Entry::NONE`] by default.
    fn entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
        let _ = (card, face);
        gx_prog::enter::Entry::NONE
    }
    /// The loyalty number printed on face `face` of card `card` (CR 209.1,
    /// 306.5b): the loyalty counters the face enters with, from the same
    /// [`entry`](Self::entry) rows the entering path reads. 0 by default, and
    /// for a face that enters with none.
    fn printed_loyalty(&self, card: u16, face: u8) -> i16 {
        printed_counter(self, card, face, crate::sba_cand::counter::LOYALTY)
    }
    /// The defense number printed on face `face` of card `card` (CR 210.1,
    /// 310.4b): the defense counters the face enters with. 0 by default.
    fn printed_defense(&self, card: u16, face: u8) -> i16 {
        printed_counter(self, card, face, crate::sba_cand::counter::DEFENSE)
    }
    /// The seat that puts the counters an entering object receives as it
    /// enters (CR 122.6, 122.6a): the controller it enters under, named on the
    /// counter row the entry stages, so "whenever you put counters" hears that player.
    fn entry_counter_seat(&self, ctl: u8, owner: u8) -> u8 {
        let _ = owner;
        ctl
    }
    /// Whether some face grants entering counters to other permanents its
    /// controller puts onto the battlefield ([`entry_grants`](Self::entry_grants);
    /// CR 614.1c, 614.12). False by default, so entering pays one flag test
    /// per batch when no card grants them.
    fn has_entry_grants(&self) -> bool {
        false
    }
    /// The entering-counter grants face `face` of card `card` applies to
    /// *other* permanents its controller puts onto the battlefield (CR 614.1c,
    /// 614.12, 122.6). Empty by default.
    fn entry_grants(&self, card: u16, face: u8) -> &[gx_prog::enter::Grant] {
        let _ = (card, face);
        &[]
    }
    /// Card `card`'s colour identity, WUBRG bits, as a commander (CR
    /// 903.4; the w10-cmdr brief fills it). 0 by default.
    fn identity(&self, card: u16) -> u8 {
        let _ = card;
        0
    }
    /// Whether any static's scope carries a program filter (computed when the
    /// program is built). False keeps the layer walk on its five tests alone
    /// (the w7-filters brief fills it).
    fn has_part_filters(&self) -> bool {
        false
    }
    /// The program filter of part `part` of static routine `routine`, beside
    /// the five tests of `Part::filter` (06 "Static scopes"; CR 611.3a).
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        let _ = (routine, part);
        None
    }
    /// Whether any counted P/T part counts untapped objects
    /// ([`COUNT_UNTAPPED`](crate::ce::part::COUNT_UNTAPPED)); false keeps a
    /// tap-only refresh on the status patch (CR 110.5, 604.3).
    fn has_count_status(&self) -> bool {
        false
    }
    /// Intervening "if" condition of triggered ability `routine` (CR 603.4).
    /// [`gx_prog::spell::Cond::NONE`] by default.
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        let _ = routine;
        gx_prog::spell::Cond::NONE
    }
    /// The two members of `routine`'s compound `trigger_cond`
    /// (`cond::ANY_OF`, `ALL_OF`; CR 603.4); `Cond::NONE` twice by default.
    fn trigger_cond_members(&self, _routine: u16) -> [gx_prog::spell::Cond; 2] {
        [gx_prog::spell::Cond::NONE; 2]
    }
    /// Whether some face has a characteristic-defining ability
    /// ([`cda`](Self::cda); CR 604.3): the layer walk reads none when false. False by default.
    fn has_cda(&self) -> bool {
        false
    }
    /// The characteristic-defining abilities of face `face` of card `card`
    /// (CR 604.3, 613.3; the w11-cda brief fills it). None by default.
    fn cda(&self, card: u16, face: u8) -> &[gx_prog::cda::Cda] {
        let _ = (card, face);
        &[]
    }
    /// The synthetic cost ability whose routine is `routine`, run to pay a
    /// cost an instruction makes (CR 118.1; the w11-pay brief fills it). None by default.
    fn cost_ability(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = routine;
        None
    }
    /// Whether any static or effect changes a rule of the game ([`layer::RULES`]
    /// parts): a fact of the program, so the layer walk runs no rules sweep
    /// and combat reads no rule bit when false (CR 613.11). False by default.
    fn has_rules(&self) -> bool {
        false
    }
    /// Whether any static carries [`static_cond::UNLESS_OTHER_POWER`]: combat
    /// reads nothing more for a candidate when false (CR 508.1c, 509.1b). False by default.
    fn has_unless_rules(&self) -> bool {
        false
    }
    /// Whether any face carries a combat requirement or cost check
    /// ([`combat_checks`](Self::combat_checks)): a fact of the program, so
    /// combat reads nothing when false (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f).
    /// False by default.
    fn has_combat_checks(&self) -> bool {
        false
    }
    /// The combat requirement and cost checks of face `face` of card `card`
    /// (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f). Empty by default.
    fn combat_checks(&self, card: u16, face: u8) -> &[gx_prog::combat::Check] {
        let _ = (card, face);
        &[]
    }
    /// Whether any face carries a player rule
    /// ([`player_rules`](Self::player_rules)): a fact of the program, so the
    /// readers (maximum hand size, the land limit, cast timing, player
    /// hexproof) read nothing when false (CR 402.2, 305.2, 601.3e, 702.11c). False by default.
    fn has_player_rules(&self) -> bool {
        false
    }
    /// Whether any face carries a play permission, a player rule of kind
    /// `PLAY_FROM_TOP`, `CAST_FROM_HAND_FREE` or `PLAY_FROM_GRAVE_PER_TYPE`
    /// (CR 601.3): a fact of the program, so a program with none pays one
    /// flag test in the cast listing and never walks the battlefield for
    /// them. False by default.
    fn has_play_permits(&self) -> bool {
        false
    }
    /// The player rules of face `face` of card `card` (CR 402.2, 305.2,
    /// 601.3e, 702.11c). Empty by default.
    fn player_rules(&self, card: u16, face: u8) -> &[gx_prog::player_rule::PlayerRule] {
        let _ = (card, face);
        &[]
    }
    /// Whether face `face` of card `card` can't be countered (CR 101.2): a
    /// property of the card, not of a player, read by the `COUNTER` op. False by default.
    fn cant_be_countered(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether subtype `id` is a creature type for changeling and
    /// `ALL_CREATURE_TYPES` (CR 205.3m, 702.73a). Consults [`Self::subtype_types`]
    /// when non-zero; falls back to excluding basic land subtypes otherwise.
    fn is_creature_subtype(&self, id: u16) -> bool {
        printed::creature_subtype(self, id)
    }
    /// Whether the triggered ability whose effect routine is `routine` is a
    /// "one or more" batch trigger (CR 603.2c): fires once per event batch and
    /// carries its matching event subjects to the `Resolve` frame. False by
    /// default.
    fn trigger_batch(&self, routine: u16) -> bool {
        let _ = routine;
        false
    }
    /// Whether any face carries a conditional static ability ([`static_cond`], CR 726.5).
    fn has_static_conds(&self) -> bool {
        false
    }
    /// Condition code ([`static_cond`]) for static `i` of `(card, face)` (CR 726.5).
    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        static_cond::NONE
    }
    /// Whether any face carries a dynamic static condition (a
    /// [`static_cond`] code at or above [`static_cond::DYNAMIC`] other than
    /// [`static_cond::UNLESS_OTHER_POWER`], CR 611.3a): then `ce` rebuilds
    /// whenever any slot is dirty, and is refreshed on every pull that
    /// refreshes `chars`. Implies [`Self::has_static_conds`].
    fn has_dynamic_static_conds(&self) -> bool {
        false
    }
    /// Argument `(type_mask, n)` of static `i`'s condition on `(card, face)`:
    /// for [`static_cond::CONTROLS_AT_LEAST`], a card-type mask in
    /// [`Face::types`]' bit order and the count needed (CR 611.3a).
    fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
        let _ = (card, face, i);
        (0, 0)
    }
    /// The filter a [`static_cond::CONTROLS_AT_LEAST`] count of static `i` on `(card, face)` also
    /// tests ("as long as you control a [filter]", CR 611.3a, 109.4); `None`: the type mask alone.
    fn static_cond_filter(&self, _c: u16, _f: u8, _i: u8) -> Option<&gx_prog::filter::Filter> {
        None
    }
    /// Whether any face carries Ascend on a permanent (CR 702.131b).
    fn has_ascend(&self) -> bool {
        false
    }
    /// Sorted, distinct face/half name ids of cards present in the game (CR 201.4, 709.4a).
    fn choosable_names(&self) -> &[u32] {
        &[]
    }
    /// Number of card names legal to name (CR 201.4): ids `1..=name_count` of the release table (0 is the no-name sentinel).
    fn name_count(&self) -> u32 {
        0
    }
    program::levels::items!();
    program::protection::items!();
    program::repl::items!();
    program::counters::items!();
    program::casting::items!();
    program::mana::items!();
    program::zones::items!();
    program::modes::items!();
}
