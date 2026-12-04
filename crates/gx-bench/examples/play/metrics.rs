//! Per-seat metrics of a run (`[run] metrics = true`): what each seat
//! position decided, whom it attacked and targeted, the life each seat lost on
//! each seat's turns, cards out of library, turns taken, who started, wins and
//! eliminations. Read from the store before and after every decision, so the
//! policy and the engine are untouched. Printed as text tables on stderr.

use std::fmt::Write as _;

use gx_bench::transition::n4::RealWorld;
use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::{arg_of, class, class_of};
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

const N: usize = 4;

/// The action columns of [`Metrics::kinds`].
pub const KINDS: [&str; 11] = [
    "pass", "land", "mana", "cast", "activate", "attack", "block", "choose", "done", "mulligan",
    "other",
];

fn kind_col(code: u32) -> usize {
    match class_of(code) {
        class::PASS => 0,
        class::SPECIAL => 1,
        class::MANA => 2,
        class::CAST => 3,
        class::ACTIVATE => 4,
        class::ATTACK => 5,
        class::BLOCK => 6,
        class::CHOOSE => 7,
        class::DONE => 8,
        class::KEEP | class::MULLIGAN => 9,
        _ => 10,
    }
}

fn header(w: &RealWorld, field: usize) -> u8 {
    w.store()
        .header
        .seat_fields
        .get(field)
        .copied()
        .unwrap_or(u8::MAX)
}

fn active(w: &RealWorld) -> usize {
    usize::from(header(w, core::mem::offset_of!(SeatHeader, active)))
}

fn lives(w: &RealWorld) -> [i32; N] {
    core::array::from_fn(|s| w.store().seats.get(s).map_or(0, |x| x.life))
}

fn library(w: &RealWorld) -> [u32; N] {
    let mut n = [0u32; N];
    for sl in w.store().slots.iter() {
        for (s, k) in n.iter_mut().enumerate() {
            *k += u32::from(sl.zone == zone::library(s));
        }
    }
    n
}

/// One game's running state.
#[derive(Default)]
struct Game {
    life: [i32; N],
    library: [u32; N],
    left: u8,
    turn: u32,
    started: bool,
}

/// Sums over every game of a run, by seat position.
#[derive(Default)]
pub struct Metrics {
    pub games: u32,
    /// `kinds[s][k]`: decisions seat `s` answered with an action of [`KINDS`] `k`.
    pub kinds: [[u64; KINDS.len()]; N],
    /// `attacks[a][t]`: attackers seat `a` declared at seat `t`.
    pub attacks: [[u64; N]; N],
    /// `players[c][t]`: player targets seat `c` chose naming seat `t`.
    pub players: [[u64; N]; N],
    /// `objects[c][o]`: object targets seat `c` chose that seat `o` owned then.
    pub objects: [[u64; N]; N],
    /// `lost[a][v]`: life seat `v` lost while seat `a` was the active player.
    pub lost: [[i64; N]; N],
    /// Cards that left each seat's library (draws, mills, searches).
    pub drawn: [u64; N],
    pub turns: [u64; N],
    pub starts: [u64; N],
    pub wins: [u64; N],
    pub eliminated: [u64; N],
    /// Sum of the turn numbers each seat was eliminated on.
    pub elim_turn_sum: [u64; N],
    g: Game,
}

impl Metrics {
    /// Before the decision `d` is answered.
    pub fn before(&mut self, w: &RealWorld, d: &Decision) {
        if !self.g.started && d.kind == DecisionKind::Priority {
            self.g.started = true;
            self.starts[active(w) & 3] += 1;
            self.g.library = library(w);
        }
        if self.g.started && w.stats.turns != self.g.turn {
            self.g.turn = w.stats.turns;
            self.turns[active(w) & 3] += 1;
        }
    }

