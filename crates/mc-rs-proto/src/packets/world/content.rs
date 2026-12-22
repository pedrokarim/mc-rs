//! Items, recipes and trims declared to the client, and the item instance format.

use crate::io::ProtoWriter;

// ── TrimData (S→C, 0x12E) ──

/// Motif de garniture d'armure : gabarit de forge et identifiant du motif.
pub struct TrimPattern {
    pub item: String,
    pub pattern: String,
}

/// Matériau de garniture : identifiant, code couleur de texte (`§h`…), item.
pub struct TrimMaterial {
    pub material: String,
    pub colour: String,
    pub item: String,
}

/// Garnitures d'armure connues du serveur, envoyées au pré-spawn.
///
/// Format (schéma Mojang `TrimDataPacketPayload.json`, gophertunnel
/// `packet/trim_data.go`) : VarUInt32 + motifs (item, identifiant), puis
/// VarUInt32 + matériaux (identifiant, couleur, item), chaînes VarUInt32.
pub struct TrimData {
    pub patterns: Vec<TrimPattern>,
    pub materials: Vec<TrimMaterial>,
}

impl TrimData {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(1024);
        w.write_var_u32(self.patterns.len() as u32);
        for p in &self.patterns {
            w.write_string(&p.item);
            w.write_string(&p.pattern);
        }
        w.write_var_u32(self.materials.len() as u32);
        for m in &self.materials {
            w.write_string(&m.material);
            w.write_string(&m.colour);
            w.write_string(&m.item);
        }
        w.into_bytes()
    }
}

// ── AvailableActorIdentifiers (S→C, 0x77) ──

pub struct AvailableActorIdentifiers {
    pub nbt_data: Vec<u8>,
}

impl AvailableActorIdentifiers {
    pub fn encode(&self) -> Vec<u8> {
        self.nbt_data.clone()
    }
}

// ── CraftingData (S→C, 0x34) — empty ──

pub struct CraftingData;

impl CraftingData {
    /// Nombre de vecteurs précédant `clearRecipes` en 2169 : 8 vecteurs de
    /// recettes typés (shaped, shapeless, multi, user-data shapeless,
    /// shapeless chemistry, shaped chemistry, smithing transform, smithing
    /// trim), puis potions, conteneurs de potion et material reducers
    /// (gophertunnel `packet/crafting_data.go` Marshal, Cloudburst
    /// `CraftingDataSerializer_v2168::serialize`).
    pub const VECTOR_COUNT: usize = 11;

    /// Paquet sans aucune recette : 11 compteurs `VarUInt32` à 0 puis
    /// `clearRecipes = true`.
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16);
        for _ in 0..Self::VECTOR_COUNT {
            w.write_var_u32(0);
        }
        w.write_bool(true); // clearRecipes
        w.into_bytes()
    }
}

// ── NetworkItemInstanceDescriptor (CraftingData, CreativeContent) ──

/// Écrit un item au format `NetworkItemInstanceDescriptor` 2169
/// (JSON Mojang `NetworkItemInstanceDescriptorData.json`, gophertunnel
/// `writer.go` `Item`, Cloudburst `BedrockCodecHelper_v2168::writeItemInstance`) :
/// ```text
/// id               VarInt32 (zigzag)
/// count            u16 LE
/// aux (meta)       VarUInt32
/// blockRuntimeId   VarInt32 (zigzag, contrairement au NetworkItemStackDescriptor)
/// userData         VarUInt32 longueur + octets
/// ```
/// Plus de court-circuit sur l'air depuis 2168 : l'air s'écrit en entier,
/// `00 00 00 00 00 00` (tous les champs à 0, blob vide), exactement comme
/// gophertunnel écrit un `ItemStack{}`.
///
/// `user_data` est le blob déjà construit (cf. [`item_user_data`]) ; vide pour
/// un item non-air = blob minimal sans NBT. Le blob d'un bouclier doit être
/// fourni par l'appelant (il porte un `blockingTick` en plus).
pub fn write_item_instance(
    w: &mut ProtoWriter,
    item_id: i32,
    count: u16,
    meta: u32,
    block_runtime_id: i32,
    user_data: &[u8],
) {
    if item_id == 0 {
        w.write_var_i32(0);
        w.write_u16_le(0);
        w.write_var_u32(0);
        w.write_var_i32(0);
        w.write_var_u32(0); // userData vide
        return;
    }
    w.write_var_i32(item_id);
    w.write_u16_le(count);
    w.write_var_u32(meta);
    w.write_var_i32(block_runtime_id);
    if user_data.is_empty() {
        w.write_byte_array(&item_user_data(None, false));
    } else {
        w.write_byte_array(user_data);
    }
}

