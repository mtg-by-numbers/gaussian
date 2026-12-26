//! A board in the middle of combat, for a text that asks for an attacking or a blocking creature
//! (CR 508.1k, 509.1g).
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use super::{Board, X, facts};
use crate::proof::cost::Cost;
use crate::proof::text::Text;
use crate::proof::world::{Before, Thing, World, Zone};
use crate::template::face::Sym;
use crate::template::pass_round;
use gx_state::event::mana;

/// The mana types in the engine's order (CR 106.1b).
const TYPES: &str = "WUBRGC";

/// Lines that add the mana for `cost` where it is needed: a pool is empty again after each step
/// (CR 106.4).
pub(in crate::proof) fn adds(c: usize, cost: &[Sym]) -> Option<Vec<String>> {
    let mut n = [0u32; 6];
    for s in cost {
        match s {
            Sym::Generic(k) => n[5] += k,
            Sym::X => n[5] += X as u32,
            Sym::Color(k) | Sym::Hybrid(k, _) => n[TYPES.find(*k)?] += 1,
            Sym::Other => return None,
        }
    }
    let line = |(ty, k): (usize, &u32)| {
        let word = mana::word(
            mana::key(0, ty as u8, mana::GENERIC),
            u8::try_from(*k).ok()?,
        );
        Some(format!("p{c} op ADD_MANA p{c} {word}"))
    };
    let some = n.iter().enumerate().filter(|(_, k)| **k > 0);
    some.map(line).collect()
}

impl Board {
    /// Has two creatures of an opponent attack the caster, who blocks one of them, or the caster's
    /// attack that opponent, who blocks: whichever gives the text what it asks for. The case then
    /// starts once blockers are declared.
    pub(in crate::proof) fn brawl(&mut self, t: &Text, cost: &Cost, on_field: bool) -> Option<()> {
        let said = format!("{t:?}");
        if !["Attacking", "Blocking"].iter().any(|w| said.contains(w)) {
            return Some(());
        }
        let quiet = self.world.more.prior.is_empty() && self.world.more.active.is_none();
        (quiet && self.first.is_empty()).then_some(())?;
        let c = self.c;
        let fits = |w: &World| {
            if t.targets.is_empty() {
                let mut then = w.clone();
                return then.run(&t.ops).is_some() && facts(&then, c) != facts(w, c);
            }
            let least = |t| w.legal(t).map(|l| l.len() as i64);
            t.targets.iter().all(|t| least(t) >= Some(t.min.max(1)))
        };
        let (w, line, up) = [true, false].into_iter().find_map(|defends| {
            let mut w = self.world.clone();
            let find = |tag: &str| {
                let ready = |t: &Thing| t.tag == tag && t.zone == Zone::Field && !t.tapped;
                w.things.iter().position(ready)
            };
            let (tc, tb, mc) = (find("tc")?, find("tb")?, find("mc")?);
            let s = w.things[tc].ctl;
            let (a, d, by, block) = match defends {
                true => (s, c, vec![tc, tb], (mc, tc)),
                false => (c, s, vec![mc], (tc, mc)),
            };
            let more_at = |seat: usize, used: &[usize], atk: bool| {
                let min = if atk {
                    used.iter().copied().max().map_or(0, |m| m + 1)
                } else {
                    0
                };
                w.things.iter().enumerate().any(|(k, x)| {
                    k >= min
                        && !used.contains(&k)
                        && (x.zone == Zone::Field || k == 0 && on_field)
                        && x.ctl == seat
                        && x.creature()
                        && !x.tapped
                        && (!atk || !x.has("Defender"))
                })
            };
            let atk_done = more_at(a, &by, true);
            let blk_done = more_at(d, &[block.0], false);
            for k in &by {
                w.things[*k].tapped = true;
            }
            w.more.attacking = by.iter().map(|k| (*k, w.things[*k].turns)).collect();
            w.more.blocking = vec![(block.0, w.things[block.0].turns)];
            w.more.brawl = Some(a);
            w.more.active = (a != c).then_some(a);
            w.step = "blockers";
            fits(&w).then_some(())?;
            let h = |k: usize| format!("@{}", w.things[k].tag);
            let mut out = vec![pass_round(a)];
            out.extend(by.iter().map(|k| format!("p{a} attack {} p{d}", h(*k))));
            if atk_done {
                out.push(format!("p{a} attack done"));
            }
            out.push(pass_round(a));
            out.push(format!("p{d} block {} {}", h(block.0), h(block.1)));
            if blk_done {
                out.push(format!("p{d} block done"));
            }
            let mut p = a;
            while p != c {
                out.push(format!("p{p} pass"));
                p = p % 4 + 1;
            }
            out.extend(adds(c, &cost.mana)?);
            Some((w, out.join("\n"), by))
        })?;
        self.world = w;
        self.world.more.prior.push((line, Before::Upright(up)));
        Some(())
    }
}
