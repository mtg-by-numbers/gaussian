//! Binary framing, async UDS coalescing batcher, and `LocalBatchAdapter` tests.

gx_alloc::install!();

use std::io::Cursor;
#[cfg(unix)]
use std::{os::unix::net::UnixStream, sync::Arc, sync::Barrier, thread, time::Duration, time::Instant};

use gx_encode::rows::ROWS_1;
use gx_infer::batch::{
    ArrayBuf, ArraySlice, BatchRequest, BatcherConfig, FrameMeta, LocalBatchAdapter,
    MAX_HEADER_BYTES, UdsBatchClient, read_frame, write_frame,
};
use gx_infer::model::{EvalError, Model, Obs, Out, Scratch, Uniform};

#[test]
fn frame_round_trip_all_dtypes_and_rejects_malformed() {
    let meta = FrameMeta { op: "eval\n\"x\"".into(), model: "m\\1".into(), tag: 42, batch_size: 3 };
    let (a0, a1, a2) = ([1u8, 255], [0x0102u16, 0xABCD], [7u32, 0xDEAD_BEEF]);
    let (a3, a4, a5) = ([-123i32, 456], [-9_000_000_000i64, 9_000_000_000], [0.25f32, -3.5]);
    let arrs = [("u8", ArraySlice::U8(&a0)), ("u16", ArraySlice::U16(&a1)), ("u32", ArraySlice::U32(&a2)), ("i32", ArraySlice::I32(&a3)), ("i64", ArraySlice::I64(&a4)), ("f32", ArraySlice::F32(&a5))];
    let mut wire = Vec::new();
    write_frame(&mut wire, &meta, &arrs).expect("write");
    let (got_meta, got) = read_frame(&mut Cursor::new(&wire)).expect("read");
    assert_eq!(got_meta, meta);
    let want = [ArrayBuf::U8(a0.into()), ArrayBuf::U16(a1.into()), ArrayBuf::U32(a2.into()), ArrayBuf::I32(a3.into()), ArrayBuf::I64(a4.into()), ArrayBuf::F32(a5.into())];
    for ((_, g), w) in got.iter().zip(&want) { assert_eq!(g, w); }
    assert!(read_frame(&mut Cursor::new(0u32.to_le_bytes())).is_err());
    assert!(read_frame(&mut Cursor::new(((MAX_HEADER_BYTES + 1) as u32).to_le_bytes())).is_err());
    let bad = br#"{"op":"e","model":"m","tag":0,"batch_size":1,"arrays":[["x","<f8",1]]}"#;
    let mut bb = (bad.len() as u32).to_le_bytes().to_vec();
    bb.extend_from_slice(bad);
    assert!(read_frame(&mut Cursor::new(bb)).is_err() && read_frame(&mut Cursor::new(&wire[..wire.len() - 2])).is_err());
}

#[cfg(unix)]
fn req(model: &str, tag: u64, items: usize, xs: Vec<f32>, lens: Option<Vec<u32>>) -> BatchRequest {
    let mut arrays = vec![("x".into(), ArrayBuf::F32(xs))];
    if let Some(ls) = lens { arrays.push(("item_lens".into(), ArrayBuf::U32(ls))); }
    BatchRequest { model: model.into(), tag, items, arrays }
}

#[cfg(unix)]
fn run_workers<F: Fn(usize, &[(String, ArrayBuf)]) + Sync>(c: &UdsBatchClient, specs: Vec<BatchRequest>, f: F) {
    let bar = Arc::new(Barrier::new(specs.len()));
    thread::scope(|s| {
        for (i, r) in specs.into_iter().enumerate() {
            let (cl, b, chk) = (c.clone(), Arc::clone(&bar), &f);
            s.spawn(move || { let _g = cl.register_worker(); b.wait(); chk(i, &cl.eval(r).expect("eval").arrays); });
        }
    });
}

#[cfg(unix)]
fn spawn_server(mut sock: UnixStream) -> thread::JoinHandle<Vec<(String, u64, usize)>> {
    thread::spawn(move || {
        let mut seen = Vec::new();
        while let Ok((meta, arrays)) = read_frame(&mut sock) {
            seen.push((meta.model.clone(), meta.tag, meta.batch_size));
            let xs = arrays.iter().find_map(|(n, b)| match b { ArrayBuf::F32(v) if n == "x" => Some(v.as_slice()), _ => None }).unwrap_or(&[]);
            let vals: Vec<f32> = xs.iter().map(|&v| v * 2.0 + meta.tag as f32).collect();
            let lens = arrays.iter().find_map(|(n, b)| match b { ArrayBuf::U32(v) if n == "item_lens" => Some(v.as_slice()), _ => None });
            let (mut logits, mut out) = (Vec::new(), vec![("y", ArraySlice::F32(&vals))]);
            if let Some(ls) = lens {
                ls.iter().enumerate().for_each(|(i, &c)| logits.extend((0..c).map(|k| xs[i] * 10.0 + k as f32)));
                out.extend([("logits", ArraySlice::F32(&logits)), ("item_lens", ArraySlice::U32(ls))]);
            }
            if write_frame(&mut sock, &FrameMeta { op: "ok".into(), ..meta }, &out).is_err() { break; }
        }
        seen
    })
}

