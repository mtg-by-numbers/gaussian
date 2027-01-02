use std::collections::BTreeMap;

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_oracle::canon::{
    BattlefieldEntry, CREATED_BASE, CardFacts, PermFacts, Pick, REF_NONE, SeatProjection,
    StartGame, VIEW_VERSION, act, dealt_ref, fnv1a64, kind, unpack, view_kw, view_status,
    view_types,
};
use gx_oracle::trace::{ExceptionClass, Record, parse_hex_bytes_into, parse_line};
use gx_prog::format::FormatId;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, emit, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, status};
use gx_view::ce::BUILTIN_CONTROL_ROUTINE;
use gx_view::ce::part::{Face, Filter, Op, Part, layer};
use gx_view::chars::kw;

use super::*;
use crate::canon_adapter::{CanonKind, CanonRunCfg, play_canon};
use crate::canon_state::{CountingRng, SeatDeck, snapshot_deal};
use crate::self_check::{StandInBook, standin_decks};

fn seat_proj(life: i32, dmg: &[u16]) -> SeatProjection<'_> {
    SeatProjection {
        life,
        lost: 0,
        poison: 0,
        hand_count: 5,
        library_count: 90,
        commander_tax: 0,
        commander_damage: dmg,
    }
}

fn bf_entry(obj_ref: u16, controller: u8, tapped: u8) -> BattlefieldEntry {
    BattlefieldEntry {
        obj_ref,
        controller,
        tapped,
        damage: 0,
        plus_one: 0,
        minus_one: 0,
        loyalty: 0,
        attached_to: REF_NONE,
    }
}

fn creature_perm(power: i16, toughness: i16, status: u8, combat: u16) -> PermFacts {
    PermFacts {
        power,
        toughness,
        types: view_types::CREATURE,
        keywords: 0,
        status,
        combat,
    }
}

#[test]
fn golden_h8_h11_h13_hashes_and_picks() {
    let z4 = [0u16; 4];

    // H8 (kind 2, seed 0x2a)
    let mut h8 = ViewBuffers::default();
    h8.proj.turn = 5;
    h8.proj.step = 5;
    h8.proj.active = 0;
    h8.proj.priority = 0;
    h8.proj.set_seats_for_test(&[
        seat_proj(40, &z4),
        seat_proj(30, &z4),
        seat_proj(25, &z4),
        seat_proj(25, &z4),
    ]);
    h8.proj.battlefield = vec![bf_entry(20, 0, 0), bf_entry(280, 2, 0), bf_entry(410, 3, 0)];
    h8.seat = 0;
    h8.perm = vec![
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(2, 2, 0, REF_NONE),
        creature_perm(1, 1, 0, REF_NONE),
    ];
    let h8_opts = [
        0x7000_1400_0100_0000,
        0x7000_1400_0200_0000,
        0x7000_1400_0300_0000,
        0x7100_1400_0000_0000,
    ];
    let (pick8, hash8) = h8.pick_and_hash(&h8_opts, kind::ATTACK, 0, 0x2a, true);
    assert_eq!(hash8, 0xe9e5_1a5a_7735_c965, "H8 view hash mismatch");
    assert_eq!(pick8, 2, "H8 chosen index mismatch");

    // H11 (kind 3)
    let mut h11 = ViewBuffers::default();
    h11.proj.turn = 6;
    h11.proj.step = 6;
    h11.proj.active = 1;
    h11.proj.priority = 0;
    h11.proj.set_seats_for_test(&[
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
    ]);
    h11.proj.battlefield = vec![bf_entry(20, 0, 0), bf_entry(150, 1, 1), bf_entry(151, 1, 1)];
    h11.seat = 0;
    h11.perm = vec![
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(5, 5, view_status::ATTACKING, 0),
        creature_perm(2, 2, view_status::ATTACKING, 0),
    ];
    let h11_opts = [
        0x8000_1400_9600_0001,
        0x8000_1400_9700_0001,
        0xF000_0000_0000_0000,
    ];
    let (pick11, hash11) = h11.pick_and_hash(&h11_opts, kind::BLOCK, 0, 0x2a, true);
    assert_eq!(hash11, 0xc863_9448_df40_6dec, "H11 view hash mismatch");
    assert_eq!(pick11, 1, "H11 chosen index mismatch");

    // H13 (kind 3)
    let mut h13 = ViewBuffers::default();
    h13.proj.turn = 6;
    h13.proj.step = 6;
    h13.proj.active = 1;
    h13.proj.priority = 0;
    h13.proj.set_seats_for_test(&[
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
    ]);
    h13.proj.battlefield = vec![bf_entry(20, 0, 0), bf_entry(21, 0, 0), bf_entry(150, 1, 1)];
    h13.seat = 0;
    h13.perm = vec![
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(2, 2, view_status::ATTACKING, 0),
    ];
    h13.declared = vec![Pick {
        creature: 20,
        other: 150,
    }];
    let h13_opts = [0x8000_1500_9600_0001, 0xF000_0000_0000_0000];
    let (pick13, hash13) = h13.pick_and_hash(&h13_opts, kind::BLOCK, 0, 0x2a, true);
    assert_eq!(hash13, 0xfaa6_b1eb_9397_0ee0, "H13 view hash mismatch");
    assert_eq!(pick13, 1, "H13 chosen index mismatch");
}

