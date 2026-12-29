//! Opening deal modes (`--deal`) and `--list-cards` for `xengine`.
//!
//! Under [`DealMode::Shuffle`] (the default), the engine shuffles each library
//! from the seed before drawing seven (CR 103.3, 103.5). Under
//! [`DealMode::Ordered`], the opening deal supplies the identity permutation so
//! each library stays in deck-file order (top first) and the opening hand is
//! its first seven cards; seating still draws from the seed, `start.jsonl` is
//! written as usual, and post-deal shuffles still use the live generator and
//! travel as `R` records.

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, commander, game, step};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::NoJournal;
use gx_state::rng::{ChanceError, ChanceSource, Rng, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;

use crate::canon_adapter::CanonRunCfg;
use crate::canon_state::{CountingRng, SeatDeck};
use crate::native::NativeRunCfg;
use crate::xe_ops::xe_engine_step;

/// How `xengine` orders each seat's library at the opening deal (`--deal`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DealMode {
    /// Standard CR 103.3 opening shuffle before drawing seven.
    #[default]
    Shuffle,
    /// No opening shuffle: library stays in deck-file order (top first) and
    /// the opening hand is its first seven cards.
    Ordered,
}

impl DealMode {
    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "shuffle" => Ok(Self::Shuffle),
            "ordered" => Ok(Self::Ordered),
            _ => Err(format!("unknown --deal {s}: expected shuffle or ordered")),
        }
    }
}

/// Chance source used only during the opening deal under [`DealMode::Ordered`]:
/// draws seating from `seed` as usual, and answers each opening deal shuffle
/// with the identity permutation so the deck stays in file order.
pub(crate) struct OrderedDealRng {
    inner: Rng,
}

impl OrderedDealRng {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            inner: Rng::new(Xoshiro256::from_seed(seed)),
        }
    }

    pub(crate) fn state(&self) -> Xoshiro256 {
        self.inner.state
    }
}

impl ChanceSource for OrderedDealRng {
    const FLAG: SourceFlag = SourceFlag::Tape;

    fn chance(&mut self, purpose: Purpose, bound: u32) -> Result<u32, ChanceError> {
        self.inner.chance(purpose, bound)
    }

    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        for (k, slot) in order.iter_mut().enumerate() {
            *slot = k as u16;
        }
        Ok(())
    }
}

struct StartSpec<'a> {
    seats: &'a [SeatDeck<'a>],
    life: i32,
    format: u8,
    autopay: bool,
    xe_hook: bool,
}

fn start_with_source<P: Program, C: ChanceSource>(
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    chance: &mut C,
    spec: &StartSpec<'_>,
) -> Result<Outcome, String> {
    let (g, d, x) = state;
    let decks: Vec<&[u16]> = spec.seats.iter().map(|s| s.main).collect();
    let cmds: Vec<&[u16]> = spec.seats.iter().map(|s| s.commanders).collect();
    let has_cmd = spec.seats.len() > 2 || cmds.iter().any(|c| !c.is_empty());
    {
        let mut env = Env::new(chance, book, x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, C>::new(g, d, &mut log, &mut env);
        let setup = game::Setup {
            decks: &decks,
            life: spec.life as u32,
            format: spec.format,
        };
        let opts = game::Options {
            autopay: spec.autopay,
        };
        let mut run_start = || match has_cmd {
            true => commander::start_with(&mut cx, &setup, &cmds, opts),
            false => game::start_with(&mut cx, &setup, opts),
        };
        let res = if spec.xe_hook {
            xe_engine_step(run_start)
        } else {
            run_start()
        };
        res.map_err(|e| format!("start: {e:?}"))?;
    }
    let mut env = Env::new(chance, book, x);
    let mut run_step = || step::<NoJournal, (), St, C>(g, d, &mut (), &mut env);
    let res = if spec.xe_hook {
        xe_engine_step(run_step)
    } else {
        run_step()
    };
    res.map_err(|e| format!("first step: {e:?}"))
}

/// Starts a canonical game under `deal`.
pub(crate) fn start_canon_game<P: Program>(
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    rng: &mut CountingRng,
    cfg: &CanonRunCfg<'_>,
    deal: DealMode,
) -> Result<Outcome, String> {
    let spec = StartSpec {
        seats: cfg.seats,
        life: cfg.life,
        format: cfg.format,
        autopay: false,
        xe_hook: true,
    };
    match deal {
        DealMode::Shuffle => start_with_source(state, book, rng, &spec),
        DealMode::Ordered => {
            let (g, d, x) = state;
            let mut deal_rng = OrderedDealRng::new(cfg.seed);
            let o = start_with_source((g, d, x), book, &mut deal_rng, &spec)?;
            g.set_rng(&deal_rng.state());
            Ok(o)
        }
    }
}

/// Starts a native `gx-policy` game under `deal`.
pub(crate) fn start_native_game<P: Program>(
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    cfg: &NativeRunCfg<'_>,
    deal: DealMode,
) -> Result<Outcome, String> {
    let (g, d, x) = state;
    *g = St::EMPTY;
    *d = Dv::ZERO;
    *x = Scratch::ZERO;
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let spec = StartSpec {
        seats: cfg.seats,
        life: cfg.life,
        format: cfg.format,
        autopay: true,
        xe_hook: false,
    };
    match deal {
        DealMode::Shuffle => {
            let mut src = StoreRng;
            start_with_source((g, d, x), book, &mut src, &spec)
        }
        DealMode::Ordered => {
            let mut deal_rng = OrderedDealRng::new(cfg.seed);
            let o = start_with_source((g, d, x), book, &mut deal_rng, &spec)?;
            g.set_rng(&deal_rng.state());
            Ok(o)
        }
    }
}

/// `--list-cards`: every lowered card that compiles, with the facts a deck
/// builder sorts by.
pub(crate) fn list_cards() -> Result<(), String> {
    let dir = gx_front::ogram::default_dir().ok_or(gx_front::ogram::ABSENT)?;
    let rel = gx_front::ogram::Release::open(&dir).map_err(|e| format!("{e:?}"))?;
    let all = gx_front::lower::cached(&rel).map_err(|e| format!("{e:?}"))?;
    let st = gx_compile::filter::Subtypes::default();
    let mut out = String::new();
    for l in all.iter().filter(|l| !l.is_meld_result()) {
        st.next_judged();
        if let Ok(row) = gx_compile::layout::compile(&l.card, &st) {
            let id = gx_compile::layout::identity_of(&[&l.card]);
            out += &format!(
                "{}\t{}\t{id}\t{}\t{}\n",
                l.name, row.mana_value, row.types, row.supertypes
            );
        }
    }
    print!("{out}");
    Ok(())
}
