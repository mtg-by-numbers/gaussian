//! `gx-search::eval::net`: a net's heads as evaluator signals (N1): the net a
//! seat names (`[seat.eval] net = PATH`), loaded once, and the read of its
//! heads at a leaf through the searching seat's view.
//!
//! Design: [the net contract](../../../../docs/search-bot.md#nets-the-model-contract)
//! ("The rules a model keeps inside a search"); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map); the keys in
//! [runs/README.md](../../../../runs/README.md#search-settings).
//!
//! A [`Net`] is a loaded `gxnet/2` file, shared read-only by every evaluator
//! a seat resolves: `gx_infer::load` against the built-in encoders and the
//! built-in architectures with `mlp/1` at the process's [`Level`] (`GX_SIMD`
//! caps it), refused by name, and refused when it is not exact (a search's
//! rows are compared and replayed). A net is loaded once a process for each
//! file digest and level and kept for the process ([`LOADED`]), so a `Net`
//! is a `Copy` handle and a seat's settings stay `Copy`. A [`Read`] is one
//! evaluator's: the net, its scratch and its buffers, sized once, and where
//! each net slot's head sits in the output. At a leaf it encodes the
//! searching seat's [`SeatView`] with the net's own encoder (the encoder the
//! file pins, by name and schema hash, at load), runs the asked heads, and
//! writes each bound per-seat head into its slot, by relative seat (the
//! encoder's seat row `r` is [`SeatView::rel`]'s seat `r`). No allocation at a
//! leaf; a view that does not encode, or a head the model refuses, reads 0
//! for every seat, so it favours none.
//!
//! Only per-seat heads are signals. The policy head is the tree's prior (N2,
//! `prior = "net"`): the same [`Read`], with the deciding seat's view and its
//! legal list encoded as option rows (`Pending` with the program's name
//! shortlist, as the training record writes them), and `Heads` naming
//! `policy`. Option row `i` is code `i` of the legal list, and a tree
//! candidate plays code `Cand::code` first, so a candidate's logit is its
//! code's row; the candidates' distinct codes go through `softmax_q16` at
//! [`LOGIT_SHIFT`] (`Unit::Logit` is Q16, base 2: the trainer's
//! `POLICY_SHIFT`), and candidates that share a code (a cast's payment plans)
//! split its share. Every mismatch is refused by name ([`PriorError`]) and
//! the node keeps the uniform prior. [`Read::both`] answers the value heads
//! and the policy from one `eval` when the viewer is the deciding seat.

use std::cell::RefCell;
use std::sync::Mutex;

use gx_encode::facts::CardFacts;
use gx_encode::view::Pending;
use gx_encode::{Entry, Out as Enc, Registry, SeatView};
use gx_infer::fixed::softmax_q16;
use gx_infer::model::{LOGIT_SHIFT, Shape};
use gx_infer::{Archs, Heads, Loaded, Model, Obs, Out, Scratch};
use gx_simd::Level;

use super::signals::{NETS, PerSeat};
use crate::sim::{MAX_CANDIDATES, SEATS};
use crate::tree::node::ONE;

/// The head a net prior reads.
pub const POLICY: &str = "policy";

/// Why a node's net prior was refused: the node keeps the uniform prior,
/// and the search counts it (`tree::Outcome::prior_refused`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PriorError {
    /// The evaluator reads no policy head (`prior = "uniform"`).
    NoPolicy,
    /// `chars` is not current, so the deciding seat's view cannot be read.
    Chars,
    /// The view or its options did not encode (a block past its bound).
    Encode,
    /// The legal list has more codes than the net's policy head holds.
    Options {
        /// Codes in the legal list.
        n: usize,
        /// Options the policy head holds.
        most: usize,
    },
    /// The encoder wrote another number of option rows than the legal list
    /// has codes, so a row is not a code.
    Rows {
        /// Option rows written.
        rows: usize,
        /// Codes in the legal list.
        codes: usize,
    },
    /// A candidate plays a code past the option rows.
    Code {
        /// The candidate's code index.
        code: u16,
        /// Option rows written.
        rows: usize,
    },
    /// The model refused the observation.
    Eval,
}

