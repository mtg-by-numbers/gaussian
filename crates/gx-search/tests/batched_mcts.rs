//! Integration tests for `gx_search::batched`: virtual-loss invariant,
//! determinism, multi-seat max-n backup, belief pins, and ping-pong batching.

gx_alloc::install!();

use gx_core::{
    control::{
        Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply,
        game::{self, Options, Setup},
        step,
    },
    legal::{self, class, class_of},
};
use gx_prog::{
    op::{assemble, d02_ir_program_filters::Op},
    spell::{Ability, Spell},
};
use gx_search::{
    batched::*,
    determinise::{Dv, ObservationMemory, St},
    sim::Root,
};
use gx_state::{
    event::Event,
    journal::NoJournal,
    rng::Xoshiro256,
    scratch::n4::Scratch,
    zone::{self, Cause, Pos, pack_dest},
};
use gx_view::{
    ce::part::{Face, Part, Program, Static},
    derive::{self, ViewId},
};

const IDX: [u8; 256] = zone::header_index(4);

struct Book([Op; 2], [Op; 3]);
impl Book {
    fn new() -> Self {
        let (mut r, mut g) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut r).unwrap();
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut g).unwrap();
        Self(r, g)
    }
    fn ab(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (ops, routine): (&[Op], u16) = match (card, i) {
            (2, 0) => (&self.0, 20),
            (3, 0) => (&self.1, 21),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ab(c, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            20 => self.ab(2, 0),
            21 => self.ab(3, 0),
            _ => None,
        }
    }
}

fn make_pos(book: &Book, seed: u64) -> (Box<St>, Box<Dv>, Decision, Vec<u32>) {
    let (mut g, mut d, mut x) = (
        Box::new(St::EMPTY),
        Box::new(Dv::ZERO),
        Box::new(Scratch::ZERO),
    );
    g.set_rng(&Xoshiro256::from_seed(seed));
    let [d0, d1, d2, d3]: [[u16; 20]; 4] =
        core::array::from_fn(|s| core::array::from_fn(|i| 10 + (s * 30 + i) as u16));
    let decks: [&[u16]; 4] = [&d0, &d1, &d2, &d3];
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        game::start_with(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
            Options { autopay: true },
        )
        .unwrap();
        for (owner, card, slot) in [(0, 3u16, 300), (0, 2, 301), (1, 3, 302)] {
            let ev = Event::zone_move(
                cx.batch().unwrap(),
                slot,
                pack_dest(zone::battlefield(4), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card));
            let o = cx.emit_with(&ev, &[]).unwrap();
            cx.g.slots[o.slot as usize].set_owner(owner);
            cx.g.slots[o.slot as usize].set_controller(owner);
        }
    }
    let mut o = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, book, &mut *x),
    )
    .unwrap();
    for _ in 0..64 {
        let Outcome::Decision(dec) = o else {
            panic!("ended early")
        };
        let codes = legal::posed(&*x, &*g, &dec).unwrap().to_vec();
        if dec.kind == DecisionKind::Priority && dec.answerer == 0 && codes.len() >= 3 {
            for v in [
                ViewId::Ce,
                ViewId::Chars,
                ViewId::TrigIndex,
                ViewId::ReplIndex,
                ViewId::SbaCand,
            ] {
                derive::pull(&*g, &mut *d, book, &mut *x, v).unwrap();
            }
            return (g, d, dec, codes);
        }
        let want = if dec.kind == DecisionKind::Mulligan {
            class::KEEP
        } else {
            class::PASS
        };
        let ans = codes.iter().position(|&c| class_of(c) == want).unwrap_or(0) as u16;
        o = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut Env::new(&mut StoreRng, book, &mut *x),
            dec.tag,
            ans,
        )
        .unwrap();
    }
    panic!("no priority root")
}

fn mock_eval(st: &St, _: &Dv, _: &Decision, legal: &[u32]) -> (Vec<u16>, Vec<i64>) {
    let priors = legal
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            if class_of(c) == class::PASS {
                10_000
            } else {
                28_000 - (i as u16) * 2_000
            }
        })
        .collect();
    let sum: i64 = (0..SEATS).map(|s| i64::from(st.seats[s].life).max(1)).sum();
    (
        priors,
        (0..SEATS)
            .map(|s| i64::from(st.seats[s].life).max(1) * ONE_Q16 / sum)
            .collect(),
    )
}

