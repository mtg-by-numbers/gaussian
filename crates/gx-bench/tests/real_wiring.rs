//! Census of compiled card data wired into [`RealBook`] (`Program`).
//!
//! Each class checks whether data [`gx_compile::layout::compile`] emits
//! reaches the engine through `RealBook`'s [`Program`] methods. Classes in
//! [`KNOWN_GAPS`] are pinned gaps that may only shrink; any other class with
//! an unserved compiled card fails the test, and a pinned gap whose cards are
//! all served fails as stale. Prints counts only (no card names or Oracle
//! ids); skips, saying so, when the release is absent.

gx_alloc::install!();

use gx_bench::real::{RealBook, compile_row, statics};
use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_prog::casting::Casting;
use gx_prog::filter::atom;
use gx_view::derive::Program;

/// Maximum compiled pool cards sampled per class (Oracle-id order) so one
/// [`RealBook::of`] holds the whole sample without hitting routine-id caps.
const SAMPLE_CAP: usize = 1_000;

/// Pinned wiring gaps in [`RealBook`] (sorted). This list may only shrink;
/// fixing a gap is `crates/gx-bench/src` work.
const KNOWN_GAPS: &[&str] = &[];

/// A casting record with its table-relative subtype id reduced to "names a
/// subtype" (0 or 1). Two compilations number a program's subtypes from their
/// own table (02 "Subtypes in faces and filters"), so a cost
/// record's subtype (CR 702.41a) differs between the pool-wide table and
/// the book's while the record means the same; `Row.subtypes` and the filter
/// words are table-relative the same way and are not compared here either.
/// `gx-compile`'s own test pins the id a card gets.
fn table_free(c: &Casting) -> Casting {
    let mut out = Casting {
        subtype: c.subtype.min(1),
        ..*c
    };
    // A non-mana leg's filter (a kicker's sacrifice, CR 702.33a) names a
    // subtype by the same table-relative id, in its `SUBTYPE` atoms and `subs`.
    let f = &mut out.alt.filter;
    for a in f.atoms.iter_mut().filter(|a| a.kind == atom::SUBTYPE) {
        a.value = a.value.min(1);
    }
    f.subs.iter_mut().for_each(|s| *s = (*s).min(1));
    out
}

struct Class {
    name: &'static str,
    has: fn(&Row) -> bool,
    served: fn(&RealBook, u16, &Row) -> bool,
}

