//! Every `Program` method is in `forward_program!`, the one list every
//! wrapper program forwards through (`impl Program for &T`, gx-web's table
//! `Book`): a method missing there would answer its default on a wrapped
//! program, as landwalk and flex mana once did on web tables. Every method
//! besides `face` also carries a neutral default body so adding a new method
//! does not force edits across every implementor. Read from the source, so a
//! method added to the trait without a default or without forwarding fails
//! here.

gx_alloc::install!();

use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Static, case_gate, layer, layout, split, static_cond,
};

const PART: &str = include_str!("../src/ce/part.rs");
const FORWARD: &str = include_str!("../src/ce/part/forward.rs");

/// The per-area groups of the trait body: each is a file under `part/program/` holding
/// a `macro_rules! items` the trait invokes as `program::<name>::items!();`.
const GROUPS: &[(&str, &str)] = &[
    ("dungeon", include_str!("../src/ce/part/program/dungeon.rs")),
    ("levels", include_str!("../src/ce/part/program/levels.rs")),
    ("once", include_str!("../src/ce/part/program/once.rs")),
    (
        "protection",
        include_str!("../src/ce/part/program/protection.rs"),
    ),
    ("repl", include_str!("../src/ce/part/program/repl.rs")),
    ("side", include_str!("../src/ce/part/program/side.rs")),
    (
        "counters",
        include_str!("../src/ce/part/program/counters.rs"),
    ),
];

/// The only `Program` methods allowed to omit a default body. Every other
/// method must have a neutral default so existing implementors need no edits.
const REQUIRED_METHODS: &[&str] = &["face"];

fn skip_line_comment(bytes: &[u8], mut i: usize) -> usize {
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    i
}

fn is_ident(b: u8) -> bool {
    b == b'_' || b.is_ascii_alphanumeric()
}

fn is_fn_keyword(bytes: &[u8], i: usize) -> bool {
    if !bytes[i..].starts_with(b"fn") {
        return false;
    }
    let before_ok = i == 0 || !is_ident(bytes[i - 1]);
    let after_ok = bytes.get(i + 2).is_some_and(u8::is_ascii_whitespace);
    before_ok && after_ok
}

fn read_fn_name(src: &str, fn_pos: usize) -> (&str, usize) {
    let bytes = src.as_bytes();
    let mut i = fn_pos + 2;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    let start = i;
    while i < bytes.len() && is_ident(bytes[i]) {
        i += 1;
    }
    (&src[start..i], i)
}

/// Scans from the end of a method name to the `;` (required) or `{`
/// (defaulted) closing its signature, skipping `//` comments and `;` inside
/// `[T; N]` array types.
fn scan_sig_end(bytes: &[u8], mut i: usize) -> (bool, usize) {
    let (mut paren, mut bracket) = (0u32, 0u32);
    while i < bytes.len() {
        if bytes[i..].starts_with(b"//") {
            i = skip_line_comment(bytes, i);
            continue;
        }
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'[' => bracket += 1,
            b']' => bracket = bracket.saturating_sub(1),
            b';' if paren == 0 && bracket == 0 => return (false, i + 1),
            b'{' if paren == 0 && bracket == 0 => return (true, i + 1),
            _ => {}
        }
        i += 1;
    }
    panic!("unterminated method signature in Program");
}

/// Scans past a `{ ... }` block starting right after its opening `{` and
/// returns `(body_slice, next_index)`.
fn scan_brace_body(src: &str, start: usize) -> (&str, usize) {
    let bytes = src.as_bytes();
    let (mut i, mut depth) = (start, 1u32);
    while i < bytes.len() && depth > 0 {
        if bytes[i..].starts_with(b"//") {
            i = skip_line_comment(bytes, i);
            continue;
        }
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        i += 1;
    }
    assert_eq!(depth, 0, "unterminated block body");
    (&src[start..i - 1], i)
}

