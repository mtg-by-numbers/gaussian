//! The gaussian adapter against the canonical decision conformance fixtures
//! (`tools/xengine/parity/golden/decisions.tsv`, design
//! `docs/hld/26-policies.md#canonical-decisions`): each row with a gaussian listing is fed to
//! the encoder it names, whose sorted candidates must be the row's options,
//! each answering its own native listing position. Rows needing a live store
//! carry `-`; the session tests beside this file cover them.

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, activate, cast, combat};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, code};
use gx_oracle::canon::{StartGame, act, kind, owner_flag, pack};
use gx_oracle::trace::{Record, parse_hex64, parse_line};
use gx_prog::casting::{self, Casting};
use gx_prog::filter::Filter;
use gx_prog::format::FormatId;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, features::Features};

use super::super::{CanonKind, CanonRunCfg, CanonSession, start_engine};
use crate::canon_state::{CountingRng, RefTable, Saved, SeatDeck, snapshot_deal};
use crate::self_check::StandInBook;

use super::tests::test_session;

const FIXTURE: &str = include_str!("../../../../tools/xengine/parity/golden/decisions.tsv");

fn session<'a>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a StandInBook,
) -> CanonSession<'a, StandInBook> {
    let start = StartGame::parse(
        r#"{"schema":1,"game":0,"seed":42,"first":0,"life":40,"seats":[{"deck":"s0.txt","commanders":[0],"hand":[],"library":[]}]}"#,
    )
    .expect("parse start");
    test_session(
        g,
        d,
        x,
        book,
        CanonKind::Fixed,
        false,
        None,
        start,
        RefTable::new(16),
    )
}

/// The native codes of a listing: `DONE` or `C<n>` (`CHOOSE n`).
fn native(list: &str, id: &str) -> Vec<u32> {
    list.split(',')
        .map(|t| match t {
            "DONE" => code(class::DONE, 0),
            _ => {
                let n = t
                    .strip_prefix('C')
                    .and_then(|n| n.parse().ok())
                    .unwrap_or_else(|| panic!("{id}: bad native code {t}"));
                code(class::CHOOSE, n)
            }
        })
        .collect()
}

#[test]
fn the_gaussian_adapter_encodes_every_fixture_listing() {
    let book = StandInBook::new();
    let mut encoders = Vec::new();
    for line in FIXTURE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let c: Vec<&str> = line.split('\t').collect();
        let (id, listing) = (c[0], c[6]);
        if listing == "-" {
            continue;
        }
        let (encoder, list) = listing
            .split_once(':')
            .unwrap_or_else(|| panic!("{id}: bad gaussian listing {listing}"));
        let codes = native(list, id);
        let (mut g, mut d, mut x) = (
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
        );
        let mut sess = session(&mut g, &mut d, &mut x, &book);
        let ok = match encoder {
            "targets" => sess.encode_targets(&codes),
            "modes" => sess.encode_modes(&codes),
            "numbers" => sess.encode_numbers(&codes, act::NUMBER),
            "modevalues" => sess.encode_numbers(&codes, act::MODE),
            "yesno" => sess.encode_yes_no(&codes),
            "spellpay" => sess.encode_spell_pay(&codes),
            _ => panic!("{id}: unknown encoder {encoder}"),
        };
        assert!(ok.is_some() && !sess.stopped, "{id}: {encoder} stopped");
        let mut got: Vec<(u64, u16)> = sess.cands.iter().map(|c| (c.code, c.native_idx)).collect();
        got.sort_unstable();
        let want: Vec<u64> = c[4]
            .split(',')
            .map(|h| parse_hex64(h).expect("expected hex"))
            .collect();
        let codes_got: Vec<u64> = got.iter().map(|&(c, _)| c).collect();
        assert_eq!(codes_got, want, "{id}: {encoder} options");
        let idx: std::collections::BTreeSet<u16> = got.iter().map(|&(_, i)| i).collect();
        assert_eq!(
            idx.len(),
            codes.len(),
            "{id}: one native position per option"
        );
        if !encoders.contains(&encoder) {
            encoders.push(encoder);
        }
    }
    encoders.sort_unstable();
    assert_eq!(
        encoders,
        [
            "modes",
            "modevalues",
            "numbers",
            "spellpay",
            "targets",
            "yesno"
        ],
        "every question-shape encoder is pinned by a fixture row"
    );
}

