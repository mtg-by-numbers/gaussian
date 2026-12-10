//! Golden vector cases for `botview.tsv`.

use std::fmt::Write as _;

use gx_oracle::canon::{
    BotView, CardFacts, PermFacts, Pick, REF_NONE, created_ref, dealt_ref, step, view_kw,
    view_status, view_types,
};

use super::proj_cases::{OwnedProj, bf, std_seat};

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
    pub fn encode(&self) -> (Vec<u8>, u64) {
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
        let mut buf = vec![0u8; v.byte_len()];
        let n = v.bytes(&mut buf);
        assert_eq!(n, buf.len());
        (buf, v.hash())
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

fn cf(card: u16, mana_value: u8, types: u8) -> CardFacts {
    CardFacts {
        card,
        mana_value,
        types,
    }
}

fn pf(power: i16, toughness: i16, types: u8, keywords: u8, status: u8, combat: u16) -> PermFacts {
    PermFacts {
        power,
        toughness,
        types,
        keywords,
        status,
        combat,
    }
}

fn pick(creature: u16, other: u16) -> Pick {
    Pick { creature, other }
}

fn empty_proj() -> OwnedProj {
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
    }
}

/// Four seats, `hand 5, library 90`, empty zones, at `(turn, step, active)`.
fn table(turn: u16, step: u8, active: u8) -> OwnedProj {
    OwnedProj {
        turn,
        step,
        active,
        priority: 0,
        seats: (0..4).map(|_| std_seat(40, 5, 90, 4)).collect(),
        ..empty_proj()
    }
}

fn view(proj: OwnedProj) -> OwnedView {
    OwnedView {
        proj,
        seat: 0,
        mulligans: 0,
        hand: vec![],
        castable: vec![],
        perm: vec![],
        declared: vec![],
    }
}

/// Three creatures on the battlefield of a four-seat table (refs 20, 21, 150).
fn three_perm_table() -> OwnedProj {
    OwnedProj {
        battlefield: vec![
            bf(dealt_ref(0, 4), 0, 0, REF_NONE),
            bf(dealt_ref(0, 5), 0, 0, REF_NONE),
            bf(dealt_ref(1, 6), 1, 1, REF_NONE),
        ],
        ..table(6, step::DECLARE_BLOCKERS, 1)
    }
}

