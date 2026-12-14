//! Framework-agnostic async coalescing batcher over binary-framed Unix sockets.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
#[cfg(unix)]
use std::{os::unix::net::UnixStream, path::Path};

use super::frame::{ArrayBuf, FrameMeta, read_frame, write_frame};

type Arrays = Vec<(String, ArrayBuf)>;
type ReplyTx = mpsc::SyncSender<io::Result<BatchReply>>;
type Job = (BatchRequest, ReplyTx);

/// Coalescing thresholds for the background UDS batcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BatcherConfig {
    pub target_batch: usize,
    pub max_wait_us: u64,
}
impl Default for BatcherConfig {
    fn default() -> Self {
        Self {
            target_batch: 32,
            max_wait_us: 250,
        }
    }
}
/// Snapshot of coalescing counters from the batcher thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BatcherStats {
    pub batches: u64,
    pub items: u64,
    pub max_batch: usize,
}
/// One caller submission of `items` observations with named typed arrays.
#[derive(Clone, Debug, PartialEq)]
pub struct BatchRequest {
    pub model: String,
    pub tag: u64,
    pub items: usize,
    pub arrays: Arrays,
}
/// Sliced arrays returned by the server for one [`BatchRequest`].
#[derive(Clone, Debug, PartialEq)]
pub struct BatchReply {
    pub arrays: Arrays,
}
/// Handle to an in-flight asynchronous submission.
pub struct PendingEval(mpsc::Receiver<io::Result<BatchReply>>);
impl PendingEval {
    pub fn wait(self) -> io::Result<BatchReply> {
        self.0
            .recv()
            .map_err(|_| err(ErrorKind::BrokenPipe, "closed"))?
    }
}
/// RAII guard tracking a live worker so the batcher flushes early when workers finish.
pub struct WorkerGuard(Arc<Shared>, mpsc::Sender<Msg>);
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, Ordering::AcqRel);
        let _ = self.1.send(Msg::Wake);
    }
}

enum Msg {
    Job(Job),
    Wake,
    Shutdown,
}
#[derive(Default)]
struct Shared {
    active: AtomicUsize,
    batches: AtomicU64,
    items: AtomicU64,
    max_batch: AtomicUsize,
}
struct Inner(
    Mutex<mpsc::Sender<Msg>>,
    Option<JoinHandle<()>>,
    Arc<Shared>,
);
impl Drop for Inner {
    fn drop(&mut self) {
        let _ = lock(&self.0).send(Msg::Shutdown);
        if let Some(h) = self.1.take() {
            let _ = h.join();
        }
    }
}

