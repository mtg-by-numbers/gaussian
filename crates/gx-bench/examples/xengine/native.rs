//! Native `gx-policy` runner and decision-kind histogram for `xengine`.

use gx_bench::transition::n4::{Dv, N, St};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, commander, step,
};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self, class, class_of};
use gx_encode::{FullView, Pending};
use gx_policy::{
    Baseline, ClairvoyantPolicy, Ctx as PolCtx, Info, Policy as NativePolicy, ViewMode,
    answer_clairvoyant_with_names, answer_with_names, baseline,
};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use crate::canon_state::{SeatDeck, snapshot_deal};
use crate::{MAX_DECISIONS, MAX_TURNS};

const KIND_NAMES: [&str; 15] = [
    "Priority",
    "TriggerOrder",
    "DeclareAttackers",
    "DeclareBlockers",
    "Mulligan",
    "Choose:Plain",
    "Choose:Mana",
    "Choose:Target",
    "Choose:Announce",
    "Choose:Hand",
    "Choose:Permanent",
    "Choose:YesNo",
    "Choose:Replacement",
    "Choose:StateBased",
    "Choose:Library",
];

/// Posed-decision histogram: `[kind][bucket][0: idx0, 1: other]`.
#[derive(Default)]
pub struct Kinds {
    counts: [[[u64; 2]; 3]; 15],
}

impl Kinds {
    fn key(d: &Decision) -> usize {
        match d.kind {
            DecisionKind::Priority => 0,
            DecisionKind::TriggerOrder => 1,
            DecisionKind::DeclareAttackers => 2,
            DecisionKind::DeclareBlockers => 3,
            DecisionKind::Mulligan => 4,
            DecisionKind::Choose => match d.topic {
                Topic::Plain => 5,
                Topic::Mana => 6,
                Topic::Target => 7,
                Topic::Announce => 8,
                Topic::Hand => 9,
                Topic::Permanent => 10,
                Topic::YesNo => 11,
                Topic::Replacement => 12,
                Topic::StateBased => 13,
                Topic::Library => 14,
            },
        }
    }

    pub fn record(&mut self, d: &Decision, ans: u16) {
        let b = match d.count {
            0..=1 => 0,
            2..=4 => 1,
            _ => 2,
        };
        self.counts[Self::key(d)][b][usize::from(ans != 0)] += 1;
    }

    pub fn json_field(&self) -> String {
        let mut out = String::from(",\"kinds\":{");
        let mut first = true;
        for (name, buckets) in KIND_NAMES.iter().zip(self.counts.iter()) {
            let total: u64 = buckets.iter().map(|c| c[0] + c[1]).sum();
            if total == 0 {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out += &format!(
                "\"{name}\":{{\"1\":{{\"idx0\":{},\"other\":{}}},\"2-4\":{{\"idx0\":{},\"other\":{}}},\"5+\":{{\"idx0\":{},\"other\":{}}}}}",
                buckets[0][0],
                buckets[0][1],
                buckets[1][0],
                buckets[1][1],
                buckets[2][0],
                buckets[2][1],
            );
        }
        out.push('}');
        out
    }

    pub fn totals_json_field(&self) -> String {
        let mut out = String::from(",\"native_kinds\":{");
        let mut first = true;
        for (name, buckets) in KIND_NAMES.iter().zip(self.counts.iter()) {
            let total: u64 = buckets.iter().map(|c| c[0] + c[1]).sum();
            if total == 0 {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out += &format!("\"{name}\":{total}");
        }
        out.push('}');
        out
    }
}

/// Clairvoyant wrapper delegating through `gx_policy::ClairvoyantPolicy` so
/// `--view=clairvoyant` exercises `FullView` and `answer_clairvoyant`.
#[derive(Clone, Copy)]
struct ClairvoyantBaseline(Baseline);

impl ClairvoyantPolicy for ClairvoyantBaseline {
    fn info(&self) -> &'static Info {
        self.0.info()
    }
    fn reset(&mut self, seed: u64, seat: u8) {
        self.0.reset(seed, seat);
    }
    fn choose(&mut self, v: &FullView<'_>, p: &Pending<'_>, cx: &PolCtx) -> u16 {
        let _ = v.object_count();
        self.0.choose(v.masked(), p, cx)
    }
}

pub struct NativeRunCfg<'a> {
    pub game_idx: u32,
    pub seed: u64,
    pub life: i32,
    pub format: u8,
    pub policy_name: &'a str,
    pub view: ViewMode,
    pub seats: &'a [SeatDeck<'a>],
}

pub struct NativeGameOut {
    pub turns: u32,
    pub decisions: u64,
    pub lands: u32,
    pub casts: u32,
    pub attackers: u32,
    pub life: [i32; N],
    pub winner: i8,
    pub stalled: bool,
    pub start_line: String,
}

fn list_native_codes<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    dec: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

