//! Éclair (`minecraft:lightning_bolt`) de `/summon`. PMMP n'en a pas : comportement relevé paquet par paquet
//! sur BDS 1.26.66.1 (harnais `invocations/eclair-*`), réactions des mobs lues dans leurs définitions
//! (bedrock-samples, `minecraft:damage_sensor` filtré sur la famille `lightning`).
//!
//! Au tick où il apparaît : AddActor, puis 5 points de dégâts et 8 s de feu à chaque être vivant de la boîte
//! (3 blocs autour de l'éclair, de 3 sous lui à 9 au-dessus). Au tick suivant : feu posé autour du point
//! d'impact, objets au sol et wagonnets à TNT détruits, sons `thunder` et `explode`, réactions des mobs. Il
//! disparaît après une dizaine à une trentaine de ticks.

use std::collections::HashMap;
use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, AddActor, MetadataValue, MoveActorAbsolute, RemoveEntity, SetActorData,
};
use mc_rs_proto::packets::world::LevelSoundEvent;
use mc_rs_raknet::RakNetServer;
use rand::Rng;

use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::world::BlockWorld;
use crate::connection::Connection;
use crate::entity_interact::state::{keys, meta_int, set_meta, types};
use crate::event::entity::DamageCause;
use crate::item_entities::ItemEntityManager;
use crate::mob_entities::{MobCategory, MobEntity, MobEntityManager, MobKind};
use crate::object_entities::ObjectEntity;
use crate::world::block_registry::BLOCKS;
use crate::world::worlds::Worlds;

const ACTOR_TYPE: &str = "minecraft:lightning_bolt";
/// Dégâts d'un éclair (BDS 1.26.66.1 : 5 points à une vache, un squelette, un joueur en survie ; 4,92 au husk et
/// son armure naturelle).
const DAMAGE: f32 = 5.0;
/// Durée du feu des entités frappées, en ticks de jeu. BDS 1.26.66.1 (harnais `invocations/eclair-feu-golem`, deux
/// golems de fer) : drapeau ONFIRE ôté 160 ticks après l'éclair, sans coup à ce tick-là ; 7 coups de feu en tout.
const BURN_TICKS: u32 = 160;
/// Un coup de feu (1 point, cause `FireTick`) par seconde de feu, le premier une seconde après l'éclair.
const BURN_PERIOD: u32 = 20;
/// Boîte touchée autour de l'éclair : 3 blocs sur les côtés et sous lui, 9 au-dessus (BDS 1.26.66.1 : vaches
/// touchées à 3 blocs de côté et à 4 et 6 au-dessus, épargnée à 4 de côté ; Java `LightningBolt::tick`).
const REACH: f32 = 3.0;
const REACH_UP: f32 = 9.0;
/// Délai de la transformation d'un cochon ou d'un villageois (BDS 1.26.66.1 : nouvel AddActor 15 ticks après
/// le drapeau TRANSFORMING ; « delay » 0,5 s dans la définition).
const TRANSFORM_TICKS: u32 = 15;
/// Tentatives de feu autour du point d'impact, chacune sur un bloc pris au hasard dans le cube 3 × 3 × 3.
/// BDS 1.26.66.1 : 0 à 2 feux sur 9 éclairs au-dessus de la pierre (1,25 en moyenne, ce que donnent quatre
/// tirages qui réussissent une fois sur trois), parfois loin du bloc de l'éclair.
// shortcut: nombre de tentatives déduit de la moyenne relevée, sans la règle doFireTick ni la difficulté (non
// mesurées sur BDS) ; à reprendre si un harnais montre un écart
const FIRE_ATTEMPTS: u32 = 4;
/// Hauteur du son `convert_mooshroom` au-dessus des pieds (BDS 1.26.66.1) et du son de mort du cochon
/// transformé (moitié de sa hauteur).
const MOOSHROOM_SOUND_HEIGHT: f32 = 0.65;
const PIG_SOUND_HEIGHT: f32 = 0.45;
/// Boîte de l'éclair dans ses métadonnées (clés 53 et 54 de BDS).
const WIDTH: f32 = 0.6;
const HEIGHT: f32 = 1.8;

