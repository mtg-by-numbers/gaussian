use super::{
    MAX_SEATS, act, dealt_pos, dealt_seat, flag_owner, is_seat_ref, kind, seed, step, unpack,
};

/// Context passed to a [`CanonPolicy`] at each canonical decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanonCtx {
    pub seed: u64,
    pub seat: u8,
    pub k: u32,
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub stack_empty: bool,
    pub live: u8,
    pub commanders: [u8; MAX_SEATS],
}

/// A pure parity policy over sorted canonical action options.
pub trait CanonPolicy {
    /// Resets per-game memory for a new game and seat.
    fn reset(&mut self, seed: u64, seat: u8);
    /// Returns the chosen index into sorted `options` (`0` when empty).
    fn pick(&mut self, options: &[u64], kind: u8, purpose: u64, cx: &CanonCtx) -> u16;
}

/// Primary parity policy: deterministic rules over object refs.
#[derive(Clone, Copy, Debug)]
pub struct CanonFixed {
    turn: u16,
    activations: u8,
}

impl Default for CanonFixed {
    fn default() -> Self {
        Self::new()
    }
}

impl CanonFixed {
    /// Creates a new `CanonFixed` policy.
    pub const fn new() -> Self {
        Self {
            turn: u16::MAX,
            activations: 0,
        }
    }

    fn find_act(options: &[u64], target_act: u8) -> Option<u16> {
        for (i, &code) in options.iter().enumerate() {
            if unpack(code).act == target_act {
                return Some(i as u16);
            }
        }
        None
    }

    fn pick_priority(&mut self, options: &[u64], cx: &CanonCtx) -> u16 {
        if cx.active == cx.seat && cx.stack_empty {
            if cx.step == step::PRECOMBAT_MAIN {
                if let Some(i) = Self::find_act(options, act::PLAY_LAND) {
                    return i;
                }
                let cmd_n = cx.commanders[usize::from(cx.seat) % MAX_SEATS];
                for (i, &code) in options.iter().enumerate() {
                    let u = unpack(code);
                    if u.act == act::CAST
                        && dealt_seat(u.a) == Some(cx.seat)
                        && dealt_pos(u.a).is_some_and(|p| p < cmd_n)
                    {
                        return i as u16;
                    }
                }
            } else if cx.step == step::POSTCOMBAT_MAIN {
                if let Some(i) = Self::find_act(options, act::CAST) {
                    return i;
                }
                if self.turn != cx.turn {
                    self.turn = cx.turn;
                    self.activations = 0;
                }
                if self.activations < 4
                    && let Some(i) = Self::find_act(options, act::ACTIVATE)
                {
                    self.activations += 1;
                    return i;
                }
            }
        }
        Self::find_act(options, act::PASS).unwrap_or(0)
    }

    fn pick_attack(options: &[u64], cx: &CanonCtx) -> u16 {
        let mut best_opp: Option<(u16, u16)> = None;
        let mut first_atk: Option<u16> = None;
        for (i, &code) in options.iter().enumerate() {
            let u = unpack(code);
            if u.act != act::ATTACK {
                continue;
            }
            if first_atk.is_none() {
                first_atk = Some(i as u16);
            }
            if is_seat_ref(u.b) && u.b as u8 != cx.seat && (cx.live & (1u8 << u.b)) != 0 {
                let better = match best_opp {
                    None => true,
                    Some((b, _)) => u.b < b,
                };
                if better {
                    best_opp = Some((u.b, i as u16));
                }
            }
        }
        if let Some((_, idx)) = best_opp {
            return idx;
        }
        if let Some(idx) = first_atk {
            return idx;
        }
        Self::find_act(options, act::NO_ATTACK).unwrap_or(0)
    }

    fn pick_target(options: &[u64], cx: &CanonCtx) -> u16 {
        let mut opp_seat: Option<(u16, u16)> = None;
        let mut opp_obj: Option<u16> = None;
        for (i, &code) in options.iter().enumerate() {
            let u = unpack(code);
            if u.act != act::TARGET {
                continue;
            }
            if is_seat_ref(u.b) && u.b as u8 != cx.seat {
                if opp_seat.is_none_or(|(b, _)| u.b < b) {
                    opp_seat = Some((u.b, i as u16));
                }
            } else if opp_obj.is_none() && flag_owner(u.flags).is_some_and(|o| o != cx.seat) {
                opp_obj = Some(i as u16);
            }
        }
        if let Some((_, idx)) = opp_seat {
            return idx;
        }
        opp_obj.unwrap_or(0)
    }
}