#[test]
fn facts_join_and_roundtrip() {
    let start_line = r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"a.dck","commanders":[0],"hand":[5,9,2],"library":[1,3]}]}"#;
    let start = StartGame::parse(start_line).expect("parse start line");
    let facts_tsv = concat!(
        "# facts/1 engine=gaussian commit=abc123\n",
        "a.dck\t0\t4\t02\n",
        "a.dck\t5\t2\t20\n",
        "a.dck\t2\t0\t01\n",
    );
    let facts = FactsTable::parse(facts_tsv).expect("parse facts");

    // Ref 17 = dealt_ref(0, 1) -> pos 1 -> deck index 5
    assert_eq!(dealt_ref(0, 1), 17);
    assert_eq!(facts.lookup_ref(&start, 17), Ok((2, view_types::INSTANT)));
    // Ref 16 = dealt_ref(0, 0) -> pos 0 -> deck index 0 (commander)
    assert_eq!(dealt_ref(0, 0), 16);
    assert_eq!(facts.lookup_ref(&start, 16), Ok((4, view_types::CREATURE)));
    // Created ref 0x4000 -> (0, 0)
    assert_eq!(facts.lookup_ref(&start, CREATED_BASE), Ok((0, 0)));
    // Ref 18 = dealt_ref(0, 2) -> pos 2 -> deck index 9 (missing row)
    assert_eq!(facts.lookup_ref(&start, 18), Err(FactsMiss));

    // Roundtrip format -> parse and verify_against
    let formatted = facts.format("deadbeef");
    assert!(formatted.starts_with("# facts/1 engine=gaussian commit=deadbeef\n"));
    let reparsed = FactsTable::parse(&formatted).expect("reparse formatted facts");
    assert_eq!(reparsed, facts);
    assert!(reparsed.verify_against(&facts).is_ok());

    let mismatch_tsv = "a.dck\t5\t3\t20\n";
    let mismatch = FactsTable::parse(mismatch_tsv).expect("parse mismatch");
    assert!(mismatch.verify_against(&facts).is_err());

    let extra_deck = FactsTable::parse("b.dck\t0\t1\t04\na.dck\t0\t4\t02\n").expect("parse");
    assert!(extra_deck.verify_against(&facts).is_ok());
    let bad_idx = FactsTable::parse("a.dck\t99\t1\t04\n").expect("parse");
    assert!(bad_idx.verify_against(&facts).is_err());
}

