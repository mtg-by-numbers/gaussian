//! `gx-scenario::vizier::choice`: the corpus's numbered and boolean answers
//! translated to the engine's own numbering for the pending `Choose`
//! decision. A fixture counts options from 1 (a colour W..G, a mode, a
//! replacement), names an option list's first arm `true`, and counts riot's
//! counters; `gx-core` counts from 0 (CR 105.1, 700.2a, 616.1, 702.136a).

use super::Driver;
use super::answers::plus_one_count;
use super::drive::word_arg;
use crate::dsl::{Arg, Verb, Zone};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::{EntryAsk, GameRead, Options, PendingChoice};
use gx_front::lower::chosen::{BASIC_LANDS, PARITY};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};
use std::collections::BTreeMap;

/// The type bits of the cards that are never permanents.
const INSTANT: u16 = 1 << 6;
const SORCERY: u16 = 1 << 13;

/// How an integer answer maps onto the pending decision.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Numbering {
    /// The fixture's ordinal is 1-based; the engine's index is one less.
    OneBased,
    /// An entry price: the fixture's `1` is the refusal and `2` the payment, the
    /// engine's `0` pays and `1` refuses (CR 118.12, 614.1c). So with two piles: the first is
    /// the engine's `1` (CR 700.3).
    Price,
    /// An amount to pay: the fixture counts the amounts from 1 for paying nothing
    /// (CR 107.1b, 107.14).
    Paid,
    /// Riot: the fixture counts `+1/+1` counters, the engine's `0` is the
    /// counter and `1` is haste.
    Counters,
    /// The number goes through as written.
    Verbatim,
    /// A place, counted from 1, in a range of numbers that begins with this one.
    Place(u32),
}

fn numbering(p: &PendingChoice) -> Numbering {
    use crate::run::engine::ckind::{COLOUR, WORD};
    let listed = matches!(p.options, Some(Options::OneOf | Options::SomeOf));
    if p.ckind == Some(COLOUR)
        || listed
        || p.topic == "replacement"
        || (p.topic == "announce" && p.mode)
    {
        Numbering::OneBased
    } else if p.entry == Some(EntryAsk::Counter) {
        Numbering::Counters
    } else if p.entry == Some(EntryAsk::Price)
        || matches!(
            p.options,
            Some(Options::Pile | Options::PileOf | Options::Merge)
        )
    {
        Numbering::Price
    } else if p.entry == Some(EntryAsk::CounterKind) {
        // The suite counts these kinds from 0 as well, and names the one left out (CR 614.12a).
        Numbering::Verbatim
    } else if p.ckind == Some(WORD) {
        // A read-ahead Saga's starting chapter, counted from 1 (CR 702.155).
        Numbering::OneBased
    } else if p.options == Some(Options::Payment) {
        Numbering::Paid
    } else if p.options == Some(Options::Counters) {
        Numbering::Place(0)
    } else if let (Some(Options::Amount), false, &[first, _, _, ..]) =
        (p.options, p.offers, p.choices.as_slice())
    {
        // "Choose a number between 0 and 13", "draws up to four cards": the place in the range.
        Numbering::Place(first)
    } else {
        // A number that is offered ("you may draw a card": 0 or 1) is that number.
        Numbering::Verbatim
    }
}

/// Whether `p` lists objects and, as number 0, none of them: enlisting nobody (CR 702.154a).
fn nobody_offered(p: &PendingChoice) -> bool {
    p.topic == "permanent" && p.ckind.is_none() && !p.done && p.choices.first() == Some(&0)
}

/// The zone and seat `handle`'s card is in.
pub(super) fn zone_of(read: &GameRead, handle: &String) -> Option<(Zone, Option<u8>)> {
    (read.zones.iter())
        .find(|z| z.2.iter().any(|o| o.handles.contains(handle)))
        .map(|z| (z.0, z.1))
}

/// The slot of the spell or ability on top of the stack.
fn top_of_stack(read: &GameRead) -> Option<usize> {
    (read.zones.iter())
        .find(|z| z.0 == Zone::Stack)
        .and_then(|z| z.2.first())
        .map(|o| o.slot)
}

/// Six arms at a resolving option list: artifacts and the five colours.
fn artifacts_or_colour(p: &PendingChoice) -> bool {
    p.options == Some(Options::OneOf)
        && p.ckind == Some(crate::run::engine::ckind::OPTION)
        && p.choices == [0, 1, 2, 3, 4, 5]
}

/// The engine's answer to a fixture's `true`/`false` at an optional
/// replacement that offers a decline code (`DECLINE` | entry, a dredge,
/// CR 702.52a, 616.1): `true` applies the first entry, `false` declines.
fn replacement_answer(p: &PendingChoice, word: &str) -> Option<u32> {
    const DECLINE: u32 = 0x8000;
    if p.topic != "replacement" {
        return None;
    }
    let declines = |c: &&u32| **c & DECLINE != 0;
    if word.eq_ignore_ascii_case("true") {
        p.choices.iter().find(|c| !declines(c)).copied()
    } else if word.eq_ignore_ascii_case("false") {
        p.choices.iter().find(declines).copied()
    } else {
        None
    }
}

/// Whether the decision is an object pick list (not a yes/no or an option).
fn is_pick_list(p: &PendingChoice) -> bool {
    matches!(p.topic, "permanent" | "hand" | "library")
}

/// Whether the decision is one kind's pick: a list that may be left, or one that takes one card.
fn is_kind_pick(p: &PendingChoice) -> bool {
    is_pick_list(p) && (p.done || p.required == 1)
}

/// The place of the option `n` where a case counts the options in another order than the engine lists them.
fn other_order(p: &PendingChoice, n: i64) -> Option<i64> {
    // "Protection from artifacts or from the colour of your choice": a case
    // counts artifacts first, the engine's six arms list it last (CR 702.16a).
    if artifacts_or_colour(p) && (1..=6).contains(&n) {
        return Some(if n == 1 { 5 } else { n - 2 });
    }
    // Of "odd or even" a case counts even first, the engine odd (CR 107.1).
    // As something enters it counts odd first and the engine even: both ways round it is the other place.
    let parity = p.words.as_slice() == PARITY || p.entry == Some(EntryAsk::Parity);
    (parity && (1..=2).contains(&n)).then_some(2 - n)
}

/// The answer for the number `n` where a text lists some of five things that keep their place among all: the
/// basic land types (CR 305.6) and the colours (CR 105.1). `None` for any other question.
fn among_all_five(p: &PendingChoice, n: i64) -> Option<Result<Arg, Refusal>> {
    const COLOURS: [&str; 5] = ["white", "blue", "black", "red", "green"];
    let place = usize::try_from(n - 1).ok();
    let answer = if p.entry == Some(EntryAsk::BasicLand) {
        let name = place.and_then(|i| BASIC_LANDS.get(i));
        name.map(|name| Arg::Word((*name).into()))
    } else if !p.words.is_empty() && p.words.iter().all(|w| COLOURS.contains(w)) {
        let name = place.and_then(|i| COLOURS.get(i));
        let at = p.words.iter().position(|w| Some(w) == name);
        at.map(|at| Arg::Int(at as i64))
    } else {
        return None;
    };
    Some(answer.ok_or_else(|| Refusal::illegal(format!("no option {n}"))))
}

/// Every order of `n` picks, as they stand first; for more than four only that one.
fn orders(n: usize) -> Vec<Vec<usize>> {
    let mut all = vec![Vec::new()];
    if n > 4 {
        return vec![(0..n).collect()];
    }
    for _ in 0..n {
        let longer = |o: &Vec<usize>| -> Vec<Vec<usize>> {
            let next = (0..n).filter(|i| !o.contains(i));
            next.map(|i| [o.as_slice(), &[i]].concat()).collect()
        };
        all = all.iter().flat_map(longer).collect();
    }
    all
}

/// A tap / untap / decline list: the fixture answers it with two booleans. An option that can't be
/// done is left out of it (CR 608.2d); each of the others keeps its number.
pub(super) fn three_way(p: &PendingChoice) -> bool {
    p.options == Some(Options::OneOf) && matches!(p.choices.as_slice(), [0, 1, 2] | [1, 2] | [0, 2])
}

/// The engine's answer to a fixture's `true`/`false` at an option list: the
/// first arm is `true`, the second `false` (`ChooseOne`, CR 608.2d), and likewise
/// a "friend or foe" choice (`Secret::Word` numbers from 1: `p.choices[0]` is
/// `true`, `p.choices[1]` is `false`).
fn option_answer(p: &PendingChoice, word: &str) -> Option<i64> {
    if p.ckind != Some(crate::run::engine::ckind::OPTION) {
        return None;
    }
    let i = match word {
        w if w.eq_ignore_ascii_case("true") => 0,
        w if w.eq_ignore_ascii_case("false") => 1,
        _ => return None,
    };
    if p.words.as_slice() == ["Friend", "Foe"] {
        return p.choices.get(i).copied().map(i64::from);
    }
    Some(i as i64)
}