/// Parses every top-level `fn` in the `{ ... }` block opened by `head`,
/// returning `(name, optional_body)` pairs.
fn block_methods<'a>(src: &'a str, head: &str) -> Vec<(String, Option<&'a str>)> {
    let start = src
        .find(head)
        .expect("the block is in part.rs or part/forward.rs")
        + head.len();
    let tail = &src[start..];
    let bytes = tail.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < bytes.len() {
        if bytes[i..].starts_with(b"//") {
            i = skip_line_comment(bytes, i);
            continue;
        }
        if bytes[i] == b'}' {
            break;
        }
        if is_fn_keyword(bytes, i) {
            let (name, after_name) = read_fn_name(tail, i);
            let (has_body, next) = scan_sig_end(bytes, after_name);
            if has_body {
                let (body, after_body) = scan_brace_body(tail, next);
                out.push((name.to_string(), Some(body)));
                i = after_body;
            } else {
                out.push((name.to_string(), None));
                i = next;
            }
            continue;
        }
        i += 1;
    }
    out
}

/// Every method of the trait: part.rs's own block plus each group's `items` macro.
fn trait_methods() -> Vec<(String, Option<&'static str>)> {
    let mut all = block_methods(PART, "pub trait Program {");
    for (name, src) in GROUPS {
        let start = src
            .find("macro_rules! items {")
            .unwrap_or_else(|| panic!("group {name} has no `macro_rules! items`"));
        all.extend(block_methods(&src[start..], "() => {"));
    }
    all
}

#[test]
fn groups_are_invoked_once_each_and_names_are_unique() {
    let start = PART.find("pub trait Program {").expect("the trait");
    let invoked: Vec<&str> = PART[start..]
        .lines()
        .filter_map(|l| {
            l.trim()
                .strip_prefix("program::")?
                .strip_suffix("::items!();")
        })
        .collect();
    for name in &invoked {
        assert!(
            GROUPS.iter().any(|(g, _)| g == name),
            "`program::{name}::items!();` names a group missing from GROUPS"
        );
    }
    for (name, _) in GROUPS {
        let n = invoked.iter().filter(|i| *i == name).count();
        assert_eq!(n, 1, "group {name} must be invoked exactly once, was {n}");
    }
    let mut names: Vec<String> = trait_methods().into_iter().map(|(n, _)| n).collect();
    names.sort();
    for w in names.windows(2) {
        assert_ne!(w[0], w[1], "method {} is declared twice", w[0]);
    }
}

#[test]
fn every_program_method_is_forwarded() {
    let trait_methods = trait_methods();
    let macro_start = FORWARD
        .find("macro_rules! forward_program {")
        .expect("forward_program! is in part/forward.rs");
    let forwarded = block_methods(&FORWARD[macro_start..], "($s:ident => $inner:expr) => {");

    let mut trait_names: Vec<String> = trait_methods.iter().map(|(n, _)| n.clone()).collect();
    let mut fwd_names: Vec<String> = forwarded.iter().map(|(n, _)| n.clone()).collect();
    trait_names.sort();
    fwd_names.sort();

    assert!(trait_names.len() >= 47, "{trait_names:?}");
    assert_eq!(trait_names, fwd_names);

    for (name, body) in &forwarded {
        let body = body.expect("forwarded method has a body");
        let call = format!("$inner.{name}(");
        assert!(
            body.contains(&call),
            "forward_program!::{name} must delegate via `{call}...)`, got: {body:?}"
        );
    }
}

#[test]
fn a_borrowed_program_forwards_through_the_macro() {
    assert!(
        FORWARD.contains("Program for &T {\n    crate::forward_program!(self => (**self));\n}")
    );
}

#[test]
fn only_listed_methods_are_required() {
    let trait_methods = trait_methods();
    let mut required: Vec<&str> = trait_methods
        .iter()
        .filter_map(|(name, body)| body.is_none().then_some(name.as_str()))
        .collect();
    required.sort_unstable();
    assert_eq!(
        required, REQUIRED_METHODS,
        "new Program methods must have a neutral default body so existing implementors need no edits"
    );
}