#[test]
fn type_keyword_status_maps_every_bit() {
    let type_pairs: [(u16, u8); 8] = [
        (types::ARTIFACT, view_types::ARTIFACT),
        (types::BATTLE, view_types::BATTLE),
        (types::CREATURE, view_types::CREATURE),
        (types::ENCHANTMENT, view_types::ENCHANTMENT),
        (types::INSTANT, view_types::INSTANT),
        (types::LAND, view_types::LAND),
        (types::PLANESWALKER, view_types::PLANESWALKER),
        (types::SORCERY, view_types::SORCERY),
    ];
    for bit in 0..16u32 {
        let mask = 1u16 << bit;
        let want = type_pairs
            .iter()
            .find_map(|&(g, c)| (g == mask).then_some(c))
            .unwrap_or(0);
        assert_eq!(map_types(mask), want, "type bit {bit} (mask {mask:#x})");
    }
    assert_eq!(map_types(u16::MAX), 0xff);

    let kw_pairs: [(u64, u8); 6] = [
        (kw::FLYING, view_kw::FLYING),
        (kw::REACH, view_kw::REACH),
        (kw::DEATHTOUCH, view_kw::DEATHTOUCH),
        (kw::MENACE, view_kw::MENACE),
        (kw::HASTE, view_kw::HASTE),
        (kw::DEFENDER, view_kw::DEFENDER),
    ];
    for bit in 0..64u32 {
        let mask = 1u64 << bit;
        let want = kw_pairs
            .iter()
            .find_map(|&(g, c)| (g == mask).then_some(c))
            .unwrap_or(0);
        assert_eq!(map_keywords(mask), want, "kw bit {bit} (mask {mask:#x})");
    }
    assert_eq!(map_keywords(u64::MAX), 0x3f);

    let st_pairs: [(u16, u8); 2] = [
        (status::ATTACKING, view_status::ATTACKING),
        (status::SICK, view_status::SICK),
    ];
    for bit in 0..16u32 {
        let mask = 1u16 << bit;
        let want = st_pairs
            .iter()
            .find_map(|&(g, c)| (g == mask).then_some(c))
            .unwrap_or(0);
        assert_eq!(map_status(mask), want, "status bit {bit} (mask {mask:#x})");
    }
    assert_eq!(map_status(u16::MAX), 0x03);
}

#[test]
fn declaration_two_creatures_differs_only_in_declared() {
    let z4 = [0u16; 4];
    let mut vb = ViewBuffers::default();
    vb.proj.turn = 6;
    vb.proj.step = 6;
    vb.proj.active = 1;
    vb.proj.priority = 0;
    vb.proj.set_seats_for_test(&[
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
    ]);
    vb.proj.battlefield = vec![bf_entry(20, 0, 0), bf_entry(21, 0, 0), bf_entry(150, 1, 1)];
    vb.seat = 0;
    vb.perm = vec![
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(2, 2, view_status::ATTACKING, 0),
    ];

    vb.begin_declaration();
    let opts1 = [0x8000_1400_9600_0001, 0x8100_1400_0000_0001];
    let (_, hash1) = vb.pick_and_hash(&opts1, kind::BLOCK, 0, 0x2a, true);
    let bytes1 = vb.bytes.clone();

    vb.push_declared(Pick {
        creature: 20,
        other: 150,
    });
    let opts2 = [0x8000_1500_9600_0001, 0x8100_1500_0000_0001];
    let (_, hash2) = vb.pick_and_hash(&opts2, kind::BLOCK, 0, 0x2a, true);
    let bytes2 = vb.bytes.clone();

    assert_ne!(hash1, hash2);
    assert_eq!(hash2, 0xfaa6_b1eb_9397_0ee0);
    let prefix_len = bytes1.len() - 2;
    assert_eq!(&bytes1[..prefix_len], &bytes2[..prefix_len]);
    assert_eq!(&bytes1[prefix_len..], &[0, 0]);
    assert_eq!(&bytes2[prefix_len..], &[1, 0, 20, 0, 150, 0]);
}

/// Walks a serialised `BotView` v1 byte slice from byte 0 and returns
/// `(declared_offset, declared_picks)`.
fn decode_declared(bytes: &[u8]) -> (usize, Vec<(u16, u16)>) {
    let read_u16 = |pos: &mut usize| -> u16 {
        let v = u16::from_le_bytes([bytes[*pos], bytes[*pos + 1]]);
        *pos += 2;
        v
    };
    let mut pos = 2 + 1 + 1 + 1; // turn, step, active, priority
    let n_seats = usize::from(read_u16(&mut pos));
    for _ in 0..n_seats {
        pos += 4 + 1 + 1 + 2 + 2 + 1; // life, lost, poison, hand, lib, cmd_tax
        let n_dmg = usize::from(read_u16(&mut pos));
        pos += n_dmg * 2;
    }
    for elem_size in [2, 2, 2, BattlefieldEntry::BYTE_LEN, 2] {
        let n = usize::from(read_u16(&mut pos));
        pos += n * elem_size;
    }
    assert_eq!(bytes[pos], VIEW_VERSION, "unexpected BotView version");
    pos += 3; // version, seat, mulligans
    for elem_size in [
        CardFacts::BYTE_LEN,
        CardFacts::BYTE_LEN,
        PermFacts::BYTE_LEN,
    ] {
        let n = usize::from(read_u16(&mut pos));
        pos += n * elem_size;
    }
    let decl_off = pos;
    let n_decl = usize::from(read_u16(&mut pos));
    let mut picks = Vec::with_capacity(n_decl);
    for _ in 0..n_decl {
        let cr = read_u16(&mut pos);
        let other = read_u16(&mut pos);
        picks.push((cr, other));
    }
    assert_eq!(pos, bytes.len(), "trailing bytes after BotView declared");
    (decl_off, picks)
}