/// The engine's answer to a value asked for as something enters, by its name (CR 107.1, 205.2a, 305.6).
fn entry_word(p: &PendingChoice, word: &str) -> Option<Arg> {
    let at = |of: &[&str]| of.iter().position(|w| w.eq_ignore_ascii_case(word));
    match p.entry? {
        EntryAsk::Parity => at(&PARITY).map(|i| Arg::Int(1 - i as i64)),
        EntryAsk::CardType => at(&super::observe::TYPES).map(|i| Arg::Int(i as i64)),
        EntryAsk::BasicLand => at(&BASIC_LANDS).map(|i| Arg::Word(BASIC_LANDS[i].into())),
        _ => None,
    }
}

/// The option of a face of a card, whose number `n` is that of the rule that has it cast with the face's
/// place behind it (CR 709.3a).
fn face_place(p: &PendingChoice, n: i64) -> Option<i64> {
    let faces = numbering(p) == Numbering::Verbatim && p.options == Some(Options::Amount);
    let place = n % 1000;
    (faces && n > 1000 && (1..=p.choices.len() as i64).contains(&place)).then_some(place - 1)
}

impl Driver<'_> {
    pub(super) fn pending_choice(&mut self) -> Result<Option<PendingChoice>, Refusal> {
        match self.eng.pending_choice() {
            Some(Ok(p)) => Ok(Some(p)),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Ok(None),
        }
    }

    /// `choose for $x choice 0 = N`. Of replacement effects on offer the suite takes `N` only for an effect of `$x`,
    /// so that source says which one (CR 616.1).
    pub(super) fn choose_number_for(&mut self, by: usize, of: &str, n: i64) -> Result<(), Refusal> {
        // Of two effects that change how a permanent enters, the case counts the one we list second first, its own
        // text before what others say (CR 616.1).
        let two = |p: PendingChoice| p.topic == "replacement" && p.choices.len() == 2;
        if (1..=2).contains(&n) && self.pending_choice()?.is_some_and(two) && self.enters(of)? {
            return self.choose_number(by, 3 - n);
        }
        let several = |p: PendingChoice| p.topic == "replacement" && p.choices.len() > 1;
        if self.pending_choice()?.is_some_and(several) {
            let from = self.replacement_from(of)?;
            let from = from.map_or_else(|| self.replacement_left_by(of), |c| Ok(Some(c)))?;
            if let Some(c) = from {
                return self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(c))]);
            }
        }
        if self.counter_for_no_target(of)? || self.forages_not(by, of, n)? {
            return Ok(());
        }
        self.choose_number(by, n)
    }

    /// Whether `of` is a permanent on its way to the battlefield.
    fn enters(&mut self, of: &str) -> Result<bool, Refusal> {
        let handle = self.handles.get(of).cloned();
        let read = self.read()?;
        let at = handle.as_ref().and_then(|h| zone_of(&read, h));
        let on_stack = |h: &String| {
            let all = read.zones.iter().flat_map(|z| &z.2);
            let mut one = all.filter(|o| o.handles.contains(h));
            one.any(|o| o.types & (INSTANT | SORCERY) == 0)
        };
        Ok(match (handle, at) {
            (Some(h), Some((Zone::Stack, _))) => on_stack(&h),
            (_, Some((Zone::Hand, _))) => true,
            (_, at) => at.is_none(),
        })
    }

    /// The number `N`, whatever it is for (CR 105.1, 616.1, 700.2a, 702.136a).
    pub(super) fn choose_number(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        if n == 0 && self.sole_room(by)? {
            return Ok(());
        }
        // One more vote, which a player may cast, is said by the vote itself (CR 701.38d).
        if self
            .pending_choice()?
            .is_some_and(|p| p.topic == "yesno" && p.seat.map(usize::from) == Some(by))
        {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        }
        let Some(p) = self.pending_choice()? else {
            return self.unasked_number(by, n);
        };
        if self.pay_ask_for(by)? {
            return self.numbered_way(by, n);
        }
        let entry = p.ckind == Some(crate::run::engine::ckind::COLOUR);
        if entry && self.showed_no_card(by, n)? || self.names_the_pick_next(by, &p)? {
            return Ok(());
        }
        // A replacement is numbered by its place among those offered (CR 616.1),
        // "pay one or more" with paying nothing first (CR 107.14, 608.2d).
        if p.topic == "replacement" || (p.options == Some(Options::Payment) && p.done) {
            return self.numbered_replacement(by, n, &p);
        }
        if p.options == Some(Options::Counters) {
            return self.choose_counters(by, n);
        }
        if p.either_each && p.choices.len() == 2 {
            return self.choose_either_each(by, n);
        }
        // An amount that the case then backs out of is no payment (CR 118.12).
        if p.options == Some(Options::Payment) && self.next_cancels(self.at, by) {
            return Ok(());
        }
        if let Some(code) = self.colour_of_option(&p, n)? {
            return self.apply(by, Verb::Choose, vec![Arg::Int(code)]);
        }
        if let Some((answer, slot)) = self.object_ordinal(&p, n)? {
            self.apply(by, Verb::Choose, vec![answer])?;
            self.note_explicit_slots(slot.as_slice());
            return Ok(());
        }
        self.numbered(by, n, &p)
    }

    /// The number `n` where no choice is open: what the engine settled without asking, or its own refusal.
    fn unasked_number(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        let settled = self.regen_shield_number(by, n)?
            || self.showed_no_card(by, n)?
            || self.numbers_sole_token(by, n)?;
        if settled {
            return Ok(());
        }
        self.apply(by, Verb::Choose, vec![Arg::Int(n)])
    }

    /// The `n`-th way to pay what is asked.
    fn numbered_way(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        let Ok(n) = usize::try_from(n - 1) else {
            return Err(super::never_asked("a number below the first"));
        };
        let way = self.forage_way(by, n).unwrap_or(n);
        self.choose_leg(by, way)
    }

    /// Answers with the `n`-th of the replacements or the amounts `p` offers.
    fn numbered_replacement(
        &mut self,
        by: usize,
        n: i64,
        p: &PendingChoice,
    ) -> Result<(), Refusal> {
        let i = usize::try_from(n - 1).ok();
        // A shield that takes all it can of this damage comes before leaving it to the next one; where it
        // can take some, the numbers are how much, from none (CR 615.7).
        let mut choices = p.choices.clone();
        if choices.len() == 2 {
            choices.sort_by_key(|c| c & u32::from(gx_core::replace::DECLINE) != 0);
        }
        let answer = match i {
            Some(0) if p.done => Some(Arg::Word("done".into())),
            Some(i) => choices
                .get(i - usize::from(p.done))
                .map(|&c| Arg::Int(i64::from(c))),
            None => None,
        };
        let answer = answer.ok_or_else(|| Refusal::illegal(format!("no option {n}")))?;
        self.apply(by, Verb::Choose, vec![answer])
    }

    /// "Add {B} or {G} for each": number `n` is `n - 1` mana of the first colour and the rest of
    /// the second, where the engine asks for one mana after another (CR 106.1b).
    fn choose_either_each(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        let mut first = n - 1;
        if first < 0 {
            return Err(super::never_asked("a number below the first"));
        }
        while self.pending_choice()?.is_some_and(|p| p.either_each) {
            let arm = i64::from(first <= 0);
            first -= 1;
            self.apply(by, Verb::Choose, vec![Arg::Int(arm)])?;
        }
        if first > 0 {
            return Err(Refusal::illegal("more mana than there is of both colours"));
        }
        Ok(())
    }

    /// Answers `p` with the fixture's `n` as [`numbering`] reads it.
    fn numbered(&mut self, by: usize, n: i64, p: &PendingChoice) -> Result<(), Refusal> {
        if let Some(place) = other_order(p, n) {
            return self.apply(by, Verb::Choose, vec![Arg::Int(place)]);
        }
        if let Some(place) = among_all_five(p, n) {
            return self.apply(by, Verb::Choose, vec![place?]);
        }
        if let Some(face) = face_place(p, n) {
            return self.apply(by, Verb::Choose, vec![Arg::Int(face)]);
        }
        match numbering(p) {
            Numbering::OneBased | Numbering::Place(_) | Numbering::Paid if n < 1 => {
                Err(super::never_asked("a number below the first"))
            }
            Numbering::OneBased => {
                self.apply(by, Verb::Choose, vec![Arg::Int(n - 1)])?;
                self.close_modes(by, p)
            }
            Numbering::Verbatim => self.apply(by, Verb::Choose, vec![Arg::Int(n)]),
            Numbering::Place(first) => {
                let n = (n - 1).saturating_add(i64::from(first));
                self.apply(by, Verb::Choose, vec![Arg::Int(n)])
            }
            Numbering::Counters => self.riot_counters(by, n),
            Numbering::Price if (1..=2).contains(&n) => {
                self.apply(by, Verb::Choose, vec![Arg::Int(2 - n)])
            }
            Numbering::Price => Err(Refusal::illegal("there are two answers")),
            // "One or more" is declined by name (CR 107.14).
            Numbering::Paid if n == 1 && p.done => {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])
            }
            // Every X of an offered mana cost, after "no" and X = 0 (CR 107.3, 118.12): X = 1
            // tells it from an amount of something else. An X nobody can pay is refused.
            Numbering::Paid if !p.done && self.costs_mana(by, 2) => {
                self.apply(by, Verb::Choose, vec![Arg::Int(n + 1)])
            }
            Numbering::Paid => self.apply(by, Verb::Choose, vec![Arg::Int(n - 1)]),
        }
    }

    /// After a mode of "choose one or both" (`was`): another may follow, and where the case numbers no other
    /// next, that was all (CR 700.2d).
    fn close_modes(&mut self, by: usize, was: &PendingChoice) -> Result<(), Refusal> {
        let more = was.mode && self.pending_choice()?.is_some_and(|p| p.mode && p.done);
        let numbers = |a: &Act| matches!(a, Act::ChooseNumber { by: b, .. } if *b == by);
        if !more || self.later(self.at).next().is_some_and(numbers) {
            return Ok(());
        }
        self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])
    }

    /// `variables x = N` (CR 107.3): the number itself, wherever the engine asks one. An
    /// offered cost with an `{X}` lists "no" first and then every X from 0 (CR 118.12); "one or
    /// more" has `DONE` for "no" and lists the amounts themselves (CR 107.14).
    pub(super) fn choose_x(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        match self.pending_choice()? {
            Some(p) if p.options == Some(Options::Payment) => {
                let n = if p.done { n } else { n.saturating_add(1) };
                self.amount_paid = true;
                // The amount is announced before the mana is paid (CR 107.3b, 118.12): when the
                // case pays with `payment auto` next, the payment waits for it.
                if self.auto_follows(self.at, by) {
                    self.pay_apart(by)?;
                }
                self.apply(by, Verb::Choose, vec![Arg::Int(n)])
            }
            Some(p) if matches!(numbering(&p), Numbering::Place(_)) => {
                self.apply(by, Verb::Choose, vec![Arg::Int(n)])
            }
            _ => self.choose_number(by, n),
        }
    }

    /// `n` counts the counters to remove or move from 1 for none (CR 122.1, 107.1b). A case then
    /// names the kind of each of them; where one kind alone was there, the engine asks nothing, and
    /// the next answers are those names when that many of the kind are gone (CR 608.2d).
    fn choose_counters(&mut self, by: usize, n: i64) -> Result<(), Refusal> {
        let taken = usize::try_from(n - 1);
        let taken = taken.map_err(|_| super::never_asked("a number below the first"))?;
        let kinds: Vec<String> = (self.later(self.at))
            .take(taken)
            .map_while(|a| match a {
                Act::ChooseWord { by: b, word, .. } if *b == by => {
                    Some(word.trim_start_matches('"').to_string())
                }
                _ => None,
            })
            .collect();
        let same = kinds.windows(2).all(|w| w[0] == w[1]);
        let kind = (kinds.first())
            .filter(|_| same && kinds.len() == taken)
            .cloned();
        let before = self.counters_of(kind.as_deref())?;
        self.apply(by, Verb::Choose, vec![Arg::Int(n - 1)])?;
        // Another kind the engine still asks about has no answer among those names.
        let open = |p: PendingChoice| p.options == Some(Options::Counters);
        if kind.is_some()
            && !self.pending_choice()?.is_some_and(open)
            && self.counters_of(kind.as_deref())? + taken == before
        {
            let from = self.at + 1;
            let words = (self.case.actions.iter().enumerate().skip(from))
                .filter(|(_, a)| matches!(a, Act::ChooseWord { .. }));
            let at: Vec<usize> = words.take(taken).map(|(i, _)| i).collect();
            self.said.extend(at);
            // They are the kinds this spell or ability may be told of; one more is no answer.
            self.auto_choice.offers.kinds += 1;
        }
        Ok(())
    }

    /// How many counters of `kind` the permanents have.
    fn counters_of(&mut self, kind: Option<&str>) -> Result<usize, Refusal> {
        let Some(kind) = kind else {
            return Ok(0);
        };
        let read = self.read()?;
        let of = |o: &crate::run::engine::ObjectRead| -> usize {
            let mine = o.counters.iter().filter(|c| c.0.eq_ignore_ascii_case(kind));
            mine.map(|c| c.1 as usize).sum()
        };
        let there = read.zones.iter().filter(|z| z.0 == Zone::Battlefield);
        Ok(there.flat_map(|z| &z.2).map(of).sum())
    }

    /// Answers each pending riot choice in turn: the first `n` take the
    /// counter, the rest haste (CR 702.136a).
    fn riot_counters(&mut self, by: usize, mut n: i64) -> Result<(), Refusal> {
        loop {
            let answer = if n > 0 { 0 } else { 1 };
            n -= 1;
            self.apply(by, Verb::Choose, vec![Arg::Int(answer)])?;
            let more = self
                .pending_choice()?
                .is_some_and(|p| numbering(&p) == Numbering::Counters);
            if !more {
                return Ok(());
            }
        }
    }

    /// What `true` or `false` does at a list whose picks are the case's own
    /// answers: `Some(None)` leaves it open, `Some(answer)` gives that answer;
    /// `None` when the word means something else there.
    fn word_leaves_or_ends(&self, by: usize, word: &str, p: &PendingChoice) -> Option<Option<Arg>> {
        let (yes, no) = (
            word.eq_ignore_ascii_case("true"),
            word.eq_ignore_ascii_case("false"),
        );
        // After each of "one or more" options: `true` leaves the next to the
        // case's next number, `false` is `DONE` (CR 608.2d). An optional pick
        // ("you may discard a card") is one list with `DONE`, the same.
        let ends = p.options == Some(Options::SomeOf) || (p.done && is_pick_list(p));
        if ends && yes {
            return Some(None);
        }
        if ends && no && p.done {
            return Some(Some(Arg::Word("done".into())));
        }
        // "Discard two unless you discard a creature card": with no such card
        // the engine offers no other way, so declining it changes nothing
        // and the case's next answers name the cards (CR 118.12a, 608.2d).
        let forced = p.topic == "hand" && !p.done && p.required > 1;
        (forced && no && self.next_chooses(by)).then_some(None)
    }

    /// `choose for $x choice 0 = <word>`.
    pub(super) fn choose_word(
        &mut self,
        at: usize,
        by: usize,
        (of, word): (&str, &str),
    ) -> Result<(), Refusal> {
        // A value is a card's name only where a name is asked (CR 201.4).
        let quoted = word.strip_prefix('"');
        let word = quoted.unwrap_or(word);
        let boolean = matches!(word, "true" | "false");
        if !boolean && self.pending_choice()?.is_some_and(|p| p.names) {
            // The card has a definition of its own, whether or not one is in the game.
            let row = super::named_id(word)
                .and_then(|id| super::def_ids(self.case).iter().position(|&d| d == id));
            let Some(row) = row else {
                return Err(super::never_asked(
                    "the name of a card that is not in the card data",
                ));
            };
            return self.apply(by, Verb::Choose, vec![Arg::Name(format!("c{row}"))]);
        }
        if self.calls_a_coin(by, word) {
            return Ok(());
        }
        if word.eq_ignore_ascii_case("true")
            && let Some(c) = self.replacement_from(of)?
        {
            return self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(c))]);
        }
        if self.more_or_fewer_time(at, by, word)? {
            return Ok(());
        }
        let boolean = word.eq_ignore_ascii_case("true") || word.eq_ignore_ascii_case("false");
        if !boolean && self.yes_no_pending()? && self.names_an_unasked_counter_kind(word)? {
            return Ok(());
        }
        if let Some(p) = self.pending_choice()?
            && (self.keeps_tapped(at, by, (of, word), &p)? || self.answer_word(at, by, word, &p)?)
        {
            return Ok(());
        }
        if self.declines_no_offer(by, of, word)? || self.names_an_unasked_counter_kind(word)? {
            return Ok(());
        }
        if boolean && self.pending_choice()?.is_none() {
            return Err(Refusal::illegal("no decision is open for that answer"));
        }
        self.apply(by, Verb::Choose, vec![word_arg(word)])
    }

    /// "For each of any number of permanents, add or remove a time counter" (CR 701.56a) is a pick list of those that
    /// get one and then a list of those that lose one: the case asks of each object in turn, yes or no, and after a
    /// yes true for one more and false for one fewer. `true` when the words from `at` on are such answers for all.
    fn more_or_fewer_time(&mut self, at: usize, by: usize, word: &str) -> Result<bool, Refusal> {
        let list = |p: &PendingChoice| {
            p.topic == "library" && p.ckind == Some(crate::run::engine::ckind::SET) && p.done
        };
        let Some(p) = self.pending_choice()?.filter(list) else {
            return Ok(false);
        };
        // The same objects are asked about twice.
        let again = self.probe().and_then(|mut q| {
            (q.apply(by, Verb::Choose, vec![Arg::Word("done".into())])).ok()?;
            q.pending_choice().ok()?
        });
        if !again.is_some_and(|q| list(&q) && q.choices == p.choices) {
            return Ok(false);
        }
        let mut said = vec![(at, word)];
        said.extend(
            (self.case.actions.iter().enumerate().skip(at + 1))
                .filter(|(_, a)| !matches!(a, Act::Checkpoint | Act::AssertReplay))
                .map_while(|(i, a)| match a {
                    Act::ChooseWord { by: b, word, .. } if *b == by => Some((i, word.as_str())),
                    _ => None,
                }),
        );
        let mut words = said.iter();
        let mut yes = || {
            let (i, word) = words.next()?;
            Some((*i, word.eq_ignore_ascii_case("true")))
        };
        let (mut more, mut fewer, mut used) = (Vec::new(), Vec::new(), Vec::new());
        for &code in &p.choices {
            let Some((i, takes)) = yes() else {
                return Ok(false);
            };
            used.push(i);
            if takes {
                let Some((i, adds)) = yes() else {
                    return Ok(false);
                };
                used.push(i);
                if adds { &mut more } else { &mut fewer }.push(code);
            }
        }
        for codes in [more, fewer] {
            for code in codes {
                self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(code))])?;
            }
            if self.pending_choice()?.as_ref().is_some_and(list) {
                self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
            }
        }
        self.said.extend(used.into_iter().filter(|&i| i > at));
        Ok(true)
    }

    /// "You may choose not to untap" (CR 502.3) is one pick list of what stays tapped: a
    /// fixture's `tap` picks the permanent, `untap` leaves it out; the list is closed after the
    /// last such answer.
    fn keeps_tapped(
        &mut self,
        at: usize,
        by: usize,
        (of, word): (&str, &str),
        p: &PendingChoice,
    ) -> Result<bool, Refusal> {
        let (tap, untap) = (
            word.eq_ignore_ascii_case("tap"),
            word.eq_ignore_ascii_case("untap"),
        );
        // Under a limit on untapping the list takes what untaps (CR 502.3): neither word is read
        // there, so the question stays open and shows.
        if !(tap || untap)
            || p.untaps
            || !(p.done && is_pick_list(p))
            || self.read()?.step != "untap"
        {
            return Ok(false);
        }
        // Either word is an answer about a permanent the list offers.
        let named = [Target::Object(of.to_string())];
        let offered = self.object_slots(&named);
        let Some(h) = self.handles.get(of).cloned() else {
            return Ok(false);
        };
        if !offered.iter().any(|&s| super::ordinals::offers(p, s)) {
            return Ok(false);
        }
        if tap {
            self.say(by, Arg::Handle(h))?;
        }
        let more = matches!(self.case.actions.get(at + 1), Some(Act::ChooseWord { .. }));
        let open = self
            .pending_choice()?
            .is_some_and(|p| p.done && is_pick_list(&p));
        if !more && open {
            self.say(by, Arg::Word("done".into()))?;
        }
        Ok(true)
    }

    /// The code an unscripted answer takes: the first option, or at a list of
    /// replacements the resolving spell's own (CR 616.1).
    fn unscripted_code(&mut self, p: &PendingChoice) -> Result<i64, Refusal> {
        let first = p.choices.first().map_or(0, |&c| i64::from(c));
        if p.topic == "replacement"
            && p.choices.len() > 1
            && let Some(c) = self.stack_own_replacement(p)?
        {
            return Ok(c);
        }
        Ok(first)
    }

    /// The replacement effect on offer whose source is the spell on top of the stack: its own
    /// effect is taken before another's when the case does not say (CR 616.1).
    fn stack_own_replacement(&mut self, p: &PendingChoice) -> Result<Option<i64>, Refusal> {
        let top = super::choice::top_of_stack(&self.read()?);
        let handles: Vec<String> = self
            .read()?
            .zones
            .iter()
            .flat_map(|z| &z.2)
            .filter(|o| Some(o.slot) == top)
            .flat_map(|o| o.handles.clone())
            .collect();
        for h in handles {
            if let Some(c) = self.eng.replacement_of(&h).and_then(Result::ok).flatten()
                && p.choices.contains(&c)
            {
                return Ok(Some(i64::from(c)));
            }
        }
        Ok(None)
    }

    /// The number of the replacement effect on offer whose source is `of` (CR 616.1); `None` unless several are.
    fn replacement_from(&mut self, of: &str) -> Result<Option<u32>, Refusal> {
        let several = |p: PendingChoice| p.topic == "replacement" && p.choices.len() > 1;
        let (true, Some(h)) = (
            self.pending_choice()?.is_some_and(several),
            self.handles.get(of).cloned(),
        ) else {
            return Ok(None);
        };
        Ok(self.eng.replacement_of(&h).and_then(Result::ok).flatten())
    }

    /// The one replacement effect on offer that has no source among the case's objects, for a source `of` that has
    /// left the battlefield or never was there: a spell that resolved (CR 611.2, 616.1).
    fn replacement_left_by(&mut self, of: &str) -> Result<Option<u32>, Refusal> {
        let names: Vec<String> = self.handles.keys().cloned().collect();
        let mut left = self.pending_choice()?.map_or_else(Vec::new, |p| p.choices);
        for name in &names {
            let Some(n) = self.replacement_from(name)? else {
                continue;
            };
            left.retain(|&c| c != n);
        }
        // An ability that has resolved leaves its effect behind, whether its source is still there or not.
        let known = self.handles.contains_key(of);
        Ok(match left.as_slice() {
            &[one] if known => Some(one),
            _ => None,
        })
    }

    /// Answers `p` with `word` where the engine does not take the word as it is; `false` when it does.
    fn answer_word(
        &mut self,
        at: usize,
        by: usize,
        word: &str,
        p: &PendingChoice,
    ) -> Result<bool, Refusal> {
        let (yes, no) = (
            word.eq_ignore_ascii_case("true"),
            word.eq_ignore_ascii_case("false"),
        );
        // One card on the list and no next answer that names a pick: "yes" is that card (the
        // looked-at card of "you may put it into your hand").
        if let (true, true, &[only]) = (yes, p.done && is_pick_list(p), p.choices.as_slice())
            && !self.next_picks(at, by)
        {
            return self.say(by, Arg::Int(i64::from(only)));
        }
        // "You may move any number of counters": no is none, and after a yes the case says how many.
        if p.options == Some(Options::Counters) && (no || (yes && self.next_chooses(by))) {
            return if yes {
                Ok(true)
            } else {
                self.say(by, Arg::Int(0))
            };
        }
        // No to an instruction that asks kind by kind is no to every kind.
        if no && self.pick_by_kinds(at, by, &[])? {
            return Ok(true);
        }
        if let Some(done) = self.word_leaves_or_ends(by, word, p) {
            return done.map_or(Ok(true), |a| self.say(by, a));
        }
        if self.three_way_word(at, by, word, p)? {
            return Ok(true);
        }
        if let Some(a) = entry_word(p, word) {
            return self.say(by, a);
        }
        // One of the values the card's text lists, by its name (CR 205.2a, 305.6).
        if let Some(i) = p.words.iter().position(|w| w.eq_ignore_ascii_case(word)) {
            return self.say(by, Arg::Int(i as i64));
        }
        if let Some(i) = option_answer(p, word) {
            return self.say(by, Arg::Int(i));
        }
        if let Some(c) = replacement_answer(p, word) {
            return self.say(by, Arg::Int(i64::from(c)));
        }
        if no && self.pay_ask_for(by)? && !self.next_chooses(by) {
            // No to a payment is no to each way of making it (CR 118.12a).
            self.decline_every_leg(by)?;
            return Ok(true);
        }
        if yes && self.later_leg(at, by)? {
            self.apply(by, Verb::Choose, vec![Arg::Word("no".into())])?;
        }
        Ok(false)
    }

    /// Answers with `a`: a word that needed translating is answered.
    fn say(&mut self, by: usize, a: Arg) -> Result<bool, Refusal> {
        self.apply(by, Verb::Choose, vec![a]).map(|()| true)
    }

    /// Whether the case's next action is a choice of `by` that names or numbers objects.
    fn next_picks(&self, at: usize, by: usize) -> bool {
        let later = self.case.actions.get(at + 1..).unwrap_or(&[]);
        let mut played = later.iter();
        matches!(
            played.find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay)),
            Some(Act::Choose { by: b, .. } | Act::ChooseMany { by: b, .. }
                | Act::ChooseOrdered { by: b, .. } | Act::ChooseNumber { by: b, .. })
                if *b == by
        )
    }

    /// Whether the fixture names `handle`, the decision's own source, at a
    /// library pick list that offers `DONE` (another list takes only what it offers): the sentinel of "put none" (a surveil
    /// keeping every card, CR 701.25a) answers `DONE`.
    pub(super) fn unlisted_for_done(&mut self, handle: &str) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        // A source that is itself on the list (rebound, CR 702.88a) is a pick.
        let slot = self.eng.handle_slot(handle);
        let listed = p.choices.iter().any(|&c| slot == Some(c as usize));
        if listed || p.topic != "library" || !(p.done && is_pick_list(&p)) {
            return Ok(false);
        }
        // A source in a graveyard is a card a search did not offer, not "put none" (CR 701.23a).
        let dead = self.read()?.zones.iter().any(|z| {
            z.0 == Zone::Graveyard && z.2.iter().any(|o| o.handles.iter().any(|h| h == handle))
        });
        if dead {
            return Ok(false);
        }
        match self.eng.is_decision_source(handle) {
            Some(Ok(source)) => Ok(source),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Ok(false),
        }
    }
}

