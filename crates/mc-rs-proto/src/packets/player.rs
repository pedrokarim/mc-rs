use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

// ── Primitives Cereal (protocole 2168+) ──
//
// Depuis la conversion « Cereal » des paquets (changelog Mojang 2168), les
// champs optionnels sont précédés d'un booléen de présence. Les optionnels
// « doubles » de 2168 (booléen externe toujours vrai, puis présence et valeur)
// et les booléens de présence imposés à vrai d'InventoryTransaction ont
// disparu en 2193 (gophertunnel v1.62.0 retire `DoubleOptionalFunc`,
// CloudburstProtocol `PlayerAuthInputSerializer_v2193`,
// `InventoryTransactionSerializer_v2193`).

/// Taille maximale d'une liste générique (gophertunnel `maxSliceLength`).
const MAX_LIST_LENGTH: u32 = 1024;
/// Maximum d'actions par transaction, requête ou bloc d'actions (schémas
/// Mojang 2193 : `maxItems: 100`).
const MAX_ACTIONS: u32 = 100;
/// Nombre de drapeaux PlayerAuthInput : identifiants 0 à 65 (gophertunnel
/// `InputFlagCount`). Le 65, ajouté en 2168, s'appelle `InternalUpdate` chez
/// gophertunnel et `SwapOffhand` dans le schéma Mojang 2225
/// (`PlayerAuthInputData.json`, `x-enum-binary-value`) ; même valeur.
const INPUT_FLAG_COUNT: u32 = 66;

/// Lit un optionnel (booléen de présence, puis valeur).
fn read_optional<T>(
    reader: &mut ProtoReader,
    read: impl FnOnce(&mut ProtoReader) -> Result<T, ProtoReadError>,
) -> Result<Option<T>, ProtoReadError> {
    if !reader.read_bool()? {
        return Ok(None);
    }
    read(reader).map(Some)
}