/// Mobs que le feu ne touche pas (`minecraft:fire_immune` dans bedrock-samples) : l'éclair les frappe sans les
/// enflammer.
const FIRE_IMMUNE: &[&str] = &[
    "minecraft:blaze",
    "minecraft:creaking",
    "minecraft:ender_dragon",
    "minecraft:ghast",
    "minecraft:magma_cube",
    "minecraft:npc",
    "minecraft:shulker",
    "minecraft:strider",
    "minecraft:vex",
    "minecraft:warden",
    "minecraft:wither",
    "minecraft:wither_skeleton",
    "minecraft:zoglin",
    "minecraft:zombie_pigman",
];

/// Durée de vie d'un éclair, en ticks de jeu.
// shortcut: loi déduite de 11 éclairs de BDS 1.26.66.1 (groupes autour de 10, 20 et 30 ticks) ; avec les 12
// relevés depuis (harnais `invocations/eclair-durees`), 10 à 13 puis 20 à 34 ticks, rien entre 14 et 19, et ni la
// loi de Java ni celle-ci ne s'y ajustent ; à reprendre avec la loi de BDS (désassemblage) ou une série plus longue
fn lifetime(rng: &mut impl Rng) -> u32 {
    10 * rng.gen_range(1..=3) + rng.gen_range(0..=2)
}

/// Ce que fait l'éclair à un mob de la boîte (`minecraft:damage_sensor` de sa définition).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reaction {
    /// 5 points et le feu.
    Strike,
    /// Coup multiplié par 2 000 (`damage_multiplier` de la tortue ; l'axolotl, qui a le même, n'est pas un mob de
    /// mc-rs).
    Lethal,
    /// Sans dégâts : devient un autre mob (cochon en cochon zombie, villageois en sorcière).
    Transform(MobKind, Option<&'static str>),
    /// Sans dégâts : creeper chargé (`minecraft:become_charged`).
    Charge,
    /// Sans dégâts : meuh-champignon rouge en brune et inversement, son `convert_mooshroom`.
    FlipMooshroom,
    /// Rien (objets, morts).
    None,
}

fn reaction(mob: &MobEntity, difficulty: i32) -> Reaction {
    if mob.health() <= 0.0 || matches!(mob.kind.category(), MobCategory::Object) {
        return Reaction::None;
    }
    // Cochon et villageois : filtre `is_difficulty != peaceful` de leur définition.
    let peaceful = difficulty == 0;
    match mob.kind {
        MobKind::Pig if !peaceful => {
            Reaction::Transform(MobKind::ZombifiedPiglin, Some("mob.pig.death"))
        }
        MobKind::Villager if !peaceful => Reaction::Transform(MobKind::Witch, None),
        MobKind::Creeper => Reaction::Charge,
        MobKind::Mooshroom => Reaction::FlipMooshroom,
        MobKind::Turtle => Reaction::Lethal,
        _ => Reaction::Strike,
    }
}

struct Bolt {
    unique_id: i64,
    dimension: i32,
    position: [f32; 3],
    age: u32,
    lifetime: u32,
    /// Réactions à appliquer au deuxième tick (mob, réaction).
    reactions: Vec<(u64, Reaction)>,
}

struct Transformation {
    runtime_id: u64,
    into: MobKind,
    sound: Option<&'static str>,
    ticks: u32,
}

/// Les éclairs du serveur, les mobs qu'ils ont enflammés et ceux qui se transforment.
#[derive(Default)]
pub struct Lightning {
    bolts: Vec<Bolt>,
    /// Mob enflammé → ticks de feu écoulés.
    // shortcut: le feu des mobs n'existe pas encore ailleurs dans mc-rs, il est tenu ici pour les seuls mobs
    // frappés par un éclair ; à fondre dans une mécanique commune quand le feu des mobs sera écrit
    burning: HashMap<u64, u32>,
    transformations: Vec<Transformation>,
}

/// Ce que le tick des éclairs touche.
pub struct World<'a> {
    pub connections: &'a mut HashMap<SocketAddr, Connection>,
    pub raknet: &'a mut RakNetServer,
    pub mob_entities: &'a mut MobEntityManager,
    pub item_entities: &'a mut ItemEntityManager,
    pub worlds: &'a Worlds,
    pub difficulty: i32,
}

