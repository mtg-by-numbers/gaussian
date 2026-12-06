//! Canonical parity adapter for `xengine`: translates posed gaussian decisions
//! into `gx_oracle::canon` decisions and emits `gx_oracle::trace` records.

#[path = "canon_adapter_act.rs"]
mod act_enc;
#[path = "canon_arrange.rs"]
mod arrange;
#[path = "canon_combat_division.rs"]
mod combat_division;
#[path = "canon_decisions.rs"]
mod decisions;
#[path = "canon_division.rs"]
mod division;
#[path = "canon_finish.rs"]
mod finish;
#[path = "canon_follow.rs"]
mod follow;
#[path = "canon_follow_script.rs"]
mod follow_script;
#[path = "ls_script.rs"]
mod ls;
#[path = "canon_mana.rs"]
mod mana;
#[path = "canon_mana_follow.rs"]
mod mana_follow;
#[path = "canon_offer.rs"]
mod offer;
#[path = "canon_unless.rs"]
mod unless;

use follow::PayLog;
use follow_script::FollowLog;
pub(crate) use follow_script::PayScript;
pub(crate) use ls::{FOOTER, LEADER_EXTRA, LsLog, STATUS_NAMES, STATUSES, Script};
#[cfg(test)]
pub(crate) use ls::{NO_ROW, OPTIONS};
use mana::{Answered, ManaPlan};

use gx_bench::transition::n4::{Dv, N, St};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, Topic, apply, commander, game, step,
};
use gx_core::legal::{self, class, class_of};
use gx_oracle::canon::{
    CANON_HEURISTIC, CanonCtx, CanonFixed, CanonPolicy, CanonRandom, MAX_SEATS, StartGame, kind,
};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::journal::{Full, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;
use gx_view::ce::part::Program;

use crate::canon_chance::{ChanceLog, r_line};
use crate::canon_state::{
    CountingRng, ProjBuffers, RefTable, SeatDeck, TraceOut, canon_step, snapshot_deal,
};
use crate::canon_view::{
    FactsTable, ViewAtArgs, ViewBuffers, ViewError, overlay_controllers, view_at,
};

/// Which canonical policy a parity game runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanonKind {
    Fixed,
    Random,
    Heuristic,
}

impl CanonKind {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Fixed => "canon-fixed",
            Self::Random => "canon-random",
            Self::Heuristic => CANON_HEURISTIC,
        }
    }
}

enum SeatPolicy {
    Fixed(CanonFixed),
    Random(CanonRandom),
    Heuristic,
}

impl SeatPolicy {
    fn new(kind: CanonKind, seed: u64, seat: u8) -> Self {
        match kind {
            CanonKind::Fixed => {
                let mut p = CanonFixed::new();
                p.reset(seed, seat);
                Self::Fixed(p)
            }
            CanonKind::Random => {
                let mut p = CanonRandom;
                p.reset(seed, seat);
                Self::Random(p)
            }
            CanonKind::Heuristic => Self::Heuristic,
        }
    }

    fn pick(&mut self, options: &[u64], k: u8, purpose: u64, cx: &CanonCtx) -> u16 {
        match self {
            Self::Fixed(p) => p.pick(options, k, purpose, cx),
            Self::Random(p) => p.pick(options, k, purpose, cx),
            Self::Heuristic => 0,
        }
    }
}

/// Output of one canonical game.
pub struct CanonGameOut {
    pub turns: u32,
    pub canon: u32,
    pub native: u32,
    pub elided: u32,
    pub lands: u32,
    pub casts: u32,
    pub attackers: u32,
    pub life: [i32; N],
    pub winner: i8,
    pub stalled: bool,
    pub rolling: u64,
    pub start_line: String,
    pub trace_lines: String,
    /// `M` records written, and those with a part the record could not name
    /// (only `--pay-trace` writes either).
    pub pay: u32,
    pub pay_unknown: u32,
    /// `--pay-follow`: mana windows whose leader set differs from gaussian's
    /// own canonical set (a policy count; design §4.3 step 5).
    pub pay_policy_diff: u32,
    /// XPAY5: mana windows whose leader *offered* a different `(ref, mana
    /// type)` set than this window does (report-only), and the side lines the
    /// driver writes to `<trace>.offer.tsv`.
    pub pay_offer_diff: u32,
    pub offer_lines: String,
    /// `--script`/`--lslog`: the `L` rows of this game and what each status
    /// counted (`ls_script.rs`).
    pub ls_lines: String,
    pub ls_counts: [u32; STATUSES],
}

