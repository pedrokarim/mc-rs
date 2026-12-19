//! PlayerAuthInput with the inventory transactions and item stack requests it carries.

use super::*;

// ── PlayerAuthInput (C→S, 0x90) ──

/// Block action from PlayerAuthInput.
pub struct BlockAction {
    pub action_type: i32,
    pub position: [i32; 3],
    pub face: i32,
}

/// Item interaction data from PlayerAuthInput (UseItemTransactionData).
#[derive(Clone, Debug)]
pub struct ItemInteractionData {
    /// 0 = CLICK_BLOCK, 1 = CLICK_AIR, 2 = BREAK_BLOCK, 3 = USE_AS_ATTACK
    /// (VarInt32 zigzag sur le fil).
    pub action_type: u32,
    pub block_position: [i32; 3],
    /// Face cliquée (u8 sur le fil ; 255 est rendu comme -1, la valeur
    /// « aucune face » des versions où le champ était un VarInt signé).
    pub face: i32,
    pub hotbar_slot: i32,
    /// Main utilisée (`HandSlot` : 0 = main principale, 1 = main secondaire ;
    /// ajouté en 2193).
    pub hand: u8,
    pub player_position: [f32; 3],
    pub click_position: [f32; 3],
    pub block_runtime_id: u32,
    pub client_prediction: u32,
}

/// Slot info from ItemStackRequest actions.
#[derive(Clone, Debug, Default)]
pub struct SlotInfo {
    pub container_id: u8,
    /// Dynamic container number (`FullContainerName`): a bundle's `bundle_id` for container 63.
    pub dynamic_id: Option<u32>,
    pub slot_id: u8,
    pub stack_id: i32,
}

/// A single action in an ItemStackRequest.
#[derive(Clone, Debug)]
pub enum StackRequestAction {
    /// Take/Place: move `count` items from source to destination.
    Take {
        count: u8,
        source: SlotInfo,
        destination: SlotInfo,
    },
    Place {
        count: u8,
        source: SlotInfo,
        destination: SlotInfo,
    },
    /// Échange complet de deux slots (pas de quantité sur le fil).
    Swap {
        source: SlotInfo,
        destination: SlotInfo,
    },
    Drop {
        count: u8,
        source: SlotInfo,
    },
    Destroy {
        count: u8,
        source: SlotInfo,
    },
    /// Consommation d'un ingrédient de craft (PMMP
    /// `CraftingConsumeInputStackRequestAction`).
    Consume {
        count: u8,
        source: SlotInfo,
    },
    /// Choix du résultat à produire pour une recette à sorties multiples
    /// (PMMP `CraftingCreateSpecificResultStackRequestAction`).
    Create {
        results_slot: u8,
    },
    /// Décrément durabilité côté serveur quand le client casse un bloc.
    /// PMMP `MineBlockStackRequestAction`. Sans gestion durabilité, on
    /// se contente d'ack pour ne pas resync.
    MineBlock {
        hotbar_slot: i32,
        predicted_durability: i32,
        network_stack_id: i32,
    },
    /// Créatif : le client demande un item du creative inventory.
    /// PMMP `CreativeCreateStackRequestAction`.
    CraftCreative {
        creative_item_network_id: u32,
    },
    /// PMMP `CraftRecipeStackRequestAction` (action_type=12).
    /// Le client envoie le recipe_id (que le serveur a annoncé via
    /// CraftingDataPacket) + `times` = nombre de fois qu'on souhaite craft.
    CraftRecipe {
        recipe_id: u32,
        times: u8,
    },
    /// `CraftRecipeAuto` (action_type=13) : recipe + times + ingredients
    /// list. Utilisé par le recipe book quand le joueur a coché
    /// "auto-craft from inventory".
    CraftRecipeAuto {
        recipe_id: u32,
        times: u8,
    },
    /// Résultats de craft annoncés par le client, sans usage côté serveur
    /// (PMMP `DeprecatedCraftingResultsStackRequestAction` : « no obvious use »).
    CraftResultsDeprecated,
    /// Paiement de la balise : effets choisis (identifiants d'effet, 0 pour aucun).
    /// gophertunnel `BeaconPaymentStackRequestAction`.
    BeaconPayment {
        primary: i32,
        secondary: i32,
    },
    /// Recette à entrée de texte : enclume (renommage), table de cartographie.
    /// `filter_string_index` désigne la chaîne de `ItemStackRequest::filter_strings`
    /// (-1 sans texte). gophertunnel `CraftRecipeOptionalStackRequestAction`.
    CraftRecipeOptional {
        recipe_id: u32,
        filter_string_index: i32,
    },
    /// Meule : coût annoncé par le client (expérience rendue).
    /// gophertunnel `CraftGrindstoneRecipeStackRequestAction`.
    CraftGrindstone {
        recipe_id: i32,
        times: u8,
        cost: i32,
    },
    /// Métier à tisser : motif de bannière choisi.
    /// gophertunnel `CraftLoomRecipeStackRequestAction`.
    CraftLoom {
        pattern: String,
        times: u8,
    },
    /// Actions décodées mais non gérées (identifiant legacy de l'action).
    Unknown(u8),
}

