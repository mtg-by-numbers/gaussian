//! Owned view builders and XB-1 JSON serializer for `heuristic_golden`.

use std::fmt::Write as _;

use gx_oracle::canon::{
    BattlefieldEntry, BotView, CardFacts, PermFacts, Pick, Projection, REF_NONE, SeatProjection,
    step, view_types,
};

#[derive(Clone)]
pub struct OwnedSeatProj {
    pub life: i32,
    pub lost: u8,
    pub poison: u8,
    pub hand_count: u16,
    pub library_count: u16,
    pub commander_tax: u8,
    pub commander_damage: Vec<u16>,
}

#[derive(Clone)]
pub struct OwnedProj {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub priority: u8,
    pub seats: Vec<OwnedSeatProj>,
    pub graveyard: Vec<u16>,
    pub exile: Vec<u16>,
    pub command: Vec<u16>,
    pub battlefield: Vec<BattlefieldEntry>,
    pub stack: Vec<u16>,
}

impl OwnedProj {
    pub fn seat_refs(&self) -> Vec<SeatProjection<'_>> {
        self.seats
            .iter()
            .map(|s| SeatProjection {
                life: s.life,
                lost: s.lost,
                poison: s.poison,
                hand_count: s.hand_count,
                library_count: s.library_count,
                commander_tax: s.commander_tax,
                commander_damage: &s.commander_damage,
            })
            .collect()
    }

    pub fn projection<'a>(&'a self, seats: &'a [SeatProjection<'a>]) -> Projection<'a> {
        Projection {
            turn: self.turn,
            step: self.step,
            active: self.active,
            priority: self.priority,
            seats,
            graveyard: &self.graveyard,
            exile: &self.exile,
            command: &self.command,
            battlefield: &self.battlefield,
            stack: &self.stack,
        }
    }

    pub fn to_json(&self) -> String {
        let mut s = format!(
            "{{\"turn\":{},\"step\":{},\"active\":{},\"priority\":{},\"seats\":[",
            self.turn, self.step, self.active, self.priority
        );
        for (i, seat) in self.seats.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let dmg = join_u16(&seat.commander_damage);
            let _ = write!(
                s,
                "{{\"life\":{},\"lost\":{},\"poison\":{},\"hand\":{},\"library\":{},\"commander_tax\":{},\"commander_damage\":[{}]}}",
                seat.life,
                seat.lost,
                seat.poison,
                seat.hand_count,
                seat.library_count,
                seat.commander_tax,
                dmg
            );
        }
        let _ = write!(
            s,
            "],\"graveyard\":[{}],\"exile\":[{}],\"command\":[{}],\"battlefield\":[",
            join_u16(&self.graveyard),
            join_u16(&self.exile),
            join_u16(&self.command),
        );
        for (i, b) in self.battlefield.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"ref\":{},\"controller\":{},\"tapped\":{},\"damage\":{},\"plus_one\":{},\"minus_one\":{},\"loyalty\":{},\"attached_to\":{}}}",
                b.obj_ref,
                b.controller,
                b.tapped,
                b.damage,
                b.plus_one,
                b.minus_one,
                b.loyalty,
                b.attached_to
            );
        }
        let _ = write!(s, "],\"stack\":[{}]}}", join_u16(&self.stack));
        s
    }
}

fn join_u16(xs: &[u16]) -> String {
    xs.iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone)]
pub struct OwnedView {
    pub proj: OwnedProj,
    pub seat: u8,
    pub mulligans: u8,
    pub hand: Vec<CardFacts>,
    pub castable: Vec<CardFacts>,
    pub perm: Vec<PermFacts>,
    pub declared: Vec<Pick>,
}

impl OwnedView {
    pub fn with_bot_view<R>(&self, f: impl FnOnce(&BotView<'_>) -> R) -> R {
        let seat_refs = self.proj.seat_refs();
        let v = BotView {
            projection: self.proj.projection(&seat_refs),
            seat: self.seat,
            mulligans: self.mulligans,
            hand: &self.hand,
            castable: &self.castable,
            perm: &self.perm,
            declared: &self.declared,
        };
        f(&v)
    }

    pub fn hash(&self) -> u64 {
        self.with_bot_view(|v| v.hash())
    }

    pub fn to_json(&self) -> String {
        let mut s = format!(
            "{{\"projection\":{},\"seat\":{},\"mulligans\":{},\"hand\":[",
            self.proj.to_json(),
            self.seat,
            self.mulligans
        );
        write_facts(&mut s, &self.hand);
        s.push_str("],\"castable\":[");
        write_facts(&mut s, &self.castable);
        s.push_str("],\"perm\":[");
        for (i, p) in self.perm.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"power\":{},\"toughness\":{},\"types\":{},\"keywords\":{},\"status\":{},\"combat\":{}}}",
                p.power, p.toughness, p.types, p.keywords, p.status, p.combat
            );
        }
        s.push_str("],\"declared\":[");
        for (i, p) in self.declared.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(s, "{{\"creature\":{},\"other\":{}}}", p.creature, p.other);
        }
        s.push_str("]}");
        s
    }

    pub fn add_row(&mut self, bf: BattlefieldEntry, perm: PermFacts) {
        self.proj.battlefield.push(bf);
        self.perm.push(perm);
    }

    pub fn add_cre(&mut self, obj_ref: u16, ctl: u8, power: i16, toughness: i16) {
        self.add_row(bf_row(obj_ref, ctl, 0, 0), cre_perm(power, toughness));
    }

    pub fn set_lives(&mut self, lives: &[i32]) {
        for (s, &life) in self.proj.seats.iter_mut().zip(lives.iter()) {
            s.life = life;
        }
    }
}

fn write_facts(s: &mut String, facts: &[CardFacts]) {
    for (i, c) in facts.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"ref\":{},\"mana_value\":{},\"types\":{}}}",
            c.card, c.mana_value, c.types
        );
    }
}

pub fn std_seat(life: i32, hand: u16, lib: u16, n_seats: usize) -> OwnedSeatProj {
    OwnedSeatProj {
        life,
        lost: 0,
        poison: 0,
        hand_count: hand,
        library_count: lib,
        commander_tax: 0,
        commander_damage: vec![0; n_seats],
    }
}

pub fn base_view() -> OwnedView {
    OwnedView {
        proj: OwnedProj {
            turn: 3,
            step: step::PRECOMBAT_MAIN,
            active: 0,
            priority: 0,
            seats: (0..4).map(|_| std_seat(40, 5, 90, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![],
            stack: vec![],
        },
        seat: 0,
        mulligans: 0,
        hand: vec![],
        castable: vec![],
        perm: vec![],
        declared: vec![],
    }
}

pub fn cf(card: u16, mana_value: u8, types: u8) -> CardFacts {
    CardFacts {
        card,
        mana_value,
        types,
    }
}

pub fn bf_row(obj_ref: u16, controller: u8, tapped: u8, damage: u16) -> BattlefieldEntry {
    BattlefieldEntry {
        obj_ref,
        controller,
        tapped,
        damage,
        plus_one: 0,
        minus_one: 0,
        loyalty: 0,
        attached_to: REF_NONE,
    }
}

pub fn cre_perm(power: i16, toughness: i16) -> PermFacts {
    PermFacts {
        power,
        toughness,
        types: view_types::CREATURE,
        keywords: 0,
        status: 0,
        combat: REF_NONE,
    }
}

pub fn pick(creature: u16, other: u16) -> Pick {
    Pick { creature, other }
}
