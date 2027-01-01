//! Tables made by hand, just inside and just past each limit of the search.

use gx_core::payment::search::{Answer, Why};
use gx_core::payment::table::{
    FEES, Goes, Own, Plain, Play, Row, Seat, State, Yield, Zone, flag, how,
};
use gx_state::event::mana;

use super::{B, C, G, R, U, W, empty_play, restr_key, run_case, w_word};

/// 11 distinct pool cells + 1 free row adding 12th key -> exactly 12 cells.
/// Expected from rules: Yes (valid plan).
#[test]
fn eleven_cells_fits_with_free() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(U, 1);
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    for c in 1u8..=11 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let play = empty_play([0, 1, 0, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// 12 distinct pool cells, free row adds a key ALREADY in pool ({W}) -> stays 12 cells.
/// Expected from rules: Yes (valid plan).
#[test]
fn twelve_cells_same_key_merges() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    assert!(state.add(w_word(W, 1)));
    for c in 1u8..=11 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let play = empty_play([2, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// paid==true (plain source covers total) with 12 unspendable cells already in pool -> 13th key!
/// Expected from rules: NOT Yes (Limit(Pool) or No).
#[test]
fn twelve_cells_plain_overflow_paid_true() {
    let mut state = State::default();
    for c in 1u8..=12 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let plain = [Plain {
        key: mana::key(0, 0, mana::GENERIC),
        mask: 1 << W,
        n: 1,
    }];
    let mut play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play.plain = &plain;
    let (b, w, rep) = run_case(&Seat::NONE, &state, &play, false);
    assert_ne!(b, Answer::Yes);
    assert_eq!(b, w);
    assert_eq!(rep, None);
}

/// Pool has 12 cells: Cell 0 = {G}, Cell 1 = non-generic {W} (key == 0u16!), Cells 2..11 = 10 restricted {C}.
/// Row 0 spends {G} (emptying Cell 0 to 0u32) and sacs Obj 0 to Yard (for delve {1}).
/// Row 1 spends non-generic {W} (Cell 1, key==0) freeing Cell 1 (10 cells left), and adds {U} + {R} (12 cells!).
/// Expected from rules (12-cell pool): Yes with replayable plan [Row 0, Row 1].
#[test]
fn twelve_cells_key_zero_freed_in_fits() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.card = 0b11;
    seat.yields = 1;
    seat.add[0].words = [w_word(U, 1), w_word(R, 1)];
    seat.fees = 2;
    seat.fee[0].pips[usize::from(G)] = 1;
    seat.fee[1].pips[usize::from(W)] = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 0,
        fee: 1,
        flags: (Goes::Yard as u8) << flag::OWN,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        fee: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    assert!(state.add(w_word(G, 1)));
    assert!(state.add(mana::word(mana::key(0, W, 0), 1))); // key == 0u16!
    for c in 1u8..=10 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let mut play = empty_play([0, 1, 0, 1, 0, 0, 0, 1]);
    play.delve = 0b01;
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// 3-step crowded pool where [Row 0, Row 1] poisons `seen` before [Row 1, Row 0] reaches Row 2.
/// Expected from rules: Yes (or safe Limit(Pool), never No and never unreplayable Yes).
#[test]
fn thirteen_cells_three_step_seen_poison() {
    let mut seat = Seat::NONE;
    seat.objs = 3;
    seat.field = 0b111;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(U, 1);
    seat.add[1].words[0] = w_word(R, 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.fee[0].pips[usize::from(G)] = 1;
    seat.rows = 3;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        fee: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[2] = Row {
        obj: 2,
        add: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 0b111,
        ..State::default()
    };
    assert!(state.add(w_word(W, 1)));
    assert!(state.add(w_word(G, 1)));
    for c in 1u8..=10 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let play = empty_play([0, 1, 0, 2, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_ne!(b, Answer::No);
    assert_eq!(b, w);
    if w == Answer::Yes {
        assert_eq!(rep, Some(Ok(())));
    }
}

/// 3-part Yard chain where only a unique assignment frees delve card 0.
/// Expected from rules: Yes (valid plan).
#[test]
fn three_yard_parts_chain() {
    let mut seat = Seat::NONE;
    seat.objs = 4;
    seat.yard = 0b1111;
    seat.card = 0b1111;
    let state = State {
        yard: 0b1111,
        ..State::default()
    };
    let own = [
        Own {
            set: 0b0110,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {1, 2}
        Own {
            set: 0b1100,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {2, 3}
        Own {
            set: 0b0011,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {0, 1}
    ];
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    play.own = &own;
    play.delve = 0b0001;
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// 3 Yard parts where exactly 1 of 2 delve cards MUST be eaten, leaving 1 for delve.
/// Expected from rules: Yes for {1}, No for {2}.
#[test]
fn one_delve_must_be_eaten() {
    let mut seat = Seat::NONE;
    seat.objs = 4;
    seat.yard = 0b1111;
    seat.card = 0b1111;
    let state = State {
        yard: 0b1111,
        ..State::default()
    };
    let own = [
        Own {
            set: 0b1100,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {2, 3}
        Own {
            set: 0b0101,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {0, 2}
        Own {
            set: 0b1010,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {1, 3}
    ];
    let mut play1 = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    play1.own = &own;
    play1.delve = 0b0011; // {0, 1}
    let (b, w, rep) = run_case(&seat, &state, &play1, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let mut play2 = empty_play([0, 0, 0, 0, 0, 0, 0, 2]);
    play2.own = &own;
    play2.delve = 0b0011;
    let (b, w, _) = run_case(&seat, &state, &play2, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// 4 Own parts (OWN=4): 2 Field + 2 Yard, with play.delve bits set on Field cards too.
/// Expected from rules: Yes (valid plan).
#[test]
fn four_parts_mixed_field_and_yard_delve() {
    let mut seat = Seat::NONE;
    seat.objs = 5;
    seat.field = 0b00011;
    seat.yard = 0b11100;
    seat.card = 0b11111;
    let state = State {
        field: 0b00011,
        yard: 0b11100,
        ..State::default()
    };
    let own = [
        Own {
            set: 0b00011,
            from: Zone::Field,
            n: 1,
            goes: Goes::Yard,
        },
        Own {
            set: 0b00010,
            from: Zone::Field,
            n: 1,
            goes: Goes::Away,
        },
        Own {
            set: 0b11000,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {3, 4}
        Own {
            set: 0b01100,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        }, // {2, 3}
    ];
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    play.own = &own;
    play.delve = 0b00111; // {0, 1 (Field), 2 (Yard)}
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// (a) exact 255, (b) max 765 (255+255+255), (c) 766 (1 short -> No).
/// Expected from rules: Yes, Yes, No.
#[test]
fn net_255_765_766() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [w_word(W, 255), w_word(U, 255)],
        key: mana::key(0, 0, mana::GENERIC),
        mask: (1 << B) | how::EACH,
        n: 255,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 1,
        ..State::default()
    };

    let play255 = empty_play([255, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play255, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let play765 = empty_play([255, 255, 255, 0, 0, 0, 0, 0]);
    let (b, w, rep) = run_case(&seat, &state, &play765, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let play766 = empty_play([255, 255, 255, 0, 0, 0, 0, 1]);
    let (b, w, _) = run_case(&seat, &state, &play766, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}

/// left=254 uses=254 (1 ok, 2 no), left=254 uses=255 (1 no),
/// left=255 uses=255 (32 ok, 33 Limit(Steps)).
#[test]
fn cell_254_vs_255() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.cells = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        cell: 1,
        uses: 254,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    state.left[0] = 254;

    let (b, w, rep) = run_case(&seat, &state, &empty_play([1, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let (b, w, _) = run_case(&seat, &state, &empty_play([2, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    seat.row[0].uses = 255;
    let (b, w, _) = run_case(&seat, &state, &empty_play([1, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    state.left[0] = 255;
    let (b, w, rep) = run_case(&seat, &state, &empty_play([32, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    let (b, w, _) = run_case(&seat, &state, &empty_play([33, 0, 0, 0, 0, 0, 0, 0]), false);
    assert_eq!(b, Answer::Limit(Why::Steps));
    assert_eq!(w, Answer::Limit(Why::Steps));
}

/// 12 pool + 24 plain + 1 delve (obj 31 in Yard) + 31 distinct tappers (objs 0..31) = 68 items <= 69.
/// Expected from rules: Yes (valid plan).
#[test]
fn sixty_eight_items_with_delve_and_tappers() {
    let mut seat = Seat::NONE;
    seat.objs = 32;
    seat.field = (1u32 << 31) - 1;
    seat.yard = 1u32 << 31;
    seat.card = 1u32 << 31;
    seat.yields = 2;
    seat.add[0] = Yield {
        words: [0; 2],
        key: 0,
        mask: (1 << W) | how::HELP,
        n: 1,
    };
    seat.add[1] = Yield {
        words: [0; 2],
        key: 0,
        mask: (1 << U) | how::HELP,
        n: 1,
    };
    seat.rows = 31;
    for i in 0u8..31 {
        seat.row[usize::from(i)] = Row {
            obj: i,
            add: if i < 16 { 1 } else { 2 },
            flags: flag::TAP,
            ..Row::default()
        };
    }
    let mut state = State {
        field: seat.field,
        yard: seat.yard,
        ..State::default()
    };
    for t in 0u8..6 {
        assert!(state.add(mana::word(mana::key(0, t, 0), 1)));
        assert!(state.add(mana::word(mana::key(0, t, mana::SNOW), 1)));
    }
    let mut plain = Vec::new();
    for a in 0u8..6 {
        for b in (a + 1)..6 {
            plain.push(Plain {
                key: mana::key(0, 0, 0),
                mask: (1 << a) | (1 << b),
                n: 1,
            });
        }
    }
    for a in 0u8..6 {
        for b in (a + 1)..6 {
            for c in (b + 1)..6 {
                if plain.len() < 24 {
                    plain.push(Plain {
                        key: mana::key(0, 0, 0),
                        mask: (1 << a) | (1 << b) | (1 << c),
                        n: 1,
                    });
                }
            }
        }
    }
    let mut sets = [0u32; 4];
    for i in 0u32..31 {
        let pat = i & 15;
        for (b, set) in sets.iter_mut().enumerate() {
            if pat >> b & 1 != 0 {
                *set |= 1 << i;
            }
        }
    }
    let own = [
        Own {
            set: sets[0],
            from: Zone::Field,
            n: 0,
            goes: Goes::Stays,
        },
        Own {
            set: sets[1],
            from: Zone::Field,
            n: 0,
            goes: Goes::Stays,
        },
        Own {
            set: sets[2],
            from: Zone::Field,
            n: 0,
            goes: Goes::Stays,
        },
        Own {
            set: sets[3],
            from: Zone::Field,
            n: 15,
            goes: Goes::Stays,
        },
    ];
    let play = Play {
        total: [1, 1, 1, 1, 1, 1, 1, 1],
        admit: 0,
        fees: [0; FEES],
        plain: &plain,
        life: 0,
        energy: 0,
        own: &own,
        sum: None,
        near: None,
        split: None,
        delve: 1u32 << 31,
        late: true,
        help: u64::MAX,
        most: u8::MAX,
        keep: 0,
    };
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Exact 36 kinds (KINDS=36) vs 37 kinds (Limit(Size)) on an unpaid table.
/// Expected: 36 kinds -> Yes (valid plan), 37 kinds -> Limit(Size).
#[test]
fn thirty_six_and_37_kinds_unpaid() {
    // 11 pool cells (keys W..C non-generic + W..G snow non-generic) + 24 multi-color plain = 35 kinds,
    // plus 1 yield adding fixed C-snow (36th kind; note words[1]==0 adds W non-generic which is ALREADY in pool!).
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0].words[0] = mana::word(mana::key(0, C, mana::SNOW), 1);
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 1,
        ..State::default()
    };
    for t in 0u8..6 {
        assert!(state.add(mana::word(mana::key(0, t, 0), 1)));
    }
    for t in 0u8..5 {
        assert!(state.add(mana::word(mana::key(0, t, mana::SNOW), 1)));
    }
    let mut plain = Vec::new();
    for m in (1u8..64).rev() {
        if m.count_ones() >= 2 && plain.len() < 24 {
            plain.push(Plain {
                key: mana::key(0, 0, 0),
                mask: m,
                n: 1,
            });
        }
    }
    // Pool alone has 11 units (6 types + 5 snow), total asks 6 snow (needs the row's C-snow!) + 6 non-snow + 0 plain needed:
    // Wait: pool has 11 cells, adding C-snow makes 12 cells (fits in pool!).
    let play = Play {
        total: [1, 1, 1, 1, 1, 1, 6, 0],
        admit: 0,
        fees: [0; FEES],
        plain: &plain,
        life: 0,
        energy: 0,
        own: &[],
        sum: None,
        near: None,
        split: None,
        delve: 0,
        late: true,
        help: u64::MAX,
        most: u8::MAX,
        keep: 0,
    };
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    // Now add 1 more yield with a 37th distinct reach (a 25th multi-color mask) -> Limit(Size)!
    let m37 = (1u8..64)
        .rev()
        .filter(|m| m.count_ones() >= 2)
        .nth(24)
        .unwrap();
    seat.yields = 2;
    seat.add[1] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, 0),
        mask: m37 | how::EACH,
        n: 1,
    };
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Limit(Why::Size));
    assert_eq!(w, Answer::Limit(Why::Size));
}

/// (a) Open helper already tapped -> No (not Limit(Open)).
/// (b) Open helper beside a closed helper that pays -> Yes.
/// (c) Open helper disabled by play.help == 0 -> No.
#[test]
fn open_helpers() {
    let mut seat = Seat::NONE;
    seat.objs = 2;
    seat.field = 0b11;
    seat.tap_open = 0b01;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [0; 2],
        key: 0,
        mask: (1 << W) | how::HELP,
        n: 1,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP | flag::OPEN,
        ..Row::default()
    };

    let mut state = State {
        field: 0b11,
        tapped: 0b01, // already tapped!
        ..State::default()
    };
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);

    // (b) Untapped open helper + closed helper on obj 1 -> Yes!
    state.tapped = 0;
    seat.rows = 2;
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let (b, w, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(w, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));

    // (c) Open helper only, disabled by play.help == 0 -> No!
    seat.rows = 1;
    let mut play_no_help = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    play_no_help.help = 0;
    let (b, w, _) = run_case(&seat, &state, &play_no_help, false);
    assert_eq!(b, Answer::No);
    assert_eq!(w, Answer::No);
}
