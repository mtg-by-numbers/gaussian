//! `gx-compile::enter`: how a permanent enters the battlefield (CR 614.1c,
//! 614.1d, 614.12) as the face's entry rows (`gx_prog::enter::Entry`).
//!
//! Every `Ability::Enter` of a face folds into one [`Rows`]: tapped, and up
//! to two counter kinds, each a fixed amount or the X its spell was cast
//! with (CR 107.3m), or counting the cards of a graveyard you own that pass a
//! filter as it enters ("a +1/+1 counter for each Zombie card in your
//! graveyard", CR 122.6, 614.1c; [`Rows::counted`], counter pair 0). Two entries of one kind and amount form add up; a
//! third counter kind refuses `engine:enter counters`. An entry that chooses
//! a creature type, a colour (CR 614.1c, 205.3m, 105.1) or between two words
//! with no rules meaning (CR 614.12b, 607.2f) names its kind; a face
//! that chooses two different things refuses `engine:enter choices`.
//!
//! A conditional counter amount (`Value::When`: "if it was kicked, it enters
//! with two +1/+1 counters", CR 702.33d, 608.2c) folds its condition the
//! same way into counter pair 1's test ([`Rows::pair1_if`]); the amount is a
//! constant.
//!
//! An entry that is tapped when a condition holds ("enters tapped unless you
//! control ...", CR 614.1c) folds its condition into one
//! [`gx_prog::spell::Cond`] exactly as a trigger's intervening "if" does
//! (`routine::trigger_cond`): a count of battlefield objects passing a
//! filter compared with a number, `Not` inverting the comparison. "Unless
//! you control A or B" is two such tests (both must hold for it to enter
//! tapped). A condition that does not fold refuses `engine:enter condition
//! <kind>`.

use crate::filter::{Refusal, Site, Subtypes, type_bit};
use crate::routine::{set_filter, trigger_cond};
use gx_ir::arith::DistinctProp;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::{Choose, CopyTest, Entry, When};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond as C;
use gx_ir::value::Value;
use gx_prog::chosen::kind;
use gx_prog::enter::{Grant, copy, grant_flags};
use gx_prog::spell::{Cond, cond};

mod grant_row;
use grant_row::compile_grant;
pub(crate) use grant_row::under;
pub(crate) mod spell_fact;
use gx_prog::enter::{Price, counted as counts};
use spell_fact::spell_fact;

/// Maximum entry grants compiled on one face.
const MAX_GRANTS: usize = 2;

/// A face's entry rows: tapped, (counter id, amount, amount is X) pairs,
/// and entering-counter grants for other permanents its controller puts onto
/// the battlefield (CR 614.1c, 614.12).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// A token face the effect that makes it creates tapped
    /// ([`gx_prog::enter::Entry::made_tapped`], CR 111.3, 707.2).
    pub made_tapped: bool,
    /// It enters tapped when both hold (CR 614.1c, 614.12).
    pub tapped_if: Option<[Cond; 2]>,
    /// What its controller may pay as it enters, and what hangs on it.
    pub price: Option<Price>,
    /// Up to two counter pairs (CR 122.6); id 0 is an empty pair.
    pub counters: [(u8, u8, bool); 2],
    /// Counter pair 0's amount is the number of cards passing this test as it
    /// enters (CR 122.6, 614.1c, 614.12; `gx_prog::enter::Entry::counted`).
    pub counted: Option<Cond>,
    /// Counter pair 1's amount, counted in the same way (`gx_prog::enter::Entry::counted_too`), under
    /// [`Self::pair1_if`] if there is one.
    pub counted_too: Option<Cond>,
    /// Entering-counter grants for other permanents its controller puts onto
    /// the battlefield (CR 614.1c, 614.12; at most two per face).
    pub grants: Vec<Grant>,
    /// The watched filters its counted amounts read ([`gx_prog::spell::tally::watch_local`]).
    pub watches: Vec<gx_prog::spell::tally::Watch>,
    /// Its controller chooses a creature type, a colour or between two words
    /// as it enters (CR 614.1c, 614.12, 614.12b; [`kept_kind`]); at most one
    /// choice per face.
    pub choose: Option<Choose>,
    /// A second choice of a distinct kind made as it enters.
    pub choose_also: Option<Choose>,
    /// Counter pair 1 is added only when this test holds as it enters
    /// ([`gx_prog::enter::Entry::pair1_if`]; CR 608.2c, 614.1c, 614.12).
    pub pair1_if: Option<Cond>,
    /// Counter pair 0 stands under that test too ([`flags::PAIR0_IF`]): nothing is added to it.
    pub pair0_if: bool,
    /// The keyword it enters with when that test holds ([`gx_prog::enter::Entry::gives`]).
    pub gives: u8,
    /// The test of [`Self::gives`].
    pub gives_if: Option<Cond>,
    /// The test that counter pair 0 stands under when that is not pair 1's.
    pub pair0_test: Option<Cond>,
    /// The ability it enters with, by its part in the face's own table, and its test ([`gx_prog::enter::Entry::with`]).
    pub with: Option<(Option<Cond>, u8)>,
    /// It enters with counters of kinds its controller chooses ([`gx_prog::enter::Entry::either`]).
    pub either: Option<gx_prog::enter::Either>,
    /// It has an echo trigger ([`is_echo`]): its echo is due whenever it
    /// comes under a player's control (CR 702.30a,
    /// [`gx_prog::enter::flags::ECHO`]).
    pub echo: bool,
    /// As it enters, its controller looks at an opponent's hand before its
    /// entry choice (CR 701.20e, 402.3, [`gx_prog::enter::flags::LOOK_AT_HAND`]).
    pub look_at_hand: bool,
    /// It enters prepared (CR 723.3a, 614.1c; `Ability::EntersPrepared`).
    pub prepared: bool,
    /// Its day and night keyword ([`gx_prog::enter::bound`]; CR 702.145a).
    pub bound: u8,
    /// It may enter as a copy of a permanent that passes this test
    /// ([`gx_prog::enter::Entry::copy`]; CR 614.1c, 707.2).
    pub copy: Option<Cond>,
    /// The exceptions of that copy and the name it has, until the program's table gives them the number
    /// that [`copy::TEMPLATE`] holds (CR 707.9b).
    pub copy_except: Option<(gx_prog::copy::CopyExcept, String)>,
    /// The test whose failure leaves the copy with no exceptions ([`gx_ir::enter::CopyEntry::except_if`]).
    pub copy_test: Option<Cond>,
    /// The abilities of those exceptions, by their rows among the card's granted ones (CR 707.9a).
    pub copy_given: Vec<crate::statics::Op>,
    /// The "when you do" ability of that copy, by its row among the card's granted ones (CR 603.12).
    pub copy_then: Option<crate::statics::Op>,
    /// What its devour sacrifices when that isn't creatures ([`gx_prog::enter::Entry::devours`]; CR 702.82c).
    pub devours: Option<Cond>,
    /// The event these rows are about: [`When::Enters`] but for those of [`Self::turned`].
    pub when: When,
    /// What happens as it is turned face up (CR 708.11) or transforms (CR 701.27i), as an entry of its own.
    pub turned: Option<Box<Rows>>,
    /// The counters it enters with only as a copy, at most two, in the entry's own counter cells: kind,
    /// amount, whether that is X, and the test ([`gx_prog::enter::Entry::copy_counter`]).
    pub copy_with: Vec<(u8, u8, bool, Option<Cond>)>,
    /// Copiable entry options before `copyex::link` numbers them into `becomes_ids`.
    pub becomes: Vec<gx_prog::copy::CopyExcept>,
    /// Linked template ids for [`Self::becomes`], filled by `copyex::link`.
    pub becomes_ids: [u16; 3],
    /// Whether [`Self::becomes`] is picked by an uncalled coin flip (CR 705.2).
    pub becomes_coin: bool,
}

