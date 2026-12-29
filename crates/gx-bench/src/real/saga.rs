//! `gx-bench::real::saga`: the real-card program's Saga facts (CR 715.2,
//! 715.3) as `gx-view` reads them: `Program::has_sagas`,
//! `Program::saga_subtype`, `Program::final_chapter` and
//! `Program::trigger_chapter` of [`super::RealBook`] (D-M2: compiled rows
//! served through `Program` methods only).
//!
//! A row compiled from a Saga carries `Row::chapters` (the chapter number of
//! each trigger, 0 for any other), `Row::final_chapter` and `Row::read_ahead`
//! (CR 702.155a). [`Sagas`] keeps them by card id and answers `0` or `false`
//! for a card with none. One face per card.
//!
//! Cost: one table built with the program; each read is one index and one
//! slice, and a program with no chapter says so once, through `any()`.

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_prog::sticker::Sheet;
use std::collections::BTreeMap;

/// The chapter facts of every row, by card id - 1.
pub struct Sagas {
    /// Each row's `(final chapter, chapter of each trigger)`.
    by_card: Vec<(u8, Vec<u8>)>,
    /// Whether each row has read ahead (`Program::read_ahead`), by card id - 1.
    ahead: Vec<bool>,
    /// Whether some row has read ahead: `Program::has_entries` asks on every
    /// entering object, so it is decided here, not by a walk of `ahead` per
    /// call.
    any_ahead: bool,
    /// The program's subtype id of `Saga`, `0` when no row has a chapter.
    subtype: u16,
}

/// The lit numbers of every row's Attraction column (CR 718.1), by card id - 1.
pub struct Lights {
    /// The subtype id of `Attraction` (`Program::attraction_subtype`), 0 when no row has lights.
    pub subtype: u16,
    lit: Vec<u8>,
}

impl Lights {
    /// The lights of `rows` (card id = index + 1), numbering `Attraction` in `st` when a row has some.
    pub fn of(rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        let any = rows.iter().any(|r| r.lights != 0);
        let subtype = if any { st.id("Attraction")? } else { 0 };
        let lit = rows.iter().map(|r| r.lights).collect();
        Ok(Self { subtype, lit })
    }

    /// The lit numbers of card id `card` (`Program::lights`), 0 for none.
    pub fn of_card(&self, card: u16) -> u8 {
        let at = usize::from(card).checked_sub(1);
        at.and_then(|k| self.lit.get(k)).copied().unwrap_or(0)
    }
}

/// The sticker sheets of the program and the words of its names (CR 123.2, 123.6a); empty when no row is a sheet.
#[derive(Default)]
pub struct Sheets {
    /// The sheet that each row is, by card id - 1.
    by_card: Vec<Option<Sheet>>,
    /// The words of each name by its id, ascending.
    words: Vec<(u16, Vec<u16>)>,
    /// Some row counts stickers (`Program::counts_stickers`).
    pub counted: bool,
}

impl Sheets {
    /// The sheets of `rows` (card id = index + 1) and the words of every `(name, id)` of `names`.
    pub fn of(rows: &[Row], names: Vec<(String, u16)>) -> Self {
        if rows.iter().all(|r| r.stickers.is_none()) {
            return Self::default();
        }
        // The ids are the program's own: a word is numbered as it is first met.
        let mut ids: BTreeMap<String, u16> = BTreeMap::new();
        let mut id = |w: &str| {
            let next = ids.len() as u16 + 1;
            *ids.entry(w.to_owned()).or_insert(next)
        };
        let sheet = |r: &Row| {
            let s = r.stickers.as_ref()?;
            let words = s.names.each_ref().map(|n| {
                let mut two = gx_prog::sticker::split(n).map(&mut id);
                [two.next(), two.next()].map(|w| w.unwrap_or(0))
            });
            let letters = s.names.each_ref().map(|n| gx_prog::sticker::letters(n));
            Some(Sheet {
                words,
                tickets: s.tickets,
                letters,
                sizes: s.sizes,
            })
        };
        let by_card = rows.iter().map(sheet).collect();
        let split =
            |(n, at): (String, u16)| (at, gx_prog::sticker::split(&n).map(&mut id).collect());
        let mut words: Vec<(u16, Vec<u16>)> = names.into_iter().map(split).collect();
        words.sort_unstable();
        let counted = rows.iter().any(Row::counts_stickers);
        Self {
            by_card,
            words,
            counted,
        }
    }

    /// Whether some row is a sheet (`Program::has_stickers`).
    pub fn any(&self) -> bool {
        !self.by_card.is_empty()
    }

    /// The sheet that card id `card` is (`Program::sticker_sheet`).
    pub fn of_card(&self, card: u16) -> Option<&Sheet> {
        let at = usize::from(card).checked_sub(1)?;
        self.by_card.get(at)?.as_ref()
    }

    /// The words of the name with id `name` (`Program::name_words`).
    pub fn words(&self, name: u32) -> &[u16] {
        let at = self.words.binary_search_by_key(&name, |x| x.0.into());
        at.ok()
            .and_then(|i| self.words.get(i))
            .map_or(&[], |x| &x.1)
    }

    /// The name with exactly these words (`Program::name_of`), 0 for none.
    pub fn name_of(&self, words: &[u16]) -> u32 {
        self.words
            .iter()
            .find(|x| x.1 == words)
            .map_or(0, |x| x.0.into())
    }
}

impl Sagas {
    /// The Saga facts of `rows` (card id = index + 1), numbering `Saga` in `st`
    /// when some row has a chapter ability.
    pub fn of(rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        let by_card: Vec<(u8, Vec<u8>)> = rows
            .iter()
            .map(|r| (r.final_chapter, r.chapters.clone()))
            .collect();
        let ahead: Vec<bool> = rows.iter().map(|r| r.read_ahead).collect();
        let any_ahead = ahead.iter().any(|&a| a);
        let subtype = if by_card.iter().any(|c| c.0 > 0) {
            st.id("Saga")?
        } else {
            0
        };
        Ok(Self {
            by_card,
            ahead,
            any_ahead,
            subtype,
        })
    }

    /// Whether some card has a chapter ability (`Program::has_sagas`).
    pub fn any(&self) -> bool {
        self.subtype != 0
    }

    /// Whether some card has read ahead (CR 702.155a): its entry asks for a
    /// chapter, so the program has entries even with no counters of its own.
    /// One stored flag.
    pub fn any_read_ahead(&self) -> bool {
        self.any_ahead
    }

    /// Whether card id `card` has read ahead (`Program::read_ahead`).
    pub fn read_ahead(&self, card: u16) -> bool {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.ahead.get(k))
            .copied()
            .unwrap_or(false)
    }

    /// The subtype id of `Saga` (`Program::saga_subtype`), `0` for none.
    pub fn subtype(&self) -> u16 {
        self.subtype
    }

    fn of_card(&self, card: u16) -> Option<&(u8, Vec<u8>)> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
    }

    /// The final chapter number of card id `card` (`Program::final_chapter`,
    /// CR 715.2d), `0` for a card with none.
    pub fn final_chapter(&self, card: u16) -> u8 {
        self.of_card(card).map_or(0, |c| c.0)
    }

    /// Chapter number of trigger `i` of card id `card`
    /// (`Program::trigger_chapter`, CR 715.2b), `0` when it is not a chapter.
    pub fn trigger_chapter(&self, card: u16, i: u8) -> u8 {
        self.of_card(card)
            .and_then(|c| c.1.get(usize::from(i)))
            .copied()
            .unwrap_or(0)
    }
}