#[test]
fn decode_declared_handles_nonempty_declared() {
    let z4 = [0u16; 4];
    let mut vb = ViewBuffers::default();
    vb.proj.turn = 6;
    vb.proj.step = 6;
    vb.proj.active = 1;
    vb.proj.priority = 0;
    vb.proj.set_seats_for_test(&[
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
        seat_proj(40, &z4),
    ]);
    vb.proj.battlefield = vec![bf_entry(20, 0, 0), bf_entry(21, 0, 0), bf_entry(150, 1, 1)];
    vb.seat = 0;
    vb.perm = vec![
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(3, 3, 0, REF_NONE),
        creature_perm(2, 2, view_status::ATTACKING, 0),
    ];
    let opts = [0x8000_1500_9600_0001, 0x8100_1500_0000_0001];

    vb.declared.clear();
    let _ = vb.pick_and_hash(&opts, kind::BLOCK, 0, 0x2a, true);
    let (off0, d0) = decode_declared(&vb.bytes);
    assert!(d0.is_empty());

    vb.declared = vec![Pick {
        creature: 20,
        other: 150,
    }];
    let _ = vb.pick_and_hash(&opts, kind::BLOCK, 0, 0x2a, true);
    let (off1, d1) = decode_declared(&vb.bytes);
    assert_eq!(off1, off0);
    assert_eq!(d1, vec![(20, 150)]);

    vb.declared.push(Pick {
        creature: 21,
        other: 150,
    });
    let _ = vb.pick_and_hash(&opts, kind::BLOCK, 0, 0x2a, true);
    let (off2, d2) = decode_declared(&vb.bytes);
    assert_eq!(off2, off0);
    assert_eq!(d2, vec![(20, 150), (21, 150)]);
}

#[test]
fn live_game_multi_creature_declaration_and_missing_facts() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);

    // Missing facts stops immediately with `X 0 0 unencodable facts`.
    let empty_facts = FactsTable::default();
    let miss_cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Heuristic,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: crate::MAX_TURNS,
        max_decisions: crate::MAX_DECISIONS,
        seats: &seats,
        facts: Some(&empty_facts),
    };
    let miss = play_canon(&mut g, &mut d, &mut x, &book, &miss_cfg, None).expect("play");
    assert_eq!(miss.canon, 0);
    assert_eq!(miss.winner, -1);
    let has_facts_exc = miss.trace_lines.lines().any(|line| {
        matches!(
            parse_line(line),
            Ok(Record::Exception(e))
                if e.class == ExceptionClass::Unencodable && e.detail == "facts"
        )
    });
    assert!(
        has_facts_exc,
        "expected X ... unencodable facts in trace:\n{}",
        miss.trace_lines
    );

    // Full game: verify at least one multi-creature attack or block declaration
    // produces consecutive U records whose bytes differ only in `declared`.
    let full_cfg = CanonRunCfg {
        facts: None,
        ..miss_cfg
    };
    let out = play_canon(&mut g, &mut d, &mut x, &book, &full_cfg, None).expect("play");
    assert!(!out.stalled);
    let mut u_bytes: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut b_hashes: BTreeMap<u32, u64> = BTreeMap::new();
    let mut decs = Vec::new();
    let mut buf = [0u8; 8192];
    for line in out.trace_lines.lines() {
        match parse_line(line).expect("parse trace") {
            Record::BotView(b) => {
                b_hashes.insert(b.k, b.view_hash);
            }
            Record::ViewRaw { k, raw, .. } => {
                let n = parse_hex_bytes_into(raw, &mut buf).expect("hex");
                u_bytes.insert(k, buf[..n].to_vec());
            }
            Record::Decision(dec) => decs.push(dec),
            _ => {}
        }
    }
    for (&k, bytes) in &u_bytes {
        assert_eq!(b_hashes.get(&k).copied(), Some(fnv1a64(bytes)));
    }
    let mut checked_pair = false;
    let mut checked_nonempty_pair = false;
    for w in decs.windows(2) {
        let (d0, d1) = (w[0], w[1]);
        let same_decl = d0.seat == d1.seat
            && d0.kind == d1.kind
            && (d0.kind == kind::ATTACK || d0.kind == kind::BLOCK);
        if !same_decl {
            continue;
        }
        let u0 = unpack(d0.action);
        if u0.act != act::ATTACK && u0.act != act::BLOCK {
            continue;
        }
        let b0 = &u_bytes[&d0.k];
        let b1 = &u_bytes[&d1.k];
        // b1 must grow by exactly one Pick (4 bytes) and keep identical prefix before declared count.
        assert_eq!(b1.len(), b0.len() + 4);
        let (decl_off0, decl0) = decode_declared(b0);
        let (decl_off1, decl1) = decode_declared(b1);
        assert_eq!(decl_off0, decl_off1);
        assert_eq!(&b0[..decl_off0], &b1[..decl_off1]);
        assert_eq!(decl1.len(), decl0.len() + 1);
        assert_eq!(&decl1[..decl0.len()], decl0.as_slice());
        assert_eq!(decl1[decl0.len()], (u0.a, u0.b));
        checked_pair = true;
        if !decl0.is_empty() {
            checked_nonempty_pair = true;
        }
    }
    assert!(
        checked_pair && checked_nonempty_pair,
        "expected consecutive multi-creature declaration pairs (including n0 >= 1) in stand-in game"
    );
}