/// The most cost picks one activation closes on its own.
const COST_PICKS_MAX: usize = 16;

impl Driver<'_> {
    /// Closes an activation's cost stage after the fixture's explicit picks:
    /// an open stage that offers `DONE` (a Crew's "any number of creatures",
    /// CR 702.122a) takes it; with no explicit pick, a stage whose one legal
    /// choice is a single object takes that object (CR 602.2b, 601.2h).
    pub(super) fn close_cost_stage(&mut self, by: usize, no_picks: bool) -> Result<(), Refusal> {
        for _ in 0..COST_PICKS_MAX {
            if !self.cost_stage_pending()? {
                return Ok(());
            }
            let Some(p) = self.pending_choice()? else {
                return Ok(());
            };
            let answer = match (no_picks, p.choices.as_slice()) {
                (false, _) if p.done => Arg::Word("done".into()),
                (true, [only]) => Arg::Int(i64::from(*only)),
                _ => return Ok(()),
            };
            self.apply(by, Verb::Choose, vec![answer])?;
        }
        Ok(())
    }
}

impl Driver<'_> {
    /// A commander's return is a state-based choice of `0` (leave it) or `1`
    /// (the command zone; CR 903.9a), which a fixture answers with an empty
    /// pick list or a list naming the commander. Answers it and returns
    /// `true` when that decision is pending.
    pub(super) fn answer_state_based(&mut self, by: usize, picked: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "statebased" || p.choices != [0, 1] {
            return Ok(false);
        }
        let answer = i64::from(picked > 0);
        self.apply(by, Verb::Choose, vec![Arg::Int(answer)])?;
        Ok(true)
    }
}

