// card-data: none (id arithmetic over the program's window constants; no card data)
//! The built-in keyword triggered ability codes and the program's routine ids
//! share one u16 key space: a keyword code inside a routine window makes a
//! card's own trigger resolve as that keyword's counter (CR 608.2c) and its
//! cost vanish (CR 118.12). Arithmetic over the two id spaces: no card data,
//! no store. The real-card program's windows end below the engine's reserved
//! `ENGINE_BASE..=0x7FFF` (D-1459-29), which holds those codes.

gx_alloc::install!();

use gx_bench::real::{TRIGGERS, statics};
use gx_core::trigger::keyword::{
    ENGINE_BASE, EXALTED_PUMP, FLANKING_DEBUFF, WARD_BASE, WARD_LIFE_BASE, is_keyword_trigger,
};

/// The program's card id space (`real_cmdr::link::ID_SPACE`): 8 routine ids
/// per card, so each window spans 0x2000.
const CARDS: u16 = 1023;
/// Routine ids per card: `BASE + card * 8 + i`.
const PER_CARD: u16 = 8;
/// One window's span for [`CARDS`] cards.
const WINDOW: u16 = 0x2000;
/// The end of the engine's reserved region: bit 15 and up (the delayed-record
/// bit, `Spell::OPPONENTS`) stay clear.
const ENGINE_END: u16 = 0x8000;

/// The keyword codes, by the name a failure should print.
const CODES: [(&str, u16); 4] = [
    ("WARD_LIFE_BASE", WARD_LIFE_BASE),
    ("WARD_BASE", WARD_BASE),
    ("EXALTED_PUMP", EXALTED_PUMP),
    ("FLANKING_DEBUFF", FLANKING_DEBUFF),
];

/// No card's trigger routine id is a built-in keyword code: the program's
/// trigger window and the engine's codes must be disjoint (CR 608.2c).
#[test]
fn no_card_trigger_routine_is_a_builtin_keyword_code() {
    for card in 1..=CARDS {
        for i in 0..PER_CARD {
            let r = TRIGGERS + card * PER_CARD + i;
            assert!(
                !is_keyword_trigger(r),
                "card {card} trigger {i}: routine {r:#06x} is a built-in keyword code"
            );
        }
    }
}

/// Every keyword code is in the reserved region, and dispatched: the codes'
/// own window is above every program routine id (D-1459-29).
#[test]
fn every_keyword_code_is_in_the_reserved_region() {
    for (name, code) in CODES {
        assert!(
            is_keyword_trigger(code),
            "{name} {code:#06x} is not dispatched"
        );
        assert!(
            (ENGINE_BASE..ENGINE_END).contains(&code),
            "{name} {code:#06x} is outside the engine's reserved region"
        );
    }
}

/// Each of the program's windows stays below the engine's reserved region:
/// spells are card ids, then the statics', abilities' and triggers' windows,
/// each 0x2000 apart for up to 1,023 cards (CR 118.12, 608.2c).
#[test]
fn the_program_windows_stay_below_the_reserved_region() {
    let (last_card, statics_base) = (CARDS, statics::BASE);
    assert!(
        last_card < statics_base,
        "the last card id {last_card:#06x} reaches the statics' window at {statics_base:#06x}"
    );
    // `statics::END` is the abilities' base and `TRIGGERS` the triggers'.
    let windows = [
        ("statics", statics::BASE),
        ("abilities", statics::END),
        ("triggers", TRIGGERS),
    ];
    for (name, base) in windows {
        assert!(
            base + WINDOW <= ENGINE_BASE,
            "the {name} window {base:#06x}..{:#06x} reaches the engine's {ENGINE_BASE:#06x}",
            base + WINDOW
        );
    }
}
