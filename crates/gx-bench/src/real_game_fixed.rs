// Fixed-deck Commander game setup and runner at one layout, included by
// `transition.rs` right after `real_game.rs`.

impl RealWorld {
    /// Seats an already-loaded four-deck Commander program at `seed`.
    fn commander_game_from(
        c: crate::real_cmdr::RealCmdr,
        seed: u64,
        options: game::Options,
    ) -> Result<Option<CmdrStart>, Error> {
        let colours: [u8; 4] = core::array::from_fn(|k| {
            c.facts
                .get(usize::from(c.commanders[k]))
                .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
        });
        let seating = Seating {
            libraries: core::array::from_fn(|i| c.decks[i % 4].clone()),
            commanders: core::array::from_fn(|i| Some(c.commanders[i % 4])),
            partners: [None; N],
            seed,
            commander: true,
            options,
            policy: Policy::Commander,
            record: true,
        };
        let real = Real {
            lowerable: c.book.len(),
            book: c.book,
            decks: c.decks,
            names: c.names,
            colours,
            spells: [crate::real_cmdr::SPELLS; 4],
            facts: c.facts,
        };
        let (w, d) = Self::seat(real, seating)?;
        Ok(Some((w, d, c.families)))
    }

    /// The Commander game of [`crate::real_cmdr::load_fixed`]'s four pinned
    /// decks at `seed`: a commander at every seat, Commander rules, the
    /// Commander policy, recorded. `Ok(None)` when the release is absent.
    pub fn commander_game_fixed(
        seed: u64,
        options: game::Options,
    ) -> Result<Option<CmdrStart>, Error> {
        if N != 4 {
            return Err(Error::at("real_cmdr_game", "four-seat decks only"));
        }
        let c = match crate::real_cmdr::load_fixed() {
            Ok(c) => c,
            Err(real::Missing::Absent) => return Ok(None),
            Err(e) => return Err(real_error(e)),
        };
        Self::commander_game_from(c, seed, options)
    }

    /// An unstarted, unrecorded world holding `real`'s program and zeroed
    /// buffers, ready for [`Self::reset_commander`].
    pub fn unstarted(real: Real, policy: Policy) -> Self {
        Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            real,
            land_turn: [u32::MAX; N],
            turn: 0,
            active: u8::MAX,
            stats: RealStats::default(),
            policy,
            cmdr: CmdrStats::default(),
            reach: None,
            acts_turn: (u32::MAX, 0),
            seed: 0,
            ordinals: [0; N],
            codes: Some(Box::new([0; 512])),
        }
    }

    /// Resets store, `derived`, `Scratch` and policy counters in place (zero
    /// allocations), starts a Commander game at `seed` with `NoJournal` and
    /// steps to its first decision.
    pub fn reset_commander(
        &mut self,
        libraries: &[&[u16]; N],
        commanders: &[&[u16]; N],
        seed: u64,
        options: game::Options,
    ) -> Result<Decision, Error> {
        *self.g = St::EMPTY;
        *self.d = Dv::ZERO;
        *self.x = Scratch::ZERO;
        self.g.set_rng(&Xoshiro256::from_seed(seed));
        self.land_turn = [u32::MAX; N];
        self.turn = 0;
        self.active = u8::MAX;
        self.stats = RealStats::default();
        self.stats.commanders = commanders.iter().filter(|c| !c.is_empty()).count() as u32;
        self.cmdr = CmdrStats { memo: Memory::seeded(seed), ..CmdrStats::default() };
        self.acts_turn = (u32::MAX, 0);
        self.seed = seed;
        self.ordinals = [0; N];
        // The reset game is unrecorded (`NoJournal`); a kept `Reach` would
        // run it under `Full` and add to the previous game's counts.
        self.reach = None;
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.real.book, &mut *self.x);
            let life = gx_core::control::commander::starting_life(0, N).unwrap_or(20);
            let setup = Setup {
                decks: libraries,
                life,
                format: 0,
            };
            let mut log = ();
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            gx_core::control::commander::start_with(&mut cx, &setup, commanders, options)
                .map_err(Error::of("start"))?;
        }
        let o = self.step().map_err(Error::of("first step"))?;
        decision(o, "first step")
    }

    /// The code at index `i` of the list posed for `d` (`u32::MAX`: not listed).
    fn code_at(&self, d: &Decision, i: u16) -> u32 {
        legal::posed(&*self.x, &*self.g, d)
            .and_then(|c| c.get(usize::from(i)))
            .copied()
            .unwrap_or(u32::MAX)
    }

    /// The live store (for blob encoding and equality checks).
    pub fn store(&self) -> &St {
        &self.g
    }
}