#[test]
fn virtual_loss_and_determinism() {
    let (book, cfg) = (
        Book::new(),
        BatchedConfig {
            sims: 12,
            worlds: 2,
            vl_batch: 4,
            seed: 42,
            ..BatchedConfig::default()
        },
    );
    let (g, d, dec, codes) = make_pos(&book, 11);
    let root = Root::new(&g, &d, &book, dec, &codes);
    let mut s = BatchedSearch::from_root(&root, None, cfg);
    assert_eq!(
        s.apply_leaf_eval(LeafResult {
            leaf_id: 999,
            priors_q16: vec![],
            values: vec![]
        }),
        Err(BatchedError::UnknownLeafId(999))
    );
    let mut saw_vl = false;
    let enc = |st: &St, dv: &Dv, d0: &Decision, leg: &[u32]| {
        (
            LeafRequest {
                leaf_id: 0,
                seat: d0.answerer,
                decision_kind: d0.kind as u8,
                legal_codes: leg.to_vec(),
                obs_turn: st.turn_plan.turn_no,
            },
            mock_eval(st, dv, d0, leg),
        )
    };
    while let BatchNeed::EvalLeaves(batch) = s.step_to_leaves(&book, cfg.vl_batch, enc) {
        if s.tree().nodes[0].expanded && !batch.is_empty() {
            assert!(s.tree().total_vl_visits() >= batch.len() as u32);
            saw_vl = true;
        }
        for (leaf_id, (req, (priors_q16, values))) in batch.into_iter().rev() {
            assert_eq!(req.legal_codes.len(), priors_q16.len());
            s.apply_leaf_eval(LeafResult {
                leaf_id,
                priors_q16,
                values,
            })
            .unwrap();
        }
        assert_eq!((s.pending_count(), s.tree().total_vl_visits()), (0, 0));
    }
    let BatchNeed::Finished(res) = s.step_to_leaves(&book, cfg.vl_batch, enc) else {
        panic!("expected finished")
    };
    assert!(
        saw_vl
            && res.sims_done == cfg.sims
            && codes.contains(&res.best_action)
            && s.tree().total_vl_visits() == 0
    );
    for vl_batch in [1, 4] {
        let c = BatchedConfig {
            sims: 16,
            worlds: 3,
            vl_batch,
            seed: 777,
            ..BatchedConfig::default()
        };
        let (r1, r2) = (
            BatchedSearch::from_root(&root, None, c).run_sync(&book, mock_eval),
            BatchedSearch::from_root(&root, None, c).run_sync(&book, mock_eval),
        );
        assert_eq!(
            (&r1, r1.root_stats.iter().map(|e| e.visits).sum::<u32>()),
            (&r2, 16)
        );
    }
}