/// Identifiants legacy des actions ItemStackRequest (PMMP
/// `ItemStackRequestActionType`, gophertunnel `StackRequestAction*`).
pub(super) mod stack_request_action_id {
    pub const TAKE: u8 = 0;
    pub const PLACE: u8 = 1;
    pub const SWAP: u8 = 2;
    pub const DROP: u8 = 3;
    pub const DESTROY: u8 = 4;
    pub const CONSUME: u8 = 5;
    pub const CREATE: u8 = 6;
    // 7 (PlaceInContainer) et 8 (TakeOutContainer) ne sont jamais envoyés et
    // n'ont pas de variante Cereal.
    pub const LAB_TABLE_COMBINE: u8 = 9;
    pub const BEACON_PAYMENT: u8 = 10;
    pub const MINE_BLOCK: u8 = 11;
    pub const CRAFT_RECIPE: u8 = 12;
    pub const CRAFT_RECIPE_AUTO: u8 = 13;
    pub const CRAFT_CREATIVE: u8 = 14;
    pub const CRAFT_RECIPE_OPTIONAL: u8 = 15;
    pub const CRAFT_GRINDSTONE: u8 = 16;
    pub const CRAFT_LOOM: u8 = 17;
    /// Presse à disques : `CraftReservedAction` en 2225, renommée
    /// `CraftDiscPress` en 2259 sans changer de format (schéma
    /// `ItemStackRequestActionType.json`, note Mojang `r26u7/us_1698992`).
    pub const CRAFT_DISC_PRESS: u8 = 18;
    pub const CRAFT_NON_IMPLEMENTED: u8 = 19;
    pub const CRAFT_RESULTS_DEPRECATED: u8 = 20;
}

/// Index de variante Cereal → identifiant legacy : la liste des variantes
/// omet les deux actions conteneur (7 et 8), d'où le décalage de 2 au-delà
/// de CREATE (gophertunnel `stackRequestActionVariant`).
pub(super) fn stack_request_action_from_variant(variant: u32) -> Result<u8, ProtoReadError> {
    match variant {
        0..=6 => Ok(variant as u8),
        7..=18 => Ok(variant as u8 + 2),
        _ => Err(ProtoReadError::InvalidValue {
            what: "stack request action variant",
            value: i64::from(variant),
        }),
    }
}

/// An ItemStackRequest decoded from PlayerAuthInput.
#[derive(Clone, Debug)]
pub struct ItemStackRequest {
    pub request_id: i32,
    pub actions: Vec<StackRequestAction>,
    /// Textes saisis par le joueur (nom donné à l'enclume…), désignés par
    /// `CraftRecipeOptional::filter_string_index`.
    pub filter_strings: Vec<String>,
}

/// Player movement and input.
pub struct PlayerAuthInput {
    pub pitch: f32,
    pub yaw: f32,
    pub position: [f32; 3],
    pub move_vec_x: f32,
    pub move_vec_z: f32,
    pub head_yaw: f32,
    /// Bitset brut des PlayerAuthInputFlags — exposé pour diag côté server
    /// (ex: vérifier si PERFORM_ITEM_INTERACTION=34 est bien set au placement).
    pub input_flags: u128,
    /// Client input tick, echoed by the server in the packets that relate to this input
    /// (`PlayerInputTick` in the Mojang schema).
    pub tick: u64,
    /// Movement the client predicted for this tick (gophertunnel `Delta`).
    pub delta: [f32; 3],
    pub block_actions: Vec<BlockAction>,
    pub item_interaction: Option<ItemInteractionData>,
    pub item_stack_request: Option<ItemStackRequest>,
    /// Rotation du véhicule prédit par le client (degrés), présente quand il
    /// conduit (gophertunnel `VehicleRotation`).
    pub vehicle_rotation: Option<[f32; 2]>,
    /// Identifiant unique du véhicule que le client simule lui-même
    /// (gophertunnel `ClientPredictedVehicle`).
    pub client_predicted_vehicle: Option<i64>,
    /// Move vector of the analogue input (`AnalogMoveVector`), the only one BDS 1.26.70.3 moves the player with;
    /// `None` when the end of the packet could not be read.
    pub analogue_move_vector: Option<[f32; 2]>,
    /// Erreur rencontrée dans les blocs optionnels qui suivent le mouvement :
    /// le mouvement reste exploitable, le reste du paquet est abandonné.
    pub trailing_error: Option<String>,
}

