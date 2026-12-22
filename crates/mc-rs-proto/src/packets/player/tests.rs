use super::*;

/// BDS 1.26.70.3 bytes (suite `panneaux`, first `/tp`): correction of input tick 198 after a teleport.
#[test]
fn correct_player_move_prediction_round_trips_bds_bytes() {
    let bds = [
        0x00, 0x00, 0x00, 0x60, 0xc0, 0xb9, 0x9e, 0x49, 0x43, 0x00, 0x00, 0xa0, 0xc0, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0xc6, 0x01,
    ];
    let packet = CorrectPlayerMovePrediction::decode(&mut ProtoReader::new(&bds)).unwrap();
    assert_eq!(
        packet.prediction_type,
        CorrectPlayerMovePrediction::TYPE_PLAYER
    );
    assert_eq!(packet.position, [-3.5, 201.62001, -5.0]);
    assert_eq!(packet.vehicle_angular_velocity, None);
    assert!(packet.on_ground);
    assert_eq!(packet.tick, 198);
    assert_eq!(packet.encode(), bds);
}

/// Octets de BDS 1.26.70.3 (suite `survie-outils`, `pioche-en-fer`) : une recette nouvellement débloquée.
#[test]
fn unlocked_recipes_round_trips_bds_bytes() {
    let mut bds = vec![0x02, 0x00, 0x00, 0x00, 0x01, 0x1e];
    bds.extend_from_slice(b"minecraft:furnace_iron_pickaxe");
    let packet = UnlockedRecipes::decode(&mut ProtoReader::new(&bds)).unwrap();
    assert_eq!(packet.unlock_type, unlocked_recipes_type::NEWLY_UNLOCKED);
    assert_eq!(packet.recipes, ["minecraft:furnace_iron_pickaxe"]);
    assert_eq!(packet.encode(), bds);
}

/// Octets de BDS 1.26.70.3 (suite `objets`, `pile-03`) : les conteneurs des deux premiers sacs.
#[test]
fn container_registry_cleanup_round_trips_bds_bytes() {
    let bds = [
        0x02, 0x3f, 0x01, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x01, 0x01, 0x00, 0x00, 0x00,
    ];
    let packet = ContainerRegistryCleanup::decode(&mut ProtoReader::new(&bds)).unwrap();
    let bundle = |id| FullContainerName {
        container_id: 63,
        dynamic_id: Some(id),
    };
    assert_eq!(packet.removed, vec![bundle(0), bundle(1)]);
    assert_eq!(packet.encode(), bds);
}

/// Champs relus dans l'ordre du schéma, avec les valeurs d'une peinture posée sur BDS 1.26.66.1.
#[test]
fn add_painting_round_trips_bds_values() {
    let bytes = AddPainting {
        entity_unique_id: -128849018879,
        entity_runtime_id: 4,
        position: [502.96875, -58.0, 0.0],
        direction: 1,
        motive: "Pointer".into(),
    }
    .encode();
    let mut r = ProtoReader::new(&bytes);
    assert_eq!(r.read_var_i64().unwrap(), -128849018879);
    assert_eq!(r.read_var_u64().unwrap(), 4);
    assert_eq!(r.read_f32_le().unwrap(), 502.96875);
    assert_eq!(r.read_f32_le().unwrap(), -58.0);
    assert_eq!(r.read_f32_le().unwrap(), 0.0);
    assert_eq!(r.read_var_i32().unwrap(), 1);
    assert_eq!(r.read_string().unwrap(), "Pointer");
    assert_eq!(r.remaining(), 0);
}

/// Octets d'un MoveActorDelta envoyé par BDS 1.26.66.1 (vache qui erre : X, Z, lacet et lacet de
/// tête présents, Y et tangage absents, trois ticks d'interpolation).
#[test]
fn move_actor_delta_matches_bds_bytes() {
    let bds = [
        0x05, 0x01, 0xb3, 0x52, 0x0b, 0x42, 0x00, 0x01, 0xb3, 0xc7, 0x94, 0x41, 0x00, 0x01, 0x42,
        0x01, 0x6c, 0x01, 0x00, 0x00, 0x00, 0x03,
    ];
    let packet = MoveActorDelta {
        runtime_entity_id: 5,
        position: [
            Some(f32::from_le_bytes([0xb3, 0x52, 0x0b, 0x42])),
            None,
            Some(f32::from_le_bytes([0xb3, 0xc7, 0x94, 0x41])),
        ],
        rotation: [
            None,
            Some(66.0 * 360.0 / 256.0),
            Some(108.0 * 360.0 / 256.0),
        ],
        on_ground: true,
        force_move: false,
        force_move_local_entity: false,
        force_completion: false,
        ticks: 3,
    };
    assert_eq!(packet.encode(), bds);
}

