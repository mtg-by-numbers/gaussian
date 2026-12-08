//! `xengine`'s measurement hooks (#3441, B3): the engine-only frame and the
//! copy, fork and undo ops, the same three wrappers and the same `--ops` rule
//! as the third-party driver's (`tools/xengine/third-party/xe_ops.rs`).
//!
//! - [`xe_engine_step`] wraps every call that moves the engine: the start, the
//!   first step and each `apply` of the game. Callgrind's
//!   `--toggle-collect='*xe_engine_step*'` counts the engine and nothing of
//!   the driver; DHAT's allocation stacks are split the same way
//!   (`tools/xengine/parity/matched.py dhat`).
//! - `--ops 25,50,75` stops each canonical game at the first priority decision
//!   posed once that share of its canonical decisions is made (the count read
//!   from a first, unmeasured play of the same game) and runs each op
//!   `--ops-reps` times (default 1000) on buffers of its own, never on the game:
//!   `xe_op_copy` a whole copy of the store and `derived`, `xe_op_fork` the
//!   live-bytes fork (`gx_state::fork`), and `xe_op_undo` one rollback to a mark
//!   opened before a pass was applied, with the step that poses the decision
//!   again (a rolled-back decision's tag is stale). The game then goes on as it
//!   would have, so its trace is unchanged. The run's ops live in a
//!   thread-local, so no session or config record grows a field.
//!
//! Time is CPU time (`/proc/self/schedstat`, as the run's `cpu_s`), read
//! around each op's loop: copy and fork per op, undo with the pass applied
//! before it. Callgrind's toggle on each op is the per-op count.

use std::cell::RefCell;
use std::hint::black_box;

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_state::event::{Event, open_mark, rollback};
use gx_state::fork::n4 as fk;
use gx_state::journal::{MarkHandle, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;

use crate::run_io::cpu_ns;

/// Runs one call into the engine; the name is what Callgrind's toggle and the
/// DHAT split look for.
#[inline(never)]
pub(crate) fn xe_engine_step<R>(f: impl FnOnce() -> R) -> R {
    f()
}

#[inline(never)]
fn xe_op_copy(g: &St, d: &Dv, g2: &mut St, d2: &mut Dv) {
    *g2 = *black_box(g);
    *d2 = *black_box(d);
}

#[inline(never)]
fn xe_op_fork(g: &St, d: &Dv, g2: &mut St, d2: &mut Dv) {
    fk::fork(black_box(g), black_box(d), g2, d2);
}

/// Rolls back to `h` and poses the decision again; the new decision.
#[inline(never)]
fn xe_op_undo<P: Program>(
    w: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    h: MarkHandle,
) -> Result<Outcome, String> {
    let (g, d, x) = w;
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(g, d, &mut (), h, &mut keeps, &[])
        .map_err(|e| format!("ops: rollback: {e:?}"))?;
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, x);
    step::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env)
        .map_err(|e| format!("ops: re-pose: {e:?}"))
}

/// The run's ops: settings, this game's remaining stops, buffers, and per op
/// (copy, fork, undo) how many ran and their CPU nanoseconds.
struct Ops {
    at: Vec<u32>,
    reps: u32,
    stops: Vec<u32>,
    n: [u64; 3],
    ns: [u64; 3],
    g2: Box<St>,
    d2: Box<Dv>,
    x2: Box<Scratch>,
}

thread_local! {
    static OPS: RefCell<Option<Ops>> = const { RefCell::new(None) };
}

/// `--ops 25,50,75`: each a share of the game's canonical decisions, 0 to 100.
pub(crate) fn install(s: &str, reps: u32) -> Result<(), String> {
    let at = s
        .split(',')
        .map(|p| {
            p.trim()
                .parse::<u32>()
                .ok()
                .filter(|&v| v <= 100)
                .ok_or(format!("--ops {s}: percentages 0-100, comma-separated"))
        })
        .collect::<Result<Vec<u32>, String>>()?;
    let o = Ops {
        at,
        reps,
        stops: Vec::new(),
        n: [0; 3],
        ns: [0; 3],
        g2: Box::new(St::EMPTY),
        d2: Box::new(Dv::ZERO),
        x2: Box::new(Scratch::ZERO),
    };
    OPS.with(|c| *c.borrow_mut() = Some(o));
    Ok(())
}

/// Whether `--ops` is on.
pub(crate) fn installed() -> bool {
    OPS.with(|c| c.borrow().is_some())
}

