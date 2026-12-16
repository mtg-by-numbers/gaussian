//! Streaming parallel zero-allocation corpus loader: overlaps zstd
//! decompression on a dedicated reader thread with parallel FNV-1a verification,
//! game parsing, and compact `u7` [`Input`] conversion across worker threads,
//! preserving exact corpus order and bit-exact [`Data`] across all value targets
//! (including truncated `TD(lambda, K)`).

use super::{
    Data, Policy, Settings, Value, held_out, input, policy_mask, policy_target, project_seats,
    targets_with, td_game_targets, unleaf,
};
use crate::Error;
use crate::corpus::{self, CorpusMeta, Record, Refusal, Why};
use crate::input::Input;
use gx_encode::rows::ROWS_2;
use gx_infer::kit::Owned;
use gx_infer::model::Obs;
use gx_log::game::fnv64;
use gx_log::train::fast::{FrameSpan, GameScratch, parse_game_fast, stream_raw_frame_batches};
use gx_log::train::{Header, Refused};
use std::path::PathBuf;
use std::sync::mpsc;

/// Raw uncompressed bytes buffered per streaming batch (~12 MiB, ~15 games):
/// overlaps zstd decompression with parallel conversion while bounding peak RAM.
const FRAME_BATCH_BYTES: usize = 12 * 1024 * 1024;

/// One converted record, ready to append into [`Data`] in order.
struct Converted {
    input: Input,
    value: Vec<f32>,
    policy: Vec<f32>,
    policy_mask: Vec<bool>,
    held: bool,
    result: Vec<f32>,
    no_winner: bool,
    agree: Option<Owned>,
}

/// Per-file header metadata shared across worker threads.
#[derive(Clone, Copy)]
struct FrameCtx<'a> {
    header: &'a Header,
    minor: u16,
    keyed: bool,
    need_agree: bool,
}

/// Runs `f` over `items` split across up to `threads` scoped workers in order.
fn par_chunks<T: Sync, R: Send, E: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(&[T]) -> Result<R, E> + Sync,
) -> Result<Vec<R>, E> {
    if threads <= 1 || items.len() <= 1 {
        return Ok(vec![f(items)?]);
    }
    let per = items.len().div_ceil(threads);
    let parts: Vec<&[T]> = items.chunks(per).collect();
    let f_ref = &f;
    let results = std::thread::scope(|sc| {
        let handles: Vec<_> = parts
            .into_iter()
            .map(|part| sc.spawn(move || f_ref(part)))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("load worker panicked"))
            .collect::<Vec<_>>()
    });
    results.into_iter().collect()
}

/// Converts one [`Record`] into [`Converted`] using a reusable `cells` buffer.
#[inline]
fn convert_one(
    r: &Record,
    td_abs: Option<&[f64]>,
    seats: usize,
    one: u64,
    s: &Settings,
    need_agree: bool,
    cells: &mut [i32],
) -> Result<Converted, Error> {
    let held = held_out(r.seed, s.holdout);
    if held && need_agree {
        r.write_cells(cells);
    } else {
        r.write_cells_active(cells);
    }
    let obs = Obs {
        cells,
        rows: &r.rows,
        options: &r.options,
        n: r.n,
    };
    let x = input(s, r, &obs, seats)?;
    let (mut v, p) = if matches!(s.value, Value::Td { .. }) {
        let v = td_abs
            .and_then(|abs| {
                project_seats(abs, x.seats, |row| {
                    (usize::from(r.seat) + x.ids[row].unwrap_or(row)) % seats.max(1)
                })
            })
            .unwrap_or_default();
        (v, policy_target(r, one, s.policy).unwrap_or_default())
    } else {
        targets_with(r, &x, seats, one, s.value, s.policy)
    };
    if s.root_leaf_weight > 0.0 && !matches!(s.value, Value::Td { .. }) {
        let plain = unleaf(r, one, s.root_leaf_weight);
        v = targets_with(&plain, &x, seats, one, s.value, Policy::None).0;
    }
    let result = if held {
        targets_with(r, &x, seats, one, Value::Outcome, Policy::None).0
    } else {
        Vec::new()
    };
    let pm = policy_mask(r, p.len(), s.cand_mask);
    let agree = (held && need_agree).then(|| Owned {
        cells: cells.to_vec(),
        rows: r.rows.clone(),
        options: r.options.clone(),
        n: r.n,
    });
    Ok(Converted {
        input: x,
        value: v,
        policy: p,
        policy_mask: pm,
        held,
        result,
        no_winner: r.is_no_winner(),
        agree,
    })
}

fn convert_games_td(
    games: &[&[Record]],
    seats: usize,
    one: u64,
    s: &Settings,
    td_cfg: (f32, u32),
    need_agree: bool,
) -> Result<Vec<Converted>, Error> {
    let mut cells = vec![0i32; ROWS_2.cells()];
    let mut out = Vec::with_capacity(games.iter().map(|g| g.len()).sum());
    for &game in games {
        let td = td_game_targets(game, seats, one, s.root_leaf_weight, td_cfg);
        for (r, abs) in game.iter().zip(&td) {
            out.push(convert_one(
                r,
                abs.as_deref(),
                seats,
                one,
                s,
                need_agree,
                &mut cells,
            )?);
        }
    }
    Ok(out)
}