/// Cloneable async coalescing batch client backed by a single Unix domain socket.
#[cfg(unix)]
#[derive(Clone)]
pub struct UdsBatchClient(Arc<Inner>);
#[cfg(unix)]
impl UdsBatchClient {
    pub fn connect(path: &Path, cfg: BatcherConfig) -> io::Result<Self> {
        Self::from_stream(UnixStream::connect(path)?, cfg)
    }
    pub fn from_stream(stream: UnixStream, cfg: BatcherConfig) -> io::Result<Self> {
        let ((tx, rx), shared) = (mpsc::channel(), Arc::new(Shared::default()));
        let w = Batcher(stream, rx, cfg, Arc::clone(&shared));
        let h = thread::spawn(move || w.run());
        Ok(Self(Arc::new(Inner(Mutex::new(tx), Some(h), shared))))
    }
    pub fn register_worker(&self) -> WorkerGuard {
        self.0.2.active.fetch_add(1, Ordering::AcqRel);
        WorkerGuard(Arc::clone(&self.0.2), lock(&self.0.0).clone())
    }
    pub fn submit(&self, req: BatchRequest) -> io::Result<PendingEval> {
        let (reply, rx) = mpsc::sync_channel(1);
        if req.items == 0 && !req.arrays.is_empty() {
            return Err(err(ErrorKind::InvalidInput, "items == 0"));
        }
        if req.items == 0 {
            let _ = reply.send(Ok(BatchReply { arrays: Vec::new() }));
        } else {
            let s = lock(&self.0.0).send(Msg::Job((req, reply)));
            s.map_err(|_| err(ErrorKind::BrokenPipe, "closed"))?;
        }
        Ok(PendingEval(rx))
    }
    pub fn eval(&self, req: BatchRequest) -> io::Result<BatchReply> {
        self.submit(req)?.wait()
    }
    pub fn stats(&self) -> BatcherStats {
        let s = &self.0.2;
        let (batches, items) = (
            s.batches.load(Ordering::Relaxed),
            s.items.load(Ordering::Relaxed),
        );
        let max_batch = s.max_batch.load(Ordering::Relaxed);
        BatcherStats {
            batches,
            items,
            max_batch,
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn err(k: ErrorKind, m: &str) -> io::Error {
    io::Error::new(k, m)
}
#[allow(
    clippy::disallowed_methods,
    reason = "UDS batcher coalesce deadline is real-time I/O"
)]
fn now() -> Instant {
    Instant::now()
}

#[cfg(unix)]
struct Batcher(UnixStream, mpsc::Receiver<Msg>, BatcherConfig, Arc<Shared>);
#[cfg(unix)]
impl Batcher {
    fn run(mut self) {
        let mut jobs = Vec::with_capacity(16);
        loop {
            jobs.clear();
            let closed = self.collect(&mut jobs);
            if jobs.is_empty() || self.dispatch(&mut jobs).is_err() || closed {
                break;
            }
        }
    }
    fn collect(&mut self, jobs: &mut Vec<Job>) -> bool {
        use mpsc::RecvTimeoutError as Rt;
        let (cap, mut n, mut dl): (_, _, Option<Instant>) =
            (self.2.target_batch.saturating_mul(2).max(64), 0, None);
        while n < cap {
            let r = match dl {
                None => self.1.recv().map_err(|_| Rt::Disconnected),
                Some(d) => {
                    let (t, w) = (self.2.target_batch, self.3.active.load(Ordering::Acquire));
                    let full = (t > 0 && n >= t) || (w > 0 && jobs.len() >= w);
                    let rem = if full {
                        Duration::ZERO
                    } else {
                        d.saturating_duration_since(now())
                    };
                    self.1.recv_timeout(rem)
                }
            };
            match r {
                Ok(Msg::Job(j)) => {
                    dl.get_or_insert_with(|| now() + Duration::from_micros(self.2.max_wait_us));
                    n += j.0.items;
                    jobs.push(j);
                }
                Ok(Msg::Wake) => {}
                Ok(Msg::Shutdown) | Err(Rt::Disconnected) => return true,
                Err(Rt::Timeout) => return false,
            }
        }
        false
    }
    fn dispatch(&mut self, jobs: &mut Vec<Job>) -> io::Result<()> {
        let mut groups: BTreeMap<_, Vec<Job>> = BTreeMap::new();
        for j in jobs.drain(..) {
            let k = (j.0.model.clone(), j.0.tag);
            groups.entry(k).or_default().push(j);
        }
        let mut fatal: Option<io::Error> = None;
        for ((m, t), g) in groups {
            match &fatal {
                Some(e) => g.iter().for_each(|(_, tx)| send_err(tx, e)),
                None => fatal = self.send_group(&m, t, g).err(),
            }
        }
        fatal.map_or(Ok(()), Err)
    }
    fn send_group(&mut self, model: &str, tag: u64, group: Vec<Job>) -> io::Result<()> {
        let (valid, merged, total) = coalesce(group);
        let meta = FrameMeta {
            op: "eval".into(),
            model: model.into(),
            tag,
            batch_size: total,
        };
        let sl: Vec<_> = merged
            .iter()
            .map(|(n, b)| (n.as_str(), b.as_slice()))
            .collect();
        let (rm, ra) = write_frame(&mut self.0, &meta, &sl)
            .and_then(|()| read_frame(&mut self.0))
            .inspect_err(|e| valid.iter().for_each(|(_, tx)| send_err(tx, e)))?;
        let res = match rm.op.as_str() {
            "error" => Err(io::Error::other(rm.model)),
            _ => slice_all(&valid, total, &merged, &ra),
        };
        match res {
            Ok(reps) => {
                self.3.batches.fetch_add(1, Ordering::Relaxed);
                self.3.items.fetch_add(total as u64, Ordering::Relaxed);
                self.3.max_batch.fetch_max(total, Ordering::Relaxed);
                for ((_, tx), r) in valid.into_iter().zip(reps) {
                    let _ = tx.send(Ok(r));
                }
            }
            Err(e) => valid.iter().for_each(|(_, tx)| send_err(tx, &e)),
        }
        Ok(())
    }
}

fn coalesce(group: Vec<Job>) -> (Vec<(usize, ReplyTx)>, Arrays, usize) {
    let mut it = group.into_iter();
    let Some((first, tx)) = it.next() else {
        return (Vec::new(), Vec::new(), 0);
    };
    let (mut m, mut total, mut valid) = (first.arrays, first.items, vec![(first.items, tx)]);
    for (req, tx) in it {
        let same_len = m.len() == req.arrays.len();
        let ok = same_len
            && m.iter()
                .zip(&req.arrays)
                .all(|(a, b)| a.0 == b.0 && a.1.dtype() == b.1.dtype());
        if !ok {
            let _ = tx.send(Err(err(ErrorKind::InvalidInput, "schema mismatch")));
            continue;
        }
        m.iter_mut().zip(&req.arrays).for_each(|((_, d), (_, s))| {
            let _ = d.extend_from(s);
        });
        total += req.items;
        valid.push((req.items, tx));
    }
    (valid, m, total)
}

fn slice_all(
    jobs: &[(usize, ReplyTx)],
    total: usize,
    req: &Arrays,
    resp: &Arrays,
) -> io::Result<Vec<BatchReply>> {
    let sum = |v: &[u32]| v.iter().map(|&n| n as usize).sum::<usize>();
    let mut out = vec![BatchReply { arrays: Vec::new() }; jobs.len()];
    let item_lens = resp.iter().chain(req).find_map(|(k, b)| match b {
        ArrayBuf::U32(v)
            if v.len() == total && matches!(k.as_str(), "item_lens" | "item_counts") =>
        {
            Some((v.as_slice(), sum(v)))
        }
        _ => None,
    });
    for (name, buf) in resp {
        let is_len = matches!(name.as_str(), "item_lens" | "item_counts");
        let lens = item_lens
            .filter(|&(_, s)| !is_len && s == buf.len())
            .map(|(v, _)| v);
        if lens.is_none() && !buf.len().is_multiple_of(total) {
            return Err(err(ErrorKind::InvalidData, "unaligned"));
        }
        let (mut ep, mut ip) = (0usize, 0usize);
        for (i, &(items, _)) in jobs.iter().enumerate() {
            let take = lens.map_or((buf.len() / total) * items, |v| sum(&v[ip..ip + items]));
            out[i].arrays.push((name.clone(), buf.slice(ep, take)?));
            ep += take;
            ip += items;
        }
    }
    Ok(out)
}

fn send_err(tx: &ReplyTx, e: &io::Error) {
    let _ = tx.send(Err(err(e.kind(), &e.to_string())));
}