impl Lightning {
    pub fn new() -> Self {
        Self::default()
    }

    /// Éclair de `/summon`, sous l'identifiant réservé par la commande ; il apparaît au prochain `tick`.
    pub fn spawn(&mut self, unique_id: i64, feet: [f32; 3], dimension: i32) {
        self.bolts.push(Bolt {
            unique_id,
            dimension,
            position: feet,
            age: 0,
            lifetime: lifetime(&mut rand::thread_rng()),
            reactions: Vec::new(),
        });
    }

    /// Éclairs vus par les sélecteurs des commandes.
    pub fn objects(&self) -> Vec<ObjectEntity> {
        self.bolts
            .iter()
            .map(|b| ObjectEntity {
                runtime_id: b.unique_id as u64,
                actor_type: ACTOR_TYPE,
                position: b.position,
                dimension: b.dimension,
                size: [WIDTH, HEIGHT],
            })
            .collect()
    }

    /// `/kill` : l'éclair disparaît (RemoveActor seul chez BDS 1.26.66.1). Renvoie sa dimension et le paquet.
    pub fn remove(&mut self, runtime_id: u64) -> Option<(i32, (u32, Vec<u8>))> {
        let i = self
            .bolts
            .iter()
            .position(|b| b.unique_id as u64 == runtime_id)?;
        let bolt = self.bolts.remove(i);
        Some((bolt.dimension, remove_packet(bolt.unique_id)))
    }

    /// `/tp` : nouvelle position de l'éclair.
    pub fn teleport(&mut self, runtime_id: u64, feet: [f32; 3]) -> Option<(i32, (u32, Vec<u8>))> {
        let bolt = self
            .bolts
            .iter_mut()
            .find(|b| b.unique_id as u64 == runtime_id)?;
        bolt.position = feet;
        let payload = MoveActorAbsolute {
            runtime_entity_id: runtime_id,
            position: feet,
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            flags: MoveActorAbsolute::FLAG_TELEPORT,
        }
        .encode();
        Some((bolt.dimension, (packet_id::MOVE_ACTOR_ABSOLUTE, payload)))
    }

    /// Un tick de jeu : éclairs, feu des mobs frappés, transformations.
    pub fn tick(&mut self, world: &mut World) {
        if self.bolts.is_empty() && self.burning.is_empty() && self.transformations.is_empty() {
            return;
        }
        let mut bolts = std::mem::take(&mut self.bolts);
        for bolt in &mut bolts {
            match bolt.age {
                0 => self.strike(world, bolt),
                1 => self.aftermath(world, bolt),
                _ => {}
            }
            bolt.age += 1;
        }
        bolts.retain(|bolt| {
            let done = bolt.age > bolt.lifetime;
            if done {
                let packets = [remove_packet(bolt.unique_id)];
                crate::send_to_dimension(world.connections, world.raknet, bolt.dimension, &packets);
            }
            !done
        });
        // Un éclair invoqué pendant ce tick (aucun ici) garde sa place après les anciens.
        bolts.append(&mut self.bolts);
        self.bolts = bolts;
        self.burn(world);
        self.transform(world);
    }

