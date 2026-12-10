//! POC (report-only): how often does search revisit a position?
//!
//! Replays the shape of the Commander search sim (`search_sim_cmdr.rs`: roots
//! every `SIM_EVERY` common decisions of the four-seat game, seed 3,
//! `SIM_PER_ROOT` fork-child rollouts per root, the game's policy answering)
//! and takes `gx_core::control::loops::fingerprint` at every common decision a
//! rollout poses, the leaf included. It asserts nothing about the numbers.
//!
//! The sim's pieces are private to `transition::n4`, so this file includes the
//! same source files (unedited) into a module of its own, which gives its
//! driver access to `SimCmdr`'s fields and `cw_*` helpers. The one difference
//! from the sim: its rollout loop is copied here with a hook at each decision.
//!
//! Run: `cargo run -p gx-bench --example revisit_rate --release`. An example, not a
//! test: it asserts nothing, and the included files name `crate::` items its own root
//! declares, which a module of `tests/main.rs` cannot.
//! `REVISIT_IR=fp:K:ROOT` or `REVISIT_IR=roll:K:DEPTH` runs only K fingerprint
//! calls or K hook-free rollouts, for differencing under Callgrind.

gx_alloc::install!(root);

// The included files name these through `crate::`.
use gx_bench::{policy_cost, prog, real, real_cmdr, suite};

#[allow(
    dead_code,
    unused_imports,
    unused_variables,
    clippy::all,
    clippy::pedantic,
    clippy::nursery
)]
mod n4 {
    use gx_state::fork::n4 as fk;
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::n4 as lay;
    use std::collections::HashSet;

    macro_rules! src {
        ($f:literal) => {
            include!(concat!("../src/", $f));
        };
    }
    src!("world.rs");
    src!("benches.rs");
    src!("real_game.rs");
    src!("real_game_answer.rs");
    src!("real_game_fixed.rs");
    src!("search_sim.rs");
    src!("search_sim_cmdr.rs");

    /// One scope's lookup table.
    #[derive(Default)]
    pub struct Scope {
        seen: HashSet<u64>,
        pub look: u64,
        pub hit: u64,
    }

    impl Scope {
        fn touch(&mut self, k: u64) {
            self.look += 1;
            if !self.seen.insert(k) {
                self.hit += 1;
            }
        }
        pub fn clear(&mut self) {
            self.seen.clear();
        }
        pub fn distinct(&self) -> usize {
            self.seen.len()
        }
        pub fn rate(&self) -> f64 {
            100.0 * self.hit as f64 / self.look.max(1) as f64
        }
    }

    /// One key variant's tables. `roll` and `root`/`glob` see every sim;
    /// `root_u`/`glob_u` only the sims whose action is new for its root
    /// (`j < n`: simulation `j` tries action `j mod n`, so with fewer than 16
    /// actions the rest replay an earlier rollout exactly).
    #[derive(Default)]
    pub struct Tabs {
        pub roll: Scope,
        pub root: Scope,
        pub glob: Scope,
        pub root_u: Scope,
        pub glob_u: Scope,
    }

    impl Tabs {
        fn touch(&mut self, k: u64, uniq: bool) {
            self.roll.touch(k);
            self.root.touch(k);
            self.glob.touch(k);
            if uniq {
                self.root_u.touch(k);
                self.glob_u.touch(k);
            }
        }
    }

    /// Both keys: the raw fingerprint and the one with the RNG header zeroed.
    #[derive(Default)]
    pub struct Probe {
        pub raw: Tabs,
        pub mask: Tabs,
        pub nodes: u64,
        pub fp_ns: u128,
        uniq: bool,
    }

    fn fp_both(g: &mut St) -> (u64, u64) {
        let a =
            gx_core::control::loops::fingerprint(&mut *g, &gx_prog::spell::tally::Clamp::MASKED);
        let saved = g.header.rng;
        g.header.rng = saved.map(|_| 0);
        let b =
            gx_core::control::loops::fingerprint(&mut *g, &gx_prog::spell::tally::Clamp::MASKED);
        g.header.rng = saved;
        (a, b)
    }

    impl Probe {
        fn node(&mut self, g: &mut St) {
            let t = std::time::Instant::now();
            let (a, b) = fp_both(g);
            self.fp_ns += t.elapsed().as_nanos();
            self.nodes += 1;
            self.raw.touch(a, self.uniq);
            self.mask.touch(b, self.uniq);
        }
    }

    /// `cw_rollout` with a hook at every common decision (the leaf's too).
    fn rollout<J: Journal>(
        w: &mut CmdrW,
        cmdr: &RealCmdr,
        pols: &mut Pols,
        o: Outcome,
        depth: u32,
        mut hook: Option<&mut Probe>,
    ) -> Result<u32, Error> {
        let mut posed = 0u32;
        let mut o = cw_until_common::<J>(w, cmdr, pols, o, &mut posed)?;
        let mut k = 0u32;
        while k < depth {
            let Outcome::Decision(d) = o else {
                return Ok(posed);
            };
            if let Some(h) = hook.as_deref_mut() {
                h.node(&mut w.g);
            }
            o = cw_answer::<J>(w, cmdr, pols, &d)?;
            posed += 1;
            if cw_common(&d) {
                k += 1;
            }
            o = cw_until_common::<J>(w, cmdr, pols, o, &mut posed)?;
        }
        if let (Outcome::Decision(_), Some(h)) = (&o, hook) {
            h.node(&mut w.g);
        }
        Ok(posed)
    }

    impl SimCmdr {
        pub fn root_n(&self, r: usize) -> u64 {
            self.roots.get(r).map_or(0, |x| u64::from(x.n))
        }