/// Lit un nombre d'éléments et le borne au maximum du protocole.
fn read_count(
    reader: &mut ProtoReader,
    what: &'static str,
    max: u32,
) -> Result<u32, ProtoReadError> {
    let count = reader.read_var_u32()?;
    if count > max {
        return Err(ProtoReadError::LimitExceeded {
            what,
            value: u64::from(count),
            max: u64::from(max),
        });
    }
    Ok(count)
}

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
mod stack_request_action_id {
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
fn stack_request_action_from_variant(variant: u32) -> Result<u8, ProtoReadError> {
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
fn read_input_flags(reader: &mut ProtoReader) -> Result<u128, ProtoReadError> {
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
fn decode_network_inventory_action(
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

fn decode_inventory_actions(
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
fn decode_changed_slots_hack(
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
fn decode_use_item_transaction_data(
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

fn read_vec3(reader: &mut ProtoReader) -> Result<[f32; 3], ProtoReadError> {
    Ok([
        reader.read_f32_le()?,
        reader.read_f32_le()?,
        reader.read_f32_le()?,
    ])
}

fn decode_use_item_on_entity_transaction_data(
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

fn decode_release_item_transaction_data(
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
fn decode_item_interaction(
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
fn read_slot_info(reader: &mut ProtoReader) -> Result<SlotInfo, ProtoReadError> {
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
fn skip_stack_request_ingredient(reader: &mut ProtoReader) -> Result<(), ProtoReadError> {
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
fn skip_stack_request_item(reader: &mut ProtoReader) -> Result<(), ProtoReadError> {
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
fn decode_stack_request_action(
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
fn decode_item_stack_request(reader: &mut ProtoReader) -> Result<ItemStackRequest, ProtoReadError> {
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
fn decode_block_actions(reader: &mut ProtoReader) -> Result<Vec<BlockAction>, ProtoReadError> {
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
struct PlayerAuthInputTail {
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
fn decode_player_auth_input_tail(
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

// ── CorrectPlayerMovePrediction (S→C, 161) ──

/// Server correction of the movement the client predicted for one input tick
/// (`CorrectPlayerMovePredictionPacketPayload`, Mojang schema tag `v1.26.70`). Field order from the
/// schema ordinals and gophertunnel `correct_player_move_prediction.go`: the rotation is always
/// written, the vehicle angular velocity is an optional (presence boolean).
#[derive(Debug, Clone, PartialEq)]
pub struct CorrectPlayerMovePrediction {
    /// `RewindType`: 0 player, 1 vehicle.
    pub prediction_type: u8,
    /// Corrected position (eye position for a player).
    pub position: [f32; 3],
    /// Corrected velocity.
    pub delta: [f32; 3],
    /// Corrected rotation, meaningful for a vehicle only.
    pub rotation: [f32; 2],
    /// Vehicle angular velocity, sent for a vehicle only.
    pub vehicle_angular_velocity: Option<f32>,
    pub on_ground: bool,
    /// The `PlayerAuthInput` tick being corrected.
    pub tick: u64,
}

impl CorrectPlayerMovePrediction {
    pub const TYPE_PLAYER: u8 = 0;
    pub const TYPE_VEHICLE: u8 = 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(48);
        w.write_u8(self.prediction_type);
        for v in self.position.iter().chain(self.delta.iter()) {
            w.write_f32_le(*v);
        }
        w.write_f32_le(self.rotation[0]);
        w.write_f32_le(self.rotation[1]);
        match self.vehicle_angular_velocity {
            Some(v) => {
                w.write_bool(true);
                w.write_f32_le(v);
            }
            None => w.write_bool(false),
        }
        w.write_bool(self.on_ground);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    pub fn decode(reader: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let prediction_type = reader.read_u8()?;
        let position = read_vec3(reader)?;
        let delta = read_vec3(reader)?;
        let rotation = [reader.read_f32_le()?, reader.read_f32_le()?];
        let vehicle_angular_velocity = if reader.read_bool()? {
            Some(reader.read_f32_le()?)
        } else {
            None
        };
        Ok(Self {
            prediction_type,
            position,
            delta,
            rotation,
            vehicle_angular_velocity,
            on_ground: reader.read_bool()?,
            tick: reader.read_var_u64()?,
        })
    }
}

// ── MovePlayer (S→C, 0x13) ──

pub struct MovePlayer {
    pub runtime_entity_id: u64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub mode: u8, // 0=normal, 1=reset, 2=teleport, 3=rotation
    pub on_ground: bool,
    pub riding_runtime_id: u64,
    /// Cause de la téléportation (gophertunnel `TeleportCause*` : 3 = commande), lue si `mode == 2`.
    pub teleport_cause: i32,
    /// Type d'acteur à l'origine de la téléportation (BDS 1.26.66.1 envoie 1 pour `/tp`), lu si `mode == 2`.
    pub teleport_source_actor_type: i32,
    pub tick: u64,
}

impl MovePlayer {
    pub const MODE_NORMAL: u8 = 0;
    pub const MODE_RESET: u8 = 1;
    pub const MODE_TELEPORT: u8 = 2;
    pub const TELEPORT_CAUSE_UNKNOWN: i32 = 0;
    pub const TELEPORT_CAUSE_COMMAND: i32 = 3;
}

impl MovePlayer {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u64(self.runtime_entity_id);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);
        w.write_f32_le(self.head_yaw);
        w.write_u8(self.mode);
        w.write_bool(self.on_ground);
        w.write_var_u64(self.riding_runtime_id);
        // Protocole 2168 : données de téléportation optionnelles (booléen de
        // présence), présentes ssi mode == TELEPORT (gophertunnel
        // `move_player.go` `OptionalMarshaler(TeleportData)`, CloudburstProtocol
        // `MovePlayerSerializer_v2168`).
        if self.mode == Self::MODE_TELEPORT {
            w.write_bool(true);
            w.write_i32_le(self.teleport_cause);
            w.write_i32_le(self.teleport_source_actor_type);
        } else {
            w.write_bool(false);
        }
        w.write_var_u64(self.tick);
        w.into_bytes()
    }
}

// ── Text (Bi-directional, 0x09) ──
// Protocol 924 format (from PMMP TextPacket.php):
//   needsTranslation(bool) + category(u8) + type(u8) + [conditional] + xuid + platformChatId + filteredMessage(optional)
// Categories: 0=MESSAGE_ONLY, 1=AUTHORED_MESSAGE, 2=MESSAGE_WITH_PARAMS

pub struct Text {
    pub text_type: u8,
    pub needs_translation: bool,
    pub source_name: String,
    pub message: String,
    pub xuid: String,
    pub platform_chat_id: String,
}

impl Text {
    /// Decode a Text packet from the client.
    pub fn decode(reader: &mut ProtoReader) -> Result<Self, crate::io::reader::ProtoReadError> {
        let needs_translation = reader.read_bool()?;
        let _category = reader.read_u8()?; // category byte (protocol 924)
        let text_type = reader.read_u8()?;

        let (source_name, message) = match text_type {
            1 | 7 | 8 => {
                // CHAT, WHISPER, ANNOUNCEMENT — category=1 (authored) → source + message
                let source = reader.read_string()?;
                let msg = reader.read_string()?;
                (source, msg)
            }
            0 | 5 | 6 | 10 => {
                // RAW, TIP, SYSTEM, JSON — category=0 (message_only) → message only
                let msg = reader.read_string()?;
                (String::new(), msg)
            }
            2..=4 => {
                // TRANSLATION, POPUP, JUKEBOX — category=2 (with_params) → message + params
                let msg = reader.read_string()?;
                let count = reader.read_var_u32()?;
                for _ in 0..count {
                    let _ = reader.read_string()?;
                }
                // « Queue? » (2259), après les paramètres (schéma `MessageAndParams.json`).
                let _queue = reader.read_bool()?;
                (String::new(), msg)
            }
            _ => {
                let msg = reader.read_string()?;
                (String::new(), msg)
            }
        };

        let xuid = reader.read_string().unwrap_or_default();
        let platform_chat_id = reader.read_string().unwrap_or_default();
        // filteredMessage (optional) — skip
        let _ = reader.read_bool(); // has_filtered
                                    // if has_filtered, read string — but we skip

        Ok(Self {
            text_type,
            needs_translation,
            source_name,
            message,
            xuid,
            platform_chat_id,
        })
    }

    /// Encode a chat message to broadcast (category=1 AUTHORED_MESSAGE).
    pub fn chat(source: &str, message: &str, xuid: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_bool(false); // needsTranslation
        w.write_u8(1); // category = AUTHORED_MESSAGE
        w.write_u8(1); // type = CHAT
        w.write_string(source);
        w.write_string(message);
        w.write_string(xuid); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }

    /// Encode a system/raw message (category=0 MESSAGE_ONLY).
    pub fn system(message: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_bool(false); // needsTranslation
        w.write_u8(0); // category = MESSAGE_ONLY
        w.write_u8(0); // type = RAW
        w.write_string(message);
        w.write_string(""); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }

    /// Encode a JSON_WHISPER message (type 10) carrying a Bedrock rawtext JSON
    /// string — utilisé par /tellraw. Le client parse le JSON et rend le rawtext
    /// array (text/translate/with/score/selector).
    pub fn json(json: &str) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(json.len() + 32);
        w.write_bool(false); // needsTranslation
        w.write_u8(0); // category = MESSAGE_ONLY
        w.write_u8(10); // type = JSON_WHISPER (PMMP TextPacket::TYPE_JSON_WHISPER)
        w.write_string(json);
        w.write_string(""); // xboxUserId
        w.write_string(""); // platformChatId
        w.write_bool(false); // filteredMessage = None
        w.into_bytes()
    }
}

// ── Transfer (S→C, 0x55) ──

pub struct Transfer {
    pub address: String,
    pub port: u16,
    pub reload_world: bool,
}

impl Transfer {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_string(&self.address);
        w.write_u16_le(self.port);
        w.write_bool(self.reload_world);
        // Protocole 2168 : GatheringsConfiguration optionnelle, absente
        // (gophertunnel `transfer.go`, CloudburstProtocol `TransferSerializer_v2168`).
        w.write_bool(false);
        // Protocole 2259 : réglages de l'écran de chargement du transfert
        // (`TransferPlayerUIOptions`), optionnels, absents (CloudburstProtocol
        // `TransferSerializer_v2259`).
        w.write_bool(false);
        w.into_bytes()
    }
}

// ── SetTitle (S→C, 0x58) ──

pub struct SetTitle {
    pub action_type: i32,
    pub text: String,
    pub fade_in_time: i32,
    pub stay_time: i32,
    pub fade_out_time: i32,
    pub xuid: String,
    pub platform_online_id: String,
    pub filtered_text: String,
}

impl SetTitle {
    pub const TYPE_CLEAR: i32 = 0;
    pub const TYPE_RESET: i32 = 1;
    pub const TYPE_TITLE: i32 = 2;
    pub const TYPE_SUBTITLE: i32 = 3;
    pub const TYPE_ACTIONBAR: i32 = 4;
    pub const TYPE_TIMES: i32 = 5;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(96);
        w.write_var_i32(self.action_type);
        w.write_string(&self.text);
        w.write_var_i32(self.fade_in_time);
        w.write_var_i32(self.stay_time);
        w.write_var_i32(self.fade_out_time);
        w.write_string(&self.xuid);
        w.write_string(&self.platform_online_id);
        w.write_string(&self.filtered_text);
        w.into_bytes()
    }

    pub fn simple(action_type: i32, text: impl Into<String>) -> Self {
        Self {
            action_type,
            text: text.into(),
            fade_in_time: 0,
            stay_time: 0,
            fade_out_time: 0,
            xuid: String::new(),
            platform_online_id: String::new(),
            filtered_text: String::new(),
        }
    }

    pub fn times(fade_in_time: i32, stay_time: i32, fade_out_time: i32) -> Self {
        Self {
            action_type: Self::TYPE_TIMES,
            text: String::new(),
            fade_in_time,
            stay_time,
            fade_out_time,
            xuid: String::new(),
            platform_online_id: String::new(),
            filtered_text: String::new(),
        }
    }
}

// ── PlayerList (S→C, 0x3F) ──

/// Skin sérialisé wire-format Bedrock (protocol 944+). Port partiel de PMMP
/// `SerializedSkin.php` — couvre les champs minimum nécessaires pour qu'un
/// client affiche correctement le joueur. Si `Default` est utilisé, le client
/// voit un Steve transparent (texture 64x64 RGBA tout-à-zéro).
#[derive(Debug, Clone)]
pub struct SerializedSkin {
    pub skin_id: String,
    /// Identifiant PlayFab du joueur. Hors du skin sur le réseau depuis 2225 :
    /// écrit par l'entrée de PlayerList, pas par `write_serialized_skin`.
    pub play_fab_id: String,
    pub skin_resource_patch: String,
    pub skin_width: u32,
    pub skin_height: u32,
    pub skin_data: Vec<u8>,
    pub cape_width: u32,
    pub cape_height: u32,
    pub cape_data: Vec<u8>,
    pub geometry_data: String,
    pub geometry_data_engine_version: String,
    pub animation_data: String,
    pub cape_id: String,
    pub full_skin_id: String,
    pub arm_size: String,
    pub skin_color: String,
    pub premium: bool,
    pub persona: bool,
    pub persona_cape_on_classic: bool,
    pub primary_user: bool,
    /// Hash d'apparence calculé par le client (claim `ProfileHash` du login,
    /// protocole 2168), clé de cache des images de profil.
    pub profile_hash: String,
}

impl Default for SerializedSkin {
    fn default() -> Self {
        Self {
            skin_id: "Custom".to_string(),
            play_fab_id: String::new(),
            skin_resource_patch: "{\"geometry\":{\"default\":\"geometry.humanoid.custom\"}}"
                .to_string(),
            skin_width: 64,
            skin_height: 64,
            skin_data: vec![0u8; 64 * 64 * 4],
            cape_width: 0,
            cape_height: 0,
            cape_data: Vec::new(),
            geometry_data: String::new(),
            geometry_data_engine_version: String::new(),
            animation_data: String::new(),
            cape_id: String::new(),
            full_skin_id: String::new(),
            arm_size: String::new(),
            skin_color: String::new(),
            premium: false,
            persona: false,
            persona_cape_on_classic: false,
            primary_user: false,
            profile_hash: String::new(),
        }
    }
}

pub struct PlayerListAdd {
    pub uuid: [u8; 16],
    pub entity_id: i64, // varint64 (actor unique ID)
    pub username: String,
    pub xuid: String,
    pub platform_chat_id: String,
    pub build_platform: i32, // i32_le
    pub skin: SerializedSkin,
    pub is_teacher: bool,
    pub is_host: bool,
    pub is_subclient: bool,
    /// Couleur du joueur dans la liste, ARGB.
    pub colour: u32,
}

pub struct PlayerList {
    pub action: u8, // 0 = add, 1 = remove
    pub entries: Vec<PlayerListAdd>,
}

impl PlayerListAdd {
    /// `BuildPlatform::Unknown`. Le champ est une énumération « Enum-as-Value »
    /// dont 0 ne fait pas partie (valeurs 1 à 15 et -1). Réf : schéma
    /// `BuildPlatform.json`, PMMP `PlayerListEntry::createAdditionEntry`,
    /// dragonfly `session_list.go` (`protocol.DeviceUnknown`).
    pub const BUILD_PLATFORM_UNKNOWN: i32 = -1;

    /// Plateforme annoncée à partir du `DeviceOS` du login : la valeur elle-même si l'énumération
    /// `BuildPlatform.json` 1.26.70 la contient, sinon `Unknown`. Le client refuse une valeur hors liste
    /// (écran « Block »), et `DeviceOS` en a d'autres (7 Windows 10 chez gophertunnel).
    pub fn build_platform(device_os: i64) -> i32 {
        match device_os {
            1..=4 | 8 | 9 | 11..=13 | 15 => device_os as i32,
            _ => Self::BUILD_PLATFORM_UNKNOWN,
        }
    }
}

impl PlayerList {
    pub const ACTION_ADD: u8 = 0;
    pub const ACTION_REMOVE: u8 = 1;

    /// Protocole 2168 : plus d'octet d'action global ni de liste finale de
    /// booléens « skin vérifiée ». Chaque entrée est une variante taguée :
    /// index de variante (VarUInt32, Remove = 0, Add = 1) puis octet d'action
    /// legacy (Add = 0, Remove = 1), les deux numérotations sont inversées.
    /// Réf : gophertunnel `player.go` `playerListAction`, CloudburstProtocol
    /// `PlayerListSerializer_v2168`, schéma `PlayerListPacketPayload.json`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(self.entries.len() as u32);
        for entry in &self.entries {
            if self.action == Self::ACTION_ADD {
                w.write_var_u32(1); // variante Add
                w.write_u8(Self::ACTION_ADD);
                w.write_uuid(&entry.uuid);
                w.write_var_i64(entry.entity_id);
                w.write_string(&entry.username);
                w.write_string(&entry.xuid);
                // Protocole 2225 : l'identifiant PlayFab passe du skin à
                // l'entrée, après le XUID (schéma `PlayerListAddEntry.json`,
                // ordinal 5 ; gophertunnel `PlayerListEntry.PlayFabID` ;
                // CloudburstProtocol `PlayerListSerializer_v2225`).
                w.write_string(&entry.skin.play_fab_id);
                w.write_string(&entry.platform_chat_id);
                w.write_i32_le(entry.build_platform);
                write_serialized_skin(&mut w, &entry.skin);
                w.write_bool(entry.is_teacher);
                w.write_bool(entry.is_host);
                w.write_bool(entry.is_subclient);
                // Couleur du joueur, ARGB.
                w.write_u32_le(entry.colour);
            } else {
                w.write_var_u32(0); // variante Remove
                w.write_u8(Self::ACTION_REMOVE);
                w.write_uuid(&entry.uuid);
            }
        }
        w.into_bytes()
    }
}

/// Couleur de peau du claim de login (`"#rrggbb"` ou `"#aarrggbb"`) vers
/// l'entier ARGB du protocole 2168. CloudburstProtocol écrit
/// `Color.getRGB()` (0xAARRGGBB) en little-endian ; toute valeur illisible
/// (le défaut Steve `"#0"`) donne 0.
fn skin_color_argb(color: &str) -> i32 {
    let hex = color.strip_prefix('#').unwrap_or(color);
    let value = match hex.len() {
        6 => u32::from_str_radix(hex, 16).map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(hex, 16),
        _ => return 0,
    };
    value.map(|argb| argb as i32).unwrap_or(0)
}

/// Largest side of a skin image: `Width` and `Height` of `SkinImage.json` are at most 4096.
pub const SKIN_IMAGE_MAX_SIDE: u32 = 4096;

/// Whether an RGBA image may go out in a skin: `ImageBytes` holds exactly `Width` × `Height` × 4 bytes, each side at
/// most 4096. The size rule is the runtime constraint of the skin, the cape and each animation frame in the Mojang
/// schemas of 1.26.71 (`SerializedSkin.json`, `AnimatedImageData.json`); the real client enforces it and shows the
/// « Block » screen otherwise. The empty 0 × 0 image fits.
pub fn skin_image_fits(width: u32, height: u32, bytes: &[u8]) -> bool {
    width <= SKIN_IMAGE_MAX_SIDE
        && height <= SKIN_IMAGE_MAX_SIDE
        && u64::from(width) * u64::from(height) * 4 == bytes.len() as u64
}

/// Writes a `SkinImage`. An image that does not fit goes out as the empty 0 × 0 image, the one BDS 1.26.70.3 sends
/// for a player under `disable-custom-skins` (`reglages-serveur/skins`), so the packet stays acceptable to the client.
fn write_skin_image(w: &mut ProtoWriter, width: u32, height: u32, bytes: &[u8]) {
    if skin_image_fits(width, height, bytes) {
        w.write_u32_le(width);
        w.write_u32_le(height);
        w.write_byte_array(bytes);
    } else {
        w.write_u32_le(0);
        w.write_u32_le(0);
        w.write_byte_array(&[]);
    }
}

/// SerializedSkin, protocole 2169 : compteurs d'animations, de pièces persona
/// et de teintes en VarUInt32, taille de bras en u8, couleur en i32 ARGB, puis
/// drapeau de confiance (chaîne `"true"`/`"false"`, déplacé depuis PlayerList)
/// et hash de profil. Réf : schéma `SerializedSkin.json` (ordinaux 0 à 21),
/// CloudburstProtocol `BedrockCodecHelper_v2168` `writeSkin`, gophertunnel
/// `skin.go`.
fn write_serialized_skin(w: &mut ProtoWriter, skin: &SerializedSkin) {
    w.write_string(&skin.skin_id);
    // Plus d'identifiant PlayFab ici depuis 2225 : il est écrit par l'entrée
    // de PlayerList (CloudburstProtocol `BedrockCodecHelper_v2225::writeSkin`).
    w.write_string(&skin.skin_resource_patch);
    write_skin_image(w, skin.skin_width, skin.skin_height, &skin.skin_data);

    // Animations: none. Their frames would follow the same image rule (`AnimatedImageData.json`).
    w.write_var_u32(0);

    write_skin_image(w, skin.cape_width, skin.cape_height, &skin.cape_data);

    // GeometryData est un `Json::Value` : le client rejette le paquet si la
    // chaîne n'est pas du JSON valide, et la chaîne vide n'en est pas.
    // dragonfly `skinToProtocol` envoie `{}` dans ce cas, et la version
    // courante du jeu comme version moteur de la géométrie.
    w.write_string(if skin.geometry_data.is_empty() {
        "{}"
    } else {
        &skin.geometry_data
    });
    w.write_string(if skin.geometry_data_engine_version.is_empty() {
        crate::MINECRAFT_VERSION
    } else {
        &skin.geometry_data_engine_version
    });
    w.write_string(&skin.animation_data);

    w.write_string(&skin.cape_id);
    w.write_string(&skin.full_skin_id);
    // persona::ArmSize : 0 = Slim, 1 = Wide.
    w.write_u8(if skin.arm_size.eq_ignore_ascii_case("slim") {
        0
    } else {
        1
    });
    w.write_i32_le(skin_color_argb(&skin.skin_color));

    // Pièces persona et teintes : aucune.
    w.write_var_u32(0);
    w.write_var_u32(0);

    w.write_bool(skin.premium);
    w.write_bool(skin.persona);
    w.write_bool(skin.persona_cape_on_classic);
    w.write_bool(skin.primary_user);
    w.write_bool(false); // overrides player appearance

    // TrustedSkinFlag : énumération écrite en chaîne (schéma
    // `TrustedSkinFlag.json` : « Unset », « False », « True »). BDS 1.26.66.1
    // l'écrit en minuscules (`false` relevé dans son PlayerList, capture du
    // 2026-12-04), contrairement à gophertunnel (`True`) : on suit BDS.
    w.write_string("true");
    w.write_string(&skin.profile_hash);
}

// ── AddPlayer (S→C, 0x0C) ──

pub struct AddPlayer {
    pub uuid: [u8; 16],
    pub username: String,
    pub runtime_entity_id: u64,
    pub platform_chat_id: String,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub gamemode: i32,
    pub entity_unique_id: i64,
    pub permission_level: u8,
    pub command_permission: u8,
    /// Plateforme du joueur, même énumération que dans PlayerList.
    pub build_platform: i32,
    /// `player_metadata` à l'état du joueur, plus `add_player_extra_metadata`.
    pub metadata: Vec<(u32, u32, MetadataValue)>,
}

impl AddPlayer {
    /// Réf : schéma `AddPlayerPacketPayload.json`, gophertunnel
    /// `packet/add_player.go`, PMMP `AddPlayerPacket` + `Human::sendSpawnPacket`.
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(512);
        w.write_uuid(&self.uuid);
        w.write_string(&self.username);
        w.write_var_u64(self.runtime_entity_id);
        w.write_string(&self.platform_chat_id);
        // Position
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        // Velocity
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        // Rotation
        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);
        w.write_f32_le(self.head_yaw);
        // Item tenu : NetworkItemStackDescriptor depuis 2168, sans net id
        // (changelog Mojang 2168, `getStrippedNetworkItem`).
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.write_var_i32(self.gamemode);
        // Métadonnées complètes, comme BDS et PMMP `Human::sendSpawnPacket` : sans drapeaux, le client
        // n'affichait ni nom ni gravité pour les autres joueurs.
        write_actor_metadata(&mut w, &self.metadata);
        // PropertySyncData (entiers, flottants) : vide.
        w.write_var_u32(0);
        w.write_var_u32(0);
        // AbilitiesData : identifiant, permissions joueur puis commandes.
        w.write_i64_le(self.entity_unique_id);
        w.write_u8(self.permission_level);
        w.write_u8(self.command_permission);
        // Une couche de base, capacités toutes définies et fausses, vitesses
        // nulles, comme PMMP `Human::sendSpawnPacket`.
        w.write_var_u32(1);
        w.write_u16_le(1); // layer type = Base
        w.write_u32_le(ability::ALL);
        w.write_u32_le(0);
        w.write_f32_le(0.0); // fly speed
        w.write_f32_le(0.0); // vertical fly speed
        w.write_f32_le(0.0); // walk speed
        w.write_var_u32(0); // entity links : aucun
                            // Protocole 2225 : « Passenger Block Data » optionnel (joueur assis sur
                            // un bloc), absent. Schéma `AddPlayerPacketPayload.json` (ordinal 14),
                            // gophertunnel `PassengerOfBlock`, CloudburstProtocol
                            // `AddPlayerSerializer_v2225`.
        w.write_bool(false);
        w.write_string(""); // device_id
                            // Build Platform : même énumération que dans PlayerList.
        w.write_i32_le(self.build_platform);
        w.into_bytes()
    }
}

// ── RemoveEntity (S→C, 0x0E) ──

pub struct RemoveEntity {
    pub entity_unique_id: i64,
}

impl RemoveEntity {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_i64(self.entity_unique_id);
        w.into_bytes()
    }
}

// ── AddPainting (S→C, 0x16) ──

/// Peinture : identifiants, centre de sa boîte, direction (0 sud, 1 ouest, 2 nord, 3 est) et motif.
/// PMMP `AddPaintingPacket` (direction en VarInt32), schéma Mojang `AddPaintingPacketPayload.json`
/// (`Direction` int32 compressé, `Motif`), gophertunnel `packet/add_painting.go`, CloudburstProtocol
/// `AddPaintingSerializer_v361`.
pub struct AddPainting {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub position: [f32; 3],
    pub direction: i32,
    pub motive: String,
}

impl AddPainting {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(48);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        for v in self.position {
            w.write_f32_le(v);
        }
        w.write_var_i32(self.direction);
        w.write_string(&self.motive);
        w.into_bytes()
    }
}

// ── AddItemActor (S→C, 0x0F) ──

#[derive(Clone, Debug)]
pub struct AddActorAttribute {
    pub name: String,
    pub min: f32,
    pub current: f32,
    pub max: f32,
}

pub struct AddActor {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub actor_type: String,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub body_yaw: f32,
    pub attributes: Vec<AddActorAttribute>,
    pub metadata: Vec<(u32, u32, MetadataValue)>,
    /// Valeurs des propriétés d'entité (vache : variante de climat et de cri).
    pub properties: super::entity::ActorProperties,
    /// Montures et passagers de l'entité, pour qu'un joueur qui la découvre la
    /// voie déjà attelée (BDS les envoie dans AddActor, pas en SetActorLink).
    pub links: Vec<super::entity::EntityLink>,
}

impl AddActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(192);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        w.write_string(&self.actor_type);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        w.write_f32_le(self.pitch);
        w.write_f32_le(self.yaw);
        w.write_f32_le(self.head_yaw);
        w.write_f32_le(self.body_yaw);
        w.write_var_u32(self.attributes.len() as u32);
        for attr in &self.attributes {
            w.write_string(&attr.name);
            w.write_f32_le(attr.min);
            w.write_f32_le(attr.current);
            w.write_f32_le(attr.max);
        }
        write_actor_metadata(&mut w, &self.metadata);
        self.properties.write(&mut w);
        w.write_var_u32(self.links.len() as u32);
        for link in &self.links {
            link.write(&mut w);
        }
        // Protocole 2225 : « Passenger Block Data » optionnel, absent. Schéma
        // `AddActorPacketPayload.json` (ordinal 12), gophertunnel
        // `PassengerOfBlock`, CloudburstProtocol `AddEntitySerializer_v2225`.
        w.write_bool(false);
        w.into_bytes()
    }
}

pub struct AddItemActor {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub item: ItemStackWrapper,
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub metadata: Vec<(u32, u32, MetadataValue)>,
    pub is_from_fishing: bool,
}

impl AddItemActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_i64(self.entity_unique_id);
        w.write_var_u64(self.entity_runtime_id);
        // Protocole 2168 : NetworkItemStackDescriptor (schéma
        // `AddItemActorPacketPayload.json`).
        self.item.encode_descriptor(&mut w);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_f32_le(self.velocity[0]);
        w.write_f32_le(self.velocity[1]);
        w.write_f32_le(self.velocity[2]);
        write_actor_metadata(&mut w, &self.metadata);
        w.write_bool(self.is_from_fishing);
        w.into_bytes()
    }
}

// ── TakeItemActor (S→C, 0x11) ──

pub struct TakeItemActor {
    pub item_actor_runtime_id: u64,
    pub taker_actor_runtime_id: u64,
}

impl TakeItemActor {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_var_u64(self.item_actor_runtime_id);
        w.write_var_u64(self.taker_actor_runtime_id);
        w.into_bytes()
    }
}

pub struct MoveActorAbsolute {
    pub runtime_entity_id: u64,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub flags: u8,
}

impl MoveActorAbsolute {
    pub const FLAG_GROUND: u8 = 1 << 0;
    pub const FLAG_TELEPORT: u8 = 1 << 1;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        w.write_u8(self.flags);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_u8(angle_to_byte(self.pitch));
        w.write_u8(angle_to_byte(self.yaw));
        w.write_u8(angle_to_byte(self.head_yaw));
        w.into_bytes()
    }
}

/// MoveActorDelta (0x6F), forme « Cereal » du protocole 2225 : chaque coordonnée et chaque angle est un
/// optionnel (booléen puis valeur), absent quand il n'a pas changé. Schéma Mojang
/// `MoveActorDeltaData.json` (positions en float, angles en int8, `Ticks` en VarUInt64) ; gophertunnel
/// `packet/move_actor_delta.go`. C'est le paquet de mouvement des entités de BDS.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MoveActorDelta {
    pub runtime_entity_id: u64,
    pub position: [Option<f32>; 3],
    /// Tangage, lacet, lacet de la tête, en degrés.
    pub rotation: [Option<f32>; 3],
    pub on_ground: bool,
    pub force_move: bool,
    pub force_move_local_entity: bool,
    pub force_completion: bool,
    /// Nombre de ticks d'interpolation attendus avant la prochaine mise à jour.
    pub ticks: u64,
}

impl MoveActorDelta {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        for value in self.position {
            w.write_bool(value.is_some());
            if let Some(v) = value {
                w.write_f32_le(v);
            }
        }
        for value in self.rotation {
            w.write_bool(value.is_some());
            if let Some(v) = value {
                w.write_u8(angle_to_byte(v));
            }
        }
        w.write_bool(self.on_ground);
        w.write_bool(self.force_move);
        w.write_bool(self.force_move_local_entity);
        w.write_bool(self.force_completion);
        w.write_var_u64(self.ticks);
        w.into_bytes()
    }
}