    /// Premier tick : AddActor, métadonnées, dégâts et feu aux êtres vivants de la boîte.
    fn strike(&mut self, world: &mut World, bolt: &mut Bolt) {
        let on_fire = world
            .worlds
            .get(bolt.dimension)
            .lock()
            .map(|cache| stands_in_air(&BlockWorldView(&cache), bolt.position))
            .unwrap_or(false);
        let mut packets = vec![add_packet(bolt)];
        // BDS 1.26.66.1 : le drapeau ONFIRE de l'éclair, posé dans l'air au ras du sol ; dans l'eau, dans une
        // herbe haute ou en l'air, le SetActorData n'a pas de drapeaux.
        let metadata = if on_fire {
            vec![(0, types::LONG, MetadataValue::Long(entity_flags::ONFIRE))]
        } else {
            vec![(38, types::FLOAT, MetadataValue::Float(1.0))]
        };
        packets.push((
            packet_id::SET_ACTOR_DATA,
            SetActorData {
                runtime_entity_id: bolt.unique_id as u64,
                metadata,
                tick: 0,
            }
            .encode(),
        ));
        crate::send_to_dimension(world.connections, world.raknet, bolt.dimension, &packets);

        let (min, max) = reach(bolt.position);
        let players: Vec<u64> = world
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.current_dimension == bolt.dimension && c.is_alive())
            .filter(|c| intersects(c.feet_position(), 0.6, 1.8, min, max))
            .map(|c| c.entity_runtime_id)
            .collect();
        for runtime_id in players {
            if let Some(conn) = world
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == runtime_id)
            {
                let mut source =
                    crate::player::damage::DamageSource::new(DamageCause::Lightning, DAMAGE);
                conn.attack(&mut source);
                if !source.cancelled {
                    conn.set_on_fire((BURN_TICKS / 20) as i32);
                }
            }
        }

        let hit: Vec<(u64, Reaction, &'static str)> = world
            .mob_entities
            .all()
            .filter(|m| m.base.dimension == bolt.dimension)
            .filter(|m| {
                let (width, height) = m.kind.size();
                intersects(m.base.position, width, height, min, max)
            })
            .map(|m| {
                (
                    m.base.entity_runtime_id,
                    reaction(m, world.difficulty),
                    m.kind.actor_type(),
                )
            })
            .collect();
        for (runtime_id, reaction, actor_type) in hit {
            match reaction {
                Reaction::Strike | Reaction::Lethal => {
                    let damage = if reaction == Reaction::Lethal {
                        DAMAGE * 2000.0
                    } else {
                        DAMAGE
                    };
                    crate::apply_mob_damage_broadcast(
                        world.mob_entities,
                        world.connections,
                        world.raknet,
                        world.item_entities,
                        runtime_id,
                        damage,
                        None,
                        DamageCause::Lightning,
                    );
                    if !FIRE_IMMUNE.contains(&actor_type) {
                        self.ignite(world, runtime_id);
                    }
                }
                Reaction::None => {}
                _ => bolt.reactions.push((runtime_id, reaction)),
            }
        }
    }

    /// Deuxième tick : feu autour de l'impact, objets au sol et wagonnets à TNT détruits, sons, réactions des mobs.
    fn aftermath(&mut self, world: &mut World, bolt: &mut Bolt) {
        if let Ok(mut cache) = world.worlds.get(bolt.dimension).lock() {
            let mut w = BlockWorld::new(&mut cache);
            let mut rng = rand::thread_rng();
            let base = bolt.position.map(|v| v.floor() as i32);
            for _ in 0..FIRE_ATTEMPTS {
                let pos = [
                    base[0] + rng.gen_range(-1..=1),
                    base[1] + rng.gen_range(-1..=1),
                    base[2] + rng.gen_range(-1..=1),
                ];
                place_fire(&mut w, pos);
            }
        }

        let (min, max) = reach(bolt.position);
        let items: Vec<u64> = world
            .item_entities
            .all()
            .filter(|i| i.dimension == bolt.dimension)
            .filter(|i| intersects(i.position, 0.25, 0.25, min, max))
            .map(|i| i.entity_runtime_id)
            .collect();
        for runtime_id in items {
            if let Some(item) = world.item_entities.remove(runtime_id) {
                crate::broadcast_entity_remove_culled(
                    world.connections,
                    world.raknet,
                    item.entity_unique_id,
                    &item.remove_packet(),
                );
            }
        }
        // Wagonnet à TNT : détruit, il rend son objet sans exploser (BDS 1.26.66.1).
        // shortcut: les autres wagonnets et les bateaux frappés ne sont pas relevés, ils restent intacts ici
        let carts: Vec<u64> = world
            .mob_entities
            .all()
            .filter(|m| m.kind == MobKind::TntMinecart && m.base.dimension == bolt.dimension)
            .filter(|m| {
                let (width, height) = m.kind.size();
                intersects(m.base.position, width, height, min, max)
            })
            .map(|m| m.base.entity_runtime_id)
            .collect();
        for runtime_id in carts {
            crate::apply_mob_damage_broadcast(
                world.mob_entities,
                world.connections,
                world.raknet,
                world.item_entities,
                runtime_id,
                f32::MAX,
                None,
                DamageCause::Suicide,
            );
        }

        let sounds: Vec<(u32, Vec<u8>)> = [LevelSoundEvent::THUNDER, LevelSoundEvent::EXPLODE]
            .into_iter()
            .map(|sound| {
                let payload = LevelSoundEvent::actor_sound(
                    sound,
                    bolt.position,
                    ACTOR_TYPE,
                    bolt.unique_id,
                    false,
                )
                .encode();
                (packet_id::LEVEL_SOUND_EVENT, payload)
            })
            .collect();
        crate::send_to_dimension(world.connections, world.raknet, bolt.dimension, &sounds);

        for (runtime_id, reaction) in std::mem::take(&mut bolt.reactions) {
            self.react(world, runtime_id, reaction);
        }
    }

    /// Réaction d'un mob frappé, au deuxième tick de l'éclair.
    fn react(&mut self, world: &mut World, runtime_id: u64, reaction: Reaction) {
        let Some(mob) = world.mob_entities.get_mut(runtime_id) else {
            return;
        };
        let unique = mob.base.entity_unique_id;
        let mut packets = Vec::new();
        match reaction {
            Reaction::Charge => {
                if mob.base.set_entity_flag(entity_flags::POWERED, true) {
                    packets.push((
                        packet_id::SET_ACTOR_DATA,
                        mob.base.metadata_delta_packet(&[keys::FLAGS]),
                    ));
                }
            }
            Reaction::Transform(into, sound) => {
                if self
                    .transformations
                    .iter()
                    .any(|t| t.runtime_id == runtime_id)
                {
                    return;
                }
                if mob.base.set_entity_flag(TRANSFORMING, true) {
                    packets.push((
                        packet_id::SET_ACTOR_DATA,
                        mob.base.metadata_delta_packet(&[keys::FLAGS]),
                    ));
                }
                self.transformations.push(Transformation {
                    runtime_id,
                    into,
                    sound,
                    ticks: TRANSFORM_TICKS,
                });
            }
            Reaction::FlipMooshroom => {
                let brown = meta_int(&mob.base, keys::VARIANT) == Some(1);
                let mut position = mob.base.position;
                position[1] += MOOSHROOM_SOUND_HEIGHT;
                packets.push((
                    packet_id::LEVEL_SOUND_EVENT,
                    LevelSoundEvent::actor_sound(
                        "convert_mooshroom",
                        position,
                        mob.kind.actor_type(),
                        unique,
                        mob.baby,
                    )
                    .encode(),
                ));
                set_meta(
                    &mut mob.base,
                    keys::VARIANT,
                    types::INT,
                    MetadataValue::Int(if brown { 0 } else { 1 }),
                );
                packets.push((
                    packet_id::SET_ACTOR_DATA,
                    mob.base.metadata_delta_packet(&[keys::VARIANT]),
                ));
            }
            Reaction::Strike | Reaction::Lethal | Reaction::None => {}
        }
        for (id, payload) in packets {
            crate::broadcast_entity_packet_culled(
                world.connections,
                world.raknet,
                unique,
                id,
                &payload,
            );
        }
    }

    /// Met le feu à un mob frappé : drapeau ONFIRE, puis un coup de feu par seconde (`burn`).
    fn ignite(&mut self, world: &mut World, runtime_id: u64) {
        let Some(mob) = world.mob_entities.get_mut(runtime_id) else {
            return;
        };
        self.burning.insert(runtime_id, 0);
        if mob.base.set_entity_flag(entity_flags::ONFIRE, true) {
            let unique = mob.base.entity_unique_id;
            let payload = mob.base.metadata_delta_packet(&[keys::FLAGS]);
            crate::broadcast_entity_packet_culled(
                world.connections,
                world.raknet,
                unique,
                packet_id::SET_ACTOR_DATA,
                &payload,
            );
        }
    }

    /// Feu des mobs frappés : 1 point par seconde, drapeau retiré à la fin.
    fn burn(&mut self, world: &mut World) {
        let mut done = Vec::new();
        let mut hits = Vec::new();
        for (&runtime_id, elapsed) in &mut self.burning {
            *elapsed += 1;
            if *elapsed >= BURN_TICKS {
                done.push(runtime_id);
            } else if *elapsed % BURN_PERIOD == 0 {
                hits.push(runtime_id);
            }
        }
        for runtime_id in hits {
            crate::apply_mob_damage_broadcast(
                world.mob_entities,
                world.connections,
                world.raknet,
                world.item_entities,
                runtime_id,
                1.0,
                None,
                DamageCause::FireTick,
            );
        }
        self.burning
            .retain(|id, _| world.mob_entities.get(*id).is_some());
        for runtime_id in done {
            self.burning.remove(&runtime_id);
            let Some(mob) = world.mob_entities.get_mut(runtime_id) else {
                continue;
            };
            if mob.base.set_entity_flag(entity_flags::ONFIRE, false) {
                let unique = mob.base.entity_unique_id;
                let payload = mob.base.metadata_delta_packet(&[keys::FLAGS]);
                crate::broadcast_entity_packet_culled(
                    world.connections,
                    world.raknet,
                    unique,
                    packet_id::SET_ACTOR_DATA,
                    &payload,
                );
            }
        }
    }

    /// Transformations arrivées à terme : l'ancien mob disparaît (son de la définition), le nouveau apparaît à
    /// sa place, tourné comme lui.
    fn transform(&mut self, world: &mut World) {
        let mut due = Vec::new();
        self.transformations.retain_mut(|t| {
            t.ticks = t.ticks.saturating_sub(1);
            if t.ticks == 0 {
                due.push((t.runtime_id, t.into, t.sound));
                false
            } else {
                true
            }
        });
        for (runtime_id, into, sound) in due {
            let Some(old) = world.mob_entities.remove(runtime_id) else {
                continue;
            };
            self.burning.remove(&runtime_id);
            crate::broadcast_entity_remove_culled(
                world.connections,
                world.raknet,
                old.base.entity_unique_id,
                &old.remove_packet(),
            );
            if let Some(sound) = sound {
                let mut position = old.base.position;
                position[1] += PIG_SOUND_HEIGHT;
                let payload = [(
                    packet_id::LEVEL_SOUND_EVENT,
                    LevelSoundEvent::world_sound(sound, position).encode(),
                )];
                crate::send_to_dimension(
                    world.connections,
                    world.raknet,
                    old.base.dimension,
                    &payload,
                );
            }
            let mut mob = MobEntity::spawn(into, old.base.position);
            mob.base.yaw = old.base.yaw;
            mob.base.head_yaw = old.base.head_yaw;
            mob.base.body_yaw = old.base.body_yaw;
            mob.base.dimension = old.base.dimension;
            world.mob_entities.insert(mob);
        }
    }
}