const CLASSES: &[Class] = &[
    Class {
        name: "flex_pips",
        has: |row| !row.flex.is_empty(),
        served: |book, id, row| {
            book.has_flex_pips() && book.flex_pips(id, 0) == row.flex.as_slice()
        },
    },
    Class {
        name: "static_conds",
        has: |row| row.statics.iter().any(|s| s.cond != 0),
        served: |book, id, row| {
            book.has_static_conds()
                && row
                    .statics
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| s.cond != 0)
                    .all(|(i, s)| {
                        if i >= row.statics.len() - usize::from(row.granted_statics) {
                            return given_cond_served(book, id, i);
                        }
                        u8::try_from(i).is_ok_and(|idx| book.static_cond(id, 0, idx) == s.cond)
                    })
        },
    },
    Class {
        name: "suspend",
        has: |row| row.mech.suspend.is_some(),
        served: |book, id, row| book.has_suspend() && book.suspend(id) == row.mech.suspend,
    },
    Class {
        name: "foretell",
        has: |row| row.mech.foretell.is_some(),
        served: |book, id, row| book.has_foretell() && book.foretell_cost(id) == row.mech.foretell,
    },
    Class {
        name: "plot",
        has: |row| row.mech.plot.is_some(),
        served: |book, id, row| book.has_plot() && book.plot_cost(id) == row.mech.plot,
    },
    Class {
        name: "face_down_cast",
        has: |row| row.mech.morph.is_some(),
        served: |book, id, row| {
            let want_profile = if row.mech.morph.is_some_and(|m| m.1) {
                gx_view::ce::part::face_down::DISGUISE
            } else {
                gx_view::ce::part::face_down::PLAIN
            };
            book.features().faces
                && book.has_face_down_cast(id)
                && book.morph_cost(id) == row.mech.morph.map(|m| m.0)
                && book.is_megamorph(id) == row.mech.megamorph
                && book.face_down_profile(id) == want_profile
        },
    },
    Class {
        name: "disguise",
        has: |row| row.mech.morph.is_some_and(|m| m.1),
        served: |book, id, row| {
            book.features().faces
                && book.has_face_down_cast(id)
                && book.morph_cost(id) == row.mech.morph.map(|m| m.0)
                && book.face_down_profile(id) == gx_view::ce::part::face_down::DISGUISE
        },
    },
    Class {
        name: "megamorph",
        has: |row| row.mech.megamorph,
        served: |book, id, row| {
            book.features().faces
                && book.has_face_down_cast(id)
                && book.morph_cost(id) == row.mech.morph.map(|m| m.0)
                && book.is_megamorph(id)
        },
    },
    Class {
        name: "morph_flex",
        has: |row| !row.morph_legs.is_empty(),
        served: |book, id, row| legs(book.morph_flex(id)) == legs(&row.morph_legs),
    },
    Class {
        name: "plot_flex",
        has: |row| !row.plot_legs.is_empty(),
        served: |book, id, row| book.plot_flex(id) == row.plot_legs.as_slice(),
    },
    Class {
        name: "suspend_flex",
        has: |row| !row.suspend_legs.is_empty(),
        served: |book, id, row| book.suspend_flex(id) == row.suspend_legs.as_slice(),
    },
    Class {
        name: "class_levels",
        has: |row| row.class.is_some(),
        served: |book, id, row| {
            let Some(want) = row.class.as_ref() else {
                return true;
            };
            book.has_class_levels()
                && want.static_min.iter().enumerate().all(|(i, &min)| {
                    u8::try_from(i).is_ok_and(|idx| book.static_min_level(id, 0, idx) == min)
                })
                && want.trigger_min.iter().enumerate().all(|(i, &min)| {
                    u8::try_from(i).is_ok_and(|idx| book.trigger_min_level(id, 0, idx) == min)
                })
        },
    },
    Class {
        name: "casting",
        has: |row| !row.casting.records.is_empty(),
        served: |book, id, row| {
            book.has_casting()
                && book
                    .casting(id, 0)
                    .iter()
                    .copied()
                    .map(|c| table_free(&c))
                    .eq(row.casting.records.iter().copied().map(|c| table_free(&c)))
        },
    },
    Class {
        name: "landwalk",
        has: |row| row.mech.landwalk != 0,
        served: |book, _, _| book.has_landwalk(),
    },
];

fn skip() {
    println!("real_wiring: SKIP: {}", ogram::ABSENT);
}

fn check_known_gaps() {
    assert!(
        KNOWN_GAPS.windows(2).all(|w| w[0] < w[1]),
        "KNOWN_GAPS must be strictly sorted"
    );
    for &name in KNOWN_GAPS {
        assert!(
            CLASSES.iter().any(|c| c.name == name),
            "KNOWN_GAPS entry `{name}` is not a class in CLASSES"
        );
    }
}

/// Whether a face after the first does not compile: `compile_row` reads the first
/// face alone, and no program takes such a card whole, so it is not counted as
/// compiled. A card whose faces all compile and that [`RealBook::of`] refuses
/// still fails the test.
fn another_face_refuses(l: &Lowered, st: &Subtypes) -> bool {
    l.faces.iter().any(|f| layout::compile(f, st).is_err())
}

