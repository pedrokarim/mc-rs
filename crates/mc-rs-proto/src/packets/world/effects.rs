//! Mob effects, level events and screen animations.

use crate::io::ProtoWriter;

// ── MobEffect (S→C, 0x1C) ──
//
// PMMP MobEffectPacket : actor_runtime_id + event(u8) + effect_id(var_i32)
// + amplifier(var_i32) + particles(bool) + duration_ticks(var_i32)
// + tick(var_u64) + ambient(bool).
pub struct MobEffect {
    pub actor_runtime_id: u64,
    pub event_id: u8, // 1 ADD, 2 MODIFY, 3 REMOVE
    pub effect_id: i32,
    pub amplifier: i32,
    pub particles: bool,
    pub duration_ticks: i32,
    pub tick: u64,
    pub ambient: bool,
}

impl MobEffect {
    pub const EVENT_ADD: u8 = 1;
    pub const EVENT_MODIFY: u8 = 2;
    pub const EVENT_REMOVE: u8 = 3;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(24);
        w.write_var_u64(self.actor_runtime_id);
        w.write_u8(self.event_id);
        w.write_var_i32(self.effect_id);
        w.write_var_i32(self.amplifier);
        w.write_bool(self.particles);
        w.write_var_i32(self.duration_ticks);
        w.write_var_u64(self.tick);
        w.write_bool(self.ambient);
        w.into_bytes()
    }
}

// ── LevelEvent (S→C, 0x19) ──

pub struct LevelEvent {
    pub event_id: i32,
    pub position: [f32; 3],
    pub event_data: i32,
}

impl LevelEvent {
    /// Block destroy particles.
    pub const PARTICLE_DESTROY: i32 = 2001;
    /// Sons et particules des objets (BedrockProtocol `types/LevelEvent.php`).
    pub const SOUND_SHOOT: i32 = 1002;
    pub const SOUND_FIZZ: i32 = 1004;
    pub const SOUND_ENDERMAN_TELEPORT: i32 = 1018;
    pub const SOUND_POP: i32 = 1030;
    pub const SOUND_TOTEM: i32 = 1052;
    /// Cadre et peinture (BedrockProtocol `SOUND_ITEMFRAME_ADD_ITEM`, `SOUND_ITEMFRAME_REMOVE`) :
    /// BDS 1.26.66.1 joue le premier à la pose d'une peinture, le second quand elle tombe.
    pub const SOUND_ITEMFRAME_ADD_ITEM: i32 = 1040;
    pub const SOUND_ITEMFRAME_REMOVE: i32 = 1041;
    /// Objet retiré d'un cadre par un coup, objet de cadre tourné (BedrockProtocol ; 1043 relevé sur BDS 1.26.70.3).
    pub const SOUND_ITEMFRAME_REMOVE_ITEM: i32 = 1043;
    pub const SOUND_ITEMFRAME_ROTATE_ITEM: i32 = 1044;
    /// Œuf de dragon téléporté (BedrockProtocol ; donnée : écart entre départ et arrivée, PMMP
    /// `DragonEggTeleportParticle`).
    pub const PARTICLE_DRAGON_EGG_TELEPORT: i32 = 2010;
    pub const SOUND_ARMOR_STAND_BREAK: i32 = 1060;
    pub const SOUND_ARMOR_STAND_HIT: i32 = 1061;
    pub const SOUND_ARMOR_STAND_PLACE: i32 = 1063;
    pub const PARTICLE_ARMOR_STAND_DESTROY: i32 = 2017;
    /// Particules de destruction d'un bloc sans son (data = état du bloc).
    pub const PARTICLE_DESTROY_NO_SOUND: i32 = 2021;
    pub const PARTICLE_SPLASH: i32 = 2002;
    pub const PARTICLE_EYE_DESPAWN: i32 = 2003;
    /// Impact d'un projectile (BedrockProtocol `PARTICLE_PROJECTILE_HIT`, gophertunnel
    /// `LevelEventParticleGenericSpawn`) : data = identifiant de particule (`ParticleIds`), avec
    /// l'objet en bits hauts pour `ITEM_BREAK` (`objet << 16 | 14`). Forme envoyée par BDS
    /// 1.26.66.1 pour la boule de neige, l'œuf et la potion jetable.
    pub const PARTICLE_PROJECTILE_HIT: i32 = 2009;
    pub const PARTICLE_ENDERMAN_TELEPORT: i32 = 2013;
    /// Particules de coup sur un bloc en cours de cassage (BedrockProtocol
    /// `LevelEvent::PARTICLE_PUNCH_BLOCK`) : data = runtime ID | face << 24.
    pub const PARTICLE_PUNCH_BLOCK: i32 = 2014;
    /// Particules d'explosion (BedrockProtocol `LevelEvent::PARTICLE_EXPLODE`).
    pub const PARTICLE_EXPLODE: i32 = 2025;
    /// Particule de rafale (`ParticlesWindExplosion`).
    pub const PARTICLE_WIND_EXPLOSION: i32 = 3614;
    /// Poussière du coup écrasant de la masse (`ParticleSmashAttackGroundDust`), aux pieds de la cible.
    pub const PARTICLE_SMASH_ATTACK_GROUND_DUST: i32 = 9815;
    /// Start block breaking crack animation (data = break speed * 65535).
    pub const BLOCK_START_BREAK: i32 = 3600;
    /// Stop/remove block breaking crack animation.
    pub const BLOCK_STOP_BREAK: i32 = 3601;
    /// Update block break speed mid-break.
    pub const BLOCK_BREAK_SPEED: i32 = 3602;
    /// Particules de fissure du bloc en cours de cassage, sur sa face basse (gophertunnel
    /// `LevelEventParticlesCrackBlockDown`) ; `+ face` pour les autres faces (3604 haut… 3608 est). Data = état
    /// du bloc, position = centre du bloc.
    pub const PARTICLE_CRACK_BLOCK_DOWN: i32 = 3603;

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(20);
        w.write_var_i32(self.event_id);
        w.write_f32_le(self.position[0]);
        w.write_f32_le(self.position[1]);
        w.write_f32_le(self.position[2]);
        w.write_var_i32(self.event_data);
        w.into_bytes()
    }
}

