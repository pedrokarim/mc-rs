//! Fusée d'artifice. PMMP n'en a pas : port de dragonfly (`entity/firework_behaviour.go`, `item/firework.go`) et
//! d'Allay (`EntityFireworksRocketBaseComponentImpl`, `EntityFireworksRocketPhysicsComponentImpl`).
//!
//! Lancée sur un bloc, la fusée monte seule (vitesse horizontale × 1,15, + 0,04 vers le haut par tick). Lancée en
//! vol plané, elle reste accrochée au joueur, que le client propulse lui-même d'après les métadonnées. À la fin de
//! sa durée elle explose : particules (ActorEvent), sons, et dégâts aux êtres vivants à moins de 5 blocs si elle
//! porte des étoiles.

use mc_rs_nbt::tag::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue};
use mc_rs_proto::packets::world::LevelSoundEvent;
use rand::Rng;

use super::ray::{self, Vec3};
use super::{meta, to_f32, Target};
use crate::combat_packets::{self, actor_event};
use crate::entity::EntityBase;
use crate::item_extra_data::ItemExtraData;
use crate::player::world::World;
use crate::world::chunk_cache::ChunkCache;

/// dragonfly `NewFirework` (Allay `DEFAULT_SIDEWAYS_MOTION_MULTIPLIER`, `DEFAULT_UPWARDS_MOTION`).
const SIDEWAYS_MULTIPLIER: f64 = 1.15;
const UPWARDS_ACCELERATION: f64 = 0.04;
/// Rayon des dégâts de l'explosion.
const BLAST_RADIUS: f64 = 5.0;
/// Forme `FireworkType` de la grosse boule (son `large.blast`).
const SHAPE_HUGE_SPHERE: u8 = 1;
/// Clés de métadonnées propres à la fusée (CloudburstProtocol `Bedrock_v2168` : 16 en NBT, 18 en octet).
const DISPLAY_FIREWORK: u32 = 16;
const CUSTOM_DISPLAY: u32 = 18;
const TYPE_COMPOUND: u32 = 5;
/// Clé 17 d'une fusée invoquée (direction du vol, vecteur), relevée sur BDS 1.26.66.1.
const DIRECTION: u32 = 17;
const TYPE_VEC3: u32 = 8;
const TYPE_LONG: u32 = 7;
/// Fusée de `/summon` : vitesse de l'AddActor et durée avant l'explosion, identiques sur les quatre invocations
/// relevées sur BDS 1.26.66.1 (explosion 28 ticks après l'AddActor, retrait au tick suivant).
const SUMMONED_VELOCITY: f64 = 0.02;
/// Vitesse de l'AddActor d'une fusée tirée à l'arbalète (BDS 1.26.70.3, `armes/arbalete-fusee`).
const CROSSBOW_VELOCITY: f64 = 0.031;
const SUMMONED_LIFETIME: u32 = 28;

/// Une étoile de la fusée : sa forme et son scintillement, seuls utiles au serveur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Explosion {
    shape: u8,
    flicker: bool,
}

/// Une fusée en vol.
#[derive(Debug, Clone)]
pub struct Firework {
    unique_id: i64,
    position: Vec3,
    motion: Vec3,
    yaw: f64,
    pitch: f64,
    pub dimension: i32,
    /// Joueur auquel la fusée est accrochée (runtime ID), lancée en vol plané.
    attached: Option<u64>,
    /// Compound `Fireworks` de l'objet, renvoyé au client dans les métadonnées.
    fireworks: NbtCompound,
    explosions: Vec<Explosion>,
    age: u32,
    lifetime: u32,
    pub despawn: bool,
    send_move: bool,
    /// Fusée de `/summon` (`Firework::summoned`).
    summoned: bool,
    /// Son `launch` au premier tick de vol (fusée tirée à l'arbalète).
    launch_next_tick: bool,
    /// Paquets pour ceux qui voient la fusée, envoyés au prochain `sync`.
    pending: Vec<(u32, Vec<u8>)>,
}

/// Ce que l'explosion fait : dégâts par cible (runtime ID, joueur ou non, dégâts).
#[derive(Debug, Default)]
pub struct Blast {
    pub hits: Vec<(u64, bool, f32)>,
}