#[test]
fn multi_seat_max_n_and_belief_pins() {
    let mut t = VlTree::new(0);
    t.expand_and_backup(&[], 0, &[100, 200], &[32_768, 32_768], &[16_384; SEATS]);
    t.note_avail(0, &[100, 200]);
    for (ei, seat, leg, v) in [
        (0, 1, [10, 20], [50_000, 10_000, 2_000, 3_536]),
        (1, 2, [30, 40], [10_000, 20_000, 30_000, 5_536]),
    ] {
        t.apply_virtual_loss(&[(0, ei)]);
        t.expand_and_backup(&[(0, ei)], seat, &leg, &[32_768, 32_768], &v);
    }
    let (c1, c2) = (
        t.nodes[0].edges[0].child.unwrap(),
        t.nodes[0].edges[1].child.unwrap(),
    );
    t.note_avail(c1, &[10, 20]);
    t.note_avail(c2, &[30, 40]);
    for (p, v) in [
        ([(0, 0), (c1, 0)], [60_000, 5_000, 268, 268]),
        ([(0, 0), (c1, 1)], [5_000, 55_000, 2_768, 2_768]),
        ([(0, 1), (c2, 0)], [50_000, 5_000, 5_000, 5_536]),
        ([(0, 1), (c2, 1)], [5_000, 5_000, 50_000, 5_536]),
    ] {
        t.apply_virtual_loss(&p);
        t.expand_and_backup(&p, 0, &[], &[], &v);
    }
    assert_eq!(
        (
            t.total_vl_visits(),
            t.select_puct(0, &[100, 200], 0, ONE_Q16),
            t.select_puct(c1, &[10, 20], 0, ONE_Q16),
            t.select_puct(c2, &[30, 40], 0, ONE_Q16)
        ),
        (0, Some((0, 100)), Some((1, 20)), Some((1, 40)))
    );

    let book = Book::new();
    let (g, d, dec, codes) = make_pos(&book, 37);
    let cards = |st: &St, z: u8| -> Vec<u16> {
        zone::segment(&st.order, &st.zones, &IDX, z)
            .iter()
            .map(|&s| st.slots[usize::from(s)].card)
            .collect()
    };
    let (lib0, mut opp1) = (
        cards(&g, zone::library(0)),
        [cards(&g, zone::hand(1)), cards(&g, zone::library(1))].concat(),
    );
    opp1.sort_unstable();
    let (pin_h, pin_top, pin_bot) = (opp1[0], lib0[0], *lib0.last().unwrap());
    let mut pins = ObservationMemory::new();
    pins.observe_hand_card(1, pin_h);
    pins.observe_library_top(0, 0, pin_top);
    pins.observe_library_bottom(0, 0, pin_bot);
    let s = BatchedSearch::from_root(
        &Root::new(&g, &d, &book, dec, &codes),
        Some(&pins),
        BatchedConfig {
            sims: 8,
            worlds: 6,
            vl_batch: 2,
            seed: 101,
            ..BatchedConfig::default()
        },
    );
    for w in 0..6 {
        let wst = s.world_store(w).expect("6 worlds dealt");
        assert!(
            cards(wst, zone::hand(1)).contains(&pin_h)
                && cards(wst, zone::library(0))[0] == pin_top
                && *cards(wst, zone::library(0)).last().unwrap() == pin_bot
        );
    }
    assert!(s.world_store(6).is_none());
}

#[test]
fn multi_game_lockstep_ping_pong_two_banks_of_four() {
    let book = Book::new();
    let (g, d, dec, codes) = make_pos(&book, 55);
    let root = Root::new(&g, &d, &book, dec, &codes);
    let cfgs: [[BatchedConfig; 4]; 2] = core::array::from_fn(|b| {
        core::array::from_fn(|s| BatchedConfig {
            sims: 12,
            worlds: 2,
            vl_batch: 3,
            seed: 1_000 + (b * 10 + s) as u64,
            ..BatchedConfig::default()
        })
    });
    let mut banks: [Vec<BatchedSearch>; 2] = core::array::from_fn(|b| {
        cfgs[b]
            .iter()
            .map(|&c| BatchedSearch::from_root(&root, None, c))
            .collect()
    });
    type Batch = Vec<(usize, u64, (Vec<u16>, Vec<i64>))>;
    let (mut queued, mut done): ([Batch; 2], [[Option<BatchedResult>; 4]; 2]) =
        ([Vec::new(), Vec::new()], Default::default());
    let step_bank = |bank: &mut [BatchedSearch],
                     done_row: &mut [Option<BatchedResult>; 4]|
     -> Batch {
        let mut out = Vec::new();
        for (i, (s, slot)) in bank.iter_mut().zip(done_row.iter_mut()).enumerate() {
            if slot.is_some() {
                continue;
            }
            match s.step_to_leaves(&book, 3, mock_eval) {
                BatchNeed::Finished(r) => *slot = Some(r),
                BatchNeed::EvalLeaves(ls) => out.extend(ls.into_iter().map(|(id, ev)| (i, id, ev))),
            }
        }
        out
    };
    queued[0] = step_bank(&mut banks[0], &mut done[0]);
    for step_i in 0..128 {
        if done.iter().flatten().all(Option::is_some) {
            break;
        }
        let cur = step_i & 1;
        queued[1 - cur] = step_bank(&mut banks[1 - cur], &mut done[1 - cur]);
        for (i, leaf_id, (priors_q16, values)) in queued[cur].drain(..) {
            banks[cur][i]
                .apply_leaf_eval(LeafResult {
                    leaf_id,
                    priors_q16,
                    values,
                })
                .unwrap();
        }
    }
    for (bank, (done_row, cfg_row)) in banks.iter().zip(done.iter().zip(cfgs.iter())) {
        for (sess, (res, &cfg)) in bank.iter().zip(done_row.iter().zip(cfg_row.iter())) {
            let res = res.as_ref().expect("finished");
            assert_eq!(
                (res.sims_done, sess.tree().total_vl_visits(), res),
                (
                    12,
                    0,
                    &BatchedSearch::from_root(&root, None, cfg).run_sync(&book, mock_eval)
                )
            );
        }
    }
}

