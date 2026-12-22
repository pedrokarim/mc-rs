//! Sound packets.

use crate::io::ProtoWriter;

// ── PlaySound (S→C, 0x56) ──
//
// PMMP `PlaySoundPacket.php` : position est encodée en BlockPosition (3 VarInt
// signés), où chaque coord = (coord_block * 8) pour donner une précision 1/8
// de bloc. Le serveur multiplie *8 au write, le client divise /8 au read.

pub struct PlaySound {
    pub sound_name: String,
    pub position: [f32; 3],
    pub volume: f32,
    pub pitch: f32,
    /// Nombre de répétitions (0 : une fois).
    pub loop_count: i32,
    /// Entendu sans limite de distance (musique du juke-box chez BDS 1.26.70.3).
    pub bypass_listener_range_check: bool,
    /// Poignée du son, reprise par `RecordStarted` et `ClientboundUpdateSoundData`.
    pub handle: Option<u64>,
    /// Position de départ de la lecture, en secondes.
    pub playback_position_seconds: Option<f32>,
}

impl PlaySound {
    /// Son simple : une lecture, à portée d'écoute, sans poignée.
    pub fn simple(sound_name: String, position: [f32; 3], volume: f32, pitch: f32) -> Self {
        Self {
            sound_name,
            position,
            volume,
            pitch,
            loop_count: 0,
            bypass_listener_range_check: false,
            handle: None,
            playback_position_seconds: None,
        }
    }
}

impl PlaySound {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(64);
        w.write_string(&self.sound_name);
        w.write_var_i32((self.position[0] * 8.0) as i32);
        w.write_var_i32((self.position[1] * 8.0) as i32);
        w.write_var_i32((self.position[2] * 8.0) as i32);
        w.write_f32_le(self.volume);
        w.write_f32_le(self.pitch);
        // Protocole 2168 : nombre de boucles (VarInt32, 0 = jouer une fois ;
        // gophertunnel `play_sound.go`, schéma `PlaySoundPacketPayload.json`).
        // Protocole 2193 : contournement de la portée d'écoute (faux), puis
        // handle de son serveur (975) et position de lecture en secondes,
        // optionnels absents (CloudburstProtocol `PlaySoundSerializer_v2193`).
        // Protocole 2259 : délai avant la lecture (f32) et options d'attache à une
        // entité, optionnels absents (CloudburstProtocol `PlaySoundSerializer_v2259`).
        w.write_var_i32(self.loop_count);
        w.write_bool(self.bypass_listener_range_check);
        w.write_bool(self.handle.is_some());
        if let Some(handle) = self.handle {
            w.write_u64_le(handle);
        }
        w.write_bool(self.playback_position_seconds.is_some());
        if let Some(seconds) = self.playback_position_seconds {
            w.write_f32_le(seconds);
        }
        // Délai avant la lecture et attache à une entité : absents.
        w.write_bool(false);
        w.write_bool(false);
        w.into_bytes()
    }
}

/// RecordStarted (S→C, 352) : position du juke-box (`BlockPos`, trois VarInt signés) puis poignée du son (u64 LE).
/// Schéma Mojang `RecordStartedPacketPayload.json`, gophertunnel `packet/record_started.go`, CloudburstProtocol
/// `RecordStartedSerializer_v2193`.
pub struct RecordStarted {
    pub position: [i32; 3],
    pub handle: u64,
}

impl RecordStarted {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(24);
        for v in self.position {
            w.write_var_i32(v);
        }
        w.write_u64_le(self.handle);
        w.into_bytes()
    }
}

/// ClientboundUpdateSoundData (S→C, 348) réduit à l'arrêt d'un son : poignée (u64 LE), indice de la variante
/// (VarUInt32), type (u8), sans charge pour `Stop` (0). Schéma Mojang `ClientboundUpdateSoundDataPacketPayload.json`
/// et `Stop.json`, gophertunnel `protocol/sound.go`, CloudburstProtocol `ClientboundUpdateSoundDataSerializer_v2225`.
pub fn stop_sound_handle(handle: u64) -> Vec<u8> {
    use crate::io::ProtoWriter;
    const STOP: u8 = 0;
    let mut w = ProtoWriter::with_capacity(12);
    w.write_u64_le(handle);
    w.write_var_u32(STOP as u32);
    w.write_u8(STOP);
    w.into_bytes()
}

// ── StopSound (S→C, 0x57) ──

pub struct StopSound {
    pub sound_name: String,
    pub stop_all: bool,
    pub stop_legacy_music: bool,
}

impl StopSound {
    pub fn encode(&self) -> Vec<u8> {
        use crate::io::ProtoWriter;
        let mut w = ProtoWriter::with_capacity(32);
        w.write_string(&self.sound_name);
        w.write_bool(self.stop_all);
        w.write_bool(self.stop_legacy_music);
        w.into_bytes()
    }
}

// ── LevelSoundEvent (S→C, 0x7B) ──