impl PriorError {
    /// Its name, as a report prints it.
    pub fn name(&self) -> &'static str {
        match self {
            PriorError::NoPolicy => "no policy head",
            PriorError::Chars => "chars not current",
            PriorError::Encode => "view not encoded",
            PriorError::Options { .. } => "options over the net's bound",
            PriorError::Rows { .. } => "option rows not one per code",
            PriorError::Code { .. } => "candidate code past the option rows",
            PriorError::Eval => "model refused",
        }
    }
}

impl core::fmt::Display for PriorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            PriorError::Options { n, most } => {
                write!(
                    f,
                    "{}: {n} codes, the policy head holds {most}",
                    self.name()
                )
            }
            PriorError::Rows { rows, codes } => {
                write!(f, "{}: {rows} rows for {codes} codes", self.name())
            }
            PriorError::Code { code, rows } => {
                write!(f, "{}: code {code} of {rows} rows", self.name())
            }
            _ => f.write_str(self.name()),
        }
    }
}

/// The longest head name a slot binds.
pub const HEAD_LEN: usize = 24;

/// A head's name as a spec lists it after `net:`, held inline so a spec
/// stays small.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Head {
    name: [u8; HEAD_LEN],
    len: u8,
}

impl Head {
    /// `name`, or why not: empty, or longer than [`HEAD_LEN`] bytes.
    pub fn new(name: &str) -> Result<Head, String> {
        let b = name.as_bytes();
        if b.is_empty() || b.len() > HEAD_LEN {
            return Err(format!(
                "`net:{name}`: a head name is 1 to {HEAD_LEN} bytes"
            ));
        }
        let mut h = Head {
            name: [0; HEAD_LEN],
            len: b.len() as u8,
        };
        h.name[..b.len()].copy_from_slice(b);
        Ok(h)
    }

    /// Its name.
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..usize::from(self.len)]).unwrap_or("")
    }
}

struct Inner {
    model: Loaded,
    reg: Registry,
    level: Level,
}

/// Every net this process loaded, by digest and level: each is loaded once
/// and kept, so a handle is a `'static` reference.
static LOADED: Mutex<Vec<&'static Inner>> = Mutex::new(Vec::new());

/// The nets `Net::load` read, by file: path, length, modification time and
/// level, so a file named again is not read and parsed again (a `pair` run
/// builds its arms from their names once a game).
type File = (String, u64, Option<std::time::SystemTime>, Level, Net);
static BY_FILE: Mutex<Vec<File>> = Mutex::new(Vec::new());

