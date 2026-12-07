//! The model kit (22 "Model kit"): `Uniform` and a downstream-registered
//! model pass it, with and without golden digests; three planted faults
//! fail it, each by name (and a fourth, a seat-favouring one).

gx_alloc::install!();

use gx_encode::rows::ROWS_1;
use gx_encode::{Registry, Schema};
use gx_infer::file::{Arch, Archs, LoadError, Loaded, NetFile, Spec, load, write};
use gx_infer::kit::{Check, check, fixed, gold};
use gx_infer::model::{
    EvalError, Heads, Model, ModelInfo, Obs, Out, POT, Scratch, Uniform, equal_shares, most,
};

/// A downstream model: each seat's share of the pot in proportion to its
/// life plus one (largest remainder, ties to the earlier row), each
/// option's logit the sum of its row.
struct Lives {
    info: ModelInfo,
    seats: usize,
    life: usize,
    width: usize,
    options: u16,
}

impl Lives {
    fn new(info: ModelInfo, s: &Schema) -> Lives {
        let b = s.block("seats").expect("a seats block");
        let blk = &s.blocks[b];
        let col = blk
            .cols
            .iter()
            .position(|c| c.name == "life")
            .expect("life");
        Lives {
            info,
            seats: b,
            life: s.offset(b) + col,
            width: blk.width(),
            options: most(s.options.rows),
        }
    }

    fn value(&self, x: &Obs<'_>, v: &mut [i32]) {
        let m = usize::from(x.rows[self.seats]).min(v.len()).min(8);
        let mut w = [0i64; 8];
        for (r, w) in w.iter_mut().enumerate().take(m) {
            *w = i64::from(x.cells[self.life + r * self.width].clamp(0, 1000)) + 1;
        }
        let total: i64 = w.iter().sum();
        if total == 0 {
            return equal_shares(v);
        }
        let pot = i64::from(POT);
        let mut rem = [0i64; 8];
        for r in 0..v.len() {
            let wr = w.get(r).copied().unwrap_or(0);
            v[r] = (pot * wr / total) as i32;
            rem[r.min(7)] = pot * wr % total;
        }
        let left = POT - v.iter().sum::<i32>();
        for _ in 0..left {
            let r = (0..m).fold(0, |b, r| if rem[r] > rem[b] { r } else { b });
            v[r] += 1;
            rem[r] = -1;
        }
    }
}

impl Model for Lives {
    fn info(&self) -> &ModelInfo {
        &self.info
    }

    fn eval(
        &self,
        x: &Obs<'_>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        self.info.check_call(want, s, out)?;
        if x.n > self.options {
            return Err(EvalError::Obs);
        }
        let (v, p) = out.cells.split_at_mut(self.info.offset(1));
        if want.has(0) {
            self.value(x, &mut v[..usize::from(self.info.heads[0].len)]);
        }
        if want.has(1) {
            let rows = x.options.as_chunks::<11>().0.iter().take(usize::from(x.n));
            for (c, row) in p.iter_mut().zip(rows) {
                *c = row.iter().sum();
            }
        }
        Ok(())
    }
}

struct LivesArch;

impl Arch for LivesArch {
    fn name(&self) -> &'static str {
        "lives"
    }
    fn major(&self) -> u16 {
        1
    }
    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        Ok(Box::new(Lives::new(net.info, s)))
    }
}

fn archs() -> Archs {
    let mut a = Archs::builtin();
    assert!(a.register(Box::new(LivesArch)).is_ok());
    a
}

fn lives_info() -> ModelInfo {
    let mut i = Uniform::new(4, &ROWS_1).info().clone();
    (i.name, i.arch) = ("lives".to_owned(), "lives".to_owned());
    i
}

fn load_with(i: &ModelInfo) -> Loaded {
    let b = write(&Spec {
        info: i,
        layers: &[],
        extra: &[],
    });
    load(&b, &Registry::builtin(), &archs()).expect("loads")
}

/// A fault planted in a working model.
#[derive(Clone, Copy, PartialEq)]
enum Plant {
    /// Moves the last state cell (past every row count) between two seats.
    PastRows,
    /// Moves a batch row's index between two seats.
    Batch,
    /// Takes one from the first seat's share.
    Pot,
    /// Moves 1,000 from the second row's share to the viewer's.
    Seat,
}

