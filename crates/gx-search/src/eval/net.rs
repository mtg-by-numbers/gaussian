//! `gx-search::eval::net`: a net's heads as evaluator signals (N1): the net a
//! seat names (`[seat.eval] net = PATH`), loaded once, and the read of its
//! heads at a leaf through the searching seat's view.
//!
//! Design: [blog 24](../../../../docs/blog/24-one-interface-for-nets.md)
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
//! Only per-seat heads are signals. The policy head as the tree's prior is a
//! later chunk (N2, `prior = "net"`): it reads the same [`Read`] with the
//! options encoded and `Heads` naming `policy`.

use std::sync::Mutex;

use gx_encode::{Entry, Out as Enc, Registry, SeatView};
use gx_infer::model::Shape;
use gx_infer::{Archs, Heads, Loaded, Model, Obs, Out, Scratch};
use gx_simd::Level;

use super::signals::{NETS, PerSeat};
use crate::sim::SEATS;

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

/// A loaded net, shared read-only. Two are equal when their files' digests
/// are.
#[derive(Clone, Copy)]
pub struct Net(&'static Inner);

impl Net {
    /// The net in file `path`, its kernels at the process's level.
    pub fn load(path: &str) -> Result<Net, String> {
        let level = Level::from_env().map_err(|e| e.to_string())?;
        let b = std::fs::read(path).map_err(|e| format!("`net` = {path:?}: {e}"))?;
        Net::from_bytes(&b, level).map_err(|e| format!("`net` = {path:?}: {e}"))
    }

    /// The net in `b`, its kernels at `level`: loaded by `gx_infer::load`,
    /// each refusal by name, and refused when not exact.
    pub fn from_bytes(b: &[u8], level: Level) -> Result<Net, String> {
        let reg = Registry::builtin();
        let mut archs = Archs::builtin();
        // A fresh `Archs` holds no `mlp/1`, so this cannot refuse.
        let _ = archs.register(Box::new(gx_infer::mlp::MlpArch { level }));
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

/// One evaluator's read of a net: the net, its scratch and buffers (sized
/// once), the heads asked for, and each slot's cells in the output.
pub struct Read {
    net: Net,
    scratch: Scratch,
    cells: Vec<i32>,
    rows: Vec<u16>,
    out: Vec<i32>,
    want: Heads,
    /// Slot `k`'s first output cell and its length (0: unbound).
    at: [(usize, usize); NETS],
}

impl Read {
    /// `net`'s read for slots bound to `heads` (`None`: unbound). A head the
    /// manifest lacks leaves its slot unbound ([`Net::check`] refuses it
    /// first).
    pub fn new(net: &Net, heads: &[Option<Head>; NETS]) -> Read {
        let info = net.model().info();
        let mut want = Heads::NONE;
        let mut at = [(0, 0); NETS];
        for (a, h) in at.iter_mut().zip(heads) {
            if let Some(i) = h.and_then(|h| info.head(h.name())) {
                want = Heads(want.0 | Heads::one(i).0);
                *a = (info.offset(i), usize::from(info.heads[i].len));
            }
        }
        let schema = net.0.reg.lookup(&info.encoder).map(Entry::schema);
        let (cells, blocks) = schema.map_or((0, 0), |s| (s.cells(), s.blocks.len()));
        Read {
            net: *net,
            scratch: Scratch::new(info),
            cells: vec![0; cells],
            rows: vec![0; blocks],
            out: vec![0; info.out_cells()],
            want,
            at,
        }
    }

    /// The net.
    pub fn net(&self) -> &Net {
        &self.net
    }

    /// Each bound slot's head from `v`, by relative seat, into `out`; 0 for
    /// every seat when the view does not encode or the model refuses.
    pub fn read(&mut self, v: &SeatView<'_>, out: &mut [PerSeat; NETS]) {
        let inner = self.net.0;
        let Some(Entry::Seat(enc)) = inner.reg.lookup(&inner.model.info().encoder) else {
            return;
        };
        let mut e = Enc {
            cells: &mut self.cells,
            rows: &mut self.rows,
        };
        if enc.encode(v, &mut e).is_err() {
            return;
        }
        let x = Obs {
            cells: &self.cells,
            rows: &self.rows,
            options: &[],
            n: 0,
        };
        let mut o = Out {
            cells: &mut self.out,
        };
        if inner
            .model
            .eval(&x, self.want, &mut self.scratch, &mut o)
            .is_err()
        {
            return;
        }
        let k = v.seats().min(SEATS);
        for (row, &(at, len)) in out.iter_mut().zip(&self.at) {
            for (r, x) in row.iter_mut().enumerate().take(k.min(len)) {
                *x = i64::from(self.out[at + r]);
            }
        }
    }
}
