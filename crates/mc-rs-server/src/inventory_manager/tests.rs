use super::*;
use mc_rs_proto::io::ProtoReader;

/// PMMP `InventoryManager.php:394-408` : WindowID = getNewWindowId() (FIRST+1=2 au premier
/// appel). Entité et position comme BDS 1.26.66.1 : -1 et le bloc des yeux du joueur.
#[test]
fn e_key_emits_container_open_like_bds() {
    let mut mgr = InventoryManager::new();
    let mut out = PacketOut::new();

    mgr.on_client_open_main_inventory([0, 202, 0], &mut out);

    let opens: Vec<_> = out
        .iter()
        .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
        .collect();
    assert_eq!(opens.len(), 1, "expected exactly one CONTAINER_OPEN");

    let payload = &opens[0].1;
    let mut r = ProtoReader::new(payload);
    let window_id = r.read_u8().unwrap();
    let window_type = r.read_u8().unwrap();
    let bx = r.read_var_i32().unwrap();
    let by = r.read_var_i32().unwrap();
    let bz = r.read_var_i32().unwrap();
    let actor_id = r.read_var_i64().unwrap();

    assert_eq!(
        window_id, 2,
        "PMMP getNewWindowId() = FIRST+1 = 2 au 1er appel"
    );
    assert_eq!(window_type, 0xFF, "INVENTORY window type = -1");
    assert_eq!((bx, by, bz), (0, 202, 0), "bloc des yeux, comme BDS");
    assert_eq!(actor_id, -1, "aucune entité, comme BDS");
}

#[test]
fn sync_all_sends_the_windows_of_bds() {
    let mut mgr = InventoryManager::new();
    let inv = crate::inventory::PlayerInventory::new();
    let mut out = PacketOut::new();
    mgr.sync_all(&inv, &mut out);
    // BDS 1.26.70.3 (suite `connexion`) : fenêtres 0 (36 cases), 120 (5), 124 (57) et 119 (1), une seule fois
    // chacune, puis PlayerHotbar.
    let ids: Vec<u32> = out.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        [
            packet_id::INVENTORY_CONTENT,
            packet_id::INVENTORY_CONTENT,
            packet_id::INVENTORY_CONTENT,
            packet_id::INVENTORY_CONTENT,
            packet_id::PLAYER_HOTBAR,
        ]
    );
    let windows: Vec<(u32, u32)> = out[..4]
        .iter()
        .map(|(_, payload)| {
            let mut reader = mc_rs_proto::io::ProtoReader::new(payload);
            (
                reader.read_var_u32().unwrap(),
                reader.read_var_u32().unwrap(),
            )
        })
        .collect();
    assert_eq!(windows, [(0, 36), (120, 5), (124, 57), (119, 1)]);
}

/// BDS 1.26.70.3 garde l'identifiant de pile d'une case tant qu'elle garde le même objet (harnais
/// `commandes/clear-armure`), et en donne un nouveau quand l'objet change.
#[test]
fn stack_id_is_kept_while_the_item_is_unchanged() {
    let mut mgr = InventoryManager::new();
    let mut inv = crate::inventory::PlayerInventory::new();
    inv.slots[0].item = ItemStack::new(5, 3, 0);
    let mut out = PacketOut::new();
    mgr.sync_all(&inv, &mut out);
    let first = mgr.stack_id_of(InvKey::Main, 0);
    assert_ne!(first, 0);
    mgr.sync_all(&inv, &mut out);
    assert_eq!(mgr.stack_id_of(InvKey::Main, 0), first);
    inv.slots[0].item.count = 4;
    mgr.sync_all(&inv, &mut out);
    assert_ne!(mgr.stack_id_of(InvKey::Main, 0), first);
}

/// PMMP `executeInventoryTransaction` : les cases changées par une demande acceptée sont prédites par le
/// client et ne lui sont pas renvoyées ; seule part la réponse (BDS 1.26.66.1 fait de même).
#[test]
fn accepted_stack_request_sends_only_its_response() {
    let mut mgr = InventoryManager::new();
    let mut inv = crate::inventory::PlayerInventory::new();
    mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(3, 16, 0));
    let _ = mgr.flush_pending_updates(&inv);
    let stack_id = mgr.stack_id_of(InvKey::Main, 1);
    let request = ItemStackRequest {
        request_id: -1,
        actions: vec![StackRequestAction::Place {
            count: 16,
            source: SlotInfo {
                container_id: ui_id::HOTBAR,
                slot_id: 1,
                stack_id,
                dynamic_id: None,
            },
            destination: SlotInfo {
                container_id: ui_id::INVENTORY,
                slot_id: 9,
                stack_id: 0,
                dynamic_id: None,
            },
        }],
        filter_strings: Vec::new(),
    };
    let outcome = mgr.process_item_stack_request(
        &mut inv,
        &request,
        &mut crate::station::CraftContext::default(),
    );
    assert!(outcome.accepted);
    assert_eq!(inv.slots[9].item.count, 16);
    let ids: Vec<u32> = outcome.packets.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![packet_id::ITEM_STACK_RESPONSE]);
    assert!(mgr.flush_pending_updates(&inv).is_empty());
}

