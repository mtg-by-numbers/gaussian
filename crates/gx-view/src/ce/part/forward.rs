//! `forward_program!`: the one list every wrapper program forwards through.
//! Split out of `ce/part.rs` so the trait file keeps room for new methods.

use super::Program;

/// Compact per-card bitsets (bit `card % 64` in `word[card / 64]`, OR'd over
/// all faces of `card`) for O(1) battlefield/hand filtering without virtual
/// calls per slot.
#[derive(Clone, Copy, Debug, Default)]
pub struct CardMasks<'a> {
    /// Cards with any player rule on any face.
    pub player_rules: &'a [u64],
    /// Cards with any cost modifier on any face.
    pub cost_mods: &'a [u64],
    /// Cards with suspend, foretell, or plot.
    pub special_hand: &'a [u64],
    /// Cards with any `any_player` activated ability on any face.
    pub any_player: &'a [u64],
    /// Cards with any graveyard casting record or aftermath.
    pub yard_cast: &'a [u64],
    /// Cards with any static ability on any face.
    pub statics: &'a [u64],
}

impl CardMasks<'_> {
    /// Whether `card` has its bit set in `bits`.
    #[inline(always)]
    pub fn has(bits: &[u64], card: u16) -> bool {
        let k = usize::from(card);
        bits.get(k / 64)
            .is_some_and(|w| w & (1u64 << (k % 64)) != 0)
    }

    /// Every face of every card with a player rule, a face it does not have
    /// included (its rules are none): a whole program read once.
    pub(crate) fn cards_with_rules(&self) -> impl Iterator<Item = (u16, u8)> + '_ {
        (0..=u16::MAX)
            .take(self.player_rules.len() * 64)
            .filter(|&c| Self::has(self.player_rules, c))
            .flat_map(|c| (0..3).map(move |f| (c, f)))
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
        fn dungeons(&$s) -> &[gx_prog::dungeon::Dungeon] {
            $inner.dungeons()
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
        fn subtype_name(&$s, id: u16) -> Option<&str> {
            $inner.subtype_name(id)
        }
        fn statics(&$s, card: u16, face: u8) -> &[$crate::ce::part::Static] {
            $inner.statics(card, face)
        }
        fn has_statics(&$s) -> bool {
            $inner.has_statics()
        }
        fn statics_off_field(&$s) -> Option<&[u64]> {
            $inner.statics_off_field()
        }
        fn card_masks(&$s) -> Option<$crate::ce::part::CardMasks<'_>> {
            $inner.card_masks()
        }
        fn layout(&$s, card: u16) -> u8 {
            $inner.layout(card)
        }
        fn meld_pair(&$s, card: u16) -> Option<(u16, u16)> {
            $inner.meld_pair(card)
        }
        fn split_flags(&$s, card: u16) -> u8 {
            $inner.split_flags(card)
        }
        fn has_aftermath(&$s) -> bool {
            $inner.has_aftermath()
        }
        fn has_chance_rows(&$s) -> bool {
            $inner.has_chance_rows()
        }
        fn tally_clamp(&$s) -> &gx_prog::spell::tally::Clamp {
            $inner.tally_clamp()
        }
        fn tally_reads(&$s) -> u64 {
            $inner.tally_reads()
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
        fn printed_ability_masks(&$s, card: u16, face: u8) -> Option<([u8; 3], u8)> {
            $inner.printed_ability_masks(card, face)
        }
        fn ability_by_routine(&$s, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
            $inner.ability_by_routine(routine)
        }
        fn plain_mana_word(&$s, c: u16, f: u8, i: u8) -> Option<Option<(u32, u8)>> {
            $inner.plain_mana_word(c, f, i)
        }
        fn plain_mana_multi(&$s, c: u16, f: u8, w: u8, sid: u8) -> Option<Option<(u32, u8)>> {
            $inner.plain_mana_multi(c, f, w, sid)
        }
        fn features(&$s) -> $crate::ce::part::features::Features {
            $inner.features()
        }
        fn has_mana_trigger(&$s) -> bool {
            $inner.has_mana_trigger()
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
        fn face_down_subtype(&$s, profile: u8) -> u16 {
            $inner.face_down_subtype(profile)
        }
        fn attachment_subtypes(&$s) -> [u16; 2] {
            $inner.attachment_subtypes()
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
        fn entry_bound(&$s, card: u16, face: u8) -> u8 {
            $inner.entry_bound(card, face)
        }
        fn has_entry_sizes(&$s) -> bool {
            $inner.has_entry_sizes()
        }
        fn entry(&$s, card: u16, face: u8) -> gx_prog::enter::Entry {
            $inner.entry(card, face)
        }
        fn has_turn_entries(&$s) -> bool {
            $inner.has_turn_entries()
        }
        fn turn_entry(&$s, card: u16, face: u8) -> gx_prog::enter::Entry {
            $inner.turn_entry(card, face)
        }
        fn printed_loyalty(&$s, card: u16, face: u8) -> i16 {
            $inner.printed_loyalty(card, face)
        }
        fn printed_defense(&$s, card: u16, face: u8) -> i16 {
            $inner.printed_defense(card, face)
        }
        fn entry_counter_seat(&$s, ctl: u8, owner: u8) -> u8 {
            $inner.entry_counter_seat(ctl, owner)
        }
        fn has_entry_grants(&$s) -> bool {
            $inner.has_entry_grants()
        }
        fn has_yard_entry_grants(&$s) -> bool {
            $inner.has_yard_entry_grants()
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
        fn side_flags(&$s) -> u32 {
            $inner.side_flags()
        }
        fn side_filter(&$s, table: u8, key: u32) -> Option<&gx_prog::filter::Filter> {
            $inner.side_filter(table, key)
        }
        fn cast_extra(&$s, card: u16, face: u8, record: u8) -> Option<&gx_prog::side::CastExtra> {
            $inner.cast_extra(card, face, record)
        }
        fn words(&$s, card: u16, face: u8) -> u16 {
            $inner.words(card, face)
        }
        fn pick_rules(&$s, routine: u16) -> Option<&gx_prog::side::PickRules> {
            $inner.pick_rules(routine)
        }
        fn permit_printed(&$s, card: u16, face: u8, record: u8) -> Option<u16> {
            $inner.permit_printed(card, face, record)
        }
        fn permit_made(&$s, routine: u16, index: u8) -> Option<u16> {
            $inner.permit_made(routine, index)
        }
        fn permit(&$s, at: u16) -> Option<&gx_prog::side::Permit> {
            $inner.permit(at)
        }
        fn has_count_status(&$s) -> bool {
            $inner.has_count_status()
        }
        fn mode_targets(&$s, routine: u16) -> &[u8] {
            $inner.mode_targets(routine)
        }
        fn up_to_targets(&$s, routine: u16) -> u16 {
            $inner.up_to_targets(routine)
        }
        fn target_counts(&$s, routine: u16) -> u16 {
            $inner.target_counts(routine)
        }
        fn run_word(&$s, routine: u16) -> u8 {
            $inner.run_word(routine)
        }
        fn prints_zero_mana(&$s, routine: u16) -> bool {
            $inner.prints_zero_mana(routine)
        }
        fn ability_sort(&$s, routine: u16) -> u8 {
            $inner.ability_sort(routine)
        }
        fn mana_with_prev(&$s, routine: u16) -> bool {
            $inner.mana_with_prev(routine)
        }
        fn has_run_words(&$s) -> bool {
            $inner.has_run_words()
        }
        fn trigger_count(&$s, routine: u16) -> Option<gx_prog::spell::CountRead> {
            $inner.trigger_count(routine)
        }
        fn target_totals(&$s, routine: u16) -> &[gx_prog::spell::TargetTotal] {
            $inner.target_totals(routine)
        }
        fn mode_pick(&$s, routine: u16) -> gx_prog::spell::ModePick {
            $inner.mode_pick(routine)
        }
        fn mode_chooser(&$s, routine: u16) -> u8 {
            $inner.mode_chooser(routine)
        }
        fn mode_when(&$s, routine: u16) -> Option<&gx_prog::spell::ModeWhen> {
            $inner.mode_when(routine)
        }
        fn mode_weights(&$s, routine: u16) -> &[u8] {
            $inner.mode_weights(routine)
        }
        fn mode_costs(&$s, routine: u16) -> &[gx_prog::spell::Pips] {
            $inner.mode_costs(routine)
        }
        fn mode_same(&$s, routine: u16) -> u32 {
            $inner.mode_same(routine)
        }
        fn mode_history(&$s, routine: u16) -> u8 {
            $inner.mode_history(routine)
        }
        fn trigger_cond(&$s, routine: u16) -> gx_prog::spell::Cond {
            $inner.trigger_cond(routine)
        }
        fn once_with_prev(&$s, routine: u16) -> bool {
            $inner.once_with_prev(routine)
        }
        fn once_ever(&$s, routine: u16) -> bool {
            $inner.once_ever(routine)
        }
        fn has_target_totals(&$s) -> bool {
            $inner.has_target_totals()
        }
        fn gives_split_second(&$s) -> bool {
            $inner.gives_split_second()
        }
        fn has_hand_stack_reads(&$s) -> bool {
            $inner.has_hand_stack_reads()
        }
        fn trigger_cond_members(&$s, routine: u16) -> [gx_prog::spell::Cond; 2] {
            $inner.trigger_cond_members(routine)
        }
        fn has_hand_abilities(&$s) -> bool {
            $inner.has_hand_abilities()
        }
        fn has_any_player_abilities(&$s) -> bool {
            $inner.has_any_player_abilities()
        }
        fn hand_abilities(&$s, card: u16, face: u8) -> u8 {
            $inner.hand_abilities(card, face)
        }
        fn printed_abilities(&$s, card: u16, face: u8) -> u8 {
            $inner.printed_abilities(card, face)
        }
        fn has_graveyard_abilities(&$s) -> bool {
            $inner.has_graveyard_abilities()
        }
        fn has_exile_abilities(&$s) -> bool {
            $inner.has_exile_abilities()
        }
        fn gives_hand_abilities(&$s) -> bool {
            $inner.gives_hand_abilities()
        }
        fn has_graveyard_triggers(&$s) -> bool {
            $inner.has_graveyard_triggers()
        }
        fn has_command_triggers(&$s) -> bool {
            $inner.has_command_triggers()
        }
        fn trigger_zone(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_zone(card, face, i)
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
        fn has_when_attacked(&$s) -> bool {
            $inner.has_when_attacked()
        }
        fn has_mode_costs(&$s) -> bool {
            $inner.has_mode_costs()
        }
        fn has_suspend(&$s) -> bool {
            $inner.has_suspend()
        }
        fn suspend(&$s, card: u16) -> Option<(u8, gx_prog::spell::Pips)> {
            $inner.suspend(card)
        }
        fn has_foretell(&$s) -> bool {
            $inner.has_foretell()
        }
        fn foretell_cost(&$s, card: u16) -> Option<gx_prog::spell::Pips> {
            $inner.foretell_cost(card)
        }
        fn has_plot(&$s) -> bool {
            $inner.has_plot()
        }
        fn plots_from_top(&$s) -> bool {
            $inner.plots_from_top()
        }
        fn plot_cost(&$s, card: u16) -> Option<gx_prog::spell::Pips> {
            $inner.plot_cost(card)
        }
        fn has_face_down_cast(&$s, card: u16) -> bool {
            $inner.has_face_down_cast(card)
        }
        fn morph_cost(&$s, card: u16) -> Option<gx_prog::spell::Pips> {
            $inner.morph_cost(card)
        }
        fn is_megamorph(&$s, card: u16) -> bool {
            $inner.is_megamorph(card)
        }
        fn face_down_profile(&$s, card: u16) -> u8 {
            $inner.face_down_profile(card)
        }
        fn morph_flex(&$s, card: u16) -> &[gx_prog::spell::Leg] {
            $inner.morph_flex(card)
        }
        fn plot_flex(&$s, card: u16) -> &[gx_prog::spell::Leg] {
            $inner.plot_flex(card)
        }
        fn suspend_flex(&$s, card: u16) -> &[gx_prog::spell::Leg] {
            $inner.suspend_flex(card)
        }
        fn has_madness(&$s) -> bool {
            $inner.has_madness()
        }
        fn madness_cost(&$s, card: u16, face: u8) -> Option<gx_prog::spell::Pips> {
            $inner.madness_cost(card, face)
        }
        fn madness_x(&$s, card: u16, face: u8) -> u8 {
            $inner.madness_x(card, face)
        }
        fn has_first_tap(&$s) -> bool {
            $inner.has_first_tap()
        }
        fn has_first_counter(&$s) -> bool {
            $inner.has_first_counter()
        }
        fn has_activated_trigger(&$s) -> bool {
            $inner.has_activated_trigger()
        }
        fn has_miracle(&$s) -> bool {
            $inner.has_miracle()
        }
        fn miracle(&$s, card: u16, face: u8) -> bool {
            $inner.miracle(card, face)
        }
        fn gives_miracle(&$s, card: u16, face: u8) -> bool {
            $inner.gives_miracle(card, face)
        }
        fn has_rebound(&$s) -> bool {
            $inner.has_rebound()
        }
        fn rebound(&$s, card: u16, face: u8) -> bool {
            $inner.rebound(card, face)
        }
        fn reads_cast_from(&$s, card: u16, face: u8) -> bool {
            $inner.reads_cast_from(card, face)
        }
        fn has_alt_riders(&$s) -> bool {
            $inner.has_alt_riders()
        }
        fn alt_rider(&$s, card: u16, face: u8) -> u8 {
            $inner.alt_rider(card, face)
        }
        fn casting(&$s, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
            $inner.casting(card, face)
        }
        fn added_cost(&$s, n: u8) -> Option<(u16, u8, u8)> {
            $inner.added_cost(n)
        }
        fn has_restricted_mana(&$s) -> bool {
            $inner.has_restricted_mana()
        }
        fn mana_only(&$s) -> &[gx_prog::mana_only::Row] {
            $inner.mana_only()
        }
        fn mana_tells_copies_apart(&$s) -> bool {
            $inner.mana_tells_copies_apart()
        }
        fn mana_riders(&$s) -> &[gx_prog::mana_rider::Row] {
            $inner.mana_riders()
        }
        fn rare_counters(&$s) -> &[u8] {
            $inner.rare_counters()
        }
        fn mana_sources(&$s) -> &[gx_prog::filter::Filter] {
            $inner.mana_sources()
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
        fn has_as_unblocked(&$s) -> bool {
            $inner.has_as_unblocked()
        }
        fn combat_checks(&$s, card: u16, face: u8) -> &[gx_prog::combat::Check] {
            $inner.combat_checks(card, face)
        }
        fn effect_block(&$s, routine: u16, part: u8) -> Option<&gx_prog::combat::Check> {
            $inner.effect_block(routine, part)
        }
        fn has_player_rules(&$s) -> bool {
            $inner.has_player_rules()
        }
        fn has_search_top(&$s) -> bool {
            $inner.has_search_top()
        }
        fn has_turn_rules(&$s) -> bool {
            $inner.has_turn_rules()
        }
        fn has_play_permits(&$s) -> bool {
            $inner.has_play_permits()
        }
        fn has_loyalty_grants(&$s) -> bool {
            $inner.has_loyalty_grants()
        }
        fn has_retain_mana(&$s) -> bool {
            $inner.has_retain_mana()
        }
        fn has_flash_for(&$s) -> bool {
            $inner.has_flash_for()
        }
        fn has_mana_spent(&$s) -> bool {
            $inner.has_mana_spent()
        }
        fn has_spell_copy(&$s) -> bool {
            $inner.has_spell_copy()
        }
        fn links_cards(&$s) -> bool {
            $inner.links_cards()
        }
        fn some_routine(&$s, is: &mut dyn FnMut(u16) -> bool) -> bool {
            $inner.some_routine(is)
        }
        fn has_source_pick(&$s) -> bool {
            $inner.has_source_pick()
        }
        fn has_source_while(&$s) -> bool {
            $inner.has_source_while()
        }
        fn has_delayed_source(&$s) -> bool {
            $inner.has_delayed_source()
        }
        fn player_rules(&$s, card: u16, face: u8) -> &[gx_prog::player_rule::PlayerRule] {
            $inner.player_rules(card, face)
        }
        fn cant_be_countered(&$s, card: u16, face: u8) -> Option<&gx_prog::spell::Cond> {
            $inner.cant_be_countered(card, face)
        }
        fn cant_be_copied(&$s, card: u16, face: u8) -> bool {
            $inner.cant_be_copied(card, face)
        }
        fn trigger_cant_be_countered(&$s, routine: u16) -> bool {
            $inner.trigger_cant_be_countered(routine)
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
        fn creature_rank(&$s, id: u16) -> u8 {
            $inner.creature_rank(id)
        }
        fn typed_mana_asks(&$s) -> u8 {
            $inner.typed_mana_asks()
        }
        fn chosen_type_mana(&$s) -> bool {
            $inner.chosen_type_mana()
        }
        fn typed_mana(&$s) -> &[gx_prog::mana_only::Typed] {
            $inner.typed_mana()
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
        fn ward_parts(&$s, i: u8) -> Option<(gx_prog::spell::Pips, &[gx_prog::spell::Leg])> {
            $inner.ward_parts(i)
        }
        fn enchant_controller(&$s, card: u16, face: u8) -> u8 {
            $inner.enchant_controller(card, face)
        }
        fn has_enchant_filters(&$s) -> bool {
            $inner.has_enchant_filters()
        }
        fn enchant_filter(&$s, card: u16, face: u8) -> Option<&gx_prog::filter::Filter> {
            $inner.enchant_filter(card, face)
        }
        fn hexproof_from(&$s, card: u16, face: u8) -> (u8, u16) {
            $inner.hexproof_from(card, face)
        }
        fn protection_filters(&$s, card: u16, face: u8) -> &[gx_prog::filter::Filter] {
            $inner.protection_filters(card, face)
        }
        fn granted_protection_filter(&$s, id: u8) -> Option<&gx_prog::filter::Filter> {
            $inner.granted_protection_filter(id)
        }
        fn granted_protection_keeps(&$s, id: u8) -> u8 {
            $inner.granted_protection_keeps(id)
        }
        fn granted_static(&$s, routine: u16) -> Option<$crate::ce::part::GrantedStatic<'_>> {
            $inner.granted_static(routine)
        }
        fn gives_cast_ban(&$s) -> bool {
            $inner.gives_cast_ban()
        }
        fn gives_wide_rule(&$s) -> bool {
            $inner.gives_wide_rule()
        }
        fn effects_bar_targets(&$s) -> bool {
            $inner.effects_bar_targets()
        }
        fn gives_replacement(&$s) -> bool {
            $inner.gives_replacement()
        }
        fn gives_spell_cost(&$s) -> bool {
            $inner.gives_spell_cost()
        }
        fn trigger_batch(&$s, routine: u16) -> bool {
            $inner.trigger_batch(routine)
        }
        fn has_static_conds(&$s) -> bool {
            $inner.has_static_conds()
        }
        fn has_start_engines(&$s) -> bool {
            $inner.has_start_engines()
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
        fn static_cond_filter(&$s, card: u16, face: u8, i: u8) -> Option<&gx_prog::filter::Filter> {
            $inner.static_cond_filter(card, face, i)
        }
        fn static_cond_tree(&$s, card: u16, face: u8, i: u8) -> Option<gx_prog::static_cond::Compound<'_>> {
            $inner.static_cond_tree(card, face, i)
        }
        fn has_ascend(&$s) -> bool {
            $inner.has_ascend()
        }
        fn gives_designations(&$s) -> u8 {
            $inner.gives_designations()
        }
        fn has_trigger_again(&$s) -> bool {
            $inner.has_trigger_again()
        }
        fn has_made_trigger_rule(&$s) -> bool {
            $inner.has_made_trigger_rule()
        }
        fn trigger_again(&$s, card: u16, face: u8, k: u8) -> Option<gx_prog::again::Again> {
            $inner.trigger_again(card, face, k)
        }
        fn choosable_names(&$s) -> &[u32] {
            $inner.choosable_names()
        }
        fn name_count(&$s) -> u32 {
            $inner.name_count()
        }
        fn named_face(&$s, id: u32) -> Option<$crate::ce::part::Face> {
            $inner.named_face(id)
        }
        fn numbered_name(&$s, number: u32) -> u32 {
            $inner.numbered_name(number)
        }
        fn has_cant_move(&$s) -> bool {
            $inner.has_cant_move()
        }
        fn has_cant_enter(&$s) -> bool {
            $inner.has_cant_enter()
        }
        fn has_whole_draws(&$s) -> bool {
            $inner.has_whole_draws()
        }
        fn has_repl_defs(&$s) -> bool {
            $inner.has_repl_defs()
        }
        fn has_yard_grants(&$s) -> bool {
            $inner.has_yard_grants()
        }
        fn repl_defs(&$s, card: u16, face: u8) -> &[$crate::repl_index::ReplDef] {
            $inner.repl_defs(card, face)
        }
        fn repl_filter(&$s, card: u16, face: u8, k: u16) -> Option<&gx_prog::filter::Filter> {
            $inner.repl_filter(card, face, k)
        }
        fn repl_cond(&$s, card: u16, face: u8, k: u16) -> Option<(&gx_prog::spell::Cond, u16)> {
            $inner.repl_cond(card, face, k)
        }
        fn repl_token(&$s, card: u16, rider: u16) -> u16 {
            $inner.repl_token(card, rider)
        }
        fn repl_body(&$s, k: u8) -> Option<&gx_prog::repl::body::Body> {
            $inner.repl_body(k)
        }
        fn has_repl_routines(&$s) -> bool {
            $inner.has_repl_routines()
        }
        fn repl_routine(&$s, routine: u16) -> Option<$crate::repl_index::ReplDef> {
            $inner.repl_routine(routine)
        }
        fn repl_routine_at(&$s, routine: u16, index: u16) -> Option<$crate::repl_index::ReplDef> {
            $inner.repl_routine_at(routine, index)
        }
        fn rare(&$s) -> u32 {
            $inner.rare()
        }
        fn rare_scan(&$s) -> u32 {
            $inner.rare_scan()
        }
        fn attraction_subtype(&$s) -> u16 {
            $inner.attraction_subtype()
        }
        fn lights(&$s, card: u16, face: u8) -> u8 {
            $inner.lights(card, face)
        }
        fn has_stickers(&$s) -> bool {
            $inner.has_stickers()
        }
        fn counts_stickers(&$s) -> bool {
            $inner.counts_stickers()
        }
        fn sticker_sheet(&$s, card: u16) -> Option<&gx_prog::sticker::Sheet> {
            $inner.sticker_sheet(card)
        }
        fn name_words(&$s, name: u32) -> &[u16] {
            $inner.name_words(name)
        }
        fn name_of(&$s, words: &[u16]) -> u32 {
            $inner.name_of(words)
        }
        fn has_sagas(&$s) -> bool {
            $inner.has_sagas()
        }
        fn saga_subtype(&$s) -> u16 {
            $inner.saga_subtype()
        }
        fn final_chapter(&$s, card: u16, face: u8) -> u8 {
            $inner.final_chapter(card, face)
        }
        fn trigger_chapter(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_chapter(card, face, i)
        }
        fn read_ahead(&$s, card: u16, face: u8) -> bool {
            $inner.read_ahead(card, face)
        }
        fn has_counter_limits(&$s) -> bool {
            $inner.has_counter_limits()
        }
        fn counter_limit(&$s, card: u16, face: u8) -> Option<(u8, u16)> {
            $inner.counter_limit(card, face)
        }
        fn has_rooms(&$s) -> bool {
            $inner.has_rooms()
        }
        fn trigger_door(&$s, card: u16, face: u8, i: u8) -> u8 {
            $inner.trigger_door(card, face, i)
        }
        fn has_end_costs(&$s) -> bool {
            $inner.has_end_costs()
        }
        fn end_cost(&$s, routine: u16, part: u8) -> Option<gx_prog::spell::Pips> {
            $inner.end_cost(routine, part)
        }
        fn has_bands(&$s) -> bool {
            $inner.has_bands()
        }
        fn trigger_band(&$s, card: u16, face: u8, i: u8) -> u32 {
            $inner.trigger_band(card, face, i)
        }
        fn ability_band(&$s, routine: u16) -> u32 {
            $inner.ability_band(routine)
        }
        fn has_prepare(&$s) -> bool {
            $inner.has_prepare()
        }
        fn enters_prepared(&$s, card: u16, face: u8) -> bool {
            $inner.enters_prepared(card, face)
        }
        fn has_damage_pairs(&$s) -> bool {
            $inner.has_damage_pairs()
        }
        fn reads_combat_seats(&$s) -> bool {
            $inner.reads_combat_seats()
        }
        fn has_crimes(&$s) -> bool {
            $inner.has_crimes()
        }
        fn has_prevented_trigger(&$s) -> bool {
            $inner.has_prevented_trigger()
        }
        fn copy_except(&$s, id: u16) -> gx_prog::copy::CopyExcept {
            $inner.copy_except(id)
        }
        fn has_copy_abilities(&$s) -> bool {
            $inner.has_copy_abilities()
        }
        fn history_watches(&$s) -> &[gx_prog::spell::tally::Watch] {
            $inner.history_watches()
        }
        fn history_kept(&$s) -> &[gx_prog::spell::tally::Kept] {
            $inner.history_kept()
        }
        fn reads_counters_put(&$s) -> bool {
            $inner.reads_counters_put()
        }
        fn reads_fought(&$s) -> bool {
            $inner.reads_fought()
        }
        fn reads_crewed(&$s) -> bool {
            $inner.reads_crewed()
        }
        fn reads_base_size(&$s) -> bool {
            $inner.reads_base_size()
        }
        fn reads_was_cast(&$s) -> bool {
            $inner.reads_was_cast()
        }
        fn shares_target_types(&$s) -> bool {
            $inner.shares_target_types()
        }
        fn reads_pairs(&$s) -> bool {
            $inner.reads_pairs()
        }
        fn keeps_choices(&$s) -> bool {
            $inner.keeps_choices()
        }
        fn reads_arrivals(&$s) -> bool {
            $inner.reads_arrivals()
        }
    };
}

/// A borrowed program reads as the program, so callers may hold a
/// `&dyn Program` (`derive::PullCx`).
impl<T: Program + ?Sized> Program for &T {
    crate::forward_program!(self => (**self));
}