const CARD_VEHICLE: u16 = 10;
const CARD_PILOT: u16 = 11;
const CARD_HOST: u16 = 12;
const CARD_SPLICE: u16 = 13;
const CARD_CONVOKE: u16 = 14;
const CARD_FILLER: u16 = 15;
const CARD_BANDER: u16 = 16;

struct CostPickBook {
    ret: [Op; 1],
    crew: [Leg; 1],
}

impl CostPickBook {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 1];
        assemble("RET", &mut ret).expect("assemble ret");
        let bits = u128::from(types::CREATURE) << gx_prog::filter::sig::TYPES;
        let mut filter = Filter::ANY;
        filter.clauses[0].mask = bits;
        filter.clauses[0].want = bits;
        filter.n = 1;
        Self {
            ret,
            crew: [Leg {
                kind: leg::TAP_POWER,
                n: 2,
                filter: filter.with_reads(),
            }],
        }
    }
}

impl Program for CostPickBook {
    fn face(&self, c: u16, _: u8) -> Face {
        let (t, p, kw) = match c {
            CARD_VEHICLE | CARD_FILLER => (types::ARTIFACT, 0, 0),
            CARD_PILOT => (types::CREATURE, 2, 0),
            CARD_BANDER => (types::CREATURE, 2, combat::kw::BANDING),
            _ => (types::INSTANT, 0, 0),
        };
        Face {
            types: t,
            keywords: kw,
            power: p,
            toughness: p,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        const SPLICE: &[Casting] = &[Casting {
            flags: casting::flag::SPLICE,
            per_types: types::INSTANT,
            ..Casting::NONE
        }];
        const CONVOKE: &[Casting] = &[Casting {
            flags: casting::flag::TAP_PAY,
            pips: [1, 1, 1, 1, 1, 0, 0, 1],
            per_types: types::CREATURE,
            ..Casting::NONE
        }];
        match c {
            CARD_SPLICE => SPLICE,
            CARD_CONVOKE => CONVOKE,
            _ => &[],
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            CARD_HOST | CARD_SPLICE => [0; 8],
            CARD_CONVOKE => [0, 0, 0, 0, 0, 0, 0, 1],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (c == CARD_VEHICLE && i == 0).then(|| Ability {
            costs: &self.crew,
            effect: Spell {
                ops: &self.ret,
                routine: 0x4100 + c,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(0x4100)?, 0, 0)
    }
}

fn put_on_battlefield<P: Program>(sess: &mut CanonSession<'_, P>, slot: u16) {
    let inc = EmitStore::regions(sess.g).slots[usize::from(slot)].incarnation;
    let obj = (u32::from(inc) << 16) | u32::from(slot);
    let mut env = Env::new(&mut sess.rng, sess.book, &mut *sess.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(sess.g, sess.d, &mut log, &mut env);
    let b = cx.batch().expect("batch");
    let ev = Event::zone_move(
        b,
        obj,
        pack_dest(zone::battlefield(4), Pos::Bottom),
        Cause::Effect,
    );
    cx.emit_with(&ev, &[]).expect("move to battlefield");
    let sl = &mut EmitStore::regions(sess.g).slots[usize::from(slot)];
    sl.set_controller(0);
    sl.status &= !status::SICK;
}

fn start_cost_pick_game<'a>(
    g: &'a mut St,
    d: &'a mut Dv,
    x: &'a mut Scratch,
    book: &'a CostPickBook,
    cmdr: u16,
    main: u16,
) -> (CanonSession<'a, CostPickBook>, Outcome) {
    let s0_cmd = [cmdr];
    let s0_main = vec![main; 20];
    let mut s0_exp = vec![cmdr];
    s0_exp.extend_from_slice(&s0_main);
    let other_main = vec![CARD_FILLER; 20];
    let empty: &[u16] = &[];
    let seats = [
        SeatDeck {
            file_name: "s0.txt",
            main: &s0_main,
            commanders: &s0_cmd,
            expanded: &s0_exp,
        },
        SeatDeck {
            file_name: "s1.txt",
            main: &other_main,
            commanders: empty,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s2.txt",
            main: &other_main,
            commanders: empty,
            expanded: &other_main,
        },
        SeatDeck {
            file_name: "s3.txt",
            main: &other_main,
            commanders: empty,
            expanded: &other_main,
        },
    ];
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy: CanonKind::Fixed,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: false,
        max_turns: 4,
        max_decisions: 100,
        seats: &seats,
        facts: None,
    };
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let o = start_engine(g, d, x, book, &mut rng, &cfg).expect("start_engine");
    let (sg, refs) = snapshot_deal(g, 0, cfg.seed, &seats, 40).expect("snapshot");
    let sess = test_session(g, d, x, book, CanonKind::Fixed, true, None, sg, refs);
    (sess, o)
}

fn slot_for_ref<P: Program>(sess: &mut CanonSession<'_, P>, want: u16) -> u16 {
    let n = EmitStore::regions(sess.g).slots.len();
    (0..n as u16)
        .find(|&sl| sess.refs.ref_of(sess.g, sl) == Some(want))
        .unwrap_or_else(|| panic!("no slot with ref 0x{want:x}"))
}

fn advance_and_take<P: Program>(
    sess: &mut CanonSession<'_, P>,
    mut o: Outcome,
    want: u32,
) -> Outcome {
    o = sess.keep_all_mulligans(o).expect("mulligans");
    let mut buf = [0u32; 1024];
    for _ in 0..200 {
        let Outcome::Decision(dec) = o else {
            panic!("game ended before action: {o:?}");
        };
        let n = sess.list_codes(&dec, &mut buf);
        if dec.kind == DecisionKind::Priority && dec.seat == 0 {
            if let Some(i) = buf[..n].iter().position(|&c| c == want) {
                return sess.apply_native(&dec, i as u16).expect("apply action");
            }
            let pass = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Pass))
                .expect("pass");
            o = sess.apply_native(&dec, pass as u16).expect("pass");
            continue;
        }
        o = sess.handle_decision(dec).expect("handle decision");
    }
    panic!("never reached seat 0 priority with action 0x{want:x}");
}

fn trace_decisions(trace: &str) -> Vec<gx_oracle::trace::DecisionRec> {
    trace
        .lines()
        .filter_map(|l| match parse_line(l).expect("trace line") {
            Record::Decision(d) => Some(d),
            _ => None,
        })
        .collect()
}

/// CR 602.2b, 702.122a (grain rule 10): every pick row of a crew activation
/// writes the activation's purpose, and the `PICK; DONE` row matches the
/// `crew-pick-then-done` row in `decisions.tsv` whole, purpose included.
#[test]
fn crew_activation_writes_activate_purpose_and_matches_golden_row() {
    let book = CostPickBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut sess, o) =
        start_cost_pick_game(&mut g, &mut d, &mut x, &book, CARD_VEHICLE, CARD_PILOT);
    let (veh, p1, p2) = (
        slot_for_ref(&mut sess, 0x10),
        slot_for_ref(&mut sess, 0x11),
        slot_for_ref(&mut sess, 0x12),
    );
    for sl in [veh, p1, p2] {
        put_on_battlefield(&mut sess, sl);
    }
    let act_code = code(class::ACTIVATE, activate::operand(veh, 0));
    let Outcome::Decision(d1) = advance_and_take(&mut sess, o, act_code) else {
        panic!("expected crew Choose decision");
    };
    let saved = Saved::take(sess.g, sess.d, sess.x);
    sess.out.trace.clear();