/// Container/slot resync hint carried by InventoryTransaction when request_id != 0.
#[derive(Clone, Debug)]
pub struct InventoryTransactionChangedSlots {
    pub container_id: u8,
    pub changed_slots: Vec<u8>,
}

/// A single low-level inventory action from InventoryTransaction.
#[derive(Clone, Debug)]
pub struct NetworkInventoryAction {
    pub source_type: u32,
    pub window_id: Option<i32>,
    pub source_flags: Option<u32>,
    pub inventory_slot: u32,
    pub old_item: ItemStackWrapper,
    pub new_item: ItemStackWrapper,
}

/// InventoryTransaction payload variants we care about server-side.
#[derive(Clone, Debug)]
pub enum InventoryTransactionData {
    Normal {
        actions: Vec<NetworkInventoryAction>,
    },
    Mismatch {
        actions: Vec<NetworkInventoryAction>,
    },
    UseItem {
        actions: Vec<NetworkInventoryAction>,
        data: ItemInteractionData,
    },
    UseItemOnEntity {
        actions: Vec<NetworkInventoryAction>,
        actor_runtime_id: u64,
        action_type: u32,
        hotbar_slot: i32,
        /// `HandSlot` (2225) : 0 main principale, 1 main secondaire.
        hand: u8,
        item_in_hand: ItemStackWrapper,
        player_position: [f32; 3],
        click_position: [f32; 3],
    },
    ReleaseItem {
        actions: Vec<NetworkInventoryAction>,
        action_type: u32,
        hotbar_slot: i32,
        item_in_hand: ItemStackWrapper,
        head_position: [f32; 3],
        /// `HandSlot` (2225) : 0 main principale, 1 main secondaire.
        hand: u8,
    },
    Unknown {
        transaction_type: u32,
        actions: Vec<NetworkInventoryAction>,
        remaining_data: Vec<u8>,
    },
}

/// InventoryTransaction packet (0x1E).
#[derive(Clone, Debug)]
pub struct InventoryTransaction {
    pub request_id: i32,
    pub changed_slots: Vec<InventoryTransactionChangedSlots>,
    pub data: InventoryTransactionData,
}

/// Lit les drapeaux PlayerAuthInput : liste des identifiants de drapeaux
/// actifs (VarInt32 zigzag, 0 à 65), sans booléen de présence depuis 2193.
/// Réf : gophertunnel `input_flags.go` `InputFlagList`, CloudburstProtocol
/// `PlayerAuthInputSerializer_v2193` (`readInputData`).
pub(super) fn read_input_flags(reader: &mut ProtoReader) -> Result<u128, ProtoReadError> {
    let count = read_count(reader, "player auth input flags", INPUT_FLAG_COUNT)?;
    let mut flags: u128 = 0;
    for _ in 0..count {
        let id = reader.read_var_i32()?;
        if !(0..INPUT_FLAG_COUNT as i32).contains(&id) {
            return Err(ProtoReadError::InvalidValue {
                what: "player auth input flag",
                value: i64::from(id),
            });
        }
        flags |= 1u128 << id;
    }
    Ok(flags)
}

/// Décode un `NetworkItemStackDescriptor` (protocole 2168+) : `i16` id,
/// `u16` count, VarUInt32 aux, net id optionnel (booléen + VarInt32 unique,
/// plus d'index de variante), VarUInt32 block runtime id, user data.
/// Réf : gophertunnel `reader.go` `ItemInstance`, schéma Mojang
/// `cerealizer_NetworkItemStackDescriptor___SerializedData.json`.
pub fn decode_network_item_stack_descriptor(
    reader: &mut ProtoReader,
) -> Result<ItemStackWrapper, ProtoReadError> {
    let id = i32::from(reader.read_i16_le()?);
    let count = reader.read_u16_le()?;
    let meta = reader.read_var_u32()?;
    let stack_id = if reader.read_bool()? {
        reader.read_var_i32()?
    } else {
        0
    };
    let block_runtime_id = reader.read_var_u32()? as i32;
    let extra_data = reader.read_byte_array()?;
    if id == 0 {
        return Ok(ItemStackWrapper::air());
    }
    Ok(ItemStackWrapper::new(
        ItemStack {
            id,
            count,
            meta,
            block_runtime_id,
            extra_data,
        },
        stack_id,
    ))
}