/// Angle réseau sur un octet (256 pas pour 360°), comme MoveActorAbsolute et MoveActorDelta.
pub fn angle_byte(angle: f32) -> u8 {
    angle_to_byte(angle)
}

pub struct SetActorMotion {
    pub runtime_entity_id: u64,
    pub motion: [f32; 3],
    /// `PlayerInputTick`, required since protocol 419. Built as 0: mc-rs-server puts the player's input tick
    /// when the packet is about its recipient (`connection/input_tick.rs`), 0 stays for any other entity.
    pub tick: u64,
}

impl SetActorMotion {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_var_u64(self.runtime_entity_id);
        w.write_f32_le(self.motion[0]);
        w.write_f32_le(self.motion[1]);
        w.write_f32_le(self.motion[2]);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }
}

// ── UpdateAbilities (S→C, 0xBB) ──

pub struct UpdateAbilities {
    pub entity_id: i64,
    pub permission_level: u8,
    pub command_permission: u8,
    pub layers: Vec<AbilitiesLayer>,
}

pub struct AbilitiesLayer {
    pub layer_type: u16,
    pub abilities_set: u32,
    pub abilities_values: u32,
    pub fly_speed: f32,
    pub vertical_fly_speed: f32,
    pub walk_speed: f32,
}

// Ability flag bits (from PMMP AbilitiesLayer.php)
#[allow(dead_code)]
pub mod ability {
    pub const BUILD: u32 = 1 << 0;
    pub const MINE: u32 = 1 << 1;
    pub const DOORS_AND_SWITCHES: u32 = 1 << 2;
    pub const OPEN_CONTAINERS: u32 = 1 << 3;
    pub const ATTACK_PLAYERS: u32 = 1 << 4;
    pub const ATTACK_MOBS: u32 = 1 << 5;
    pub const OPERATOR: u32 = 1 << 6;
    pub const TELEPORT: u32 = 1 << 7;
    pub const INVULNERABLE: u32 = 1 << 8;
    pub const FLYING: u32 = 1 << 9;
    pub const ALLOW_FLIGHT: u32 = 1 << 10;
    pub const INFINITE_RESOURCES: u32 = 1 << 11; // note: inverted logic
    pub const LIGHTNING: u32 = 1 << 12;
    pub const FLY_SPEED: u32 = 1 << 13;
    pub const WALK_SPEED: u32 = 1 << 14;
    pub const MUTED: u32 = 1 << 15;
    pub const WORLD_BUILDER: u32 = 1 << 16;
    pub const NO_CLIP: u32 = 1 << 17;
    pub const PRIVILEGED_BUILDER: u32 = 1 << 18;
    pub const VERTICAL_FLY_SPEED: u32 = 1 << 19; // CRITICAL — must be in abilities_set!