#[test]
fn parser_catches_new_required_method() {
    let sample = r#"
pub trait Program {
    fn face(&self, card: u16, face: u8) -> Face;
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [0; 5]
    }
    fn multi_line(
        &self,
        card: u16,
    ) -> bool {
        false
    }
    fn extra(&self, card: u16) -> bool;
}
"#;
    let methods = block_methods(sample, "pub trait Program {");
    let mut required: Vec<&str> = methods
        .iter()
        .filter_map(|(name, body)| body.is_none().then_some(name.as_str()))
        .collect();
    required.sort_unstable();
    assert_eq!(required, ["extra", "face"]);
}

/// Compile-time guard: a minimal `Program` implements only `face`. Adding a
/// new required method fails compilation here as well as `only_listed_methods_are_required`.
struct Minimal;

impl Program for Minimal {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
}

#[test]
fn minimal_program_uses_neutral_defaults() {
    let m = Minimal;
    let r: &dyn Program = &m;
    for p in [&m as &dyn Program, &r] {
        assert_eq!(p.subtype_types(1), 0);
        assert!(p.statics(1, 0).is_empty());
        assert!(p.part(1, 0).is_none());
    }
}

const SAMPLE_STATICS: [Static; 1] = [Static {
    routine: 7,
    parts: 1,
    zones: 0,
}];

const SAMPLE_MANA_ONLY: [gx_prog::mana_only::Row; 1] = [gx_prog::mana_only::Row::all_but(None)];

const SAMPLE_MORPH_FLEX: [gx_prog::spell::Leg; 1] = [gx_prog::spell::Leg {
    kind: gx_prog::spell::leg::FLEX_PIP,
    n: 7,
    filter: gx_prog::filter::Filter::ANY,
}];


#[rustfmt::skip]
static SAMPLE_KEPT: [gx_prog::spell::tally::Kept; 1] = [gx_prog::spell::tally::Kept { span: 1, of: 1 }];
const SAMPLE_WATCH: [gx_prog::spell::tally::Watch; 1] = [gx_prog::spell::tally::Watch { edge: 1, filter: gx_prog::filter::Filter::ANY, batches: false, span: 0 }];
const SAMPLE_CHECKS: [gx_prog::combat::Check; 1] = [gx_prog::combat::Check {
    kind: gx_prog::combat::Kind::BlockRequire,
    scope: gx_prog::combat::Scope::SelfOnly,
    flags: 0,
    pips: [0; 8],
    who: gx_prog::filter::Filter::ANY,
    by: gx_prog::filter::Filter::ANY,
    ..gx_prog::combat::Check::NONE
}];

const SAMPLE_PLAYER_RULES: [gx_prog::player_rule::PlayerRule; 1] =
    [gx_prog::player_rule::PlayerRule {
        kind: gx_prog::player_rule::kind::EXTRA_LANDS,
        n: 2,
        filter: gx_prog::filter::Filter::ANY,
    }];

const SAMPLE_GRANTS: [gx_prog::enter::Grant; 1] = [gx_prog::enter::Grant {
    types_any: 1 << 3,
    subtype: 7,
    counter: 1,
    n: 1,
    per_types: 0,
    per_subtype: 7,
    flags: 0,
    ..gx_prog::enter::Grant::NONE
}];

const SAMPLE_PICK: gx_prog::spell::ModePick = gx_prog::spell::ModePick {
    min: 1,
    max: 3,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: [0, 0, 0, 0, 1, 0, 0, 0],
    budget: 0,
};
const SAMPLE_PART: Part = Part {
    ext: 0,
    layer: layer::L7C,
    op: Op::ModPt,
    arg: 0,
    p: 1,
    t: 1,
    from_regs: false,
    cda: false,
    filter: Filter::SELF,
};

struct NonDefault;

