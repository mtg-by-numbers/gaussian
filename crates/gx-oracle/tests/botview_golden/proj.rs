//! Projection helper types for `botview_golden`.

use std::fmt::Write as _;

use gx_oracle::canon::{BattlefieldEntry, Projection, SeatProjection};

pub struct OwnedSeatProj {
    pub life: i32,
    pub lost: u8,
    pub poison: u8,
    pub hand_count: u16,
    pub library_count: u16,
    pub commander_tax: u8,
    pub commander_damage: Vec<u16>,
}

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

pub fn bf(obj_ref: u16, controller: u8, tapped: u8, attached_to: u16) -> BattlefieldEntry {
    BattlefieldEntry {
        obj_ref,
        controller,
        tapped,
        damage: 0,
        plus_one: 0,
        minus_one: 0,
        loyalty: 0,
        attached_to,
    }
}
