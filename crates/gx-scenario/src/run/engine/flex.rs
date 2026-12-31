//! `gx-scenario::run::engine::flex`: how an activation or a turning face up
//! pays its hybrid and Phyrexian symbols when the adapter leaves them to the
//! engine side (CR 107.4e, 107.4f, 601.2b, 602.2b).

use super::verbs::{Answer, Kind};
use super::{CoreEngine, Counts, Either, Full, Game, Layout, ScenarioTape, refused};
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use gx_core::control::{Ctx, FrameKind, activate};
use gx_core::legal::{class, code};
use gx_prog::spell::{FlexPip, GENERIC, Pips, leg};
use gx_state::event::mana;
use gx_state::zone::status;
use gx_view::ce::part::Program;

impl CoreEngine {
    /// Whether the open choice is one a mana ability asks as it makes its mana (CR 605.3b).
    pub fn asks_of_mana_ability(&mut self) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.asks_of_activation().unwrap_or(false),
            Some(Either::N4(g)) => g.asks_of_activation().unwrap_or(false),
            Some(Either::N8(g)) => g.asks_of_activation().unwrap_or(false),
            None => false,
        }
    }

    /// Whether the open decision is an activation's question for its X.
    pub fn asks_x(&mut self) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.activate_asks_x().unwrap_or(false),
            Some(Either::N4(g)) => g.activate_asks_x().unwrap_or(false),
            Some(Either::N8(g)) => g.activate_asks_x().unwrap_or(false),
            None => false,
        }
    }
}

impl<G: Layout> Game<G> {
    /// Whether the open decision is asked from under an activation's frame.
    fn asks_of_activation(&mut self) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let r = self.g.regions();
        let at = |f| gx_core::control::frame_at(r.frames, r.control.used, f);
        Ok(at(dec.frame)
            .and_then(|f| at(f.below))
            .is_some_and(|p| p.kind == FrameKind::Activate))
    }

    /// Answers the hybrid and Phyrexian symbols an `Activate` frame asks at its
    /// announce stage, before its targets (CR 107.4e, 107.4f, 602.2b, 601.2b).
    /// A symbol is paid with what floats and is not needed later
    /// ([`rank_flex_options`]), else with the first payment the engine lists: it
    /// lists only those some completion of the cost pays. Returns the answers
    /// given.
    pub(in crate::run::engine) fn answer_activate_flex(
        &mut self,
        a: &Action,
    ) -> Result<u32, Refusal> {
        let mut n = 0;
        let mut asked = None;
        while self.pending_kind()? == Some((FrameKind::Activate, activate::stage::ANNOUNCE)) {
            if self.activate_asks_x()? {
                // A symbol that asks X again (two X in one cost, CR 107.3a) takes the X
                // the case named for this action.
                // A special action's X is left to be answered at its own question.
                let named = a
                    .args
                    .windows(2)
                    .filter(|_| a.verb == Verb::Activate)
                    .find_map(|w| match w {
                        [Arg::Word(k), Arg::Int(v)] if k == "x" => u32::try_from(*v).ok(),
                        _ => None,
                    });
                if let Some(v) = named
                    && let Ok(k) =
                        self.answer(a, Answer::of(Kind::Announce, code(class::CHOOSE, v)))
                {
                    n += k;
                    continue;
                }
                break;
            }
            let (cost, symbols) = asked.get_or_insert_with(|| {
                let (cost, symbols) = self.symbols_of(a).unwrap_or_default();
                (cost, symbols.into_iter())
            });
            let pip = symbols.next();
            let mut order = pip.map_or(Vec::new(), |pip| {
                let mut pool = [0u32; mana::TYPES];
                for c in gx_core::mana::pool(&mut *self.g, a.seat.0) {
                    pool[usize::from(mana::ty(mana::key_of(c)))] += u32::from(mana::count(c));
                }
                let legal: Vec<u8> = (0..pip.options()).collect();
                rank_flex_options(pip, cost, &legal, &pool, &self.flex_later)
            });
            order.extend((0..4).filter(|o| pip.is_none_or(|p| *o >= p.options())));
            let mut last = None;
            let mut took = None;
            for opt in order {
                match self.answer(
                    a,
                    Answer::of(Kind::Announce, code(class::CHOOSE, opt.into())),
                ) {
                    Ok(k) => {
                        n += k;
                        took = Some(opt);
                        break;
                    }
                    Err(e) => last = Some(e),
                }
            }
            let Some(opt) = took else {
                return Err(last.unwrap_or_else(|| refused("no payment for the symbol")));
            };
            if let Some(pip) = pip {
                pip.apply(opt, cost, &mut 0);
            }
        }
        Ok(n)
    }

    /// Whether the open `Activate` decision asks its activator for X (CR 107.3a,
    /// 602.2b): X's ask is not a hybrid symbol's, and the adapter leaves it to the case.
    fn activate_asks_x(&mut self) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.topic != gx_core::control::Topic::Announce {
            return Ok(false);
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let Some(f) = cx.frame(dec.frame) else {
                return Ok(false);
            };
            Ok(activate::asks_x(&mut cx, f))
        })
    }

    /// The mana cost `a` pays and its symbols in printed order: the ability
    /// `a` names, or the morph, disguise or mana cost of a face-down permanent it
    /// turns up (CR 702.37e, 702.168d, 701.40b).
    fn symbols_of(&mut self, a: &Action) -> Option<(Pips, Vec<FlexPip>)> {
        let Some(Arg::Handle(h)) = a.args.first() else {
            return None;
        };
        let slot = self.live_slot(h)?;
        let s = self.g.regions().slots.get(slot).copied()?;
        let (cost, legs) = if a.verb == Verb::Play {
            if s.status & status::FACE_DOWN == 0 {
                return None;
            }
            let by_mana = (a.args.iter()).any(|w| matches!(w, Arg::Word(w) if w == "mana"));
            let Some(c) = self.prog.morph_cost(s.card).filter(|_| !by_mana) else {
                // CR 701.40b, 701.58b: a manifested or cloaked card's mana cost.
                let cost = self.prog.spell(s.card, 0)?.cost;
                return Some((cost, self.prog.flex_pips(s.card, 0).to_vec()));
            };
            (c, self.prog.morph_flex(s.card))
        } else {
            let index = a.args.windows(2).find_map(|w| match w {
                [Arg::Word(k), Arg::Int(i)] if k == "ability" => u8::try_from(*i).ok(),
                _ => None,
            })?;
            let at = self.ability_face(slot)?;
            let v = gx_view::derive::Buffer::view(&*self.d);
            let ab = gx_view::act_sets::ability_at(&self.prog, &v, Some(at), slot, index)?;
            (ab.cost, ab.costs)
        };
        let symbols = legs.iter().filter(|l| l.kind == leg::FLEX_PIP);
        Some((cost, symbols.map(|l| FlexPip::unpack(l.n)).collect()))
    }
}