/// A loaded net, shared read-only. Two are equal when their files' digests
/// are.
#[derive(Clone, Copy)]
pub struct Net(&'static Inner);

impl Net {
    /// The net in file `path`, its kernels at the process's level.
    pub fn load(path: &str) -> Result<Net, String> {
        let level = Level::from_env().map_err(|e| e.to_string())?;
        let meta = std::fs::metadata(path).map_err(|e| format!("`net` = {path:?}: {e}"))?;
        let (len, at) = (meta.len(), meta.modified().ok());
        let same = |r: &&File| r.0 == path && r.1 == len && r.2 == at && r.3 == level;
        let seen = BY_FILE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = seen.iter().find(same) {
            return Ok(r.4);
        }
        drop(seen);
        let b = std::fs::read(path).map_err(|e| format!("`net` = {path:?}: {e}"))?;
        let net = Net::from_bytes(&b, level).map_err(|e| format!("`net` = {path:?}: {e}"))?;
        let mut seen = BY_FILE.lock().unwrap_or_else(|e| e.into_inner());
        seen.retain(|r| r.0 != path);
        seen.push((path.to_owned(), len, at, level, net));
        Ok(net)
    }

    /// The net in `b`, its kernels at `level`: loaded by `gx_infer::load`,
    /// each refusal by name, and refused when not exact.
    pub fn from_bytes(b: &[u8], level: Level) -> Result<Net, String> {
        let reg = Registry::builtin();
        let archs = Archs::for_level(level);
        let model = gx_infer::load(b, &reg, &archs).map_err(|e| format!("refused: {e:?}"))?;
        model
            .info()
            .check_exact()
            .map_err(|e| format!("refused: {e:?}"))?;
        let digest = model.info().digest;
        let mut all = LOADED.lock().unwrap_or_else(|e| e.into_inner());
        let same = |n: &&&Inner| n.model.info().digest == digest && n.level == level;
        if let Some(n) = all.iter().find(same) {
            return Ok(Net(n));
        }
        let n: &'static Inner = Box::leak(Box::new(Inner { model, reg, level }));
        all.push(n);
        Ok(Net(n))
    }

    /// The level its kernels run at.
    pub fn level(&self) -> Level {
        self.0.level
    }

    /// The model.
    pub fn model(&self) -> &dyn Model {
        &*self.0.model
    }

    /// Whether it reads card keys (`rows/4`), so the view must carry card
    /// facts with keys.
    pub fn reads_keys(&self) -> bool {
        self.model().info().encoder == gx_encode::rows::ROWS_4.name
    }

    /// The file's digest: what a label prints, never the path.
    pub fn digest(&self) -> u64 {
        self.model().info().digest
    }

    /// Checks that each of `heads` is a per-seat head of this net's
    /// manifest; else names the first that is not.
    pub fn check(&self, heads: &[Head]) -> Result<(), String> {
        let info = self.model().info();
        for h in heads {
            match info.head(h.name()).map(|i| &info.heads[i]) {
                Some(s) if s.shape == Shape::Seat => {}
                Some(_) => return Err(format!("`net:{}` is not a per-seat head", h.name())),
                None => {
                    let all: Vec<&str> = info.heads.iter().map(|s| s.name.as_str()).collect();
                    return Err(format!(
                        "`net:{}`: the net {:?} has no such head; its heads are {}",
                        h.name(),
                        info.name,
                        all.join(", ")
                    ));
                }
            }
        }
        Ok(())
    }
}

impl super::Spec {
    /// Checks the net heads this spec reads against a game of `seats` seats,
    /// before the first decision: a per-seat head of fewer cells than the game
    /// has seats would leave the seats past it unscored, so it is refused,
    /// naming the net, the head and both counts. A head of more cells than the
    /// game's seats is read over the game's seats only (`Read::heads`).
    pub fn check_seats(&self, seats: usize) -> Result<(), String> {
        let Some(net) = self.net() else {
            return Ok(());
        };
        let info = net.model().info();
        for h in self.bound().into_iter().flatten() {
            let len = info.head(h.name()).map(|i| usize::from(info.heads[i].len));
            if let Some(len) = len.filter(|&len| len < seats) {
                return Err(format!(
                    "`net:{}`: the net {:?} has {len} value seats and the game has {seats}; \
                     fit and export a net at {seats} seats",
                    h.name(),
                    info.name,
                ));
            }
        }
        Ok(())
    }
}

impl Net {
    /// Checks that this net has a per-option [`POLICY`] head a prior can
    /// read; else says so by name.
    pub fn check_policy(&self) -> Result<(), String> {
        let info = self.model().info();
        match info.head(POLICY).map(|i| &info.heads[i]) {
            Some(s) if s.shape == Shape::Option => Ok(()),
            Some(_) => Err(format!(
                "`prior = \"net\"`: the net {:?}'s `{POLICY}` head is not per option",
                info.name
            )),
            None => {
                let all: Vec<&str> = info.heads.iter().map(|s| s.name.as_str()).collect();
                Err(format!(
                    "`prior = \"net\"`: the net {:?} has no `{POLICY}` head; its heads are {}",
                    info.name,
                    all.join(", ")
                ))
            }
        }
    }
}

impl PartialEq for Net {
    fn eq(&self, o: &Net) -> bool {
        self.digest() == o.digest()
    }
}

impl Eq for Net {}

impl core::fmt::Debug for Net {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let i = self.model().info();
        write!(f, "Net({:?}, {:016x})", i.name, i.digest)
    }
}