impl Program for NonDefault {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn face_down(&self, _: u8) -> Face {
        Face {
            power: 9,
            toughness: 9,
            ..Face::FACE_DOWN
        }
    }
    fn subtypes(&self, _: u16, _: u8) -> gx_prog::filter::Subtypes {
        [1, 2, 3, 4, 5, 6]
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0b1000
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &SAMPLE_STATICS
    }
    fn layout(&self, _: u16) -> u8 {
        layout::SPLIT
    }
    fn split_flags(&self, _: u16) -> u8 {
        split::AFTERMATH
    }
    #[rustfmt::skip] fn has_aftermath(&self) -> bool { true }
    #[rustfmt::skip] fn has_chance_rows(&self) -> bool { true }
    #[rustfmt::skip] fn has_damage_pairs(&self) -> bool { true }
    #[rustfmt::skip] fn reads_combat_seats(&self) -> bool { false }
    #[rustfmt::skip] fn tally_reads(&self) -> u64 { 0x5A5A }
    fn features(&self) -> Features {
        Features { faces: true, triggers: true, flex_mana: true }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        Some(SAMPLE_PART)
    }
    fn has_landwalk(&self) -> bool {
        true
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        [10, 11, 12, 13, 14]
    }
    fn siege_subtype(&self) -> u16 {
        42
    }
    fn role_subtype(&self) -> u16 {
        43
    }
    fn attachment_subtypes(&self) -> [u16; 2] {
        [44, 45]
    }
    #[rustfmt::skip]
    fn has_entries(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_turn_entries(&self) -> bool { true }
    #[rustfmt::skip]
    fn turn_entry(&self, _: u16, _: u8) -> gx_prog::enter::Entry { gx_prog::enter::Entry { choose: [gx_prog::chosen::kind::COLOUR, 0], ..gx_prog::enter::Entry::NONE } }
    #[rustfmt::skip]
    fn has_entry_grants(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_yard_entry_grants(&self) -> bool { true }
    #[rustfmt::skip]
    fn entry_grants(&self, _: u16, _: u8) -> &[gx_prog::enter::Grant] { &SAMPLE_GRANTS }
    fn identity(&self, _: u16) -> u8 {
        0b10101
    }
    fn has_flex_pips(&self) -> bool {
        true
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    #[rustfmt::skip]
    fn has_part_filters(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_count_status(&self) -> bool { true }
    fn mode_targets(&self, _: u16) -> &[u8] {
        &[0, 1]
    }
    fn mode_pick(&self, _: u16) -> gx_prog::spell::ModePick {
        SAMPLE_PICK
    }
    #[rustfmt::skip]
    fn mode_chooser(&self, _: u16) -> u8 { gx_prog::spell::mode_chooser::ANOTHER }
    fn mode_history(&self, _: u16) -> u8 {
        gx_prog::spell::mode_history::THIS_GAME
    }
    fn has_hand_abilities(&self) -> bool {
        true
    }
    fn has_any_player_abilities(&self) -> bool {
        true
    }
    fn hand_abilities(&self, _: u16, _: u8) -> u8 {
        0b11
    }
    fn printed_abilities(&self, _: u16, _: u8) -> u8 {
        0b1
    }
    fn has_graveyard_abilities(&self) -> bool {
        true
    }
    fn gives_hand_abilities(&self) -> bool {
        true
    }
    fn has_graveyard_triggers(&self) -> bool {
        true
    }
    fn trigger_zone(&self, _: u16, _: u8, _: u8) -> u8 {
        2
    }
    fn has_cda(&self) -> bool {
        true
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn has_suspend(&self) -> bool {
        true
    }
    fn suspend(&self, _: u16) -> Option<(u8, gx_prog::spell::Pips)> {
        Some((4, [2, 1, 0, 0, 0, 0, 0, 0]))
    }
    fn has_foretell(&self) -> bool {
        true
    }
    fn foretell_cost(&self, _: u16) -> Option<gx_prog::spell::Pips> {
        Some([0, 1, 0, 0, 0, 0, 0, 3])
    }
    fn has_plot(&self) -> bool {
        true
    }
    fn plots_from_top(&self) -> bool {
        true
    }
    fn plot_cost(&self, _: u16) -> Option<gx_prog::spell::Pips> {
        Some([0, 0, 0, 1, 0, 0, 0, 2])
    }
    fn morph_cost(&self, _: u16) -> Option<gx_prog::spell::Pips> {
        Some([1, 2, 3, 4, 5, 6, 7, 8])
    }
    fn is_megamorph(&self, _: u16) -> bool {
        true
    }
    fn face_down_profile(&self, _: u16) -> u8 {
        gx_view::ce::part::face_down::DISGUISE
    }
    fn morph_flex(&self, _: u16) -> &[gx_prog::spell::Leg] {
        &SAMPLE_MORPH_FLEX
    }
    fn plot_flex(&self, _: u16) -> &[gx_prog::spell::Leg] {
        &SAMPLE_MORPH_FLEX
    }
    fn suspend_flex(&self, _: u16) -> &[gx_prog::spell::Leg] {
        &SAMPLE_MORPH_FLEX
    }
    fn has_madness(&self) -> bool { true }
    fn madness_cost(&self, _: u16, _: u8) -> Option<gx_prog::spell::Pips> { Some([8, 7, 6, 5, 4, 3, 2, 1]) }
    fn madness_x(&self, _: u16, _: u8) -> u8 { 1 }
    fn has_first_tap(&self) -> bool { true }
    fn has_first_counter(&self) -> bool { true }
    fn has_activated_trigger(&self) -> bool { true }
    fn has_miracle(&self) -> bool { true }
    fn gives_split_second(&self) -> bool { false }
    fn miracle(&self, _: u16, _: u8) -> bool { true }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn mana_only(&self) -> &[gx_prog::mana_only::Row] {
        &SAMPLE_MANA_ONLY
    }
    #[rustfmt::skip]
    fn mana_tells_copies_apart(&self) -> bool { true }
    fn has_rules(&self) -> bool {
        true
    }
    fn has_unless_rules(&self) -> bool {
        true
    }
    fn has_combat_checks(&self) -> bool {
        true
    }
    #[rustfmt::skip]
    fn has_as_unblocked(&self) -> bool { false }
    fn combat_checks(&self, _: u16, _: u8) -> &[gx_prog::combat::Check] {
        &SAMPLE_CHECKS
    }
    fn has_player_rules(&self) -> bool {
        true
    }
    #[rustfmt::skip]
    fn has_play_permits(&self) -> bool { true }
    fn has_loyalty_grants(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_retain_mana(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_mana_spent(&self) -> bool { true }
    #[rustfmt::skip]
    fn has_spell_copy(&self) -> bool { true }
    fn some_routine(&self, is: &mut dyn FnMut(u16) -> bool) -> bool { is(7) }
    fn has_source_pick(&self) -> bool { true }
    fn links_cards(&self) -> bool { true }
    fn has_delayed_source(&self) -> bool { true }
    fn player_rules(&self, _: u16, _: u8) -> &[gx_prog::player_rule::PlayerRule] {
        &SAMPLE_PLAYER_RULES
    }
    fn cant_be_countered(&self, _: u16, _: u8) -> Option<&gx_prog::spell::Cond> {
        Some(&gx_prog::spell::Cond::NONE)
    }
    fn cant_be_copied(&self, _: u16, _: u8) -> bool {
        true
    }
    fn trigger_cant_be_countered(&self, _: u16) -> bool {
        true
    }
    fn has_class_levels(&self) -> bool {
        true
    }
    fn static_min_level(&self, _: u16, _: u8, _: u8) -> u8 {
        2
    }
    fn trigger_min_level(&self, _: u16, _: u8, _: u8) -> u8 {
        3
    }
    fn ability_level_req(&self, _: u16) -> (u8, u8) {
        (2, 3)
    }
    fn has_cases(&self) -> bool {
        true
    }
    fn static_requires_solved(&self, _: u16, _: u8, _: u8) -> bool {
        true
    }
    fn ability_requires_solved(&self, _: u16) -> bool {
        true
    }
    fn trigger_case_gate(&self, _: u16, _: u8, _: u8) -> u8 {
        case_gate::REQUIRES_SOLVED
    }
    fn trigger_solves_by_routine(&self, _: u16) -> bool {
        true
    }
    fn record_min_level(&self, _: u16, _: u8, _: u8, _: u8) -> u8 {
        4
    }
    fn trigger_batch(&self, _: u16) -> bool {
        true
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_start_engines(&self) -> bool {
        true
    }
    #[rustfmt::skip]
    fn has_whole_draws(&self) -> bool { true }
    fn has_yard_grants(&self) -> bool {
        true
    }
    fn static_cond(&self, _: u16, _: u8, _: u8) -> u8 {
        static_cond::MONARCH
    }
    fn has_dynamic_static_conds(&self) -> bool {
        true
    }
    fn static_cond_arg(&self, _: u16, _: u8, _: u8) -> (u16, u8) {
        (0b100, 3)
    }
    #[rustfmt::skip]
    fn has_ascend(&self) -> bool { true }
    #[rustfmt::skip]
    fn gives_designations(&self) -> u8 { 4 }
    fn choosable_names(&self) -> &[u32] {
        &[3, 7]
    }
    #[rustfmt::skip]
    fn name_count(&self) -> u32 { 11 }
    #[rustfmt::skip]
    fn numbered_name(&self, number: u32) -> u32 { number + 7 }
    fn ward_life(&self, _: u16, _: u8) -> u8 {
        2
    }
    #[rustfmt::skip]
    fn has_sagas(&self) -> bool { true }
    #[rustfmt::skip]
    fn attraction_subtype(&self) -> u16 { 46 }
    #[rustfmt::skip]
    fn lights(&self, _: u16, _: u8) -> u8 { 0b10_0110 }
    fn saga_subtype(&self) -> u16 {
        44
    }
    fn final_chapter(&self, _: u16, _: u8) -> u8 {
        3
    }
    fn trigger_chapter(&self, _: u16, _: u8, _: u8) -> u8 {
        2
    }
    fn read_ahead(&self, _: u16, _: u8) -> bool {
        true
    }
    #[rustfmt::skip]
    fn has_rooms(&self) -> bool { true }
    fn trigger_door(&self, _: u16, _: u8, _: u8) -> u8 {
        2
    }
    #[rustfmt::skip]
    fn has_end_costs(&self) -> bool { false }
    fn end_cost(&self, _: u16, _: u8) -> Option<gx_prog::spell::Pips> {
        Some([1, 0, 0, 0, 0, 0, 0, 0])
    }
    #[rustfmt::skip]
    fn has_bands(&self) -> bool { true }
    fn trigger_band(&self, _: u16, _: u8, _: u8) -> u32 {
        0x04_030B
    }
    fn ability_band(&self, _: u16) -> u32 {
        0xFF_010B
    }
    #[rustfmt::skip]
    fn has_prepare(&self) -> bool { true }
    fn enters_prepared(&self, _: u16, _: u8) -> bool {
        true
    }
    fn copy_except(&self, _: u16) -> gx_prog::copy::CopyExcept {
        gx_prog::copy::CopyExcept { flags: 4, ..gx_prog::copy::CopyExcept::NONE }
    }
    #[rustfmt::skip]
    fn history_watches(&self) -> &[gx_prog::spell::tally::Watch] { &SAMPLE_WATCH }
    fn history_kept(&self) -> &[gx_prog::spell::tally::Kept] { &SAMPLE_KEPT }
    #[rustfmt::skip]
    fn reads_arrivals(&self) -> bool { true }
    #[rustfmt::skip]
    fn reads_counters_put(&self) -> bool { true }
    fn reads_pairs(&self) -> bool { true }
    fn keeps_choices(&self) -> bool { true }
    #[rustfmt::skip]
    fn mana_with_prev(&self, _: u16) -> bool { true }
}

struct Wrap(NonDefault);

impl Program for Wrap {
    gx_view::forward_program!(self => &self.0);
}

fn assert_forwards_non_default(p: &dyn Program) {
    assert_eq!(p.face(5, 0).name, 6);
    assert_eq!(p.face_down(0).power, 9);
    assert_eq!(p.subtypes(1, 0), [1, 2, 3, 4, 5, 6]);
    assert_eq!(p.subtype_types(1), 0b1000);
    assert_eq!(p.statics(1, 0), &SAMPLE_STATICS);
    assert_eq!(p.layout(1), layout::SPLIT);
    assert_eq!(p.split_flags(1), split::AFTERMATH);
    assert!(p.has_aftermath() && p.has_chance_rows() && p.has_damage_pairs() && !p.reads_combat_seats() && p.features().faces && p.tally_reads() == 0x5A5A);
    assert_eq!(p.part(7, 0), Some(SAMPLE_PART));
    assert!(p.features().triggers && p.features().flex_mana);
    assert!(p.has_landwalk());
    assert_eq!(p.basic_land_subtypes(), [10, 11, 12, 13, 14]);
    assert_eq!(p.siege_subtype(), 42);
    assert_eq!(p.role_subtype(), 43);
    assert_eq!(p.attachment_subtypes(), [44, 45]);
    assert!(p.has_entries() && p.has_turn_entries() && p.turn_entry(1, 0).choose == [gx_prog::chosen::kind::COLOUR, 0]);
    assert!(p.has_entry_grants());
    assert!(p.has_yard_entry_grants());
    assert_eq!(p.entry_grants(1, 0), &SAMPLE_GRANTS);
    assert_eq!(p.identity(1), 0b10101);
    assert!(p.has_flex_pips());
    assert!(p.has_cost_mods());
    assert!(p.has_part_filters());
    assert!(p.has_count_status());
    assert_eq!(p.mode_targets(1), &[0, 1]);
    assert_eq!(p.mode_pick(1), SAMPLE_PICK);
    assert_eq!(p.mode_chooser(1), gx_prog::spell::mode_chooser::ANOTHER);
    assert_eq!(p.mode_history(1), gx_prog::spell::mode_history::THIS_GAME);
    assert!(p.has_hand_abilities());
    assert!(p.has_any_player_abilities());
    assert_eq!(p.hand_abilities(1, 0), 0b11);
    assert_eq!(p.printed_abilities(1, 0), 0b1);
    assert!(p.has_graveyard_abilities());
    assert!(p.gives_hand_abilities());
    assert!(p.has_graveyard_triggers());
    assert_eq!(p.trigger_zone(1, 0, 0), 2);
    assert!(p.has_cda());
    assert!(p.has_casting() && p.has_suspend() && p.has_foretell() && p.has_plot());
    assert!(p.plots_from_top());
    assert_eq!(p.suspend(0), Some((4, [2, 1, 0, 0, 0, 0, 0, 0])));
    assert_eq!(p.foretell_cost(0), Some([0, 1, 0, 0, 0, 0, 0, 3]));
    assert_eq!(p.plot_cost(0), Some([0, 0, 0, 1, 0, 0, 0, 2]));
    assert_eq!(p.morph_cost(0), Some([1, 2, 3, 4, 5, 6, 7, 8]));
    assert!(p.is_megamorph(0));
    assert_eq!(
        p.face_down_profile(0),
        gx_view::ce::part::face_down::DISGUISE
    );
    assert_eq!(p.morph_flex(0), &SAMPLE_MORPH_FLEX);
    assert_eq!(p.plot_flex(0), &SAMPLE_MORPH_FLEX);
    assert_eq!(p.suspend_flex(0), &SAMPLE_MORPH_FLEX);
    assert!(p.has_madness() && p.madness_x(0, 0) == 1);
    assert!(p.has_miracle() && p.miracle(0, 0));
    assert!(!p.gives_split_second());
    assert!(p.has_first_tap() && p.has_first_counter() && p.has_activated_trigger());
    assert_eq!(p.madness_cost(0, 0), Some([8, 7, 6, 5, 4, 3, 2, 1]));
    assert!(p.has_restricted_mana() && p.mana_tells_copies_apart());
    assert_eq!(p.mana_only(), &SAMPLE_MANA_ONLY);
    assert!(p.has_rules());
    assert!(p.has_unless_rules());
    assert!(p.has_combat_checks() && !p.has_as_unblocked());
    assert_eq!(p.combat_checks(1, 0), &SAMPLE_CHECKS);
    assert!(p.has_player_rules());
    assert!(p.has_play_permits());
    assert!(p.has_loyalty_grants());
    assert!(p.has_retain_mana());
    assert!(p.has_mana_spent());
    assert!(p.has_spell_copy());
    assert!(p.has_source_pick() && p.links_cards());
    assert!(p.some_routine(&mut |r| r == 7) && !p.some_routine(&mut |r| r != 7));
    assert!(p.has_delayed_source());
    assert_eq!(p.player_rules(1, 0), &SAMPLE_PLAYER_RULES);
    assert!(p.cant_be_countered(1, 0).is_some());
    assert!(p.cant_be_copied(1, 0));
    assert!(p.trigger_cant_be_countered(1));
    assert!(p.has_class_levels());
    assert_eq!(p.static_min_level(1, 0, 0), 2);
    assert_eq!(p.trigger_min_level(1, 0, 0), 3);
    assert_eq!(p.ability_level_req(1), (2, 3));
    assert!(p.has_cases() && p.static_requires_solved(1, 0, 0) && p.ability_requires_solved(1));
    assert_eq!(p.trigger_case_gate(1, 0, 0), case_gate::REQUIRES_SOLVED);
    assert!(p.trigger_solves_by_routine(1) && p.trigger_batch(1));
    assert_eq!(p.record_min_level(1, 0, 0, 0), 4);
    assert!(
        p.has_static_conds()
            && p.has_start_engines()
            && p.has_yard_grants()
            && p.has_whole_draws()
            && p.has_dynamic_static_conds()
            && p.has_ascend()
            && p.gives_designations() == 4
    );
    assert_eq!(p.static_cond(1, 0, 0), static_cond::MONARCH);
    assert_eq!(p.static_cond_arg(1, 0, 0), (0b100, 3));
    assert_eq!(p.choosable_names(), &[3, 7]);
    assert_eq!(p.name_count(), 11);
    assert_eq!(p.numbered_name(4), 11);
    assert_eq!(p.ward_life(1, 0), 2);
    assert!(p.has_sagas() && p.read_ahead(1, 0) && p.has_rooms() && p.has_bands());
    assert_eq!(p.saga_subtype(), 44);
    assert_eq!((p.attraction_subtype(), p.lights(1, 0)), (46, 0b10_0110));
    assert_eq!(p.final_chapter(1, 0), 3);
    assert_eq!(p.trigger_chapter(1, 0, 0), 2);
    assert_eq!(p.trigger_door(1, 0, 0), 2);
    assert_eq!(p.trigger_band(1, 0, 0), 0x04_030B);
    assert_eq!(p.ability_band(1), 0xFF_010B);
    assert!(!p.has_end_costs());
    assert!(p.has_prepare() && p.enters_prepared(1, 0) && p.reads_arrivals() && p.reads_counters_put() && p.reads_pairs() && p.keeps_choices() && p.mana_with_prev(1));
    assert_eq!(p.copy_except(1).flags, gx_prog::copy::flag::NO_COST);
    assert_eq!(p.history_watches(), &SAMPLE_WATCH[..]);
    assert_eq!(p.history_kept(), &SAMPLE_KEPT[..]);
}

#[test]
fn forwarder_does_not_fall_back_to_defaults() {
    assert_forwards_non_default(&Wrap(NonDefault));
    assert_forwards_non_default(&&NonDefault);
}