/// Whether a triggered ability's body is an echo trigger (its leading
/// intervening "if" is `Cond::EchoDue`), so its face enters with
/// [`gx_prog::enter::flags::ECHO`] (CR 702.30a). A wrong compile (test-only
/// toggle) never sets the flag.
pub fn is_echo(b: &gx_ir::effect::Body) -> bool {
    matches!(
        b.effects.first(),
        Some(gx_ir::effect::Effect::Intervening(
            gx_ir::flow::Cond::EchoDue
        ))
    ) && !crate::toggle::on("echo-entry-flag-dropped")
}

impl Rows {
    /// What it tests as it enters: each condition, count and choice of something to copy (CR 614.12).
    pub fn tests(&self) -> impl Iterator<Item = &Cond> {
        let one = [
            &self.counted,
            &self.counted_too,
            &self.pair1_if,
            &self.copy,
            &self.copy_test,
        ];
        let up = self.turned.iter().flat_map(|r| &r.counted);
        one.into_iter()
            .flatten()
            .chain(self.tapped_if.iter().flatten())
            .chain(self.devours.iter().chain(up).chain(&self.pair0_test))
            .chain(self.copy_with.iter().filter_map(|w| w.3.as_ref()))
            .chain(self.grants.iter().filter_map(Grant::counted))
    }

    /// Adds the entry grant `g`, one more of the few a face has.
    fn grant(&mut self, g: Grant) -> Result<(), Refusal> {
        if self.grants.len() >= MAX_GRANTS {
            return Err("engine:entry grants".into());
        }
        self.grants.push(g);
        Ok(())
    }

    /// The amounts it counts that may read one of [`Self::watches`], for the program's link to name it.
    pub fn counts_mut(&mut self) -> impl Iterator<Item = &mut Cond> {
        let own = [&mut self.counted, &mut self.counted_too];
        let grants = self.grants.iter_mut().map(|g| &mut g.by);
        (own.into_iter().flatten().chain(grants))
            .filter(|c| c.kind == cond::COUNT && counts::parts(c.cmp).0 == counts::TALLY)
    }

    /// What happens as the permanent is turned face up (CR 708.11) or transforms (CR 701.27i;
    /// `Program::turn_entry`).
    pub fn turned(&self) -> gx_prog::enter::Entry {
        match &self.turned {
            Some(r) => gx_prog::enter::Entry {
                up: r.when != When::Transforms,
                ..r.entry()
            },
            None => gx_prog::enter::Entry::NONE,
        }
    }

    /// The effect of [`Self::with`], which ends with the turn for a copy ("it gains haste until end of turn").
    fn gained(&self) -> Option<gx_prog::enter::With> {
        self.with.map(|(_, part)| gx_prog::enter::With {
            routine: 0,
            part,
            until_end_of_turn: self.copy.is_some(),
        })
    }

    /// The program record ([`gx_prog::enter::Entry`]).
    pub fn entry(&self) -> gx_prog::enter::Entry {
        use gx_prog::enter::flags;
        let mut pairs = self.counters;
        for (p, &(id, n, x, _)) in pairs.iter_mut().zip(&self.copy_with) {
            *p = (id, n, x);
        }
        let with = |k: usize| self.copy_with.get(k).and_then(|w| w.3);
        let [(i0, n0, x0), (i1, n1, x1)] = pairs;
        let mut f = 0;
        let conds = match self.tapped_if {
            Some(c) if !self.tapped => {
                f |= flags::TAPPED_IF;
                c
            }
            _ => [Cond::NONE; 2],
        };
        for (on, bit) in [
            (self.tapped, flags::TAPPED),
            (x0, flags::X0),
            (x1, flags::X1),
            (self.pair0_if, flags::PAIR0_IF),
            (self.echo, flags::ECHO),
            (self.look_at_hand, flags::LOOK_AT_HAND),
            (self.choose == Some(Choose::Under), flags::UNDER),
        ] {
            if on {
                f |= bit;
            }
        }
        // A counted pair 0 is marked by `conds[1]` (`Entry::counted`).
        let mut conds = conds;
        if let Some(c) = self.devours {
            conds[0] = c;
        }
        if let Some(c) = self.counted {
            conds[1] = c;
        }
        if let Some(c) = self.counted_too {
            conds[0] = c;
        }
        if let Some(c) = with(0).or(self.pair0_test) {
            conds[0] = c;
        }
        if let Some(c) = self.copy_test {
            conds[0] = c;
        }
        gx_prog::enter::Entry {
            flags: f,
            choose: [
                self.choose.map_or(kind::NONE, kept_kind),
                self.choose_also.map_or(kind::NONE, kept_kind),
            ],
            counters: [(i0, n0), (i1, n1)],
            conds,
            // CR 208.2b: no gx_ir entry carries a size choice yet.
            sizes: [None; 2],
            riot: self.choose == Some(Choose::Riot),
            price: self.price.unwrap_or(Price::NONE),
            unleash: self.choose == Some(Choose::Unleash),
            devour: pick_counters(self.choose).0,  // CR 702.82a
            amplify: pick_counters(self.choose).1, // CR 702.38a
            tribute: pick_counters(self.choose).2, // CR 702.104a
            made_tapped: self.made_tapped,         // CR 111.3, 707.2
            prepared: self.prepared,               // CR 723.3a
            bound: self.bound,                     // CR 702.145a
            copy: self.copy.unwrap_or(Cond::NONE),
            pair1_if: self.pair1_if.or(with(1)).unwrap_or(Cond::NONE),
            gives: self.gives,
            with: self.gained(),
            up: false,
            becomes: self.becomes_ids,
            becomes_coin: self.becomes_coin,
            either: self.either.unwrap_or(gx_prog::enter::Either::NONE),
            except: Self::except_code_of(self.choose, self.becomes_ids[2] != 0),
            except_also: Self::except_code_of(self.choose_also, false),
        }
    }

    /// Encodes an entry choice's restriction or option count for `Entry::except` / `except_also`.
    fn except_code_of(choose: Option<Choose>, has_third_becomes: bool) -> u8 {
        match choose {
            // CR 105.1: the colour it may not choose, as its index plus 1.
            Some(Choose::ColourExcept(c))
                if !crate::toggle::on("enter-excluded-colour-offered") =>
            {
                c as u8 + 1
            }
            // CR 105.1: a restricted list of colours as a 5-bit mask with bit 0x20 set (+1 for encoding).
            Some(Choose::ColourMask(m)) => (0x20 | (m & 0x1F)) + 1,
            // CR 102.3: the chooser is no opponent of themselves.
            Some(Choose::Opponent) => 1,
            // CR 201.4a: its rule's number plus 1 ([`row`] refuses one with none).
            Some(Choose::CardName(of)) => {
                crate::routine::choose_type::name_rule(of).map_or(0, |r| r + 1)
            }
            // CR 107.1: the code of its numbers plus 1 ([`row`] refuses a range with none).
            Some(Choose::Number(lo, hi)) => number_code(lo, hi).map_or(0, |c| c + 1),
            // CR 119.4: any amount of life.
            Some(Choose::AnyLife) => gx_prog::chosen::LIFE + 1,
            // CR 205.3i, 305.6: the basic land types it may name, or any land type.
            Some(Choose::LandType(of)) => of + 1,
            // CR 205.3m: its list's number plus 1 ([`choice`] refuses one with none).
            Some(Choose::TypeAmong(of)) => {
                creature_list(of).map_or(0, |at| gx_prog::chosen::land::LISTED + at + 1)
            }
            // CR 205.2a: its list's number plus 1 ([`choice`] refuses one with none).
            Some(Choose::CardType(of)) => type_list(of).map_or(0, |at| at + 1),
            None if has_third_becomes => 4,
            _ => 0,
        }
    }
}