#[test]
fn single_tree_gumbel_b8_model_batched_end_to_end() {
    let book = Book::new();
    let (g, d, dec, codes) = make_pos(&book, 73);
    let root = Root::new(&g, &d, &book, dec, &codes);
    let bytes = gx_infer::mlp::test_net(19, 4, None);
    let reg = gx_encode::Registry::builtin();
    let m_scalar = gx_infer::load(
        &bytes,
        &reg,
        &gx_infer::Archs::for_level(gx_simd::Level::SCALAR),
    )
    .expect("load scalar mlp");
    let m_fast = gx_infer::load(
        &bytes,
        &reg,
        &gx_infer::Archs::for_level(gx_simd::Level::detect()),
    )
    .expect("load fast mlp");

    let cfg = BatchedConfig {
        sims: 24,
        worlds: 4,
        vl_batch: 8,
        gumbel_root: true,
        gumbel_m: 16,
        gumbel_c_scale_q16: 1_966,
        gumbel_max_n_cap: 96,
        seed: 2026,
        ..BatchedConfig::default()
    };
    let mut s_scalar = BatchedSearch::from_root(&root, None, cfg);
    let r_scalar = s_scalar.run_model_batched(&book, m_scalar.as_ref(), None);
    let mut s_fast = BatchedSearch::from_root(&root, None, cfg);
    let r_fast = s_fast.run_model_batched(&book, m_fast.as_ref(), None);

    assert_eq!(
        r_scalar, r_fast,
        "Scalar vs SIMD Gumbel B=8 search must be bit-exact"
    );
    assert_eq!(r_fast.sims_done, cfg.sims);
    assert_eq!(s_fast.tree().total_vl_visits(), 0);
    assert!(codes.contains(&r_fast.best_action));
    assert_eq!(
        r_fast.root_stats.iter().map(|e| e.visits).sum::<u32>(),
        cfg.sims
    );
}

