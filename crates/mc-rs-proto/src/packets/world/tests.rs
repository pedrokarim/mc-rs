use super::*;

#[test]
fn test_startgame_hex() {
    let sg = StartGame::default_with_id(1, [0.0, 64.0, 0.0]);
    let bytes = sg.encode();
    println!("\n=== StartGame: {} bytes ===", bytes.len());
    for (i, chunk) in bytes.chunks(32).enumerate() {
        print!("{:04X}: ", i * 32);
        for b in chunk {
            print!("{:02X} ", b);
        }
        println!();
    }
    println!("=== END ===\n");
}

/// Vérifie byte-par-byte que ContainerOpen match gophertunnel 944 pour
/// WindowID=0, ContainerType=0xFF (-1), Position=[3, 69, 81], ActorUniqueID=-1.
/// Expected:
///   0x00         WindowID u8 (0)
///   0xFF         ContainerType u8 (-1)
///   0x06         X VarInt32(3) zigzag=6
///   0x8A 0x01    Y VarInt32(69) zigzag=138 → LEB128 : 0x8A, 0x01
///   0xA2 0x01    Z VarInt32(81) zigzag=162 → LEB128 : 0xA2, 0x01
///   0x01         ActorUniqueID VarInt64(-1) zigzag=1 → 0x01
#[test]
fn container_open_bytes_match_gophertunnel_944() {
    let pkt = ContainerOpen {
        window_id: 0,
        window_type: 0xFF,
        position: [3, 69, 81],
        actor_unique_id: -1,
    };
    let bytes = pkt.encode();
    let expected = vec![0x00, 0xFF, 0x06, 0x8A, 0x01, 0xA2, 0x01, 0x01];
    assert_eq!(
        bytes, expected,
        "ContainerOpen bytes diverge : got {:02X?}, expected {:02X?}",
        bytes, expected
    );
}

#[test]
fn item_stack_response_presence_follows_result() {
    let ok = ItemStackResponse::ok(-3, Vec::new()).encode();
    // 1 réponse, résultat 0, requête -3 (zigzag 5), conteneurs présents, 0 conteneur.
    assert_eq!(ok, vec![1, 0, 5, 1, 0]);
    let err = ItemStackResponse::error(-3).encode();
    assert_eq!(err, vec![1, 1, 5, 0]);
}

#[test]
fn start_game_ends_with_join_info_and_telemetry() {
    // No isLoggingChat (removed in 2168): NetworkPermissions (1), join info present with its four parts
    // absent (5), four empty strings.
    let bytes = StartGame::default_with_id(1, [0.0, 64.0, 0.0]).encode();
    assert_eq!(&bytes[bytes.len() - 10..], &[1, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
}

/// Edge case : Y=0 (fond du monde). Avec VarU32 c'était `0x00`, avec VarI32 c'est aussi `0x00`.
#[test]
fn container_open_y_zero_same_byte() {
    let pkt = ContainerOpen {
        window_id: 0,
        window_type: 0xFF,
        position: [0, 0, 0],
        actor_unique_id: -1,
    };
    let bytes = pkt.encode();
    // 00 FF 00 00 00 01
    assert_eq!(bytes, vec![0x00, 0xFF, 0x00, 0x00, 0x00, 0x01]);
}

/// Explosion d'un cristal de l'End relevée sur BDS 1.26.66.1 : centre (3,5 ; 61 ; 0,5), rayon 6, deux blocs
/// détruits (le feu en (0, 61, 3), une torche en (1, 62, 0)).
#[test]
fn block_explosion_matches_bds() {
    fn float(out: &mut Vec<u8>, name: &str, value: f32) {
        out.push(5);
        out.push(name.len() as u8);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(&value.to_le_bytes());
    }
    let mut expected = vec![0xd4, 0x1f];
    for (name, value) in [
        ("originX", 3.5),
        ("originY", 61.0),
        ("originZ", 0.5),
        ("pos0x", 0.0),
        ("pos0y", 61.0),
        ("pos0z", 3.0),
        ("pos1x", 1.0),
        ("pos1y", 62.0),
        ("pos1z", 0.0),
        ("radius", 6.0),
    ] {
        float(&mut expected, name, value);
    }
    expected.extend_from_slice(b"\x03\x04size\x04\x00");
    let event =
        LevelEventGeneric::block_explosion([3.5, 61.0, 0.5], 6.0, &[[0, 61, 3], [1, 62, 0]]);
    assert_eq!(event.encode(), expected);
}

/// Au-delà de dix blocs, `pos10x` passe avant `pos1x`, comme dans le `CompoundTag` de BDS.
#[test]
fn block_explosion_keys_follow_byte_order() {
    let blocks: Vec<[i32; 3]> = (0..11).map(|i| [i, 0, 0]).collect();
    let event = LevelEventGeneric::block_explosion([0.0; 3], 4.0, &blocks);
    let keys: Vec<&str> = event.data.keys().map(String::as_str).collect();
    let first = keys.iter().position(|k| *k == "pos10x").unwrap();
    assert!(first < keys.iter().position(|k| *k == "pos1x").unwrap());
}