fn setup_started_game<'a>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &StandInBook,
    seats: &'a [SeatDeck<'a>],
) -> (StartGame, RefTable) {
    let decks: Vec<&[u16]> = seats.iter().map(|s| s.main).collect();
    let cmds: Vec<&[u16]> = seats.iter().map(|s| s.commanders).collect();
    let mut rng = CountingRng::new(42);
    {
        let mut env = gx_core::control::Env::new(&mut rng, book, x);
        let mut log = ();
        let mut cx =
            gx_core::control::Ctx::<NoJournal, (), St, CountingRng>::new(g, d, &mut log, &mut env);
        let setup = gx_core::control::game::Setup {
            decks: &decks,
            life: 40,
            format: FormatId::Commander as u8,
        };
        let opts = gx_core::control::game::Options { autopay: true };
        gx_core::control::commander::start_with(&mut cx, &setup, &cmds, opts).expect("start");
    }
    snapshot_deal(g, 0, 42, seats, 40).expect("snapshot")
}

/// `#1269` item 2: Layer-2 `CeAdd` control change (without `follow::sync`) must
/// be reflected in `buf.proj.battlefield[i].controller`.
#[test]
fn view_at_reflects_layer2_controller_without_follow_sync() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let facts = FactsTable::from_decks(
        &names
            .iter()
            .map(|&n| (n, expanded.as_slice()))
            .collect::<Vec<_>>(),
        &book,
    );
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let (sg, mut refs) = setup_started_game(&mut g, &mut d, &mut x, &book, &seats);

    // Move seat 0's commander onto the battlefield (still controlled by seat 0 in store).
    let (cmd_obj, bf_zone) = {
        let r = EmitStore::regions(&mut *g);
        let sl = zone::segment(r.order, r.zones, r.index, zone::command(r.n))
            .iter()
            .copied()
            .find(|&s| r.slots[usize::from(s)].owner() == 0)
            .expect("seat 0 commander");
        let inc = r.slots[usize::from(sl)].incarnation;
        (
            ObjRef {
                slot: sl,
                incarnation: inc,
            },
            zone::battlefield(r.n),
        )
    };
    let mv = Event::new(K::ZoneMove, 0)
        .with_cause(Cause::Effect as u8)
        .with_a(cmd_obj.to_u32())
        .with_c(zone::pack_dest(bf_zone, Pos::Top));
    let bf_obj = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mv, &[]).expect("zone move");

    // Add a Layer-2 control-changing CE giving control to seat 1, WITHOUT running follow::sync.
    let mut rec = CeRecord {
        src: bf_obj.to_u32(),
        scope: bf_obj.to_u32(),
        routine: BUILTIN_CONTROL_ROUTINE,
        part: 0,
        layer: layer::L2,
        dur_kind: dur::INDEFINITE,
        ..CeRecord::ZERO
    };
    rec.set_controller(1);
    rec.set_flags(ce_flag::LOCKED);
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut payload));
    let ce_ev = Event::new(K::CeAdd, 0).with_a(0).with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ce_ev, &payload).expect("ce add");

    let mut vb = ViewBuffers::default();
    let args = ViewAtArgs {
        start: &sg,
        facts: &facts,
        n_seats: 4,
        seat: 0,
        mulligans: 0,
        opts: &[],
    };
    view_at(&mut g, &mut d, &mut x, &book, &mut refs, &args, &mut vb).expect("view_at");
    assert_eq!(vb.proj.battlefield.len(), 1);
    assert_eq!(
        vb.proj.battlefield[0].controller, 1,
        "BotView projection controller must reflect Layer-2 chars, not stale raw slot controller"
    );
}