#[test]
fn board_from_ref_and_run_model_batched_match_reference_eval() {
    use gx_encode::rows::{ROWS_2, Rows2};
    use gx_encode::view::{Board, Pending as ViewPending, SeatView};
    use gx_encode::{Out as EncOut, SeatEncoder};
    use gx_infer::fixed::softmax_q16;
    use gx_infer::model::{Heads, LOGIT_SHIFT, Obs, Out as ModelOut, Scratch as InferScratch};

    let book = Book::new();
    let (mut g, d, dec, codes) = make_pos(&book, 73);

    // 1. Board::from_ref produces the exact same SeatView encoding as Board::new.
    let (mut cells_ref, mut rows_ref) = (vec![0i32; ROWS_2.cells()], vec![0u16; ROWS_2.blocks.len()]);
    let (mut cells_mut, mut rows_mut) = (vec![0i32; ROWS_2.cells()], vec![0u16; ROWS_2.blocks.len()]);
    let (mut opts_ref, mut opts_mut) = (
        vec![0i32; ROWS_2.option_cells(codes.len())],
        vec![0i32; ROWS_2.option_cells(codes.len())],
    );
    let pend = ViewPending::of(&dec, &codes);
    {
        let view_ref = SeatView::new(
            Board::from_ref(&*g, Some(gx_view::derive::Buffer::view(&*d))),
            dec.answerer,
        );
        let mut eo = EncOut {
            cells: &mut cells_ref,
            rows: &mut rows_ref,
        };
        Rows2.encode(&view_ref, &mut eo).unwrap();
        let o_ref = Rows2.encode_options(&view_ref, &pend, &mut opts_ref).unwrap();

        let view_mut = SeatView::new(
            Board::new(&mut *g, Some(gx_view::derive::Buffer::view(&*d))),
            dec.answerer,
        );
        let mut eo_m = EncOut {
            cells: &mut cells_mut,
            rows: &mut rows_mut,
        };
        Rows2.encode(&view_mut, &mut eo_m).unwrap();
        let o_mut = Rows2.encode_options(&view_mut, &pend, &mut opts_mut).unwrap();
        assert_eq!(o_ref, o_mut);
    }
    assert_eq!(cells_ref, cells_mut);
    assert_eq!(rows_ref, rows_mut);
    assert_eq!(opts_ref, opts_mut);

    // 2. run_model_batched (reused scratch + Board::from_ref) is bit-exact with single-leaf eval.
    let root = Root::new(&g, &d, &book, dec, &codes);
    let bytes = gx_infer::mlp::test_net(19, 4, None);
    let reg = gx_encode::Registry::builtin();
    let model = gx_infer::load(
        &bytes,
        &reg,
        &gx_infer::Archs::for_level(gx_simd::Level::detect()),
    )
    .expect("load mlp");
    let info = model.info();
    let val_head = info.head("value").unwrap_or(0);
    let pol_head = info.head("policy");
    let want_all = match pol_head {
        Some(p) => Heads(Heads::one(val_head).0 | Heads::one(p).0),
        None => Heads::one(val_head),
    };
    let val_off = info.offset(val_head);
    let val_len = usize::from(info.heads[val_head].len);
    let pol_off = pol_head.map(|p| info.offset(p));
    let out_cells = info.out_cells();

    for (gumbel_root, vl_batch) in [(false, 1), (false, 4), (true, 8)] {
        let cfg = BatchedConfig {
            sims: 20,
            worlds: 3,
            vl_batch,
            gumbel_root,
            seed: 909,
            ..BatchedConfig::default()
        };
        let batched = BatchedSearch::from_root(&root, None, cfg).run_model_batched(
            &book,
            model.as_ref(),
            None,
        );
        let mut infer_sc = InferScratch::new(info);
        let reference = BatchedSearch::from_root(&root, None, cfg).run_sync(
            &book,
            |st: &St, dv: &Dv, d0: &Decision, leg: &[u32]| {
                let board = Board::from_ref(st, Some(gx_view::derive::Buffer::view(dv)));
                let n_seats = board.seats().min(SEATS);
                let view = SeatView::new(board, d0.answerer);
                let mut cells = vec![0i32; ROWS_2.cells()];
                let mut rows = vec![0u16; ROWS_2.blocks.len()];
                let mut options = vec![0i32; ROWS_2.option_cells(leg.len())];
                let mut eo = EncOut {
                    cells: &mut cells,
                    rows: &mut rows,
                };
                let _ = Rows2.encode(&view, &mut eo);
                let n_opts = Rows2
                    .encode_options(&view, &ViewPending::of(d0, leg), &mut options)
                    .unwrap_or(0);
                let obs = Obs {
                    cells: &cells,
                    rows: &rows,
                    options: &options,
                    n: n_opts as u16,
                };
                let mut buf = vec![0i32; out_cells];
                let ok = model
                    .eval(
                        &obs,
                        want_all,
                        &mut infer_sc,
                        &mut ModelOut { cells: &mut buf },
                    )
                    .is_ok();
                let mut values = vec![0i64; SEATS];
                let mut priors_q16 = vec![0u16; leg.len()];
                if ok && n_seats > 0 {
                    for rel in 0..n_seats.min(val_len) {
                        let abs = (usize::from(d0.answerer) + rel) % n_seats;
                        if abs < SEATS {
                            values[abs] = i64::from(buf[val_off + rel]);
                        }
                    }
                    if let Some(po) = pol_off
                        && !leg.is_empty()
                        && n_opts == leg.len()
                    {
                        let mut shares = vec![0i32; leg.len()];
                        if softmax_q16(&buf[po..po + leg.len()], LOGIT_SHIFT, &mut shares).is_ok() {
                            for (dst, &sh) in priors_q16.iter_mut().zip(&shares) {
                                *dst = sh.clamp(1, i32::from(u16::MAX)) as u16;
                            }
                        }
                    }
                }
                if priors_q16.iter().all(|&p| p == 0) && !priors_q16.is_empty() {
                    let u = (ONE_Q16 / priors_q16.len() as i64).clamp(1, i64::from(u16::MAX))
                        as u16;
                    priors_q16.fill(u);
                }
                (priors_q16, values)
            },
        );
        assert_eq!(
            batched, reference,
            "run_model_batched diverged from single-leaf reference (gumbel={gumbel_root}, vl_batch={vl_batch})"
        );
    }
}