/// The number of the list of creature types `of` ([`Choose::TYPE_LISTS`]; CR 205.3m), if the engine has it.
fn creature_list(of: u8) -> Option<u8> {
    let want = Choose::TYPE_LISTS.get(usize::from(of))?;
    let lists = &gx_prog::chosen::TYPE_LISTS;
    u8::try_from(lists.iter().position(|l| l == want)?).ok()
}

/// The number of the list of card types `of` (CR 205.2a), if the engine has it.
fn type_list(of: u16) -> Option<u8> {
    let lists = &gx_prog::chosen::CARD_TYPE_LISTS;
    u8::try_from(lists.iter().position(|&l| l == of)?).ok()
}

/// The code of an entry's numbers from `lo` to `hi` (CR 107.1), if the engine has one.
fn number_code(lo: u8, hi: u8) -> Option<u8> {
    let (lo, hi) = crate::routine::choose_type::ends(lo, hi);
    gx_prog::chosen::number_code(lo, hi)
}

/// The kind of value the choice `c` keeps ([`gx_prog::chosen`]; CR 607.2,
/// 614.12), [`kind::NONE`] for a choice that keeps none.
const fn kept_kind(c: Choose) -> u8 {
    match c {
        Choose::CreatureType | Choose::TypeAmong(_) | Choose::LandType(_) => kind::TYPE,
        Choose::CardType(_) => kind::CARD_TYPE,
        Choose::Parity => kind::PARITY,
        Choose::Colour | Choose::ColourExcept(_) | Choose::ColourMask(_) => kind::COLOUR,
        Choose::Word(_) => kind::WORD,
        Choose::Player | Choose::Opponent => kind::PLAYER,
        Choose::CardName(_) => kind::NAME,
        Choose::Number(..) | Choose::AnyLife => kind::NUMBER,
        _ => kind::NONE,
    }
}

/// The counters of an entry choice: (devour, amplify, tribute).
const fn pick_counters(c: Option<Choose>) -> (u8, u8, u8) {
    match c {
        Some(Choose::Devour(n)) => (n, 0, 0),
        Some(Choose::Amplify(n)) => (0, n, 0),
        Some(Choose::Tribute(n)) => (0, 0, n),
        _ => (0, 0, 0),
    }
}

/// CR 614.1c, 707.5: the "may enter as a copy" choice compiles to one filter row, once per card.
fn copy_row(c: &gx_ir::enter::CopyEntry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    if rows.copy.is_some() {
        return Err("engine:enter copy twice".into());
    }
    let compile = |f: &Filter, fills: u16| {
        let filter = crate::filter::compile_with(f, Site::Other, st, fills)?;
        if filter.reads_attached() || filter.reads_chosen() {
            return Err(Refusal::from("engine:enter copy filter"));
        }
        Ok(filter)
    };
    let filter = compile(&c.filter, crate::filter::fills::ENTRY_COPY)?;
    for w in &c.with {
        let (n, x) = match w.n {
            Value::Fixed(n) => (u8::try_from(n).unwrap_or(0), false),
            Value::X => (0, true),
            _ => (0, false),
        };
        if n == 0 && !x {
            return Err("engine:enter copy counters".into());
        }
        let test = match &w.test {
            CopyTest::Always => None,
            CopyTest::Result(f) => Some((f, 0)),
            CopyTest::Copied(f) => Some((f, 1)),
        };
        let test = test
            .map(|(f, value)| {
                Ok::<_, Refusal>(Cond {
                    kind: cond::COUNT,
                    filter: compile(f, 0)?,
                    value,
                    ..Cond::NONE
                })
            })
            .transpose()?;
        rows.copy_with.push((counter_id(w.kind, st)?, n, x, test));
    }
    if c.counters_of {
        rows.copy_with.push((copy::COUNTERS_OF, 1, false, None));
    }
    if rows.copy_with.len() > 2 {
        return Err("engine:enter copy counters".into());
    }
    rows.copy_test = copy_except_test(&c.except_if, &compile, rows)?;
    rows.copy = Some(Cond {
        kind: cond::COUNT,
        filter,
        value: (copy::TAPPED * i16::from(c.tapped))
            | (copy::WITH * i16::from(!rows.copy_with.is_empty() || rows.copy_test.is_some()))
            | (copy::UNTIL_END_OF_TURN * i16::from(c.until_end_of_turn))
            | (copy::TESTED * i16::from(c.except.if_creature || rows.copy_test.is_some())),
        ..Cond::NONE
    });
    if c.except.this_ability {
        return Err("engine:copy exception this ability".into());
    }
    if !c.except.is_empty() || c.then.is_some() {
        // One question for the counters and the keyword, asked as it enters (CR 707.9f, 614.12).
        let creature = CopyTest::Result(Filter::Type(gx_ir::filter::CardType::Creature));
        if c.except.if_creature && c.with.first().is_none_or(|w| w.test != creature) {
            return Err("engine:enter copy exception condition".into());
        }
        let ex = crate::routine::m1p::copytok::compile_except(&c.except, st)?;
        rows.copy_except = Some((ex, c.except.name.clone().unwrap_or_default()));
    }
    Ok(())
}

/// The test of a copy entry's exceptions (CR 702.128a, 707.9b): a failure leaves no
/// exceptions, marked by `cmp` 1 in the count row.
fn copy_except_test(
    except_if: &Option<Filter>,
    compile: &impl Fn(&Filter, u16) -> Result<gx_prog::filter::Filter, Refusal>,
    rows: &Rows,
) -> Result<Option<Cond>, Refusal> {
    let Some(t) = except_if else {
        return Ok(None);
    };
    if !rows.copy_with.is_empty() {
        return Err("engine:enter copy exception condition".into());
    }
    if crate::toggle::on("enter-copy-condition-dropped") {
        return Ok(None);
    }
    Ok(Some(Cond {
        kind: cond::COUNT,
        filter: compile(t, 0)?,
        cmp: 1,
        ..Cond::NONE
    }))
}