/// Pre-resolution snapshot used to accept a fixture's explicit `choose` for an
/// auto-resolved forced discard (CR 101.3, 701.9b) or singleton Army amass
/// (CR 701.47a) without accepting unrelated choices at priority.
#[derive(Default)]
pub(super) struct AutoChoiceSnap {
    /// The object whose ability went on the stack with no target ([`Driver::note_no_target`]).
    pub(super) no_target: Option<String>,
    log_tail: u64,
    resolutions: u32,
    pub(super) plus_one: BTreeMap<String, u32>,
    /// The loyalty of every permanent then on the battlefield.
    pub(super) loyalty: BTreeMap<String, u32>,
    /// The copies then on the stack, and those whose targets the case has named since.
    pub(super) copies: Vec<u32>,
    pub(super) words: super::named::Words,
    /// The cards then in a melded permanent, and those named as such since.
    pub(super) melded: Vec<String>,
    pub(super) consumed_slots: Vec<usize>,
    /// The objects picked for the case where nothing else could be, and which it may name yet.
    pub(super) sole: (usize, Vec<String>),
    /// Whether the engine asked for a player since the last action that is no answer.
    pub(super) asked_player: bool,
    pub(super) explicit_slots: Vec<usize>,
    empty_consumed: u8,
    apnap_consumed: u8,
    /// The regeneration shields before the last action that is not an answer.
    pub(super) shields: super::answers::ShieldSnap,
    pub(super) offers: super::unasked::Offers,
}