/// Demande d'une action sur 16 blocs de terre en case 1, désignés par `stack_id`, et son statut de réponse.
fn run_single_action(
    action: impl FnOnce(i32) -> StackRequestAction,
    creative: bool,
) -> (ProcessOutcome, crate::inventory::PlayerInventory, u8) {
    let mut mgr = InventoryManager::new();
    let mut inv = crate::inventory::PlayerInventory::new();
    mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(3, 16, 0));
    let _ = mgr.flush_pending_updates(&inv);
    let stack_id = mgr.stack_id_of(InvKey::Main, 1);
    let request = ItemStackRequest {
        request_id: -1,
        actions: vec![action(stack_id)],
        filter_strings: Vec::new(),
    };
    let mut ctx = crate::station::CraftContext {
        creative,
        ..Default::default()
    };
    let outcome = mgr.process_item_stack_request(&mut inv, &request, &mut ctx);
    let (_, response) = outcome
        .packets
        .iter()
        .find(|(id, _)| *id == packet_id::ITEM_STACK_RESPONSE)
        .expect("réponse");
    // Nombre de réponses (VarUInt32, 1), puis le statut.
    let status = response[1];
    (outcome, inv, status)
}

fn hotbar(slot: u8, stack_id: i32) -> SlotInfo {
    SlotInfo {
        container_id: ui_id::HOTBAR,
        slot_id: slot,
        stack_id,
        dynamic_id: None,
    }
}

fn inventory(slot: u8) -> SlotInfo {
    SlotInfo {
        container_id: ui_id::INVENTORY,
        slot_id: slot,
        stack_id: 0,
        dynamic_id: None,
    }
}

/// BDS 1.26.70.3 (`demandes-de-pile/refus-identifiant`) : identifiant de pile de la source faux, statut 49 et
/// inventaire inchangé.
#[test]
fn wrong_source_stack_id_is_refused_like_bds() {
    let (outcome, inv, status) = run_single_action(
        |stack_id| StackRequestAction::Place {
            count: 4,
            source: hotbar(1, stack_id + 999),
            destination: inventory(9),
        },
        false,
    );
    assert!(!outcome.accepted);
    assert_eq!(status, ItemStackResponse::RESULT_INVALID_SOURCE);
    assert_eq!(inv.slots[1].item.count, 16);
    assert!(inv.slots[9].item.is_air());
}

/// BDS 1.26.70.3 (`demandes-de-pile/refus-quantite`) : 32 objets demandés sur une pile de 16, les 16 déplacés.
#[test]
fn oversized_move_takes_the_whole_stack_like_bds() {
    let (outcome, inv, status) = run_single_action(
        |stack_id| StackRequestAction::Place {
            count: 32,
            source: hotbar(1, stack_id),
            destination: inventory(9),
        },
        false,
    );
    assert!(outcome.accepted);
    assert_eq!(status, ItemStackResponse::RESULT_OK);
    assert!(inv.slots[1].item.is_air());
    assert_eq!(inv.slots[9].item.count, 16);
}

/// BDS 1.26.70.3 (`demandes-de-pile/detruire-*`) : Destroy refusé en survie (statut 60), accepté en créatif.
#[test]
fn destroy_is_creative_only_like_bds() {
    let destroy = |stack_id| StackRequestAction::Destroy {
        count: 16,
        source: hotbar(1, stack_id),
    };
    let (outcome, inv, status) = run_single_action(destroy, false);
    assert!(!outcome.accepted);
    assert_eq!(status, ItemStackResponse::RESULT_CANNOT_DESTROY_ITEM);
    assert_eq!(inv.slots[1].item.count, 16);
    let (outcome, inv, _) = run_single_action(destroy, true);
    assert!(outcome.accepted);
    assert!(inv.slots[1].item.is_air());
}

/// BDS 1.26.66.1 (suite survie-combat, harnais armure) : un plastron enfilé par une demande de pile
/// repart dans un InventorySlot de la fenêtre 120 (case 1), avant la réponse.
/// BDS 1.26.66.1 renvoie une case d'armure posée par `/replaceitem` en un seul InventorySlot.
#[test]
fn armor_slot_set_by_the_server_is_sent_once() {
    let mut mgr = InventoryManager::new();
    let mut inv = crate::inventory::PlayerInventory::new();
    let helmet = crate::item_registry::network_id("minecraft:iron_helmet").unwrap();
    mgr.set_slot(&mut inv, InvKey::Armor, 0, ItemStack::new(helmet, 1, 0));
    let out = mgr.flush_pending_updates(&inv);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, packet_id::INVENTORY_SLOT);
}

