//! `gx-bench::real`: a program of real cards, compiled from the pinned
//! oracle-grammar release through the front-end proof of concept
//! (`gx-front::lower`, `gx-compile::poc`), and the four decks the
//! `real_game` bench and test play.
//!
//! Decks are picked deterministically from the lowerable pool: the four
//! colours with the most lowerable mono-coloured nonland cards (ties in
//! WUBRG order) each give one deck of that colour's basic land plus its
//! lowerable mono-coloured and colourless nonland cards, one copy each, in
//! (mana value, Oracle id) order, up to [`SPELLS`] cards; the rest of the
//! 100 are that basic land. Card names stay in memory (and in an optional
//! gitignored deck list); nothing here is card text.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_compile::poc::{Row, compile, types};
use gx_front::{lower, ogram};
use gx_prog::spell::{Ability, Spell};
use gx_state::event::mana;
use gx_view::ce::part::{Face, Part, Program, Static};

/// Nonland cards per deck, at most (the rest are basic lands).
pub const SPELLS: usize = 60;
/// Cards per deck.
pub const DECK: usize = 100;
/// Routine ids of mana abilities: `ABILITIES + card * 8 + i`.
const ABILITIES: u16 = 0x4000;

/// The real-card program: one compiled row per card id (id = index + 1).
pub struct RealBook {
    rows: Vec<Row>,
    /// One mana word per (row, ability), as `ADD_MANA`'s `k0`.
    words: Vec<Vec<[u32; 1]>>,
}

/// The decks and the program they are built from.
pub struct Real {
    /// The program.
    pub book: RealBook,
    /// Four decks of card ids.
    pub decks: [Vec<u16>; 4],
    /// Names per card id (index = id - 1), for a gitignored deck list only.
    pub names: Vec<String>,
    /// Lowerable cards in the pool.
    pub lowerable: usize,
    /// The deck colours, WUBRG index.
    pub colours: [u8; 4],
    /// Nonland cards per deck.
    pub spells: [usize; 4],
}

impl RealBook {
    /// The compiled row of card id `card`.
    pub fn row(&self, card: u16) -> Option<&Row> {
        self.rows.get(usize::from(card).checked_sub(1)?)
    }