struct Faulty(Loaded, Plant);

impl Model for Faulty {
    fn info(&self) -> &ModelInfo {
        self.0.info()
    }
    fn eval(
        &self,
        x: &Obs<'_>,
        w: Heads,
        s: &mut Scratch,
        o: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        self.0.eval(x, w, s, o)?;
        let d = match self.1 {
            Plant::PastRows => x.cells.last().copied().unwrap_or(0),
            Plant::Pot => -1,
            Plant::Seat => 1000,
            Plant::Batch => return Ok(()),
        };
        o.cells[0] = o.cells[0].wrapping_add(d);
        if self.1 != Plant::Pot {
            o.cells[1] = o.cells[1].wrapping_sub(d);
        }
        Ok(())
    }
    fn eval_batch(
        &self,
        xs: &[Obs<'_>],
        w: Heads,
        s: &mut Scratch,
        outs: &mut [Out<'_>],
    ) -> Result<(), EvalError> {
        for (i, (x, o)) in xs.iter().zip(outs.iter_mut()).enumerate() {
            self.eval(x, w, s, o)?;
            o.cells[0] += i as i32;
            o.cells[1] -= i as i32;
        }
        Ok(())
    }
}

#[test]
fn uniform_passes_for_four_and_three_seats() {
    let r = check(&Uniform::new(4, &ROWS_1), &ROWS_1, &[]).expect("passes");
    assert_eq!((r.observations, r.rotations, r.gold), (2, 4, false));
    assert_eq!(r.batches, 2);
    // Three seats: 65,536 does not divide, so a turned row is within 1.
    check(&Uniform::new(3, &ROWS_1), &ROWS_1, &[]).expect("passes");
}

#[test]
fn golden_digests_ride_in_the_file_and_are_checked() {
    let u = Uniform::new(4, &ROWS_1);
    let g = gold(&u, &ROWS_1).expect("evaluates");
    // The fixed observations and the digest are a format: these change
    // only with a deliberate bump, mirrored in every other reader.
    assert_eq!(g, [0xb2f8_5197_361a_8465, 0x9f1c_3f58_a500_3465]);
    let mut i = u.info().clone();
    i.gold = Some(g);
    let m = load_with(&i);
    assert_eq!(m.info().gold, Some(g));
    assert!(check(&*m, &ROWS_1, &[]).expect("passes").gold);
    i.gold = Some([g[0], g[1] ^ 1]);
    let f = check(&*load_with(&i), &ROWS_1, &[]).expect_err("fails");
    assert_eq!(f.check, Check::Gold);
}

#[test]
fn a_downstream_model_passes_on_its_own_observations_too() {
    let base = load_with(&lives_info());
    let mut i = lives_info();
    let g = gold(&*base, &ROWS_1).expect("evaluates");
    // Reads cells, so pins the fixed observations' draw (`kit::fixed`).
    assert_eq!(g, [0x21f3_515a_37cd_af0e, 0x9e00_aa9e_50f0_b883]);
    i.gold = Some(g);
    let m = load_with(&i);
    let mut x = fixed(&ROWS_1, 0);
    let life = ROWS_1.offset(1) + 2;
    for (r, l) in [40, 7, 7, 0].into_iter().enumerate() {
        x.cells[life + r * 19] = l;
    }
    let mut y = fixed(&ROWS_1, 1);
    y.n = 0;
    y.options.clear();
    let r = check(&*m, &ROWS_1, &[x.obs(), y.obs()]).expect("passes");
    assert_eq!((r.observations, r.rotations, r.gold), (4, 4 + 3 + 1, true));
}

#[test]
fn each_planted_fault_fails_by_name() {
    for (plant, want) in [
        (Plant::PastRows, Check::PastRows),
        (Plant::Batch, Check::Batch),
        (Plant::Pot, Check::Pot),
        (Plant::Seat, Check::Rotation),
    ] {
        let m = Faulty(load_with(&lives_info()), plant);
        let f = check(&m, &ROWS_1, &[]).expect_err("fails");
        assert_eq!(f.check, want, "{}", f.what);
    }
}
