use super::*;
use crate::io::ProtoWriter;

const MINIMAL_BLOB: [u8; 10] = [0; 10];

#[test]
fn crafting_data_empty_has_eleven_vectors_then_clear_flag() {
    let mut expected = vec![0u8; CraftingData::VECTOR_COUNT];
    expected.push(1);
    assert_eq!(CraftingData::encode_empty(), expected);
}

/// Air 2169 : tous les champs écrits (plus de court-circuit après l'id).
#[test]
fn air_item_instance_is_written_in_full() {
    let mut w = ProtoWriter::new();
    write_item_instance(&mut w, 0, 1, 7, 42, &[1, 2, 3]);
    assert_eq!(w.into_bytes(), vec![0x00, 0x00, 0x00, 0x00, 0x00, 0x00]);
}

/// id 5 → zigzag 0x0A ; block runtime id -1 → zigzag 0x01 (VarInt32 signé).
#[test]
fn item_instance_uses_zigzag_block_runtime_id_and_minimal_blob() {
    let mut w = ProtoWriter::new();
    write_item_instance(&mut w, 5, 1, 3, -1, &[]);
    let mut expected = vec![0x0A, 0x01, 0x00, 0x03, 0x01, 0x0A];
    expected.extend_from_slice(&MINIMAL_BLOB);
    assert_eq!(w.into_bytes(), expected);
}

#[test]
fn user_data_blob_layouts() {
    assert_eq!(item_user_data(None, false), MINIMAL_BLOB.to_vec());

    let shield = item_user_data(None, true);
    assert_eq!(shield.len(), 18);
    assert!(shield.iter().all(|&b| b == 0));

    let nbt = [0x0A, 0x00, 0x00, 0x00]; // compound racine vide, NBT LE disque
    let blob = item_user_data(Some(&nbt), false);
    assert_eq!(&blob[..3], &[0xFF, 0xFF, 0x01]);
    assert_eq!(&blob[3..7], &nbt);
    assert_eq!(&blob[7..], &[0u8; 8]);
}

#[test]
fn creative_content_group_category_is_a_single_byte() {
    let groups = [CreativeGroupEntry {
        category_id: 3,
        category_name: "g",
        icon_item_id: 0,
        icon_meta: 0,
        icon_block_runtime_id: 0,
        icon_user_data: &[],
    }];
    let items = [CreativeItemEntry {
        entry_id: 0,
        item_id: 5,
        meta: 2,
        block_runtime_id: 0,
        user_data: &[],
        group_id: 0,
    }];
    let mut expected = vec![
        0x01, // 1 groupe
        0x03, // catégorie u8
        0x01, b'g', // nom
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, // icône air complète
        0x01, // 1 item
        0x00, // entry id
        0x0A, 0x01, 0x00, 0x02, 0x00, 0x0A, // id, count, meta, brid, longueur blob
    ];
    expected.extend_from_slice(&MINIMAL_BLOB);
    expected.push(0x00); // group index
    assert_eq!(CreativeContent::encode(&groups, &items), expected);
}