/// Drapeau TRANSFORMING (55) de PMMP `EntityMetadataFlags`.
const TRANSFORMING: i64 = 1 << 55;

fn remove_packet(unique_id: i64) -> (u32, Vec<u8>) {
    (
        packet_id::REMOVE_ACTOR,
        RemoveEntity {
            entity_unique_id: unique_id,
        }
        .encode(),
    )
}

/// AddActor de l'éclair (BDS 1.26.66.1) : sans drapeaux, boîte de 0,6 × 1,8.
// shortcut: BDS envoie les quelque 60 clés de base communes à toutes les entités, mc-rs ces quatre, à compléter
// avec le modèle des métadonnées des entités non vivantes
fn add_packet(bolt: &Bolt) -> (u32, Vec<u8>) {
    let payload = AddActor {
        entity_unique_id: bolt.unique_id,
        entity_runtime_id: bolt.unique_id as u64,
        actor_type: ACTOR_TYPE.to_string(),
        position: bolt.position,
        velocity: [0.0; 3],
        pitch: 0.0,
        yaw: 0.0,
        head_yaw: 0.0,
        body_yaw: 0.0,
        attributes: Vec::new(),
        metadata: vec![
            (0, types::LONG, MetadataValue::Long(0)),
            (38, types::FLOAT, MetadataValue::Float(1.0)),
            (53, types::FLOAT, MetadataValue::Float(WIDTH)),
            (54, types::FLOAT, MetadataValue::Float(HEIGHT)),
        ],
        properties: Default::default(),
        links: Vec::new(),
    }
    .encode();
    (packet_id::ADD_ACTOR, payload)
}