impl super::Evaluator {
    /// Itself, for a searcher to hold.
    ///
    /// # Panics
    ///
    /// At set-up, when its net reads card keys and it has none: every card
    /// would read as unknown and nothing would say so.
    pub(crate) fn ready(self) -> Self {
        let net = self.net.as_deref().is_some_and(|r| r.net().reads_keys());
        let keys = self.facts.as_deref().is_some_and(CardFacts::has_keys);
        assert!(keys || !net, "the net reads card keys: attach card facts");
        self
    }
}

thread_local! {
    /// The working memory of the net reads this thread runs: one a thread,
    /// not one a game or arm. A read holds nothing in it across a call, so
    /// the games a worker plays take turns with it; it grows to the widest
    /// net the thread has read and is kept for the thread's life.
    static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch::default());
}

/// Runs `f` on this thread's scratch, grown first to fit `info`'s net.
fn with_scratch<R>(info: &gx_infer::ModelInfo, f: impl FnOnce(&mut Scratch) -> R) -> R {
    SCRATCH.with_borrow_mut(|s| {
        if !s.fits(info) {
            s.fit(info);
        }
        f(s)
    })
}

/// One evaluator's read of a net: the net, its buffers (sized once), the
/// heads asked for, and each slot's cells in the output. Its working memory
/// is the thread's ([`with_scratch`]).
pub struct Read {
    net: Net,
    cells: Vec<i32>,
    rows: Vec<u16>,
    /// Option rows, the policy head's bound of them (empty without a prior).
    opts: Vec<i32>,
    out: Vec<i32>,
    want: Heads,
    /// Slot `k`'s first output cell and its length (0: unbound).
    at: [(usize, usize); NETS],
    /// The policy head: its index, first output cell and option bound, when
    /// the read is a prior's.
    policy: Option<(usize, usize, usize)>,
    /// Policy softmax temperature in Q16 (`ONE` = 1.0, default).
    prior_temp: u32,
    /// Uniform-prior mixing fraction in Q16 (`0` = pure net prior, `ONE` = uniform).
    prior_mix: u32,
    /// Net `eval`s run so far (a count for tests and the cost reports).
    evals: u64,
}

/// The candidates a prior reads (`shares` reads at most `MAX_CANDIDATES`).
fn read_of(cands: &[u16]) -> &[u16] {
    &cands[..cands.len().min(MAX_CANDIDATES)]
}

impl Read {
    /// `net`'s read for slots bound to `heads` (`None`: unbound), and its
    /// policy head when `prior` asks for it. A head the manifest lacks leaves
    /// its slot unbound, and a net with no per-option policy head reads no
    /// prior ([`Net::check`] and [`Net::check_policy`] refuse both first).
    pub fn new(net: &Net, heads: &[Option<Head>; NETS], prior: bool) -> Read {
        Self::with_prior_params(net, heads, prior, ONE as u32, 0)
    }

    /// Like [`Read::new`], with explicit `prior_temp` (Q16) and `prior_mix` (Q16).
    pub fn with_prior_params(
        net: &Net,
        heads: &[Option<Head>; NETS],
        prior: bool,
        prior_temp: u32,
        prior_mix: u32,
    ) -> Read {
        let info = net.model().info();
        let mut want = Heads::NONE;
        let mut at = [(0, 0); NETS];
        for (a, h) in at.iter_mut().zip(heads) {
            if let Some(i) = h.and_then(|h| info.head(h.name())) {
                want = Heads(want.0 | Heads::one(i).0);
                *a = (info.offset(i), usize::from(info.heads[i].len));
            }
        }
        let policy = info
            .head(POLICY)
            .filter(|&i| prior && info.heads[i].shape == Shape::Option)
            .map(|i| (i, info.offset(i), usize::from(info.heads[i].len)));
        let schema = net.0.reg.lookup(&info.encoder).map(Entry::schema);
        let (cells, blocks) = schema.map_or((0, 0), |s| (s.cells(), s.blocks.len()));
        let opts = match (schema, policy) {
            (Some(s), Some((_, _, most))) => s.option_cells(most),
            _ => 0,
        };
        with_scratch(info, |_| ());
        Read {
            net: *net,
            cells: vec![0; cells],
            rows: vec![0; blocks],
            opts: vec![0; opts],
            out: vec![0; info.out_cells()],
            want,
            at,
            policy,
            prior_temp: prior_temp.max(1),
            prior_mix: prior_mix.min(ONE as u32),
            evals: 0,
        }
    }