/// Decode a NetworkInventoryAction : source, identifiant de fenêtre et
/// drapeaux optionnels, puis deux descripteurs d'item.
/// Réf : gophertunnel `inventory.go` `InventoryAction.Marshal`,
/// CloudburstProtocol `BedrockCodecHelper_v2193::readSource`.
pub(super) fn decode_network_inventory_action(
    reader: &mut ProtoReader,
) -> Result<NetworkInventoryAction, ProtoReadError> {
    let source_type = reader.read_var_u32()?;
    let window_id = read_optional(reader, |r| r.read_i8())?.map(i32::from);
    let source_flags = read_optional(reader, |r| r.read_var_u32())?;
    let inventory_slot = reader.read_var_u32()?;
    let old_item = decode_network_item_stack_descriptor(reader)?;
    let new_item = decode_network_item_stack_descriptor(reader)?;

    Ok(NetworkInventoryAction {
        source_type,
        window_id,
        source_flags,
        inventory_slot,
        old_item,
        new_item,
    })
}

pub(super) fn decode_inventory_actions(
    reader: &mut ProtoReader,
) -> Result<Vec<NetworkInventoryAction>, ProtoReadError> {
    let action_count = read_count(reader, "inventory actions", MAX_ACTIONS)?;
    let mut actions = Vec::with_capacity(action_count as usize);
    for _ in 0..action_count {
        actions.push(decode_network_inventory_action(reader)?);
    }
    Ok(actions)
}

/// Liste `LegacySetSlot` : conteneur (u8) + slots (tableau d'octets).
pub(super) fn decode_changed_slots_hack(
    reader: &mut ProtoReader,
) -> Result<Vec<InventoryTransactionChangedSlots>, ProtoReadError> {
    let changed_slots_count = read_count(reader, "legacy set item slots", MAX_LIST_LENGTH)?;
    let mut changed_slots = Vec::with_capacity(changed_slots_count as usize);
    for _ in 0..changed_slots_count {
        let container_id = reader.read_u8()?;
        let slots = reader.read_byte_array()?;
        changed_slots.push(InventoryTransactionChangedSlots {
            container_id,
            changed_slots: slots,
        });
    }
    Ok(changed_slots)
}

/// Données d'une transaction UseItem (partagées entre InventoryTransaction et
/// PlayerAuthInput). Réf : gophertunnel `inventory.go`
/// `UseItemTransactionData.Marshal`, schéma `ItemUseInventoryTransaction.json`
/// (main utilisée après le slot de barre rapide depuis 2193).
pub(super) fn decode_use_item_transaction_data(
    reader: &mut ProtoReader,
) -> Result<ItemInteractionData, ProtoReadError> {
    let action_type = reader.read_var_i32()? as u32;
    let _trigger_type = reader.read_u8()?;

    // Bedrock `BlockPosition` = 3 VarInt SIGNED (PMMP CommonTypes::getBlockPosition
    // + gophertunnel BlockPos).
    let bx = reader.read_var_i32()?;
    let by = reader.read_var_i32()?;
    let bz = reader.read_var_i32()?;

    let face = i32::from(reader.read_u8()? as i8);
    let hotbar_slot = reader.read_var_i32()?;
    let hand = reader.read_u8()?;

    let _held_item = decode_network_item_stack_descriptor(reader)?;

    let player_position = read_vec3(reader)?;
    let click_position = read_vec3(reader)?;

    let block_runtime_id = reader.read_var_u32()?;
    let client_prediction = u32::from(reader.read_u8()?);
    let _client_cooldown_state = reader.read_u8()?;

    Ok(ItemInteractionData {
        action_type,
        block_position: [bx, by, bz],
        face,
        hotbar_slot,
        hand,
        player_position,
        click_position,
        block_runtime_id,
        client_prediction,
    })
}

pub(super) fn read_vec3(reader: &mut ProtoReader) -> Result<[f32; 3], ProtoReadError> {
    Ok([
        reader.read_f32_le()?,
        reader.read_f32_le()?,
        reader.read_f32_le()?,
    ])
}