    /// All abilities that can be set in the BASE layer (bits 0-19)
    pub const ALL: u32 = BUILD
        | MINE
        | DOORS_AND_SWITCHES
        | OPEN_CONTAINERS
        | ATTACK_PLAYERS
        | ATTACK_MOBS
        | OPERATOR
        | TELEPORT
        | INVULNERABLE
        | FLYING
        | ALLOW_FLIGHT
        | INFINITE_RESOURCES
        | LIGHTNING
        | FLY_SPEED
        | WALK_SPEED
        | MUTED
        | WORLD_BUILDER
        | NO_CLIP
        | PRIVILEGED_BUILDER
        | VERTICAL_FLY_SPEED;
}

impl UpdateAbilities {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_i64_le(self.entity_id);
        w.write_u8(self.permission_level);
        w.write_u8(self.command_permission);

        // Nombre de couches en VarUInt32 (gophertunnel `ability.go` `Slice`).
        w.write_var_u32(self.layers.len() as u32);
        for layer in &self.layers {
            w.write_u16_le(layer.layer_type);
            w.write_u32_le(layer.abilities_set);
            w.write_u32_le(layer.abilities_values);
            w.write_f32_le(layer.fly_speed);
            w.write_f32_le(layer.vertical_fly_speed);
            w.write_f32_le(layer.walk_speed);
        }