#[cfg(unix)]
#[test]
fn uds_batcher_coalescing_grouping_slicing_guard_and_disconnect() {
    let (cli, srv_sock) = UnixStream::pair().expect("pair");
    let srv = spawn_server(srv_sock);
    let c = UdsBatchClient::from_stream(cli, BatcherConfig { target_batch: 8, max_wait_us: 50_000 }).expect("c");
    run_workers(&c, (0..4).map(|w| req("m0", 7, 2, vec![(w as f32 + 1.0) * 10.0, (w as f32 + 1.0) * 10.0 + 1.0], None)).collect(), |w, a| {
        let v = (w as f32 + 1.0) * 10.0;
        assert_eq!(a[0].1, ArrayBuf::F32(vec![v * 2.0 + 7.0, (v + 1.0) * 2.0 + 7.0]));
    });
    assert!(c.stats().items == 8 && c.stats().batches < 4);
    run_workers(&c, vec![req("a", 1, 1, vec![3.0], None), req("b", 2, 1, vec![5.0], None)], |i, a| {
        assert_eq!(a[0].1, ArrayBuf::F32(vec![if i == 0 { 7.0 } else { 12.0 }]));
    });
    run_workers(&c, vec![req("v", 0, 1, vec![1.0], Some(vec![3])), req("v", 0, 1, vec![2.0], Some(vec![5])), req("v", 0, 1, vec![3.0], Some(vec![2]))], |i, a| {
        let (x, l) = [(1.0f32, 3u32), (2.0, 5), (3.0, 2)][i];
        assert!(a[0].1 == ArrayBuf::F32(vec![x * 2.0]) && a[1].1 == ArrayBuf::F32((0..l).map(|k| x * 10.0 + k as f32).collect()));
    });
    drop(c);
    let seen = srv.join().expect("server");
    assert!(seen.iter().any(|(m, t, _)| m == "a" && *t == 1) && seen.iter().any(|(m, t, _)| m == "b" && *t == 2));

    let (cli2, srv2) = UnixStream::pair().expect("pair");
    let srv_h = spawn_server(srv2);
    let c2 = UdsBatchClient::from_stream(cli2, BatcherConfig { target_batch: 64, max_wait_us: 2_000_000 }).expect("c");
    let (g1, g2) = (c2.register_worker(), c2.register_worker());
    #[allow(clippy::disallowed_methods, reason = "test checks early-flush latency")]
    let t0 = Instant::now();
    let p = c2.submit(req("fast", 0, 1, vec![4.0], None)).expect("submit");
    drop(g2);
    assert!(p.wait().expect("ok").arrays[0].1 == ArrayBuf::F32(vec![8.0]) && t0.elapsed() < Duration::from_secs(1));
    drop((g1, c2));
    let _ = srv_h.join();

    let (cli3, srv3) = UnixStream::pair().expect("pair");
    drop(srv3);
    let dead = UdsBatchClient::from_stream(cli3, BatcherConfig::default()).expect("c");
    assert!(dead.eval(req("m", 0, 1, vec![1.0], None)).is_err() && dead.eval(req("m", 0, 1, vec![1.0], None)).is_err());
}

#[test]
fn local_batch_adapter_matches_model_eval_batch() {
    let (m, a) = (Uniform::new(4, &ROWS_1), LocalBatchAdapter::new(Uniform::new(4, &ROWS_1)));
    let (info, ns) = (m.info(), [0u16, 2, 5]);
    let bufs: Vec<_> = ns.iter().map(|&n| (vec![0i32; ROWS_1.cells()], vec![0u16; ROWS_1.blocks.len()], vec![0i32; ROWS_1.option_cells(n.into())])).collect();
    let xs: Vec<_> = bufs.iter().zip(ns).map(|((c, r, o), n)| Obs { cells: c, rows: r, options: o, n }).collect();
    let (mut rc, mut gc) = (vec![vec![-1i32; info.out_cells()]; 3], vec![vec![-1i32; info.out_cells()]; 3]);
    let (mut ro, mut go): (Vec<_>, Vec<_>) = (rc.iter_mut().map(|c| Out { cells: c }).collect(), gc.iter_mut().map(|c| Out { cells: c }).collect());
    let (mut s1, mut s2) = (Scratch::new(info), Scratch::new(info));
    m.eval_batch(&xs, info.all(), &mut s1, &mut ro).expect("ref");
    a.eval_obs_batch(&xs, info.all(), &mut s2, &mut go).expect("got");
    drop((ro, go));
    assert!(gc == rc && a.eval_obs_batch(&xs[..2], info.all(), &mut s2, &mut []) == Err(EvalError::Batch));
}