fn start_native<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    cfg: &NativeRunCfg<'_>,
) -> Result<Outcome, String> {
    *g = St::EMPTY;
    *d = Dv::ZERO;
    *x = Scratch::ZERO;
    g.set_rng(&Xoshiro256::from_seed(cfg.seed));
    let decks: Vec<&[u16]> = cfg.seats.iter().map(|s| s.main).collect();
    let cmds: Vec<&[u16]> = cfg.seats.iter().map(|s| s.commanders).collect();
    let has_cmd = cfg.seats.len() > 2 || cmds.iter().any(|c| !c.is_empty());
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: cfg.life as u32,
            format: cfg.format,
        };
        let opts = Options { autopay: true };
        let res = if has_cmd {
            commander::start_with(&mut cx, &setup, &cmds, opts)
        } else {
            game::start_with(&mut cx, &setup, opts)
        };
        res.map_err(|e| format!("start: {e:?}"))?;
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, x);
    step::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env)
        .map_err(|e| format!("first step: {e:?}"))
}

fn choose_native<P: Program>(
    state: (&mut St, &mut Dv, &mut Scratch),
    book: &P,
    pol: &mut Baseline,
    dec: &Decision,
    codes: &[u32],
    cx: &PolCtx,
    view: ViewMode,
) -> u16 {
    let (g, d, x) = state;
    let chars = if pol.info().needs_chars {
        let _ = gx_view::chars::pull(&*g, &mut *d, book, &mut *x);
        Some(d.view())
    } else {
        None
    };
    let names = book.choosable_names();
    match view {
        ViewMode::Masked => answer_with_names(pol, g, chars, dec, codes, cx, names),
        ViewMode::Clairvoyant => {
            let mut cp = ClairvoyantBaseline(*pol);
            let i = answer_clairvoyant_with_names(&mut cp, g, chars, dec, codes, cx, names);
            *pol = cp.0;
            i
        }
    }
}

pub fn play_native_game<P: Program>(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &P,
    cfg: &NativeRunCfg<'_>,
    mut kinds: Option<&mut Kinds>,
) -> Result<NativeGameOut, String> {
    let base_pol =
        baseline(cfg.policy_name).ok_or_else(|| format!("unknown policy {}", cfg.policy_name))?;
    let mut pols: Vec<Baseline> = (0..cfg.seats.len())
        .map(|s| {
            let mut p = base_pol;
            p.reset(cfg.seed, s as u8);
            p
        })
        .collect();
    let mut ords = [0u32; N];
    let mut o = start_native(g, d, x, book, cfg)?;
    let (sg, _) = snapshot_deal(g, cfg.game_idx, cfg.seed, cfg.seats, cfg.life)?;
    let mut start_line = String::new();
    let _ = sg.write(&mut start_line);
    let mut out = NativeGameOut {
        turns: 0,
        decisions: 0,
        lands: 0,
        casts: 0,
        attackers: 0,
        life: [0; N],
        winner: -1,
        stalled: false,
        start_line,
    };
    let mut buf = [0u32; 1024];
    loop {
        let dec = match o {
            Outcome::Decision(dec) => dec,
            Outcome::Over => break,
            Outcome::Halt(k) => {
                out.stalled = true;
                eprintln!("xengine: seed {}: halt at a {k:?} frame", cfg.seed);
                break;
            }
        };
        out.turns = EmitStore::regions(&mut *g).turn_plan.turn_no;
        if out.turns > MAX_TURNS || out.decisions >= MAX_DECISIONS {
            out.stalled = true;
            break;
        }
        let n = list_native_codes(g, d, x, book, &dec, &mut buf);
        let codes = &buf[..n];
        let ans = if dec.kind == DecisionKind::Mulligan {
            codes
                .iter()
                .position(|&c| class_of(c) == class::KEEP)
                .unwrap_or(0) as u16
        } else {
            let s = usize::from(dec.answerer);
            let cx = PolCtx {
                seed: cfg.seed,
                seat: dec.answerer,
                ordinal: ords[s],
                turn: out.turns,
            };
            ords[s] = ords[s].saturating_add(1);
            choose_native((g, d, x), book, &mut pols[s], &dec, codes, &cx, cfg.view)
        };
        if let Some(&c) = codes.get(usize::from(ans)) {
            match decode(c) {
                Action::PlayLand { .. } => out.lands += 1,
                Action::Cast { .. } => out.casts += 1,
                Action::Attack { .. } => out.attackers += 1,
                _ => {}
            }
        }
        if let Some(k) = kinds.as_deref_mut() {
            k.record(&dec, ans);
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, x);
        o = match apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, ans) {
            Ok(next) => next,
            Err(e) => {
                out.stalled = true;
                eprintln!("xengine: seed {}: apply: {e:?}", cfg.seed);
                break;
            }
        };
        out.decisions += 1;
    }
    let r = EmitStore::regions(&mut *g);
    out.turns = r.turn_plan.turn_no;
    for (l, s) in out.life.iter_mut().zip(r.seats.iter()) {
        *l = s.life;
    }
    let winners = r.header.seat_fields[5];
    if !out.stalled && matches!(o, Outcome::Over) && winners.count_ones() == 1 {
        out.winner = winners.trailing_zeros() as i8;
    }
    Ok(out)
}