        w.into_bytes()
    }

    /// Survival mode abilities — no fly, can walk/mine/build/attack.
    /// `is_op` drives `permission_level` + `command_permission` + OPERATOR bit,
    /// strictement comme PMMP `NetworkSession::syncAbilities` (permissions liées
    /// à `hasPermission(ROOT_OPERATOR)`, pas au gamemode).
    pub fn default_survival(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::BUILD
            | ability::MINE
            | ability::DOORS_AND_SWITCHES
            | ability::OPEN_CONTAINERS
            | ability::ATTACK_PLAYERS
            | ability::ATTACK_MOBS;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![AbilitiesLayer {
                layer_type: 1, // BASE
                abilities_set: set,
                abilities_values: values,
                fly_speed: 0.05,
                vertical_fly_speed: 1.0,
                walk_speed: 0.1,
            }],
        }
    }

    /// Creative mode abilities — allow_flight + invulnerable + infinite_resources.
    /// FLYING n'est pas auto-enabled (PMMP lit `isFlying()` courant ; le joueur
    /// double-jump pour activer le vol). NO_CLIP reste désactivé (collision
    /// normale en créatif — seul le spectator a `!hasBlockCollision()`).
    pub fn default_creative(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::BUILD
            | ability::MINE
            | ability::DOORS_AND_SWITCHES
            | ability::OPEN_CONTAINERS
            | ability::ATTACK_PLAYERS
            | ability::ATTACK_MOBS
            | ability::ALLOW_FLIGHT
            | ability::INVULNERABLE
            | ability::INFINITE_RESOURCES
            | ability::FLY_SPEED
            | ability::WALK_SPEED;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![AbilitiesLayer {
                layer_type: 1, // BASE
                abilities_set: set,
                abilities_values: values,
                fly_speed: 0.05,
                vertical_fly_speed: 1.0,
                walk_speed: 0.1,
            }],
        }
    }

    /// Spectator mode abilities — fly, noclip, no interactions (PMMP syncAbilities)
    pub fn default_spectator(entity_id: i64, is_op: bool) -> Self {
        let set = ability::ALL;
        let mut values = ability::ALLOW_FLIGHT
            | ability::FLYING
            | ability::INVULNERABLE
            | ability::NO_CLIP
            | ability::FLY_SPEED
            | ability::WALK_SPEED;
        if is_op {
            values |= ability::OPERATOR | ability::TELEPORT;
        }

        Self {
            entity_id,
            permission_level: if is_op { 2 } else { 1 },
            command_permission: if is_op { 1 } else { 0 },
            layers: vec![
                // BASE layer
                AbilitiesLayer {
                    layer_type: 1, // BASE
                    abilities_set: set,
                    abilities_values: values,
                    fly_speed: 0.05,
                    vertical_fly_speed: 1.0,
                    walk_speed: 0.1,
                },
                // SPECTATOR layer — PMMP hack: forces FLYING=true so client
                // doesn't fall when clipping into blocks
                AbilitiesLayer {
                    layer_type: 2, // SPECTATOR
                    abilities_set: ability::FLYING,
                    abilities_values: ability::FLYING,
                    fly_speed: 0.0,
                    vertical_fly_speed: 0.0,
                    walk_speed: 0.0,
                },
            ],
        }
    }
}

// ── UpdateAttributes (S→C, 0x1D) ──

pub struct PlayerAttribute {
    pub name: String,
    pub min: f32,
    pub max: f32,
    pub current: f32,
    pub default: f32,
    /// Modificateurs en cours (effets de Vitesse et de Lenteur chez BDS).
    pub modifiers: Vec<AttributeModifier>,
}

/// Modificateur d'attribut (schéma Mojang `AttributeModifier`, gophertunnel `protocol.AttributeModifier`).
#[derive(Debug, Clone, PartialEq)]
pub struct AttributeModifier {
    pub id: String,
    pub name: String,
    pub amount: f32,
    /// `AttributeModifierOperation` : 0 addition, 1 multiplication de la base, 2 multiplication du total.
    pub operation: i32,
    pub operand: i32,
    pub serializable: bool,
}

pub struct UpdateAttributes {
    pub runtime_entity_id: u64,
    pub attributes: Vec<PlayerAttribute>,
    pub tick: u64, // PlayerInputTick: a 0 is set at send time (mc-rs-server connection/input_tick.rs)
}

impl UpdateAttributes {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u64(self.runtime_entity_id);
        w.write_var_u32(self.attributes.len() as u32);
        for attr in &self.attributes {
            w.write_f32_le(attr.min);
            w.write_f32_le(attr.max);
            w.write_f32_le(attr.current);
            w.write_f32_le(attr.min); // default_min
            w.write_f32_le(attr.max); // default_max
            w.write_f32_le(attr.default);
            w.write_string(&attr.name);
            w.write_var_u32(attr.modifiers.len() as u32);
            for m in &attr.modifiers {
                w.write_string(&m.id);
                w.write_string(&m.name);
                w.write_f32_le(m.amount);
                w.write_i32_le(m.operation);
                w.write_i32_le(m.operand);
                w.write_bool(m.serializable);
            }
        }
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// Default attributes for a survival player.
    pub fn default_survival(runtime_entity_id: u64) -> Self {
        Self {
            runtime_entity_id,
            attributes: vec![
                PlayerAttribute {
                    name: "minecraft:health".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.hunger".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.saturation".to_string(),
                    min: 0.0,
                    max: 20.0,
                    current: 20.0,
                    default: 20.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:movement".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 0.1,
                    default: 0.1,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:attack_damage".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 1.0,
                    default: 1.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:absorption".to_string(),
                    min: 0.0,
                    max: 3.4028235e38,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:knockback_resistance".to_string(),
                    min: 0.0,
                    max: 1.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:follow_range".to_string(),
                    min: 0.0,
                    max: 2048.0,
                    current: 16.0,
                    default: 16.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.level".to_string(),
                    min: 0.0,
                    max: 24791.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
                PlayerAttribute {
                    name: "minecraft:player.experience".to_string(),
                    min: 0.0,
                    max: 1.0,
                    current: 0.0,
                    default: 0.0,
                    modifiers: Vec::new(),
                },
            ],
            tick: 0,
        }
    }
}

// ── SetActorData (S→C, 0x27) ──

pub struct SetActorData {
    pub runtime_entity_id: u64,
    pub metadata: Vec<(u32, u32, MetadataValue)>, // (key, type, value)
    pub tick: u64, // PlayerInputTick: a 0 is set at send time (mc-rs-server connection/input_tick.rs)
}

#[derive(Clone, Debug, PartialEq)]
pub enum MetadataValue {
    Byte(u8),
    Short(i16),
    Int(i32),
    Float(f32),
    String(String),
    Long(i64),
    /// Vecteur (type 8, trois f32 LE) : décalage de siège (gophertunnel
    /// `EntityDataTypeVec3`, BDS 1.26.52.3 `SeatOffset`).
    Vec3([f32; 3]),
    /// Position de bloc (type 6 `Pos` du schéma `DataItemPosPayload` : 3 × VarInt32).
    Pos([i32; 3]),
    /// Compound NBT (type 5), déjà encodé en NBT réseau, racine comprise (gophertunnel `EntityMetadata` :
    /// `NBT(&v, nbt.NetworkLittleEndian)`).
    Compound(Vec<u8>),
}

fn write_actor_metadata(w: &mut ProtoWriter, metadata: &[(u32, u32, MetadataValue)]) {
    w.write_var_u32(metadata.len() as u32);
    let mut ordered = metadata.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|(key, _, _)| *key);
    for (key, data_type, value) in ordered {
        w.write_var_u32(*key);
        // Protocole 2168 : index de variante Cereal puis champ `Type` de la
        // charge utile, même valeur sur un octet (gophertunnel `writer.go`
        // `EntityMetadata`, CloudburstProtocol `BedrockCodecHelper_v2168`).
        w.write_var_u32(*data_type);
        w.write_u8(*data_type as u8);
        match value {
            MetadataValue::Byte(v) => w.write_u8(*v),
            MetadataValue::Short(v) => w.write_i16_le(*v),
            MetadataValue::Int(v) => w.write_var_i32(*v),
            MetadataValue::Float(v) => w.write_f32_le(*v),
            MetadataValue::String(v) => w.write_string(v),
            MetadataValue::Long(v) => w.write_var_i64(*v),
            MetadataValue::Vec3(v) => {
                w.write_f32_le(v[0]);
                w.write_f32_le(v[1]);
                w.write_f32_le(v[2]);
            }
            MetadataValue::Pos(p) => {
                w.write_var_i32(p[0]);
                w.write_var_i32(p[1]);
                w.write_var_i32(p[2]);
            }
            MetadataValue::Compound(nbt) => w.write_raw(nbt),
        }
    }
}