pub struct LevelSoundEvent {
    /// Nom de l'événement sonore (`"break"`, `"place"`…). Chaîne sur le fil
    /// depuis le protocole 993 (PMMP `LevelSoundEventPacket`, gophertunnel
    /// `level_sound_event.go`) : l'ancien identifiant numérique n'existe plus.
    pub sound: &'static str,
    pub position: [f32; 3],
    pub extra_data: i32,
    pub entity_type: String,
    pub is_baby_mob: bool,
    pub disable_relative_volume: bool,
    pub actor_unique_id: i64,
}

impl LevelSoundEvent {
    // Noms autoritatifs : BedrockProtocol `types/LevelSoundEvent.php`.
    pub const HIT: &'static str = "hit";
    pub const BREAK: &'static str = "break";
    pub const PLACE: &'static str = "place";
    pub const LAND: &'static str = "land";
    pub const PUMPKIN_CARVE: &'static str = "pumpkin.carve";
    pub const AMBIENT: &'static str = "ambient";
    pub const DEATH: &'static str = "death";
    pub const HURT: &'static str = "hurt";
    pub const ATTACK: &'static str = "attack";
    pub const EXPLODE: &'static str = "explode";
    /// Tonnerre de l'éclair (BDS 1.26.66.1, `/summon lightning_bolt`).
    pub const THUNDER: &'static str = "thunder";
    /// Mèche du creeper (relevé sur BDS 1.26.66.1 ; PMMP `LevelSoundEvent::FUSE`).
    pub const FUSE: &'static str = "fuse";
    /// Apparition d'un mob (`/summon`, œuf d'apparition), relevé sur BDS 1.26.66.1.
    pub const SPAWN: &'static str = "spawn";
    /// Mob qui prend une cible, au tick suivant (relevé sur BDS 1.26.66.1 ; gophertunnel
    /// `SoundEventMobWarning`).
    pub const MOB_WARNING: &'static str = "mob.warning";
    /// Lama en colère prêt à cracher, une seconde avant le crachat (relevé sur BDS 1.26.70.3).
    pub const WARN: &'static str = "warn";
    /// `angry_sound` of `minecraft:angry` (hoglin, zoglin, piglin brute; BDS 1.26.70.3).
    pub const ANGRY: &'static str = "angry";
    /// Phantom qui pique sur sa cible (relevé sur BDS 1.26.70.3).
    pub const SWOOP: &'static str = "swoop";
    /// Ender dragon wing flap and growl (measured on BDS 1.26.70.3, suite `dragon`).
    pub const FLAP: &'static str = "flap";
    pub const MAD: &'static str = "mad";
    pub const SHOOT: &'static str = "shoot";
    /// Feu éteint (gophertunnel `SoundEventExtinguishFire`).
    pub const EXTINGUISH_FIRE: &'static str = "extinguish.fire";
    /// Seaux (CloudburstProtocol `SoundEvent`).
    pub const BUCKET_FILL_WATER: &'static str = "bucket.fill.water";
    pub const BUCKET_FILL_LAVA: &'static str = "bucket.fill.lava";
    pub const BUCKET_EMPTY_WATER: &'static str = "bucket.empty.water";
    pub const BUCKET_EMPTY_LAVA: &'static str = "bucket.empty.lava";
    /// Combat, objets utilisés, armure (noms de gophertunnel `level_sound_event.go`, v1.62.0 ;
    /// constantes PMMP de même nom dans `types/LevelSoundEvent.php`).
    pub const ATTACK_STRONG: &'static str = "attack.strong";
    pub const ATTACK_NODAMAGE: &'static str = "attack.nodamage";
    pub const BURP: &'static str = "burp";
    pub const BOTTLE_EMPTY: &'static str = "bottle.empty";
    pub const EAT: &'static str = "eat";
    pub const DRINK: &'static str = "drink";
    pub const DRINK_MILK: &'static str = "drink.milk";
    pub const DRINK_HONEY: &'static str = "drink.honey";
    pub const THROW: &'static str = "throw";
    pub const BOW: &'static str = "bow";
    pub const BOW_HIT: &'static str = "bow.hit";
    /// Tir d'une flèche par un squelette, relevé sur BDS 1.26.66.1 (noms de gophertunnel
    /// `SoundEventDisappeared`, `SoundEventReappeared`, `SoundEventUndefined`).
    pub const DISAPPEARED: &'static str = "disappeared";
    pub const REAPPEARED: &'static str = "reappeared";
    pub const UNDEFINED: &'static str = "undefined";
    pub const POP: &'static str = "pop";
    pub const GLASS: &'static str = "glass";
    pub const SPLASH: &'static str = "splash";
    pub const ITEM_FIZZ: &'static str = "item.fizz";
    pub const LAUNCH: &'static str = "launch";
    /// Présage et raid, relevés sur BDS 1.26.70.3 : effet reçu (au tick suivant l'ajout) et cor d'une vague.
    pub const APPLY_EFFECT_BAD_OMEN: &'static str = "apply_effect.bad_omen";
    pub const APPLY_EFFECT_RAID_OMEN: &'static str = "apply_effect.raid_omen";
    pub const RAID_HORN: &'static str = "raid.horn";
    pub const CELEBRATE: &'static str = "celebrate";
    pub const BLAST: &'static str = "blast";
    pub const LARGE_BLAST: &'static str = "large.blast";
    pub const TWINKLE: &'static str = "twinkle";
    pub const ITEM_SHIELD_BLOCK: &'static str = "item.shield.block";
    pub const ARMOR_EQUIP_GENERIC: &'static str = "armor.equip_generic";
    pub const ARMOR_EQUIP_CHAIN: &'static str = "armor.equip_chain";
    pub const ARMOR_EQUIP_DIAMOND: &'static str = "armor.equip_diamond";
    pub const ARMOR_EQUIP_GOLD: &'static str = "armor.equip_gold";
    pub const ARMOR_EQUIP_IRON: &'static str = "armor.equip_iron";
    pub const ARMOR_EQUIP_LEATHER: &'static str = "armor.equip_leather";
    pub const ARMOR_EQUIP_ELYTRA: &'static str = "armor.equip_elytra";
    pub const ARMOR_EQUIP_NETHERITE: &'static str = "armor.equip_netherite";
    pub const ARMOR_EQUIP_COPPER: &'static str = "armor.equip_copper";
    pub const ITEM_TRIDENT_THROW: &'static str = "item.trident.throw";
    pub const ITEM_TRIDENT_HIT: &'static str = "item.trident.hit";
    pub const ITEM_TRIDENT_HIT_GROUND: &'static str = "item.trident.hit_ground";
    pub const ITEM_TRIDENT_RETURN: &'static str = "item.trident.return";
    pub const ITEM_TRIDENT_RIPTIDE_1: &'static str = "item.trident.riptide_1";
    pub const ITEM_TRIDENT_RIPTIDE_2: &'static str = "item.trident.riptide_2";
    pub const ITEM_TRIDENT_RIPTIDE_3: &'static str = "item.trident.riptide_3";
    pub const ITEM_TRIDENT_THUNDER: &'static str = "item.trident.thunder";
    pub const CROSSBOW_LOADING_START: &'static str = "crossbow.loading.start";
    pub const CROSSBOW_LOADING_MIDDLE: &'static str = "crossbow.loading.middle";
    pub const CROSSBOW_LOADING_END: &'static str = "crossbow.loading.end";
    pub const CROSSBOW_QUICK_CHARGE_START: &'static str = "crossbow.quick_charge.start";
    pub const CROSSBOW_QUICK_CHARGE_MIDDLE: &'static str = "crossbow.quick_charge.middle";
    pub const CROSSBOW_QUICK_CHARGE_END: &'static str = "crossbow.quick_charge.end";
    pub const CROSSBOW_SHOOT: &'static str = "crossbow.shoot";