    // Full crew activation through the driver: every pick row carries ACTIVATE.
    let want_purpose = pack(act::ACTIVATE, 0x10, 0, 0, owner_flag(Some(0)));
    let mut cur = Outcome::Decision(d1);
    for _ in 0..8 {
        let Outcome::Decision(dec) = cur else {
            panic!("unexpected end during crew");
        };
        if dec.kind == DecisionKind::Priority {
            break;
        }
        cur = sess.handle_decision(dec).expect("handle crew");
        assert!(!sess.stopped);
    }
    let recs = trace_decisions(&sess.out.trace);
    assert_eq!(recs.len(), 2, "expected pick then DONE: {recs:?}");
    for r in &recs {
        assert_eq!(r.kind, kind::CHOOSE);
        assert_eq!(r.purpose, want_purpose, "crew pick purpose: {r:?}");
    }

    // Pick 0x12 first so the next prompt is `PICK a=0x11 own=0; DONE`, then
    // diff the whole D row against `crew-pick-then-done` in `decisions.tsv`.
    saved.restore(sess.g, sess.d, sess.x);
    sess.out.trace.clear();
    let mut buf = [0u32; 1024];
    let n = sess.list_codes(&d1, &mut buf);
    let pick_p2 = buf[..n]
        .iter()
        .position(|&c| {
            c == code(
                class::CHOOSE,
                gx_core::legal::operand::OBJECT_BASE + u32::from(p2),
            )
        })
        .expect("p2 in crew listing");
    let Outcome::Decision(d2) = sess.apply_native(&d1, pick_p2 as u16).expect("pick p2") else {
        panic!("expected second crew prompt");
    };
    let _ = sess.handle_decision(d2).expect("handle golden crew prompt");
    let row = FIXTURE
        .lines()
        .find(|l| l.starts_with("crew-pick-then-done\t"))
        .expect("crew-pick-then-done row");
    let c: Vec<&str> = row.split('\t').collect();
    let want_opts: Vec<u64> = c[4]
        .split(',')
        .map(|h| parse_hex64(h).expect("hex"))
        .collect();
    let want_hash = parse_hex64(c[5]).expect("hash");
    let got_recs = trace_decisions(&sess.out.trace);
    assert_eq!(got_recs.len(), 1);
    let got = got_recs[0];
    assert_eq!(c[1], "CHOOSE");
    assert_eq!(c[2], "ACTIVATE a=0x10 own=0");
    assert_eq!(got.kind, kind::CHOOSE);
    assert_eq!(got.purpose, want_purpose);
    assert_eq!(got.n as usize, want_opts.len());
    assert_eq!(got.options_hash, want_hash);
    let mut got_opts: Vec<u64> = sess.cands.iter().map(|cand| cand.code).collect();
    got_opts.sort_unstable();
    assert_eq!(got_opts, want_opts);
}

