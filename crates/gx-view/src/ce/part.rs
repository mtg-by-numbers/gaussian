//! The program input `ce` and `chars` read: base faces, static abilities and
//! layer parts (06 "Algorithms"; 02 owns the full `Face`, routine and filter
//! records, which gx-prog does not hold yet).
//!
//! [`Program`] is the narrow read the layer walk needs. A card definition
//! table implements it; tests implement it over hand-built arrays. A layer
//! part is one layer's effect of one routine part: its layer code, what it
//! does ([`Op`]) and whom it affects ([`Filter`]).

mod codes;
pub use codes::{attach, case_gate, layout, split, static_cond, zone_bit};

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

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`.
/// The amount of counter kind `kind` face `face` of card `card` enters with
/// (CR 122.6): a planeswalker's printed loyalty (CR 306.5b) or a battle's
/// printed defense (CR 310.4b), as its [`Program::entry`] rows hold it. 0 for
/// a face that enters with none.
pub fn printed_counter<P: Program + ?Sized>(p: &P, card: u16, face: u8, kind: u8) -> i16 {
    let e = p.entry(card, face);
    for (id, n) in e.counters {
        if id != 0 && id == kind {
            return i16::from(n);
        }
    }
    0
}

pub trait Program {
    /// Face `face` of card `card`, layer 0.
    fn face(&self, card: u16, face: u8) -> Face;
    /// Face-down profile `profile` (11: a program row of kind face-down
    /// profile; CR 708.2, 701.58a). Profile 0 is the plain 2/2 of 708.2a;
    /// profile 1 (`face_down::CLOAK`) is the 2/2 with ward {2} of 701.58a.
    fn face_down(&self, profile: u8) -> Face {
        if profile == face_down::CLOAK {
            Face::FACE_DOWN_CLOAK
        } else {
            Face::FACE_DOWN
        }
    }
    /// The subtype ids of that face (CR 205.3), empty cells 0: the
    /// program's own cells, never copied into the store (02 "Subtypes in
    /// faces and filters"). None by default.
    fn subtypes(&self, card: u16, face: u8) -> gx_prog::filter::Subtypes {
        let _ = (card, face);
        [0; gx_prog::filter::SUBTYPE_CELLS]
    }
    /// The card types subtype id `id` belongs to, as 02-signature type bits
    /// (CR 205.3g to 205.3q; a creature type is also a kindred type); 0 for
    /// an id no list names, which is the default (a program with no subtype
    /// lists has none to strip or keep).
    fn subtype_types(&self, id: u16) -> u16 {
        let _ = id;
        0
    }
    /// The static abilities of that face, in printed order. Empty by default.
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        let _ = (card, face);
        &[]
    }
    /// The card's [`layout`] (02-card-def `layout`); a program without
    /// one has only normal cards.
    fn layout(&self, card: u16) -> u8 {
        let _ = card;
        layout::NORMAL
    }
    /// The [`split`] bits of split card `card`: fuse (CR 702.102a) and which half
    /// has aftermath (CR 702.127a). Read for a split card only; zero by default.
    fn split_flags(&self, card: u16) -> u8 {
        let _ = card;
        0
    }
    /// Whether some card has an aftermath half (CR 702.127a): false skips the
    /// graveyard walk for it. False by default.
    fn has_aftermath(&self) -> bool {
        false
    }
    /// Whether any card has a non-normal layout (split, flip, double-faced,
    /// meld, Adventurer) or face-down cast ([`Self::has_face_down_cast`]):
    /// precomputed when built so false skips face work (11 "Built decisions").
    fn has_faces(&self) -> bool {
        false
    }
    /// Part `part` of routine `routine`, if it is a layer part. None by default.
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let _ = (routine, part);
        None
    }
    /// The spell ability of face `face` of card `card` (05; `gx-core`'s
    /// `Cast` and `Resolve` frames). None by default: a program with no
    /// spells.
    fn spell(&self, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
        let _ = (card, face);
        None
    }
    /// The spell whose effect routine is `routine` (the `Resolve` frame
    /// reads the stack object's routine id). None by default.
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
    /// The activated ability whose effect routine is `routine` (the
    /// `Resolve` frame of an activated ability). None by default.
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
    /// Whether any card has two or more `{T}`-only mana abilities (precomputed
    /// so false counts only each source's first ability; 05 "Mana potential").
    fn has_flex_mana(&self) -> bool {
        false
    }
    /// Whether any card has a "tapped for mana" trigger (CR 106.12a,
    /// precomputed): false, the engine's tap-for-mana hook and the mana
    /// potential's extra term cost one flag test and nothing else.
    fn has_mana_trigger(&self) -> bool {
        false
    }
    /// Whether some face has landwalk ([`Face::landwalk`]): the block check
    /// reads faces for it only when this is true (10 "Landwalk"). False by
    /// default.
    fn has_landwalk(&self) -> bool {
        false
    }
    /// The program's subtype ids (02 "Subtypes in faces and filters") of
    /// the basic land types Plains, Island, Swamp, Mountain, Forest; 0 for
    /// one the program never names. Read only with [`has_landwalk`](Self::has_landwalk).
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0; 5]
    }
    /// One past the highest subtype id the program numbers, ids being
    /// numbered from 1 (02 "Subtypes in faces and filters"), so a choice
    /// over creature types walks `1..subtype_id_end()` (CR 205.3m, 614.1c).
    /// 0 by default: a program with no subtype list offers no creature type.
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
    /// Whether some face has an entry ([`entry`](Self::entry)): a fact of
    /// the program, so entering reads no entry when false (the w10-enter
    /// brief fills it; CR 614.1c). False by default.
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
    /// counter row the entry stages, so "whenever you put counters" hears that
    /// player.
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
    /// Whether any card of the program has hybrid or Phyrexian pips in its
    /// optional side-list (CR 107.4e, 107.4f). False by default, so ordinary
    /// programs never read [`flex_pips`](Self::flex_pips).
    fn has_flex_pips(&self) -> bool {
        false
    }
    /// Optional side-list of hybrid and Phyrexian mana symbols for face `face`
    /// of card `card` (CR 107.4e, 107.4f, 118.13). Empty for ordinary cards.
    fn flex_pips(&self, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
        let _ = (card, face);
        &[]
    }
    /// Whether some face changes what spells cost
    /// ([`cost_mods`](Self::cost_mods)): a fact of the program, so casting
    /// reads no modifier when false (the w10-costred brief fills it; CR
    /// 601.2f). False by default.
    fn has_cost_mods(&self) -> bool {
        false
    }
    /// The cost modifiers of face `face` of card `card` (CR 601.2f; the
    /// w10-costred brief fills it). None by default.
    fn cost_mods(&self, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
        let _ = (card, face);
        &[]
    }
    /// Whether any static's scope carries a program filter (computed when the
    /// program is built). False keeps the layer walk on its five tests alone
    /// (the w7-filters brief fills it).
    fn has_part_filters(&self) -> bool {
        false
    }
    /// The program filter of part `part` of static routine `routine`, beside
    /// the five tests of `Part::filter` (06 "Static scopes"; CR 611.3a; the
    /// w7-filters brief fills it).
    fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
        let _ = (routine, part);
        None
    }
    /// Whether any counted P/T part counts untapped objects
    /// ([`COUNT_UNTAPPED`](crate::ce::part::COUNT_UNTAPPED); computed when the
    /// program is built). False keeps a tap-only refresh on the status patch,
    /// since no count can follow it (CR 110.5, 604.3).
    fn has_count_status(&self) -> bool {
        false
    }
    /// Target index bounds per mode of modal spell `routine` (CR 700.2a,
    /// 601.2c); empty when not modal.
    fn mode_targets(&self, routine: u16) -> &[u8] {
        let _ = routine;
        &[]
    }
    /// The up-to target mask of spell or ability `routine` (CR 115.1,
    /// 601.2c): bit `i` when target `i` may be left unchosen, bit `8 + i`
    /// when it continues the word of target `i - 1` (an unchosen target leaves
    /// the rest of its word unchosen). 0 by default: every target is chosen.
    fn up_to_targets(&self, routine: u16) -> u16 {
        let _ = routine;
        0
    }
    /// Modes chosen and per-extra-mode surcharge for modal spell `routine`
    /// (CR 700.2, 700.2d, 702.120a). [`gx_prog::spell::ModePick::ONE`] by default.
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick {
        let _ = routine;
        gx_prog::spell::ModePick::ONE
    }
    /// How long modal trigger `routine` remembers the modes chosen for its
    /// source (`gx_prog::spell::mode_history`; CR 700.2b, 603.3c).
    /// [`gx_prog::spell::mode_history::NONE`] by default.
    fn mode_history(&self, routine: u16) -> u8 {
        let _ = routine;
        gx_prog::spell::mode_history::NONE
    }
    /// Intervening "if" condition of triggered ability `routine` (CR 603.4).
    /// [`gx_prog::spell::Cond::NONE`] by default.
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        let _ = routine;
        gx_prog::spell::Cond::NONE
    }
    /// Whether some face has an ability activated from a hand or a graveyard
    /// ([`hand_abilities`](Self::hand_abilities)): a fact of the program, so
    /// the hand is not walked when false (the w11-cycling brief fills it; CR
    /// 702.29). False by default.
    fn has_hand_abilities(&self) -> bool {
        false
    }
    /// The activated abilities of face `face` of card `card` that work from a
    /// zone other than the battlefield, as a bit per ability index: a hand
    /// (row `zone` 1, CR 702.29) or its owner's graveyard (row `zone` 2, CR
    /// 702.84a). 0 by default.
    fn hand_abilities(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
        0
    }
    /// Whether some face has an ability activated from its owner's
    /// graveyard (CR 113.6b, 702.84a): such an ability's bit is in
    /// [`hand_abilities`](Self::hand_abilities) and its row's `zone` is 2, so
    /// a listing walks the graveyards only when this is true. False by
    /// default.
    fn has_graveyard_abilities(&self) -> bool {
        false
    }
    /// Whether some face has a triggered ability that works from its
    /// owner's graveyard (CR 113.6b; [`trigger_zone`](Self::trigger_zone)
    /// 2): the trigger index then lists graveyard cards too. False by default.
    fn has_graveyard_triggers(&self) -> bool {
        false
    }
    /// The zone trigger `i` of `(card, face)` works from: 0, the battlefield,
    /// or 2, its owner's graveyard (CR 113.6b). 0 by default.
    fn trigger_zone(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Whether some face has a characteristic-defining ability
    /// ([`cda`](Self::cda)): a fact of the program, so the layer walk reads
    /// none when false (the w11-cda brief fills it; CR 604.3). False by
    /// default.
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
    /// cost an instruction makes (CR 118.1; the w11-pay brief fills it). None
    /// by default.
    fn cost_ability(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = routine;
        None
    }
    /// Whether some face has a way to cast it besides the printed one
    /// ([`casting`](Self::casting)): a fact of the program (the w11-casting
    /// brief fills it; CR 601.2b). False by default.
    fn has_casting(&self) -> bool {
        false
    }
    /// Whether some card has suspend (CR 702.62a): a fact of the program, so
    /// the special action's listing, the upkeep and the counter watch look
    /// only when it is true. False by default.
    fn has_suspend(&self) -> bool {
        false
    }
    /// Card `card`'s suspend: its time counters and the cost of the special
    /// action that exiles it with them (CR 702.62a, 116.2f). None by default.
    fn suspend(&self, card: u16) -> Option<(u8, gx_prog::spell::Pips)> {
        let _ = card;
        None
    }
    /// Whether some card has foretell (CR 702.143a): a fact of the program,
    /// so the special action's listing looks at a hand only when it is true.
    /// False by default.
    fn has_foretell(&self) -> bool {
        false
    }
    /// Card `card`'s foretell cost, the cost its owner may cast it for once
    /// foretold (CR 702.143a). None by default.
    fn foretell_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        let _ = card;
        None
    }
    /// Whether card `card` may be cast face down for {3} (CR 708.4; morph,
    /// megamorph, disguise). False by default.
    fn has_face_down_cast(&self, card: u16) -> bool {
        let _ = card;
        false
    }
    /// The cost of turning card `card` face up when it is face down: its morph
    /// or disguise cost (CR 702.37e, 702.168a). None by default: a face-down
    /// card without one turns up for its mana cost (CR 701.40b, 701.58b).
    fn morph_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
        let _ = card;
        None
    }
    /// Whether some face has madness (CR 702.35a): a fact of the program, so
    /// a batch looks for a madness exile only when it is true. False by
    /// default.
    fn has_madness(&self) -> bool {
        false
    }
    /// The madness cost of face `face` of card `card` (CR 702.35a, 702.35b),
    /// the cost its madness trigger casts it for. None by default.
    fn madness_cost(&self, card: u16, face: u8) -> Option<gx_prog::spell::Pips> {
        let _ = (card, face);
        None
    }
    /// Whether some face has rebound (CR 702.88a): a fact of the program, so
    /// a cast and a resolution look for rebound only when it is true. False
    /// by default.
    fn has_rebound(&self) -> bool {
        false
    }
    /// Whether face `face` of card `card` has rebound (CR 702.88a). False by
    /// default.
    fn rebound(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// The ways to cast face `face` of card `card` besides the printed one
    /// (CR 601.2b, 118.9; the w11-casting brief fills it). None by default.
    fn casting(&self, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
        let _ = (card, face);
        &[]
    }
    /// Whether any mana a program produces carries a restriction on how it
    /// may be spent (CR 106.12; the w11-mana brief fills it). False by
    /// default.
    fn has_restricted_mana(&self) -> bool {
        false
    }
    /// The program's restricted-mana spell subtypes (CR 106.6, 205.3), in
    /// class order: a unit of class `64 + k` may pay only a spell whose
    /// printed face has subtype `mana_subtypes()[k]` (`gx-core`
    /// `control::admit`'s mask). At most 64 ids, each the subtype of one
    /// class; empty by default, so a program whose restricted mana names
    /// only card types pays nothing more.
    fn mana_subtypes(&self) -> &[u16] {
        &[]
    }
    /// Whether any static or effect changes a rule of the game ([`layer::RULES`]
    /// parts): a fact of the program, so the layer walk runs no rules sweep
    /// and combat reads no rule bit when false (CR 613.11). False by default.
    fn has_rules(&self) -> bool {
        false
    }
    /// Whether any static carries [`static_cond::UNLESS_OTHER_POWER`]: combat
    /// reads nothing more for a candidate when false (CR 508.1c, 509.1b).
    /// False by default.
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
    /// hexproof) read nothing when false (CR 402.2, 305.2, 601.3e, 702.11c).
    /// False by default.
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
    /// property of the card, not of a player, read by the `COUNTER` op.
    /// False by default.
    fn cant_be_countered(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether any face has Class level-gated abilities or level-up bars (CR 717.2a).
    fn has_class_levels(&self) -> bool {
        false
    }
    /// Minimum Class level (`0`/`1` = always, `N >= 2`) for static `i` (CR 717.2a, 717.3).
    fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Minimum Class level (`0`/`1` = always, `N >= 2`) for trigger `i` (CR 717.2a, 717.3).
    fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Class level requirement `(min, up_to)` of activated ability `routine` (CR 717.2a).
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        let _ = routine;
        (0, 0)
    }
    /// Whether any face has Case solved-gated abilities or a "To solve" trigger (CR 720.3a, 720.3c).
    fn has_cases(&self) -> bool {
        false
    }
    /// Whether static `i` of `(card, face)` requires solved (CR 720.3c).
    fn static_requires_solved(&self, card: u16, face: u8, i: u8) -> bool {
        let _ = (card, face, i);
        false
    }
    /// Whether activated ability `routine` requires solved (CR 720.3c).
    fn ability_requires_solved(&self, routine: u16) -> bool {
        let _ = routine;
        false
    }
    /// Case gating mode ([`case_gate`]) of trigger `i` of `(card, face)` (CR 720.3a, 720.3c).
    fn trigger_case_gate(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        case_gate::NONE
    }
    /// Whether resolving trigger `routine` solves its source Case (CR 720.3a).
    fn trigger_solves_by_routine(&self, routine: u16) -> bool {
        let _ = routine;
        false
    }
    /// Minimum Class level for record `i` of the `source` list of `(card,
    /// face)` to function (CR 717.2a): one of [`level_src`], `0` or `1` for
    /// always active, `N >= 2` for active only while the level is at least
    /// `N`. `0` by default.
    fn record_min_level(&self, _card: u16, _face: u8, _source: u8, _i: u8) -> u8 {
        0
    }
    /// Whether subtype `id` is a creature type for changeling and
    /// `ALL_CREATURE_TYPES` (CR 205.3m, 702.73a). Consults [`Self::subtype_types`]
    /// when non-zero; falls back to excluding basic land subtypes otherwise.
    fn is_creature_subtype(&self, id: u16) -> bool {
        let kind = self.subtype_types(id);
        if kind != 0 {
            kind & (gx_prog::subtype_kinds::ty::CREATURE | gx_prog::subtype_kinds::ty::KINDRED) != 0
        } else {
            id != 0 && !self.basic_land_subtypes().contains(&id)
        }
    }
    /// The program's ward table: costs a ward code holds by index when the
    /// compact form cannot (CR 702.21a); at most 128 entries.
    fn ward_costs(&self) -> &[gx_prog::spell::Pips] {
        &[]
    }
    /// Printed ward mana cost of `(card, face)` (CR 702.21a); all zero if none.
    fn ward_cost(&self, _card: u16, _face: u8) -> gx_prog::spell::Pips {
        [0; 8]
    }
    /// Printed "ward - pay N life" of `(card, face)` (CR 702.21a, 119.4): `N`
    /// (1 to 15), or `0` when the face has no life ward. The ward code's low
    /// byte holds it (`WARD_LIFE_BASE`). `0` by default.
    fn ward_life(&self, _card: u16, _face: u8) -> u8 {
        0
    }
    /// Who must control what the Aura `(card, face)` enchants, relative to
    /// the Aura's controller (`gx_prog::spell::enchant`, CR 702.5a, 303.4a):
    /// "enchant creature you control". `ANY` by default.
    fn enchant_controller(&self, _card: u16, _face: u8) -> u8 {
        gx_prog::spell::enchant::ANY
    }
    /// Printed "hexproof from" `(colours, types)` masks of `(card, face)` (CR 702.11d).
    fn hexproof_from(&self, _card: u16, _face: u8) -> (u8, u16) {
        (0, 0)
    }
    /// Printed "protection from" filters of `(card, face)` (CR 702.16a).
    fn protection_filters(&self, _card: u16, _face: u8) -> &[gx_prog::filter::Filter] {
        &[]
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
    /// Whether any card of the program serves replacement definitions
    /// ([`repl_defs`](Self::repl_defs)): a fact of the program, so a slot the
    /// stub table does not know reads none with one flag test when false (07
    /// "Data"). False by default.
    fn has_repl_defs(&self) -> bool {
        false
    }
    /// Replacement definitions of `(card, face)` (CR 614.1, 615.1; read only
    /// when [`Self::has_repl_defs`] is true; stub ids come from
    /// [`crate::repl_index::stub::defs`]).
    fn repl_defs(&self, card: u16, face: u8) -> &[crate::repl_index::ReplDef] {
        let _ = (card, face);
        &[]
    }
    /// The card id of the token face the `EXILE_RIDER` replacement of `card`
    /// with rider index `rider` creates (CR 111.1, 614.1a); `0` for none.
    fn repl_token(&self, card: u16, rider: u16) -> u16 {
        let _ = (card, rider);
        0
    }
    /// Whether any routine serves a created replacement def (D-M1S-3).
    fn has_repl_routines(&self) -> bool {
        false
    }
    /// Created replacement definition for `routine` (D-M1S-3; CR 614.1).
    fn repl_routine(&self, routine: u16) -> Option<crate::repl_index::ReplDef> {
        let _ = routine;
        None
    }
    /// Whether some face has a chapter ability (CR 715.2): gates every Saga
    /// path with one flag test. False by default.
    fn has_sagas(&self) -> bool {
        false
    }
    /// The program's subtype id (02 "Subtypes in faces and filters") of
    /// `Saga` (CR 715.1), or `0` when the program names no Saga subtype.
    fn saga_subtype(&self) -> u16 {
        0
    }
    /// The final chapter number of `(card, face)` (CR 715.2d): the greatest
    /// chapter number among its chapter abilities, `0` for none.
    fn final_chapter(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
        0
    }
    /// Chapter number N of trigger `i` of `(card, face)` (CR 715.2b), `0`
    /// when that trigger is not a chapter ability.
    fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Whether `(card, face)` has read ahead (CR 702.155a, 715.3b): it
    /// enters with the chosen number of lore counters instead of one.
    fn read_ahead(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether some card is a Room (CR 709.5). False by default.
    fn has_rooms(&self) -> bool {
        false
    }
    /// Door of trigger `i` of `(card, face)` (CR 709.5h): 0 none, 1 left,
    /// 2 right.
    fn trigger_door(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
    }
    /// Whether some face has a counter band (CR 711.2, 722.2). False by
    /// default.
    fn has_bands(&self) -> bool {
        false
    }
    /// Counter band of trigger `i` of `(card, face)` (CR 711.2, 722.2): the
    /// counter id, `min << 8`, `max << 16` (`0xFF` none); `0` for no band.
    fn trigger_band(&self, card: u16, face: u8, i: u8) -> u32 {
        let _ = (card, face, i);
        0
    }
    /// Counter band of activated ability `routine` (CR 711.2, 722.2), packed
    /// as [`trigger_band`](Self::trigger_band); `0` for no band.
    fn ability_band(&self, routine: u16) -> u32 {
        let _ = routine;
        0
    }
    /// Whether some card is a preparation card (CR 723.1). False by default.
    fn has_prepare(&self) -> bool {
        false
    }
    /// Whether `(card, face)` says "this enters prepared" (CR 723.3a).
    fn enters_prepared(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether some card has mutate (CR 702.140a). False by default.
    fn has_mutate(&self) -> bool {
        false
    }
    /// The mutate target filter of `card` (CR 702.140a: a non-Human
    /// creature with the same owner); None by default.
    fn mutate_target(&self, card: u16) -> Option<&gx_prog::filter::Filter> {
        let _ = card;
        None
    }
}