/// Compiles a copiable entry choice (or coin flip) into `rows` (CR 614.1c, 613.2a, 707.2, 708.11).
fn becomes_row(
    bc: &gx_ir::enter::BecomesChoice,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<(), Refusal> {
    if !(2..=3).contains(&bc.options.len()) || !rows.becomes.is_empty() {
        return Err("engine:enter becomes".into());
    }
    if crate::toggle::on("enter-becomes-dropped") {
        return Ok(());
    }
    let compiled: Vec<_> = bc
        .options
        .iter()
        .map(|opt| crate::routine::m1p::copytok::compile_except(opt, st))
        .collect::<Result<_, _>>()?;
    rows.becomes = compiled;
    rows.becomes_coin = bc.coin;
    Ok(())
}

/// Compiles the entry `e` of a permanent that is there, turned face up or transformed (CR 708.11, 701.27i),
/// into the entry of its own that `rows` has for that, one event for a face.
fn turned_row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    let when = match e.when {
        When::Transforms => When::Transforms,
        _ => When::TurnedUp,
    };
    let of_turn = Entry {
        when: e.when,
        choose: e.choose,
        counters: e.counters.clone(),
        becomes_choice: e.becomes_choice.clone(),
        ..Entry::default()
    };
    if *e != of_turn || rows.turned.as_ref().is_some_and(|r| r.when != when) {
        return Err("engine:change as it is turned".into());
    }
    if when == When::Transforms && crate::toggle::on("transform-choice-dropped") {
        return Ok(());
    }
    let to = rows.turned.get_or_insert_default();
    to.when = when;
    if let Some(c) = e.choose {
        choice(c, e, st, to)?;
    }
    if let Some(bc) = &e.becomes_choice {
        becomes_row(bc, st, to)?;
    }
    for (k, n) in &e.counters {
        turned_counters(to, *k, n, st)?;
    }
    Ok(())
}

/// Compiles the entry `e` into `rows`.
pub fn row(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    row_with_filters(e, st, rows, &mut Vec::new())?;
    match &e.copy {
        Some(c) if !c.except.add_abilities.is_empty() => {
            Err("engine:copy exception ability".into())
        }
        Some(c) if c.then.is_some() => Err("engine:enter copy when".into()),
        _ => Ok(()),
    }
}