impl CanonPolicy for CanonFixed {
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.turn = u16::MAX;
        self.activations = 0;
    }

    fn pick(&mut self, options: &[u64], dec_kind: u8, _purpose: u64, cx: &CanonCtx) -> u16 {
        if options.is_empty() {
            return 0;
        }
        match dec_kind {
            kind::MULLIGAN => Self::find_act(options, act::KEEP).unwrap_or(0),
            kind::PRIORITY => self.pick_priority(options, cx),
            kind::ATTACK => Self::pick_attack(options, cx),
            kind::BLOCK => Self::find_act(options, act::DONE).unwrap_or(0),
            kind::CHOOSE => Self::pick_target(options, cx),
            _ => 0,
        }
    }
}

/// Most times one seat's `CanonRandom` chooses the same ability (`ACTIVATE` with the same source
/// and ordinal) in one turn; past it, any other listed option is drawn instead. CR 602.1 sets no
/// limit on activations: this bounds a policy artefact (a free repeatable ability drawn about half
/// the time it is offered), not a rule.
pub const CANON_RANDOM_ACTIVATION_CAP: u8 = 8;

const ACT_SLOTS: usize = 24;

/// Secondary parity policy: uniform draw using the shared seeding contract
/// (`decision_seed(seed, seat, k)` reduced into `0..n` by multiply-shift). Its one memory is the
/// per-turn count of each `ACTIVATE` ability it chose: once an ability was chosen
/// [`CANON_RANDOM_ACTIVATION_CAP`] times this turn it is dropped from the draw while another
/// option is listed (the draw is then over the remaining options, in order). Below the cap the
/// draw is the plain one.
#[derive(Clone, Copy, Debug)]
pub struct CanonRandom {
    turn: u16,
    len: u8,
    /// `(source, ordinal, times chosen this turn)`; a full table stops counting new abilities.
    acts: [(u16, u16, u8); ACT_SLOTS],
}

impl Default for CanonRandom {
    fn default() -> Self {
        Self::new()
    }
}

impl CanonRandom {
    /// Creates a new `CanonRandom` policy.
    pub const fn new() -> Self {
        Self {
            turn: u16::MAX,
            len: 0,
            acts: [(0, 0, 0); ACT_SLOTS],
        }
    }

    fn count(&self, a: u16, x: u16) -> u8 {
        self.acts[..usize::from(self.len)]
            .iter()
            .find(|e| e.0 == a && e.1 == x)
            .map_or(0, |e| e.2)
    }

    fn capped(&self, code: u64) -> bool {
        let u = unpack(code);
        u.act == act::ACTIVATE && self.count(u.a, u.x) >= CANON_RANDOM_ACTIVATION_CAP
    }

    fn record(&mut self, code: u64) {
        let u = unpack(code);
        if u.act != act::ACTIVATE {
            return;
        }
        let n = usize::from(self.len);
        if let Some(e) = self.acts[..n].iter_mut().find(|e| e.0 == u.a && e.1 == u.x) {
            e.2 = e.2.saturating_add(1);
        } else if n < ACT_SLOTS {
            self.acts[n] = (u.a, u.x, 1);
            self.len += 1;
        }
    }
}

impl CanonPolicy for CanonRandom {
    fn reset(&mut self, _seed: u64, _seat: u8) {
        *self = Self::new();
    }

    fn pick(&mut self, options: &[u64], _kind: u8, _purpose: u64, cx: &CanonCtx) -> u16 {
        if options.is_empty() {
            return 0;
        }
        if self.turn != cx.turn {
            self.turn = cx.turn;
            self.len = 0;
        }
        let d = seed::decision_seed(cx.seed, cx.seat, u64::from(cx.k));
        let open = options.iter().filter(|&&c| !self.capped(c)).count();
        let idx = if open == 0 || open == options.len() {
            seed::reduce(d, options.len() as u32) as usize
        } else {
            let j = seed::reduce(d, open as u32) as usize;
            options
                .iter()
                .enumerate()
                .filter(|&(_, &c)| !self.capped(c))
                .nth(j)
                .map_or(0, |(i, _)| i)
        };
        self.record(options[idx]);
        idx as u16
    }
}