/// Boîte touchée par l'éclair.
fn reach(position: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    (
        [
            position[0] - REACH,
            position[1] - REACH,
            position[2] - REACH,
        ],
        [
            position[0] + REACH,
            position[1] + REACH_UP,
            position[2] + REACH,
        ],
    )
}

/// La boîte d'une entité (pieds, largeur, hauteur) touche la boîte `min`..`max`.
fn intersects(feet: [f32; 3], width: f32, height: f32, min: [f32; 3], max: [f32; 3]) -> bool {
    let half = width / 2.0;
    feet[0] + half > min[0]
        && feet[0] - half < max[0]
        && feet[1] + height > min[1]
        && feet[1] < max[1]
        && feet[2] + half > min[2]
        && feet[2] - half < max[2]
}

/// Lecture seule du monde pour `stands_in_air`.
struct BlockWorldView<'a>(&'a crate::world::chunk_cache::ChunkCache);

impl BlockWorldView<'_> {
    fn get(&self, pos: [i32; 3]) -> u32 {
        self.0
            .peek_block(pos[0], pos[1], pos[2])
            .unwrap_or(BLOCKS.air)
    }
}

/// L'éclair est dans l'air, juste au-dessus d'un bloc plein.
fn stands_in_air(w: &BlockWorldView, position: [f32; 3]) -> bool {
    let feet = position.map(|v| v.floor() as i32);
    let below = [feet[0], feet[1] - 1, feet[2]];
    w.get(feet) == BLOCKS.air && physics::support(w.get(below), Facing::Up).is_full()
}