/// [`row`], with the face's replacement filter rows, which an entry grant may name
/// (`Grant::row`, CR 614.1c).
pub fn row_with_filters(
    e: &Entry,
    st: &Subtypes,
    rows: &mut Rows,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<(), Refusal> {
    if e.when != When::Enters {
        turned_row(e, st, rows)?;
    }
    match e.when {
        When::Enters | When::EntersOrTurnedUp => entering_row(e, st, rows, filters),
        When::TurnedUp | When::Transforms => counted_by_choice(rows),
    }
}

/// Compiles what `e` says as the permanent enters into `rows`.
fn entering_row(
    e: &Entry,
    st: &Subtypes,
    rows: &mut Rows,
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Result<(), Refusal> {
    rows.tapped |= e.tapped;
    rows.look_at_hand |= e.look_at_hand;
    // CR 732.1, 614.1c: it names the designation as it enters, when neither.
    match e.neither_becomes {
        Some(gx_ir::flow::DayNight::Day) => rows.bound |= gx_prog::enter::bound::NEITHER_DAY,
        Some(gx_ir::flow::DayNight::Night) => rows.bound |= gx_prog::enter::bound::NEITHER_NIGHT,
        Some(gx_ir::flow::DayNight::Neither) => return Err("engine:enter becomes neither".into()),
        None => {}
    }
    if let Some(c) = e.choose {
        choice(c, e, st, rows)?;
    }
    if let Some(c) = e.choose_also {
        choice(c, e, st, rows)?;
    }
    if let Some(c) = &e.copy {
        copy_row(c, st, rows)?;
    }
    if let Some(bc) = &e.becomes_choice {
        becomes_row(bc, st, rows)?;
    }
    conditions(e, st, rows)?;
    devours(e, st, rows)?;
    for (k, n) in &e.counters {
        counters(rows, *k, n, st)?;
    }
    if let Some(c) = &e.either {
        let row = counter_choice(c, st, rows)?;
        if rows.either.replace(row).is_some() {
            return Err("engine:enter counter choice twice".into());
        }
    }
    // A second one, under a test of its own, is an effect ([`Rows::enters_with`]).
    let clause_if = clause(e, st)?;
    let second = rows.gives != 0 && rows.gives_if != clause_if;
    if let Some(k) = e.gives.as_ref().filter(|_| !second) {
        let bits = crate::statics::granted_keyword_bits(k.clone(), st)?;
        // One keyword of the word, beside the counters of the same condition (CR 614.1c).
        if rows.pair1_if.is_none() || rows.gives != 0 || !bits.is_power_of_two() {
            return Err("engine:enter keyword".into());
        }
        rows.gives = bits.trailing_zeros() as u8 + 1;
        rows.gives_if = clause_if;
    }
    for g in &e.grants {
        let g = compile_grant(g, st, filters, &mut rows.watches)?;
        rows.grant(g)?;
    }
    // The counters of the copy have the cells of the entry's own, and their tests those of its conditions.
    let taken = rows.counters != Rows::default().counters
        || [&rows.counted, &rows.counted_too, &rows.pair1_if]
            .iter()
            .any(|c| c.is_some())
        || rows.tapped_if.is_some();
    if taken && !rows.copy_with.is_empty() {
        return Err("engine:enter copy counters".into());
    }
    // One cell holds the test of counter pair 0, a second count, what it devours or the test it is tapped by.
    let cell = rows.counted_too.is_some() || rows.devours.is_some() || rows.tapped_if.is_some();
    if rows.pair0_if && cell {
        return Err("engine:enter counters under a test beside a second count".into());
    }
    counted_by_choice(rows)
}

/// Whether what the entry counts by a choice is one it makes (CR 607.2d): the type or the player that it chooses,
/// in its first count alone.
fn counted_by_choice(rows: &Rows) -> Result<(), Refusal> {
    let chosen = |c: &Option<Cond>| c.as_ref().is_some_and(|c| c.filter.reads_chosen());
    let asked = [rows.choose, rows.choose_also]
        .into_iter()
        .flatten()
        .any(|c| matches!(kept_kind(c), kind::TYPE | kind::PLAYER));
    let turned = rows.turned.as_ref().is_some_and(|r| chosen(&r.counted));
    if chosen(&rows.counted) && !asked || chosen(&rows.counted_too) || turned {
        return Err("engine:enter counted filter".into());
    }
    Ok(())
}

/// The one test that the counters of `e` stand under, if they do.
fn clause(e: &Entry, st: &Subtypes) -> Result<Option<Cond>, Refusal> {
    let when = e.counters.iter().find_map(|(_, n)| match n {
        Value::When(c, _) => Some(c),
        _ => None,
    });
    when.map(|c| tests(c, st).map(|[k, _]| k)).transpose()
}

/// What the object may be made to devour (CR 702.82c): its row holds one condition, so another refuses.
fn devours(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    if let Some(f) = &e.devours {
        // Only what the object is, by its card types or a subtype, is asked of what is sacrificed.
        if !matches!(f, Filter::Type(_) | Filter::Subtype(_)) || rows.devours.is_some() {
            return Err("engine:devour quality".into());
        }
        rows.devours = Some(Cond {
            kind: cond::COUNT,
            filter: crate::filter::compile(f, Site::Other, st)?,
            ..Cond::NONE
        });
    }
    if rows.devours.is_some() && (rows.tapped_if.is_some() || rows.counted_too.is_some()) {
        return Err("engine:devour quality".into());
    }
    Ok(())
}

/// The `n` counters of kind `k` put on it as it is turned face up (CR 708.11). It is on the battlefield then, so a
/// count of permanents has to say "other", which is what the engine counts.
fn turned_counters(rows: &mut Rows, k: Counter, n: &Value, st: &Subtypes) -> Result<(), Refusal> {
    let others = |s: &ObjSet| {
        let on_board = matches!(s, ObjSet::Zone { zone, .. } if *zone == Zone::Battlefield);
        on_board && set_filter(s).is_ok_and(|(_, but)| but == [ObjRef::Source])
    };
    match n {
        Value::Fixed(_) => {}
        Value::Count(s) if others(s) => {}
        _ => return Err("engine:turned up counter amount".into()),
    }
    counters(rows, k, n, st)?;
    // The turn of a permanent reads one count.
    match rows.counted_too {
        Some(_) => Err("engine:enter counted twice".into()),
        None => Ok(()),
    }
}

/// The program numbers every type that the choice `c` offers, on a card in it or not (CR 205.3i, 205.3m).
fn offered_types(c: Choose, st: &Subtypes) -> Result<(), Refusal> {
    if let Choose::TypeAmong(of) = c {
        if creature_list(of).is_none() {
            return Err("engine:list of creature types to choose from".into());
        }
        let list = Choose::TYPE_LISTS.get(usize::from(of));
        for t in list.into_iter().copied().flatten() {
            st.id(t)?;
        }
    }
    if let Choose::LandType(of) = c {
        let basic = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
        for (i, t) in basic.iter().enumerate() {
            if of & (Choose::ANY_LAND_TYPE | 1 << i) != 0 {
                st.id(t)?;
            }
        }
        if of == Choose::ANY_LAND_TYPE {
            for t in gx_prog::subtype_kinds::names("land") {
                st.id(t)?;
            }
        }
    }
    Ok(())
}

/// The choice `c` entry `e` has its controller make (CR 614.1c), one for a card.
fn choice(c: Choose, e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    // CR 702.136b: one mark holds one choice, so a second riot refuses.
    if c == Choose::Riot && rows.choose == Some(Choose::Riot) {
        return Err("engine:enter riot twice".into());
    }
    // Neither ability of one card is asked again once the other is answered (CR 616.1b, 616.1c).
    if c == Choose::Under && e.copy.is_some() {
        return Err("engine:enter under a copy".into());
    }
    // CR 702.38b: one list holds one instance, so a second refuses.
    let pick = pick_counters(Some(c)) != (0, 0, 0);
    let second = match rows.choose {
        Some(first) if first == c && !pick => return Ok(()),
        Some(first)
            if !pick
                && rows.choose_also.is_none()
                && kept_kind(first) != kind::NONE
                && kept_kind(c) != kind::NONE
                && kept_kind(first) != kept_kind(c) =>
        {
            true
        }
        Some(_) => return Err("engine:enter choices".into()),
        None => false,
    };
    // CR 201.4a: the engine has a number for each rule a text gives.
    if let Choose::CardName(of) = c
        && crate::routine::choose_type::name_rule(of).is_none()
    {
        return Err("engine:card name rule".into());
    }
    if let Choose::CardType(of) = c
        && type_list(of).is_none()
    {
        return Err("engine:list of card types to choose from".into());
    }
    offered_types(c, st)?;
    if let Choose::Number(lo, hi) = c
        && number_code(lo, hi).is_none()
    {
        return Err("engine:range of a chosen number".into());
    }
    if second {
        rows.choose_also = Some(c);
    } else {
        rows.choose = Some(c);
    }
    Ok(())
}

/// The price `p` (CR 614.1c, 614.12a): a part of a cost that takes life, or objects its payer picks in one
/// zone.
fn price(p: &gx_ir::enter::Price, st: &Subtypes) -> Result<Price, Refusal> {
    use gx_ir::enter::Priced;
    use gx_prog::enter::price;
    use gx_prog::part::{self, Takes};
    let part = crate::layout::parts::leg(&p.part, st)?;
    let of = part::of(part.kind);
    // One zone, or what a behold takes from two.
    let one = of.from.is_power_of_two() || part.kind == part::BEHOLD;
    let picked = of.takes == Takes::Pick && one && !of.records();
    let life = part.kind == part::LIFE && !p.or_control && p.then == Priced::Tapped;
    if !(picked || life) {
        return Err("engine:enter price".into());
    }
    let (then, n) = match p.then {
        Priced::Tapped => (price::TAPPED, 0),
        Priced::Buried => (price::BURIED, 0),
        Priced::Counters(n) => (price::COUNTERS, n),
        Priced::Each(n) => (price::EACH, n),
    };
    Ok(Price {
        part,
        then,
        n,
        or_control: p.or_control,
        must: p.must,
    })
}

/// The price of `e` and the condition it enters tapped under (CR 614.1c).
fn conditions(e: &Entry, st: &Subtypes, rows: &mut Rows) -> Result<(), Refusal> {
    if let Some(p) = &e.price
        && rows.price.replace(price(p, st)?).is_some()
    {
        return Err("engine:enter price twice".into());
    }
    if let Some(c) = &e.tapped_if {
        let k = tests(c, st)?;
        if rows.counted.is_some() || rows.counted_too.is_some() {
            return Err("engine:enter counted twice".into());
        }
        if rows.tapped_if.is_some_and(|x| x != k) {
            return Err("engine:enter condition twice".into());
        }
        rows.tapped_if = Some(k);
    }
    Ok(())
}

/// The counted kind and the set of an amount that reads a characteristic over a set (CR 208.1,
/// 202.3, 614.12): "the greatest power among other creatures you control", "the total toughness
/// of ...", "the total mana value of ...".
fn over_set(n: &Value) -> Option<(u8, &ObjSet)> {
    use gx_ir::arith::Expr;
    use gx_ir::filter::Prop;
    let Value::Expr(x) = n else {
        return None;
    };
    match &**x {
        Expr::Most(Prop::Power, set) => Some((counts::MAX_POWER, set)),
        Expr::Sum(Prop::Toughness, set) => Some((counts::SUM_TOUGHNESS, set)),
        Expr::Sum(Prop::ManaValue, set) => Some((counts::SUM_MANA_VALUE, set)),
        _ => None,
    }
}

/// The `n` counters of kind `k` it enters with (CR 122.6, 614.1c).
fn counters(rows: &mut Rows, k: Counter, n: &Value, st: &Subtypes) -> Result<(), Refusal> {
    let id = counter_id(k, st)?;
    if let Value::When(c, n) = n {
        return gated(rows, id, c, n, st);
    }
    // CR 122.6: "two counters for each ...".
    let (n, times) = match n {
        Value::Expr(x) => match &**x {
            gx_ir::arith::Expr::Mul(Value::Fixed(k), n)
            | gx_ir::arith::Expr::Mul(n, Value::Fixed(k)) => (n, u8::try_from(*k).unwrap_or(0)),
            _ => (n, 1),
        },
        _ => (n, 1),
    };
    if let Some(c) = over_objects(n, times, false, st) {
        return counted(rows, id, c?);
    }
    if let Some((mode, arg)) = spell_fact(n, &mut rows.watches, st)? {
        let mode = counts::times(mode, times).ok_or("engine:enter counter factor")?;
        return counted_mode(rows, id, mode, arg);
    }
    let (n, x) = match n {
        _ if times != 1 => return Err("engine:enter counter amount".into()),
        Value::Fixed(n) => (
            u8::try_from(*n)
                .ok()
                .filter(|&n| n > 0)
                .ok_or("engine:enter counter amount")?,
            false,
        ),
        Value::X => (0, true),
        // CR 107.1b: a number less X.
        Value::Expr(e) => match &**e {
            // Wrong on purpose under a toggle: X itself.
            gx_ir::arith::Expr::Sub(Value::Fixed(_), Value::X)
                if crate::toggle::on("enter-less-x-is-x") =>
            {
                (0, true)
            }
            gx_ir::arith::Expr::Sub(Value::Fixed(n), Value::X) => (
                u8::try_from(*n).map_err(|_| "engine:enter counter amount")?,
                true,
            ),
            _ => return Err("engine:enter counter amount".into()),
        },
        _ => return Err("engine:enter counter amount".into()),
    };
    add(rows, id, n, x)
}

/// The row that counts the amount `n`, `times` over, over objects (CR 122.6, 614.1c, 614.12): how many
/// of one set or of two together, the greatest power among them (CR 208.1), their total toughness or
/// mana value, their counters of a kind (CR 122.1) or the different values of a property they have
/// (CR 205.3m). `None` for an amount that reads no objects. `granted` for the amount of a grant, whose
/// source is on the battlefield.
fn over_objects(
    n: &Value,
    times: u8,
    granted: bool,
    st: &Subtypes,
) -> Option<Result<Cond, Refusal>> {
    use gx_ir::arith::Expr;
    let of = |sets: &[&ObjSet], mode, arg: u8| {
        let mode = counts::times(mode, times).ok_or("engine:enter counter factor")?;
        let c = count_row(sets, st, mode, granted)?;
        let value = arg.into();
        Ok(Cond { value, ..c })
    };
    let x = match n {
        Value::Count(set) => return Some(of(&[&**set], counts::COUNT, 0)),
        Value::Expr(x) => &**x,
        _ => return None,
    };
    if let Some((mode, set)) = over_set(n) {
        return Some(of(&[set], mode, 0));
    }
    match x {
        // "For each other Zombie you control and each Zombie card in your graveyard".
        Expr::Add(Value::Count(a), Value::Count(b)) => Some(of(&[&**a, &**b], counts::COUNT, 0)),
        Expr::CountersIn(Some(k), set) => {
            Some(counter_id(*k, st).and_then(|k| of(&[set], counts::COUNTERS, k)))
        }
        // The kinds of counters and the names of open doors are not what a characteristic says.
        Expr::Distinct(
            _,
            DistinctProp::CounterKinds | DistinctProp::DoorNames | DistinctProp::CardTypeSets,
        ) => None,
        Expr::Distinct(set, p) => {
            let code = crate::routine::arith::distinct_code(*p);
            Some(of(&[set], counts::DISTINCT, code))
        }
        _ => None,
    }
}

/// One counted set's IR filter, zone included: a graveyard its controller
/// owns (only when `mode` counts objects) or a battlefield set, with the
/// source's own exclusion dropped there (CR 614.12: it is not on the
/// battlefield as it enters), but for the source of a grant (`granted`).
fn counted_part(set: &ObjSet, mode: u8, granted: bool) -> Result<Filter, Refusal> {
    let battlefield = match set {
        ObjSet::Zone {
            zone: Zone::Graveyard | Zone::Hand,
            players:
                None
                | Some(
                    PlayerSet::All
                    | PlayerSet::One(PlayerRef::You)
                    | PlayerSet::Opponents(PlayerRef::You),
                ),
            ..
        } if matches!(
            counts::parts(mode).0,
            counts::COUNT | counts::SUM_MANA_VALUE
        ) =>
        {
            false
        }
        ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            ..
        } => true,
        _ => return Err("engine:enter counted set".into()),
    };
    let (f, excluded) = set_filter(set)?;
    let source_only = excluded.iter().all(|o| *o == ObjRef::Source) && battlefield;
    if !excluded.is_empty() && !source_only {
        return Err("engine:enter counted filter".into());
    }
    if granted && source_only && !excluded.is_empty() {
        let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
        return Ok(Filter::AllOf(vec![f, other]));
    }
    Ok(f)
}

/// Counter pair 0 of `rows`, or pair 1 when that is taken, is as many counters of `id` as `c` counts
/// ([`over_objects`]).
fn counted(rows: &mut Rows, id: u8, c: Cond) -> Result<(), Refusal> {
    if rows.tapped_if.is_some() {
        return Err("engine:enter counted twice".into());
    }
    if rows.counted.is_some() || rows.counters[0].0 != 0 {
        return second_count(rows, id, c);
    }
    rows.counters[0] = (id, 0, false);
    rows.counted = Some(c);
    Ok(())
}

/// Counter pair 1 of `rows` is as many counters of `id` as `c` counts (CR 122.6): an object that both counts of an
/// entry find is counted by each.
fn second_count(rows: &mut Rows, id: u8, c: Cond) -> Result<(), Refusal> {
    if rows.counters[1].0 != 0 || rows.devours.is_some() || rows.tapped_if.is_some() {
        return Err("engine:enter counted twice".into());
    }
    rows.counters[1] = (id, 0, false);
    rows.counted_too = Some(c);
    Ok(())
}

/// The row that counts the objects of `sets` ([`over_objects`]). The zones of two differ, so they are
/// one filter of two arms, each naming its zone, and no object passes both.
fn count_row(sets: &[&ObjSet], st: &Subtypes, mode: u8, granted: bool) -> Result<Cond, Refusal> {
    let mut arms = Vec::new();
    for set in sets {
        arms.push(counted_part(set, mode, granted)?);
    }
    // Wrong on purpose under a toggle (CR 122.6): one arm of the sum is dropped.
    if crate::toggle::on("enter-sum-first-arm") {
        arms.truncate(1);
    } else if crate::toggle::on("enter-sum-second-arm") && arms.len() == 2 {
        arms.remove(0);
    }
    let f = if arms.len() == 1 {
        arms.remove(0)
    } else {
        Filter::AnyOf(arms)
    };
    // CR 607.2d: what this entry chooses is known as it counts.
    let fills = if granted {
        0
    } else {
        crate::filter::fills::CHOICE | crate::filter::fills::ENTRY_COND
    };
    let filter = crate::filter::compile_with(&f, Site::Other, st, fills)?;
    if filter.reads_attached() {
        return Err("engine:enter counted filter".into());
    }
    Ok(Cond {
        kind: cond::COUNT,
        filter,
        cmp: mode,
        ..Cond::NONE
    })
}

/// Counter pair 0 of `rows` reads a fact of the entering permanent's spell:
/// mana spent (`counted::MANA_SPENT`, CR 601.2h, 614.1c, 702.44a, `arg` the
/// query byte), times kicked (`counted::KICKS`, CR 702.33d) and the others of
/// [`spell_fact`].
fn counted_mode(rows: &mut Rows, id: u8, mode: u8, arg: u16) -> Result<(), Refusal> {
    if rows.counted.is_some() || rows.counters[0].0 != 0 || rows.tapped_if.is_some() {
        return Err("engine:enter counted twice".into());
    }
    rows.counters[0] = (id, 0, false);
    rows.counted = Some(Cond {
        kind: cond::COUNT,
        filter: gx_prog::filter::Filter::ANY,
        cmp: mode,
        value: arg as i16,
    });
    Ok(())
}

fn counter_id(k: Counter, st: &Subtypes) -> Result<u8, Refusal> {
    crate::routine::counter::of(k, st)
}

/// What a grant's filter names: the entering object's card types, its subtype,
/// and whether that subtype is the granter's chosen creature type (CR 607.2,
/// 205.3m) rather than a printed one.
struct Who {
    types_any: u16,
    subtype: u16,
    chosen: bool,
    /// "That aren't tokens": a card entering only (CR 111.1).
    nontoken: bool,
    /// "Other than this": the granter itself, which is never entering as the
    /// grant is read (CR 614.12), so it adds no test.
    other: bool,
}

/// Collects atoms of an entry-grant filter (`AllOf` of at most one `Type`,
/// at most one `Subtype` or `ChosenType`, and `Controller(You)`, plus optional
/// `Permanent` when `allow_permanent`).
fn collect_grant_atoms(
    items: &[Filter],
    allow_permanent: bool,
    st: &Subtypes,
    who: &mut Who,
    you: &mut bool,
) -> Result<(), Refusal> {
    for atom in items {
        match atom {
            Filter::AllOf(inner) => {
                collect_grant_atoms(inner, allow_permanent, st, who, you)?;
            }
            Filter::Permanent if allow_permanent => {}
            Filter::Type(t) => {
                if who.types_any != 0 {
                    return Err("engine:entry grant".into());
                }
                who.types_any = 1u16 << type_bit(*t);
            }
            Filter::Subtype(s) => {
                if who.subtype != 0 || who.chosen {
                    return Err("engine:entry grant".into());
                }
                who.subtype = st.id(s)?;
            }
            // "Other creatures of the chosen type" (CR 614.1c): the grant
            // names no subtype, so the engine reads the granter's mark
            // (`gx_prog::enter::grant_flags::CHOSEN_TYPE`, CR 607.2).
            Filter::ChosenType => {
                if who.subtype != 0 || who.chosen {
                    return Err("engine:entry grant".into());
                }
                who.chosen = true;
            }
            Filter::Controller(Relation::You) => *you = true,
            Filter::Not(n) if matches!(**n, Filter::Token) => who.nontoken = true,
            Filter::Not(n) if matches!(**n, Filter::SameObject(ObjRef::Source)) => {
                who.other = true;
            }
            // A grant's program record carries a creature type, never the
            // granter's chosen colour: refused until it can.
            Filter::ChosenColour => {
                return Err("engine:entry grant chosen".into());
            }
            _ => return Err("engine:entry grant".into()),
        }
    }
    Ok(())
}

/// Extracts the [`Who`] of a grant's `AllOf` filter.
fn grant_filter(f: &Filter, allow_permanent: bool, st: &Subtypes) -> Result<Who, Refusal> {
    let Filter::AllOf(items) = f else {
        return Err("engine:entry grant".into());
    };
    let mut who = Who {
        types_any: 0,
        subtype: 0,
        chosen: false,
        nontoken: false,
        other: false,
    };
    let mut you = false;
    collect_grant_atoms(items, allow_permanent, st, &mut who, &mut you)?;
    if !you {
        return Err("engine:entry grant".into());
    }
    Ok(who)
}

/// The [`grant_flags`] bit of a granted "as it enters" choice (riot, unleash,
/// read ahead), `None` for any other change.
fn choice_flag(c: &gx_ir::change::Change) -> Option<u8> {
    use gx_ir::ability::Ability;
    use gx_ir::change::Change;
    use gx_ir::keyword::Keyword;
    let Change::GrantAbility(a) = c else {
        return None;
    };
    match &**a {
        Ability::Enter(e)
            if **e
                == Entry {
                    choose: e.choose,
                    ..Entry::default()
                } =>
        {
            match e.choose {
                Some(Choose::Riot) => Some(grant_flags::RIOT),
                Some(Choose::Unleash) => Some(grant_flags::UNLEASH),
                _ => None,
            }
        }
        Ability::Keyword(Keyword::ReadAhead) => Some(grant_flags::READ_AHEAD),
        _ => None,
    }
}

/// The counters that the one ability `s` gives puts on what it is given to as that enters (bloodthirst, CR
/// 702.54a); `None` for any other static.
fn given_counters(s: &gx_ir::statics::StaticAbility) -> Option<(Counter, Value)> {
    let [gx_ir::change::Change::GrantAbility(a)] = s.changes.as_slice() else {
        return None;
    };
    let gx_ir::ability::Ability::Enter(e) = &**a else {
        return None;
    };
    let [(k, n)] = e.counters.as_slice() else {
        return None;
    };
    let alone = Entry {
        counters: e.counters.clone(),
        ..Entry::default()
    };
    (**e == alone).then(|| (*k, n.clone()))
}

/// A static giving the objects its controller puts onto the battlefield an
/// "as it enters" choice (CR 113.10, 614.1c): riot, unleash or read ahead, as
/// one entry grant of the granter's face. `None` when `s` is no such static.
pub fn choice_grant(
    s: &gx_ir::statics::StaticAbility,
    st: &Subtypes,
    (rows, combat): (&mut Rows, &mut Vec<gx_prog::combat::Check>),
    filters: &mut Vec<gx_prog::filter::Filter>,
) -> Option<Result<(), Refusal>> {
    let gx_ir::statics::Scope::Objects(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }) = &s.scope
    else {
        return None;
    };
    if let (Some((counter, amount)), None) = (given_counters(s), &s.cond) {
        let g = gx_ir::enter::Grant {
            who: filter.clone(),
            counter,
            amount,
        };
        let g = compile_grant(&g, st, filters, &mut rows.watches);
        return Some(g.and_then(|g| rows.grant(g)));
    }
    let flags: Vec<u8> = s.changes.iter().map_while(choice_flag).collect();
    if flags.is_empty() || flags.len() != s.changes.len() {
        return None;
    }
    Some((|| {
        if s.cond.is_some() {
            return Err("engine:entry grant".into());
        }
        let who = grant_filter(filter, true, st)?;
        if who.chosen {
            return Err("engine:entry grant".into());
        }
        for f in flags {
            // Wrong compile (CR 113.10, 614.1c): the grant is dropped.
            if crate::toggle::on("granted-choice-dropped") {
                continue;
            }
            if rows.grants.len() >= MAX_GRANTS {
                return Err("engine:entry grants".into());
            }
            // Riot and unleash add the +1/+1 counter their answer may drop; read
            // ahead adds none (the Saga's lore counter is raised).
            let (counter, n) = if f == grant_flags::READ_AHEAD {
                (0, 1)
            } else {
                (counter_id(Counter::PlusOne, st)?, 1)
            };
            // Wrong compile (CR 702.98a): the bar on blocking is dropped.
            if f == grant_flags::UNLEASH && !crate::toggle::on("granted-unleash-bar-dropped") {
                combat.push(crate::combat::unleash_bar(filter, st)?);
            }
            rows.grants.push(Grant {
                types_any: who.types_any,
                subtype: who.subtype,
                counter,
                n,
                per_types: 0,
                per_subtype: 0,
                flags: f | if who.nontoken {
                    grant_flags::NONTOKEN
                } else {
                    0
                },
                ..Grant::NONE
            });
        }
        Ok(())
    })())
}