fn angle_to_byte(angle: f32) -> u8 {
    let wrapped = angle.rem_euclid(360.0);
    ((wrapped * 256.0 / 360.0).round() as i32 & 0xFF) as u8
}

/// Entity metadata flag bits (from PMMP EntityMetadataFlags.php)
#[allow(dead_code)]
/// Entity metadata flag bits (from PMMP EntityMetadataFlags.php)
pub mod entity_flags {
    pub const ONFIRE: i64 = 1 << 0;
    pub const SNEAKING: i64 = 1 << 1;
    pub const RIDING: i64 = 1 << 2;
    pub const SPRINTING: i64 = 1 << 3;
    pub const USING_ITEM: i64 = 1 << 4;
    pub const INVISIBLE: i64 = 1 << 5; // PMMP INVISIBLE = 5
                                       // Animaux et montures : indices gophertunnel `EntityDataFlag*`, relevés sur
                                       // BDS 1.26.52.3 (laisse 30, apprivoisé 28, assis 24, sellé 8).
    pub const TEMPTED: i64 = 1 << 6;
    pub const IN_LOVE: i64 = 1 << 7;
    pub const SADDLED: i64 = 1 << 8;
    /// Creeper chargé (PMMP `EntityMetadataFlags::POWERED` = 9).
    pub const POWERED: i64 = 1 << 9;
    /// Creeper amorcé (PMMP `EntityMetadataFlags::IGNITED` = 10).
    pub const IGNITED: i64 = 1 << 10;
    pub const BABY: i64 = 1 << 11; // PMMP EntityMetadataFlags::BABY = 11
    pub const SITTING: i64 = 1 << 24;
    pub const ANGRY: i64 = 1 << 25;
    pub const INTERESTED: i64 = 1 << 26;
    /// Arbalète chargée (gophertunnel `EntityDataFlagCharged`).
    pub const CHARGED: i64 = 1 << 27;
    pub const TAMED: i64 = 1 << 28;
    pub const LEASHED: i64 = 1 << 30;
    pub const CHESTED: i64 = 1 << 36;
    pub const STANDING: i64 = 1 << 39;
    /// Sort en cours (évocateur), gophertunnel `EntityDataFlagCasting`.
    pub const CASTING: i64 = 1 << 42;
    /// Charge du vex (gophertunnel `EntityDataFlagCharging`, relevé sur BDS 1.26.70.3).
    pub const CHARGING: i64 = 1 << 43;
    pub const SHEARED: i64 = 1 << 31; // PMMP EntityMetadataFlags::SHEARED = 31
    pub const CAN_SHOW_NAMETAG: i64 = 1 << 14; // PMMP = 14 (was wrongly at bit 5!)
    pub const NO_AI: i64 = 1 << 16; // aka IMMOBILE — disables client physics
    pub const SILENT: i64 = 1 << 17; // no footstep/ambient sounds
    /// Araignée qui grimpe à un mur (relevé sur BDS 1.26.66.1 : levé au contact du mur, baissé au sommet).
    pub const WALLCLIMBING: i64 = 1 << 18;
    pub const CAN_CLIMB: i64 = 1 << 19;
    pub const CAN_FLY: i64 = 1 << 21;
    pub const RESTING: i64 = 1 << 23;
    pub const MOVING: i64 = 1 << 34; // PMMP EntityMetadataFlags::MOVING
    pub const BREATHING: i64 = 1 << 35; // NOT in water
    pub const HAS_COLLISION: i64 = 1 << 48;
    pub const HAS_GRAVITY: i64 = 1 << 49; // AFFECTED_BY_GRAVITY
    pub const FIRE_IMMUNE: i64 = 1 << 50;

    /// Drapeaux d'un joueur en jeu. `CAN_CLIMB` est indispensable : sans lui,
    /// le client ne grimpe pas aux échelles ni aux lianes (PMMP
    /// `Entity::syncNetworkData`, BDS 1.26.52.3). Pas de `CAN_SHOW_NAMETAG` :
    /// PMMP le pose, BDS 1.26.66.1 ne l'envoie ni au joueur lui-même ni aux
    /// autres (bits 19, 35, 48 et 49 seulement, après l'apparition).
    pub const PLAYER_BASE: i64 = BREATHING | HAS_GRAVITY | HAS_COLLISION | CAN_CLIMB;
    /// Seconde série de drapeaux d'un joueur (clé 92) : bits 25 et 45, toujours posés par BDS 1.26.70.3.
    pub const PLAYER_BASE_2: i64 = (1 << 25) | (1 << 45);
}

/// Métadonnées complètes d'un joueur, clé par clé comme le premier SetActorData que BDS 1.26.70.3 envoie au joueur
/// (74 clés, types et valeurs relevés dans ses octets, harnais `connexion/metadonnees-joueur`). Le serveur remplace
/// ensuite les clés qui suivent l'état du joueur (air, sommeil, mort, effets…). `player_index` (clé 27) : rang du
/// joueur dans la liste des joueurs, à partir de 1.
pub fn player_metadata(
    name: &str,
    flags: i64,
    player_index: i32,
) -> Vec<(u32, u32, MetadataValue)> {
    use MetadataValue::{Byte, Compound, Float, Int, Long, Pos, Short, String as Text, Vec3};
    /// Réserve d'air d'un joueur, en ticks (PMMP `Living::maxBreathTicks`, BDS).
    const MAX_AIR_TICKS: i16 = 300;
    let empty = || Text(String::new());
    vec![
        (0, 7, Long(flags)),
        (1, 2, Int(1)),
        (2, 2, Int(0)),
        (3, 0, Byte(0)), // couleur
        (4, 4, Text(name.to_string())),
        (5, 7, Long(-1)), // propriétaire
        (6, 7, Long(0)),  // cible
        (7, 1, Short(MAX_AIR_TICKS)),
        (22, 0, Byte(0)),
        (26, 0, Byte(0)), // drapeaux du joueur (sommeil)
        (27, 2, Int(player_index)),
        (28, 6, Pos([0; 3])), // lit
        (37, 7, Long(0)),
        (39, 0, Byte(0)),
        (42, 1, Short(MAX_AIR_TICKS)),
        (43, 2, Int(0)),
        (44, 0, Byte(0)),
        (45, 2, Int(0)),
        (46, 2, Int(0)),
        (55, 2, Int(-1)),
        (57, 0, Byte(0)),
        (58, 3, Float(0.0)),
        (59, 0, Byte(0)),
        (60, 3, Float(0.0)),
        (70, 0, Byte(0)),
        (71, 4, empty()),
        (72, 4, empty()),
        (73, 0, Byte(1)),
        (75, 2, Int(0)),
        (76, 2, Int(0)),
        (77, 2, Int(0)),
        (78, 2, Int(-1)),
        (81, 0, Byte(1)), // nom toujours affiché
        (82, 0, Byte(0)),
        (84, 4, empty()), // score
        (88, 7, Long(-1)),
        (91, 2, Int(0)),
        (92, 7, Long(entity_flags::PLAYER_BASE_2)),
        (100, 4, empty()),
        (101, 2, Int(0)),
        (102, 2, Int(0)),
        (103, 2, Int(0)),
        (104, 2, Int(0)),
        (106, 2, Int(3)),
        (107, 0, Byte(1)),
        (108, 3, Float(8.0)),
        (109, 3, Float(16.0)),
        (110, 4, Text("ambient".to_string())),
        (111, 3, Float(1.0)),
        (114, 2, Int(0)),
        (115, 2, Int(0)),
        (116, 2, Int(0)),
        (117, 2, Int(0)),
        // Compound vide en NBT réseau : type 10, nom vide, fin.
        (118, 5, Compound(vec![0x0a, 0x00, 0x00])),
        (119, 0, Byte(0)),
        (120, 3, Float(0.0)), // gel
        (124, 3, Float(1.0)),
        (125, 2, Int(20)),
        (126, 2, Int(620)),
        (127, 6, Pos([0; 3])),           // lieu de la dernière mort
        (128, 2, Int(0)),                // sa dimension
        (129, 0, Byte(0)),               // déjà mort
        (130, 8, Vec3([0.6, 1.8, 0.0])), // boîte de collision
        (131, 7, Long(0)),               // effets visibles
        (132, 4, empty()),
        (133, 8, Vec3([0.0; 3])),
        (134, 3, Float(0.0)),
        (135, 3, Float(0.0)),
        (136, 2, Int(-1)),
        (137, 2, Int(-1)),
        (138, 2, Int(-1)),
        (140, 3, Float(64.0)),
        (141, 0, Byte(2)),
        (142, 0, Byte(0)),
    ]
}