    fn spell_row(&self, card: u16) -> Option<Spell<'_>> {
        let r = self.row(card).filter(|r| r.types & types::LAND == 0)?;
        Some(Spell {
            cost: r.cost,
            additional: [0; 8],
            targets: &r.targets,
            timing: r.timing,
            ops: &r.ops,
            consts: &[],
            regs: 1,
            routine: card,
            modes: 0,
            x: false,
            divide: 0,
        })
    }

    fn ability_row(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let k = usize::from(card).checked_sub(1)?;
        let a = self.rows.get(k)?.abilities.get(usize::from(i))?;
        let w = self.words.get(k)?.get(usize::from(i))?;
        Some(Ability {
            cost: [0; 8],
            tap: true,
            mana: a.mana,
            effect: Spell {
                ops: &a.ops,
                consts: w,
                regs: 1,
                routine: ABILITIES + card * 8 + u16::from(i),
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for RealBook {
    fn face(&self, card: u16, _: u8) -> Face {
        self.row(card).map_or_else(Face::default, |r| Face {
            types: r.types,
            supertypes: r.supertypes,
            colours: r.colours,
            keywords: r.keywords,
            power: r.power,
            toughness: r.toughness,
            name: u32::from(card),
            mana_value: r.mana_value,
            ..Face::default()
        })
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_row(card)
    }
    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        (routine < ABILITIES)
            .then(|| self.spell_row(routine))
            .flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_row(card, i)
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let k = routine.checked_sub(ABILITIES)?;
        self.ability_row(k / 8, (k % 8) as u8)
    }
}

/// Why the real-card program is not available.
#[derive(Debug)]
pub enum Missing {
    /// No release in `.cards/oracle-grammar/` (the bench skips).
    Absent,
    /// The release did not check or a card did not compile.
    Broken(String),
}

/// The colour a nonland card's cost needs (WUBRG index), `Some(None)` for
/// colourless, `None` for two or more colours.
fn colour_of(r: &Row) -> Option<Option<u8>> {
    let mut c = None;
    for (i, &p) in r.cost.iter().take(5).enumerate() {
        if p > 0 {
            if c.is_some() {
                return None;
            }
            c = Some(i as u8);
        }
    }
    Some(c)
}

/// Loads, lowers and compiles the release, then builds the four decks.
pub fn load() -> Result<Real, Missing> {
    use gx_prog::op::d02_ir_program_filters::signature_keywords as kw;
    let dir = ogram::default_dir().ok_or(Missing::Absent)?;
    let broken = |e: &dyn core::fmt::Debug| Missing::Broken(format!("{e:?}"));
    let rel = ogram::Release::open(&dir).map_err(|e| broken(&e))?;
    let cards = lower::cached(&rel).map_err(|e| broken(&e))?;
    let lowerable = cards.len();
    let mut rows = Vec::new();
    let mut names = Vec::new();
    let mut words = Vec::new();
    for l in &cards {
        let r = compile(&l.card).map_err(|e| broken(&e))?;
        words.push(
            r.abilities
                .iter()
                .map(|a| [mana::word(mana::key(0, a.adds, mana::GENERIC), 1)])
                .collect(),
        );
        rows.push(r);
        names.push(l.name.clone());
    }
    // Basic land per colour: a basic land whose only mana is that colour.
    let mut basic = [None::<u16>; 5];
    for (i, r) in rows.iter().enumerate() {
        if r.types & types::LAND != 0 && r.supertypes & 1 != 0 && r.abilities.len() == 1 {
            let c = usize::from(r.abilities[0].adds);
            if c < 5 && basic[c].is_none() {
                basic[c] = u16::try_from(i + 1).ok();
            }
        }
    }
    // Nonland candidates per colour, (mana value, Oracle id) order.
    // The deck pool stays the proof of concept's (the cross-engine
    // comparison plays these exact decks): cards whose keywords were lowered
    // later (flash, hexproof, shroud) are left out of the decks.
    let later = kw::FLASH | kw::HEXPROOF | kw::SHROUD;
    let mut order: Vec<usize> = (0..rows.len())
        .filter(|&i| rows[i].types & types::LAND == 0 && rows[i].keywords & later == 0)
        .collect();
    order.sort_by(|&a, &b| {
        (rows[a].mana_value, &cards[a].oracle_id).cmp(&(rows[b].mana_value, &cards[b].oracle_id))
    });
    let mut by_colour: [Vec<u16>; 5] = Default::default();
    let mut colourless = Vec::new();
    for &i in &order {
        let id = u16::try_from(i + 1).map_err(|e| broken(&e))?;
        match colour_of(&rows[i]) {
            Some(Some(c)) => by_colour[usize::from(c)].push(id),
            Some(None) => colourless.push(id),
            None => {}
        }
    }
    let mut pick: Vec<u8> = (0..5u8)
        .filter(|&c| basic[usize::from(c)].is_some())
        .collect();
    pick.sort_by_key(|&c| (core::cmp::Reverse(by_colour[usize::from(c)].len()), c));
    if pick.len() < 4 {
        return Err(Missing::Broken(
            "fewer than four colours have a basic land".into(),
        ));
    }
    let mut decks: [Vec<u16>; 4] = Default::default();
    let mut colours = [0u8; 4];
    let mut spells = [0usize; 4];
    for (k, &c) in pick.iter().take(4).enumerate() {
        let mut d: Vec<u16> = by_colour[usize::from(c)].clone();
        d.extend(colourless.iter().copied());
        d.truncate(SPELLS);
        spells[k] = d.len();
        let land = basic[usize::from(c)].unwrap_or(1);
        d.resize(DECK, land);
        decks[k] = d;
        colours[k] = c;
    }
    Ok(Real {
        book: RealBook { rows, words },
        decks,
        names,
        lowerable,
        colours,
        spells,
    })
}
