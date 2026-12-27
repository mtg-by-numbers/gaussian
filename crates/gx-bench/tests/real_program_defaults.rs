//! `RealBook` and the scenario runner's stand-in program are two implementations of one
//! trait (`gx_view::ce::part::Program`), and a method with a default body is silently the
//! default in whichever one does not override it: the Role subtype was 0 in every real game
//! for that reason (CR 111.10j, 704.5z). Every defaulted method is either overridden in
//! `impl Program for RealBook` (a method written there, or in one of the macros it invokes)
//! or listed in `KEPT` with the reason the default is right for a real program. A method in
//! neither place fails; so does a `KEPT` line that is stale. Read from the sources.

gx_alloc::install!();

const PART: &str = include_str!("../../gx-view/src/ce/part.rs");
/// The method-group files `pub trait Program` invokes (`program::<name>::items!()`), by name.
/// `every_method_group_is_read` fails when `part.rs` invokes a group not listed here.
const GROUPS: &[(&str, &str)] = &[
    ("dungeon", include_str!("../../gx-view/src/ce/part/program/dungeon.rs")),
    ("levels", include_str!("../../gx-view/src/ce/part/program/levels.rs")),
    ("protection", include_str!("../../gx-view/src/ce/part/program/protection.rs")),
    ("repl", include_str!("../../gx-view/src/ce/part/program/repl.rs")),
    ("side", include_str!("../../gx-view/src/ce/part/program/side.rs")),
    ("counters", include_str!("../../gx-view/src/ce/part/program/counters.rs")),
    ("once", include_str!("../../gx-view/src/ce/part/program/once.rs")),
];
const REAL: &str = include_str!("../src/real.rs");
/// The scenario runner's wrapper program, the third implementation of the trait.
const WRAPPER: &str = include_str!("../../gx-scenario/src/run/engine/oracle/program.rs");
/// The macros `impl Program for RealBook` invokes, with the file that defines each.
const MACROS: &[(&str, &str)] = &[
    ("rare_methods", include_str!("../src/real/rows.rs")),
    ("again_methods", include_str!("../src/real/rule.rs")),
    ("mode_methods", include_str!("../src/real/modal.rs")),
    ("typed_methods", include_str!("../src/real/mana.rs")),
    ("madness_methods", include_str!("../src/real/casting.rs")),
    ("count_methods", include_str!("../src/real/upto.rs")),
];

/// The defaulted methods `RealBook` leaves at the default, each with why that is right.
const KEPT: &[(&str, &str)] = &[
    ("is_creature_subtype", "reads `subtype_types`, which RealBook overrides from its subtype table"),
    ("attachment_subtypes", "finds Equipment and Aura by name through `subtype_id_end` and `subtype_name`, both overridden"),
    ("has_part_filters", "the `PART` bit of `side_flags`, which RealBook overrides"),
    ("part_filter", "table `PART` of `side_filter`, which RealBook overrides"),
    ("has_chance_rows", "no real card has a coin or die replacement or trigger yet, so false is the answer for every real program until one compiles (CR 705.3, 706.2)"),
    ("has_counter_limits", "no real card states a limit on its own counters yet: the front does not lower the release's one (not lowered for other reasons too), so the default is right until it does (CR 704.5r)"),
    ("counter_limit", "the same: no real face has one, so None is the answer for every face (CR 704.5r)"),
    ("has_source_pick", "read off RealBook's own routines once, by `rare_scan`, for the word that `rare` answers (CR 609.7a)"),
    ("rare_scan", "reads RealBook's own methods once, when `RealBook::of` makes the word that `rare` answers"),
    ("tally_reads", "derived from `tally_clamp`, which RealBook overrides from its rows"),
    ("face_down", "the plain, cloak and disguise profiles are fixed by the rules (CR 708.2, 701.58a, 702.168b); the default builds exactly those, and the stand-in differs only for a wrong engine"),
    ("printed_loyalty", "derived from `entry`, which RealBook overrides; `a_real_book_prints_the_loyalty_the_card_enters_with` shows the value"),
    ("printed_defense", "derived from `entry`, which RealBook overrides, as `printed_loyalty` is"),
    ("entry_counter_seat", "the controller the object enters under is the rule (CR 122.6a); only a wrong engine of the scenario runner answers the owner"),
    ("trigger_batch", "a compiled trigger carries the mark as `this::BATCH`, which `program_entry` reads: `a_real_batch_trigger_is_marked_by_its_row`"),
    ("has_mutate", "mutate and a mutates trigger are refused by the compiler: the same test"),
    ("mutate_target", "as `has_mutate`"),
    ("has_bands", "a counter band is refused by the compiler: the same test"),
    ("trigger_band", "as `has_bands`"),
    ("ability_band", "as `has_bands`"),
    ("has_prepare", "the engine does not ask; a prepared card says so in its `entry` row: `a_real_card_that_enters_prepared_says_so_in_its_entry`"),
    ("enters_prepared", "as `has_prepare`"),
    ("record_min_level", "`ClassRows` gates only statics, triggers and activated abilities, and the compiler refuses a level-gated record of any other list: `a_class_level_record_outside_the_gated_tables_is_refused`"),
    ("choosable_names", "the shortlist only prefaces the name universe (`name_count`, overridden), which holds every legal name (CR 201.4); an empty one changes no legal action, only what a bot sees first"),
    ("trigger_cant_be_countered", "no real card has a triggered ability that says it can't be countered yet (the front lowers no such text from the release), so false is the answer for every real trigger until one compiles (CR 603.1a)"),
    ("has_turn_entries", "no real card with an \"as this transforms\" ability compiles yet (all 4 have other front gaps), so false is right until PR 3 wires RealBook (CR 701.27i)"),
    ("turn_entry", "as `has_turn_entries` (CR 701.27i)"),
    ("granted_static", "no real card compiles a granted static routine yet, so None is right until PR 3 wires RealBook (CR 113.10, 613.1f)"),
    ("has_start_engines", "defaults to `has_static_conds`, which RealBook overrides; a follow-up owner-ok PR wires a dedicated `Statics` flag (CR 702.179a)"),
    ("has_yard_grants", "defaults to `has_repl_defs`, which RealBook overrides; a follow-up owner-ok PR wires a dedicated `Replaces` flag (CR 702.52a)"),
];