/// Clés que BDS 1.26.70.3 ajoute dans l'AddPlayer d'un joueur vu par les autres (81 clés au lieu de 74, harnais
/// `panneaux/texte-autre-joueur` et `paquets-du-client/couleurs-des-joueurs`) : échelle, largeur, hauteur et quatre
/// clés à zéro.
pub fn add_player_extra_metadata() -> [(u32, u32, MetadataValue); 7] {
    [
        (10, 0, MetadataValue::Byte(0)),
        (38, 3, MetadataValue::Float(1.0)),
        (53, 3, MetadataValue::Float(0.6)),
        (54, 3, MetadataValue::Float(1.8)),
        (56, 8, MetadataValue::Vec3([0.0; 3])),
        (74, 0, MetadataValue::Byte(0)),
        (139, 7, MetadataValue::Long(0)),
    ]
}

impl SetActorData {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u64(self.runtime_entity_id);
        write_actor_metadata(&mut w, &self.metadata);
        // PropertySyncData (PMMP) — BEFORE tick!
        w.write_var_u32(0); // property_int_count
        w.write_var_u32(0); // property_float_count
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// SetActorData qui porte aussi les propriétés d'entité : BDS 1.26.70.3 envoie la liste entière quand une
    /// propriété change (abeille qui prend le nectar, `minecraft:has_nectar`).
    pub fn encode_with_properties(&self, properties: &super::entity::ActorProperties) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(128);
        w.write_var_u64(self.runtime_entity_id);
        write_actor_metadata(&mut w, &self.metadata);
        properties.write(&mut w);
        w.write_var_u64(self.tick);
        w.into_bytes()
    }

    /// Player metadata for pre-spawn (NO_AI=true to freeze during chunk loading)
    pub fn player_pre_spawn(runtime_entity_id: u64, name: &str) -> Self {
        // NO_AI fige le joueur pendant le chargement des chunks.
        let flags = entity_flags::PLAYER_BASE | entity_flags::NO_AI;
        Self {
            runtime_entity_id,
            metadata: player_metadata(name, flags, 1),
            tick: 0,
        }
    }

    /// Player metadata for in-game (NO_AI=false, gravity active)
    pub fn player_in_game(runtime_entity_id: u64, name: &str) -> Self {
        // Sans NO_AI : le client applique sa physique.
        Self {
            runtime_entity_id,
            metadata: player_metadata(name, entity_flags::PLAYER_BASE, 1),
            tick: 0,
        }
    }

    /// Drapeaux du joueur seuls (clé 0), comme BDS 1.26.70.3 quand le mode de jeu passe au
    /// spectateur ou en sort (harnais `commandes/gamemode-spectator`) : en spectateur, ceux du
    /// joueur en jeu sans `HAS_COLLISION`.
    pub fn player_game_mode_flags(runtime_entity_id: u64, spectator: bool, tick: u64) -> Self {
        let flags = if spectator {
            entity_flags::PLAYER_BASE & !entity_flags::HAS_COLLISION
        } else {
            entity_flags::PLAYER_BASE
        };
        Self {
            runtime_entity_id,
            metadata: vec![(0, 7, MetadataValue::Long(flags))],
            tick,
        }
    }
}

// ── ItemStack / ItemStackWrapper ──

/// An item stack with network encoding.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemStack {
    pub id: i32, // network item ID (0 = air/empty)
    pub count: u16,
    pub meta: u32,
    pub block_runtime_id: i32, // for block items, the block runtime ID
    pub extra_data: Vec<u8>,   // raw extra data (empty for basic items)
}

impl ItemStack {
    pub const AIR: Self = Self {
        id: 0,
        count: 0,
        meta: 0,
        block_runtime_id: 0,
        extra_data: Vec::new(),
    };

    pub fn new(id: i32, count: u16, block_runtime_id: i32) -> Self {
        Self {
            id,
            count,
            meta: 0,
            block_runtime_id,
            extra_data: Vec::new(),
        }
    }

    pub fn is_air(&self) -> bool {
        self.id == 0 || self.count == 0
    }
}

/// ItemStackWrapper adds a server-assigned stack ID for inventory tracking.
#[derive(Clone, Debug)]
pub struct ItemStackWrapper {
    pub stack_id: i32,
    pub item: ItemStack,
}

impl ItemStackWrapper {
    pub fn air() -> Self {
        Self {
            stack_id: 0,
            item: ItemStack::AIR,
        }
    }

    pub fn legacy(item: ItemStack) -> Self {
        let stack_id = if item.is_air() { 0 } else { 1 };
        Self { stack_id, item }
    }

    pub fn new(item: ItemStack, stack_id: i32) -> Self {
        Self { stack_id, item }
    }

    /// Encode as `NetworkItemStackDescriptor` (protocole 2168+) : `i16` id,
    /// `u16` count, VarUInt32 aux, net id optionnel (booléen + VarInt32, plus
    /// d'index de variante), VarUInt32 block runtime id, user data. L'air est
    /// entièrement à zéro (« Send fixed Id of 0 for invalid item »).
    /// Réf : gophertunnel `writer.go` `ItemInstance`, CloudburstProtocol
    /// `BedrockCodecHelper_v2168` `writeNetworkItemStackDescriptor`.
    pub fn encode_descriptor(&self, w: &mut ProtoWriter) {
        if self.item.is_air() {
            w.write_i16_le(0);
            w.write_u16_le(0);
            w.write_var_u32(0);
            w.write_bool(false);
            w.write_var_u32(0);
            w.write_byte_array(&[]);
            return;
        }
        w.write_i16_le(self.item.id as i16);
        w.write_u16_le(self.item.count);
        w.write_var_u32(self.item.meta);
        w.write_bool(self.stack_id != 0);
        if self.stack_id != 0 {
            w.write_var_i32(self.stack_id);
        }
        w.write_var_u32(self.item.block_runtime_id as u32);
        if self.item.extra_data.is_empty() {
            w.write_byte_array(&minimal_item_extra_data(self.item.id));
        } else {
            w.write_byte_array(&self.item.extra_data);
        }
    }
}

/// Identifiant réseau du bouclier, posé au démarrage par le serveur depuis son registre d'objets
/// (gophertunnel le lit de la même façon dans la liste d'objets de StartGame) ; 0 tant qu'inconnu.
static SHIELD_NETWORK_ID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Déclare l'identifiant réseau du bouclier, dont les données d'objet finissent par un horodatage
/// de blocage (PMMP `ItemStackExtraDataShield`, gophertunnel `ItemStack` : `blockingTick` i64).
pub fn set_shield_network_id(id: i32) {
    SHIELD_NETWORK_ID.store(id, std::sync::atomic::Ordering::Relaxed);
}