    /// After `d` was answered with `code` (`u32::MAX`: none).
    pub fn after(&mut self, w: &RealWorld, d: &Decision, code: u32) {
        let s = usize::from(d.seat) & 3;
        if code != u32::MAX {
            self.kinds[s][kind_col(code)] += 1;
            let a = arg_of(code);
            if class_of(code) == class::ATTACK
                && let gx_core::legal::operand::Action::Attack {
                    target: gx_core::legal::operand::Ref::Seat(t),
                    ..
                } = gx_core::legal::operand::decode(code)
            {
                self.attacks[s][usize::from(t) & 3] += 1;
            } else if class_of(code) == class::CHOOSE && d.topic == Topic::Target {
                if a < 16 {
                    self.players[s][a as usize & 3] += 1;
                } else if let Some(o) = w.store().slots.get((a - 16) as usize) {
                    self.objects[s][usize::from(o.owner()) & 3] += 1;
                }
            }
        }
        self.observe(w);
    }

    fn observe(&mut self, w: &RealWorld) {
        let now = lives(w);
        if self.g.started {
            let a = active(w) & 3;
            for (v, (&was, &is)) in self.g.life.iter().zip(&now).enumerate() {
                let d = i64::from(was) - i64::from(is);
                if d > 0 {
                    self.lost[a][v] += d;
                }
            }
        }
        self.g.life = now;
        let left = header(w, core::mem::offset_of!(SeatHeader, left));
        for s in 0..N {
            if left & !self.g.left & (1 << s) != 0 {
                self.eliminated[s] += 1;
                self.elim_turn_sum[s] += u64::from(w.stats.turns);
            }
        }
        self.g.left = left;
    }

    /// The game ended (or was cut off) in `w`.
    pub fn end(&mut self, w: &RealWorld) {
        self.games += 1;
        let lib = library(w);
        for (s, &now) in lib.iter().enumerate() {
            self.drawn[s] += u64::from(self.g.library[s].saturating_sub(now));
            self.wins[s] += u64::from(w.stats.winners >> s & 1);
        }
        self.g = Game::default();
    }

    /// The tables, one row per seat position.
    pub fn table(&self) -> String {
        let g = f64::from(self.games.max(1));
        let mut o = format!(
            "per-seat metrics over {} games (seat position)\n\n",
            self.games
        );
        o += "decisions by action, per game\nseat";
        for k in KINDS {
            let _ = write!(o, "\t{k}");
        }
        o += "\n";
        for (s, row) in self.kinds.iter().enumerate() {
            let _ = write!(o, "s{s}");
            for v in row {
                let _ = write!(o, "\t{:.1}", *v as f64 / g);
            }
            o += "\n";
        }
        let matrix = |o: &mut String, title: &str, m: &[[u64; N]; N]| {
            let _ = writeln!(o, "\n{title}, per game (row -> column)\n\ts0\ts1\ts2\ts3");
            for (s, row) in m.iter().enumerate() {
                let _ = write!(o, "s{s}");
                for v in row {
                    let _ = write!(o, "\t{:.1}", *v as f64 / g);
                }
                o.push('\n');
            }
        };
        matrix(&mut o, "attackers declared", &self.attacks);
        matrix(
            &mut o,
            "player targets (spells and abilities)",
            &self.players,
        );
        matrix(
            &mut o,
            "object targets, by the object's owner",
            &self.objects,
        );
        let lost: [[u64; N]; N] = core::array::from_fn(|a| {
            core::array::from_fn(|v| u64::try_from(self.lost[a][v]).unwrap_or(0))
        });
        matrix(
            &mut o,
            "life lost by column seat on row seat's turns",
            &lost,
        );
        o += "\nseat\tstarts\tturns/g\tlib out/g\tlife lost/g\twins\twin %\telim\tmean elim turn\n";
        for s in 0..N {
            let taken: u64 = lost.iter().map(|r| r[s]).sum();
            let et = if self.eliminated[s] == 0 {
                0.0
            } else {
                self.elim_turn_sum[s] as f64 / self.eliminated[s] as f64
            };
            let _ = writeln!(
                o,
                "s{s}\t{}\t{:.1}\t{:.1}\t{:.1}\t{}\t{:.1}\t{}\t{et:.1}",
                self.starts[s],
                self.turns[s] as f64 / g,
                self.drawn[s] as f64 / g,
                taken as f64 / g,
                self.wins[s],
                100.0 * self.wins[s] as f64 / g,
                self.eliminated[s],
            );
        }
        o
    }
}