/// `Fireworks` de l'objet : vol (`Flight`, 1 par défaut comme Allay) et étoiles.
fn read_fireworks(item: &ItemStack) -> (NbtCompound, u8, Vec<Explosion>) {
    let fireworks = ItemExtraData::parse(&item.extra_data)
        .and_then(|data| data.nbt)
        .and_then(|nbt| match nbt.get("Fireworks") {
            Some(NbtTag::Compound(c)) => Some(c.clone()),
            _ => None,
        });
    let mut fireworks = fireworks.unwrap_or_default();
    let flight = match fireworks.get("Flight") {
        Some(NbtTag::Byte(b)) => *b as u8,
        _ => {
            fireworks.insert("Flight".to_string(), NbtTag::Byte(1));
            1
        }
    };
    if !fireworks.contains_key("Explosions") {
        fireworks.insert("Explosions".to_string(), NbtTag::List(Vec::new()));
    }
    let explosions = match fireworks.get("Explosions") {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|entry| match entry {
                NbtTag::Compound(c) => Some(Explosion {
                    shape: match c.get("FireworkType") {
                        Some(NbtTag::Byte(b)) => *b as u8,
                        _ => 0,
                    },
                    flicker: matches!(c.get("FireworkFlicker"), Some(NbtTag::Byte(1))),
                }),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    (fireworks, flight, explosions)
}

/// L'objet avec son compound `Fireworks` complété (`Flight` 1 et `Explosions` vide s'ils manquent), comme BDS
/// 1.26.70.3 le récrit sur la pile d'où l'arbalète prend une fusée (`armes/arbalete-fusee`).
pub fn with_default_fireworks(item: &ItemStack) -> ItemStack {
    let (fireworks, _, _) = read_fireworks(item);
    let mut item = item.clone();
    crate::item_extra_data::edit_nbt(&mut item, |nbt| {
        nbt.insert("Fireworks".to_string(), NbtTag::Compound(fireworks));
    });
    item
}

/// Durée de vol en ticks : dragonfly `Firework::DecodeNBT` puis `RandomisedDuration`, `(Flight + 1) × 10` et
/// 0 à 11 ticks de plus (Allay compte `Flight × 20`, ce qui ne change rien pour un vol de 1).
fn lifetime(flight: u8, rng: &mut impl Rng) -> u32 {
    (u32::from(flight) + 1) * 10 + rng.gen_range(0..12)
}

/// Dégâts à `distance` blocs (dragonfly `explode`, Allay `explode`).
fn blast_damage(explosions: usize, distance: f64) -> f64 {
    let force = explosions as f64 * 2.0 + 5.0;
    force * ((BLAST_RADIUS - distance) / BLAST_RADIUS).sqrt()
}

impl Firework {
    /// Fusée de l'objet `item` en `position`. `attached` : le joueur en vol plané qui l'a lancée.
    pub fn new(
        item: &ItemStack,
        position: Vec3,
        yaw: f64,
        pitch: f64,
        dimension: i32,
        attached: Option<u64>,
    ) -> Self {
        let (fireworks, flight, explosions) = read_fireworks(item);
        Self {
            unique_id: crate::player_registry::next_entity_id(),
            position,
            motion: [0.0; 3],
            yaw,
            pitch,
            dimension,
            attached,
            fireworks,
            explosions,
            age: 0,
            lifetime: lifetime(flight, &mut rand::thread_rng()),
            despawn: false,
            send_move: false,
            summoned: false,
            launch_next_tick: false,
            pending: Vec::new(),
        }
    }

    /// Fusée tirée à l'arbalète, partie des yeux du tireur. BDS 1.26.70.3 (`armes/arbalete-fusee`) : AddActor aux
    /// yeux à 0,031 bloc par tick dans la direction du regard, son `launch` au tick suivant, explosion à la fin du
    /// vol de l'objet.
    pub fn from_crossbow(
        item: &ItemStack,
        eyes: Vec3,
        direction: Vec3,
        yaw: f64,
        pitch: f64,
        dimension: i32,
    ) -> Self {
        let mut firework = Self::new(item, eyes, yaw, pitch, dimension, None);
        firework.motion = direction.map(|c| c * CROSSBOW_VELOCITY);
        firework.launch_next_tick = true;
        firework
    }

    /// Fusée d'un villageois qui fête la victoire d'un raid (`celebrate_survive` de `villager_v2.json`). Relevé sur BDS
    /// 1.26.70.3 (suite `raids`) : AddActor aux pieds du villageois, 0,03 bloc par tick vers le haut, tangage de 84 à
    /// 90°, son `launch` au tick suivant ; une étoile en éclat (`FireworkType` 4) sans scintillement ni traînée, d'une
    /// couleur et d'un fondu tirés parmi les 16 teintures, vol 1.
    pub fn celebration(feet: [f32; 3], dimension: i32, rng: &mut impl Rng) -> Self {
        let mut star = NbtCompound::new();
        star.insert(
            "FireworkColor".into(),
            NbtTag::ByteArray(vec![rng.gen_range(0..16)]),
        );
        star.insert(
            "FireworkFade".into(),
            NbtTag::ByteArray(vec![rng.gen_range(0..16)]),
        );
        star.insert("FireworkFlicker".into(), NbtTag::Byte(0));
        star.insert("FireworkTrail".into(), NbtTag::Byte(0));
        star.insert("FireworkType".into(), NbtTag::Byte(4));
        let mut firework = Self::new(
            &ItemStack::AIR,
            super::to_f64(feet),
            rng.gen_range(0.0..360.0),
            rng.gen_range(84.0..90.0),
            dimension,
            None,
        );
        firework.fireworks = NbtCompound::new();
        firework.fireworks.insert(
            "Explosions".into(),
            NbtTag::List(vec![NbtTag::Compound(star)]),
        );
        firework.fireworks.insert("Flight".into(), NbtTag::Byte(1));
        firework.explosions = vec![Explosion {
            shape: 4,
            flicker: false,
        }];
        firework.lifetime = lifetime(1, rng);
        firework.motion = [0.0, CROSSBOW_VELOCITY, 0.0];
        firework.launch_next_tick = true;
        firework
    }

    /// Fusée de `/summon` aux pieds donnés, sous l'identifiant réservé par la commande. BDS 1.26.66.1 : AddActor
    /// à 0,02 bloc par tick vers le haut, sans étoile (clé 16 vide), direction (0, 1, 0) en clé 17 et -1 en
    /// clé 18 ; au tick suivant le son `launch` et le drapeau MOVING ; au 28e tick l'ActorEvent 25 avec la clé 16
    /// renvoyée, puis le retrait au tick d'après.
    pub fn summoned(unique_id: i64, feet: [f32; 3], dimension: i32) -> Self {
        let mut firework = Self::new(
            &ItemStack::AIR,
            super::to_f64(feet),
            0.0,
            0.0,
            dimension,
            None,
        );
        firework.unique_id = unique_id;
        firework.fireworks = NbtCompound::new();
        firework.explosions.clear();
        firework.motion = [0.0, SUMMONED_VELOCITY, 0.0];
        firework.lifetime = SUMMONED_LIFETIME;
        firework.summoned = true;
        firework
    }

    pub fn runtime_id(&self) -> u64 {
        self.unique_id as u64
    }

    /// Un tick de jeu. `owner_feet` : position du joueur accroché, s'il est encore là. Renvoie l'explosion
    /// quand la durée est dépassée (Allay : l'âge augmente, puis la fusée explose s'il dépasse la durée).
    pub fn update(
        &mut self,
        cache: &mut ChunkCache,
        owner_feet: Option<Vec3>,
        targets: &[Target],
    ) -> Option<Blast> {
        if self.summoned {
            return self.update_summoned();
        }
        match owner_feet {
            Some(feet) if self.attached.is_some() => {
                self.position = feet;
                self.motion = [0.0; 3];
            }
            _ => {
                // shortcut: la fusée libre traverse les blocs (Allay la bloque, Java la fait exploser), à
                // reprendre avec les collisions des entités du module
                self.motion[0] *= SIDEWAYS_MULTIPLIER;
                self.motion[1] += UPWARDS_ACCELERATION;
                self.motion[2] *= SIDEWAYS_MULTIPLIER;
                for i in 0..3 {
                    self.position[i] += self.motion[i];
                }
            }
        }
        self.send_move = true;
        self.age += 1;
        if self.launch_next_tick && self.age == 1 {
            self.pending.push((
                packet_id::LEVEL_SOUND_EVENT,
                LevelSoundEvent::world_sound(LevelSoundEvent::LAUNCH, to_f32(self.position))
                    .encode(),
            ));
        }
        if self.age <= self.lifetime {
            return None;
        }
        self.despawn = true;
        Some(self.blast(cache, targets))
    }

    /// Tick d'une fusée invoquée : vol de la fusée lancée sur un bloc, son `launch` et MOVING au premier tick,
    /// explosion sans étoile à la fin de la durée, retrait au tick suivant.
    fn update_summoned(&mut self) -> Option<Blast> {
        if self.age >= self.lifetime {
            self.despawn = true;
            return None;
        }
        self.motion[1] += UPWARDS_ACCELERATION;
        for i in 0..3 {
            self.position[i] += self.motion[i];
        }
        self.send_move = true;
        self.age += 1;
        if self.age == 1 {
            self.pending.push((
                packet_id::LEVEL_SOUND_EVENT,
                LevelSoundEvent::world_sound(LevelSoundEvent::LAUNCH, to_f32(self.position))
                    .encode(),
            ));
            self.pending.push((
                packet_id::SET_ACTOR_DATA,
                self.base().metadata_delta_packet(&[meta::FLAGS]),
            ));
        }
        if self.age < self.lifetime {
            return None;
        }
        Some(Blast::default())
    }

    /// Cibles touchées : à moins de 5 blocs (pieds), sans bloc entre la fusée et elles (Allay).
    fn blast(&self, cache: &mut ChunkCache, targets: &[Target]) -> Blast {
        let mut blast = Blast::default();
        if self.explosions.is_empty() {
            return blast;
        }
        for target in targets {
            let feet = [
                (target.bbox.min[0] + target.bbox.max[0]) / 2.0,
                target.bbox.min[1],
                (target.bbox.min[2] + target.bbox.max[2]) / 2.0,
            ];
            let distance = ray::distance_squared(self.position, feet).sqrt();
            if distance > BLAST_RADIUS {
                continue;
            }
            let occluded = distance > 0.0
                && ray::voxels_between(self.position, feet)
                    .into_iter()
                    .any(|block| {
                        cache.is_loaded(block[0], block[2])
                            && ray::block_intercept(
                                cache.get_block(block[0], block[1], block[2]),
                                block,
                                self.position,
                                feet,
                            )
                            .is_some()
                    });
            if !occluded {
                let damage = blast_damage(self.explosions.len(), distance) as f32;
                blast
                    .hits
                    .push((target.runtime_id, target.is_player, damage));
            }
        }
        blast
    }

    /// Paquets de l'explosion : particules, puis un son par étoile (grosse boule ou non) et le scintillement.
    pub fn explosion_packets(&self) -> Vec<(u32, Vec<u8>)> {
        let position = to_f32(self.position);
        let mut packets = vec![(
            packet_id::ACTOR_EVENT,
            combat_packets::encode_actor_event(
                self.runtime_id(),
                actor_event::FIREWORK_PARTICLES,
                0,
            ),
        )];
        if self.summoned {
            packets.push((
                packet_id::SET_ACTOR_DATA,
                self.base().metadata_delta_packet(&[DISPLAY_FIREWORK]),
            ));
        }
        for explosion in &self.explosions {
            let sound = if explosion.shape == SHAPE_HUGE_SPHERE {
                LevelSoundEvent::LARGE_BLAST
            } else {
                LevelSoundEvent::BLAST
            };
            packets.push((
                packet_id::LEVEL_SOUND_EVENT,
                LevelSoundEvent::non_actor(sound, position).encode(),
            ));
            if explosion.flicker {
                packets.push((
                    packet_id::LEVEL_SOUND_EVENT,
                    LevelSoundEvent::non_actor(LevelSoundEvent::TWINKLE, position).encode(),
                ));
            }
        }
        packets
    }

    /// dragonfly `parseEntityMetadata` : drapeaux communs, objet affiché et joueur porteur.
    fn metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        if self.summoned {
            return self.summoned_metadata();
        }
        let mut fireworks = NbtCompound::new();
        fireworks.insert(
            "Fireworks".to_string(),
            NbtTag::Compound(self.fireworks.clone()),
        );
        let mut nbt = Vec::new();
        mc_rs_nbt::write_nbt_network(
            &mut nbt,
            &NbtRoot {
                name: String::new(),
                compound: fireworks,
            },
        );
        let mut md = vec![
            (
                meta::FLAGS,
                meta::TYPE_LONG,
                MetadataValue::Long(entity_flags::HAS_GRAVITY | entity_flags::CAN_CLIMB),
            ),
            (
                meta::BOUNDING_BOX_WIDTH,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.25),
            ),
            (
                meta::BOUNDING_BOX_HEIGHT,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.25),
            ),
            (
                DISPLAY_FIREWORK,
                TYPE_COMPOUND,
                MetadataValue::Compound(nbt),
            ),
        ];
        // Le client propulse le joueur porteur. CloudburstProtocol déclare la clé en octet, Allay y met l'octet bas
        // du runtime ID (dragonfly envoie le runtime ID entier en long).
        // shortcut: propulsion jamais vue sur un vrai client (les bots ne volent pas), à vérifier en jeu
        if let Some(owner) = self.attached {
            md.push((
                CUSTOM_DISPLAY,
                meta::TYPE_BYTE,
                MetadataValue::Byte(owner as u8),
            ));
        }
        md
    }

    /// Métadonnées d'une fusée invoquée (BDS 1.26.66.1) : gravité et collision, MOVING une fois lancée, clé 16
    /// en compound vide, direction et clé 18.
    fn summoned_metadata(&self) -> Vec<(u32, u32, MetadataValue)> {
        let mut flags = entity_flags::HAS_GRAVITY | entity_flags::HAS_COLLISION;
        if self.age > 0 {
            flags |= entity_flags::MOVING;
        }
        let mut nbt = Vec::new();
        mc_rs_nbt::write_nbt_network(
            &mut nbt,
            &NbtRoot {
                name: String::new(),
                compound: NbtCompound::new(),
            },
        );
        vec![
            (meta::FLAGS, meta::TYPE_LONG, MetadataValue::Long(flags)),
            (
                meta::BOUNDING_BOX_WIDTH,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.25),
            ),
            (
                meta::BOUNDING_BOX_HEIGHT,
                meta::TYPE_FLOAT,
                MetadataValue::Float(0.25),
            ),
            (
                DISPLAY_FIREWORK,
                TYPE_COMPOUND,
                MetadataValue::Compound(nbt),
            ),
            (DIRECTION, TYPE_VEC3, MetadataValue::Vec3([0.0, 1.0, 0.0])),
            (CUSTOM_DISPLAY, TYPE_LONG, MetadataValue::Long(-1)),
        ]
    }

    fn base(&self) -> EntityBase {
        let mut base = EntityBase::new(
            "minecraft:fireworks_rocket",
            "minecraft:fireworks_rocket",
            "",
            to_f32(self.position),
            Vec::new(),
            self.metadata(),
        );
        base.entity_unique_id = self.unique_id;
        base.entity_runtime_id = self.runtime_id();
        base.velocity = to_f32(self.motion);
        base.yaw = self.yaw as f32;
        base.pitch = self.pitch as f32;
        base.head_yaw = self.yaw as f32;
        base.body_yaw = self.yaw as f32;
        base.dimension = self.dimension;
        base
    }

    /// Diffusion : apparition, mouvement, disparition.
    pub fn sync(&mut self, world: &mut World) {
        let base = self.base();
        let mut packets = std::mem::take(&mut self.pending);
        if self.send_move && !self.despawn {
            packets.push((
                packet_id::MOVE_ACTOR_ABSOLUTE,
                base.move_absolute_packet(false, false),
            ));
        }
        self.send_move = false;
        super::sync_entity(
            world,
            self.unique_id,
            self.dimension,
            to_f32(self.position),
            self.despawn,
            &packets,
            || base.add_actor_packet(),
        );
    }

    /// Joueur auquel la fusée est accrochée.
    pub fn attached_to(&self) -> Option<u64> {
        self.attached
    }

    pub fn position(&self) -> [f32; 3] {
        to_f32(self.position)
    }

    /// Téléportation (`/tp`) : la fusée repart de `position`.
    pub fn teleport(&mut self, position: [f32; 3]) {
        self.position = super::to_f64(position);
        self.send_move = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifetime_follows_flight() {
        let mut rng = rand::thread_rng();
        for _ in 0..50 {
            let one = lifetime(1, &mut rng);
            assert!((20..32).contains(&one));
            let three = lifetime(3, &mut rng);
            assert!((40..52).contains(&three));
        }
    }

    #[test]
    fn blast_damage_falls_with_distance() {
        // Une étoile : force 7, pleine au centre, nulle à 5 blocs.
        assert!((blast_damage(1, 0.0) - 7.0).abs() < 1e-9);
        assert!((blast_damage(1, 3.75) - 7.0 * 0.5).abs() < 1e-9);
        assert!(blast_damage(2, 5.0).abs() < 1e-9);
    }

    /// Fusée de vol 1 portant une grosse boule qui scintille.
    fn rocket_with_star() -> ItemStack {
        let mut item = crate::block::world::item_stack("minecraft:firework_rocket", 1).unwrap();
        crate::item_extra_data::edit_nbt(&mut item, |nbt| {
            let mut star = NbtCompound::new();
            star.insert("FireworkType".to_string(), NbtTag::Byte(1));
            star.insert("FireworkFlicker".to_string(), NbtTag::Byte(1));
            let mut fireworks = NbtCompound::new();
            fireworks.insert("Flight".to_string(), NbtTag::Byte(1));
            fireworks.insert(
                "Explosions".to_string(),
                NbtTag::List(vec![NbtTag::Compound(star)]),
            );
            nbt.insert("Fireworks".to_string(), NbtTag::Compound(fireworks));
        });
        item
    }

    #[test]
    fn rocket_climbs_then_explodes_on_nearby_targets() {
        let mut cache = crate::block::testing::flat_cache("firework");
        let y = crate::block::testing::ground(&mut cache) as f64;
        let mut firework = Firework::new(&rocket_with_star(), [0.5, y, 0.5], 0.0, 90.0, 0, None);
        let near = Target {
            runtime_id: 7,
            bbox: ray::Aabb::of_entity([1.5, y, 0.5], 0.6, 1.8),
            eye: [1.5, y + 1.62, 0.5],
            is_player: true,
            actor_type: "minecraft:player",
        };
        let mut blast = None;
        let mut ticks = 0;
        while blast.is_none() {
            ticks += 1;
            blast = firework.update(&mut cache, None, &[near]);
        }
        // Vol 1 : 20 à 31 ticks, puis l'explosion au tick suivant.
        assert!((21..=32).contains(&ticks));
        assert!(firework.despawn);
        // La fusée a monté (0,04 de plus par tick) : la cible est hors de portée.
        assert!(blast.unwrap().hits.is_empty());
        // Grosse boule et scintillement : particules, `large.blast`, `twinkle`.
        assert_eq!(firework.explosion_packets().len(), 3);

        // Accrochée au joueur : elle le suit, et l'explosion le touche à bout portant.
        let mut attached = Firework::new(&rocket_with_star(), [0.5, y, 0.5], 0.0, 0.0, 0, Some(7));
        let feet = [1.5, y, 0.5];
        let blast = loop {
            if let Some(blast) = attached.update(&mut cache, Some(feet), &[near]) {
                break blast;
            }
        };
        assert_eq!(attached.position(), [1.5, y as f32, 0.5]);
        assert_eq!(blast.hits.len(), 1);
        assert!((blast.hits[0].2 - 7.0).abs() < 1e-6);
    }

    #[test]
    fn plain_rocket_flies_one_and_has_no_star() {
        let item = crate::block::world::item_stack("minecraft:firework_rocket", 1).unwrap();
        let (fireworks, flight, explosions) = read_fireworks(&item);
        assert_eq!(flight, 1);
        assert!(explosions.is_empty());
        assert!(matches!(fireworks.get("Explosions"), Some(NbtTag::List(l)) if l.is_empty()));
    }
}
