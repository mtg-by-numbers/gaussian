//! `gx-scenario::run::engine::snapshot`: one read of a whole game, every
//! zone and object at once, for a harness that prints every fact rather
//! than checking one (the corpus adapter, docs/compliance.md). It writes
//! nothing the run reads: counters are counted as `observe` counts them.

use super::*;
use gx_state::event::tally;
use gx_state::zone::status;
use gx_view::derive::Buffer;

/// One object as the game holds it now.
#[derive(Clone, Debug, Default)]
pub struct ObjectRead {
    pub slot: usize,
    /// The handles whose card this slot holds now (CR 400.7: the card's).
    pub handles: Vec<String>,
    /// The object's current name after layer 1 (CR 201.2, 708.2), or `None`
    /// when it has none (a face-down object or an emblem).
    pub name: Option<String>,
    pub owner: u8,
    pub controller: u8,
    pub status: u16,
    pub damage: u32,
    /// Counter kinds by scenario name, nonzero only.
    pub counters: Vec<(String, u32)>,
    /// 02-signature card type, supertype and colour bits after the layers.
    pub types: u16,
    pub supertypes: u8,
    pub colours: u8,
    pub subtypes: Vec<String>,
    pub power: i16,
    pub toughness: i16,
}

impl ObjectRead {
    pub fn tapped(&self) -> bool {
        self.status & status::TAPPED != 0
    }
    pub fn sick(&self) -> bool {
        self.status & status::SICK != 0
    }
    pub fn token(&self) -> bool {
        self.status & status::TOKEN != 0
    }
    pub fn face_down(&self) -> bool {
        self.status & status::FACE_DOWN != 0
    }
    pub fn phased_out(&self) -> bool {
        self.status & status::PHASED_OUT != 0
    }
}

/// One seat as the game holds it now.
#[derive(Clone, Copy, Debug, Default)]
pub struct SeatRead {
    pub life: i32,
    pub left: bool,
    pub drew_empty: bool,
    /// This turn's tallies (CR 305.2, 121, 601.2i).
    pub lands: u8,
    pub draws: u16,
    pub casts: u16,
    pub poison: u16,
    pub energy: u16,
    pub rad: u16,
    /// Mana units in the pool.
    pub pool: u32,
}

/// A whole game, read once.
#[derive(Clone, Debug, Default)]
pub struct GameRead {
    pub seats: Vec<SeatRead>,
    /// Each zone's objects, top first: (zone, its seat for the per-seat zones).
    pub zones: Vec<(Zone, Option<u8>, Vec<ObjectRead>)>,
    pub turn: u32,
    pub active: u8,
    /// The step's scenario word (`dsl::STEPS`).
    pub step: &'static str,
    /// The pending decision: answering seat and kind word; `None` when the game is over.
    pub decision: Option<(u8, &'static str)>,
    /// Triggered abilities waiting to be put on the stack.
    pub pending_triggers: usize,
    /// `Shuffle` events since the first action.
    pub shuffles: u32,
}

impl CoreEngine {
    /// What printed ability `n` (from 0) of the object `handle` names is,
    /// on the face the engine reads (CR 113.1, 602.1): `Missing` before a
    /// setup, for a scenario `def` card, or for a handle with no object.
    pub fn printed_ability(&mut self, handle: &str, n: usize) -> super::Printed {
        match &mut self.game {
            Some(Either::N2(g)) => g.printed_ability(handle, n),
            Some(Either::N4(g)) => g.printed_ability(handle, n),
            Some(Either::N8(g)) => g.printed_ability(handle, n),
            None => super::Printed::Missing,
        }
    }

    /// Reads the whole current game; `None` before a setup.
    pub fn read(&mut self) -> Option<Result<GameRead, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.read()),
            Some(Either::N4(g)) => Some(g.read()),
            Some(Either::N8(g)) => Some(g.read()),
            None => None,
        }
    }

    /// The current store as its canonical blob (12-state-blob); `None`
    /// before a setup.
    pub fn state_blob(&mut self) -> Option<Result<Vec<u8>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.blob()),
            Some(Either::N4(g)) => Some(g.blob()),
            Some(Either::N8(g)) => Some(g.blob()),
            None => None,
        }
    }

    /// Saves and restores the game through its blob: the store is encoded,
    /// decoded into a fresh store that must encode to the same bytes, and
    /// swapped in; `derived` is zeroed and every view pulled again (D4).
    /// `NotImpl` when state outside the store is live (an `op ... may`
    /// waiting, a deferred concession); `Refused` when the round trip
    /// differs. `None` before a setup.
    pub fn checkpoint(&mut self) -> Option<Result<(), Refusal>> {
        gx_state::mutant::with(self.mutation.engine_point(), || match &mut self.game {
            Some(Either::N2(g)) => Some(g.checkpoint()),
            Some(Either::N4(g)) => Some(g.checkpoint()),
            Some(Either::N8(g)) => Some(g.checkpoint()),
            None => None,
        })
    }
}

impl<G: Layout> Game<G> {
    fn printed_ability(&mut self, handle: &str, n: usize) -> super::Printed {
        let face = self
            .slot_of(handle)
            .ok()
            .and_then(|slot| self.ability_face(slot as usize));
        match (&self.prog, face) {
            (super::Prog::Real(book), Some((card, f))) => book.printed(card, f, n),
            _ => super::Printed::Missing,
        }
    }