#[test]
fn move_actor_delta_writes_present_fields_only() {
    // Forme d'un MoveActorDelta de cochon relevé sur BDS 1.26.66.1 : X et Z, lacet de la tête, au sol,
    // interpolation sur 1 tick.
    let bytes = MoveActorDelta {
        runtime_entity_id: 300,
        position: [Some(1.5), None, Some(-2.0)],
        rotation: [None, None, Some(90.0)],
        on_ground: true,
        ticks: 1,
        ..Default::default()
    }
    .encode();
    let mut expected = vec![0xAC, 0x02]; // VarUInt64 300
    expected.push(1);
    expected.extend_from_slice(&1.5f32.to_le_bytes());
    expected.push(0);
    expected.push(1);
    expected.extend_from_slice(&(-2.0f32).to_le_bytes());
    expected.extend_from_slice(&[0, 0, 1, 64]); // tangage, lacet absents ; tête 90° = 64
    expected.extend_from_slice(&[1, 0, 0, 0]); // au sol, puis les trois forçages
    expected.push(1); // ticks
    assert_eq!(bytes, expected);
}

#[test]
fn item_descriptor_round_trips_without_variant_index() {
    let stack = ItemStackWrapper::new(ItemStack::new(3, 1, 9853), 7);
    let mut writer = ProtoWriter::new();
    stack.encode_descriptor(&mut writer);
    let bytes = writer.into_bytes();
    // i16 id, u16 count, aux 0, présence, net id 7 (zigzag 14), sans
    // index de variante.
    assert_eq!(&bytes[..7], &[3, 0, 1, 0, 0, 1, 14]);

    let mut reader = ProtoReader::new(&bytes);
    let decoded = decode_network_item_stack_descriptor(&mut reader).unwrap();
    assert_eq!(decoded.item.id, 3);
    assert_eq!(decoded.item.count, 1);
    assert_eq!(decoded.stack_id, 7);
    assert_eq!(decoded.item.block_runtime_id, 9853);
    assert_eq!(decoded.item.extra_data, vec![0; 10]);
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn item_stack_request_packet_reads_each_request() {
    // Deux demandes vides (-1 et -3, numérotation du client), sans filtre, cause de filtre 0.
    let mut writer = ProtoWriter::new();
    writer.write_var_u32(2);
    for id in [-1, -3] {
        writer.write_var_i32(id);
        writer.write_var_u32(0);
        writer.write_var_u32(0);
        writer.write_i32_le(0);
    }
    let bytes = writer.into_bytes();
    let mut reader = ProtoReader::new(&bytes);
    let packet = ItemStackRequestPacket::decode(&mut reader).unwrap();
    let ids: Vec<i32> = packet.requests.iter().map(|r| r.request_id).collect();
    assert_eq!(ids, vec![-1, -3]);
    assert_eq!(reader.remaining(), 0);
}

#[test]
fn air_descriptor_is_all_zero() {
    let mut writer = ProtoWriter::new();
    ItemStackWrapper::air().encode_descriptor(&mut writer);
    assert_eq!(writer.into_bytes(), vec![0, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn minimal_item_extra_data_uses_fixed_width_counts() {
    let extra = minimal_item_extra_data(3);
    assert_eq!(extra.len(), 10);
    assert_eq!(extra[0..2], [0, 0]); // no NBT
    assert_eq!(extra[2..6], [0, 0, 0, 0]); // canPlace count
    assert_eq!(extra[6..10], [0, 0, 0, 0]); // canBreak count
}

#[test]
fn metadata_entry_repeats_type_byte() {
    let mut writer = ProtoWriter::new();
    write_actor_metadata(&mut writer, &[(38, 3, MetadataValue::Float(1.0))]);
    assert_eq!(
        writer.into_bytes(),
        vec![1, 38, 3, 3, 0x00, 0x00, 0x80, 0x3F]
    );
}

#[test]
fn build_platform_keeps_only_schema_values() {
    // Android (1) et Windows (8) sont dans `BuildPlatform.json`, Windows 10 (7) de `DeviceOS` non.
    assert_eq!(PlayerListAdd::build_platform(1), 1);
    assert_eq!(PlayerListAdd::build_platform(8), 8);
    assert_eq!(PlayerListAdd::build_platform(7), -1);
    assert_eq!(PlayerListAdd::build_platform(0), -1);
}

#[test]
fn skin_colour_parses_hex_claims() {
    assert_eq!(skin_color_argb("#b37b62"), 0xFFB3_7B62_u32 as i32);
    assert_eq!(skin_color_argb("#80b37b62"), 0x80B3_7B62_u32 as i32);
    assert_eq!(skin_color_argb("#0"), 0);
}

#[test]
fn player_list_add_sends_valid_json_geometry_and_known_platform() {
    let entry = PlayerListAdd {
        uuid: [9; 16],
        entity_id: 1,
        username: "a".into(),
        xuid: String::new(),
        platform_chat_id: String::new(),
        build_platform: PlayerListAdd::BUILD_PLATFORM_UNKNOWN,
        colour: 0xFFFF_FFFF,
        skin: SerializedSkin {
            play_fab_id: "pf".into(),
            ..SerializedSkin::default()
        },
        is_teacher: false,
        is_host: false,
        is_subclient: false,
    };
    let bytes = PlayerList {
        action: PlayerList::ACTION_ADD,
        entries: vec![entry],
    }
    .encode();
    let contains = |needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
    // Nom, XUID, PlayFab (2225), chat de plateforme, puis BuildPlatform -1
    // en i32 little-endian.
    assert!(contains(&[
        0x01, b'a', 0x00, 0x02, b'p', b'f', 0x00, 0xFF, 0xFF, 0xFF, 0xFF
    ]));
    // Le skin commence directement par son identifiant puis le resource
    // patch : plus de PlayFab entre les deux.
    let mut skin_head = vec![6];
    skin_head.extend_from_slice(b"Custom");
    skin_head.push(SerializedSkin::default().skin_resource_patch.len() as u8);
    assert!(contains(&skin_head));
    // Drapeau de confiance en minuscules, comme BDS.
    assert!(contains(&[4, b't', b'r', b'u', b'e']));
    // GeometryData `{}` puis version moteur, chaînes préfixées par leur longueur.
    let mut geometry = vec![2, b'{', b'}', crate::MINECRAFT_VERSION.len() as u8];
    geometry.extend_from_slice(crate::MINECRAFT_VERSION.as_bytes());
    assert!(contains(&geometry));
}

#[test]
fn skin_images_that_break_the_size_rule_go_out_empty() {
    assert!(skin_image_fits(0, 0, &[]));
    assert!(skin_image_fits(64, 32, &[0; 64 * 32 * 4]));
    assert!(!skin_image_fits(64, 64, &[0; 64 * 32 * 4]));
    assert!(!skin_image_fits(8192, 1, &[0; 8192 * 4]));
    let encode = |skin: SerializedSkin| {
        let mut w = ProtoWriter::new();
        write_serialized_skin(&mut w, &skin);
        w.into_bytes()
    };
    let skin_id_len = 1 + "Custom".len();
    let patch_len = 1 + SerializedSkin::default().skin_resource_patch.len();
    let image_at = skin_id_len + patch_len;
    // Skin image of 64 × 64 announced with the bytes of 64 × 32: sent as 0 × 0, no bytes.
    let bytes = encode(SerializedSkin {
        skin_data: vec![7; 64 * 32 * 4],
        ..SerializedSkin::default()
    });
    assert_eq!(&bytes[image_at..image_at + 9], &[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Then no animation, then a cape of 2 × 2 announced with 3 bytes: sent as 0 × 0 too.
    let bytes = encode(SerializedSkin {
        cape_width: 2,
        cape_height: 2,
        cape_data: vec![1, 2, 3],
        ..SerializedSkin::default()
    });
    let cape_at = image_at + 8 + 3 + 64 * 64 * 4 + 1;
    assert_eq!(&bytes[cape_at..cape_at + 9], &[0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // A valid image is written as given.
    assert_eq!(&bytes[image_at..image_at + 8], &[64, 0, 0, 0, 64, 0, 0, 0]);
}

#[test]
fn player_list_remove_uses_tagged_entries() {
    let entry = PlayerListAdd {
        uuid: [9; 16],
        entity_id: 1,
        username: String::new(),
        xuid: String::new(),
        platform_chat_id: String::new(),
        build_platform: PlayerListAdd::BUILD_PLATFORM_UNKNOWN,
        colour: 0xFFFF_FFFF,
        skin: SerializedSkin::default(),
        is_teacher: false,
        is_host: false,
        is_subclient: false,
    };
    let bytes = PlayerList {
        action: PlayerList::ACTION_REMOVE,
        entries: vec![entry],
    }
    .encode();
    let mut expected = vec![1, 0, 1];
    expected.extend([9; 16]);
    assert_eq!(bytes, expected);
}

#[test]
fn inventory_transaction_normal_decodes_2193_layout() {
    let mut w = ProtoWriter::new();
    w.write_var_i32(0); // legacy request id
    w.write_bool(false); // pas de legacy slots
    w.write_var_u32(0); // Normal
    w.write_var_u32(1);
    w.write_var_u32(0); // source Container
    w.write_bool(true);
    w.write_i8(-2); // window id
    w.write_bool(false); // pas de drapeaux
    w.write_var_u32(4); // slot
    ItemStackWrapper::air().encode_descriptor(&mut w);
    ItemStackWrapper::new(ItemStack::new(3, 2, 0), 5).encode_descriptor(&mut w);
    let bytes = w.into_bytes();

    let tx = InventoryTransaction::decode(&mut ProtoReader::new(&bytes)).unwrap();
    let InventoryTransactionData::Normal { actions } = tx.data else {
        panic!("expected Normal");
    };
    assert_eq!(actions[0].window_id, Some(-2));
    assert_eq!(actions[0].source_flags, None);
    assert_eq!(actions[0].inventory_slot, 4);
    assert_eq!(actions[0].new_item.item.count, 2);
}

#[test]
fn player_auth_input_reads_flag_list_and_optionals() {
    let mut w = ProtoWriter::new();
    for _ in 0..8 {
        w.write_f32_le(0.0); // rotation, position, move vector, head yaw
    }
    w.write_var_u32(2);
    w.write_var_i32(25); // START_SPRINTING
    w.write_var_i32(65); // SwapOffhand (InternalUpdate chez gophertunnel)
    w.write_var_u32(0); // input mode
    w.write_var_u32(0); // play mode
    w.write_var_i32(0); // interaction model
    w.write_f32_le(0.0);
    w.write_f32_le(0.0);
    w.write_var_u64(1); // tick
    for _ in 0..3 {
        w.write_f32_le(0.0); // delta
    }
    w.write_bool(false); // pas de transaction UseItem
    w.write_bool(false); // pas d'ItemStackRequest
    w.write_bool(true); // actions de bloc
    w.write_var_u32(1);
    w.write_var_i32(18); // PREDICT_DESTROY_BLOCK
    w.write_var_i32(1);
    w.write_var_i32(64);
    w.write_var_i32(-3);
    w.write_var_i32(1);
    for _ in 0..2 {
        w.write_bool(false); // véhicule
    }
    for v in [0.0, 0.7, 0.0, 0.0, 1.0, 0.0, 0.7] {
        w.write_f32_le(v); // analogue move vector, camera orientation, raw move vector
    }
    let bytes = w.into_bytes();

    let pai = PlayerAuthInput::decode(&mut ProtoReader::new(&bytes)).unwrap();
    assert_eq!(pai.trailing_error, None);
    assert_eq!(pai.analogue_move_vector, Some([0.0, 0.7]));
    assert_eq!(pai.input_flags, (1u128 << 25) | (1u128 << 65));
    assert_eq!(pai.block_actions.len(), 1);
    assert_eq!(pai.block_actions[0].position, [1, 64, -3]);
}

#[test]
fn player_metadata_has_the_keys_of_bds() {
    let own = player_metadata("Steve", entity_flags::PLAYER_BASE, 1);
    assert_eq!(own.len(), 74);
    let mut keys: Vec<u32> = own.iter().map(|(key, _, _)| *key).collect();
    keys.extend(add_player_extra_metadata().iter().map(|(key, _, _)| *key));
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), 81);
}

#[test]
fn player_metadata_lets_the_client_climb_and_breathe() {
    let meta = SetActorData::player_in_game(1, "Steve").metadata;
    let value = |key: u32| meta.iter().find(|(k, _, _)| *k == key).map(|(_, _, v)| v);
    match value(0) {
        Some(MetadataValue::Long(flags)) => {
            assert_ne!(flags & entity_flags::CAN_CLIMB, 0);
            assert_ne!(flags & entity_flags::HAS_GRAVITY, 0);
        }
        other => panic!("drapeaux absents : {other:?}"),
    }
    assert!(matches!(value(7), Some(MetadataValue::Short(300))));
    assert!(matches!(value(42), Some(MetadataValue::Short(300))));
}

#[test]
fn stack_request_maps_variant_indices() {
    assert_eq!(stack_request_action_from_variant(6).unwrap(), 6);
    assert_eq!(stack_request_action_from_variant(7).unwrap(), 9);
    assert_eq!(stack_request_action_from_variant(16).unwrap(), 18);
    assert_eq!(stack_request_action_from_variant(18).unwrap(), 20);
    assert!(stack_request_action_from_variant(19).is_err());
}

#[test]
fn stack_request_reads_reserved_craft_action_2225() {
    let mut w = ProtoWriter::new();
    w.write_var_u32(16); // variante Cereal 16 → action 18 (réservée)
    w.write_u8(18); // identifiant legacy
    w.write_string("minecraft:test");
    w.write_u8(3);
    w.write_var_u32(0); // action suivante (Take) : doit rester alignée
    w.write_u8(0);
    let bytes = w.into_bytes();
    let mut r = ProtoReader::new(&bytes);
    assert!(matches!(
        decode_stack_request_action(&mut r).unwrap(),
        StackRequestAction::Unknown(18)
    ));
    assert_eq!(r.read_var_u32().unwrap(), 0);
}

fn transaction_head(w: &mut ProtoWriter, transaction_type: u32) {
    w.write_var_i32(0); // legacy request id
    w.write_bool(false); // pas de legacy slots
    w.write_var_u32(transaction_type);
    w.write_var_u32(0); // aucune action
}

#[test]
fn use_item_on_entity_reads_hand_before_item_2225() {
    let mut w = ProtoWriter::new();
    transaction_head(&mut w, 3);
    w.write_var_u64(7); // runtime id de l'entité
    w.write_var_i32(1); // attaque
    w.write_var_i32(2); // slot de la barre
    w.write_u8(1); // main secondaire
    ItemStackWrapper::air().encode_descriptor(&mut w);
    for v in [1.0f32, 2.0, 3.0, 0.5, 0.5, 0.5] {
        w.write_f32_le(v);
    }
    let bytes = w.into_bytes();
    let tx = InventoryTransaction::decode(&mut ProtoReader::new(&bytes)).unwrap();
    let InventoryTransactionData::UseItemOnEntity {
        actor_runtime_id,
        hotbar_slot,
        hand,
        player_position,
        click_position,
        ..
    } = tx.data
    else {
        panic!("expected UseItemOnEntity");
    };
    assert_eq!((actor_runtime_id, hotbar_slot, hand), (7, 2, 1));
    assert_eq!(player_position, [1.0, 2.0, 3.0]);
    assert_eq!(click_position, [0.5, 0.5, 0.5]);
}

#[test]
fn release_item_reads_hand_at_the_end_2225() {
    let mut w = ProtoWriter::new();
    transaction_head(&mut w, 4);
    w.write_var_i32(0); // relâcher
    w.write_var_i32(5); // slot de la barre
    ItemStackWrapper::air().encode_descriptor(&mut w);
    for v in [4.0f32, 5.0, 6.0] {
        w.write_f32_le(v);
    }
    w.write_u8(1); // main secondaire
    let bytes = w.into_bytes();
    let tx = InventoryTransaction::decode(&mut ProtoReader::new(&bytes)).unwrap();
    let InventoryTransactionData::ReleaseItem {
        hotbar_slot,
        head_position,
        hand,
        ..
    } = tx.data
    else {
        panic!("expected ReleaseItem");
    };
    assert_eq!((hotbar_slot, hand), (5, 1));
    assert_eq!(head_position, [4.0, 5.0, 6.0]);
}

#[test]
fn add_actor_angles_are_cut_to_a_byte() {
    // `/summon armor_stand … 10 10`, `… 40` and an arrow at -65.7 degrees on BDS 1.26.70.3.
    for (exact, sent) in [
        (10.0, 9.84375),
        (40.0, 39.375),
        (-65.7, -64.6875),
        (180.0, -180.0),
        (90.0, 90.0),
    ] {
        assert_eq!(super::actors::byte_angle(exact), sent, "{exact}");
    }
}