pub(super) fn decode_use_item_on_entity_transaction_data(
    reader: &mut ProtoReader,
    actions: Vec<NetworkInventoryAction>,
) -> Result<InventoryTransactionData, ProtoReadError> {
    let actor_runtime_id = reader.read_var_u64()?;
    let action_type = reader.read_var_i32()? as u32;
    let hotbar_slot = reader.read_var_i32()?;
    // Protocole 2225 : main utilisée (`HandSlot`, u8) entre le slot et l'item.
    // Schéma `ItemUseOnActorInventoryTransaction.json`, gophertunnel
    // `UseItemOnEntityTransactionData`, CloudburstProtocol
    // `InventoryTransactionSerializer_v2225::readItemUseOnEntity`.
    let hand = reader.read_u8()?;
    let item_in_hand = decode_network_item_stack_descriptor(reader)?;
    let player_position = read_vec3(reader)?;
    let click_position = read_vec3(reader)?;
    Ok(InventoryTransactionData::UseItemOnEntity {
        actions,
        actor_runtime_id,
        action_type,
        hotbar_slot,
        hand,
        item_in_hand,
        player_position,
        click_position,
    })
}

pub(super) fn decode_release_item_transaction_data(
    reader: &mut ProtoReader,
    actions: Vec<NetworkInventoryAction>,
) -> Result<InventoryTransactionData, ProtoReadError> {
    let action_type = reader.read_var_i32()? as u32;
    let hotbar_slot = reader.read_var_i32()?;
    let item_in_hand = decode_network_item_stack_descriptor(reader)?;
    let head_position = read_vec3(reader)?;
    // Protocole 2225 : main (`HandSlot`, u8) en fin de transaction. Schéma
    // `ItemReleaseInventoryTransaction.json`, gophertunnel
    // `ReleaseItemTransactionData`, CloudburstProtocol
    // `InventoryTransactionSerializer_v2225::readItemRelease`.
    let hand = reader.read_u8()?;
    Ok(InventoryTransactionData::ReleaseItem {
        actions,
        action_type,
        hotbar_slot,
        item_in_hand,
        head_position,
        hand,
    })
}

impl InventoryTransaction {
    /// Réf : gophertunnel `packet/inventory_transaction.go`, PMMP
    /// `InventoryTransactionPacket::decodePayload`, CloudburstProtocol
    /// `InventoryTransactionSerializer_v2193` : depuis 2193, le type et les
    /// actions ne sont plus précédés d'un booléen de présence.
    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let request_id = reader.read_var_i32()?;
        let changed_slots = if reader.read_bool()? {
            decode_changed_slots_hack(reader)?
        } else {
            Vec::new()
        };

        let transaction_type = reader.read_var_u32()?;
        let actions = decode_inventory_actions(reader)?;

        let data = match transaction_type {
            0 => InventoryTransactionData::Normal { actions },
            1 => InventoryTransactionData::Mismatch { actions },
            2 => InventoryTransactionData::UseItem {
                actions,
                data: decode_use_item_transaction_data(reader)?,
            },
            3 => decode_use_item_on_entity_transaction_data(reader, actions)?,
            4 => decode_release_item_transaction_data(reader, actions)?,
            _ => InventoryTransactionData::Unknown {
                transaction_type,
                actions,
                remaining_data: reader.read_remaining(),
            },
        };

        Ok(Self {
            request_id,
            changed_slots,
            data,
        })
    }
}

/// Transaction UseItem « empaquetée » de PlayerAuthInput
/// (`PackedItemUseLegacyInventoryTransaction`, gophertunnel `reader.go`
/// `PlayerInventoryAction`) : les actions sont une liste simple depuis 2193.
pub(super) fn decode_item_interaction(
    reader: &mut ProtoReader,
) -> Result<ItemInteractionData, ProtoReadError> {
    let _legacy_request_id = reader.read_var_i32()?;
    if reader.read_bool()? {
        let _ = decode_changed_slots_hack(reader)?;
    }
    let _ = decode_inventory_actions(reader)?;
    decode_use_item_transaction_data(reader)
}

/// Read a SlotInfo : FullContainerName (u8 + u32 optionnel), slot, puis net id
/// en `i32` LE fixe (gophertunnel `item_stack.go` `StackReqSlotInfo`,
/// CloudburstProtocol `BedrockCodecHelper_v2168`).
pub(super) fn read_slot_info(reader: &mut ProtoReader) -> Result<SlotInfo, ProtoReadError> {
    let container_id = reader.read_u8()?;
    let dynamic_id = if reader.read_bool()? {
        Some(reader.read_u32_le()?)
    } else {
        None
    };
    let slot_id = reader.read_u8()?;
    let stack_id = reader.read_i32_le()?;
    Ok(SlotInfo {
        container_id,
        dynamic_id,
        slot_id,
        stack_id,
    })
}