/// Whether the static in row `i` of card id `id`, which the card gives to another object, reaches
/// the engine with its condition. The engine reads a given static by its routine and never as one
/// of the card's own (CR 113.10); routines are dense in book order from [`statics::BASE`].
fn given_cond_served(book: &RealBook, id: u16, i: usize) -> bool {
    let of = |card| book.row(card).map_or(&[][..], |r| &r.statics);
    let before: usize = (1..id).map(|card| of(card).len()).sum();
    let routine = usize::from(statics::BASE) + before + i;
    let (Some(s), Ok(routine)) = (of(id).get(i), u16::try_from(routine)) else {
        return false;
    };
    book.granted_static(routine).is_some_and(|g| {
        usize::from(g.parts) == s.parts.len()
            && g.cond == s.cond
            && g.cond_arg == s.arg
            && g.cond_filter == s.cond_filter.as_ref()
    })
}

/// `of` with each subtype a filter asks for left open: its number is the place in the table of the release or of
/// the few cards of a [`RealBook`], so one word has two ([`same_subtypes`] compares the words).
fn legs(of: &[gx_prog::spell::Leg]) -> Vec<gx_prog::spell::Leg> {
    let mut of = of.to_vec();
    let atoms = of.iter_mut().flat_map(|l| &mut l.filter.atoms);
    for a in atoms.filter(|a| a.kind == atom::SUBTYPE) {
        a.value = 0;
    }
    of
}

/// Whether the subtypes that card `id`'s morph cost asks for are the same words in `book` as in `row`, whose
/// numbers `names` tells.
fn same_subtypes(book: &RealBook, id: u16, row: &Row, names: &[(String, u16)]) -> bool {
    let of = |legs: &[gx_prog::spell::Leg]| -> Vec<u16> {
        let atoms = legs.iter().flat_map(|l| l.filter.atoms);
        atoms
            .filter(|a| a.kind == atom::SUBTYPE)
            .map(|a| a.value.cast_unsigned())
            .collect()
    };
    let (got, want) = (of(book.morph_flex(id)), of(&row.morph_legs));
    got.len() == want.len()
        && got.iter().zip(&want).all(|(g, w)| {
            let word = names.iter().find(|(_, n)| n == w).map(|(s, _)| s.as_str());
            word.is_some() && book.subtype_name(*g) == word
        })
}

fn check_class(
    class: &Class,
    pool: &[(&Lowered, Row)],
    names: &[(String, u16)],
) -> Option<String> {
    let sample: Vec<(&Lowered, &Row)> = pool
        .iter()
        .filter(|(_, row)| (class.has)(row))
        .take(SAMPLE_CAP)
        .map(|(l, row)| (*l, row))
        .collect();
    if sample.is_empty() {
        println!("real_wiring: {} vacuous", class.name);
        return None;
    }
    let lowered: Vec<&Lowered> = sample.iter().map(|(l, _)| *l).collect();
    let book = RealBook::of(&lowered)
        .unwrap_or_else(|e| panic!("real_wiring: {}: RealBook::of failed: {e}", class.name));
    assert_eq!(
        book.len(),
        sample.len(),
        "real_wiring: {}: RealBook card count matches sample",
        class.name
    );
    let mut unserved = 0usize;
    for (k, (_, row)) in sample.iter().enumerate() {
        let id = u16::try_from(k + 1).expect("sample index fits u16");
        let book_row = book.row(id).expect("card id is in RealBook");
        assert!(
            book_row.types == row.types
                && book_row.cost == row.cost
                && book_row.mana_value == row.mana_value
                && (class.has)(book_row),
            "real_wiring: {}: card id {id} matches compiled row",
            class.name
        );
        if !(class.served)(&book, id, row) || !same_subtypes(&book, id, row, names) {
            unserved += 1;
        }
    }
    println!(
        "real_wiring: {} cards={} unserved={unserved}",
        class.name,
        sample.len()
    );
    let pinned = KNOWN_GAPS.binary_search(&class.name).is_ok();
    if unserved > 0 && !pinned {
        return Some(format!(
            "real_wiring: {} cards={} unserved={unserved}: compiled data the real-card program ignores",
            class.name,
            sample.len()
        ));
    }
    if unserved == 0 && pinned {
        return Some(format!(
            "real_wiring: {} cards={} unserved=0: stale: remove it from KNOWN_GAPS",
            class.name,
            sample.len()
        ));
    }
    None
}