#[test]
fn taking_bound_armor_requires_creative() {
    use crate::enchantments::{add_enchantment, EnchantmentInstance};

    let mut manager = InventoryManager::new();
    let mut inventory = PlayerInventory::new();
    let helmet_id = crate::item_registry::required_item_id("minecraft:iron_helmet");
    let mut helmet = ItemStack::new(helmet_id, 1, 0);
    add_enchantment(
        &mut helmet,
        EnchantmentInstance::new(EnchantmentKind::BindingCurse, 1),
    );
    manager.set_slot(&mut inventory, InvKey::Armor, 0, helmet);
    let _ = manager.flush_pending_updates(&inventory);
    let request = ItemStackRequest {
        request_id: -1,
        actions: vec![StackRequestAction::Take {
            count: 1,
            source: SlotInfo {
                container_id: ui_id::ARMOR,
                slot_id: 0,
                stack_id: manager.stack_id_of(InvKey::Armor, 0),
                dynamic_id: None,
            },
            destination: SlotInfo {
                container_id: ui_id::HOTBAR,
                slot_id: 2,
                stack_id: 0,
                dynamic_id: None,
            },
        }],
        filter_strings: Vec::new(),
    };
    let mut context = crate::station::CraftContext::default();
    let outcome = manager.process_item_stack_request(&mut inventory, &request, &mut context);
    assert!(!outcome.accepted);
    assert_eq!(
        outcome.packets[0].1[1],
        ItemStackResponse::RESULT_CANNOT_REMOVE_ITEM
    );
    assert_eq!(inventory.armor[0].item.id, helmet_id);
    assert!(inventory.slots[2].item.is_air());

    context.creative = true;
    let outcome = manager.process_item_stack_request(&mut inventory, &request, &mut context);
    assert!(outcome.accepted);
    assert!(inventory.armor[0].item.is_air());
    assert_eq!(inventory.slots[2].item.id, helmet_id);
}

#[test]
fn armor_slot_changed_by_a_request_is_sent_back() {
    let mut mgr = InventoryManager::new();
    let mut inv = crate::inventory::PlayerInventory::new();
    let chestplate = crate::item_registry::network_id("minecraft:iron_chestplate").unwrap();
    mgr.set_slot(&mut inv, InvKey::Main, 1, ItemStack::new(chestplate, 1, 0));
    let _ = mgr.flush_pending_updates(&inv);
    let stack_id = mgr.stack_id_of(InvKey::Main, 1);
    let request = ItemStackRequest {
        request_id: -1,
        actions: vec![StackRequestAction::Place {
            count: 1,
            source: SlotInfo {
                container_id: ui_id::HOTBAR,
                slot_id: 1,
                stack_id,
                dynamic_id: None,
            },
            destination: SlotInfo {
                container_id: ui_id::ARMOR,
                slot_id: 1,
                stack_id: 0,
                dynamic_id: None,
            },
        }],
        filter_strings: Vec::new(),
    };
    let outcome = mgr.process_item_stack_request(
        &mut inv,
        &request,
        &mut crate::station::CraftContext::default(),
    );
    assert!(outcome.accepted);
    assert_eq!(inv.armor[1].item.id, chestplate);
    let ids: Vec<u32> = outcome.packets.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        vec![packet_id::INVENTORY_SLOT, packet_id::ITEM_STACK_RESPONSE]
    );
    let mut reader = mc_rs_proto::io::ProtoReader::new(&outcome.packets[0].1);
    assert_eq!(reader.read_var_u32().unwrap(), container_ids::ARMOR as u32);
    assert_eq!(reader.read_var_u32().unwrap(), 1);
}

/// PMMP `openWindowDeferred` : un second E-key pendant que le premier a
/// enregistré son windowId dynamique déclenche un close + re-ouverture.
/// Le second ContainerOpen est différé jusqu'au ACK du close.
#[test]
fn second_e_key_triggers_close_and_defers_open() {
    let mut mgr = InventoryManager::new();
    let mut out = PacketOut::new();
    mgr.on_client_open_main_inventory([0, 201, 0], &mut out);
    let open_count_1 = out
        .iter()
        .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
        .count();
    assert_eq!(open_count_1, 1);

    out.clear();
    mgr.on_client_open_main_inventory([0, 201, 0], &mut out);
    // Ici PMMP envoie un ContainerClose (pour la window précédente), et diffère l'open
    let close_count = out
        .iter()
        .filter(|(pid, _)| *pid == packet_id::CONTAINER_CLOSE)
        .count();
    let open_count_2 = out
        .iter()
        .filter(|(pid, _)| *pid == packet_id::CONTAINER_OPEN)
        .count();
    assert_eq!(
        close_count, 1,
        "should emit ContainerClose for previous window"
    );
    assert_eq!(open_count_2, 0, "second open is deferred until close ack");
    assert!(matches!(
        mgr.pending_open,
        Some(PendingOpen::MainInventory(_))
    ));
}