    /// Whether it reads a prior (a policy head is bound).
    pub fn has_policy(&self) -> bool {
        self.policy.is_some()
    }

    /// Encodes `v` (and, given `p`, its options) and runs `want` into the
    /// output; the option rows written.
    fn run(
        &mut self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
    ) -> Result<usize, PriorError> {
        self.evals += 1;
        let inner = self.net.0;
        if let Some(p) = p {
            let most = self.policy.map_or(0, |(_, _, m)| m);
            let codes = p.codes.len();
            if codes > most {
                return Err(PriorError::Options { n: codes, most });
            }
        }
        {
            let mut o = Out {
                cells: &mut self.out,
            };
            let info = inner.model.info();
            if let Some(res) =
                with_scratch(info, |sc| inner.model.eval_view(v, p, want, sc, &mut o))
            {
                let rows = res.map_err(|_| PriorError::Eval)?;
                if let Some(p) = p {
                    let codes = p.codes.len();
                    if rows != codes {
                        return Err(PriorError::Rows { rows, codes });
                    }
                }
                return Ok(rows);
            }
        }
        let Some(Entry::Seat(enc)) = inner.reg.lookup(&inner.model.info().encoder) else {
            return Err(PriorError::Encode);
        };
        let mut e = Enc {
            cells: &mut self.cells,
            rows: &mut self.rows,
        };
        enc.encode(v, &mut e).map_err(|_| PriorError::Encode)?;
        let mut n = 0;
        if let Some(p) = p {
            let codes = p.codes.len();
            let rows = enc
                .encode_options(v, p, &mut self.opts)
                .map_err(|_| PriorError::Encode)?;
            if rows != codes {
                return Err(PriorError::Rows { rows, codes });
            }
            n = rows;
        }
        let x = Obs {
            cells: &self.cells,
            rows: &self.rows,
            options: &self.opts,
            n: n as u16,
        };
        let mut o = Out {
            cells: &mut self.out,
        };
        with_scratch(inner.model.info(), |sc| {
            inner.model.eval(&x, want, sc, &mut o)
        })
        .map_err(|_| PriorError::Eval)?;
        Ok(n)
    }

    /// Each bound slot's head from the output, by relative seat.
    fn heads(&self, v: &SeatView<'_>, out: &mut [PerSeat; NETS]) {
        let k = v.seats().min(SEATS);
        for (row, &(at, len)) in out.iter_mut().zip(&self.at) {
            for (r, x) in row.iter_mut().enumerate().take(k.min(len)) {
                *x = i64::from(self.out[at + r]);
            }
        }
    }

    /// The prior of each candidate (its first code in `cands`) from the
    /// policy logits of `rows` option rows: the candidates' distinct codes
    /// through `softmax_q16` at [`LOGIT_SHIFT`], a code's share split evenly
    /// over the candidates that play it, at least 1 each.
    fn shares(&self, rows: usize, cands: &[u16], out: &mut [u32]) -> Result<(), PriorError> {
        let (_, at, _) = self.policy.ok_or(PriorError::NoPolicy)?;
        let mut score = [0i32; MAX_CANDIDATES];
        for (s, &c) in score.iter_mut().zip(cands) {
            if usize::from(c) >= rows {
                return Err(PriorError::Code { code: c, rows });
            }
            *s = self.out[at + usize::from(c)];
        }
        self.shares_of(cands, &score, out)
    }