/// Counter pair 1 of `rows` is `n` counters of `id` added only when `c`
/// holds as it enters ("if it was kicked, it enters with two +1/+1
/// counters", CR 702.33d, 608.2c, 614.1c, 614.12). The test is the
/// intervening "if" fold ([`tests`]) and must be one test. Two conditional
/// amounts of one kind and test add up; another test, kind or a taken pair 1
/// refuses `engine:enter counters`, an amount other than a constant
/// `engine:enter counter amount`.
fn gated(rows: &mut Rows, id: u8, c: &C, n: &Value, st: &Subtypes) -> Result<(), Refusal> {
    let [k, rest] = tests(c, st)?;
    if rest != Cond::NONE {
        return refuse("Any");
    }
    // CR 702.33d, 608.2c: "if it was kicked, a counter for each ...".
    if let Value::Count(set) = n {
        if rows.pair1_if.is_some() {
            return Err("engine:enter counters".into());
        }
        second_count(rows, id, count_row(&[&**set], st, counts::COUNT, false)?)?;
        rows.pair1_if = Some(k);
        return Ok(());
    }
    // The number recorded of the object its cost took is X of the spell (`layout::paid::mark_entry`).
    if of_paid(n) && rows.pair1_if.is_none() && rows.counters[1].0 == 0 {
        rows.counters[1] = (id, 0, true);
        rows.pair1_if = Some(k);
        return Ok(());
    }
    let n = match n {
        Value::Fixed(n) => u8::try_from(*n).ok().filter(|&n| n > 0),
        _ => None,
    }
    .ok_or("engine:enter counter amount")?;
    let p = &mut rows.counters[1];
    match rows.pair1_if {
        Some(x) if x == k && p.0 == id && !p.2 && rows.counted_too.is_none() => {
            p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        }
        None if p.0 == 0 => {
            *p = (id, n, false);
            rows.pair1_if = Some(k);
        }
        // Another kind under the same test.
        Some(x) if x == k && rows.counters[0].0 == 0 && rows.counted.is_none() => {
            rows.counters[0] = (id, n, false);
            rows.pair0_if = true;
        }
        // "If it was kicked with its B kicker, ...": a test of its own (CR 702.33d).
        Some(_) if rows.counters[0].0 == 0 && rows.counted.is_none() && !rows.pair0_if => {
            rows.counters[0] = (id, n, false);
            rows.pair0_if = true;
            rows.pair0_test = Some(k);
        }
        _ => return Err("engine:enter counters".into()),
    }
    Ok(())
}