/// Feu sur un bloc d'air posé sur un bloc plein ou voisin d'un bloc inflammable (BDS 1.26.66.1 : feu au-dessus
/// d'une herbe haute qu'il ne remplace pas).
fn place_fire(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    if !w.is_loaded(pos) || w.get(pos) != BLOCKS.air {
        return false;
    }
    let below = w.get([pos[0], pos[1] - 1, pos[2]]);
    let supported = physics::support(below, Facing::Up).is_full()
        || Facing::ALL
            .iter()
            .any(|f| physics::is_flammable(w.get(f.side(pos))));
    if !supported {
        return false;
    }
    let fire = crate::block::families::fire::with_connections(w, pos, BLOCKS.get("minecraft:fire"));
    w.set(pos, fire);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reach_matches_bds_cows() {
        let (min, max) = reach([0.5, 200.0, 0.5]);
        // Vache à 3 blocs de côté : touchée ; à 4 : épargnée ; à 4 et 6 au-dessus : touchées.
        assert!(intersects([3.5, 200.0, 0.5], 0.9, 1.3, min, max));
        assert!(!intersects([0.5, 200.0, 4.5], 0.9, 1.3, min, max));
        assert!(intersects([0.5, 204.0, 0.5], 0.9, 1.3, min, max));
        assert!(intersects([0.5, 206.0, 0.5], 0.9, 1.3, min, max));
    }

    #[test]
    fn lifetime_stays_in_bds_range() {
        let mut rng = rand::thread_rng();
        for _ in 0..200 {
            assert!((10..=32).contains(&lifetime(&mut rng)));
        }
    }

    #[test]
    fn fire_needs_air_and_support() {
        let mut cache = crate::block::testing::flat_cache("lightning-fire");
        let y = crate::block::testing::ground(&mut cache);
        let mut w = BlockWorld::new(&mut cache);
        // Au ras du sol : oui ; en l'air : non ; dans le sol : non.
        assert!(place_fire(&mut w, [0, y, 0]));
        assert!(!place_fire(&mut w, [2, y + 1, 0]));
        assert!(!place_fire(&mut w, [2, y - 1, 0]));
        assert_eq!(state_name(w.get([0, y, 0])), "fire");
    }

    fn state_name(id: u32) -> &'static str {
        crate::block::state::short_name(id)
    }
}