/// Runs a started Commander game to its end or past `turns` turns under the
/// armed checking allocator.
fn real_cmdr_play_world(start: CmdrStart, turns: u32) -> Result<CmdrRun, Error> {
    let (mut w, mut d, families) = start;
    let a = gx_alloc::check::arm();
    let mut r = Ok(());
    while w.stats.turns <= turns {
        match w.play_j::<Full>(&d) {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(_) => break,
            Err(e) => {
                r = Err(e);
                break;
            }
        }
    }
    w.stats.allocs = a.disarm();
    r?;
    let n2 = 2 * N;
    let (casts, cmd_damage, poison, drew_empty) = {
        let rg = EmitStore::regions(&mut *w.g);
        let casts = core::array::from_fn(|s| {
            rg.seats.get(s).map_or([0; 2], |x| {
                [
                    gx_state::event::emit::commander::casts(x, 0),
                    gx_state::event::emit::commander::casts(x, 1),
                ]
            })
        });
        let dmg = core::array::from_fn(|v| {
            rg.cmd_damage
                .get(v * n2..(v + 1) * n2)
                .map_or((0, 0), |c| {
                    (
                        c.iter().map(|&b| u32::from(b)).sum(),
                        c.iter().copied().max().unwrap_or(0),
                    )
                })
        });
        let poison = core::array::from_fn(|s| rg.seats.get(s).map_or(0, |x| x.poison));
        let drew = rg.seats.iter().take(N).enumerate().fold(0u8, |m, (i, x)| {
            if x.flags & zone::DREW_EMPTY != 0 {
                m | 1 << i
            } else {
                m
            }
        });
        (casts, dmg, poison, drew)
    };
    let left = w.g.header.seat_fields[4];
    let Some(reach) = w.reach.take() else {
        return Err(Error::at("real_cmdr_play", "no record"));
    };
    Ok(CmdrRun {
        stats: w.stats,
        cmdr: w.cmdr,
        reach,
        real: w.real,
        families,
        casts,
        cmd_damage,
        poison,
        drew_empty,
        left,
    })
}

/// Plays the fixed-deck Commander game at `seed` for up to `turns` turns.
/// `Ok(None)` when the release is absent.
pub fn real_cmdr_play_fixed(seed: u64, turns: u32) -> Result<Option<CmdrRun>, Error> {
    let Some(start) = RealWorld::commander_game_fixed(seed, game::Options::DEFAULT)? else {
        return Ok(None);
    };
    real_cmdr_play_world(start, turns).map(Some)
}

/// Plays the Commander game at `seed` for up to `turns` turns.
/// `Ok(None)` when the release is absent.
pub fn real_cmdr_play(seed: u64, turns: u32) -> Result<Option<CmdrRun>, Error> {
    let Some(start) = RealWorld::commander_game(seed, game::Options::DEFAULT)? else {
        return Ok(None);
    };
    real_cmdr_play_world(start, turns).map(Some)
}

/// `real_cmdr_game`: one policy step of the four-seat Commander game of
/// [`crate::real_cmdr::load_fixed`]'s decks per unit (seed 3, recorded); a
/// game that ends, or reaches [`BENCH_TURNS`], restarts from its first
/// decision. Skips (zero work) when the release is absent.
pub fn real_cmdr_game(n: u64) -> Result<Run, Error> {
    let Some((mut w, first, _)) = RealWorld::commander_game_fixed(3, game::Options::DEFAULT)? else {
        eprintln!("real_cmdr_game: SKIP: {}", gx_front::ogram::ABSENT);
        return Ok(Run::default());
    };
    let Some((mut snap, _, _)) = RealWorld::commander_game_fixed(3, game::Options::DEFAULT)? else {
        return Ok(Run::default());
    };
    snap.copy_from(&w);
    let mut d = first;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            match w.play_j::<Full>(&d)? {
                Outcome::Decision(next) if w.stats.turns <= BENCH_TURNS => d = next,
                _ => {
                    w.copy_from(&snap);
                    d = first;
                }
            }
            work += 1;
        }
        Ok(work)
    })
}