/// Whether `n` is the mana value of the object a cost of the spell took (CR 608.2h).
pub(crate) fn of_paid(n: &Value) -> bool {
    use gx_ir::filter::{ObjRef, Prop};
    matches!(n, Value::Expr(e) if matches!(**e, gx_ir::arith::Expr::Of(Prop::ManaValue, ObjRef::Paid(_))))
}

/// Adds `n` (or X) counters of `id` to the first pair of that id and form,
/// else to the first empty pair; a conditional pair 1 ([`gated`]) is never
/// one of them.
fn add(rows: &mut Rows, id: u8, n: u8, x: bool) -> Result<(), Refusal> {
    // A counted pair 0 takes no fixed amount (`Rows::counted`).
    let skip = usize::from(rows.counted.is_some());
    if rows.pair0_if {
        return Err("engine:enter counters".into());
    }
    let own = rows.pair1_if.is_some() || rows.counted_too.is_some();
    let take = if own { 1 } else { 2 };
    if let Some(p) = rows
        .counters
        .iter_mut()
        .take(take)
        .skip(skip)
        .find(|p| !x && !p.2 && p.0 == id)
    {
        p.1 = p.1.checked_add(n).ok_or("engine:enter counter amount")?;
        return Ok(());
    }
    let free = rows
        .counters
        .iter_mut()
        .take(take)
        .skip(skip)
        .find(|p| p.0 == 0)
        .ok_or("engine:enter counters")?;
    *free = (id, n, x);
    Ok(())
}

