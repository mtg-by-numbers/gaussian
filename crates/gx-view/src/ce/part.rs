//! The program input `ce` and `chars` read: base faces, static abilities and
//! layer parts (06 "Algorithms"; 02 owns the full `Face`, routine and filter
//! records, which gx-prog does not hold yet).
//!
//! [`Program`] is the narrow read the layer walk needs. A card definition
//! table implements it; tests implement it over hand-built arrays. A layer
//! part is one layer's effect of one routine part: its layer code, what it
//! does ([`Op`]) and whom it affects ([`Filter`]).

mod codes;
pub use codes::{attach, case_gate, layout, static_cond, zone_bit};

mod face;
pub use face::{Face, copy_val, face_down};
mod no_program;
pub use no_program::NoProgram;

mod op;
pub use op::{COUNT_HAND, Filter, Op, Part, Rel, Static};

pub mod layer;
pub mod level_src;

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`.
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
    /// Whether any card of the program has a layout other than normal
    /// (split, flip, double-faced, meld, Adventurer) or a card with a
    /// face-down cast ([`has_face_down_cast`](Self::has_face_down_cast)): a
    /// fact of the program,
    /// computed when it is built, never by a scan at play. False lets the
    /// cast and land listings skip all face work (11 "Built decisions,
    /// third build"); the default suits a program with no [`layout`] method.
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
    /// Whether any card of the program has two or more mana abilities with
    /// no cost but `{T}` (a choice of colours compiles to one ability per
    /// colour): a fact computed when the program is built, so a game with
    /// none counts each source's first ability only and pays nothing more
    /// (05 "Mana potential"). False by default.
    fn has_flex_mana(&self) -> bool {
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
    /// How face `face` of card `card` enters the battlefield (CR 614.1c;
    /// the w10-enter brief fills it). [`Entry::NONE`] by default.
    ///
    /// [`Entry::NONE`]: gx_prog::enter::Entry::NONE
    fn entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
        let _ = (card, face);
        gx_prog::enter::Entry::NONE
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
    /// For the modal spell whose effect routine is `routine`, the first
    /// target index of each mode and one past the last (CR 700.2a,
    /// 601.2c); empty for a spell that is not modal. A program fact read
    /// only by a modal spell's mode and target stages, so `Spell` carries
    /// no field for it and a spell that is not modal pays nothing (the
    /// w10-modal brief overrides it). Empty by default.
    fn mode_targets(&self, routine: u16) -> &[u8] {
        let _ = routine;
        &[]
    }
    /// For the modal spell whose effect routine is `routine`, how many modes
    /// are chosen and the surcharge per mode past the first (CR 700.2,
    /// 700.2d, 702.120a). Read only by a modal spell's mode stage and its
    /// total. [`ModePick::ONE`] ("choose one") by default.
    ///
    /// [`ModePick::ONE`]: gx_prog::spell::ModePick::ONE
    fn mode_pick(&self, routine: u16) -> gx_prog::spell::ModePick {
        let _ = routine;
        gx_prog::spell::ModePick::ONE
    }
    /// The intervening "if" of the triggered ability whose effect routine
    /// is `routine` (the routine of [`trigger`](Self::trigger)'s
    /// `effect`), tested when its event occurs (CR 603.4). A program fact,
    /// so `Trigger` carries no copy of it and a trigger without one pays
    /// nothing (the w7-flow brief overrides it). [`Cond::NONE`] by default.
    ///
    /// [`Cond::NONE`]: gx_prog::spell::Cond::NONE
    fn trigger_cond(&self, routine: u16) -> gx_prog::spell::Cond {
        let _ = routine;
        gx_prog::spell::Cond::NONE
    }
    /// Whether some face has an ability activated from a hand
    /// ([`hand_abilities`](Self::hand_abilities)): a fact of the program, so
    /// the hand is not walked when false (the w11-cycling brief fills it; CR
    /// 702.29). False by default.
    fn has_hand_abilities(&self) -> bool {
        false
    }
    /// The activated abilities of face `face` of card `card` that work from a
    /// hand, as a bit per ability index (CR 702.29; the w11-cycling brief
    /// fills it). 0 by default.
    fn hand_abilities(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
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
    /// Whether card `card` may be cast face down for {3} (CR 708.4; morph,
    /// megamorph, disguise). False by default.
    fn has_face_down_cast(&self, card: u16) -> bool {
        let _ = card;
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
    fn record_min_level(&self, card: u16, face: u8, source: u8, i: u8) -> u8 {
        let _ = (card, face, source, i);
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
    fn ward_cost(&self, card: u16, face: u8) -> gx_prog::spell::Pips {
        let _ = (card, face);
        [0; 8]
    }
    /// Printed "ward - pay N life" of `(card, face)` (CR 702.21a, 119.4): `N`
    /// (1 to 15), or `0` when the face has no life ward. The ward code's low
    /// byte holds it (`WARD_LIFE_BASE`). `0` by default.
    fn ward_life(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
        0
    }
    /// Printed "hexproof from" `(colours, types)` masks of `(card, face)` (CR 702.11d).
    fn hexproof_from(&self, card: u16, face: u8) -> (u8, u16) {
        let _ = (card, face);
        (0, 0)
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
    /// Sorted, distinct name ids of every face or half of every card present
    /// in the game (all zones of all seats, plus commanders in the command
    /// zone; CR 201.4 bounded approximation, CR 709.4a). Each face carries
    /// its own id, never a combined `"A // B"` id. Fixed at setup; empty by
    /// default.
    fn choosable_names(&self) -> &[u32] {
        &[]
    }
    /// Whether any card of the program serves replacement definitions
    /// ([`repl_defs`](Self::repl_defs)): a fact of the program, so a slot the
    /// stub table does not know reads none with one flag test when false (07
    /// "Data"). False by default.
    fn has_repl_defs(&self) -> bool {
        false
    }
    /// The replacement definitions of face `face` of card `card` (CR 614.1,
    /// 615.1; `gx-view::repl_index` builds its entries from them, a reserved
    /// stub id's coming from [`stub::defs`]). Read only when
    /// [`has_repl_defs`](Self::has_repl_defs) is true. Empty by default.
    ///
    /// [`stub::defs`]: crate::repl_index::stub::defs
    fn repl_defs(&self, card: u16, face: u8) -> &[crate::repl_index::ReplDef] {
        let _ = (card, face);
        &[]
    }
}

/// Forwards every [`Program`] method to the program `$inner` names, so a
/// wrapper answers exactly as the program it holds, the defaulted methods
/// included (a wrapper that left one out answered its default: gx-web's
/// tables once never applied landwalk or flex mana). `impl Program for &T`
/// below and gx-web's table `Book` use it. A new `Program` method is added
/// here too: `tests/program_forward.rs` holds the trait's methods and this
/// list equal.
///
/// ```ignore
/// impl Program for Wrapper {
///     gx_view::forward_program!(self => self.inner());
/// }
/// ```
#[macro_export]
macro_rules! forward_program {
    ($s:ident => $inner:expr) => {
        fn face(&$s, card: u16, face: u8) -> $crate::ce::part::Face {
            $inner.face(card, face)
        }
        fn face_down(&$s, profile: u8) -> $crate::ce::part::Face {
            $inner.face_down(profile)
        }
        fn subtypes(&$s, card: u16, face: u8) -> gx_prog::filter::Subtypes {
            $inner.subtypes(card, face)
        }
        fn subtype_types(&$s, id: u16) -> u16 {
            $inner.subtype_types(id)
        }
        fn subtype_id_end(&$s) -> u16 {
            $inner.subtype_id_end()
        }
        fn statics(&$s, card: u16, face: u8) -> &[$crate::ce::part::Static] {
            $inner.statics(card, face)
        }
        fn layout(&$s, card: u16) -> u8 {
            $inner.layout(card)
        }
        fn has_faces(&$s) -> bool {
            $inner.has_faces()
        }
        fn part(&$s, routine: u16, part: u8) -> Option<$crate::ce::part::Part> {
            $inner.part(routine, part)
        }
        fn spell(&$s, card: u16, face: u8) -> Option<gx_prog::spell::Spell<'_>> {
            $inner.spell(card, face)
        }
        fn spell_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
            $inner.spell_by_routine(routine)
        }
        fn ability(&$s, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.ability(card, face, i)
        }
        fn ability_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.ability_by_routine(routine)
        }
        fn has_triggers(&$s) -> bool {
            $inner.has_triggers()
        }
        fn has_flex_mana(&$s) -> bool {
            $inner.has_flex_mana()
        }
        fn has_landwalk(&$s) -> bool {
            $inner.has_landwalk()
        }
        fn basic_land_subtypes(&$s) -> [u16; 5] {
            $inner.basic_land_subtypes()
        }
        fn siege_subtype(&$s) -> u16 {
            $inner.siege_subtype()
        }
        fn role_subtype(&$s) -> u16 {
            $inner.role_subtype()
        }
        fn trigger(&$s, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
            $inner.trigger(card, face, i)
        }
        fn trigger_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
            $inner.trigger_by_routine(routine)
        }
        fn has_entries(&$s) -> bool {
            $inner.has_entries()
        }
        fn entry(&$s, card: u16, face: u8) -> gx_prog::enter::Entry {
            $inner.entry(card, face)
        }
        fn has_entry_grants(&$s) -> bool {
            $inner.has_entry_grants()
        }
        fn entry_grants(&$s, card: u16, face: u8) -> &[gx_prog::enter::Grant] {
            $inner.entry_grants(card, face)
        }
        fn identity(&$s, card: u16) -> u8 {
            $inner.identity(card)
        }
        fn has_flex_pips(&$s) -> bool {
            $inner.has_flex_pips()
        }
        fn flex_pips(&$s, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
            $inner.flex_pips(card, face)
        }
        fn has_cost_mods(&$s) -> bool {
            $inner.has_cost_mods()
        }
        fn cost_mods(&$s, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
            $inner.cost_mods(card, face)
        }
        fn has_part_filters(&$s) -> bool {
            $inner.has_part_filters()
        }
        fn part_filter(&$s, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
            $inner.part_filter(routine, part)
        }
        fn mode_targets(&$s, routine: u16) -> &[u8] {
            $inner.mode_targets(routine)
        }
        fn mode_pick(&$s, routine: u16) -> gx_prog::spell::ModePick {
            $inner.mode_pick(routine)
        }
        fn trigger_cond(&$s, routine: u16) -> gx_prog::spell::Cond {
            $inner.trigger_cond(routine)
        }
        fn has_hand_abilities(&$s) -> bool {
            $inner.has_hand_abilities()
        }
        fn hand_abilities(&$s, card: u16, face: u8) -> u8 {
            $inner.hand_abilities(card, face)
        }
        fn has_cda(&$s) -> bool {
            $inner.has_cda()
        }
        fn cda(&$s, card: u16, face: u8) -> &[gx_prog::cda::Cda] {
            $inner.cda(card, face)
        }
        fn cost_ability(&$s, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.cost_ability(routine)
        }
        fn has_casting(&$s) -> bool {
            $inner.has_casting()
        }
        fn has_face_down_cast(&$s, card: u16) -> bool {
            $inner.has_face_down_cast(card)
        }
        fn casting(&$s, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
            $inner.casting(card, face)
        }
        fn has_restricted_mana(&$s) -> bool {
            $inner.has_restricted_mana()
        }
        fn mana_subtypes(&$s) -> &[u16] {
            $inner.mana_subtypes()
        }
        fn has_rules(&$s) -> bool {
            $inner.has_rules()
        }
        fn has_unless_rules(&$s) -> bool {
            $inner.has_unless_rules()
        }
        fn has_combat_checks(&$s) -> bool {
            $inner.has_combat_checks()
        }
        fn combat_checks(&$s, card: u16, face: u8) -> &[gx_prog::combat::Check] {
            $inner.combat_checks(card, face)
        }
        fn has_class_levels(&$s) -> bool {
            $inner.has_class_levels()
        }
        fn static_min_level(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.static_min_level(card, face, i)
        }
        fn trigger_min_level(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_min_level(card, face, i)
        }
        fn ability_level_req(&$s, routine: u16) -> (u8, u8) {
            $inner.ability_level_req(routine)
        }
        fn has_cases(&$s) -> bool {
            $inner.has_cases()
        }
        fn static_requires_solved(&$s, card: u16, face: u8, i: u8) -> bool {
            $inner.static_requires_solved(card, face, i)
        }
        fn ability_requires_solved(&$s, routine: u16) -> bool {
            $inner.ability_requires_solved(routine)
        }
        fn trigger_case_gate(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_case_gate(card, face, i)
        }
        fn trigger_solves_by_routine(&$s, routine: u16) -> bool {
            $inner.trigger_solves_by_routine(routine)
        }
        fn record_min_level(&$s, card: u16, face: u8, source: u8, i: u8) -> u8 {
            $inner.record_min_level(card, face, source, i)
        }
        fn is_creature_subtype(&$s, id: u16) -> bool {
            $inner.is_creature_subtype(id)
        }
        fn ward_costs(&$s) -> &[gx_prog::spell::Pips] {
            $inner.ward_costs()
        }
        fn ward_cost(&$s, card: u16, face: u8) -> gx_prog::spell::Pips {
            $inner.ward_cost(card, face)
        }
        fn ward_life(&$s, card: u16, face: u8) -> u8 {
            $inner.ward_life(card, face)
        }
        fn hexproof_from(&$s, card: u16, face: u8) -> (u8, u16) {
            $inner.hexproof_from(card, face)
        }
        fn trigger_batch(&$s, routine: u16) -> bool {
            $inner.trigger_batch(routine)
        }
        fn has_static_conds(&$s) -> bool {
            $inner.has_static_conds()
        }
        fn static_cond(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.static_cond(card, face, i)
        }
        fn has_dynamic_static_conds(&$s) -> bool {
            $inner.has_dynamic_static_conds()
        }
        fn static_cond_arg(&$s, card: u16, face: u8, i: u8) -> (u16, u8) {
            $inner.static_cond_arg(card, face, i)
        }
        fn has_ascend(&$s) -> bool {
            $inner.has_ascend()
        }
        fn choosable_names(&$s) -> &[u32] {
            $inner.choosable_names()
        }
        fn has_repl_defs(&$s) -> bool {
            $inner.has_repl_defs()
        }
        fn repl_defs(&$s, card: u16, face: u8) -> &[$crate::repl_index::ReplDef] {
            $inner.repl_defs(card, face)
        }
    };
}

/// A borrowed program reads as the program, so callers may hold a
/// `&dyn Program` (`derive::PullCx`).
impl<T: Program + ?Sized> Program for &T {
    crate::forward_program!(self => (**self));
}