/// The next game's stops for a game of `total` canonical decisions; `None`
/// clears them (the unmeasured first play).
pub(crate) fn set_stops(total: Option<u32>) {
    OPS.with(|c| {
        if let Some(o) = c.borrow_mut().as_mut() {
            o.stops = total.map_or_else(Vec::new, |t| {
                let mut v: Vec<u32> =
                    o.at.iter()
                        .map(|&p| (u64::from(t) * u64::from(p) / 100) as u32)
                        .collect();
                v.sort_unstable();
                v
            });
        }
    });
}

/// Runs the ops due at priority decision `dec`, posed after `k` canonical
/// decisions; the game's own buffers are only read.
pub(crate) fn at_decision<P: Program>(
    k: u32,
    dec: &Decision,
    w: (&St, &Dv, &Scratch),
    book: &P,
) -> Result<(), String> {
    OPS.with(|c| {
        let mut cell = c.borrow_mut();
        let Some(o) = cell.as_mut() else {
            return Ok(());
        };
        while o.stops.first().is_some_and(|&t| k >= t) {
            o.stops.remove(0);
            o.run(dec, w, book)?;
        }
        Ok(())
    })
}

/// The report JSON's `ops` field; empty without `--ops`.
pub(crate) fn json() -> String {
    OPS.with(|c| {
        c.borrow().as_ref().map_or_else(String::new, |o| {
            let names = ["copy", "fork", "undo"];
            let parts: Vec<String> = (0..3)
                .map(|i| {
                    format!(
                        "\"{}\":{{\"n\":{},\"cpu_ns\":{}}}",
                        names[i], o.n[i], o.ns[i]
                    )
                })
                .collect();
            format!(",\"ops\":{{{}}}", parts.join(","))
        })
    })
}

fn since(t: Option<u64>) -> u64 {
    match (t, cpu_ns()) {
        (Some(a), Some(b)) => b.saturating_sub(a),
        _ => 0,
    }
}

impl Ops {
    fn run<P: Program>(
        &mut self,
        dec: &Decision,
        w: (&St, &Dv, &Scratch),
        book: &P,
    ) -> Result<(), String> {
        let (g, d, x) = w;
        let t = cpu_ns();
        for _ in 0..self.reps {
            xe_op_copy(g, d, &mut self.g2, &mut self.d2);
        }
        self.ns[0] += since(t);
        let t = cpu_ns();
        for _ in 0..self.reps {
            xe_op_fork(g, d, &mut self.g2, &mut self.d2);
        }
        self.ns[1] += since(t);
        fk::fork(g, d, &mut self.g2, &mut self.d2);
        *self.x2 = *x;
        let pass = self.pass_index(dec, book)?;
        let mut tag = dec.tag;
        let t = cpu_ns();
        for _ in 0..self.reps {
            let h = open_mark::<Undo, (), St>(&mut *self.g2, &())
                .map_err(|e| format!("ops: mark: {e:?}"))?;
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, book, &mut *self.x2);
            apply::<Undo, (), St, StoreRng>(
                &mut self.g2,
                &mut self.d2,
                &mut (),
                &mut env,
                tag,
                pass,
            )
            .map_err(|e| format!("ops: pass: {e:?}"))?;
            let o = xe_op_undo((&mut self.g2, &mut self.d2, &mut self.x2), book, h)?;
            let Outcome::Decision(again) = o else {
                return Err("ops: the rolled-back game poses no decision".into());
            };
            tag = again.tag;
        }
        self.ns[2] += since(t);
        for n in self.n.iter_mut() {
            *n += u64::from(self.reps);
        }
        Ok(())
    }

    /// Where the pass is in the decision's legal list (`canon_adapter`'s
    /// `list_codes`: the posed list, else one enumeration).
    fn pass_index<P: Program>(&mut self, dec: &Decision, book: &P) -> Result<u16, String> {
        let mut buf = [0u32; 1024];
        let n = match legal::posed(&*self.x2, &*self.g2, dec) {
            Some(c) if c.len() <= buf.len() => {
                buf[..c.len()].copy_from_slice(c);
                c.len()
            }
            _ => {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, book, &mut *self.x2);
                let mut log = ();
                let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                    &mut self.g2,
                    &mut self.d2,
                    &mut log,
                    &mut env,
                );
                let f = cx.frame(dec.frame).ok_or("ops: no posing frame")?;
                let n = usize::from(dec.count).min(buf.len());
                let mut sink = legal::Sink::all(&mut buf[..n]);
                legal::enumerate(&mut cx, f, dec.kind, &mut sink);
                n
            }
        };
        buf[..n]
            .iter()
            .position(|&c| class_of(c) == class::PASS)
            .map(|i| i as u16)
            .ok_or_else(|| "ops: the priority decision lists no pass".into())
    }
}