/// The choice of counters `c` (CR 614.1c, 614.12a): one of two or three kinds, or all but one of three.
fn counter_choice(
    c: &gx_ir::enter::CounterChoice,
    st: &Subtypes,
    rows: &mut Rows,
) -> Result<gx_prog::enter::Either, Refusal> {
    let refuse = || -> Refusal { "engine:enter counter choice".into() };
    let mut kinds = [0; 3];
    for (i, k) in c.kinds.iter().enumerate() {
        let id = counter_id(*k, st)?;
        if kinds.contains(&id) {
            return Err(refuse());
        }
        *kinds.get_mut(i).ok_or_else(refuse)? = id;
    }
    let all_but = match (usize::from(c.take), c.kinds.len()) {
        (1, 2 | 3) => false,
        (2, 3) => true,
        _ => return Err(refuse()),
    };
    let when = match &c.when {
        None => Cond::NONE,
        Some(c) => match tests(c, st)? {
            [k, rest] if rest == Cond::NONE => k,
            _ => return Err(refuse()),
        },
    };
    // Scoped wrong compile (CR 614.1c): the counters come whether or not it escaped.
    let gated = when != Cond::NONE && !crate::toggle::on("enter-counter-choice-always");
    // The test is that of a second pair of counters too, so they share it or there is no such pair.
    if gated {
        match rows.pair1_if {
            Some(x) if x == when => {}
            None if rows.counters[1].0 == 0 => rows.pair1_if = Some(when),
            _ => return Err(refuse()),
        }
    }
    Ok(gx_prog::enter::Either {
        kinds,
        all_but,
        gated,
    })
}

/// The refusal for a condition `kind` an entry cannot test.
fn refuse<T>(kind: &str) -> Result<T, Refusal> {
    Err(format!("engine:enter condition {kind}"))
}

/// `c` as the tests an entry takes together (every one holds): the intervening
/// "if" fold for each ([`trigger_cond`]). "Unless you control A or B" is
/// `Not` of an `Any`, which holds exactly when no part does: one test per
/// part, each `Not` of the part. A filter's clauses are tried in order and
/// the first whose signature fits picks the atoms (`gx_prog::filter::test`),
/// so one filter cannot or together two subtype atoms of one signature ("an Island or
/// a Plains"): hence a test per part, two at most.
fn tests(c: &C, st: &Subtypes) -> Result<[Cond; 2], Refusal> {
    let one = |c: &C| {
        let b = Body {
            targets: Vec::new(),
            effects: vec![Effect::Intervening(c.clone())],
            ..Default::default()
        };
        trigger_cond(&b, st)
            .and_then(|row| {
                // A compound row keeps its members beside the row, which an
                // enter test has no place for (CR 603.4).
                match row.kind {
                    cond::ANY_OF => Err("engine:intervening if Any".to_string()),
                    cond::ALL_OF => Err("engine:intervening if All".to_string()),
                    // An entry lists no watches: the row's id would stay local to it.
                    cond::TURN_HISTORY
                        if row
                            .tally_id()
                            .is_some_and(|id| id & 0xFF >= gx_prog::spell::tally::WATCH_FROM) =>
                    {
                        Err("engine:intervening if watched filter".to_string())
                    }
                    _ => Ok(row),
                }
            })
            .map_err(|r| match r.strip_prefix("engine:intervening if ") {
                Some(kind) => format!("engine:enter condition {kind}"),
                None => r,
            })
    };
    if let C::Not(x) = c
        && let C::Any(v) = &**x
        && v.len() > 1
    {
        let [a, b] = v.as_slice() else {
            return refuse("Any");
        };
        let not = |x: &C| one(&C::Not(Box::new(x.clone())));
        return Ok([not(a)?, not(b)?]);
    }
    Ok([one(c)?, Cond::NONE])
}