impl AutoChoiceSnap {
    pub(super) fn log_tail(&self) -> u64 {
        self.log_tail
    }
}

impl Driver<'_> {
    /// Captures the event-log position and battlefield `+1/+1` counter counts
    /// before an action that may auto-resolve a forced discard or singleton Army.
    pub(super) fn snapshot_auto_choice(&mut self) -> Result<(), Refusal> {
        let read = self.read()?;
        let (log_tail, resolutions) = self.eng.auto_choice_log().unwrap_or((0, 0));
        let (mut plus_one, mut loyalty) = (BTreeMap::new(), BTreeMap::new());
        if let Some(bf) = read
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Battlefield)
        {
            for o in &bf.2 {
                let c = plus_one_count(o);
                for h in &o.handles {
                    plus_one.insert(h.clone(), c);
                    loyalty.insert(h.clone(), super::unasked::loyalty(o));
                }
            }
        }
        self.auto_choice = AutoChoiceSnap {
            no_target: self.auto_choice.no_target.take(),
            log_tail,
            resolutions,
            plus_one,
            loyalty,
            copies: (0..self.sticky_mana.len())
                .flat_map(|by| self.eng.copies_on_stack(by as u8))
                .collect(),
            words: super::named::Words::default(),
            melded: (self.handles.values())
                .filter(|h| self.eng.names_meld(h))
                .cloned()
                .collect(),
            consumed_slots: Vec::new(),
            sole: std::mem::take(&mut self.auto_choice.sole),
            asked_player: false,
            explicit_slots: Vec::new(),
            empty_consumed: 0,
            apnap_consumed: 0,
            shields: std::mem::take(&mut self.auto_choice.shields),
            offers: std::mem::take(&mut self.auto_choice.offers),
        };
        Ok(())
    }

    /// Accepts a fixture's `choose` / `choose [...]` when the engine already
    /// settled the choice without posing one: an auto-picked seat in an open
    /// APNAP discard round (CR 101.4), a forced or empty-hand discard at
    /// priority (CR 101.3, 701.9a-b), or a singleton Army that just gained
    /// `+1/+1` counters from amass (CR 701.47a).
    pub(super) fn already_auto_chosen(
        &mut self,
        by: usize,
        named: &[Target],
    ) -> Result<bool, Refusal> {
        if self.picked_unasked(by, named)? {
            return Ok(true);
        }
        if let Some(picked) = self.apnap_hand_picked(by)? {
            if by < 8 && self.auto_choice.apnap_consumed & (1 << by) != 0 {
                return Ok(false);
            }
            let Some(mut want) = self.target_slots(named) else {
                return Ok(false);
            };
            want.sort_unstable();
            let mut got = picked;
            got.sort_unstable();
            if want == got {
                if by < 8 {
                    self.auto_choice.apnap_consumed |= 1 << by;
                }
                return Ok(true);
            }
            return Ok(false);
        }
        if self.pending_choice()?.is_some() {
            return Ok(false);
        }
        let read = self.read()?;
        if !matches!(read.decision, Some((_, "priority"))) {
            return Ok(false);
        }
        if named.is_empty() {
            let resolutions = self.eng.auto_choice_log().map_or(0, |(_, r)| r);
            let empty_hand = read
                .zones
                .iter()
                .find(|z| z.0 == crate::dsl::Zone::Hand && z.1 == Some(by as u8))
                .is_none_or(|z| z.2.is_empty());
            let fresh = by < 8 && self.auto_choice.empty_consumed & (1 << by) == 0;
            if resolutions > self.auto_choice.resolutions && empty_hand && fresh {
                self.auto_choice.empty_consumed |= 1 << by;
                return Ok(true);
            }
            return Ok(false);
        }
        if self.names_a_copys_only_targets(by, named)? {
            return Ok(true);
        }
        let Some(mut want_slots) = self.target_slots(named) else {
            return Ok(false);
        };
        want_slots.sort_unstable();
        if self.consume_forced_discard(by, &read, &want_slots) {
            return Ok(true);
        }
        Ok(self.consume_sole(by, &read, named))
    }

    /// Whether `named` is the one object that an instruction with one thing to choose took.
    fn consume_sole(&mut self, by: usize, read: &GameRead, named: &[Target]) -> bool {
        let [Target::Object(alias)] = named else {
            return false;
        };
        self.consume_singleton_army(by, read, alias)
            || self.consume_sole_manifest(by, read, alias)
            || self.consume_sole_bolster(by, read, alias)
            || self.consume_sole_token(by, read, alias)
    }

    pub(super) fn apnap_hand_picked(&mut self, by: usize) -> Result<Option<Vec<usize>>, Refusal> {
        match self.eng.apnap_hand_picked(by as u8) {
            Some(Ok(v)) => Ok(v),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Ok(None),
        }
    }

    pub(super) fn target_slots(&mut self, named: &[Target]) -> Option<Vec<usize>> {
        let mut out = Vec::with_capacity(named.len());
        for t in named {
            let Target::Object(alias) = t else {
                return None;
            };
            let h = self.handles.get(alias.as_str())?.clone();
            let slot = self.eng.handle_slot(&h)?;
            if out.contains(&slot) {
                return None;
            }
            out.push(slot);
        }
        Some(out)
    }

    pub(super) fn matching_forced_discard_batch(
        &self,
        by: usize,
        read: &GameRead,
        want: &[usize],
        since: u64,
    ) -> Option<u16> {
        let mut by_batch: Vec<(u16, Vec<usize>)> = Vec::new();
        for (batch, slot) in self.eng.discarded_since(since) {
            let si = usize::from(slot);
            if self.auto_choice.explicit_slots.contains(&si)
                || self.auto_choice.consumed_slots.contains(&si)
            {
                continue;
            }
            let owned = read
                .zones
                .iter()
                .flat_map(|z| &z.2)
                .find(|o| o.slot == si)
                .is_some_and(|o| o.owner == by as u8);
            if !owned {
                continue;
            }
            if let Some((_, slots)) = by_batch.iter_mut().find(|(b, _)| *b == batch) {
                slots.push(si);
            } else {
                by_batch.push((batch, vec![si]));
            }
        }
        for (batch, mut slots) in by_batch {
            slots.sort_unstable();
            slots.dedup();
            if slots == want {
                return Some(batch);
            }
        }
        None
    }

    /// `want` and the objects the case's next `choose` actions by `by` name
    /// (consecutive, after the action being made), sorted and deduplicated.
    pub(super) fn with_following_picks(&mut self, by: usize, want: &[usize]) -> Vec<usize> {
        let mut all = want.to_vec();
        let later = self.case.actions.get(self.at + 1..).unwrap_or(&[]);
        for a in later {
            let named = match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                Act::Choose { by: b, value, .. } if *b == by => std::slice::from_ref(value),
                Act::ChooseMany {
                    by: b,
                    picks: PickList::Targets(ts),
                } if *b == by => ts.as_slice(),
                _ => break,
            };
            let Some(slots) = self.target_slots(named) else {
                break;
            };
            all.extend(slots);
        }
        all.sort_unstable();
        all.dedup();
        all
    }

    fn consume_forced_discard(&mut self, by: usize, read: &GameRead, want: &[usize]) -> bool {
        let since = self.auto_choice.log_tail;
        // A discard made one card per action: this `choose` and the ones that
        // follow it name the batch together (CR 701.9a); the cards named so
        // far are spent, and the rest stay for the later actions.
        let all = self.with_following_picks(by, want);
        let Some(batch) = self.matching_forced_discard_batch(by, read, &all, since) else {
            return false;
        };
        // An earlier player in turn order whose discard is not answered yet chooses first
        // (CR 101.4).
        let n = self.sticky_mana.len();
        let place = |s: usize| (s + n - usize::from(read.active)) % n;
        let ahead = self
            .eng
            .discarded_since(since)
            .into_iter()
            .any(|(b, slot)| {
                let si = usize::from(slot);
                b == batch
                    && !self.auto_choice.explicit_slots.contains(&si)
                    && !self.auto_choice.consumed_slots.contains(&si)
                    && (read.zones.iter().flat_map(|z| &z.2))
                        .find(|o| o.slot == si)
                        .is_some_and(|o| place(usize::from(o.owner)) < place(by))
            });
        if ahead {
            return false;
        }
        // One option was all there was only if the whole hand went; with a card left that was there then,
        // nothing the engine keeps says that no other could be chosen.
        let hand = (read.zones.iter()).find(|z| z.0 == Zone::Hand && z.1 == Some(by as u8));
        if hand.is_some_and(|z| {
            z.2.iter().any(|o| {
                !u16::try_from(o.slot).is_ok_and(|s| self.eng.came_after_discard(since, batch, s))
            })
        }) {
            return false;
        }
        self.auto_choice.consumed_slots.extend_from_slice(want);
        true
    }

    /// Resolves every `Target::Object` in `named` to its current engine slot.
    pub(super) fn object_slots(&mut self, named: &[Target]) -> Vec<usize> {
        named
            .iter()
            .filter_map(|t| match t {
                Target::Object(alias) => self
                    .handles
                    .get(alias.as_str())
                    .cloned()
                    .and_then(|h| self.eng.handle_slot(&h)),
                Target::Player(_) => None,
            })
            .collect()
    }

    /// Records slots answered by a real `Choose` / `ChooseMany` so they are not
    /// re-accepted as a forced discard if a later action repeats them.
    pub(super) fn note_explicit_slots(&mut self, slots: &[usize]) {
        self.auto_choice.explicit_slots.extend_from_slice(slots);
        self.picked.extend_from_slice(slots);
    }

    /// Applies `PickList::Ordinals` and records any hand slots picked.
    fn apply_choose_ordinals(
        &mut self,
        by: usize,
        given: &[u32],
        ordered: bool,
    ) -> Result<(), Refusal> {
        if given == [1] {
            // One list with 1 for "nothing", at the question or where none is asked (CR 614.12a).
            match self.pending_choice()? {
                Some(p) if super::ordinals::priced(&p) => {
                    return self.apply(by, Verb::Choose, vec![Arg::Word("done".into())]);
                }
                None if self.showed_no_card(by, 1)? => return Ok(()),
                _ => {}
            }
        }
        let ordinals = &self.offered_ordinals(given)?;
        let hand_slots: Vec<usize> = match self.pending_choice()? {
            Some(p) if p.topic == "hand" => ordinals
                .iter()
                .filter_map(|&o| p.choices.get(o.saturating_sub(1) as usize).copied())
                .filter_map(|c| c.checked_sub(gx_core::legal::operand::OBJECT_BASE))
                .map(|s| s as usize)
                .collect(),
            _ => Vec::new(),
        };
        if self.pending_choice()?.is_some_and(|p| p.mode) {
            return self.pick_modes(by, ordinals);
        }
        let word = if ordered {
            "ordered-ordinals"
        } else {
            "ordinals"
        };
        let mut args = Vec::with_capacity(ordinals.len() + 1);
        args.push(Arg::Word(word.into()));
        for &o in ordinals {
            args.push(Arg::Int(i64::from(o)));
        }
        self.apply(by, Verb::Choose, args)?;
        self.auto_choice.explicit_slots.extend(hand_slots);
        Ok(())
    }
}