    /// [`Read::shares`] from the policy logit `score[j]` of candidate `j`
    /// (the logit of its code), held from an earlier read: the same shares,
    /// bit for bit, for the same logits.
    pub fn shares_of(
        &self,
        cands: &[u16],
        score: &[i32],
        out: &mut [u32],
    ) -> Result<(), PriorError> {
        self.policy.ok_or(PriorError::NoPolicy)?;
        let mut code = [0u16; MAX_CANDIDATES];
        let mut logit = [0i32; MAX_CANDIDATES];
        let mut m = 0;
        for (&c, &l) in cands.iter().zip(score).take(MAX_CANDIDATES) {
            if !code[..m].contains(&c) {
                code[m] = c;
                logit[m] = l;
                m += 1;
            }
        }
        if self.prior_temp != ONE as u32 {
            let temp = i128::from(self.prior_temp);
            for l in &mut logit[..m] {
                let scaled = i128::from(*l) * ONE / temp;
                *l = scaled.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
            }
        }
        let mut share = [0i32; MAX_CANDIDATES];
        softmax_q16(&logit[..m], LOGIT_SHIFT, &mut share[..m]).map_err(|_| PriorError::Eval)?;
        if self.prior_mix > 0 {
            let eps = i128::from(self.prior_mix);
            let keep = ONE - eps;
            let uni = ONE / m.max(1) as i128;
            for s in &mut share[..m] {
                *s = ((i128::from(*s) * keep + uni * eps + ONE / 2) / ONE).max(1) as i32;
            }
        }
        for (o, &c) in out.iter_mut().zip(cands) {
            let j = code[..m].iter().position(|&x| x == c).unwrap_or(0);
            let k = cands.iter().filter(|&&x| x == c).count().max(1) as i32;
            *o = (share[j] / k).max(1) as u32;
        }
        Ok(())
    }

    /// The prior over `cands` (each a candidate's code index into `p.codes`)
    /// at the decision `p`, which `v`'s seat answers, into `out`.
    pub fn policy(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        cands: &[u16],
        out: &mut [u32],
    ) -> Result<(), PriorError> {
        let (i, _, _) = self.policy.ok_or(PriorError::NoPolicy)?;
        let rows = self.run(v, Some(&p.with_wanted(read_of(cands))), Heads::one(i))?;
        self.shares(rows, cands, out)
    }

    /// The policy logit of each option row of `p`, which `v`'s seat answers:
    /// the scores [`Read::policy`] turns into shares, for every listed code.
    pub fn logits(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Result<&[i32], PriorError> {
        let (i, at, _) = self.policy.ok_or(PriorError::NoPolicy)?;
        let rows = self.run(v, Some(p), Heads::one(i))?;
        Ok(&self.out[at..at + rows])
    }

    /// [`Read::logits`] and the value heads `read` writes from one `eval`
    /// (as [`Read::both`] reads them), when `v`'s seat answers `p`.
    pub fn logits_heads(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        heads: &mut [PerSeat; NETS],
    ) -> Result<&[i32], PriorError> {
        let (i, at, _) = self.policy.ok_or(PriorError::NoPolicy)?;
        let want = Heads(self.want.0 | Heads::one(i).0);
        let rows = self.run(v, Some(p), want)?;
        self.heads(v, heads);
        Ok(&self.out[at..at + rows])
    }

    /// How many net `eval`s it has run.
    pub fn evals(&self) -> u64 {
        self.evals
    }

    /// [`Read::read`] and [`Read::policy`] from one `eval`, when `v`'s seat
    /// is the one that answers `p`. The heads are the bits `read` writes: a
    /// refused prior reads them alone, as `read` does.
    pub fn both(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        heads: &mut [PerSeat; NETS],
        cands: &[u16],
        out: &mut [u32],
    ) -> Result<(), PriorError> {
        let (i, _, _) = self.policy.ok_or(PriorError::NoPolicy)?;
        let want = Heads(self.want.0 | Heads::one(i).0);
        match self.run(v, Some(&p.with_wanted(read_of(cands))), want) {
            Ok(rows) => {
                self.heads(v, heads);
                self.shares(rows, cands, out)
            }
            Err(e) => {
                self.read(v, heads);
                Err(e)
            }
        }
    }

    /// The net.
    pub fn net(&self) -> &Net {
        &self.net
    }

    /// Each bound slot's head from `v`, by relative seat, into `out`; 0 for
    /// every seat when the view does not encode or the model refuses.
    pub fn read(&mut self, v: &SeatView<'_>, out: &mut [PerSeat; NETS]) {
        if self.run(v, None, self.want).is_ok() {
            self.heads(v, out);
        }
    }
}