/// Options for running one canonical game.
pub struct CanonRunCfg<'a> {
    pub game_idx: u32,
    pub seed: u64,
    pub policy: CanonKind,
    pub life: i32,
    pub format: u8,
    pub record_trace: bool,
    pub verbose: bool,
    /// `--pay-trace`: write one `M` record per mana window (design XPAY2a).
    pub pay_trace: bool,
    /// `--pay-follow`: the leader's `M` records, read once and shared by every
    /// game of the run (design XPAY2b).
    pub pay_follow: Option<&'a PayScript>,
    /// `--script`: the leader's `D` records, read once and shared by every game
    /// of the run; the follower submits the leader's answer at each posed
    /// decision (`ls_script.rs`, D13).
    pub ls: Option<&'a Script>,
    /// `--lslog`: write one `L` row per posed decision even with no script, so
    /// a run without one says how much it would have followed.
    pub lslog: bool,
    pub max_turns: u32,
    pub max_decisions: u64,
    pub seats: &'a [SeatDeck<'a>],
    pub facts: Option<&'a FactsTable>,
}

#[derive(Clone, Copy)]
pub(super) struct Cand {
    pub code: u64,
    pub native_idx: u16,
    pub native_code: u32,
}

pub(super) struct CanonSession<'a, P: Program> {
    pub(super) g: &'a mut St,
    pub(super) d: &'a mut Dv,
    pub(super) x: &'a mut Scratch,
    pub(super) book: &'a P,
    pub(super) rng: CountingRng,
    pub(super) policy: CanonKind,
    seats: usize,
    seed: u64,
    pols: Vec<SeatPolicy>,
    pub(super) refs: RefTable,
    start: StartGame,
    facts: Option<&'a FactsTable>,
    mulligans: [u8; MAX_SEATS],
    pub(super) views: ViewBuffers,
    /// Reusable capture behind every `S` record (no per-sync allocation).
    sync_proj: ProjBuffers,
    commanders: [u8; MAX_SEATS],
    k: u32,
    canon: u32,
    native: u32,
    elided: u32,
    lands: u32,
    casts: u32,
    pub(super) attackers: u32,
    stopped: bool,
    stalled: bool,
    chance_noted: bool,
    rng_after_deal: [u8; 32],
    pub(super) used_mana: Vec<u32>,
    mana_plan: ManaPlan,
    /// What the open mana window is paying with, written as an `M` record when
    /// it closes (`--pay-trace`; `canon_follow.rs`).
    pub(super) pay: PayLog,
    /// The identity of the priority decision posed last: what a rolled-back
    /// answer is compared against.
    pub(super) last_answer: Option<Answered>,
    /// The decision whose window fell back to the greedy payment (D-XPAR1).
    pub(super) fallback_answer: Option<Answered>,
    /// The leader's payment script this run follows, and the open window's
    /// state (`--pay-follow`; `canon_mana_follow.rs`).
    pub(super) follow: FollowLog,
    /// The leader's answer script and this game's log (`--script`, `--lslog`;
    /// `ls_script.rs`).
    pub(super) ls: LsLog,
    opts: Vec<u64>,
    /// The candidate list of the decision being posed, reused across calls.
    pub(super) cands: Vec<Cand>,
    /// Scratch `(ref, slot, native index, native code, target)` attacker rows.
    atk_rows: Vec<(u16, u16, u16, u32, gx_core::legal::operand::Ref)>,
    /// The attacks the policy chose, in ascending slot.
    atk_chosen: Vec<(u16, u32)>,
    /// Scratch `(ref, slot, native index, native code, attacker row)` blocker rows.
    blk_rows: Vec<(u16, u16, u16, u32, u32)>,
    /// The blockers already posed in this declaration.
    asked: Vec<u16>,
    /// A divided cast's plan (CR 601.2d): its stack object, then a share per target.
    divide_plan: Vec<u16>,
    /// The combat damage step's division plans (CR 510.1c), one block per
    /// attacker, posed at the step's first amount ask (canon_combat_division.rs).
    combat_plans: Vec<u16>,
    /// Per-source trigger counts over the posed listing.
    src_occ: Vec<(u16, u16)>,
    out: TraceOut,
    kinds: Option<&'a mut crate::Kinds>,
}