impl Driver<'_> {
    /// Whether the fixture's next action is another boolean answer by `by`.
    fn next_is_word(&self, at: usize, by: usize) -> bool {
        matches!(
            self.case.actions.get(at + 1),
            Some(Act::ChooseWord { by: b, .. }) if *b == by
        )
    }
}

impl Driver<'_> {
    /// Before an action that is not an answer, or at a case's end, answers
    /// what the fixture left unscripted: the first option of a replacement
    /// order or a commander's return (CR 616.1, 903.9a), an announcement with
    /// one legal value (CR 107.3b), and a mandatory pick
    /// of permanents with no more candidates than picks, which has no choice
    /// in it (CR 101.3, 701.17a).
    pub(super) fn answer_unscripted(&mut self) -> Result<(), Refusal> {
        for _ in 0..16 {
            let Some(p) = self.pending_choice()? else {
                return Ok(());
            };
            // Putting chosen cards back on top "in any order" is a library
            // decision that offers only the cards just named: the case's own
            // ordering, if it has one, comes before the next action.
            let order = p.topic == "library"
                && p.required > 0
                && !p.choices.is_empty()
                && p.choices
                    .iter()
                    .all(|&c| self.picked.contains(&(c as usize)));
            let rule = order
                || p.topic == "replacement"
                // An exert the case does not name is declined (CR 508.1g, 701.43d).
                || p.exert.is_some()
                || (p.topic == "statebased" && p.choices == [0, 1])
                || (p.topic == "announce" && !p.mode && !p.done && p.choices.len() == 1);
            let forced = p.topic == "permanent"
                && !p.done
                && p.required > 0
                && p.choices.len() <= usize::from(p.required)
                // The one permanent or player an Aura can enchant as it enters (CR 303.4f).
                || p.topic == "plain" && !p.done && p.required == 1 && p.choices.len() == 1;
            let Some((seat, _)) = self.read()?.decision.filter(|_| rule || forced) else {
                return Ok(());
            };
            let seat = usize::from(seat);
            // CR 903.9b: the owner may decline a commander's move to the command
            // zone; a case that does not say moves it nowhere.
            if let Some(no) = p.decline {
                self.apply(seat, Verb::Choose, vec![Arg::Int(i64::from(no))])?;
                continue;
            }
            if forced {
                self.note_sole(seat, &p);
                for &c in &p.choices {
                    self.apply(seat, Verb::Choose, vec![Arg::Int(i64::from(c))])?;
                }
            } else {
                let code = self.unscripted_code(&p)?;
                self.apply(seat, Verb::Choose, vec![Arg::Int(code)])?;
            }
        }
        Ok(())
    }
}