fn append_converted(d: &mut Data, chunks: Vec<Vec<Converted>>, agree_limit: usize) -> usize {
    let total: usize = chunks.iter().map(Vec::len).sum();
    d.inputs.reserve(total);
    d.value.reserve(total);
    d.policy.reserve(total);
    d.policy_mask.reserve(total);
    for part in chunks {
        for c in part {
            let i = d.inputs.len();
            d.no_winner += usize::from(c.no_winner);
            if c.held {
                d.results.push(c.result);
                if d.agree_obs.len() < agree_limit
                    && let Some(owned) = c.agree
                {
                    d.agree_obs
                        .push((owned, c.policy.clone(), c.policy_mask.clone()));
                }
                d.held.push(i);
            } else {
                d.train.push(i);
            }
            d.inputs.push(c.input);
            d.value.push(c.value);
            d.policy.push(c.policy);
            d.policy_mask.push(c.policy_mask);
        }
    }
    total
}

/// Converts `recs` (in parallel across `s.threads` when large enough) and
/// appends them to `d` in exact slice order.
pub(super) fn extend_records(
    d: &mut Data,
    recs: &[Record],
    seats: u8,
    one: u64,
    s: &Settings,
) -> Result<(), Error> {
    if recs.is_empty() {
        return Ok(());
    }
    d.seats = seats;
    let threads = if recs.len() < 128 {
        1
    } else {
        s.threads.clamp(1, 16)
    };
    let need_agree = d.agree_obs.len() < s.agree;
    let seats_u = usize::from(seats);
    let chunks_out = if let Value::Td { lambda, horizon } = s.value {
        let games: Vec<&[Record]> = recs
            .chunk_by(|a, b| a.seed == b.seed && a.rotation == b.rotation)
            .collect();
        par_chunks(&games, threads, |part| {
            convert_games_td(part, seats_u, one, s, (lambda, horizon), need_agree)
        })?
    } else {
        par_chunks(recs, threads, |part| {
            let mut cells = vec![0i32; ROWS_2.cells()];
            part.iter()
                .map(|r| convert_one(r, None, seats_u, one, s, need_agree, &mut cells))
                .collect()
        })?
    };
    append_converted(d, chunks_out, s.agree);
    Ok(())
}

/// Verifies, parses, and converts a slice of raw game frames into [`Converted`]
/// samples reusing all scratch buffers (zero per-sample intermediate allocs).
fn convert_frames(
    buf: &[u8],
    spans: &[FrameSpan],
    ctx: FrameCtx<'_>,
    s: &Settings,
) -> Result<Vec<Converted>, Result<Refused, Error>> {
    let seats_u = usize::from(ctx.header.seats);
    let one = ctx.header.one;
    let mut gsc = GameScratch::default();
    let (mut rec, mut game_pool, mut q_weighted) = (Record::empty(), Vec::new(), Vec::new());
    let mut cells = vec![0i32; ROWS_2.cells()];
    let mut out = Vec::with_capacity(spans.len() * 256);
    for &(frame_idx, off, len, check) in spans {
        let body = &buf[off..off + len];
        if let Value::Td { lambda, horizon } = s.value {
            let mut game_len = 0usize;
            parse_game_fast(
                body,
                check,
                frame_idx,
                ctx.header,
                ctx.minor,
                &mut gsc,
                |e, sv| {
                    if game_len == game_pool.len() {
                        game_pool.push(Record::empty());
                    }
                    game_pool[game_len].reuse_from_view(sv, e, ctx.keyed, &mut q_weighted);
                    game_len += 1;
                    Ok(())
                },
            )?;
            let game = &game_pool[..game_len];
            let td = td_game_targets(game, seats_u, one, s.root_leaf_weight, (lambda, horizon));
            for (r, abs) in game.iter().zip(&td) {
                let a = abs.as_deref();
                let c =
                    convert_one(r, a, seats_u, one, s, ctx.need_agree, &mut cells).map_err(Err)?;
                out.push(c);
            }
        } else {
            parse_game_fast(
                body,
                check,
                frame_idx,
                ctx.header,
                ctx.minor,
                &mut gsc,
                |e, sv| {
                    rec.reuse_from_view(sv, e, ctx.keyed, &mut q_weighted);
                    out.push(convert_one(
                        &rec,
                        None,
                        seats_u,
                        one,
                        s,
                        ctx.need_agree,
                        &mut cells,
                    )?);
                    Ok(())
                },
            )?;
        }
    }
    Ok(out)
}

enum PipeMsg {
    Header(Header, u16),
    Batch(Vec<u8>, Vec<FrameSpan>),
    Done(usize),
    Err(Why),
}