impl CoreEngine {
    /// Has `activate` answer the hybrid and Phyrexian symbols of the ability's
    /// cost itself.
    pub fn set_auto_flex(&mut self, on: bool) {
        match &mut self.game {
            Some(Either::N2(g)) => g.auto_flex = on,
            Some(Either::N4(g)) => g.auto_flex = on,
            Some(Either::N8(g)) => g.auto_flex = on,
            None => {}
        }
    }

    /// The mana (`W, U, B, R, G, C`) the case still needs after this action:
    /// a symbol with a choice leaves it alone.
    pub fn set_flex_later(&mut self, later: [u32; mana::TYPES]) {
        match &mut self.game {
            Some(Either::N2(g)) => g.flex_later = later,
            Some(Either::N4(g)) => g.flex_later = later,
            Some(Either::N8(g)) => g.flex_later = later,
            None => {}
        }
    }
}

/// Ranks legal flex-pip options to prefer floating surplus mana over options
/// draining later-needed colours or battlefield sources, then engine order.
pub fn rank_flex_options(
    pip: FlexPip,
    committed: &Pips,
    legal: &[u8],
    pool: &[u32; 6],
    later: &[u32; 6],
) -> Vec<u8> {
    let avail: [u32; 6] = core::array::from_fn(|t| pool[t].saturating_sub(u32::from(committed[t])));
    let gen_c = u32::from(committed[GENERIC]);
    let avail_all = avail.iter().sum::<u32>().saturating_sub(gen_c);
    let sur_all = (0..6)
        .map(|t| avail[t].saturating_sub(later[t]))
        .sum::<u32>()
        .saturating_sub(gen_c);
    let mut ranked = legal.to_vec();
    ranked.sort_by_key(|&opt| {
        if pip.is_life(opt) {
            return (3u8, 0u32, 0i64, opt);
        }
        let (mut add, mut life) = ([0u8; 8], 0u16);
        pip.apply(opt, &mut add, &mut life);
        let (need, has_pool, surplus, is_sur) = match (0..5).find(|&t| add[t] > 0) {
            Some(c) => {
                let (n, s) = (u32::from(add[c]), i64::from(avail[c]) - i64::from(later[c]));
                (n, avail[c] >= n, s, s >= i64::from(n))
            }
            None => {
                let n = u32::from(add[GENERIC]);
                (
                    n,
                    avail_all >= n,
                    i64::from(sur_all) - i64::from(n),
                    sur_all >= n,
                )
            }
        };
        let tier = u8::from(!has_pool) + u8::from(!is_sur);
        (tier, need, -surplus, opt)
    });
    ranked
}

#[cfg(test)]
mod tests {
    use super::rank_flex_options;
    use gx_prog::spell::FlexPip;

    #[test]
    fn rank_flex_prefers_floating_surplus_over_sacrifice_and_scarce_colours() {
        let cases = [
            (FlexPip::hybrid(3, 4), [0, 0, 0, 0, 1, 0], [0; 6], [1, 0]),
            (
                FlexPip::hybrid(2, 3),
                [0, 0, 2, 2, 0, 0],
                [0, 0, 2, 0, 0, 0],
                [1, 0],
            ),
            (FlexPip::two_generic(0), [1, 0, 0, 0, 0, 4], [0; 6], [0, 1]),
            (
                FlexPip::two_generic(0),
                [1, 0, 0, 0, 0, 2],
                [1, 0, 0, 0, 0, 0],
                [1, 0],
            ),
            (FlexPip::phyrexian(4), [0; 6], [0; 6], [0, 1]),
        ];
        for (pip, pool, later, want) in cases {
            assert_eq!(
                rank_flex_options(pip, &[0; 8], &[0, 1], &pool, &later),
                want
            );
        }
    }
}