impl Driver<'_> {
    pub(super) fn at_priority(&mut self) -> Result<bool, Refusal> {
        Ok(matches!(self.read()?.decision, Some((_, "priority"))))
    }
}

impl Driver<'_> {
    /// A boolean answer to a tap / untap / decline list: `false, true` is the
    /// second arm, `false, false` the third (CR 608.2d). `true` when it was one.
    fn three_way_word(
        &mut self,
        at: usize,
        by: usize,
        word: &str,
        p: &PendingChoice,
    ) -> Result<bool, Refusal> {
        if !three_way(p) {
            return Ok(false);
        }
        let is_false = word.eq_ignore_ascii_case("false");
        if self.option_false {
            self.option_false = false;
            let i = if is_false { 2 } else { 1 };
            self.apply(by, Verb::Choose, vec![Arg::Int(i)])?;
            return Ok(true);
        }
        if is_false && self.next_is_word(at, by) {
            self.option_false = true;
            return Ok(true);
        }
        // With no second option offered one `false` declines; a `tap` or `untap`
        // that the engine barred (already in that state, CR 608.2d, 701.26) leaves
        // the permanent as it is.
        let barred = (word.eq_ignore_ascii_case("tap") && !p.choices.contains(&0))
            || (word.eq_ignore_ascii_case("untap") && !p.choices.contains(&1));
        if (is_false && !p.choices.contains(&1)) || barred {
            self.apply(by, Verb::Choose, vec![Arg::Int(2)])?;
            return Ok(true);
        }
        Ok(false)
    }
}

impl Driver<'_> {
    /// `answer_unscripted` before the actions that are not answers themselves.
    pub(super) fn answer_unscripted_before(&mut self, a: &Act) -> Result<(), Refusal> {
        match a {
            Act::Cast { .. } | Act::Activate { .. } | Act::Pass(_) | Act::Attack { .. } => {
                let done = self.answer_unscripted();
                self.picked.clear();
                done
            }
            _ => Ok(()),
        }
    }
}