fn pump_frames(
    bytes: &[u8],
    tx: &mpsc::SyncSender<PipeMsg>,
    rec_rx: &mpsc::Receiver<(Vec<u8>, Vec<FrameSpan>)>,
) {
    let res = stream_raw_frame_batches(
        bytes,
        FRAME_BATCH_BYTES,
        |h, minor| {
            corpus::check_header(h).map_err(Why::Record)?;
            tx.send(PipeMsg::Header(h.clone(), minor))
                .map_err(|_| Why::Torn(0))
        },
        |_h, _minor, buf, spans| {
            let (mut b, mut sp) = rec_rx.recv().map_err(|_| Why::Torn(0))?;
            b.clear();
            b.extend_from_slice(buf);
            sp.clear();
            sp.extend_from_slice(spans);
            tx.send(PipeMsg::Batch(b, sp)).map_err(|_| Why::Torn(0))
        },
    );
    let _ = tx.send(match res {
        Ok((_, torn)) => PipeMsg::Done(torn),
        Err(Ok(r)) => PipeMsg::Err(Why::Record(r)),
        Err(Err(why)) => PipeMsg::Err(why),
    });
}

fn consume_frames(
    rx: mpsc::Receiver<PipeMsg>,
    rec_tx: &mpsc::SyncSender<(Vec<u8>, Vec<FrameSpan>)>,
    s: &Settings,
    threads: usize,
    refuse: &dyn Fn(Why) -> String,
    state: &mut (&mut Data, &mut u8, &mut u64, usize),
) -> Result<usize, String> {
    let (d, seats, one, file_idx) = state;
    let (mut header, mut torn, mut added) = (None::<(Header, u16, bool)>, 0usize, 0usize);
    for msg in rx {
        match msg {
            PipeMsg::Header(h, minor) => {
                if *file_idx == 0 {
                    (**seats, **one) = (h.seats, h.one);
                } else if h.seats != **seats {
                    return Err(refuse(Why::Mixed("seats")));
                } else if h.one != **one {
                    return Err(refuse(Why::Mixed("pot")));
                }
                header = Some((h.clone(), minor, corpus::keyed(&h)));
            }
            PipeMsg::Batch(buf, spans) => {
                let (h, minor, keyed) = header.as_ref().expect("header before batch");
                let ctx = FrameCtx {
                    header: h,
                    minor: *minor,
                    keyed: *keyed,
                    need_agree: d.agree_obs.len() < s.agree,
                };
                let chunks = par_chunks(&spans, threads, |part| {
                    convert_frames(buf.as_slice(), part, ctx, s)
                })
                .map_err(|e| match e {
                    Ok(r) => refuse(Why::Record(r)),
                    Err(err) => format!("a record: {err}"),
                })?;
                let _ = rec_tx.send((buf, spans));
                added += append_converted(d, chunks, s.agree);
            }
            PipeMsg::Done(t) => {
                torn = t;
                break;
            }
            PipeMsg::Err(why) => return Err(refuse(why)),
        }
    }
    if torn > 0 {
        return Err(refuse(Why::Torn(torn)));
    }
    d.seats = **seats;
    Ok(added)
}

/// Streams `paths` one `.gxtrain` / `.gxtrain.zst` file at a time, overlapping
/// zstd decompression on a dedicated reader thread with parallel verification
/// and conversion across `s.threads` threads.
pub(super) fn load_stream(paths: &[PathBuf], s: &Settings) -> Result<(CorpusMeta, Data), String> {
    let mut d = Data::empty(0, 0, s.agree);
    let (mut seats, mut one, mut records) = (0u8, 0u64, 0usize);
    let mut digests = Vec::with_capacity(paths.len());
    let threads = s.threads.clamp(1, 16);

    for (file_idx, path) in paths.iter().enumerate() {
        let refuse = |why: Why| {
            Refusal {
                path: path.clone(),
                why,
            }
            .to_string()
        };
        let bytes = std::fs::read(path).map_err(|e| refuse(Why::Io(e.to_string())))?;
        digests.push(fnv64(&bytes));
        let added = std::thread::scope(|sc| {
            let (tx, rx) = mpsc::sync_channel::<PipeMsg>(2);
            let (rec_tx, rec_rx) = mpsc::sync_channel(2);
            for _ in 0..2 {
                let _ = rec_tx.send((
                    Vec::with_capacity(FRAME_BATCH_BYTES + 1024 * 1024),
                    Vec::with_capacity(64),
                ));
            }
            let bytes_ref = &bytes;
            sc.spawn(move || pump_frames(bytes_ref, &tx, &rec_rx));
            let res = consume_frames(
                rx,
                &rec_tx,
                s,
                threads,
                &refuse,
                &mut (&mut d, &mut seats, &mut one, file_idx),
            );
            drop(rec_tx);
            res
        })?;
        records += added;
    }
    let key = corpus::key(&digests);
    Ok((
        CorpusMeta {
            seats,
            one,
            digests,
            key,
            records,
        },
        d,
    ))
}
