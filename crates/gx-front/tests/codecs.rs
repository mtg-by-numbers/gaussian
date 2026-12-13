//! The hand-written readers: JSON, gzip and SHA-256 (gx-front::json, inflate, sha256).

gx_alloc::install!();

mod json {
    use gx_front::json::*;

    #[test]
    fn parses_nested_values_in_order() {
        let v = parse(br#"{"b":[1,-2,3.5,true,null],"a":{"s":"x\"\u00e9\ud83d\ude00"}}"#)
            .expect("parses");
        let m = v.obj().expect("object");
        assert_eq!(m[0].0, "b");
        let a = v.get("b").and_then(Value::arr).expect("array");
        assert_eq!(a[0], Value::Int(1));
        assert_eq!(a[1], Value::Int(-2));
        assert_eq!(a[2], Value::Num(3.5));
        assert_eq!(a[3], Value::Bool(true));
        assert!(a[4].is_null());
        let s = v.get("a").and_then(|o| o.get("s")).and_then(Value::str);
        assert_eq!(s, Some("x\"\u{e9}\u{1f600}"));
    }

    #[test]
    fn refuses_trailing_and_broken_input() {
        assert!(parse(b"[1,]").is_err());
        assert!(parse(b"{} x").is_err());
        assert!(parse(b"\"open").is_err());
    }
}

mod inflate {
    use gx_front::inflate::*;

    /// `printf 'hello hello hello hello\n' | gzip -9n`: one fixed-Huffman
    /// block with a back-reference.
    const HELLO: [u8; 29] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x03, 0xcb, 0x48, 0xcd, 0xc9, 0xc9,
        0x57, 0xc8, 0x40, 0x27, 0xb9, 0x00, 0x00, 0x88, 0x59, 0x0b, 0x18, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn crc_of_check_string() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn stored_block_round_trip() {
        let data = b"stored block";
        let mut g = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1];
        g.extend_from_slice(&(data.len() as u16).to_le_bytes());
        g.extend_from_slice(&(!(data.len() as u16)).to_le_bytes());
        g.extend_from_slice(data);
        g.extend_from_slice(&crc32(data).to_le_bytes());
        g.extend_from_slice(&(data.len() as u32).to_le_bytes());
        assert_eq!(gunzip(&g).as_deref(), Ok(&data[..]));
    }

    #[test]
    fn fixed_huffman_member() {
        assert_eq!(
            gunzip(&HELLO).as_deref(),
            Ok(&b"hello hello hello hello\n"[..])
        );
        let mut bad = HELLO;
        bad[22] ^= 1;
        assert_eq!(gunzip(&bad), Err(Error::Check));
    }

    /// A gzip of `data` as stored blocks (65535 bytes each), several members.
    fn stored_members(data: &[u8], per_member: usize) -> Vec<u8> {
        let mut g = Vec::new();
        for member in data.chunks(per_member) {
            g.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
            let blocks: Vec<&[u8]> = member.chunks(65535).collect();
            for (i, b) in blocks.iter().enumerate() {
                g.push(u8::from(i + 1 == blocks.len()));
                g.extend_from_slice(&(b.len() as u16).to_le_bytes());
                g.extend_from_slice(&(!(b.len() as u16)).to_le_bytes());
                g.extend_from_slice(b);
            }
            g.extend_from_slice(&crc32(member).to_le_bytes());
            g.extend_from_slice(&(member.len() as u32).to_le_bytes());
        }
        g
    }

    /// The text comes out in pieces, in order, none of them the whole text:
    /// a reader holds a window, not the inflated archive.
    #[test]
    fn a_large_member_comes_out_in_pieces() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let g = stored_members(&data, 1_700_000);
        let (mut back, mut biggest, mut pieces) = (Vec::new(), 0, 0);
        gunzip_with(&g, |p| {
            back.extend_from_slice(p);
            biggest = biggest.max(p.len());
            pieces += 1;
            Ok::<(), Error>(())
        })
        .expect("the members decode");
        assert_eq!(back, data);
        assert!(pieces > 4, "the text arrives in {pieces} pieces");
        assert!(biggest < 600_000, "a piece is {biggest} bytes");
        assert_eq!(gunzip(&g).as_deref(), Ok(&data[..]));
    }

    #[test]
    fn a_damaged_late_member_is_still_refused() {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        let mut g = stored_members(&data, 1_700_000);
        let n = g.len();
        g[n - 8] ^= 1;
        assert_eq!(gunzip(&g), Err(Error::Check));
    }
}

mod sha256 {
    #[test]
    fn known_digests() {
        assert_eq!(
            gx_front::sha256::hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            gx_front::sha256::hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let long = [b'a'; 1000];
        assert_eq!(
            gx_front::sha256::hex(&long),
            "41edece42d63e8d9bf515a9ba6932e1c20cbc9f5a5d134645adb5db1b9737ea3"
        );
    }
}

mod json_u64 {
    use gx_front::json::*;

    #[test]
    fn an_unsigned_integer_above_i64_keeps_its_value() {
        let v = parse(b"[18446744073709551615,9223372036854775808,9223372036854775807,-1,1.5,18446744073709551616]")
            .expect("parses");
        let a = v.arr().expect("array");
        assert_eq!(a[0].uint(), Some(u64::MAX));
        assert_eq!(a[1].uint(), Some(1 << 63));
        assert_eq!(a[1].int(), None);
        assert_eq!(a[2].int(), Some(i64::MAX));
        assert_eq!(a[2].uint(), Some(i64::MAX as u64));
        assert_eq!(a[3].uint(), None);
        assert_eq!(a[4].uint(), None);
        assert_eq!(a[5].uint(), None, "one past u64::MAX is a float");
    }
}