impl Driver<'_> {
    /// An empty list at a replacement that offers a decline declines it (a commander stays
    /// where it was going, CR 903.9a, 616.1), and at an entry copy makes none.
    fn empty_list_answers(&mut self, by: usize) -> Result<bool, Refusal> {
        if let Some(c) = self
            .pending_choice()?
            .and_then(|p| replacement_answer(&p, "false"))
        {
            self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(c))])?;
            return Ok(true);
        }
        // "Any player may have it deal damage to them": the cost taken on has no objects to name (CR 608.2d).
        // The case declines it with a cancel.
        let offered = (self.pending_choice()?).is_some_and(|p| {
            p.topic == "yesno"
                && p.options == Some(Options::Amount)
                && p.seat.map(usize::from) == Some(by)
        });
        let life_after = |word: &str| {
            let mut q = self.probe()?;
            q.apply(by, Verb::Choose, vec![Arg::Word(word.into())])
                .ok()?;
            q.life_of(by).ok()
        };
        let costs_life =
            offered && matches!((life_after("yes"), life_after("no")), (Some(y), Some(n)) if y < n);
        if costs_life {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            return Ok(true);
        }
        // Mana paid for an effect takes no object, so an empty list takes the payment on (CR 118.12); a no or a
        // cancel declines it.
        if self.pay_ask_for(by)? && self.asks_mana(by) {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            return Ok(true);
        }
        let copies = self
            .pending_choice()?
            .is_some_and(|p| super::ordinals::copies_on_entry(&p) || nobody_offered(&p));
        if copies {
            self.apply(by, Verb::Choose, vec![Arg::Int(0)])?;
        }
        Ok(copies)
    }

    /// A list of one that names an opponent, or whom something attacks: one player or permanent (CR 508.4).
    fn one_player_or_object(&mut self, by: usize, targets: &[Target]) -> Result<bool, Refusal> {
        let [one] = targets else {
            return Ok(false);
        };
        if self.answer_opponent(by, one)? {
            return Ok(true);
        }
        let attacks = |p: PendingChoice| p.options == Some(Options::Defender);
        if !self.pending_choice()?.is_some_and(attacks) {
            return Ok(false);
        }
        let one = self.target(one)?;
        self.apply(by, Verb::Choose, vec![one])?;
        Ok(true)
    }

    /// `choose for $x choice 0 = [...]` (CR 118.12, 608.2d, 700.2).
    pub(super) fn choose_many(
        &mut self,
        at: usize,
        by: usize,
        picks: &PickList,
    ) -> Result<(), Refusal> {
        match picks {
            PickList::Targets(targets) => {
                if self.already_auto_chosen(by, targets)?
                    || self.one_player_or_object(by, targets)?
                {
                    return Ok(());
                }
                if targets.is_empty() && self.names_nothing(by)? {
                    return Ok(());
                }
                if self.answer_state_based(by, targets.len())? {
                    return Ok(());
                }
                // An optional choice the engine skipped (nothing payable, nothing
                // to pick; CR 608.2d) leaves an empty decline after an earlier action nothing to answer.
                if targets.is_empty()
                    && (self.nothing_to_decline(at)? || self.empty_list_answers(by)?)
                {
                    return Ok(());
                }
                if self.search_by_parts(at, by, picks)?
                    || self.word_before_another(at, by, targets)?
                    || self.pick_by_kinds(at, by, targets)?
                    || self.answers_for_copies(by, targets)?
                    || self.put_in_one_order(by, targets)?
                    || self.one_for_each_word(by, targets)?
                {
                    return Ok(());
                }
                self.choose_targets(by, targets, false)
            }
            PickList::Ordinals(ordinals) => self.apply_choose_ordinals(by, ordinals, false),
        }
    }

    /// Whether an empty list at `at` has nothing to answer: no question is open.
    fn nothing_to_decline(&mut self, at: usize) -> Result<bool, Refusal> {
        Ok(at > 0 && self.pending_choice()?.is_none() && self.at_priority()?)
    }

    /// Whether an empty list was all there was to say of a word, a copy's targets, a stage or nothing.
    fn names_nothing(&mut self, by: usize) -> Result<bool, Refusal> {
        Ok(self.word_passed_over(by)?
            || self.keep_copy_target(by)?
            || self.close_target_stage(by)?
            || self.nothing_was_asked(by)?)
    }

    /// One list of cards where one instruction asks kind by kind ("a creature card and/or a
    /// land card", CR 608.2d): each card is named where it is offered, and a kind with none
    /// of the list is declined, or, where one must be named ("a Cleric, a Rogue"), it is one that an earlier
    /// kind has. A list whose order does not fit the kinds is tried in the others. One card is the open pick's own answer, never a later kind's,
    /// unless a yes to the whole instruction stands before it and no other choice after it; an empty list with nothing after it declines every kind.
    pub(super) fn pick_by_kinds(
        &mut self,
        at: usize,
        by: usize,
        targets: &[Target],
    ) -> Result<bool, Refusal> {
        let whole = targets.len() == 1 && !self.next_chooses(by) && self.said_yes_before(at, by);
        if (targets.len() == 1 && !whole) || (targets.is_empty() && self.next_chooses(by)) {
            return Ok(false);
        }
        if !self.pending_choice()?.is_some_and(|p| is_kind_pick(&p)) {
            return Ok(false);
        }
        let mut rest: Vec<(Arg, usize)> = Vec::with_capacity(targets.len());
        for t in targets {
            let slot = self.object_slots(std::slice::from_ref(t)).first().copied();
            let Some(slot) = slot else { return Ok(false) };
            rest.push((self.target(t)?, slot));
        }
        // A list the open pick takes whole is its answer. The rest is tried on a copy first: a list the
        // kinds cannot take keeps the plain answer's verdict, and so does one with no copy.
        let Some(mut probe) = self.probe() else {
            return Ok(false);
        };
        if !whole && !targets.is_empty() && probe.choose_targets(by, targets, false).is_ok() {
            return Ok(false);
        }
        let picked: Vec<usize> = rest.iter().map(|r| r.1).collect();
        let answered = self.picks_follow(at, by);
        for order in orders(rest.len()) {
            let rest: Vec<_> = order.iter().map(|&i| rest[i].clone()).collect();
            let tried = self
                .probe()
                .map(|mut p| p.answer_kinds(by, rest.clone(), answered));
            if matches!(tried, Some(Ok(true))) {
                let taken = self.answer_kinds(by, rest, answered)?;
                self.note_explicit_slots(&picked);
                return Ok(taken);
            }
        }
        Ok(false)
    }

    /// Whether the case's action before `at` (directives aside) is a yes of `by`'s.
    fn said_yes_before(&self, at: usize, by: usize) -> bool {
        let mut before = self.case.actions[..at].iter().rev();
        let last = before.find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        matches!(last, Some(Act::ChooseWord { by: b, word, .. })
            if *b == by && word.eq_ignore_ascii_case("true"))
    }

    /// Answers each kind's pick with a card of `rest` it offers, else declines it; whether
    /// every card was taken by one instruction: a card that has left the zone it was in before
    /// the next pick was taken by an instruction of its own. No pick of another spell or
    /// ability is answered.
    fn answer_kinds(
        &mut self,
        by: usize,
        mut rest: Vec<(Arg, usize)>,
        answered: bool,
    ) -> Result<bool, Refusal> {
        // The open pick is always this statement's to answer.
        let mut asked = false;
        let mut taken: Vec<(String, Zone, Option<u8>)> = Vec::new();
        let mut used: Vec<(Arg, usize)> = Vec::new();
        let resolving = top_of_stack(&self.read()?);
        while let Some(p) = self.pending_choice()?.filter(is_kind_pick) {
            let read = self.read()?;
            // The next player's pick is theirs to answer.
            let asks_by = read.decision.is_some_and(|d| usize::from(d.0) == by);
            if top_of_stack(&read) != resolving || !asks_by {
                break;
            }
            if taken
                .iter()
                .any(|(h, z, s)| zone_of(&read, h) != Some((*z, *s)))
            {
                return Ok(false);
            }
            let next = rest.iter().position(|r| super::ordinals::offers(&p, r.1));
            let arg = match next {
                Some(i) => {
                    let pick = rest.remove(i);
                    used.push(pick.clone());
                    let arg = pick.0;
                    if let Arg::Handle(h) = &arg
                        && let Some((z, s)) = zone_of(&read, h)
                    {
                        taken.push((h.clone(), z, s));
                    }
                    arg
                }
                None if rest.is_empty() && answered && asked => break,
                None if p.done => Arg::Word("done".into()),
                None => match used.iter().find(|r| super::ordinals::offers(&p, r.1)) {
                    Some(again) => again.0.clone(),
                    None => return Ok(false),
                },
            };
            self.apply(by, Verb::Choose, vec![arg])?;
            asked = true;
        }
        Ok(rest.is_empty())
    }

    /// `choose for $x choice 0 = ordered [...]` (CR 603.3b, 608.2d).
    pub(super) fn choose_ordered(&mut self, by: usize, picks: &PickList) -> Result<(), Refusal> {
        match picks {
            PickList::Targets(targets) if self.left_in_library(by, targets)? => Ok(()),
            PickList::Targets(targets) => self.choose_targets(by, targets, true),
            PickList::Ordinals(ordinals) => {
                let ordinals = self.trigger_ordinals(ordinals)?;
                if self.order_waiting(by, &ordinals)? {
                    return Ok(());
                }
                self.apply_choose_ordinals(by, &ordinals, true)
            }
        }
    }

    /// Answers a pick list of targets or objects: at `Topic::YesNo`, an empty
    /// list declines (`no`) and a non-empty list answers `yes` first, then
    /// feeds any follow-up cost-stage or pick-list choice (CR 118.12, 608.2d).
    pub(super) fn choose_targets(
        &mut self,
        by: usize,
        targets: &[Target],
        ordered: bool,
    ) -> Result<(), Refusal> {
        if targets.is_empty() && self.yes_no_pending()? {
            return self.apply(by, Verb::Choose, vec![Arg::Word("no".into())]);
        }
        let picked = self.object_slots(targets);
        let resolved: Vec<Arg> = targets
            .iter()
            .map(|t| self.target(t))
            .collect::<Result<_, _>>()?;
        if self.reveal_for(by, &picked)? {
            return Ok(());
        }
        if !resolved.is_empty() && self.yes_no_pending()? {
            let accepted =
                matches!(resolved.as_slice(), [Arg::Handle(h)] if self.yes_no_accepts(h)?);
            // "You may pay": the objects named are all that is paid, and a `payment` line after them
            // has nothing left to pay (CR 118.12).
            let pays = self
                .pending_choice()?
                .is_some_and(|p| p.ckind == Some(crate::run::engine::ckind::PAY));
            self.amount_paid = pays;
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            if self.cost_stage_pending()? {
                return self.choose_cost_objects(by, resolved, &picked);
            }
            if accepted {
                return Ok(());
            }
            return self.choose_target_list(by, resolved, &picked, ordered);
        }
        if !resolved.is_empty() && self.cost_stage_pending()? {
            return self.choose_cost_objects(by, resolved, &picked);
        }
        self.choose_target_list(by, resolved, &picked, ordered)
    }

    /// Feeds each object in `items` to an open `COST_ONLY` / cost stage one
    /// decision at a time and refuses an incomplete payment (CR 118.12, 601.2h).
    fn choose_cost_objects(
        &mut self,
        by: usize,
        items: Vec<Arg>,
        picked: &[usize],
    ) -> Result<(), Refusal> {
        for (i, item) in items.into_iter().enumerate() {
            // What is asked once the cost is paid is another question (CR 601.2h, 603.12).
            if i > 0 && !self.cost_stage_pending()? {
                return Err(Refusal::illegal("the cost takes no more objects"));
            }
            self.apply(by, Verb::Choose, vec![item])?;
        }
        self.close_cost_stage(by, false)?;
        if self.cost_stage_pending()? {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        self.note_explicit_slots(picked);
        Ok(())
    }

    /// Whether a named object the engine left out because it is an Aura with nothing
    /// to wear (CR 303.4g, 608.2d) is declined instead: none where nothing was asked,
    /// else the open pick's decline. Every other unoffered object stays a difference.
    fn declines_unfit_aura(
        &mut self,
        by: usize,
        items: &[Arg],
        picked: &[usize],
    ) -> Result<bool, Refusal> {
        if items.is_empty() || picked.len() != items.len() {
            return Ok(false);
        }
        for item in items {
            let Arg::Handle(h) = item else {
                return Ok(false);
            };
            if !matches!(self.eng.aura_stays_unattached(by as u8, h), Some(true)) {
                return Ok(false);
            }
        }
        let Some(p) = self.pending_choice()? else {
            return Ok(true);
        };
        if picked.iter().any(|&s| super::ordinals::offers(&p, s)) {
            return Ok(false);
        }
        self.cancel_or_decline(by)?;
        Ok(true)
    }

    fn choose_target_list(
        &mut self,
        by: usize,
        items: Vec<Arg>,
        picked: &[usize],
        ordered: bool,
    ) -> Result<(), Refusal> {
        // The case answers each target word with a list of its own (CR 601.2c).
        let word = if ordered {
            "ordered-list"
        } else if self.next_chooses(by) {
            "word-list"
        } else {
            "list"
        };
        if self.declines_unfit_aura(by, &items, picked)? {
            return Ok(());
        }
        let mut args = Vec::with_capacity(items.len() + 1);
        args.push(Arg::Word(word.into()));
        args.extend(items.iter().cloned());
        let before = self.pending_choice()?;
        self.apply(by, Verb::Choose, args)
            .map_err(|e| self.classify_choose_skew(by, &items, e))?;
        // The targets are chosen at once: a list that leaves the same question open has too few
        // (CR 601.2c, 603.3d).
        if word == "list"
            && let (Some(before), Some(p)) = (before, self.pending_choice()?)
            && p.topic == "target"
            && !p.done
            && before.topic == "target"
            && p.choices.len() + items.len() == before.choices.len()
            && p.choices.iter().all(|c| before.choices.contains(c))
        {
            return Err(Refusal::illegal("too few targets"));
        }
        self.note_explicit_slots(picked);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::option_answer;
    use crate::run::engine::{PendingChoice, ckind};

    fn option_choice(words: Vec<&'static str>, choices: Vec<u32>) -> PendingChoice {
        PendingChoice {
            topic: "plain",
            ckind: Some(ckind::OPTION),
            choices,
            done: false,
            mode: false,
            required: 1,
            seat: Some(0),
            exert: None,
            names: false,
            splice: false,
            kick: false,
            untaps: false,
            options: None,
            words,
            offers: false,
            either_each: false,
            entry: None,
            decline: None,
        }
    }

    #[test]
    fn option_answer_maps_friend_or_foe_to_one_based_choices() {
        let foe = option_choice(vec!["Friend", "Foe"], vec![1, 2]);
        assert_eq!(option_answer(&foe, "true"), Some(1));
        assert_eq!(option_answer(&foe, "false"), Some(2));
        let plain = option_choice(vec![], vec![0, 1]);
        assert_eq!(option_answer(&plain, "true"), Some(0));
        assert_eq!(option_answer(&plain, "false"), Some(1));
    }
}