// ── LevelEventGeneric (S→C, 124) ──
//
// VarInt32 identifiant de l'événement (`LevelEvent`)
// composé NBT réseau sans en-tête ni nom, puis TAG_End. BDS range les clés dans l'ordre des octets de leur
// nom (`std::map` du `CompoundTag`) : `pos10x` avant `pos1x`.

/// Valeur d'une clé du composé d'un `LevelEventGeneric`.
#[derive(Debug, Clone, PartialEq)]
pub enum GenericValue {
    Byte(u8),
    Int(i32),
    Float(f32),
    String(String),
}

/// Événement de niveau à données libres : identifiant et composé de clés.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LevelEventGeneric {
    pub event_id: i32,
    pub data: std::collections::BTreeMap<String, GenericValue>,
}

impl LevelEventGeneric {
    /// Particules d'une explosion (`ParticlesBlockExplosion`), jointes par BDS 1.26.66.1 à chaque explosion,
    /// après la particule 2025 : centre, rayon, nombre de blocs détruits et position de chacun.
    pub const BLOCK_EXPLOSION: i32 = 2026;
    /// Compte des joueurs endormis (`SleepingPlayers`).
    pub const SLEEPING_PLAYERS: i32 = 9801;

    pub fn new(event_id: i32) -> Self {
        Self {
            event_id,
            data: Default::default(),
        }
    }

    pub fn with(mut self, key: impl Into<String>, value: GenericValue) -> Self {
        self.data.insert(key.into(), value);
        self
    }

    /// Événement 2026 d'une explosion de centre `origin` et de rayon `radius` qui détruit `blocks`, dans l'ordre :
    /// `originX` à `originZ`, `pos<i>x` à `pos<i>z` en flottants, `radius`, `size` (relevé sur BDS 1.26.66.1,
    /// cristaux de l'End).
    pub fn block_explosion(origin: [f32; 3], radius: f32, blocks: &[[i32; 3]]) -> Self {
        let mut event = Self::new(Self::BLOCK_EXPLOSION)
            .with("originX", GenericValue::Float(origin[0]))
            .with("originY", GenericValue::Float(origin[1]))
            .with("originZ", GenericValue::Float(origin[2]))
            .with("radius", GenericValue::Float(radius))
            .with("size", GenericValue::Int(blocks.len() as i32));
        for (i, block) in blocks.iter().enumerate() {
            for (axis, value) in ["x", "y", "z"].iter().zip(block) {
                event
                    .data
                    .insert(format!("pos{i}{axis}"), GenericValue::Float(*value as f32));
            }
        }
        event
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(16 + 16 * self.data.len());
        w.write_var_i32(self.event_id);
        for (name, value) in &self.data {
            let tag = match value {
                GenericValue::Byte(_) => 1,
                GenericValue::Int(_) => 3,
                GenericValue::Float(_) => 5,
                GenericValue::String(_) => 8,
            };
            w.write_u8(tag);
            w.write_string(name);
            match value {
                GenericValue::Byte(v) => w.write_u8(*v),
                GenericValue::Int(v) => w.write_var_i32(*v),
                GenericValue::Float(v) => w.write_f32_le(*v),
                GenericValue::String(v) => w.write_string(v),
            }
        }
        w.write_u8(0);
        w.into_bytes()
    }
}

// ── OnScreenTextureAnimation (S→C, 130) ──

/// Animation d'écran d'un effet (schéma Mojang `OnScreenTextureAnimationPacketPayload` : `Effect Id` en uint32 sans
/// compression, gophertunnel `io.Uint32`). BDS 1.26.70.3 l'envoie avec l'identifiant de l'effet : 36 au présage de
/// raid, 29 au Héros du village.
pub struct OnScreenTextureAnimation {
    pub effect_id: u32,
}

impl OnScreenTextureAnimation {
    pub fn encode(&self) -> Vec<u8> {
        let mut w = ProtoWriter::with_capacity(4);
        w.write_u32_le(self.effect_id);
        w.into_bytes()
    }
}
