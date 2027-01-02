//! Tables made by hand at the limits of the search: a full pool, steps used at once, what the play's own
//! parts take beside the cards that pay generic pips, open helpers, and every [`Why`].

use gx_core::mana::typed;
use gx_core::payment::search::{Answer, Ask, Plan, Why, search};
use gx_core::payment::table::{
    FEES, Goes, OBJS, Own, Plain, Play, Row, Seat, Set, State, Sum, Yield, Zone, flag, how,
};
use gx_state::event::mana;

use super::{B, C, G, R, U, W, empty_play, restr_key, run_case, w_word};

/// Pool starts with 12 distinct cells (W, G, and 10 restricted C).
/// Row 0 is `free` ({T}: Add {U}). Row 1 has fee {W}{G} ({T}: Add {R}). Total = {U}{R}.
/// Taking Row 1 first frees 2 cells and adds 1 (12 -> 11), then Row 0 fits (11 -> 12) and pays.
/// Taking `free` Row 0 first overflows the pool of 12 cells.
/// Expected: Yes with a replayable plan ([Row 1, Row 0]).
#[test]
fn free_row_fills_12th_pool_cell() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(U, 1);
    seat.add[1].words[0] = w_word(R, 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(W)] = 1;
    seat.fee[0].pips[usize::from(G)] = 1;
    seat.rows = 2;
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
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    assert!(state.add(w_word(W, 1)));
    assert!(state.add(w_word(G, 1)));
    for c in 1u8..=10 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let play = empty_play([0, 1, 0, 1, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(
        rep,
        Some(Ok(())),
        "free row forced first, overflowing 12-cell pool"
    );
}

/// Two rows on DIFFERENT objects sharing cell 1 (left = 1). Row 0 is useful for {1}
/// but must NOT be taken as free because Row 1 needs cell 1 for {U}.
/// Expected: Yes (valid plan).
#[test]
fn free_row_shared_cell_across_objects() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0].words[0] = w_word(W, 1);
    seat.add[1].words[0] = w_word(U, 1);
    seat.cells = 1;
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        cell: 1,
        uses: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        cell: 1,
        uses: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 0b11,
        ..State::default()
    };
    state.left[0] = 1;
    assert!(state.add(w_word(W, 1)));
    let play = empty_play([0, 1, 0, 0, 0, 0, 0, 1]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Free row with how::SAME (W|U, n=2); must backtrack from W to U to pay Row 1's fee {U} + {U}.
/// Expected: Yes (valid plan).
#[test]
fn free_row_how_same_needs_second_color() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 2;
    seat.add[0] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, mana::GENERIC),
        mask: ((1 << W) | (1 << U)) | how::SAME,
        n: 2,
    };
    seat.add[1].words[0] = w_word(R, 1);
    seat.fees = 1;
    seat.fee[0].pips[usize::from(U)] = 1;
    seat.rows = 2;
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
    let state = State {
        field: 0b11,
        ..State::default()
    };
    let play = empty_play([0, 1, 0, 1, 0, 0, 0, 0]);
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Row 0 has flag::HURTS (life=2) while play.life=2; must NOT be taken as free over Row 1.
/// Expected: Yes (valid plan).
#[test]
fn free_row_hurts_when_play_costs_life() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 2;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        life: 2,
        flags: flag::TAP | flag::HURTS,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b11,
        life: 2,
        ..State::default()
    };
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    play.life = 2;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// 3 cards in Yard, 0 rows, 2 own parts from Yard,
/// Part 0 = {1, 2} n=1, Part 1 = {0, 1} n=1, delve = {0}, total = {1}.
/// Rules: Part 0 takes 2, Part 1 takes 1, delve takes 0 -> pays.
/// Expected: Yes with replayable plan.
#[test]
fn delve_with_two_yard_own_parts() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 3;
    seat.yard = 0b111;
    seat.card = 0b111;
    let state = State {
        yard: 0b111,
        ..State::default()
    };
    let own = [
        Own {
            set: 0b110,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        },
        Own {
            set: 0b011,
            from: Zone::Yard,
            n: 1,
            goes: Goes::Away,
        },
    ];
    let mut play = empty_play([0, 0, 0, 0, 0, 0, 0, 1]);
    play.own = &own;
    play.delve = 0b001;
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(bare, Answer::Yes);
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(
        rep,
        Some(Ok(())),
        "Parts::pick stole card 1 and consumed delve card 0"
    );
}