/// CR 601.2b, 601.2h (grain rule 10): a `Choose` pick list pushed over a `Cast`
/// frame writes the cast's purpose (tested for both a hand splice pick posed
/// through the driver and a convoke object-cost pick list).
#[test]
fn cast_choose_pick_lists_carry_cast_purpose() {
    let book = CostPickBook::new();
    let want_purpose = pack(act::CAST, 0x10, 0, 0, owner_flag(Some(0)));

    // Splice hand pick list posed through the driver.
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut sess, o) = start_cost_pick_game(&mut g, &mut d, &mut x, &book, CARD_HOST, CARD_SPLICE);
    let host = slot_for_ref(&mut sess, 0x10);
    let cast_code = code(class::CAST, cast::operand(host, 0, 0));
    let Outcome::Decision(dec) = advance_and_take(&mut sess, o, cast_code) else {
        panic!("expected splice Choose decision");
    };
    sess.out.trace.clear();
    let _ = sess.handle_decision(dec).expect("handle splice pick");
    let recs = trace_decisions(&sess.out.trace);
    assert_eq!(recs.len(), 1, "expected splice D row: {recs:?}");
    assert_eq!(recs[0].kind, kind::CHOOSE);
    assert_eq!(recs[0].purpose, want_purpose);

    // Convoke object-cost pick list pushed over the Cast frame in stage PAY.
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut sess, o) =
        start_cost_pick_game(&mut g, &mut d, &mut x, &book, CARD_CONVOKE, CARD_PILOT);
    let (sp, p1) = (slot_for_ref(&mut sess, 0x10), slot_for_ref(&mut sess, 0x11));
    put_on_battlefield(&mut sess, p1);
    let cast_code = code(class::CAST, cast::operand(sp, 0, 0));
    let Outcome::Decision(mana_d) = advance_and_take(&mut sess, o, cast_code) else {
        panic!("expected convoke mana window");
    };
    let mut buf = [0u32; 1024];
    let n = sess.list_codes(&mana_d, &mut buf);
    let open = buf[..n]
        .iter()
        .position(|&c| cast::convoke::is_code(c))
        .expect("convoke OPEN in mana window");
    let Outcome::Decision(pick_d) = sess
        .apply_native(&mana_d, open as u16)
        .expect("open convoke")
    else {
        panic!("expected convoke Choose pick list");
    };
    assert_eq!(sess.purpose_of(&pick_d), want_purpose);
}

