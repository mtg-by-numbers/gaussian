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
pub mod features;
mod forward;
pub use forward::CardMasks;
mod no_program;
pub use no_program::NoProgram;

mod op;
pub use op::{
    COUNT_CMDR_CASTS, COUNT_CMDR_MV, COUNT_CMDR_MV_SUM, COUNT_HAND, COUNT_HAND_ALL,
    COUNT_HAND_HOST, COUNT_KEYWORD_SHIFT, COUNT_OTHER_ATTACHED, COUNT_OTHER_SOURCE,
    COUNT_PLUS_YARD, COUNT_TYPES_NOT_SHIFT, COUNT_UNTAPPED, COUNT_YARD, COUNT_YARDS, Filter,
    GrantedStatic, Op, Part, Rel, Static,
};

pub mod layer;
pub mod level_src;
mod printed;
pub use printed::printed_counter;
mod program;

/// Whether the ops of some spell or ability of `p` answer `asks`. False for a program without
/// [`Program::card_masks`].
fn any_text<P: Program + ?Sized>(
    p: &P,
    asks: fn(&[gx_prog::op::d02_ir_program_filters::Op]) -> bool,
) -> bool {
    p.card_masks().is_some()
        && p.some_routine(&mut |r| {
            p.spell_by_routine(r).is_some_and(|s| asks(s.ops))
                || p.ability_by_routine(r).is_some_and(|a| asks(a.effect.ops))
                || p.trigger_by_routine(r).is_some_and(|t| asks(t.effect.ops))
        })
}