/// The play discards a card and exiles one from the graveyard, which is empty: the card that is discarded is
/// there for that (CR 601.2h). A token never is (CR 111.7), nor a card that the second part does not take.
#[test]
fn a_card_one_part_gives_up_pays_the_next_part() {
    let ask = |card: u32, set: u32, n: u8| {
        let mut seat = Seat::NONE;
        seat.objs = 2;
        seat.hand = 0b11;
        seat.card = card;
        let state = State {
            hand: 0b11,
            ..State::default()
        };
        let part = |set, from, goes| Own { set, from, n, goes };
        let own = [
            part(set, Zone::Yard, Goes::Away),
            part(0b11, Zone::Hand, Goes::Yard),
        ];
        let mut play = empty_play([0; 8]);
        play.own = &own;
        run_case(&seat, &state, &play, false)
    };
    let yes = (Answer::Yes, Answer::Yes, Some(Ok(())));
    assert_eq!(ask(0b11, 0b11, 1), yes);
    assert_eq!(ask(0b11, 0b10, 1), yes, "the second card is discarded");
    assert_eq!(ask(0b11, 0b11, 2), yes, "both are");
    for (card, set, n) in [(0b01, 0b10, 1), (0b11, 0, 1), (0b11, 0b01, 2)] {
        let (bare, planned, _) = ask(card, set, n);
        assert_eq!((bare, planned), (Answer::No, Answer::No), "{card:b} {set:b} {n}");
    }
}

/// Pool already has 12 distinct unspendable cells;
/// Row 0 adds 13th key {W} needed for total {W}.
/// Expected: NOT Yes with an unreplayable plan (must be No or Limit).
#[test]
fn pool_full_12_cells_unpayable() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.yields = 1;
    seat.add[0].words[0] = w_word(W, 1);
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        life: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let mut state = State {
        field: 0b1,
        life: 1,
        ..State::default()
    };
    for c in 1u8..=12 {
        assert!(state.add(mana::word(restr_key(c, C, mana::GENERIC), 1)));
    }
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (_bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    if with_plan == Answer::Yes {
        assert_eq!(
            rep,
            Some(Ok(())),
            "search returned Yes on 12-cell pool overflow, plan fails replay"
        );
    }
}

/// 12 pool cells + 24 plain + 32 tappers = 68 different things that pay, more than 65, and no rows.
/// Expected: Yes (valid plan).
#[test]
fn there_items_overflow_65() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 32;
    seat.field = u32::MAX;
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
    seat.rows = 32;
    for i in 0u8..32 {
        seat.row[usize::from(i)] = Row {
            obj: i,
            add: if i < 16 { 1 } else { 2 },
            flags: flag::TAP,
            ..Row::default()
        };
    }
    let mut state = State {
        field: u32::MAX,
        ..State::default()
    };
    // 12 distinct single-type pool cells (none with GENERIC): 6 non-snow + 6 snow.
    for t in 0u8..6 {
        assert!(state.add(mana::word(mana::key(0, t, 0), 1)));
        assert!(state.add(mana::word(mana::key(0, t, mana::SNOW), 1)));
    }
    // 24 distinct multi-color Plain masks (none with GENERIC): 15 pairs + 9 triples.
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
    assert_eq!(plain.len(), 24);
    // 4 own tap parts giving each of the 16 objs per helper color a distinct 4-bit pattern.
    // Part 3 needs all 16 objects with bit 3 set (including objs 29, 30, 31 which overflow ITEMS=65).
    let mut sets = [0u32; 4];
    for i in 0u32..32 {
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
            n: 16,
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
        delve: 0,
        late: true,
        help: u64::MAX,
        most: u8::MAX,
        keep: 0,
    };
    let (bare, with_plan, rep) = run_case(&seat, &state, &play, false);
    assert_eq!(
        bare,
        Answer::Yes,
        "There::ITEMS=65 overflowed and dropped tappers, giving false No"
    );
    assert_eq!(with_plan, Answer::Yes);
    assert_eq!(rep, Some(Ok(())));
}

/// Helper row has flag::OPEN and seat.tap_open = 0b1.
/// Expected: Limit(Why::Open) or Limit(Why::Size), never Yes.
#[test]
fn open_helper_row_ignored() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 0b1;
    seat.tap_open = 0b1;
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
    let state = State {
        field: 0b1,
        ..State::default()
    };
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (bare, with_plan, _) = run_case(&seat, &state, &play, false);
    assert!(
        matches!(bare, Answer::Limit(Why::Open | Why::Size)),
        "OPEN / tap_open helper row returned {bare:?} instead of Limit"
    );
    assert_eq!(bare, with_plan);
}