fn advance_to_band_choice<P: Program>(
    sess: &mut CanonSession<'_, P>,
    mut o: Outcome,
    attackers: &[u16],
) -> gx_core::control::Decision {
    let mut ordered = attackers.to_vec();
    ordered.sort_unstable();
    o = sess.keep_all_mulligans(o).expect("mulligans");
    let mut buf = [0u32; 1024];
    for _ in 0..200 {
        let Outcome::Decision(dec) = o else {
            panic!("game ended before DeclareAttackers: {o:?}");
        };
        if dec.kind == DecisionKind::DeclareAttackers && dec.seat == 0 {
            let mut cur = dec;
            for &sl in &ordered {
                let n = sess.list_codes(&cur, &mut buf);
                let want = code(class::ATTACK, combat::operand(sl, 1));
                let idx = buf[..n]
                    .iter()
                    .position(|&c| c == want)
                    .unwrap_or_else(|| panic!("slot {sl} attack not listed"));
                let Outcome::Decision(next) = sess.apply_native(&cur, idx as u16).expect("attack")
                else {
                    panic!("expected next DeclareAttackers decision");
                };
                cur = next;
            }
            if cur.kind == DecisionKind::DeclareAttackers {
                let n = sess.list_codes(&cur, &mut buf);
                let done = buf[..n]
                    .iter()
                    .position(|&c| matches!(decode(c), Action::Done))
                    .expect("DONE in DeclareAttackers");
                let Outcome::Decision(band_d) = sess.apply_native(&cur, done as u16).expect("done")
                else {
                    panic!("expected band Choose decision");
                };
                cur = band_d;
            }
            assert_eq!(cur.kind, DecisionKind::Choose);
            return cur;
        }
        let n = sess.list_codes(&dec, &mut buf);
        let pass = buf[..n]
            .iter()
            .position(|&c| matches!(decode(c), Action::Pass))
            .unwrap_or(0);
        o = sess.apply_native(&dec, pass as u16).expect("advance");
    }
    panic!("never reached seat 0 DeclareAttackers");
}