/// Construit le blob `userData` d'un item non-air (inchangé 1001 → 2169 ;
/// PMMP `ItemStackExtraData::write`, gophertunnel `writer.go` `itemUserData`,
/// Cloudburst `writeItemInstance`) :
/// ```text
/// i16 LE  marqueur NBT : 0 = pas de NBT ; -1 = suivi de u8 version (1) puis
///         d'un compound NBT little-endian DISQUE (pas le format réseau)
/// u32 LE  nombre de canPlaceOn (toujours 0 ici)
/// u32 LE  nombre de canBreak (toujours 0 ici)
/// [bouclier uniquement] i64 LE blockingTick
/// ```
/// `nbt_le` = compound racine déjà sérialisé en NBT little-endian disque.
pub fn item_user_data(nbt_le: Option<&[u8]>, is_shield: bool) -> Vec<u8> {
    let nbt_len = nbt_le.map_or(0, <[u8]>::len);
    let mut w = ProtoWriter::with_capacity(19 + nbt_len);
    match nbt_le {
        Some(nbt) if !nbt.is_empty() => {
            w.write_i16_le(-1);
            w.write_u8(1); // version du format userData
            w.write_raw(nbt);
        }
        _ => w.write_i16_le(0),
    }
    w.write_u32_le(0); // canPlaceOn
    w.write_u32_le(0); // canBreak
    if is_shield {
        w.write_i64_le(0); // blockingTick
    }
    w.into_bytes()
}

// ── CreativeContent (S→C, 0x91) ──

/// Groupe de l'inventaire créatif (sous-groupe repliable d'un onglet).
pub struct CreativeGroupEntry<'a> {
    /// Onglet : 1 Construction, 2 Nature, 3 Equipment, 4 Items,
    /// 5 ItemCommandOnly (gophertunnel `creative.go`). Octet unique en 2169.
    pub category_id: u8,
    /// Clé de traduction du groupe ; vide pour un groupe anonyme.
    pub category_name: &'a str,
    /// Icône du groupe (0 = air, groupe anonyme).
    pub icon_item_id: i32,
    pub icon_meta: u32,
    pub icon_block_runtime_id: i32,
    /// Blob `userData` de l'icône (cf. [`item_user_data`]).
    pub icon_user_data: &'a [u8],
}

/// Item de l'inventaire créatif.
pub struct CreativeItemEntry<'a> {
    /// `creativeItemNetworkId`, renvoyé par le client dans l'action CraftCreative.
    pub entry_id: u32,
    pub item_id: i32,
    /// Aux value (variante : flèches à effet, bannières colorées…).
    pub meta: u32,
    pub block_runtime_id: i32,
    /// Blob `userData` (cf. [`item_user_data`]), NBT éventuelle comprise.
    pub user_data: &'a [u8],
    /// Index dans le tableau de groupes.
    pub group_id: u32,
}

pub struct CreativeContent;

impl CreativeContent {
    /// Paquet vide (pas d'items en créatif). Utilisé pour les modes non-créatifs.
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_u32(0); // groups count
        w.write_var_u32(0); // items count
        w.into_bytes()
    }

    /// Encode un CreativeContent avec groupes + items.
    ///
    /// Format 2169 (JSON Mojang `CreativeContentPacketPayload`,
    /// `CreativeGroupInfoPayload`, `CreativeItemEntryPayload` ; gophertunnel
    /// `creative.go` ; Cloudburst `CreativeContentSerializer_v2168`) :
    /// ```text
    /// groups_count (VarU32)
    /// for each group: category (u8) + name (string) + icon (NetworkItemInstanceDescriptor)
    /// items_count (VarU32)
    /// for each item: entry_id (VarU32) + item (NetworkItemInstanceDescriptor) + group_index (VarU32)
    /// ```
    /// La catégorie était un `i32 LE` jusqu'au protocole 1001.
    pub fn encode(groups: &[CreativeGroupEntry], items: &[CreativeItemEntry]) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16384);

        // Groupes.
        w.write_var_u32(groups.len() as u32);
        for g in groups {
            w.write_u8(g.category_id);
            w.write_string(g.category_name);
            write_item_instance(
                &mut w,
                g.icon_item_id,
                1,
                g.icon_meta,
                g.icon_block_runtime_id,
                g.icon_user_data,
            );
        }

        // Items.
        w.write_var_u32(items.len() as u32);
        for item in items {
            w.write_var_u32(item.entry_id);
            write_item_instance(
                &mut w,
                item.item_id,
                1,
                item.meta,
                item.block_runtime_id,
                item.user_data,
            );
            w.write_var_u32(item.group_id);
        }

        w.into_bytes()
    }
}

// ── ItemRegistry (S→C, 0x161) — empty ──

pub struct ItemRegistry;

impl ItemRegistry {
    pub fn encode_empty() -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(8);
        w.write_var_u32(0);
        w.into_bytes()
    }
}
