//! Golden vector cases for `projection.tsv`.

use std::fmt::Write as _;

use gx_oracle::canon::{
    BattlefieldEntry, MAX_SEATS, Projection, REF_NONE, SeatProjection, created_ref, dealt_ref,
    seat_ref, step,
};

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

    pub fn encode(&self) -> (Vec<u8>, u64) {
        let seat_refs = self.seat_refs();
        let p = self.projection(&seat_refs);
        let mut buf = vec![0u8; p.byte_len()];
        let n = p.bytes(&mut buf);
        assert_eq!(n, buf.len());
        (buf, p.hash())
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

fn first_six_projections() -> Vec<OwnedProj> {
    vec![
        OwnedProj {
            turn: 0,
            step: step::UNTAP,
            active: 0,
            priority: 0,
            seats: vec![],
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![],
            stack: vec![],
        },
        OwnedProj {
            turn: 1,
            step: step::PRECOMBAT_MAIN,
            active: 0,
            priority: 0,
            seats: (0..4).map(|_| std_seat(40, 7, 92, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![
                dealt_ref(0, 0),
                dealt_ref(1, 0),
                dealt_ref(2, 0),
                dealt_ref(3, 0),
            ],
            battlefield: vec![],
            stack: vec![],
        },
        OwnedProj {
            turn: 7,
            step: step::UPKEEP,
            active: 2,
            priority: 2,
            seats: vec![
                OwnedSeatProj {
                    life: 31,
                    lost: 0,
                    poison: 2,
                    hand_count: 4,
                    library_count: 80,
                    commander_tax: 2,
                    commander_damage: vec![0, 5, 11, 0],
                },
                OwnedSeatProj {
                    life: -3,
                    lost: 1,
                    poison: 0,
                    hand_count: 0,
                    library_count: 0,
                    commander_tax: 1,
                    commander_damage: vec![21, 0, 0, 0],
                },
                OwnedSeatProj {
                    life: 40,
                    lost: 0,
                    poison: 9,
                    hand_count: 6,
                    library_count: 84,
                    commander_tax: 0,
                    commander_damage: vec![0, 0, 0, 4],
                },
                OwnedSeatProj {
                    life: 12,
                    lost: 0,
                    poison: 0,
                    hand_count: 3,
                    library_count: 79,
                    commander_tax: 3,
                    commander_damage: vec![7, 0, 8, 0],
                },
            ],
            graveyard: vec![dealt_ref(0, 5), dealt_ref(1, 2)],
            exile: vec![dealt_ref(2, 9)],
            command: vec![dealt_ref(0, 0), dealt_ref(3, 0)],
            battlefield: vec![],
            stack: vec![],
        },
        OwnedProj {
            turn: 4,
            step: step::POSTCOMBAT_MAIN,
            active: 1,
            priority: 3,
            seats: (0..4).map(|_| std_seat(36, 5, 86, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![
                BattlefieldEntry {
                    obj_ref: dealt_ref(0, 3),
                    controller: 0,
                    tapped: 1,
                    damage: 2,
                    plus_one: 3,
                    minus_one: 1,
                    loyalty: 0,
                    attached_to: REF_NONE,
                },
                BattlefieldEntry {
                    obj_ref: dealt_ref(1, 4),
                    controller: 1,
                    tapped: 0,
                    damage: 0,
                    plus_one: 0,
                    minus_one: 0,
                    loyalty: 5,
                    attached_to: REF_NONE,
                },
                BattlefieldEntry {
                    obj_ref: dealt_ref(1, 6),
                    controller: 1,
                    tapped: 0,
                    damage: 0,
                    plus_one: 0,
                    minus_one: 0,
                    loyalty: 0,
                    attached_to: dealt_ref(0, 3),
                },
            ],
            stack: vec![],
        },
        OwnedProj {
            turn: 3,
            step: step::BEGIN_COMBAT,
            active: 0,
            priority: 2,
            seats: (0..4).map(|_| std_seat(40, 6, 88, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![],
            stack: vec![dealt_ref(3, 7), dealt_ref(0, 2), dealt_ref(2, 4)],
        },
        OwnedProj {
            turn: 9,
            step: step::END,
            active: 3,
            priority: 0,
            seats: (0..4).map(|_| std_seat(20, 2, 70, 4)).collect(),
            graveyard: vec![dealt_ref(0, 1), dealt_ref(1, 8), dealt_ref(3, 4)],
            exile: vec![dealt_ref(0, 9), dealt_ref(2, 3), created_ref(4)],
            command: vec![dealt_ref(0, 0), dealt_ref(2, 0)],
            battlefield: vec![],
            stack: vec![],
        },
    ]
}

fn last_six_projections() -> Vec<OwnedProj> {
    vec![
        OwnedProj {
            turn: 5,
            step: step::DECLARE_ATTACKERS,
            active: 2,
            priority: 2,
            seats: (0..4).map(|_| std_seat(34, 4, 83, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![
                bf(dealt_ref(2, 2), 2, 1, REF_NONE),
                bf(dealt_ref(2, 5), 2, 1, REF_NONE),
            ],
            stack: vec![],
        },
        OwnedProj {
            turn: 2,
            step: step::DRAW,
            active: 1,
            priority: 1,
            seats: vec![std_seat(20, 7, 52, 2), std_seat(18, 6, 51, 2)],
            graveyard: vec![dealt_ref(0, 4)],
            exile: vec![],
            command: vec![],
            battlefield: vec![
                bf(dealt_ref(0, 1), 0, 0, REF_NONE),
                bf(dealt_ref(1, 2), 1, 1, REF_NONE),
            ],
            stack: vec![],
        },
        OwnedProj {
            turn: 1,
            step: step::PRECOMBAT_MAIN,
            active: 7,
            priority: 0,
            seats: (0..MAX_SEATS)
                .map(|_| std_seat(40, 7, 92, MAX_SEATS))
                .collect(),
            graveyard: vec![],
            exile: vec![],
            command: (0..MAX_SEATS as u8).map(|s| dealt_ref(s, 0)).collect(),
            battlefield: vec![],
            stack: vec![],
        },
        OwnedProj {
            turn: 6,
            step: step::COMBAT_DAMAGE,
            active: 0,
            priority: 1,
            seats: (0..4).map(|_| std_seat(28, 3, 80, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![
                bf(created_ref(0), 0, 0, REF_NONE),
                bf(created_ref(1), 1, 1, REF_NONE),
            ],
            stack: vec![created_ref(2)],
        },
        OwnedProj {
            turn: 4,
            step: step::FIRST_STRIKE_DAMAGE,
            active: 1,
            priority: 1,
            seats: (0..4).map(|_| std_seat(38, 5, 85, 4)).collect(),
            graveyard: vec![],
            exile: vec![],
            command: vec![],
            battlefield: vec![
                bf(dealt_ref(1, 3), 1, 0, seat_ref(0)),
                bf(dealt_ref(2, 3), 2, 0, REF_NONE),
            ],
            stack: vec![],
        },
        OwnedProj {
            turn: u16::MAX,
            step: step::CLEANUP,
            active: 3,
            priority: 3,
            seats: vec![OwnedSeatProj {
                life: i32::MAX,
                lost: 0,
                poison: 255,
                hand_count: 100,
                library_count: 0,
                commander_tax: 255,
                commander_damage: vec![u16::MAX],
            }],
            graveyard: vec![dealt_ref(0, 127)],
            exile: vec![created_ref(1000)],
            command: vec![],
            battlefield: vec![],
            stack: vec![],
        },
    ]
}

pub fn format_projection_tsv() -> String {
    let mut s = String::from(
        "# Golden vectors for Projection bytes and FNV-1a 64 hash (crates/gx-oracle/src/canon.rs).\n\
         # Rewriting this file (GX_WRITE_GOLDEN=1) is an owner-visible contract change.\n\
         # Columns: json bytes_hex hash\n",
    );
    let mut projs = first_six_projections();
    projs.extend(last_six_projections());
    for proj in projs {
        let (bytes, hash) = proj.encode();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = writeln!(s, "{}\t{}\t{:016x}", proj.to_json(), hex, hash);
    }
    s
}