/// CR 508.1e, 702.22c, 702.22d: the band choice at the declaration of attackers
/// encodes each possible bandmate as `PICK` (ref, owner flag) plus `DONE`,
/// purpose 0, matches `band-pick` in `decisions.tsv`, elides a lone `DONE` once
/// no further bandmate fits, and re-poses when a banding mate leaves room for a
/// plain one.
#[test]
fn band_choice_encodes_picks_and_done_and_matches_golden_row() {
    let book = CostPickBook::new();
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut sess, o) =
        start_cost_pick_game(&mut g, &mut d, &mut x, &book, CARD_BANDER, CARD_PILOT);
    let (b0, p1, p2) = (
        slot_for_ref(&mut sess, 0x10),
        slot_for_ref(&mut sess, 0x11),
        slot_for_ref(&mut sess, 0x12),
    );
    for sl in [b0, p1, p2] {
        put_on_battlefield(&mut sess, sl);
    }
    let band_d = advance_to_band_choice(&mut sess, o, &[b0, p1, p2]);
    sess.out.trace.clear();

    // Fixed policy picks lowest canonical code (`PICK a=0x11 own=0`), which
    // fills the band's one non-banding slot (CR 702.22c); the closing lone
    // `DONE` is then elided (grain rule 3).
    let mut cur = Outcome::Decision(band_d);
    let mut elided_before = sess.elided;
    for _ in 0..8 {
        let Outcome::Decision(dec) = cur else {
            panic!("unexpected end during band choice");
        };
        if dec.kind != DecisionKind::Choose {
            break;
        }
        cur = sess.handle_decision(dec).expect("handle band");
        assert!(!sess.stopped, "band choice stopped: {}", sess.out.trace);
    }
    assert!(sess.elided > elided_before, "closing lone DONE was elided");
    let recs = trace_decisions(&sess.out.trace);
    assert_eq!(
        recs.len(),
        1,
        "one posed D row before DONE elision: {recs:?}"
    );
    let row = FIXTURE
        .lines()
        .find(|l| l.starts_with("band-pick\t"))
        .expect("band-pick row");
    let c: Vec<&str> = row.split('\t').collect();
    let want_opts: Vec<u64> = c[4]
        .split(',')
        .map(|h| parse_hex64(h).expect("hex"))
        .collect();
    let want_hash = parse_hex64(c[5]).expect("hash");
    assert_eq!(c[1], "CHOOSE");
    assert_eq!(c[2], "0");
    assert_eq!(recs[0].kind, kind::CHOOSE);
    assert_eq!(recs[0].purpose, 0);
    assert_eq!(recs[0].n as usize, want_opts.len());
    assert_eq!(recs[0].options_hash, want_hash);
    assert_eq!(recs[0].action, want_opts[0]);

    // Multi-pick with two banders + one plain creature: picking the second
    // bander (0x11) re-poses `[PICK a=0x12 own=0, DONE]`, and picking 0x12
    // elides the final `DONE`. Also test a stolen seat-1 creature's owner flag.
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    let (mut sess, o) =
        start_cost_pick_game(&mut g, &mut d, &mut x, &book, CARD_PILOT, CARD_BANDER);
    let (p0, b1, b2, stolen) = (
        slot_for_ref(&mut sess, 0x10),
        slot_for_ref(&mut sess, 0x11),
        slot_for_ref(&mut sess, 0x12),
        slot_for_ref(&mut sess, 0x90),
    );
    // Make `stolen` a plain creature owned by seat 1 but controlled by seat 0.
    EmitStore::regions(sess.g).slots[usize::from(stolen)].card = CARD_PILOT;
    for sl in [p0, b1, b2, stolen] {
        put_on_battlefield(&mut sess, sl);
    }
    // `b1` (0x11) and `b2` (0x12) have banding; `stolen` (0x90, owned by seat 1)
    // is plain. Attack with `b1`, `b2`, `stolen` (in slot order).
    let mut atks = [b1, b2, stolen];
    atks.sort_unstable();
    let band_d = advance_to_band_choice(&mut sess, o, &atks);
    sess.out.trace.clear();
    elided_before = sess.elided;
    let mut cur = Outcome::Decision(band_d);
    for _ in 0..8 {
        let Outcome::Decision(dec) = cur else {
            panic!("unexpected end during multi-pick band");
        };
        if dec.kind != DecisionKind::Choose {
            break;
        }
        cur = sess.handle_decision(dec).expect("handle multi-pick band");
        assert!(!sess.stopped, "multi-pick band stopped: {}", sess.out.trace);
    }
    let recs = trace_decisions(&sess.out.trace);
    assert_eq!(
        recs.len(),
        2,
        "two posed band picks before DONE elision: {recs:?}"
    );
    assert!(
        sess.elided > elided_before,
        "closing DONE elided after plain pick"
    );
    assert_eq!(recs[0].purpose, 0);
    assert_eq!(
        recs[0].action,
        pack(act::PICK, 0x12, 0, 0, owner_flag(Some(0)))
    );
    assert_eq!(recs[1].purpose, 0);
    assert_eq!(recs[1].n, 2);
    assert_eq!(
        recs[1].action,
        pack(act::PICK, 0x90, 0, 0, owner_flag(Some(1)))
    );
}
