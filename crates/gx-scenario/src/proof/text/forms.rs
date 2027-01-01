//! Small typed forms an ability's text is read into.
//!
//! Design: [16-scenarios.md](../../../../../docs/hld/16-scenarios.md), "Proof templates".

use crate::proof::cost::Cost;
use crate::proof::world::Zone;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Who {
    You,
    Opponents,
    Others,
    All,
    Target(usize),
    ControllerOf(usize),
    OwnerOf(usize),
    Bound(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Num {
    Is(i64),
    X,
    Count(Box<Sel>),
    Of(String, Box<Sel>),
    Over(bool, String, Box<Sel>),
    Times(Vec<Num>),
    Plus(Vec<Num>),
    Distinct(String, Box<Sel>),
    Symbols(Vec<char>, Box<Sel>),
    On(Option<String>, Box<Sel>),
    Named(usize),
    Life(Who),
    Past(Past, bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sel {
    Target(usize),
    This,
    Host,
    Field(Filt),
    Yard(Who, Filt),
    Hand(Who, Filt),
    Deck(Who, Filt),
    Of(Note, u32),
    Nth(Box<Sel>, usize),
    Which(Box<Sel>, Filt),
    Less(Box<Sel>, Box<Sel>),
    Still(Box<Sel>, String),
    Union(Vec<Sel>),
    Top(Who, Box<Num>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Note {
    Chosen,
    Seen,
    Gone,
    Come,
    Made,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Many {
    Can(Num),
    UpTo(Num),
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Filt {
    Any,
    All(Vec<Filt>),
    Some(Vec<Filt>),
    Not(Box<Filt>),
    Type(String),
    Subtype(String),
    Supertype(String),
    Colour(char),
    Colourless,
    Keyword(String),
    Controlled(Who),
    Owned(Who),
    Same(Box<Sel>),
    Measure(String, String, Num),
    Tapped,
    Attacking,
    Blocking,
    Token,
    YardOf(Who),
    Counters(Option<String>, String, Num),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Draw(Who, Num),
    Gain(Who, Num),
    Lose(Who, Num),
    Mill(Who, Num),
    Damage(Sel, Aim, Num),
    Destroy(Sel),
    Counter(Sel),
    Move(Sel, Place),
    Tap(Sel, bool),
    Pump(Sel, Num, Num),
    Grant(Sel, String),
    Counters(Sel, String, Num),
    Tokens(Who, Num, Token),
    Discard(Who, Num),
    Edict(Who, Num, Filt),
    Sacrifice(Sel),
    Sort(bool, Num),
    If(Cond, Vec<Op>, Vec<Op>),
    May(Vec<Op>),
    Noted(u32, Vec<Op>),
    See(Sel),
    Choose(Who, Many, Sel),
    Search(Who, Many, Filt),
    Shuffle(Who, Option<Sel>),
    Order(Sel, bool, bool),
    Drop(Sel),
    Value(Num),
    Pay(Who, Cost, bool),
    Each(Who, usize, Vec<Op>),
    Control(Sel, Who),
    Become(Sel, Change),
    Take(Sel, Option<String>, Many),
    Give(Who, String, Num),
    Do(Act),
    Attach(Sel),
    Regenerate(Sel),
    Prevent(Aim, Option<Sel>, Option<Num>),
    ExileInstead(Sel),
    Later(Vec<Op>),
    Return(Sel),
    UntilEnd(Vec<Op>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Type(String),
    Subtypes(Vec<String>, bool),
    Colours(Vec<char>, bool),
    Size(Num, Num),
    Without(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Investigate(Num),
    Proliferate(Num),
    Fight(Sel, Sel),
    TapOrUntap(Sel),
    Explore(Sel),
    Amass(String, Num),
    Connive(Sel, Num),
    Monarch(Who),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cond {
    Compare(Num, String, Num),
    Is(Sel, Filt),
    Not(Box<Cond>),
    All(Vec<Cond>),
    Any(Vec<Cond>),
    YourTurn,
    Paid(u32),
    Kicked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Hand,
    Exile,
    Yard,
    Top,
    Bottom,
    Shuffled,
    Field(bool, bool),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Aim {
    Players(Who),
    Objects(Sel),
    Target(usize),
    Several(Vec<Aim>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub types: Vec<String>,
    pub subtypes: Vec<String>,
    pub supertypes: Vec<String>,
    pub colours: Vec<char>,
    pub size: Option<(i64, i64)>,
    pub keywords: Vec<String>,
    pub tapped: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    Permanent,
    YardCard,
    Spell,
    Player(Who),
    Any,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub kind: Kind,
    pub filter: Filt,
    pub min: i64,
    pub max: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modes {
    pub min: usize,
    pub more: bool,
    pub each: Vec<Text>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Past {
    Died(Box<Filt>),
    Gained(Who),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub targets: Vec<Target>,
    pub ops: Vec<Op>,
    pub when: Option<Cond>,
    pub unclaimed: Vec<&'static str>,
}

#[derive(Default)]
pub struct Scan {
    pub target_ref: bool,
    pub combat: bool,
    pub died: bool,
    pub gained: bool,
    pub one_sided: bool,
    pub nots: Vec<(Zone, Filt)>,
    pub count_fields: Vec<Filt>,
}

impl Scan {
    fn who(&mut self, w: &Who) {
        self.target_ref |= matches!(w, Who::Target(_) | Who::ControllerOf(_) | Who::OwnerOf(_));
    }

    fn collect_not(&mut self, zone: Zone, f: &Filt) {
        self.filt(f);
        let (mut parts, mut stack) = (Vec::new(), vec![f]);
        while let Some(x) = stack.pop() {
            match x {
                Filt::All(fs) => stack.extend(fs.iter().rev()),
                _ => parts.push(x),
            }
        }
        for (k, p) in parts.iter().enumerate() {
            let Filt::Not(inner) = p else { continue };
            let alts = match &**inner {
                Filt::Some(xs) => xs.as_slice(),
                x => std::slice::from_ref(x),
            };
            for alt in alts {
                let mut fs: Vec<Filt> = parts.iter().map(|&x| x.clone()).collect();
                fs[k] = alt.clone();
                self.nots.push((zone, Filt::All(fs)));
            }
        }
    }

    fn num(&mut self, n: &Num) {
        match n {
            Num::Count(s) => {
                if let Sel::Field(f) = &**s {
                    self.count_fields.push(f.clone());
                }
                self.sel(s);
            }
            Num::Of(_, s)
            | Num::Over(_, _, s)
            | Num::Distinct(_, s)
            | Num::Symbols(_, s)
            | Num::On(_, s) => self.sel(s),
            Num::Times(ns) | Num::Plus(ns) => ns.iter().for_each(|x| self.num(x)),
            Num::Life(w) => self.who(w),
            Num::Past(Past::Died(f), _) => (self.died = true, self.filt(f)).0,
            Num::Past(Past::Gained(w), _) => (self.gained = true, self.who(w)).0,
            _ => {}
        }
    }

    fn many(&mut self, m: &Many) {
        if let Many::Can(n) | Many::UpTo(n) = m {
            self.num(n);
        }
    }

    fn sel(&mut self, s: &Sel) {
        match s {
            Sel::Target(_) => self.target_ref = true,
            Sel::Field(f) => self.collect_not(Zone::Field, f),
            Sel::Yard(w, f) => (self.who(w), self.collect_not(Zone::Yard, f)).0,
            Sel::Hand(w, f) => (self.who(w), self.collect_not(Zone::Hand, f)).0,
            Sel::Deck(w, f) => (self.who(w), self.filt(f)).0,
            Sel::Nth(s, _) | Sel::Still(s, _) => self.sel(s),
            Sel::Which(s, f) => {
                self.sel(s);
                let z = s
                    .zone()
                    .filter(|&z| z != Zone::Library)
                    .unwrap_or(Zone::Gone);
                self.collect_not(z, f);
            }
            Sel::Less(a, b) => (self.sel(a), self.sel(b)).0,
            Sel::Union(xs) => xs.iter().for_each(|x| self.sel(x)),
            Sel::Top(w, n) => (self.who(w), self.num(n)).0,
            _ => {}
        }
    }

    fn filt(&mut self, f: &Filt) {
        match f {
            Filt::All(fs) | Filt::Some(fs) => fs.iter().for_each(|x| self.filt(x)),
            Filt::Not(f) => self.filt(f),
            Filt::Controlled(w) | Filt::Owned(w) | Filt::YardOf(w) => self.who(w),
            Filt::Same(s) => self.sel(s),
            Filt::Measure(_, _, n) | Filt::Counters(_, _, n) => self.num(n),
            Filt::Attacking | Filt::Blocking => self.combat = true,
            _ => {}
        }
    }

    fn cond(&mut self, c: &Cond) {
        let keep = self.count_fields.len();
        match c {
            Cond::Compare(a, _, b) => (self.num(a), self.num(b)).0,
            Cond::Is(s, f) => (self.sel(s), self.filt(f)).0,
            Cond::Not(c) => self.cond(c),
            Cond::All(cs) | Cond::Any(cs) => cs.iter().for_each(|x| self.cond(x)),
            _ => {}
        }
        self.count_fields.truncate(keep);
    }

    fn aim(&mut self, a: &Aim) {
        match a {
            Aim::Players(w) => self.who(w),
            Aim::Objects(s) => self.sel(s),
            Aim::Target(_) => self.target_ref = true,
            Aim::Several(xs) => xs.iter().for_each(|x| self.aim(x)),
        }
    }

    fn op(&mut self, o: &Op) {
        match o {
            Op::Draw(w, n)
            | Op::Gain(w, n)
            | Op::Lose(w, n)
            | Op::Mill(w, n)
            | Op::Tokens(w, n, _)
            | Op::Discard(w, n)
            | Op::Give(w, _, n) => (self.who(w), self.num(n)).0,
            Op::Edict(w, n, f) => (self.who(w), self.num(n), self.collect_not(Zone::Field, f)).0,
            Op::Damage(s, a, n) => (self.sel(s), self.aim(a), self.num(n)).0,
            Op::Destroy(s)
            | Op::Counter(s)
            | Op::Move(s, _)
            | Op::Tap(s, _)
            | Op::Grant(s, _)
            | Op::Sacrifice(s)
            | Op::See(s)
            | Op::Order(s, ..)
            | Op::Drop(s)
            | Op::Attach(s)
            | Op::Regenerate(s)
            | Op::ExileInstead(s)
            | Op::Return(s) => self.sel(s),
            Op::Pump(s, a, b) | Op::Become(s, Change::Size(a, b)) => {
                (self.sel(s), self.num(a), self.num(b)).0
            }
            Op::Become(s, _) => self.sel(s),
            Op::Counters(s, _, n) => (self.sel(s), self.num(n)).0,
            Op::Sort(_, n) | Op::Value(n) => self.num(n),
            Op::If(c, a, b) => {
                self.one_sided |= !matches!(c, Cond::Kicked | Cond::Paid(_));
                self.cond(c);
                a.iter().chain(b).for_each(|x| self.op(x));
            }
            Op::May(xs) => (self.one_sided = true, xs.iter().for_each(|x| self.op(x))).0,
            Op::Noted(_, xs) | Op::UntilEnd(xs) | Op::Later(xs) => {
                xs.iter().for_each(|x| self.op(x))
            }
            Op::Each(w, _, xs) => (self.who(w), xs.iter().for_each(|x| self.op(x))).0,
            Op::Choose(w, m, s) => (self.who(w), self.many(m), self.sel(s)).0,
            Op::Search(w, m, f) => (self.who(w), self.many(m), self.filt(f)).0,
            Op::Shuffle(w, s) => (self.who(w), s.iter().for_each(|x| self.sel(x))).0,
            Op::Pay(w, ..) => self.who(w),
            Op::Control(s, w) => (self.sel(s), self.who(w)).0,
            Op::Take(s, _, m) => (self.sel(s), self.many(m)).0,
            Op::Prevent(a, s, n) => {
                self.aim(a);
                s.iter().for_each(|x| self.sel(x));
                n.iter().for_each(|x| self.num(x));
            }
            Op::Do(Act::Investigate(n) | Act::Proliferate(n) | Act::Amass(_, n)) => self.num(n),
            Op::Do(Act::TapOrUntap(s) | Act::Explore(s)) => self.sel(s),
            Op::Do(Act::Monarch(w)) => self.who(w),
            Op::Do(Act::Fight(a, b)) => (self.sel(a), self.sel(b)).0,
            Op::Do(Act::Connive(s, n)) => (self.sel(s), self.num(n)).0,
        }
    }
}

impl Text {
    pub fn scan(&self) -> Scan {
        let mut s = Scan::default();
        for t in &self.targets {
            match &t.kind {
                Kind::Player(w) => (s.who(w), s.filt(&t.filter)).0,
                Kind::YardCard => s.collect_not(Zone::Yard, &t.filter),
                Kind::Spell => s.collect_not(Zone::Stack, &t.filter),
                Kind::Permanent | Kind::Any => s.collect_not(Zone::Field, &t.filter),
            }
        }
        if let Some(c) = &self.when {
            s.one_sided |= *c != Cond::Kicked;
            s.cond(c);
        }
        self.ops.iter().for_each(|o| s.op(o));
        s
    }

    pub fn shifted(&self, by: usize) -> Option<Text> {
        (by == 0 || self.targets.is_empty() && !self.scan().target_ref).then(|| self.clone())
    }
}

impl Sel {
    fn zone(&self) -> Option<Zone> {
        match self {
            Sel::This | Sel::Host | Sel::Field(_) => Some(Zone::Field),
            Sel::Yard(..) => Some(Zone::Yard),
            Sel::Hand(..) => Some(Zone::Hand),
            Sel::Deck(..) | Sel::Top(..) => Some(Zone::Library),
            Sel::Nth(s, _) | Sel::Which(s, _) | Sel::Less(s, _) => s.zone(),
            Sel::Still(_, z) => match z.as_str() {
                "Battlefield" => Some(Zone::Field),
                "Graveyard" => Some(Zone::Yard),
                "Hand" => Some(Zone::Hand),
                "Exile" => Some(Zone::Exile),
                "Stack" => Some(Zone::Stack),
                "Library" => Some(Zone::Library),
                _ => None,
            },
            Sel::Union(xs) => {
                let z = xs.first()?.zone()?;
                xs.iter().all(|x| x.zone() == Some(z)).then_some(z)
            }
            Sel::Target(_) | Sel::Of(..) => None,
        }
    }
}

impl Filt {
    /// Whether a number of the test is the announced X (CR 601.2b).
    pub(in crate::proof) fn reads_x(&self) -> bool {
        match self {
            Filt::All(v) | Filt::Some(v) => v.iter().any(Filt::reads_x),
            Filt::Not(f) => f.reads_x(),
            Filt::Measure(_, _, n) | Filt::Counters(_, _, n) => *n == Num::X,
            _ => false,
        }
    }

    pub fn has(&self, p: &impl Fn(&Filt) -> bool) -> bool {
        p(self) || matches!(self, Filt::All(all) if all.iter().any(|x| x.has(p)))
    }
}