pub fn cases() -> Vec<(&'static str, OwnedView)> {
    let hand_only = OwnedView {
        hand: vec![cf(17, 2, 2), cf(19, 4, 64), cf(20, 0, 1)],
        ..view(table(3, step::PRECOMBAT_MAIN, 0))
    };
    let castable_commander = OwnedView {
        hand: vec![cf(17, 2, 2), cf(18, 6, 32), cf(19, 4, 64)],
        castable: vec![cf(16, 4, 2)],
        ..view(OwnedProj {
            command: vec![16],
            ..table(3, step::PRECOMBAT_MAIN, 0)
        })
    };
    let perm_and_declared = OwnedView {
        perm: vec![
            pf(3, 3, 2, 0, 0, REF_NONE),
            pf(3, 3, 2, 0, 0, REF_NONE),
            pf(2, 2, 2, 0, 1, 0),
        ],
        declared: vec![pick(20, 150)],
        ..view(three_perm_table())
    };
    let eight_seats = OwnedView {
        seat: 7,
        hand: vec![cf(dealt_ref(7, 1), 3, 8)],
        ..view(OwnedProj {
            turn: 2,
            step: step::PRECOMBAT_MAIN,
            active: 7,
            priority: 7,
            seats: (0..8).map(|_| std_seat(40, 7, 92, 8)).collect(),
            ..empty_proj()
        })
    };
    let negative_power = OwnedView {
        mulligans: 2,
        perm: vec![pf(-3, 1, 2, 0, 0, REF_NONE), pf(0, -1, 2, 0, 2, REF_NONE)],
        ..view(OwnedProj {
            battlefield: vec![
                bf(dealt_ref(0, 4), 0, 0, REF_NONE),
                bf(dealt_ref(0, 5), 0, 0, REF_NONE),
            ],
            ..table(4, step::PRECOMBAT_MAIN, 0)
        })
    };
    let extremes = OwnedView {
        perm: vec![
            pf(i16::MIN, i16::MAX, 2, 0, 0, REF_NONE),
            pf(i16::MAX, i16::MIN, 2, 0, 0, REF_NONE),
        ],
        hand: vec![cf(u16::MAX, u8::MAX, u8::MAX)],
        mulligans: u8::MAX,
        ..view(OwnedProj {
            battlefield: vec![
                bf(dealt_ref(0, 4), 0, 0, REF_NONE),
                bf(dealt_ref(0, 5), 0, 0, REF_NONE),
            ],
            ..table(4, step::PRECOMBAT_MAIN, 0)
        })
    };
    let created_castable = OwnedView {
        hand: vec![cf(17, 1, 1)],
        castable: vec![cf(created_ref(3), 0, 0), cf(created_ref(9), 0, 0)],
        ..view(table(5, step::POSTCOMBAT_MAIN, 0))
    };
    let all_types = OwnedView {
        hand: vec![cf(17, 7, 0xFF)],
        castable: vec![cf(18, 7, 0xFF)],
        perm: vec![pf(1, 1, 0xFF, 0, 0, REF_NONE)],
        ..view(OwnedProj {
            battlefield: vec![bf(dealt_ref(0, 4), 0, 0, REF_NONE)],
            ..table(4, step::PRECOMBAT_MAIN, 0)
        })
    };
    let all_kw = view_kw::FLYING
        | view_kw::REACH
        | view_kw::DEATHTOUCH
        | view_kw::MENACE
        | view_kw::HASTE
        | view_kw::DEFENDER;
    let all_keywords = OwnedView {
        perm: vec![pf(1, 1, view_types::CREATURE, all_kw, 0, REF_NONE)],
        ..view(OwnedProj {
            battlefield: vec![bf(dealt_ref(0, 4), 0, 0, REF_NONE)],
            ..table(4, step::PRECOMBAT_MAIN, 0)
        })
    };
    let all_status = OwnedView {
        perm: vec![pf(
            1,
            1,
            view_types::CREATURE,
            0,
            view_status::ATTACKING | view_status::SICK,
            1,
        )],
        ..view(OwnedProj {
            battlefield: vec![bf(dealt_ref(0, 4), 0, 0, REF_NONE)],
            ..table(4, step::DECLARE_ATTACKERS, 0)
        })
    };
    let two_picks = OwnedView {
        seat: 1,
        perm: vec![
            pf(3, 3, 2, 0, 0, REF_NONE),
            pf(3, 3, 2, 0, 0, REF_NONE),
            pf(2, 2, 2, 0, 1, 0),
        ],
        declared: vec![pick(20, 150), pick(21, 0)],
        ..view(three_perm_table())
    };
    vec![
        ("hand-only", hand_only),
        ("castable-commander", castable_commander),
        ("perm-and-declared", perm_and_declared),
        ("empty", view(empty_proj())),
        ("eight-seats", eight_seats),
        ("negative-power", negative_power),
        ("i16-extremes", extremes),
        ("created-castable", created_castable),
        ("all-types-bits", all_types),
        ("all-keyword-bits", all_keywords),
        ("all-status-bits", all_status),
        ("two-declared-picks", two_picks),
    ]
}

pub fn format_botview_tsv() -> String {
    let mut s = String::from(
        "# Golden vectors for BotView bytes and FNV-1a 64 hash (crates/gx-oracle/src/canon/view.rs).\n\
         # Rewriting this file (GX_WRITE_GOLDEN=1) is an owner-visible contract change.\n\
         # Columns: name view_json view_hex view_hash\n",
    );
    for (name, v) in cases() {
        let (bytes, hash) = v.encode();
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let _ = writeln!(s, "{name}\t{}\t{hex}\t{hash:016x}", v.to_json());
    }
    s
}