        /// One fork-child simulation, probed (or not when `probe` is None).
        pub fn probe_sim(
            &mut self,
            r: usize,
            j: u64,
            depth: u32,
            probe: Option<&mut Probe>,
        ) -> Result<u32, Error> {
            self.release();
            let x = &self.roots[r];
            let a = (j % u64::from(x.n)) as usize;
            fk::fork(&x.g, &x.d, &mut self.w.g, &mut self.w.d);
            let mut pols = x.pols;
            let (dec, i) = (x.dec, x.order[a]);
            let o = cw_apply::<NoJournal>(&mut self.w, &self.cmdr, &dec, i)?;
            rollout::<NoJournal>(&mut self.w, &self.cmdr, &mut pols, o, depth, probe)
        }

        /// `k` fingerprints of root `r`'s store (Callgrind differencing).
        pub fn fp_loop(&mut self, r: usize, k: u64) -> u64 {
            self.release();
            let x = &self.roots[r];
            fk::fork(&x.g, &x.d, &mut self.w.g, &mut self.w.d);
            let mut acc = 0u64;
            for _ in 0..k {
                acc ^= gx_core::control::loops::fingerprint(
                    &mut *self.w.g,
                    &gx_prog::spell::tally::Clamp::MASKED,
                );
            }
            acc
        }

        pub fn run_depth(&mut self, depth: u32) -> Result<(Probe, u64, u128), Error> {
            let roots = self.roots();
            let mut p = Probe::default();
            let mut posed = 0u64;
            let t = std::time::Instant::now();
            for i in 0..(roots as u64 * SIM_PER_ROOT) {
                let (r, j) = sim_at(i, roots);
                if j == 0 {
                    for t in [&mut p.raw, &mut p.mask] {
                        t.root.clear();
                        t.root_u.clear();
                    }
                }
                for t in [&mut p.raw, &mut p.mask] {
                    t.roll.clear();
                }
                p.uniq = j < self.root_n(r);
                posed += u64::from(self.probe_sim(r, j, depth, Some(&mut p))?);
            }
            Ok((p, posed, t.elapsed().as_nanos()))
        }
    }

    pub fn timed_plain(s: &mut SimCmdr, depth: u32) -> Result<(u64, u128), Error> {
        let roots = s.roots();
        let mut posed = 0u64;
        let t = std::time::Instant::now();
        for i in 0..(roots as u64 * SIM_PER_ROOT) {
            let (r, j) = sim_at(i, roots);
            posed += u64::from(s.probe_sim(r, j, depth, None)?);
        }
        Ok((posed, t.elapsed().as_nanos()))
    }
}

fn row(name: &str, t: &n4::Tabs) {
    let f = |s: &n4::Scope| format!("{:6.2}% ({}/{})", s.rate(), s.hit, s.look);
    println!(
        "| {name} | {} | {} | {} | {} | {} |",
        f(&t.roll),
        f(&t.root),
        f(&t.glob),
        f(&t.root_u),
        f(&t.glob_u)
    );
}

fn main() {
    let Some(mut s) = n4::SimCmdr::new().unwrap_or_else(|e| panic!("{e:?}")) else {
        println!("revisit_rate: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    if let Ok(m) = std::env::var("REVISIT_IR") {
        let mut it = m.split(':');
        let kind = it.next().unwrap_or("");
        let mut num = || it.next().and_then(|v| v.parse::<u64>().ok());
        let k = num().unwrap_or(0);
        let arg = num();
        match kind {
            "fp" => {
                println!("fp {}", s.fp_loop(arg.map_or(0, |r| r as usize), k));
            }
            "roll" => {
                let roots = s.roots();
                let mut posed = 0u64;
                for i in 0..k {
                    let (r, j) = n4::sim_at(i, roots);
                    posed += u64::from(
                        s.probe_sim(r, j, arg.map_or(8, |d| d as u32), None)
                            .unwrap(),
                    );
                }
                println!("roll sims {k} posed {posed}");
            }
            _ => {}
        }
        return;
    }
    let roots = s.roots();
    println!("roots {roots}, sims per root {}", n4::SIM_PER_ROOT);
    for depth in [8u32, 32] {
        let (p, posed, ns) = s.run_depth(depth).unwrap_or_else(|e| panic!("{e:?}"));
        let (posed0, ns0) = n4::timed_plain(&mut s, depth).unwrap_or_else(|e| panic!("{e:?}"));
        println!(
            "\n### depth {depth}: {} sims, {} probed nodes, {posed} posed decisions",
            roots as u64 * n4::SIM_PER_ROOT,
            p.nodes
        );
        println!(
            "| key | within rollout | within root (as run) | global (as run) | within root (new actions only) | global (new actions only) |"
        );
        println!("|---|---|---|---|---|---|");
        row("raw", &p.raw);
        row("rng masked", &p.mask);
        println!(
            "distinct positions: raw {} / masked {} of {} lookups (new-actions-only: {} / {})",
            p.raw.glob.distinct(),
            p.mask.glob.distinct(),
            p.nodes,
            p.raw.glob_u.distinct(),
            p.mask.glob_u.distinct()
        );
        println!(
            "wall: fingerprint x2 per node {:.0} ns; plain rollouts {:.0} ns per posed decision ({posed0} posed, {:.0} ns per probed node)",
            p.fp_ns as f64 / p.nodes.max(1) as f64,
            ns0 as f64 / posed0.max(1) as f64,
            ns0 as f64 / p.nodes.max(1) as f64
        );
        let _ = ns;
    }
}