/// Runs one game under a canonical policy and returns its summary and trace.
pub fn play_canon<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    cfg: &CanonRunCfg<'_>,
    kinds: Option<&mut crate::Kinds>,
) -> Result<CanonGameOut, String> {
    *g = St::EMPTY;
    *d = Dv::ZERO;
    *x = Scratch::ZERO;
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let mut rng = CountingRng::new(cfg.seed);
    let mut o = start_engine(g, d, x, book, &mut rng, cfg)?;
    let (sg, refs) = snapshot_deal(g, cfg.game_idx, cfg.seed, cfg.seats, cfg.life)?;
    let mut start_line = String::new();
    let _ = sg.write(&mut start_line);
    let fallback_facts = if cfg.policy == CanonKind::Heuristic && cfg.facts.is_none() {
        let decks: Vec<(&str, &[u16])> = cfg
            .seats
            .iter()
            .map(|s| (s.file_name, s.expanded))
            .collect();
        Some(FactsTable::from_decks(&decks, book))
    } else {
        None
    };
    let facts = cfg.facts.or(fallback_facts.as_ref());
    let mut commanders = [0u8; MAX_SEATS];
    for (i, s) in cfg.seats.iter().enumerate() {
        commanders[i] = s.commanders.len() as u8;
    }
    let pols = (0..cfg.seats.len())
        .map(|s| SeatPolicy::new(cfg.policy, cfg.seed, s as u8))
        .collect();
    let mut sess = CanonSession {
        g,
        d,
        x,
        book,
        rng,
        policy: cfg.policy,
        seats: cfg.seats.len(),
        seed: cfg.seed,
        pols,
        refs,
        start: sg,
        facts,
        mulligans: [0; MAX_SEATS],
        views: ViewBuffers::default(),
        sync_proj: ProjBuffers::default(),
        commanders,
        k: 0,
        canon: 0,
        native: 0,
        elided: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        stopped: false,
        stalled: false,
        chance_noted: false,
        rng_after_deal: [0; 32],
        used_mana: Vec::new(),
        mana_plan: ManaPlan::empty(),
        pay: PayLog::new(cfg.pay_trace),
        last_answer: None,
        fallback_answer: None,
        follow: FollowLog::new(
            cfg.pay_follow.is_some(),
            cfg.pay_follow.cloned().unwrap_or_default(),
        ),
        ls: LsLog::new(
            cfg.ls.is_some() || cfg.lslog,
            cfg.ls.cloned().unwrap_or_default(),
        ),
        opts: Vec::new(),
        cands: Vec::new(),
        atk_rows: Vec::new(),
        atk_chosen: Vec::new(),
        blk_rows: Vec::new(),
        asked: Vec::new(),
        divide_plan: Vec::new(),
        combat_plans: Vec::new(),
        src_occ: Vec::new(),
        out: TraceOut::new(cfg.game_idx, cfg.record_trace, cfg.verbose),
        kinds,
    };
    o = sess.keep_all_mulligans(o)?;
    sess.rng.draws = 0;
    sess.out.chance.clear();
    sess.rng_after_deal = EmitStore::regions(sess.g).header.rng;
    sess.emit_sync();
    o = sess.run_loop(o, cfg.max_turns, cfg.max_decisions);
    if !sess.stopped && matches!(o, Outcome::Over) {
        sess.emit_sync();
    }
    Ok(sess.finish(o, start_line))
}