/// Ingrédient d'une action CraftRecipeAuto : variante (0 vide, 1 nom,
/// 2 Molang, 3 tag), type legacy (même valeur), corps, puis `u16` quantité.
/// Réf : gophertunnel `item_descriptor.go` `StackRequestItemDescriptorCount`.
pub(super) fn skip_stack_request_ingredient(
    reader: &mut ProtoReader,
) -> Result<(), ProtoReadError> {
    let variant = reader.read_var_u32()?;
    let _descriptor_type = reader.read_u8()?;
    match variant {
        0 => {}
        1 => {
            let _name = reader.read_string()?;
            let _aux = reader.read_var_i32()?;
        }
        2 => {
            let _expression = reader.read_string()?;
            let _version = reader.read_i16_le()?;
        }
        3 => {
            let _tag = reader.read_string()?;
        }
        other => {
            return Err(ProtoReadError::InvalidValue {
                what: "stack request ingredient descriptor",
                value: i64::from(other),
            })
        }
    }
    let _count = reader.read_u16_le()?;
    Ok(())
}

/// Item d'une action CraftResultsDeprecated : descripteur par nom (variante
/// 0 vide ou 1 nom + aux), `i16` count, VarUInt32 block runtime id, user data.
/// Réf : gophertunnel `reader.go` `StackRequestItem`.
pub(super) fn skip_stack_request_item(reader: &mut ProtoReader) -> Result<(), ProtoReadError> {
    let variant = reader.read_var_u32()?;
    let _legacy_variant = reader.read_u8()?;
    match variant {
        0 => {}
        1 => {
            let _identifier = reader.read_string()?;
            let _aux = reader.read_var_i32()?;
        }
        other => {
            return Err(ProtoReadError::InvalidValue {
                what: "stack request item descriptor",
                value: i64::from(other),
            })
        }
    }
    let _count = reader.read_i16_le()?;
    let _block_runtime_id = reader.read_var_u32()?;
    let _user_data = reader.read_byte_array()?;
    Ok(())
}