    fn blob(&mut self) -> Result<Vec<u8>, Refusal> {
        let mut out = vec![0u8; G::MAX_BYTES];
        let n = self
            .g
            .encode(&mut out)
            .map_err(|e| refused(format!("encoding the store: {e:?}")))?;
        out.truncate(n);
        Ok(out)
    }

    fn checkpoint(&mut self) -> Result<(), Refusal> {
        if self.may.is_some() || self.deferred != 0 {
            return Err(not_impl("harness state outside the store is open"));
        }
        let saved = self.blob()?;
        let mut restored = G::fresh();
        restored
            .decode(&saved)
            .map_err(|e| refused(format!("decoding the blob: {e:?}")))?;
        let mut again = vec![0u8; G::MAX_BYTES];
        let n = restored
            .encode(&mut again)
            .map_err(|e| refused(format!("encoding the restored store: {e:?}")))?;
        if again[..n] != saved[..] {
            return Err(refused("the restored store encodes to other bytes"));
        }
        self.g = restored;
        *self.d = *G::fresh_derived();
        super::views::pull_all(self).map_err(refused)
    }

    fn read(&mut self) -> Result<GameRead, Refusal> {
        let decision = self
            .pending()?
            .map(|d| (d.answerer, super::observe::kind_name(d.kind)));
        let mut zones = Vec::new();
        for s in 0..self.seats {
            for z in [Zone::Library, Zone::Hand, Zone::Graveyard] {
                zones.push((z, Some(s), self.zone_read(z, usize::from(s))?));
            }
        }
        for z in [Zone::Battlefield, Zone::Stack, Zone::Exile, Zone::Command] {
            zones.push((z, None, self.zone_read(z, 0)?));
        }
        let r = self.g.regions();
        let left = r.header.seat_fields[4];
        let seats = (0..usize::from(self.seats))
            .map(|i| {
                let s = &r.seats[i];
                let h = &r.history[i];
                SeatRead {
                    life: s.life,
                    left: left & (1 << i) != 0,
                    drew_empty: s.flags & zone::DREW_EMPTY != 0,
                    lands: s.lands_played,
                    draws: h[tally::DRAWS],
                    casts: h[tally::CASTS],
                    poison: s.poison,
                    energy: s.energy,
                    rad: s.rad,
                    pool: 0,
                }
            })
            .collect::<Vec<_>>();
        let pending_triggers = (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count();
        let (turn, active, cursor) = (
            r.turn_plan.turn_no,
            r.turn_plan.active,
            usize::from(r.turn_plan.cursor),
        );
        let mut seats = seats;
        for (i, s) in seats.iter_mut().enumerate() {
            s.pool = self.pool_units(i);
        }
        Ok(GameRead {
            seats,
            zones,
            turn,
            active,
            step: dsl::STEPS.get(cursor).copied().unwrap_or("?"),
            decision,
            pending_triggers,
            shuffles: self.log.of(EventKind::Shuffle as u8),
        })
    }

    fn zone_read(&mut self, z: Zone, seat: usize) -> Result<Vec<ObjectRead>, Refusal> {
        let zn = self.zone_number(z, seat);
        let slots: Vec<u16> = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        };
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk)
            .map_err(|e| refused(format!("chars pull failed: {e:?}")))?;
        let mut out = Vec::with_capacity(slots.len());
        for sl in slots {
            let si = usize::from(sl);
            let s = self.g.regions().slots[si];
            let v = self.d.view();
            let e = gx_view::chars::get(&v, si);
            let mut o = ObjectRead {
                slot: si,
                owner: s.owner(),
                controller: e.map_or(s.owner(), |e| e.controller()),
                status: s.status,
                damage: u32::from(s.damage),
                ..ObjectRead::default()
            };
            if let Some(e) = e {
                o.name = (e.name != 0)
                    .then(|| self.prog.name_of(e.name).map(str::to_string))
                    .flatten();
                o.types = gx_view::chars::types(&e);
                o.supertypes = gx_view::sba_cand::supertypes(&e);
                o.colours = gx_view::chars::colours(&e);
                o.power = gx_view::chars::power(&v, si).unwrap_or(0);
                o.toughness = gx_view::chars::toughness(&v, si).unwrap_or(0);
                o.subtypes = gx_view::chars::subtypes(&self.prog, &e)
                    .iter()
                    .filter(|&&id| id != 0)
                    .filter_map(|&id| self.prog.subtype_name(id).map(str::to_string))
                    .collect();
            }
            let same: Vec<String> = self
                .handles
                .iter()
                .filter(|(_, b)| b.card == s.card)
                .map(|(h, _)| h.clone())
                .collect();
            for h in same {
                if self.live_slot(&h) == Some(si) || self.follow(&h) == Some(si) {
                    o.handles.push(h);
                }
            }
            if z == Zone::Battlefield {
                let obj = ObjRef {
                    slot: sl,
                    incarnation: s.incarnation,
                };
                let kinds: Vec<(String, u8)> =
                    self.counters.iter().map(|(k, v)| (k.clone(), *v)).collect();
                for (k, id) in kinds {
                    if matches!(k.as_str(), "poison" | "rad" | "energy") {
                        continue;
                    }
                    match self.count_counters(obj, id) {
                        Some(0) => {}
                        Some(c) => o.counters.push((k, c)),
                        None => return Err(refused(format!("counting {k} failed"))),
                    }
                }
            }
            out.push(o);
        }
        Ok(out)
    }
}