/// The program reads of `ce` and `chars` (F6): the one input besides the
/// store, `derived` and `Scratch`. The trait body is the per-area groups under
/// `program/` (invoked at its end) plus the methods below.
pub trait Program {
    /// Face `face` of card `card`, layer 0.
    fn face(&self, card: u16, face: u8) -> Face;
    /// Face-down profile `profile` (11; CR 708.2, 701.58a, 702.168b): 0 the
    /// plain 2/2 of 708.2a, `face_down::CLOAK` and `face_down::DISGUISE` the
    /// 2/2 with ward {2} of 701.58a and 702.168b.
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
    fn subtype_types(&self, _id: u16) -> u16 {
        0
    }
    /// The printed name of subtype id `id` (CR 205.3); `None` by default.
    fn subtype_name(&self, _id: u16) -> Option<&str> {
        None
    }
    /// The static abilities of that face, in printed order. Empty by default.
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        let _ = (card, face);
        &[]
    }
    /// The card's [`layout`] (02-card-def `layout`); a program without one has only normal cards.
    fn layout(&self, _card: u16) -> u8 {
        layout::NORMAL
    }
    /// The partner and melded card ids of meld card `card` (CR 701.42b, 713.1):
    /// `Some((partner, melded))`, `None` for no pair. A partner-with card's is
    /// the card it names, melded 0 (CR 702.124j).
    fn meld_pair(&self, _card: u16) -> Option<(u16, u16)> {
        None
    }
    /// The [`split`] bits of split card `card`: fuse (CR 702.102a), aftermath
    /// half (CR 702.127a). Split cards only; zero by default.
    fn split_flags(&self, _card: u16) -> u8 {
        0
    }
    /// Whether some card has an aftermath half (CR 702.127a); false by default.
    #[rustfmt::skip]    fn has_aftermath(&self) -> bool { false }
    /// Whether some card has a coin or die replacement, or is a stub that hears one (CR 705.3, 706.2); false by default.
    #[rustfmt::skip]    fn has_chance_rows(&self) -> bool { false }
    /// The loop fingerprint's tally caps (04 "Loop detection"); masked by default.
    fn tally_clamp(&self) -> &gx_prog::spell::tally::Clamp {
        &gx_prog::spell::tally::Clamp::MASKED
    }
    /// The this-turn tallies some routine, condition or static of the program
    /// reads, a mask by tally id (bit `id`), built with [`Self::tally_clamp`]
    /// at link; 0 by default. `act` writes a gated tally
    /// (`gx_prog::spell::tally::GATED`) only when its bit is set.
    fn tally_reads(&self) -> u64 {
        self.tally_clamp().reads()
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
    fn spell_by_routine(&self, _routine: u16) -> Option<gx_prog::spell::Spell<'_>> {
        None
    }
    /// Activated ability `i` of face `face` of card `card`, in printed order
    /// (05; `gx-core`'s `Activate` frame). None by default.
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        let _ = (card, face, i);
        None
    }
    /// Precomputed printed ability masks `([nonmana, mana, tap], own_count)`
    /// for abilities `0..8` of `(card, face)`, avoiding constructing full
    /// `Ability` structs during `sba_cand` / `act_sets` refreshes. `None`
    /// falls back to [`Self::ability`].
    fn printed_ability_masks(&self, card: u16, face: u8) -> Option<([u8; 3], u8)> {
        let _ = (card, face);
        None
    }
    /// The activated ability whose effect routine is `routine`. None by default.
    fn ability_by_routine(&self, _: u16) -> Option<gx_prog::spell::Ability<'_>> {
        None
    }
    /// Whether any card of the program has a static ability: a flag the
    /// program keeps, so a game with none never asks [`statics`](Self::statics)
    /// per slot (`ce`'s rebuild and quiet test, CR 604.5, 604.6). True by
    /// default, so a program that keeps no such flag answers every slot.
    fn has_statics(&self) -> bool {
        true
    }
    /// The cards with a static ability, on any face, that works in a library, a
    /// hand or a graveyard (CR 113.6b, 604.3): bit `card % 64` of word `card /
    /// 64`, a card past the end has none. `ce`'s build asks [`statics`](Self::statics)
    /// for no other card in those zones. `None`, the default: ask them all.
    fn statics_off_field(&self) -> Option<&[u64]> {
        None
    }
    /// The program-wide facts as one value, read by the engine; none by default
    /// ([`features::Features::NONE`]).
    fn features(&self) -> features::Features {
        features::Features::NONE
    }
    /// Whether any card has a "tapped for mana" trigger (CR 106.12a,
    /// precomputed): false costs the tap-for-mana hook one flag test.
    fn has_mana_trigger(&self) -> bool {
        false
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
    /// The subtype ids (02 "Subtypes in faces and filters") of `Equipment` and
    /// `Aura` (CR 301.5, 303.4, 700.9), in that order; `0` for one never named.
    /// Read only for a host with an attachment. The default finds them by name;
    /// a program that has them to hand overrides it.
    fn attachment_subtypes(&self) -> [u16; 2] {
        let mut out = [0; 2];
        for id in 1..self.subtype_id_end() {
            match self.subtype_name(id) {
                Some("Equipment") => out[0] = id,
                Some("Aura") => out[1] = id,
                _ => {}
            }
        }
        out
    }
    /// The one subtype id a permanent face down with profile `profile` has ([`face_down`], CR 708.2), or `0`.
    /// None by default.
    fn face_down_subtype(&self, profile: u8) -> u16 {
        let _ = profile;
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
    fn trigger_by_routine(&self, _: u16) -> Option<gx_prog::spell::Trigger<'_>> {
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
    /// The day and night keyword byte of [`entry`](Self::entry) (`Entry::bound`;
    /// CR 702.145a), without copying the whole entry: the day and night check
    /// reads it for every permanent at every priority. The same byte as
    /// `self.entry(card, face).bound`, which is the default body.
    fn entry_bound(&self, card: u16, face: u8) -> u8 {
        self.entry(card, face).bound
    }
    /// The loyalty printed on face `face` of card `card` (CR 209.1, 306.5b): the
    /// counters it enters with, from the same [`entry`](Self::entry) rows the
    /// entering path reads. 0 by default, and for a face that enters with none.
    fn printed_loyalty(&self, card: u16, face: u8) -> i16 {
        printed_counter(self, card, face, crate::sba_cand::counter::LOYALTY)
    }
    /// The defense number printed on face `face` of card `card` (CR 210.1,
    /// 310.4b): the defense counters the face enters with. 0 by default.
    fn printed_defense(&self, card: u16, face: u8) -> i16 {
        printed_counter(self, card, face, crate::sba_cand::counter::DEFENSE)
    }
    /// The seat that puts the counters an entering object receives (CR 122.6,
    /// 122.6a): the controller it enters under, named on the counter row the
    /// entry stages, so "whenever you put counters" hears that player.
    fn entry_counter_seat(&self, ctl: u8, owner: u8) -> u8 {
        let _ = owner;
        ctl
    }
    /// Whether some face's [`entry`](Self::entry) lists sizes to choose from (CR
    /// 208.2b, 614.12a), so a layer walk asks no card for its entry when false.
    /// [`has_entries`](Self::has_entries) by default, which is never wrong.
    fn has_entry_sizes(&self) -> bool {
        self.has_entries()
    }
    /// Whether some face grants entering counters to other permanents its
    /// controller puts onto the battlefield ([`entry_grants`](Self::entry_grants);
    /// CR 614.1c, 614.12). False by default, so entering pays one flag test
    /// per batch when no card grants them.
    fn has_entry_grants(&self) -> bool {
        false
    }
    /// Whether some face carries an entry grant that works from its owner's
    /// graveyard (CR 113.6b, 614.1c): a program without one walks no graveyard.
    fn has_yard_entry_grants(&self) -> bool {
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
    #[rustfmt::skip]
    fn has_flex_pips(&self) -> bool { false }
    /// Optional side-list of hybrid and Phyrexian mana symbols for face `face`
    /// of card `card` (CR 107.4e, 107.4f, 118.13). Empty for ordinary cards.
    fn flex_pips(&self, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
        let _ = (card, face);
        &[]
    }
    /// Whether some face changes what spells cost ([`cost_mods`](Self::cost_mods)):
    /// casting reads no modifier when false (CR 601.2f). False by default.
    #[rustfmt::skip]
    fn has_cost_mods(&self) -> bool { false }
    /// The cost modifiers of face `face` of card `card` (CR 601.2f; the
    /// w10-costred brief fills it). None by default.
    fn cost_mods(&self, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
        let _ = (card, face);
        &[]
    }
    /// Whether any counted P/T part counts untapped objects
    /// ([`COUNT_UNTAPPED`](crate::ce::part::COUNT_UNTAPPED)); false keeps a
    /// tap-only refresh on the status patch (CR 110.5, 604.3).
    #[rustfmt::skip]
    fn has_count_status(&self) -> bool { false }
    /// Target index bounds per mode of modal spell `routine` (CR 700.2a,
    /// 601.2c); empty when not modal.
    fn mode_targets(&self, _: u16) -> &[u8] {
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
    /// The target-count mask of spell `routine` (CR 601.2c, 107.3a): for each
    /// target of a word whose number the announced X bounds, bit `i` when no
    /// more than X are chosen and bit `8 + i` when no fewer than X may be (the
    /// word is found by [`Program::up_to_targets`]'s continuation bits). 0 by
    /// default: every word's number is its places.
    fn target_counts(&self, _: u16) -> u16 {
        0
    }
    /// Modes chosen and per-extra-mode surcharge for modal spell `routine`
    /// (CR 700.2, 700.2d, 702.120a). [`gx_prog::spell::ModePick::ONE`] by default.
    fn mode_pick(&self, _: u16) -> gx_prog::spell::ModePick {
        gx_prog::spell::ModePick::ONE
    }
    /// Who chooses modal spell `routine`'s modes (CR 700.2e): a `gx_prog::spell::mode_chooser` code; the controller by default.
    #[rustfmt::skip]
    fn mode_chooser(&self, _: u16) -> u8 { gx_prog::spell::mode_chooser::CONTROLLER }
    /// How many modes the modal spell or trigger `routine` chooses when a condition decides
    /// it as they are chosen (CR 700.2, 601.2b, 603.3c); none by default.
    fn mode_when(&self, _: u16) -> Option<&gx_prog::spell::ModeWhen> {
        None
    }
    /// The weight of each mode of modal spell `routine` toward its
    /// `ModePick::budget` (CR 107.18, 700.2i), by mode bit; empty (every
    /// mode weighs 1) by default.
    fn mode_weights(&self, routine: u16) -> &[u8] {
        let _ = routine;
        &[]
    }
    /// The cost each mode of modal spell `routine` adds to its total when
    /// chosen (CR 700.2h, 702.172a), by mode bit; empty by default.
    fn mode_costs(&self, routine: u16) -> &[gx_prog::spell::Pips] {
        let _ = routine;
        &[]
    }
    /// The modes of `routine` that are a repeat of the mode just before them
    /// (CR 700.2d): bit `v` is set when mode `v` is chosen only once mode
    /// `v - 1` is. 0 by default.
    fn mode_same(&self, routine: u16) -> u32 {
        let _ = routine;
        0
    }
    /// How long modal trigger `routine` remembers its source's chosen modes
    /// (`gx_prog::spell::mode_history`, `NONE` by default; CR 700.2b, 603.3c).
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
    /// The two members of `routine`'s compound `trigger_cond`
    /// (`cond::ANY_OF`, `ALL_OF`; CR 603.4); `Cond::NONE` twice by default.
    fn trigger_cond_members(&self, _routine: u16) -> [gx_prog::spell::Cond; 2] {
        [gx_prog::spell::Cond::NONE; 2]
    }
    /// Whether some face has a hand or graveyard ability ([`hand_abilities`](Self::hand_abilities));
    /// the hand is not walked when false (CR 702.29). False by default.
    fn has_hand_abilities(&self) -> bool {
        false
    }
    /// Whether some ability is `Ability::any_player` (CR 602.2). False by default.
    fn has_any_player_abilities(&self) -> bool {
        false
    }
    /// The abilities of face `face` of card `card` that work from a zone other
    /// than the battlefield, a bit per ability index: a hand (row `zone` 1, CR
    /// 702.29) or its owner's graveyard (row `zone` 2, CR 702.84a). 0 by default.
    fn hand_abilities(&self, _: u16, _: u8) -> u8 {
        0
    }
    /// Printed ability kinds of a face in any zone (`atom::printed::{CYCLING, REINFORCE}`, CR 702.29b, 702.77b), and `ANY` for a face with an ability (113.1a). 0 by default.
    fn printed_abilities(&self, _: u16, _: u8) -> u8 {
        0
    }
    /// Whether some face has a graveyard ability (`hand_abilities` row `zone` 2, CR 702.84a). False by default.
    fn has_graveyard_abilities(&self) -> bool {
        false
    }
    /// Whether some ability, printed or given, is activated while its card is exiled (CR 113.6b). False by default.
    fn has_exile_abilities(&self) -> bool {
        false
    }
    /// Whether some static gives a card in a hand an ability that works there (CR 113.10, 702.29a):
    /// [`has_hand_abilities`](Self::has_hand_abilities) says so too. False by default.
    fn gives_hand_abilities(&self) -> bool {
        false
    }
    /// Whether some trigger works from its owner's graveyard or from exile (CR 113.6b;
    /// [`trigger_zone`](Self::trigger_zone) 2 and 6). False by default.
    fn has_graveyard_triggers(&self) -> bool {
        false
    }
    /// Whether some trigger works from the command zone or the battlefield
    /// ([`trigger_zone`](Self::trigger_zone) 4; CR 113.6b, 903.6). False by default.
    fn has_command_triggers(&self) -> bool {
        false
    }
    /// The zone trigger `i` of `(card, face)` works from: 0, the battlefield,
    /// 2, its owner's graveyard (CR 113.6b), or 4, the command zone or the
    /// battlefield (CR 903.6). 0 by default.
    fn trigger_zone(&self, card: u16, face: u8, i: u8) -> u8 {
        let _ = (card, face, i);
        0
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
    /// Whether some face has a way to cast it besides the printed one
    /// ([`casting`](Self::casting)), a program fact (CR 601.2b). False by default.
    fn has_casting(&self) -> bool {
        false
    }
    /// Whether some spell has a mode with a cost of its own (CR 700.2h). False by default.
    fn has_mode_costs(&self) -> bool {
        false
    }
    /// Whether some card has suspend (CR 702.62a), so the special action's
    /// listing, the upkeep and the counter watch look. False by default.
    fn has_suspend(&self) -> bool {
        false
    }
    /// Card `card`'s suspend: its time counters and the cost of the special
    /// action that exiles it with them (CR 702.62a, 116.2f). None by default.
    fn suspend(&self, _card: u16) -> Option<(u8, gx_prog::spell::Pips)> {
        None
    }
    /// Whether some card has foretell (CR 702.143a). False by default.
    fn has_foretell(&self) -> bool {
        false
    }
    /// Card `card`'s foretell cost (CR 702.143a). None by default.
    fn foretell_cost(&self, _card: u16) -> Option<gx_prog::spell::Pips> {
        None
    }
    /// Whether some card has plot (CR 702.170a). False by default.
    fn has_plot(&self) -> bool {
        false
    }
    /// Whether some card has a rule about plot and the top card of a library
    /// ([`gx_prog::player_rule::kind::PLOTS_TOP`]). False by default.
    fn plots_from_top(&self) -> bool {
        false
    }
    /// Card `card`'s plot cost (CR 702.170a). None by default.
    fn plot_cost(&self, _card: u16) -> Option<gx_prog::spell::Pips> {
        None
    }
    /// Whether card `card` may be cast face down for {3} (CR 708.4; morph,
    /// megamorph, disguise). False by default.
    fn has_face_down_cast(&self, _card: u16) -> bool {
        false
    }
    /// The cost of turning card `card` face up when it is face down: its morph,
    /// megamorph or disguise cost (CR 702.37e, 702.37b, 702.168a). None by
    /// default: a face-down card without one turns up for its mana cost (CR
    /// 701.40b, 701.58b).
    fn morph_cost(&self, _card: u16) -> Option<gx_prog::spell::Pips> {
        None
    }
    /// Whether card `card`'s morph ability is megamorph (CR 702.37b): turning
    /// it face up by paying its megamorph cost puts a +1/+1 counter on it.
    /// False by default.
    fn is_megamorph(&self, _card: u16) -> bool {
        false
    }
    /// The [`face_down`] profile card `card` has when cast face down (CR 708.4,
    /// 702.37a, 702.168b): [`face_down::DISGUISE`] for disguise,
    /// [`face_down::PLAIN`] otherwise. [`face_down::PLAIN`] by default.
    fn face_down_profile(&self, _card: u16) -> u8 {
        face_down::PLAIN
    }
    /// The hybrid and Phyrexian symbols of `morph_cost`, as `FLEX_PIP` legs in
    /// printed order (CR 107.4e, 602.2b). Empty by default.
    fn morph_flex(&self, _card: u16) -> &[gx_prog::spell::Leg] {
        &[]
    }
    /// The hybrid and Phyrexian symbols of `plot_cost`, as `FLEX_PIP` legs in
    /// printed order (CR 107.4e, 602.2b). Empty by default.
    fn plot_flex(&self, _card: u16) -> &[gx_prog::spell::Leg] {
        &[]
    }
    /// The hybrid and Phyrexian symbols of `suspend`'s cost, as `FLEX_PIP` legs
    /// in printed order (CR 107.4e, 602.2b). Empty by default.
    fn suspend_flex(&self, _card: u16) -> &[gx_prog::spell::Leg] {
        &[]
    }
    /// Whether some card has a "commits a crime" trigger, or a condition or
    /// count that reads the crime tally (CR 700.13, 500.4): a fact of the
    /// program, so a spell or ability looks for a crime only when it is true,
    /// and a card that asks if one was committed this turn finds it counted.
    /// False by default.
    #[rustfmt::skip]    fn has_crimes(&self) -> bool { false }
    /// Whether some card has a "damage is prevented" trigger (CR 615.13): only then is it noted.
    #[rustfmt::skip]    fn has_prevented_trigger(&self) -> bool { false }
    /// Whether some face has madness (CR 702.35a): a fact of the program, so
    /// a batch looks for a madness exile only when it is true. False by default.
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
    /// Whether face `face` of card `card` has rebound (CR 702.88a). False by default.
    fn rebound(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether face `face` of card `card` reads the zone its spell was cast
    /// from (`Cond::SourceCast`, CR 601.2a, 603.4): its cast designates the
    /// cast-from fact. False by default.
    fn reads_cast_from(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether some face has a dash or blitz rider on its alternative cost
    /// (CR 702.109a, 702.152a): a resolution looks for one only when it is
    /// true. False by default.
    fn has_alt_riders(&self) -> bool {
        false
    }
    /// The rider on the alternative cost of face `face` of card `card`
    /// (`gx_prog::casting::rider`), 0 for none. 0 by default.
    fn alt_rider(&self, card: u16, face: u8) -> u8 {
        let _ = (card, face);
        0
    }
    /// The ways to cast face `face` of card `card` besides the printed one
    /// (CR 601.2b, 118.9; the w11-casting brief fills it). None by default.
    fn casting(&self, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
        let _ = (card, face);
        &[]
    }
    /// The place of the `n`-th cost that a permission of the program asks for beside a spell's own
    /// (`gx_prog::casting::added_at`; CR 118.8). `None` by default.
    fn added_cost(&self, n: u8) -> Option<(u16, u8, u8)> {
        let _ = n;
        None
    }
    /// Whether any mana a program produces carries a restriction on how it
    /// may be spent (CR 106.12). False by default.
    fn has_restricted_mana(&self) -> bool {
        false
    }
    /// What restricted mana may be spent on (CR 106.6), at most 64 rows: a unit of class `64 + k` pays only
    /// what row `k` says (`gx-core::control::admit`). Empty by default.
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        &[]
    }
    /// Whether some row of [`mana_only`](Self::mana_only) may pay for one copy of a card and not for another
    /// (`gx_prog::mana_only::Row::tells_copies_apart`), read once with the environment.
    fn mana_tells_copies_apart(&self) -> bool {
        (self.mana_only().iter()).any(gx_prog::mana_only::Row::tells_copies_apart)
    }
    /// The mana riders (CR 106.6, 603.7a), at most 128: a unit of class `0x80 | row`
    /// pays anything and does what the row says (`gx_prog::mana_rider`).
    fn mana_riders(&self) -> &[gx_prog::mana_rider::Row] {
        &[]
    }
    /// The rare counter names the program's cards use (`gx_ir::effect::RARE_COUNTERS` indexes): name `k` of them has
    /// the counter-pool id `RARE_PLACES[k]` (CR 122.1). Empty by default.
    fn rare_counters(&self) -> &[u8] {
        &[]
    }
    /// The questions the program's cards ask about where mana came from ("mana from a Treasure was spent"), at
    /// most [`gx_prog::mana_rider::SOURCES`]: question `k` is what the source must be. Empty by default.
    fn mana_sources(&self) -> &[gx_prog::filter::Filter] {
        &[]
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
    /// Whether some check is [`AssignAsUnblocked`](gx_prog::combat::Kind::AssignAsUnblocked): the
    /// damage of a blocked attacker reads nothing when false (CR 510.1c, 609.4). By default, any check.
    fn has_as_unblocked(&self) -> bool {
        self.has_combat_checks()
    }
    /// The combat requirement and cost checks of face `face` of card `card`
    /// (CR 508.1d, 508.1g-508.1j, 509.1c-509.1f). Empty by default.
    fn combat_checks(&self, card: u16, face: u8) -> &[gx_prog::combat::Check] {
        let _ = (card, face);
        &[]
    }
    /// Whether any face carries a player rule ([`player_rules`](Self::player_rules)):
    /// readers read nothing when false (CR 402.2, 305.2, 601.3e, 702.11c); true if `has_turn_rules` is.
    fn has_player_rules(&self) -> bool {
        false
    }
    /// Whether some card has a rule that limits a search to the top cards of a
    /// library ([`gx_prog::player_rule::kind::SEARCH_TOP`], CR 701.23, 614.1a): asked once
    /// per program; a search asks nothing of the rules when false. False by default.
    fn has_search_top(&self) -> bool {
        false
    }
    /// Whether some routine gives a seat a rule for the turn (`GRANT_RULE`,
    /// CR 611.2a): the readers of `marks::link::TURN_RULE` read nothing when false.
    fn has_turn_rules(&self) -> bool {
        false
    }
    /// Whether any face has a play permission player rule (CR 601.3) or one that shows cards
    /// (`player_rule::kind::SHOWN`). False by default.
    fn has_play_permits(&self) -> bool {
        false
    }
    /// Whether any face has a rule of [`gx_prog::player_rule::kind::LOYALTY_GRANT`] (CR 606.3): asked only when a
    /// loyalty ability is out of time or used. False by default.
    #[rustfmt::skip]
    fn has_loyalty_grants(&self) -> bool { false }
    /// Whether any face has a retained-mana rule (CR 500.5). False by default.
    #[rustfmt::skip]
    fn has_retain_mana(&self) -> bool { false }
    /// Whether any face has a rule that grants flash (CR 601.3e): by default, any player rule.
    #[rustfmt::skip]
    fn has_flash_for(&self) -> bool { self.has_player_rules() }
    /// Whether any card reads the mana spent to cast a spell (CR 601.2h, 207.2c). False by default.
    fn has_mana_spent(&self) -> bool {
        false
    }
    /// Whether a routine copies a stack object (CR 707.10, 608.2h). False by default.
    fn has_spell_copy(&self) -> bool {
        false
    }
    /// Whether `is` holds for some routine id that this program has a spell, an activated or a triggered
    /// ability for. By default every id there is gets asked; a program that knows its own asks only those.
    fn some_routine(&self, is: &mut dyn FnMut(u16) -> bool) -> bool {
        (0..=u16::MAX).any(is)
    }
    /// Whether some text has a player choose a source of damage (CR 609.7a): a card's own, or that of
    /// an ability it gives another object (CR 113.10). By default read off every routine, since an ability
    /// that is given is served by its routine only: asked once, for [`Self::rare`]. False for a program
    /// without [`Self::card_masks`].
    fn has_source_pick(&self) -> bool {
        any_text(self, gx_prog::op::picks_source)
    }
    /// Whether some text exiles cards that it or another of its object's refers to (CR 607.2a), or some craft
    /// ability those that its back face may refer to (CR 702.167c); asked once, for [`Self::rare`].
    fn links_cards(&self) -> bool {
        let craft = |l: &gx_prog::spell::Leg| gx_prog::spell_legs::crafts(l.kind);
        any_text(self, gx_prog::op::links_cards)
            || self.card_masks().is_some()
                && self.some_routine(&mut |r| {
                    self.ability_by_routine(r)
                        .is_some_and(|a| a.costs.iter().any(craft))
                })
    }
    /// Whether some ability makes an effect for as long as its source remains tapped, controlled or phased
    /// in (CR 611.2b), a given ability included; asked once, for [`Self::rare`].
    fn has_source_while(&self) -> bool {
        let held =
            |p: &gx_prog::side::Permit| p.until == gx_prog::side::until::ITS_EXILER_IS_CONTROLLED;
        any_text(self, |ops| gx_prog::op::while_source(ops) != 0)
            || (0..).map_while(|i| self.permit(i)).any(held)
    }
    /// Whether some delayed triggered ability, or some text that follows damage or a draw an effect changed
    /// (CR 615.5), reads its source (CR 603.7d, 608.2h), a given ability included; asked once, for [`Self::rare`].
    fn has_delayed_source(&self) -> bool {
        let reads = |r: u16, ops: &[gx_prog::op::d02_ir_program_filters::Op]| {
            gx_prog::delayed::made_by(ops)
                .filter_map(|k| self.part(r, k))
                .filter_map(|p| self.trigger_by_routine(u16::try_from(p.arg).ok()?))
                .any(|t| gx_prog::delayed::reads_source(&t.effect))
        };
        let text = |s: &gx_prog::repl::body::Step| {
            s.act == gx_prog::repl::body::act::RUN
                && self
                    .trigger_by_routine(s.what)
                    .is_some_and(|t| gx_prog::delayed::reads_source(&t.effect))
        };
        self.card_masks().is_some()
            && ((0..=u8::MAX)
                .map_while(|k| self.repl_body(k))
                .any(|b| b.steps.iter().any(text))
                || self.some_routine(&mut |r| {
                    self.spell_by_routine(r).is_some_and(|s| reads(r, s.ops))
                        || self
                            .ability_by_routine(r)
                            .is_some_and(|a| reads(r, a.effect.ops))
                        || self
                            .trigger_by_routine(r)
                            .is_some_and(|t| reads(r, t.effect.ops))
                }))
    }
    /// The player rules of face `face` of card `card` (CR 402.2, 305.2,
    /// 601.3e, 702.11c). Empty by default.
    fn player_rules(&self, card: u16, face: u8) -> &[gx_prog::player_rule::PlayerRule] {
        let _ = (card, face);
        &[]
    }
    /// The condition while which face `face` of card `card` can't be countered (CR 101.2, 611.3a),
    /// `Cond::NONE` for always: a property of the card, not of a player, read by the `COUNTER` op. None by
    /// default.
    fn cant_be_countered(&self, card: u16, face: u8) -> Option<&gx_prog::spell::Cond> {
        let _ = (card, face);
        None
    }
    /// Whether the spell of face `face` of card `card` can't be copied (CR 101.2, 707.10).
    fn cant_be_copied(&self, card: u16, face: u8) -> bool {
        let _ = (card, face);
        false
    }
    /// Whether the triggered ability of routine `routine` can't be countered (CR 603.1a).
    fn trigger_cant_be_countered(&self, routine: u16) -> bool {
        let _ = routine;
        false
    }
    /// The place, from 1, of creature subtype `id` among the program's at most 127
    /// creature types, 0 for none: the class byte of `mana::OF_TYPE` mana (CR 106.6).
    fn creature_rank(&self, _id: u16) -> u8 {
        0
    }
    /// The bits of the class byte of `mana::OF_TYPE` mana, beside the rank, that say which questions of
    /// [`Self::mana_sources`] its source passed (CR 106.3), 0 for none.
    fn typed_mana_asks(&self) -> u8 {
        0
    }
    /// Whether any mana is limited to the type its source chose (`mana::OF_TYPE`).
    fn chosen_type_mana(&self) -> bool {
        false
    }
    /// What the mana limited to the type its source chose is for, at most three rows
    /// (`mana::typed_row`, CR 106.6).
    fn typed_mana(&self) -> &[gx_prog::mana_only::Typed] {
        &[]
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
    /// Whether any face carries a dynamic static condition (a [`static_cond`]
    /// code at or above [`static_cond::DYNAMIC`] other than
    /// [`static_cond::UNLESS_OTHER_POWER`], CR 611.3a): then `ce` rebuilds
    /// whenever any slot is dirty. Implies [`Self::has_static_conds`].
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
    /// The tree of static `i` on `(card, face)`, for [`static_cond::COMPOUND`] alone (CR 611.3a).
    fn static_cond_tree(&self, _c: u16, _f: u8, _i: u8) -> Option<static_cond::Compound<'_>> {
        None
    }
    /// Whether any face carries Ascend on a permanent (CR 702.131b).
    fn has_ascend(&self) -> bool {
        false
    }
    /// The seat designation bits some face's ability can give (`ce::designations_given`): the check
    /// asks for no other, so a set whose givers are all spent costs a seat read each time.
    fn gives_designations(&self) -> u8 {
        if self.has_ascend() { u8::MAX } else { 0 }
    }
    /// Whether any face carries an ability that makes another trigger an
    /// additional time ([`trigger_again`](Self::trigger_again), CR 603.2d):
    /// the trigger path asks nothing more when false. False by default.
    fn has_trigger_again(&self) -> bool {
        false
    }
    /// Whether any effect a card makes is a made trigger rule (CR 603.2d, 611.2b): the trigger path
    /// asks this once per program and scans records only when true. False by default.
    fn has_made_trigger_rule(&self) -> bool {
        false
    }
    /// Extra-trigger ability `k` of face `face` of card `card` (CR 603.2d),
    /// in printed order; None past the last. None by default.
    fn trigger_again(&self, card: u16, face: u8, k: u8) -> Option<gx_prog::again::Again> {
        let _ = (card, face, k);
        None
    }
    /// Sorted, distinct face/half name ids of cards present in the game (CR 201.4, 709.4a).
    fn choosable_names(&self) -> &[u32] {
        &[]
    }
    /// Number of card names legal to name (CR 201.4): ids `1..=name_count` of the release table (0 is the no-name sentinel).
    fn name_count(&self) -> u32 {
        0
    }
    /// The printed face of the card with name `id`, one of [`Program::choosable_names`] or
    /// `1..=name_count`: what "a nonland card name" is read against (CR 201.4a). `None` for an id
    /// that is no card's name; by default the face of card `id`.
    fn named_face(&self, id: u32) -> Option<Face> {
        u16::try_from(id).ok().map(|card| self.face(card, 0))
    }
    /// The name entry `number` of `1..=name_count` stands for (CR 201.2a, 201.4): the number itself, but
    /// for a card whose name an earlier card of the program has too it is that one's id, the only id an
    /// object of the name has.
    fn numbered_name(&self, number: u32) -> u32 {
        number
    }
    /// Copy-exception template `id` (11 "Patch"; CR 707.9b).
    /// [`gx_prog::copy::CopyExcept::NONE`] by default.
    fn copy_except(&self, id: u16) -> gx_prog::copy::CopyExcept {
        let _ = id;
        gx_prog::copy::CopyExcept::NONE
    }
    /// Whether some copy exception gives an ability ([`gx_prog::copy::CopyExcept::given`], CR 707.9a).
    fn has_copy_abilities(&self) -> bool {
        false
    }
    /// The filters the program's cards ask about as "a [filter] entered (died)
    /// under your control this turn" (#4400): watch `k` counts in this-turn
    /// tally id `gx_prog::spell::tally::WATCH_FROM + k`, written by gx-core's
    /// `act` beside a batch's moves. Empty by default.
    fn history_watches(&self) -> &[gx_prog::spell::tally::Watch] {
        &[]
    }
    /// What the seats' rows keep of earlier turns (CR 500.1): row `k` is tally id
    /// `gx_prog::spell::tally::KEPT_FROM + k`, written by gx-core's `control::turn` as a turn
    /// begins. Empty by default.
    fn history_kept(&self) -> &[gx_prog::spell::tally::Kept] {
        &[]
    }
    program::dungeon::items!();
    program::levels::items!();
    program::protection::items!();
    program::repl::items!();
    program::counters::items!();
    program::once::items!();
    program::side::items!();
}

/// Whether a program counts crimes (CR 700.13, 500.4): it has a crime trigger,
/// or a condition or count that reads the crime tally. Engine point: a crime
/// is counted only for a program with a crime trigger.
pub fn counts_crimes(trigger: bool, reads: bool) -> bool {
    trigger || (reads && !gx_state::mutant::on("crime-counted-only-with-a-trigger"))
}