#[test]
fn compiled_card_data_reaches_the_real_program() {
    check_known_gaps();
    let Some(dir) = ogram::default_dir() else {
        return skip();
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    let pool: Vec<(&Lowered, Row)> = all
        .iter()
        .filter(|l| !another_face_refuses(l, &st))
        .filter_map(|l| compile_row(l, &st).ok().map(|r| (l, r)))
        .collect();
    let names = st.names();
    let failures: Vec<String> = CLASSES
        .iter()
        .filter_map(|c| check_class(c, &pool, &names))
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// The `cases` class (CR 720.3a, 720.3c). A Case's gates travel beside its
/// `Row`, not in it, so the class is checked on its own: every pool card that
/// compiles through `compile_case` is served by `has_cases()` and every gate.
#[test]
fn case_gates_reach_the_real_program() {
    let Some(dir) = ogram::default_dir() else {
        return skip();
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    let (mut cards, mut unserved) = (0usize, 0usize);
    for l in all.iter().filter(|l| l.case.is_some()) {
        let Ok((_, Some(want))) = gx_bench::real::case::compile_with_gates(l, &st) else {
            continue;
        };
        cards += 1;
        let book = RealBook::of(&[l]).expect("a compiled Case enters the program");
        let ok = book.has_cases()
            && want
                .static_solved
                .iter()
                .enumerate()
                .all(|(i, &s)| book.static_requires_solved(1, 0, i as u8) == s)
            && want
                .trigger_gate
                .iter()
                .enumerate()
                .all(|(i, &g)| book.trigger_case_gate(1, 0, i as u8) == g);
        unserved += usize::from(!ok);
    }
    println!("real_wiring: cases cards={cards} unserved={unserved}");
    assert_eq!(unserved, 0, "compiled Case gates the program ignores");
}

#[test]
fn printed_ability_masks_matches_ability_walk() {
    let Some(dir) = ogram::default_dir() else {
        return skip();
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the release lowers");
    let st = Subtypes::default();
    let sample: Vec<&Lowered> = all
        .iter()
        .filter(|l| !another_face_refuses(l, &st))
        .filter(|l| compile_row(l, &st).is_ok())
        .collect();
    // The first faces, and each face of more than eight abilities: under the 1,024 rows of a book.
    let long = |l: &Lowered| compile_row(l, &st).is_ok_and(|r| r.abilities.len() > 8);
    let (far, near): (Vec<&Lowered>, Vec<&Lowered>) = sample.into_iter().partition(|l| long(l));
    assert!(!far.is_empty(), "no face of more than eight abilities");
    let sample: Vec<&Lowered> = far.into_iter().chain(near).take(SAMPLE_CAP / 2).collect();
    let book = RealBook::of(&sample).expect("RealBook::of");
    let mut with_abilities = 0usize;
    for card in 0..=(sample.len() as u16 + 1) {
        for f in 0..=1u8 {
            let (got_masks, got_own) = book
                .printed_ability_masks(card, f)
                .expect("RealBook always supplies printed_ability_masks");
            let mut want_masks = [0u8; 3];
            let mut want_own = 0u8;
            for i in 0..gx_view::act_sets::MAX_ABILITIES {
                let Some(ab) = book.ability(card, f, i) else {
                    break;
                };
                want_own = i + 1;
                let bit = 1u8.checked_shl(u32::from(i)).unwrap_or(0);
                if ab.mana {
                    want_masks[1] |= bit;
                } else {
                    want_masks[0] |= bit;
                }
                if ab.tap {
                    want_masks[2] |= bit;
                }
            }
            // A face of more than eight has no masks: each says "ask".
            if want_own > 8 {
                want_masks = [0xFF, 0xFF, 0];
            }
            assert_eq!(
                (got_masks, got_own),
                (want_masks, want_own),
                "printed_ability_masks disagreed with ability() walk at card={card} face={f}"
            );
            if want_own > 0 {
                with_abilities += 1;
            }
        }
    }
    assert!(with_abilities > 0, "sample had no cards with abilities");
}