fn minimal_item_extra_data(item_id: i32) -> Vec<u8> {
    // PMMP `ItemStackExtraData::write` / gophertunnel `ItemInstance` pour un objet sans NBT ni
    // listes canPlaceOn / canDestroy ; nombres en largeur fixe LE, pas en VarInt.
    let mut extra = ProtoWriter::with_capacity(18);
    extra.write_i16_le(0); // NBT length (0 = no NBT compound tag)
    extra.write_i32_le(0); // canPlaceOn count
    extra.write_i32_le(0); // canDestroy count
    let shield = SHIELD_NETWORK_ID.load(std::sync::atomic::Ordering::Relaxed);
    if shield != 0 && item_id == shield {
        extra.write_i64_le(0); // blockingTick
    }
    extra.into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// BDS 1.26.70.3 bytes (suite `panneaux`, first `/tp`): correction of input tick 198 after a teleport.
    #[test]
    fn correct_player_move_prediction_round_trips_bds_bytes() {
        let bds = [
            0x00, 0x00, 0x00, 0x60, 0xc0, 0xb9, 0x9e, 0x49, 0x43, 0x00, 0x00, 0xa0, 0xc0, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0xc6, 0x01,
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
            0x05, 0x01, 0xb3, 0x52, 0x0b, 0x42, 0x00, 0x01, 0xb3, 0xc7, 0x94, 0x41, 0x00, 0x01,
            0x42, 0x01, 0x6c, 0x01, 0x00, 0x00, 0x00, 0x03,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullContainerName {
    pub container_id: u8,
    pub dynamic_id: Option<u32>,
}

impl FullContainerName {
    pub fn new(container_id: u8) -> Self {
        Self {
            container_id,
            dynamic_id: None,
        }
    }

    pub fn encode(&self, w: &mut ProtoWriter) {
        w.write_u8(self.container_id);
        w.write_bool(self.dynamic_id.is_some());
        if let Some(dynamic_id) = self.dynamic_id {
            w.write_u32_le(dynamic_id);
        }
    }
}

/// `ContainerRegistryCleanup` (S→C, 317) : conteneurs dynamiques que le serveur a retirés. BDS 1.26.70.3 l'envoie
/// toutes les 300 ticks environ avec les conteneurs des sacs disparus (conteneur 63, identifiant dynamique), et
/// rien quand la liste est vide (suite `objets`, harnais `pile-*`). Schéma Mojang
/// `ContainerRegistryCleanupPacketPayload.json` (liste de `FullContainerName`, 1 000 au plus), gophertunnel
/// `container_registry_cleanup.go`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerRegistryCleanup {
    pub removed: Vec<FullContainerName>,
}

impl ContainerRegistryCleanup {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(1 + self.removed.len() * 6);
        w.write_var_u32(self.removed.len() as u32);
        for name in &self.removed {
            name.encode(&mut w);
        }
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let count = r.read_var_u32()?;
        let mut removed = Vec::with_capacity(count.min(1000) as usize);
        for _ in 0..count {
            let container_id = r.read_u8()?;
            let dynamic_id = if r.read_bool()? {
                Some(r.read_u32_le()?)
            } else {
                None
            };
            removed.push(FullContainerName {
                container_id,
                dynamic_id,
            });
        }
        Ok(Self { removed })
    }
}

/// `UnlockedRecipes` (S→C, 199) : recettes débloquées du livre de recettes. Schéma Mojang
/// `UnlockedRecipesPacketPayload.json` (`Packet Type` uint32 « Enum-as-Value », puis la liste des noms),
/// gophertunnel `unlocked_recipes.go`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlockedRecipes {
    pub unlock_type: u32,
    pub recipes: Vec<String>,
}

/// Valeurs de `UnlockedRecipes::unlock_type`.
pub mod unlocked_recipes_type {
    pub const EMPTY: u32 = 0;
    /// À la connexion : toutes les recettes déjà débloquées.
    pub const INITIALLY_UNLOCKED: u32 = 1;
    /// En jeu : les recettes que le joueur vient de débloquer.
    pub const NEWLY_UNLOCKED: u32 = 2;
    pub const REMOVE_UNLOCKED: u32 = 3;
    pub const REMOVE_ALL_UNLOCKED: u32 = 4;
}

impl UnlockedRecipes {
    pub fn encode(&self) -> Vec<u8> {
        let mut w =
            ProtoWriter::with_capacity(8 + self.recipes.iter().map(|r| r.len() + 2).sum::<usize>());
        w.write_u32_le(self.unlock_type);
        w.write_var_u32(self.recipes.len() as u32);
        for recipe in &self.recipes {
            w.write_string(recipe);
        }
        w.into_bytes()
    }

    pub fn decode(r: &mut ProtoReader) -> Result<Self, ProtoReadError> {
        let unlock_type = r.read_u32_le()?;
        let count = r.read_var_u32()?;
        let mut recipes = Vec::with_capacity(count.min(8192) as usize);
        for _ in 0..count {
            recipes.push(r.read_string()?);
        }
        Ok(Self {
            unlock_type,
            recipes,
        })
    }
}

// ── InventoryContent (S→C, 0x31) ──

pub struct InventoryContent;

impl InventoryContent {
    /// Encode an empty inventory for a window (all air items).
    pub fn encode_empty(
        window_id: u32,
        slot_count: u32,
        full_container_name: &FullContainerName,
    ) -> Vec<u8> {
        let air = vec![ItemStackWrapper::air(); slot_count as usize];
        Self::encode_items(window_id, &air, full_container_name)
    }

    /// Encode inventory with actual items.
    ///
    /// Layout (PMMP `InventoryContentPacket::encodePayload` 1001 = gophertunnel
    /// `packet/inventory_content.go` 1.26.45) : VarUInt32 windowId, VarUInt32
    /// count + NetworkItemStackDescriptor par slot, FullContainerName, puis
    /// descripteur de l'item de stockage (air).
    pub fn encode_items(
        window_id: u32,
        items: &[ItemStackWrapper],
        full_container_name: &FullContainerName,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(window_id);
        w.write_var_u32(items.len() as u32);
        for item in items {
            item.encode_descriptor(&mut w);
        }
        full_container_name.encode(&mut w);
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.into_bytes()
    }

    /// Content of a dynamic container (a bundle: window 125, container 63 with the `bundle_id`), with the item
    /// that holds it as the storage item, as BDS 1.26.70.3 sends it (suite `sacs`).
    pub fn encode_storage(
        window_id: u32,
        items: &[ItemStackWrapper],
        full_container_name: &FullContainerName,
        storage: &ItemStackWrapper,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(256);
        w.write_var_u32(window_id);
        w.write_var_u32(items.len() as u32);
        for item in items {
            item.encode_descriptor(&mut w);
        }
        full_container_name.encode(&mut w);
        storage.encode_descriptor(&mut w);
        w.into_bytes()
    }
}

// ── InventorySlot (S→C, 0x32) ──

pub struct InventorySlot;

impl InventorySlot {
    /// Encode a single slot update.
    pub fn encode(window_id: u32, slot: u32, item: &ItemStackWrapper) -> Vec<u8> {
        // Layout (PMMP `InventorySlotPacket::encodePayload`, gophertunnel
        // `packet/inventory_slot.go`) :
        //   VarU32 windowId + VarU32 inventorySlot
        //   writeOptional(containerName)  → bool + FullContainerName::write
        //   writeOptional(storage)        → bool (+ descriptor si présent)
        //   NetworkItemStackDescriptor item
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(window_id);
        w.write_var_u32(slot);
        // containerName : absent chez BDS 1.26.70.3 pour toutes les fenêtres du joueur et des blocs (suites du
        // banc), présent seulement pour un sac (fenêtre 125, conteneur dynamique).
        w.write_bool(false);
        // storage : non utilisé (slots non-bundle) → Optional(false).
        w.write_bool(false);
        item.encode_descriptor(&mut w);
        w.into_bytes()
    }

    /// One slot of a dynamic container (a bundle: window 125, container 63 with the `bundle_id`), with the item
    /// that holds it as the storage item, as BDS 1.26.70.3 sends it (suite `sacs`).
    pub fn encode_storage(
        window_id: u32,
        slot: u32,
        container: &FullContainerName,
        storage: &ItemStackWrapper,
        item: &ItemStackWrapper,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u32(window_id);
        w.write_var_u32(slot);
        w.write_bool(true);
        container.encode(&mut w);
        w.write_bool(true);
        storage.encode_descriptor(&mut w);
        item.encode_descriptor(&mut w);
        w.into_bytes()
    }
}

// ── MobEquipment (S→C, 0x1F) ──

pub struct MobEquipment;

impl MobEquipment {
    /// Encode empty hand (air item).
    ///
    /// Layout (PMMP `MobEquipmentPacket::encodePayload`) : `actorRuntimeId` +
    /// `NetworkItemStackDescriptor item` + `Byte inventorySlot` + `Byte
    /// hotbarSlot` + `Byte windowId`.
    pub fn encode_empty(runtime_entity_id: u64) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        w.write_var_u64(runtime_entity_id);
        ItemStackWrapper::air().encode_descriptor(&mut w);
        w.write_u8(0); // inventory_slot
        w.write_u8(0); // hotbar_slot
        w.write_u8(0); // container_id (inventory)
        w.into_bytes()
    }

    /// Encode with actual held item.
    pub fn encode_item(
        runtime_entity_id: u64,
        item: &ItemStackWrapper,
        hotbar_slot: u8,
    ) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(64);
        w.write_var_u64(runtime_entity_id);
        item.encode_descriptor(&mut w);
        w.write_u8(hotbar_slot); // inventory_slot
        w.write_u8(hotbar_slot); // hotbar_slot
        w.write_u8(0); // container_id (inventory)
        w.into_bytes()
    }
}

// ── UpdateAdventureSettings (S→C, 0x12C) ──

pub struct UpdateAdventureSettings {
    pub no_pvm: bool,
    pub no_mvp: bool,
    pub immutable_world: bool,
    pub show_name_tags: bool,
    pub auto_jump: bool,
}

impl UpdateAdventureSettings {
    /// Default adventure settings for survival (matches PMMP syncAdventureSettings)
    pub fn default_survival() -> Self {
        Self {
            no_pvm: false,
            no_mvp: false,
            immutable_world: false,
            // PMMP envoie vrai ; BDS 1.26.52.3 et 1.26.66.1 envoient faux.
            show_name_tags: false,
            auto_jump: true,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_bool(self.no_pvm);
        w.write_bool(self.no_mvp);
        w.write_bool(self.immutable_world);
        w.write_bool(self.show_name_tags);
        w.write_bool(self.auto_jump);
        w.into_bytes()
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