/// Décode une action : index de variante Cereal (VarUInt32), identifiant
/// legacy (u8, ignoré comme chez gophertunnel et CloudburstProtocol), corps.
/// Tous les corps sont lus, y compris ceux des actions non gérées, pour que
/// les actions suivantes et les chaînes de filtre restent alignées.
pub(super) fn decode_stack_request_action(
    reader: &mut ProtoReader,
) -> Result<StackRequestAction, ProtoReadError> {
    use stack_request_action_id as id;

    let action_id = stack_request_action_from_variant(reader.read_var_u32()?)?;
    let _legacy_id = reader.read_u8()?;
    let action = match action_id {
        id::TAKE | id::PLACE => {
            let count = reader.read_u8()?;
            let source = read_slot_info(reader)?;
            let destination = read_slot_info(reader)?;
            if action_id == id::TAKE {
                StackRequestAction::Take {
                    count,
                    source,
                    destination,
                }
            } else {
                StackRequestAction::Place {
                    count,
                    source,
                    destination,
                }
            }
        }
        id::SWAP => StackRequestAction::Swap {
            source: read_slot_info(reader)?,
            destination: read_slot_info(reader)?,
        },
        id::DROP => {
            let count = reader.read_u8()?;
            let source = read_slot_info(reader)?;
            let _randomly = reader.read_bool()?;
            StackRequestAction::Drop { count, source }
        }
        id::DESTROY => StackRequestAction::Destroy {
            count: reader.read_u8()?,
            source: read_slot_info(reader)?,
        },
        id::CONSUME => StackRequestAction::Consume {
            count: reader.read_u8()?,
            source: read_slot_info(reader)?,
        },
        id::CREATE => StackRequestAction::Create {
            results_slot: reader.read_u8()?,
        },
        id::LAB_TABLE_COMBINE => StackRequestAction::Unknown(action_id),
        id::BEACON_PAYMENT => StackRequestAction::BeaconPayment {
            primary: reader.read_var_i32()?,
            secondary: reader.read_var_i32()?,
        },
        id::MINE_BLOCK => StackRequestAction::MineBlock {
            hotbar_slot: reader.read_var_i32()?,
            predicted_durability: reader.read_var_i32()?,
            network_stack_id: reader.read_i32_le()?,
        },
        id::CRAFT_RECIPE => StackRequestAction::CraftRecipe {
            recipe_id: reader.read_var_u32()?,
            times: reader.read_u8()?,
        },
        id::CRAFT_RECIPE_AUTO => {
            let recipe_id = reader.read_var_u32()?;
            let times = reader.read_u8()?;
            let ingredient_count = read_count(reader, "auto craft ingredients", MAX_LIST_LENGTH)?;
            for _ in 0..ingredient_count {
                skip_stack_request_ingredient(reader)?;
            }
            StackRequestAction::CraftRecipeAuto { recipe_id, times }
        }
        id::CRAFT_CREATIVE => {
            let creative_item_network_id = reader.read_var_u32()?;
            let _repetitions = reader.read_u8()?;
            StackRequestAction::CraftCreative {
                creative_item_network_id,
            }
        }
        id::CRAFT_RECIPE_OPTIONAL => StackRequestAction::CraftRecipeOptional {
            recipe_id: reader.read_var_u32()?,
            filter_string_index: reader.read_i32_le()?,
        },
        id::CRAFT_GRINDSTONE => StackRequestAction::CraftGrindstone {
            recipe_id: reader.read_i32_le()?,
            times: reader.read_u8()?,
            cost: reader.read_var_i32()?,
        },
        id::CRAFT_LOOM => StackRequestAction::CraftLoom {
            pattern: reader.read_string()?,
            times: reader.read_u8()?,
        },
        // Presse à disques : piste choisie (chaîne) puis nombre de
        // fabrications (u8). Schéma `ItemStackRequestCraftDiscPressAction.json`.
        // La presse à disques n'est plus dans la palette 1.26.70 : la requête
        // est refusée, comme chez dragonfly.
        id::CRAFT_DISC_PRESS => {
            let _track_sound_event = reader.read_string()?;
            let _num_crafts = reader.read_u8()?;
            StackRequestAction::Unknown(action_id)
        }
        id::CRAFT_NON_IMPLEMENTED => StackRequestAction::Unknown(action_id),
        id::CRAFT_RESULTS_DEPRECATED => {
            let item_count = read_count(reader, "craft results", MAX_LIST_LENGTH)?;
            for _ in 0..item_count {
                skip_stack_request_item(reader)?;
            }
            let _times_crafted = reader.read_u8()?;
            StackRequestAction::CraftResultsDeprecated
        }
        other => StackRequestAction::Unknown(other),
    };
    Ok(action)
}

/// Decode an ItemStackRequest. Réf : gophertunnel `item_stack.go`
/// `ItemStackRequest.Marshal`, schéma `ItemStackRequest.json`.
pub(super) fn decode_item_stack_request(
    reader: &mut ProtoReader,
) -> Result<ItemStackRequest, ProtoReadError> {
    let request_id = reader.read_var_i32()?;
    let action_count = read_count(reader, "stack request actions", MAX_ACTIONS)?;
    let mut actions = Vec::with_capacity(action_count as usize);
    for _ in 0..action_count {
        actions.push(decode_stack_request_action(reader)?);
    }

    let filter_count = read_count(reader, "stack request filter strings", MAX_LIST_LENGTH)?;
    let mut filter_strings = Vec::with_capacity(filter_count as usize);
    for _ in 0..filter_count {
        filter_strings.push(reader.read_string()?);
    }
    let _filter_cause = reader.read_i32_le()?;

    Ok(ItemStackRequest {
        request_id,
        actions,
        filter_strings,
    })
}

/// Actions de bloc : position et face toujours présentes depuis 2168
/// (gophertunnel `player.go` `PlayerBlockAction.Marshal`).
pub(super) fn decode_block_actions(
    reader: &mut ProtoReader,
) -> Result<Vec<BlockAction>, ProtoReadError> {
    let count = read_count(reader, "player block actions", MAX_ACTIONS)?;
    let mut block_actions = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let action_type = reader.read_var_i32()?;
        let bx = reader.read_var_i32()?;
        let by = reader.read_var_i32()?;
        let bz = reader.read_var_i32()?;
        let face = reader.read_var_i32()?;
        block_actions.push(BlockAction {
            action_type,
            position: [bx, by, bz],
            face,
        });
    }
    Ok(block_actions)
}

/// Blocs optionnels qui suivent le mouvement dans PlayerAuthInput.
pub(super) struct PlayerAuthInputTail {
    item_interaction: Option<ItemInteractionData>,
    item_stack_request: Option<ItemStackRequest>,
    block_actions: Vec<BlockAction>,
    vehicle_rotation: Option<[f32; 2]>,
    client_predicted_vehicle: Option<i64>,
    analogue_move_vector: Option<[f32; 2]>,
}