/// `#1269` item 3: `view_at` must return `Err(ViewError::Derive)` (not `Ok(())`
/// with zeroed `PermFacts`) when `chars::pull` returns `Err(DeriveError)`.
#[test]
fn view_at_propagates_chars_derive_error() {
    struct UnbuiltLayerBook(StandInBook);
    impl Program for UnbuiltLayerBook {
        fn face(&self, card: u16, face: u8) -> Face {
            self.0.face(card, face)
        }
        fn part(&self, routine: u16, part: u8) -> Option<Part> {
            (routine == 999 && part == 0).then_some(Part {
                layer: layer::L1B,
                op: Op::Control,
                arg: 0,
                ext: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            })
        }
    }

    let base = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let facts = FactsTable::from_decks(
        &names
            .iter()
            .map(|&n| (n, expanded.as_slice()))
            .collect::<Vec<_>>(),
        &base,
    );
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let (sg, mut refs) = setup_started_game(&mut g, &mut d, &mut x, &base, &seats);

    // Emit an CE of layer 1b, which is never built as an entry, backed by `UnbuiltLayerBook::part(999, 0)` so
    // `chars::pull` returns `Err(DeriveError::NotBuilt)`.
    let rec = CeRecord {
        src: 0,
        scope: 0,
        routine: 999,
        part: 0,
        layer: layer::L1B,
        dur_kind: dur::INDEFINITE,
        ..CeRecord::ZERO
    };
    let mut payload = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut payload));
    let ce_ev = Event::new(K::CeAdd, 0).with_a(0).with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ce_ev, &payload).expect("ce add");

    let unbuilt = UnbuiltLayerBook(base);
    let mut vb = ViewBuffers::default();
    let args = ViewAtArgs {
        start: &sg,
        facts: &facts,
        n_seats: 4,
        seat: 0,
        mulligans: 0,
        opts: &[],
    };
    let res = view_at(&mut g, &mut d, &mut x, &unbuilt, &mut refs, &args, &mut vb);
    assert_eq!(
        res,
        Err(ViewError::Derive),
        "view_at must return Err(ViewError::Derive) when chars::pull returns DeriveError"
    );
}

/// `#1269` item 4: `FactsTable::get` must perform zero heap allocations.
#[test]
fn facts_table_get_zero_alloc() {
    let book = StandInBook::new();
    let (_, _, expanded) = standin_decks();
    let facts = FactsTable::from_decks(&[("s0.txt", expanded.as_slice())], &book);
    let armed = gx_alloc::check::arm();
    let got = facts.get("s0.txt", 0);
    let allocs = armed.disarm();
    assert!(got.is_some());
    assert_eq!(allocs, 0, "FactsTable::get allocated {allocs} time(s)");
}

/// `#1269` item 5: deck filename > 128 bytes with a multi-byte UTF-8 char
/// straddling byte 128 must truncate on a char boundary identically in
/// `snapshot_deal` and `FactsTable`.
#[test]
fn long_multibyte_deck_name_matches_between_start_and_facts() {
    let book = StandInBook::new();
    let (cmd, main, expanded) = standin_decks();
    // 127 ASCII bytes + 2-byte UTF-8 'é' straddling byte 128 + ".txt"
    let long_name = format!("{}é.txt", "a".repeat(127));
    assert!(long_name.len() > MAX_DECK_NAME);
    assert!(!long_name.is_char_boundary(MAX_DECK_NAME));

    let names = [long_name.as_str(), "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let facts = FactsTable::from_decks(
        &names
            .iter()
            .map(|&n| (n, expanded.as_slice()))
            .collect::<Vec<_>>(),
        &book,
    );
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let (sg, _refs) = setup_started_game(&mut g, &mut d, &mut x, &book, &seats);

    assert_eq!(sg.seats[0].deck(), "a".repeat(127));
    assert!(
        facts.lookup_ref(&sg, dealt_ref(0, 0)).is_ok(),
        "expected matching facts row for UTF-8-truncated deck name, got {:?}",
        facts.lookup_ref(&sg, dealt_ref(0, 0))
    );
}