/// Every explicit limit returns Limit, never No; also checks paid==true with >32 kinds.
#[test]
fn limits_never_no() {
    // (a) seat.full != 0 -> Limit(Why::Table)
    let mut seat = Seat::NONE;
    seat.full = 1;
    let state = State::default();
    let play = empty_play([1, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &state, &play, false);
    assert_eq!(b, Answer::Limit(Why::Table));
    assert_eq!(w, Answer::Limit(Why::Table));

    // (b) play.own.len() > OWN -> Limit(Why::Size)
    let own5 = [Own::default(); 5];
    let mut play5 = empty_play([0; 8]);
    play5.own = &own5;
    let (b, w, _) = run_case(&Seat::NONE, &state, &play5, false);
    assert_eq!(b, Answer::Limit(Why::Size));
    assert_eq!(w, Answer::Limit(Why::Size));

    // (c) odd helper row (y.n = 2) -> Limit(Why::Size)
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [0; 2],
        key: 0,
        mask: (1 << W) | how::HELP,
        n: 2,
    };
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let st = State {
        field: 1,
        ..State::default()
    };
    let (b, w, _) = run_case(&seat, &st, &play, false);
    assert_eq!(b, Answer::Limit(Why::Size));
    assert_eq!(w, Answer::Limit(Why::Size));

    // (d) STEPS = 32 limit -> Limit(Why::Steps)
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
        uses: 1,
        ..Row::default()
    };
    let mut st = State {
        field: 1,
        ..State::default()
    };
    st.left[0] = 40;
    let play33 = empty_play([33, 0, 0, 0, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &st, &play33, false);
    assert_eq!(b, Answer::Limit(Why::Steps));
    assert_eq!(w, Answer::Limit(Why::Steps));

    // (e) KINDS > 32 when NOT paid immediately -> Limit(Why::Size)
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 12;
    let mut plain = Vec::new();
    let mut masks = Vec::new();
    for m in (1u8..64).rev() {
        if m.count_ones() >= 2 {
            masks.push(m);
        }
    }
    for &m in masks.iter().take(24) {
        plain.push(Plain {
            key: mana::key(0, 0, 0),
            mask: m,
            n: 1,
        });
    }
    for (i, &m) in masks.iter().skip(24).take(12).enumerate() {
        seat.add[i] = Yield {
            words: [0; 2],
            key: mana::key(0, 0, 0),
            mask: m | how::EACH,
            n: 1,
        };
    }
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let st = State {
        field: 1,
        ..State::default()
    };
    // 24 plain units + 1 row adding 1 unit = 25 units; total asks 25 (needs the row, passes ahead.hope, enters hard()).
    let play_kinds_unpaid = Play {
        total: [5, 4, 4, 4, 4, 4, 0, 0],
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
    let (b, w, _) = run_case(&seat, &st, &play_kinds_unpaid, false);
    assert_eq!(b, Answer::Limit(Why::Size));
    assert_eq!(w, Answer::Limit(Why::Size));
}

/// Plain mana already pays, and the rows would add more kinds of mana than there is room for.
/// Expected: Yes, with a plan and without.
#[test]
fn kinds_paid_bare_vs_plan() {
    let mut seat = Seat::NONE;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 12;
    let mut plain = Vec::new();
    let mut masks = Vec::new();
    for m in (1u8..64).rev() {
        if m.count_ones() >= 2 {
            masks.push(m);
        }
    }
    for &m in masks.iter().take(24) {
        plain.push(Plain {
            key: mana::key(0, 0, 0),
            mask: m,
            n: 1,
        });
    }
    for (i, &m) in masks.iter().skip(24).take(12).enumerate() {
        seat.add[i] = Yield {
            words: [0; 2],
            key: mana::key(0, 0, 0),
            mask: m | how::EACH,
            n: 1,
        };
    }
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let st = State {
        field: 1,
        ..State::default()
    };
    let play_kinds_paid = Play {
        total: [1, 1, 1, 1, 1, 1, 0, 0],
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
    let (b, w, _) = run_case(&seat, &st, &play_kinds_paid, false);
    assert_eq!(b, Answer::Yes);
    assert_eq!(
        w,
        Answer::Yes,
        "bare={b:?} vs with_plan={w:?} on paid table with >32 kinds"
    );
}

/// Rider mana (class 128) and OF_TYPE mana (creature type rank 7).
/// Expected from CR 106.6 & mana::admits: Yes (both admitted for creature spell of rank 7), No for rank 8.
#[test]
fn rider_and_of_type_mana() {
    let mut state = State::default();
    assert!(state.add(mana::word(mana::key(128, W, mana::GENERIC), 1)));
    assert!(state.add(mana::word(
        mana::key(7, G, mana::OF_TYPE | mana::GENERIC),
        1
    )));
    let mut play_ok = empty_play([1, 0, 0, 0, 1, 0, 0, 0]);
    play_ok.admit = typed::bits([7], false, Some(typed::SPELL)).unwrap();
    let ask_ok = Ask {
        seat: &Seat::NONE,
        state: &state,
        play: &play_ok,
        taps_only: false,
    };
    let mut plan = Plan::EMPTY;
    let r_ok = search(&ask_ok, Some(&mut plan));
    assert_eq!(r_ok.answer, Answer::Yes);

    let mut play_no = empty_play([1, 0, 0, 0, 1, 0, 0, 0]);
    play_no.admit = typed::bits([8], false, Some(typed::SPELL)).unwrap();
    let ask_no = Ask {
        seat: &Seat::NONE,
        state: &state,
        play: &play_no,
        taps_only: false,
    };
    let r_no = search(&ask_no, None);
    assert_eq!(r_no.answer, Answer::No);
}

/// USES = 64 limit -> Limit(Why::Uses) with plan, and POSITIONS = 1000 limit -> Limit(Why::Positions).
#[test]
fn uses_and_positions_limits() {
    // 32 steps, each with three kinds of mana in its fee, have more uses than a plan holds.
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 1;
    seat.field = 1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [w_word(W, 1), w_word(U, 1)],
        key: mana::key(0, 0, mana::GENERIC),
        mask: (1 << B) | how::EACH,
        n: 2,
    };
    seat.fees = 1;
    seat.fee[0].pips = [1, 1, 1, 0, 0, 0, 0, 0];
    seat.cells = 1;
    seat.rows = 1;
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        fee: 1,
        cell: 1,
        uses: 1,
        ..Row::default()
    };
    let mut st = State {
        field: 1,
        ..State::default()
    };
    st.left[0] = 22;
    assert!(st.add(w_word(W, 1)));
    assert!(st.add(w_word(U, 1)));
    assert!(st.add(w_word(B, 1)));
    // Each step spends W, U, B (3 Paid entries) and adds W, U, 2B (net +1 B).
    // 22 steps -> 66 Paid entries > USES (64), final pool has 1 W, 1 U, 23 B -> pays [0,0,23,0,0,0,0,0].
    let play23 = empty_play([0, 0, 23, 0, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &st, &play23, false);
    assert_eq!(w, Answer::Limit(Why::Uses));
    assert!(matches!(b, Answer::Yes | Answer::Limit(Why::Uses)));

    let mut seat = Seat::NONE;
    seat.key = 1;
    // 11 objects each adding 2 of W or 2 of U (how::SAME, n=2), costing 1 life each (not free).
    // Total = 11 W + 11 U (22 mana, ODD each -> impossible with even increments, while ahead sees 22 >= 22).
    // Distinct cell counts prevent `like.rs` symmetry collapse -> > 1000 positions -> Limit(Why::Positions).
    seat.objs = 11;
    seat.field = (1 << 11) - 1;
    seat.yields = 1;
    seat.add[0] = Yield {
        words: [0; 2],
        key: mana::key(0, 0, 0),
        mask: ((1 << W) | (1 << U)) | how::SAME,
        n: 2,
    };
    seat.rows = 11;
    for i in 0u8..11 {
        seat.row[usize::from(i)] = Row {
            obj: i,
            add: 1,
            life: 1,
            cell: i + 1,
            uses: 1,
            flags: flag::TAP,
            ..Row::default()
        };
    }
    seat.cells = 11;
    let mut st = State {
        field: (1 << 11) - 1,
        life: 11,
        ..State::default()
    };
    for i in 0..11 {
        st.left[i] = 1 + (i as u8);
    }
    let play_odd = empty_play([11, 11, 0, 0, 0, 0, 0, 0]);
    let (b, w, _) = run_case(&seat, &st, &play_odd, false);
    assert_eq!(b, Answer::Limit(Why::Positions));
    assert_eq!(w, Answer::Limit(Why::Positions));
}

/// CR 119.3, 119.4, 601.2g, 605.3b.
/// Obj 0 has Row 0: {T}: Add {G}, and its player gains 1 life. Obj 1 has Row 1: {T}, Pay 2 life: Add {G}{G}.
/// (a) Total = {G} and 3 life, only Row 0: with 2 life Yes; with 1, No.
/// (b) Total = {G}{G}{G}, both rows: with 1 life Row 0 first, then Row 1: Yes; with 0, No.
/// (c) Total = {G} and 2 life, with 1 life, where Row 0 adds {W}: No; with {G} in the pool: Yes.
#[test]
fn a_source_that_gives_life_pays_for_life() {
    let mut seat = Seat::NONE;
    seat.key = 1;
    seat.objs = 2;
    seat.field = 0b11;
    seat.yields = 3;
    seat.add[0].words[0] = w_word(G, 1);
    seat.add[1].words[0] = w_word(G, 2);
    seat.add[2].words[0] = w_word(W, 1);
    seat.row[0] = Row {
        obj: 0,
        add: 1,
        life: 1u8.wrapping_neg(),
        flags: flag::TAP | flag::HURTS,
        ..Row::default()
    };
    seat.row[1] = Row {
        obj: 1,
        add: 2,
        life: 2,
        flags: flag::TAP,
        ..Row::default()
    };
    // Rows, what Row 0 adds, life, {G} in the pool, {G} and life of the total.
    let boards = [
        ((1, 1, 2, 0), (1, 3), Answer::Yes),
        ((1, 1, 1, 0), (1, 3), Answer::No),
        ((2, 1, 1, 0), (3, 0), Answer::Yes),
        ((2, 1, 0, 0), (3, 0), Answer::No),
        ((1, 3, 1, 0), (1, 2), Answer::No),
        ((1, 3, 1, 1), (1, 2), Answer::Yes),
    ];
    for ((rows, add, life, pool), (g, owed), want) in boards {
        seat.rows = rows;
        seat.row[0].add = add;
        let mut state = State {
            field: 0b11,
            life,
            ..State::default()
        };
        assert!(pool == 0 || state.add(w_word(G, pool)));
        let mut total = [0; 8];
        total[usize::from(G)] = g;
        let play = Play {
            life: owed,
            ..empty_play(total)
        };
        let (bare, with, plan) = run_case(&seat, &state, &play, false);
        let board = (rows, add, life, pool, g, owed);
        assert_eq!((bare, with), (want, want), "{board:?}");
        assert!(plan.is_none_or(|r| r == Ok(())), "{board:?}");
    }
}

/// Objects that help with a part of the generic mana alone pay so much of it and no more, and leave the rest of
/// it to those that help with any (CR 701.67a, 701.67b).
#[test]
fn help_for_a_part_of_the_generic_mana_pays_no_more_than_that_part() {
    let mut seat = Seat::NONE;
    (seat.key, seat.objs, seat.field) = (1, 4, 0b1111);
    (seat.yields, seat.rows) = (2, 4);
    let help = |key, mask| Yield {
        words: [0; 2],
        key,
        mask: mask | how::HELP,
        n: 1,
    };
    (seat.add[0], seat.add[1]) = (help(how::CAPPED, 0), help(0, 1 << W));
    let state = State {
        field: 0b1111,
        ..State::default()
    };
    // How many of the four help with any, how many of the others may, and what is owed: {W} and generic.
    let boards = [
        (0, 3, (0, 3), Answer::Yes),
        (0, 3, (0, 4), Answer::No),
        (1, 3, (0, 4), Answer::Yes),
        (1, 2, (0, 4), Answer::No),
        (2, 2, (0, 4), Answer::Yes),
        (1, 3, (1, 3), Answer::Yes),
        (1, 3, (1, 4), Answer::No),
        (0, 3, (1, 0), Answer::No),
        (0, 0, (0, 1), Answer::No),
    ];
    for (any, most, (white, generic), want) in boards {
        for (i, r) in (0u8..4).zip(&mut seat.row) {
            *r = Row {
                obj: i,
                add: 1 + u8::from(i < any),
                flags: flag::TAP,
                ..Row::default()
            };
        }
        let play = Play {
            most,
            ..empty_play([white, 0, 0, 0, 0, 0, 0, generic])
        };
        let (bare, with, plan) = run_case(&seat, &state, &play, false);
        let board = (any, most, white, generic);
        assert_eq!((bare, with), (want, want), "{board:?}");
        assert!(plan.is_none_or(|r| r == Ok(())), "{board:?}");
    }
}

/// A part that taps creatures of a total power leaves the strongest one to pay {W}, where the others have
/// enough together, and takes it where they have not (CR 702.194a, 702.51a). Objects that a part shows only
/// have to be there (CR 701.4a).
#[test]
fn a_part_by_power_leaves_what_the_mana_needs() {
    let mut seat = Seat::NONE;
    (seat.key, seat.objs, seat.field) = (1, 3, 0b111);
    (seat.yields, seat.rows) = (1, 1);
    seat.add[0] = Yield {
        words: [0; 2],
        key: 0,
        mask: (1 << W) | how::HELP,
        n: 1,
    };
    seat.row[0] = Row {
        add: 1,
        flags: flag::TAP,
        ..Row::default()
    };
    let state = State {
        field: 0b111,
        ..State::default()
    };
    // The power asked for, how many of the last two are shown, whether {W} is owed.
    let boards = [
        ((3, 0), 1, Answer::Yes),
        ((4, 0), 1, Answer::No),
        ((6, 0), 0, Answer::Yes),
        ((7, 0), 0, Answer::No),
        ((3, 2), 1, Answer::Yes),
        ((3, 3), 1, Answer::No),
    ];
    for ((need, shown), white, want) in boards {
        let sum = Sum {
            set: 0b111,
            from: Zone::Field,
            goes: Goes::Stays,
            taps: true,
            need,
            of: std::array::from_fn(|x| [3, 2, 1].get(x).copied().unwrap_or(0)),
            with: [Set::MAX; OBJS],
            cell: [0; OBJS],
        };
        let play = Play {
            sum: Some(&sum),
            near: Some(gx_core::payment::table::Near { now: 0b110, tapped: 0, n: shown }),
            ..empty_play([white, 0, 0, 0, 0, 0, 0, 0])
        };
        let (bare, with, plan) = run_case(&seat, &state, &play, false);
        assert_eq!((bare, with), (want, want), "{need} {shown} {white}");
        assert!(!matches!(plan, Some(Err(_))), "{need} {shown} {white}: {plan:?}");
    }
}

/// A part that exiles cards of the graveyard with a total mana value leaves the cards that the mana needs: one that
/// a mana ability exiles, and those that pay generic pips (CR 701.59a, 702.66a, 118.3).
#[test]
fn a_part_by_mana_value_leaves_what_the_mana_needs() {
    let mut seat = Seat::NONE;
    (seat.key, seat.objs, seat.field, seat.yard, seat.card) = (1, 4, 0b1, 0b1110, 0b1110);
    (seat.yields, seat.rows) = (1, 1);
    seat.add[0] = Yield {
        words: [0; 2],
        key: 0,
        mask: 1 << W,
        n: 1,
    };
    // {T}, exile a card from your graveyard: add {W}.
    seat.picks = 1;
    (seat.pick[0], seat.from[0]) = (0b1110, Zone::Yard as u8);
    seat.row[0] = Row {
        add: 1,
        pick: 1,
        n: 1,
        flags: flag::TAP | (Goes::Away as u8) << flag::PICKED,
        ..Row::default()
    };
    let state = State {
        field: 0b1,
        yard: 0b1110,
        ..State::default()
    };
    // The total asked for, {W} and generic pips that are owed, whether cards pay generic pips.
    let boards = [
        ((5, 1), (0, 0), Answer::Yes),
        ((6, 1), (0, 0), Answer::No),
        ((6, 0), (0, 0), Answer::Yes),
        ((3, 1), (1, 0b1110), Answer::Yes),
        ((3, 1), (2, 0b1110), Answer::No),
        ((3, 0), (2, 0b1110), Answer::Yes),
        ((4, 0), (2, 0b1110), Answer::No),
    ];
    for ((need, white), (generic, delve), want) in boards {
        let sum = Sum {
            set: 0b1110,
            from: Zone::Yard,
            goes: Goes::Away,
            taps: false,
            need,
            of: std::array::from_fn(|x| [0, 3, 2, 1].get(x).copied().unwrap_or(0)),
            with: [Set::MAX; OBJS],
            cell: [0; OBJS],
        };
        let play = Play {
            sum: Some(&sum),
            delve,
            ..empty_play([white, 0, 0, 0, 0, 0, 0, generic])
        };
        let (bare, with, plan) = run_case(&seat, &state, &play, false);
        assert_eq!((bare, with), (want, want), "{need} {white} {generic}");
        assert!(!matches!(plan, Some(Err(_))), "{need} {white} {generic}: {plan:?}");
    }
}