/// Order since 2193 (gophertunnel `packet/player_auth_input.go` `Marshal`, CloudburstProtocol
/// `PlayerAuthInputSerializer_v2193`, unchanged up to 2259): five single optionals (UseItem transaction,
/// ItemStackRequest, block actions, vehicle rotation, predicted vehicle), whose presence is carried by their
/// booleans and no longer by the flags, then the analogue move vector, the camera orientation and the raw move
/// vector; the last two are read and dropped.
pub(super) fn decode_player_auth_input_tail(
    reader: &mut ProtoReader,
) -> Result<PlayerAuthInputTail, ProtoReadError> {
    let item_interaction = read_optional(reader, decode_item_interaction)?;
    let item_stack_request = read_optional(reader, decode_item_stack_request)?;
    let block_actions = read_optional(reader, decode_block_actions)?.unwrap_or_default();
    let vehicle_rotation = read_optional(reader, |r| Ok([r.read_f32_le()?, r.read_f32_le()?]))?;
    let client_predicted_vehicle = read_optional(reader, |r| r.read_var_i64())?;
    let analogue_move_vector = [reader.read_f32_le()?, reader.read_f32_le()?];
    let _camera_orientation = read_vec3(reader)?;
    let _raw_move_vector = [reader.read_f32_le()?, reader.read_f32_le()?];
    Ok(PlayerAuthInputTail {
        item_interaction,
        item_stack_request,
        block_actions,
        vehicle_rotation,
        client_predicted_vehicle,
        analogue_move_vector: Some(analogue_move_vector),
    })
}

impl PlayerAuthInput {
    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let pitch = reader.read_f32_le()?;
        let yaw = reader.read_f32_le()?;
        let pos_x = reader.read_f32_le()?;
        let pos_y = reader.read_f32_le()?;
        let pos_z = reader.read_f32_le()?;
        let move_vec_x = reader.read_f32_le()?;
        let move_vec_z = reader.read_f32_le()?;
        let head_yaw = reader.read_f32_le()?;

        let input_flags = read_input_flags(reader)?;

        let _input_mode = reader.read_var_u32()?;
        let _play_mode = reader.read_var_u32()?;
        let _interaction_model = reader.read_var_i32()?;
        let _interact_rot_x = reader.read_f32_le()?;
        let _interact_rot_y = reader.read_f32_le()?;
        let tick = reader.read_var_u64()?;
        let delta = read_vec3(reader)?;

        let (tail, trailing_error) = match decode_player_auth_input_tail(reader) {
            Ok(tail) => (tail, None),
            Err(e) => (
                PlayerAuthInputTail {
                    item_interaction: None,
                    item_stack_request: None,
                    block_actions: Vec::new(),
                    vehicle_rotation: None,
                    client_predicted_vehicle: None,
                    analogue_move_vector: None,
                },
                Some(e.to_string()),
            ),
        };

        Ok(Self {
            pitch,
            yaw,
            position: [pos_x, pos_y, pos_z],
            move_vec_x,
            move_vec_z,
            head_yaw,
            input_flags,
            tick,
            delta,
            block_actions: tail.block_actions,
            item_interaction: tail.item_interaction,
            item_stack_request: tail.item_stack_request,
            vehicle_rotation: tail.vehicle_rotation,
            client_predicted_vehicle: tail.client_predicted_vehicle,
            analogue_move_vector: tail.analogue_move_vector,
            trailing_error,
        })
    }
}

// ── ItemStackRequest (C→S, 0x93) ──

/// Demandes de pile envoyées hors de PlayerAuthInput (schéma Mojang `ItemStackRequestPacketPayload.json` :
/// liste `Requests` de 100 éléments au plus ; PMMP `ItemStackRequestPacket`, 80 au plus côté serveur).
pub struct ItemStackRequestPacket {
    pub requests: Vec<ItemStackRequest>,
}

impl ItemStackRequestPacket {
    /// Plus de demandes que PMMP n'en accepte (`InGamePacketHandler::handleItemStackRequest`).
    pub const MAX_REQUESTS: u32 = 80;

    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let count = read_count(reader, "item stack requests", Self::MAX_REQUESTS)?;
        let mut requests = Vec::with_capacity(count as usize);
        for _ in 0..count {
            requests.push(decode_item_stack_request(reader)?);
        }
        Ok(Self { requests })
    }
}