    /// Son sans acteur (PMMP `LevelSoundEventPacket::nonActorSound`).
    pub fn non_actor(sound: &'static str, position: [f32; 3]) -> Self {
        Self::block_sound(sound, position, -1)
    }

    /// Son émis « par un joueur » (PMMP `EntityAttackSound`, `ThrowSound` :
    /// type `minecraft:player`, pas d'identifiant d'acteur).
    pub fn player_sound(sound: &'static str, position: [f32; 3]) -> Self {
        Self::actor_sound(sound, position, "minecraft:player", -1, false)
    }

    /// Son de bloc, sans acteur. Type d'entité vide comme chez BDS 1.26.66.1 (`place`, `pop`, `bow`,
    /// `bow.hit` relevés le 4 décembre 2026) ; PMMP envoie `":"`.
    pub fn block_sound(sound: &'static str, position: [f32; 3], block_runtime_id: i32) -> Self {
        Self {
            sound,
            position,
            extra_data: block_runtime_id,
            entity_type: String::new(),
            is_baby_mob: false,
            disable_relative_volume: false,
            actor_unique_id: -1,
        }
    }

    /// Son « monde » non lié à une entité ni un bloc (ex explosion).
    pub fn world_sound(sound: &'static str, position: [f32; 3]) -> Self {
        Self {
            sound,
            position,
            extra_data: -1,
            entity_type: String::new(),
            is_baby_mob: false,
            disable_relative_volume: false,
            actor_unique_id: -1,
        }
    }

    /// Son émis par une entité (mob) : `entity_type` = identifiant réseau
    /// (ex `minecraft:zombie`), nécessaire pour que le client joue le bon son.
    pub fn actor_sound(
        sound: &'static str,
        position: [f32; 3],
        entity_type: impl Into<String>,
        actor_unique_id: i64,
        is_baby_mob: bool,
    ) -> Self {
        Self {
            sound,
            position,
            extra_data: -1,
            entity_type: entity_type.into(),
            is_baby_mob,
            disable_relative_volume: false,
            actor_unique_id,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(32);
        w.write_string(self.sound);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_var_i32(self.extra_data);
        w.write_string(&self.entity_type);
        w.write_bool(self.is_baby_mob);
        w.write_bool(self.disable_relative_volume);
        w.write_i64_le(self.actor_unique_id);
        // Protocole 975 : position de tir optionnelle
        // (`writeOptional(firePosition)`), jamais émise → absente.
        w.write_bool(false);
        w.into_bytes()
    }
}