fn start_engine<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    rng: &mut CountingRng,
    cfg: &CanonRunCfg<'_>,
) -> Result<Outcome, String> {
    let decks: Vec<&[u16]> = cfg.seats.iter().map(|s| s.main).collect();
    let cmds: Vec<&[u16]> = cfg.seats.iter().map(|s| s.commanders).collect();
    let has_cmd = cfg.seats.len() > 2 || cmds.iter().any(|c| !c.is_empty());
    {
        let mut env = Env::new(rng, book, x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(g, d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: cfg.life as u32,
            format: cfg.format,
        };
        let opts = game::Options { autopay: false };
        let res = if has_cmd {
            commander::start_with(&mut cx, &setup, &cmds, opts)
        } else {
            game::start_with(&mut cx, &setup, opts)
        };
        res.map_err(|e| format!("start: {e:?}"))?;
    }
    let mut env = Env::new(rng, book, x);
    step::<NoJournal, (), St, CountingRng>(g, d, &mut (), &mut env)
        .map_err(|e| format!("first step: {e:?}"))
}

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn stop_with(&mut self, class: ExceptionClass, detail: &str) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        if class == ExceptionClass::Stall {
            self.stalled = true;
        }
        self.out.exception(self.k, class, detail);
    }

    pub(super) fn list_codes(&mut self, d: &Decision, out: &mut [u32; 1024]) -> usize {
        if let Some(codes) = legal::posed(&*self.x, &*self.g, d)
            && let Some(dst) = out.get_mut(..codes.len())
        {
            dst.copy_from_slice(codes);
            return codes.len();
        }
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let n = usize::from(d.count).min(out.len());
        let mut sink = legal::Sink::all(&mut out[..n]);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        n
    }

    pub(super) fn apply_native(&mut self, d: &Decision, idx: u16) -> Result<Outcome, StepError> {
        if let Some(k) = self.kinds.as_deref_mut() {
            k.record(d, idx);
        }
        self.native += 1;
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        apply::<Full, ChanceLog, St, CountingRng>(
            self.g,
            self.d,
            &mut self.out.chance,
            &mut env,
            d.tag,
            idx,
        )
    }

    fn keep_all_mulligans(&mut self, mut o: Outcome) -> Result<Outcome, String> {
        while let Outcome::Decision(d) = o {
            if d.kind != DecisionKind::Mulligan {
                break;
            }
            let mut buf = [0u32; 1024];
            let n = self.list_codes(&d, &mut buf);
            let idx = buf[..n]
                .iter()
                .position(|&c| class_of(c) == class::KEEP)
                .unwrap_or(0) as u16;
            o = self
                .apply_native(&d, idx)
                .map_err(|e| format!("keep mulligan: {e:?}"))?;
        }
        Ok(o)
    }

    /// Writes the shuffles since the last call as `R` records and excludes
    /// the game on any random result they do not explain: a non-shuffle
    /// `Chance` row, or a draw from the chance source that no shuffle row
    /// accounts for (CR 701.24a: a shuffle's order is shared, the rest is not).
    fn check_chance(&mut self) {
        // A shuffle staged under an open mark may still roll back.
        if self.out.chance.share && EmitStore::regions(self.g).mb.open_marks() == 0 {
            for rec in self.out.chance.take_shuffles() {
                let line = r_line(self.out.game_idx, self.k, &rec);
                self.out.pay_line(&line);
            }
        }
        if self.chance_noted {
            return;
        }
        let cur_rng = EmitStore::regions(self.g).header.rng;
        let why = if !self.out.chance.share {
            // Shuffles are not shared: any random result excludes the game.
            (self.rng.draws > 0 || cur_rng != self.rng_after_deal).then_some("shuffles not shared")
        } else if self.out.chance.chances() > 0 {
            Some("non-shuffle random result")
        } else if self.rng.draws > self.out.chance.shuffles() {
            Some("random draw not explained by a shuffle")
        } else if self.out.chance.shuffles() == 0 && cur_rng != self.rng_after_deal {
            Some("random state moved with no shuffle")
        } else {
            None
        };
        if let Some(why) = why {
            self.chance_noted = true;
            let msg = format!(
                "random result after the deal ({why}; draws={}, shuffles={})",
                self.rng.draws,
                self.out.chance.shuffles()
            );
            self.out.exception(self.k, ExceptionClass::Chance, &msg);
        }
    }

    /// Emits one `S` record: the store's canonical projection with every
    /// battlefield entry's controller replaced by its layer-2 `chars`
    /// controller (CR 613.1b), the same overlay the bot view applies. Returns
    /// the projection's hash, 0 when the overlay failed.
    fn emit_sync(&mut self) -> u64 {
        let mut proj = std::mem::take(&mut self.sync_proj);
        proj.capture(self.g, &mut self.refs, self.seats, None);
        let res = overlay_controllers(self.g, self.d, self.x, self.book, &mut proj);
        self.sync_proj = proj;
        match res {
            Ok(()) => self.out.sync_from(self.k, &self.sync_proj),
            Err(err) => {
                self.stop_view_err(err);
                0
            }
        }
    }

    fn canon_ctx(&mut self, seat: u8) -> CanonCtx {
        let r = EmitStore::regions(self.g);
        let left = r.header.seat_fields[4];
        let mut live = 0u8;
        for s in 0..self.seats {
            if left & (1 << s) == 0 {
                live |= 1 << s;
            }
        }
        CanonCtx {
            seed: self.seed,
            seat,
            k: self.k,
            turn: r.turn_plan.turn_no.min(u32::from(u16::MAX)) as u16,
            step: canon_step(r.turn_plan.cursor),
            active: r.header.seat_fields[2],
            stack_empty: zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).is_empty(),
            live,
            commanders: self.commanders,
        }
    }

    pub(super) fn owner_of(&mut self, slot: u16) -> Option<u8> {
        EmitStore::regions(self.g)
            .slots
            .get(usize::from(slot))
            .map(|s| s.owner())
    }

    pub(super) fn stop_view_err(&mut self, err: ViewError) {
        match err {
            ViewError::Unencodable(detail) => self.stop_with(ExceptionClass::Unencodable, detail),
            ViewError::Derive => self.stop_with(ExceptionClass::Stall, "chars derive"),
        }
    }

    pub(super) fn capture_base_view(&mut self, seat: u8, opts: &[u64]) -> Result<(), ViewError> {
        let Some(facts) = self.facts else {
            return Err(ViewError::Unencodable("facts"));
        };
        let args = ViewAtArgs {
            start: &self.start,
            facts,
            n_seats: self.seats,
            seat,
            mulligans: self.mulligans[usize::from(seat)],
            opts,
        };
        view_at(
            self.g,
            self.d,
            self.x,
            self.book,
            &mut self.refs,
            &args,
            &mut self.views,
        )
    }

    /// Poses the candidates the caller just encoded into `self.cands`; the
    /// list keeps its capacity for the next decision.
    pub(super) fn pose_canon(&mut self, seat: u8, dec_kind: u8, purpose: u64) -> Option<Cand> {
        let mut cands = std::mem::take(&mut self.cands);
        let res = self.pose_cands(seat, dec_kind, purpose, &mut cands);
        self.cands = cands;
        res
    }

    fn pose_cands(
        &mut self,
        seat: u8,
        dec_kind: u8,
        purpose: u64,
        cands: &mut [Cand],
    ) -> Option<Cand> {
        if self.stopped {
            return None;
        }
        if cands.is_empty() {
            self.stop_with(
                ExceptionClass::Unencodable,
                "decision has no canonical options",
            );
            return None;
        }
        cands.sort_unstable_by_key(|c| c.code);
        if let Some(w) = cands.windows(2).find(|w| w[0].code == w[1].code) {
            let msg = format!("duplicate canonical action {:016x}", w[0].code);
            self.stop_with(ExceptionClass::Unencodable, &msg);
            return None;
        }
        if cands.len() == 1 {
            self.elided += 1;
            return Some(cands[0]);
        }
        let mut opts = std::mem::take(&mut self.opts);
        opts.clear();
        opts.extend(cands.iter().map(|c| c.code));
        let res = self.pose_canon_opts(seat, dec_kind, purpose, cands, &opts);
        self.opts = opts;
        res
    }

    fn pose_canon_opts(
        &mut self,
        seat: u8,
        dec_kind: u8,
        purpose: u64,
        cands: &[Cand],
        opts: &[u64],
    ) -> Option<Cand> {
        let (chosen, view_hash) = if self.policy == CanonKind::Heuristic {
            let in_decl = dec_kind == kind::ATTACK || dec_kind == kind::BLOCK;
            if !in_decl || !self.views.decl_cached {
                if !in_decl {
                    self.views.declared.clear();
                }
                if let Err(err) = self.capture_base_view(seat, opts) {
                    self.stop_view_err(err);
                    return None;
                }
                if in_decl {
                    self.views.decl_cached = true;
                }
            }
            if self.out.record_trace {
                let (ch, vh) =
                    self.views
                        .pick_and_hash(opts, dec_kind, purpose, self.seed, self.out.verbose);
                (ch, Some(vh))
            } else {
                let ch = self.views.pick(opts, dec_kind, purpose, self.seed);
                (ch, None)
            }
        } else {
            let cx = self.canon_ctx(seat);
            let ch = self.pols[usize::from(seat)].pick(opts, dec_kind, purpose, &cx);
            (ch, None)
        };
        if usize::from(chosen) >= cands.len() {
            let msg = format!("policy chose {chosen} of {}", cands.len());
            self.stop_with(ExceptionClass::Error, &msg);
            return None;
        }
        if dec_kind == kind::PRIORITY {
            let state = if self.policy == CanonKind::Heuristic
                && self.views.proj.priority == EmitStore::regions(self.g).header.seat_fields[3]
            {
                self.out.sync_from(self.k, &self.views.proj)
            } else {
                self.emit_sync()
            };
            let answer = Answered {
                seat,
                opts: gx_oracle::canon::options_hash(opts),
                state,
            };
            // D-XPAR1: the answer's mana window fell back to the greedy payment
            // and the engine then rolled it back (CR 601.2h, 732.1), which
            // restores the state and poses this identical decision again.
            // Answering it again repeats the rollback to the decision cap, so
            // stop the game once.
            let reposed = state != 0 && self.fallback_answer.take() == Some(answer);
            self.last_answer = Some(answer);
            if reposed {
                self.stop_with(ExceptionClass::Unencodable, "mana plan unpayable");
                return None;
            }
        }
        if let Some(vh) = view_hash {
            self.out.bot_view(self.k, vh, &self.views.bytes);
        }
        // D13: with `--script` the leader's answer replaces the policy's at
        // this posed decision (`ls_script.rs`); without one the policy's own
        // answer is submitted unchanged, so every existing trace is identical.
        let chosen = if self.ls.on() {
            self.ls
                .answer(self.out.game_idx, self.k, dec_kind, purpose, opts, chosen)
        } else {
            chosen
        };
        self.out
            .decision(self.k, seat, dec_kind, purpose, opts, chosen);
        self.k += 1;
        self.canon += 1;
        Some(cands[usize::from(chosen)])
    }

    fn run_loop(&mut self, mut o: Outcome, max_turns: u32, max_decisions: u64) -> Outcome {
        loop {
            if self.stopped {
                return o;
            }
            self.check_chance();
            let d = match o {
                Outcome::Decision(d) => d,
                Outcome::Over => return o,
                Outcome::Halt(k) => {
                    self.stop_with(ExceptionClass::Stall, &format!("halt at {k:?} frame"));
                    return o;
                }
            };
            if EmitStore::regions(self.g).turn_plan.turn_no >= max_turns {
                self.stop_with(ExceptionClass::Stall, "turns");
                return o;
            }
            if u64::from(self.native) >= max_decisions {
                self.stop_with(ExceptionClass::Stall, "decisions");
                return o;
            }
            self.refs.sync_created(self.g);
            if d.topic != Topic::Mana {
                // XPAY2a: the payment window is over (its cost is paid and
                // the frame has moved on), so its `M` record closes with the
                // pool this payment left.
                self.pay_close();
                // XPAY2b: the follower's window is over too, and whatever it
                // still deferred was checked when the window closed.
                self.follow_left();
                self.used_mana.clear();
                self.mana_plan.clear();
            }
            o = match self.handle_decision(d) {
                Ok(next) => next,
                Err(e) => {
                    self.stop_with(ExceptionClass::Stall, &format!("apply: {e:?}"));
                    return o;
                }
            };
        }
    }

    fn handle_decision(&mut self, d: Decision) -> Result<Outcome, StepError> {
        if d.kind != DecisionKind::Choose {
            // a damage step's amount asks come back to back: its plans end here
            self.combat_plans.clear();
        }
        match d.kind {
            DecisionKind::Priority => self.handle_priority(d),
            DecisionKind::DeclareAttackers => self.handle_attackers(d),
            DecisionKind::DeclareBlockers => self.handle_blockers(d),
            DecisionKind::TriggerOrder => self.handle_trigger_order(d),
            DecisionKind::Mulligan => self.handle_mulligan(d),
            DecisionKind::Choose if d.topic == Topic::Mana => self.handle_mana_window(d),
            DecisionKind::Choose if d.topic == Topic::Library => self.handle_library(d),
            DecisionKind::Choose if self.is_divide_ask(&d) => self.handle_divide(d),
            DecisionKind::Choose if self.is_combat_divide_ask(&d) => self.handle_combat_divide(d),
            DecisionKind::Choose if self.is_unless_ask(&d) => self.handle_unless(d),
            DecisionKind::Choose => self.handle_choose(d),
        }
    }
}

#[cfg(test)]
#[path = "canon_departure_tests.rs"]
mod departure_tests;

#[cfg(test)]
#[path = "canon_arrange_tests.rs"]
mod arrange_tests;