/// `src` without its `//` comments.
fn code(src: &str) -> String {
    src.lines()
        .map(|l| l.find("//").map_or(l, |i| &l[..i]))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The text between the `{` that follows `head` and its match.
fn block<'a>(src: &'a str, head: &str) -> &'a str {
    let start = src.find(head).unwrap_or_else(|| panic!("`{head}` not found")) + head.len();
    let open = start + src[start..].find('{').expect("a block") + 1;
    let mut depth = 1u32;
    for (i, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &src[open..open + i];
        }
    }
    panic!("unterminated block after `{head}`");
}

/// `(name, has_body)` for each `fn` at the top level of `body`.
fn methods(body: &str) -> Vec<(String, bool)> {
    let b = body.as_bytes();
    let (mut out, mut depth, mut i) = (Vec::new(), 0u32, 0);
    while i < b.len() {
        match b[i] {
            b'{' => depth += 1,
            b'}' => depth = depth.saturating_sub(1),
            _ if depth == 0 && body[i..].starts_with("fn ") && (i == 0 || !b[i - 1].is_ascii_alphanumeric() && b[i - 1] != b'_') => {
                let rest = &body[i + 3..];
                let end = rest.find(|c: char| !(c == '_' || c.is_ascii_alphanumeric())).unwrap();
                let name = rest[..end].to_string();
                // The signature ends at the first `{` or `;` outside `()` and `[]`.
                let (mut paren, mut j) = (0i32, i + 3 + end);
                while j < b.len() {
                    match b[j] {
                        b'(' | b'[' => paren += 1,
                        b')' | b']' => paren -= 1,
                        b';' | b'{' if paren == 0 => break,
                        _ => {}
                    }
                    j += 1;
                }
                out.push((name, b[j] == b'{'));
                i = j;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The methods of the trait with a default body.
fn defaulted() -> Vec<String> {
    let mut all = methods(block(&code(PART), "pub trait Program"));
    for (_, g) in GROUPS {
        let g = code(g);
        all.extend(methods(block(&g, "() =>")));
    }
    all.into_iter().filter(|m| m.1).map(|m| m.0).collect()
}

/// The methods `impl Program for RealBook` writes, in its body or in a macro it invokes.
fn overridden() -> Vec<String> {
    let real = code(REAL);
    let body = block(&real, "impl Program for RealBook");
    let mut out: Vec<String> = methods(body).into_iter().map(|m| m.0).collect();
    for (name, src) in MACROS {
        assert!(body.contains(&format!("{name}!(self)")), "`{name}!` is not invoked");
        let src = code(src);
        out.extend(methods(block(block(&src, &format!("macro_rules! {name}")), "=>")).into_iter().map(|m| m.0));
    }
    // A macro invocation not in MACROS would hide methods from this test.
    for line in body.lines() {
        if let Some(i) = line.find("_methods!(") {
            let name = line[..i].rsplit(|c: char| !(c == '_' || c.is_ascii_alphanumeric())).next();
            let name = format!("{}_methods", name.unwrap_or(""));
            let name = name.trim_start_matches('_');
            assert!(MACROS.iter().any(|m| m.0 == name), "macro `{name}` is not in MACROS");
        }
    }
    out
}

#[test]
fn every_default_is_overridden_or_listed() {
    let (over, kept) = (overridden(), KEPT);
    let missing: Vec<String> = defaulted()
        .into_iter()
        .filter(|m| !over.contains(m) && !kept.iter().any(|k| k.0 == m))
        .collect();
    assert!(
        missing.is_empty(),
        "Program methods with a default that RealBook neither overrides nor lists in KEPT: {missing:?}"
    );
}

#[test]
fn every_method_group_is_read() {
    let part = code(PART);
    let trait_body = block(&part, "pub trait Program");
    let invoked: Vec<&str> = trait_body
        .lines()
        .filter_map(|l| l.trim().strip_prefix("program::")?.strip_suffix("::items!();"))
        .collect();
    assert!(!invoked.is_empty(), "no `program::<name>::items!();` line in `pub trait Program`");
    for name in &invoked {
        assert!(GROUPS.iter().any(|g| g.0 == *name), "method group `{name}` is invoked by `pub trait Program` but not in GROUPS");
    }
    for (name, _) in GROUPS {
        assert!(invoked.contains(name), "GROUPS lists `{name}`, which `pub trait Program` does not invoke");
    }
}

#[test]
fn kept_lines_are_live() {
    let (over, def) = (overridden(), defaulted());
    for (name, why) in KEPT {
        assert!(def.iter().any(|d| d == name), "KEPT `{name}` is not a defaulted method");
        assert!(!over.iter().any(|o| o == name), "KEPT `{name}` is overridden by RealBook: drop the line");
        assert!(!why.trim().is_empty(), "KEPT `{name}` has no reason");
    }
}

#[test]
fn the_role_subtype_is_overridden() {
    assert!(overridden().iter().any(|m| m == "role_subtype"));
}

/// The methods of the wrapper that carry their own data and do not go through `RealBook`.
/// A fact about the cards comes from `RealBook` only (`has_mana_spent` was the wrapper's own
/// compile, which hid the gap in `RealBook`); the wrapper may change it only for a wrong engine.
const OWN: &[(&str, &str)] = &[(
    "printed_loyalty",
    "the loyalty the card prints, read from the lowered card; `a_real_book_prints_the_loyalty_the_card_enters_with` shows RealBook gives the same",
)];

#[test]
fn the_wrapper_writes_no_method_that_skips_realbook() {
    let wrapper = code(WRAPPER);
    let body = block(&wrapper, "impl Program for OracleBook");
    let named: Vec<String> = methods(body).into_iter().filter(|m| m.1).map(|m| m.0).collect();
    let mut seen = 0;
    for part in body.split("\n    fn ").skip(1) {
        let name: String = part.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        seen += 1;
        assert!(named.contains(&name), "`{name}` is a wrapper method with a body");
        let own = OWN.iter().any(|o| o.0 == name);
        assert!(own || part.contains("self.book") || part.contains(&format!("self.{name}_at(")), "wrapper `{name}` answers without RealBook: forward it (directly or through its `_at` twin), or list it in OWN");
        assert!(!own || !part.contains("self.book"), "OWN `{name}` forwards: drop the line");
    }
    assert!(seen > 5 && OWN.iter().all(|o| named.iter().any(|n| n == o.0)));
}

/// The defaulted methods the wrapper leaves at the default, each with why that is right.
const WRAPPER_KEPT: &[(&str, &str)] = &[
    ("rare", "reads the wrapper's own methods, so a wrong engine that changes one is seen"),
    ("rare_scan", "as `rare`"),
    ("entry_bound", "derived from `entry`, which the wrapper forwards"),
    ("has_flash_for", "derived from `has_player_rules`, which the wrapper forwards and which is true whenever RealBook's own answer is"),
    ("has_start_engines", "derived from `has_static_conds`, which the wrapper forwards"),
    ("has_yard_grants", "derived from `has_repl_defs`, which the wrapper forwards"),
];

/// A method the wrapper leaves out answers its default in every scenario with a real card,
/// whatever RealBook says: `has_mode_costs` was false there, so a spree spell was listed with
/// no mode to pay for (CR 702.172a) though a real game does not list it.
#[test]
fn every_default_is_in_the_wrapper_or_listed() {
    let wrapper = code(WRAPPER);
    let body = block(&wrapper, "impl Program for OracleBook");
    let mut over: Vec<String> = methods(body).into_iter().map(|m| m.0).collect();
    over.extend(methods(block(body, "fwd!")).into_iter().map(|m| m.0));
    let def = defaulted();
    let missing: Vec<&String> = def
        .iter()
        .filter(|m| !over.contains(m) && !WRAPPER_KEPT.iter().any(|k| k.0 == **m))
        .collect();
    assert!(missing.is_empty(), "Program methods the scenario runner's wrapper neither writes nor lists in WRAPPER_KEPT: {missing:?}");
    for (name, _) in WRAPPER_KEPT {
        assert!(def.iter().any(|d| d == name) && !over.iter().any(|o| o == name), "WRAPPER_KEPT `{name}` is stale: drop the line");
    }
}
