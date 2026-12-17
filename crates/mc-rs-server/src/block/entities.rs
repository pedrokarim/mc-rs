//! Entités créées par des blocs (`EntityRequest`) : TNT amorcée (PMMP `PrimedTNT`) et bloc qui tombe (PMMP
//! `FallingBlock`). La boucle principale les crée à partir des effets du système de blocs, les fait avancer à chaque
//! tick de jeu et envoie leurs paquets aux joueurs de leur dimension ; l'explosion et la pose du bloc passent par
//! `BlockWorld`, donc par les effets eux aussi.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, AddActor, MetadataValue, MoveActorAbsolute, RemoveEntity, SetActorData,
};
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};

use super::behavior;
use super::facing::Facing;
use super::families::{fire, gravity};
use super::physics;
use super::state;
use super::world::{center, BlockWorld, EntityRequest};
use crate::block_break::HeldTool;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;
use crate::world::worlds::Worlds;

/// PMMP `FallingBlock` et `PrimedTNT` : gravité, frottement de l'air, taille.
const GRAVITY: f32 = 0.04;
const DRAG: f32 = 0.02;
const SIZE: f32 = 0.98;
/// PMMP `Block::getFrictionFactor` par défaut, appliqué au sol.
const GROUND_FRICTION: f32 = 0.6;
/// PMMP `Entity::getOffsetPosition` des deux entités : position envoyée au client.
const NETWORK_OFFSET: f32 = 0.49;
/// PMMP `Entity::entityBaseTick` : sous le monde de plus de 16 blocs, l'entité meurt (dégâts du vide).
const VOID_DEPTH: i32 = 16;
/// Mèche d'une TNT amorcée par `/summon` ou par un bloc allumé, en ticks de jeu.
pub const DEFAULT_FUSE: u32 = 80;
/// Hauteur du centre de l'explosion d'une TNT amorcée, en fraction de sa boîte : relevée sur BDS 1.26.66.1
/// (centre 0,06125 au-dessus des pieds, Java `PrimedTnt::explode`, `getY(0.0625)`), PMMP prend la mi-hauteur.
const EXPLOSION_HEIGHT: f32 = 0.0625;
/// Clé `FUSE_TIME` : ticks restants avant l'explosion, -1 pour aucune mèche.
const FUSE_KEY: u32 = 55;
/// Drapeau `IGNITED`.
const IGNITED: i64 = 1 << 10;
/// Distance parcourue pendant un tick (au carré) au-delà de laquelle une TNT amorcée porte le drapeau MOVING. BDS
/// 1.26.66.1 (harnais `invocations/tnt-en-chute`) : drapeau ôté au cinquième tick, en haut du saut (0,0196 bloc
/// parcouru), remis au sixième (0,05), encore là au tick où la TNT touche le sol et ôté au suivant, dans le
/// SetActorData de la mèche du même tick.
// shortcut: seuil pris à 0,02, la valeur exacte de BDS est entre 0,0196 et 0,05 ; à resserrer avec d'autres
// trajectoires (TNT poussée par une explosion)
const MOVING_DISTANCE_SQ: f32 = 0.02 * 0.02;

/// Corps d'une entité de bloc : position (bas de la boîte), mouvement, sol.
struct Body {
    unique_id: i64,
    position: [f32; 3],
    motion: [f32; 3],
    on_ground: bool,
    fall_distance: f32,
    sent: [f32; 3],
    /// Frottement de l'air avant la gravité, comme le bloc qui tombe de BDS 1.26.70.3 : `motion × 0,98 − 0,04`
    /// (`echafaudage/sable-tombe`, écarts entre positions successives). PMMP applique la gravité d'abord.
    drag_first: bool,
}

impl Body {
    fn new(position: [f32; 3], motion: [f32; 3]) -> Self {
        Self::with_id(crate::player_registry::next_entity_id(), position, motion)
    }

    fn with_id(unique_id: i64, position: [f32; 3], motion: [f32; 3]) -> Self {
        Body {
            unique_id,
            position,
            motion,
            on_ground: false,
            fall_distance: 0.0,
            sent: position,
            drag_first: false,
        }
    }

    /// PMMP `Entity::tryChangeMovement` puis `move` : gravité, frottement, puis déplacement. Renvoie la distance
    /// de chute si l'entité vient de toucher le sol (PMMP `updateFallState`, qui appelle `onHitGround`).
    // shortcut: collisions par bloc entier, sur la colonne du centre de l'entité, au lieu des boîtes de collision
    // de PMMP (une dalle arrête la chute un demi-bloc trop haut), à remplacer quand mc-rs aura la physique des
    // entités de PMMP
    fn step(&mut self, w: &BlockWorld) -> Option<f32> {
        self.step_with(|p| physics::is_solid(w.get(block_of(p))))
    }

    fn step_with(&mut self, solid: impl Fn([f32; 3]) -> bool) -> Option<f32> {
        let mut friction = 1.0 - DRAG;
        self.motion[1] = if self.drag_first {
            self.motion[1] * friction - GRAVITY
        } else {
            (self.motion[1] - GRAVITY) * friction
        };
        if self.on_ground {
            friction *= GROUND_FRICTION;
        }
        self.motion[0] *= friction;
        self.motion[2] *= friction;

        for axis in [0, 2] {
            let mut next = self.position;
            next[axis] += self.motion[axis];
            if solid(next) {
                self.motion[axis] = 0.0;
            } else {
                self.position = next;
            }
        }
        let mut next = self.position;
        next[1] += self.motion[1];
        let was_on_ground = self.on_ground;
        self.on_ground = false;
        if self.motion[1] < 0.0 && solid(next) {
            next[1] = next[1].floor() + 1.0;
            self.motion[1] = 0.0;
            self.on_ground = true;
        }
        let dy = next[1] - self.position[1];
        self.position = next;
        if self.on_ground {
            let fallen = self.fall_distance;
            self.fall_distance = 0.0;
            return (!was_on_ground).then_some(fallen);
        }
        if dy < 0.0 {
            self.fall_distance -= dy;
        }
        None
    }

    fn network_position(&self) -> [f32; 3] {
        [
            self.position[0],
            self.position[1] + NETWORK_OFFSET,
            self.position[2],
        ]
    }

    /// Position envoyée seulement si elle a changé (PMMP `Entity::updateMovement`).
    fn move_packet(&mut self) -> Option<(u32, Vec<u8>)> {
        if self.sent == self.position {
            return None;
        }
        self.sent = self.position;
        let payload = MoveActorAbsolute {
            runtime_entity_id: self.unique_id as u64,
            position: self.network_position(),
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            flags: if self.on_ground {
                MoveActorAbsolute::FLAG_GROUND
            } else {
                0
            },
        }
        .encode();
        Some((packet_id::MOVE_ACTOR_ABSOLUTE, payload))
    }

    fn data_packet(&self, metadata: Vec<(u32, u32, MetadataValue)>) -> (u32, Vec<u8>) {
        let payload = SetActorData {
            runtime_entity_id: self.unique_id as u64,
            metadata,
            tick: 0,
        }
        .encode();
        (packet_id::SET_ACTOR_DATA, payload)
    }

    fn remove_packet(&self) -> (u32, Vec<u8>) {
        let payload = RemoveEntity {
            entity_unique_id: self.unique_id,
        }
        .encode();
        (packet_id::REMOVE_ACTOR, payload)
    }

    fn add_packet(
        &self,
        actor_type: &str,
        mut metadata: Vec<(u32, u32, MetadataValue)>,
    ) -> (u32, Vec<u8>) {
        // PMMP `Entity::syncNetworkData` : échelle et taille de la boîte.
        metadata.extend([
            (38, 3, MetadataValue::Float(1.0)),
            (53, 3, MetadataValue::Float(SIZE)),
            (54, 3, MetadataValue::Float(SIZE)),
        ]);
        let payload = AddActor {
            entity_unique_id: self.unique_id,
            entity_runtime_id: self.unique_id as u64,
            actor_type: actor_type.to_string(),
            position: self.network_position(),
            velocity: self.motion,
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            body_yaw: 0.0,
            attributes: Vec::new(),
            metadata,
            properties: Default::default(),
            links: Vec::new(),
        }
        .encode();
        (packet_id::ADD_ACTOR, payload)
    }

    /// Tombé dans le vide.
    fn in_void(&self, dimension: i32) -> bool {
        let min_y = crate::dimensions::DimensionId::from_id(dimension)
            .map(|d| d.min_y())
            .unwrap_or(-64);
        (self.position[1] as i32) < min_y - VOID_DEPTH
    }
}

fn block_of(p: [f32; 3]) -> [i32; 3] {
    [
        p[0].floor() as i32,
        p[1].floor() as i32,
        p[2].floor() as i32,
    ]
}

struct PrimedTnt {
    dimension: i32,
    body: Body,
    fuse: u32,
    /// Drapeaux de l'entité sans MOVING, et état MOVING envoyé au client.
    flags: i64,
    moving: bool,
}

struct FallingBlock {
    dimension: i32,
    body: Body,
    block: u32,
    /// Arrivée décidée au tick où l'entité touche le sol : bloc à poser et position, posé au tick suivant.
    landing: Option<(Option<u32>, [i32; 3])>,
    /// Ticks avant le RemoveActor, une fois le bloc posé.
    remove_in: Option<u32>,
}

/// Ticks entre la pose du bloc arrivé et le RemoveActor de l'entité, BDS 1.26.70.3 (`echafaudage/sable-tombe`).
const REMOVE_AFTER_LANDING: u32 = 3;

/// Paquets à envoyer aux joueurs d'une dimension.
pub struct Broadcast {
    pub dimension: i32,
    pub packets: Vec<(u32, Vec<u8>)>,
}

/// Dégâts à infliger aux joueurs : par une explosion ou par un bloc qui tombe.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub dimension: i32,
    /// L'entité qui frappe (TNT, bloc qui tombe), pour l'attaquant et le recul.
    pub source_id: u64,
    pub source_position: [f32; 3],
    pub damage: Damage,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Damage {
    /// PMMP `Explosion::explodeB` : dégâts selon la distance au centre, sur `size` blocs (deux fois le rayon de
    /// l'explosion).
    /// `by_block` : l'explosion vient d'un bloc (ancre, lit), cause `BLOCK_EXPLOSION` sans attaquant.
    Explosion {
        center: [f32; 3],
        size: f32,
        by_block: bool,
    },
    /// PMMP `FallingBlock::onHitGround` : entités dans la boîte du bloc à l'arrivée.
    FallingBlock { amount: f32 },
}

impl Damage {
    /// Dégâts reçus par une entité dont les pieds sont en `feet`, `None` hors de portée.
    pub fn amount_at(&self, source: [f32; 3], feet: [f32; 3]) -> Option<f32> {
        match *self {
            Damage::Explosion { center, size, .. } => {
                let d = ((feet[0] - center[0]).powi(2)
                    + (feet[1] - center[1]).powi(2)
                    + (feet[2] - center[2]).powi(2))
                .sqrt()
                    / size;
                if d > 1.0 {
                    return None;
                }
                // shortcut: exposition toujours à 1 (PMMP `Explosion::getExposure` lance des rayons vers la boîte de
                // l'entité), à faire avec les boîtes de collision des entités
                let impact = 1.0 - d;
                Some((((impact * impact + impact) / 2.0) * 8.0 * size + 1.0).floor())
            }
            Damage::FallingBlock { amount } => {
                let inside = (feet[0] - source[0]).abs() < SIZE
                    && (feet[2] - source[2]).abs() < SIZE
                    && (feet[1] - source[1]).abs() < 1.8;
                inside.then_some(amount)
            }
        }
    }
}

/// Ce qu'un tick des entités de blocs a produit.
#[derive(Default)]
pub struct TickOutput {
    pub broadcasts: Vec<Broadcast>,
    pub hits: Vec<Hit>,
}

#[derive(Default)]
pub struct BlockEntities {
    tnt: Vec<PrimedTnt>,
    falling: Vec<FallingBlock>,
}

impl BlockEntities {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.tnt.len() + self.falling.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// TNT amorcée et blocs qui tombent, vus par les sélecteurs des commandes (`object_entities.rs`).
    pub fn objects(&self) -> Vec<crate::object_entities::ObjectEntity> {
        let tnt = self
            .tnt
            .iter()
            .map(|t| (t.dimension, &t.body, "minecraft:tnt"));
        let falling = self
            .falling
            .iter()
            .map(|f| (f.dimension, &f.body, "minecraft:falling_block"));
        tnt.chain(falling)
            .map(
                |(dimension, body, actor_type)| crate::object_entities::ObjectEntity {
                    runtime_id: body.unique_id as u64,
                    actor_type,
                    position: body.position,
                    dimension,
                    size: [SIZE, SIZE],
                },
            )
            .collect()
    }

    /// `/kill` : l'entité disparaît sans exploser ni se poser (BDS 1.26.66.1 : seul le RemoveActor part).
    pub fn remove(&mut self, runtime_id: u64) -> Option<Broadcast> {
        let id = runtime_id as i64;
        if let Some(i) = self.tnt.iter().position(|t| t.body.unique_id == id) {
            let tnt = self.tnt.swap_remove(i);
            return Some(Broadcast {
                dimension: tnt.dimension,
                packets: vec![tnt.body.remove_packet()],
            });
        }
        let i = self.falling.iter().position(|f| f.body.unique_id == id)?;
        let falling = self.falling.swap_remove(i);
        Some(Broadcast {
            dimension: falling.dimension,
            packets: vec![falling.body.remove_packet()],
        })
    }

    /// `/tp` : l'entité repart de `feet`, sans vitesse.
    pub fn teleport(&mut self, runtime_id: u64, feet: [f32; 3]) -> Option<Broadcast> {
        let id = runtime_id as i64;
        let (dimension, body) = self
            .tnt
            .iter_mut()
            .map(|t| (t.dimension, &mut t.body))
            .chain(self.falling.iter_mut().map(|f| (f.dimension, &mut f.body)))
            .find(|(_, b)| b.unique_id == id)?;
        body.position = feet;
        body.motion = [0.0; 3];
        body.fall_distance = 0.0;
        body.sent = feet;
        let payload = MoveActorAbsolute {
            runtime_entity_id: runtime_id,
            position: body.network_position(),
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            flags: MoveActorAbsolute::FLAG_TELEPORT,
        }
        .encode();
        Some(Broadcast {
            dimension,
            packets: vec![(packet_id::MOVE_ACTOR_ABSOLUTE, payload)],
        })
    }

    /// Crée l'entité demandée par un bloc ; renvoie ses paquets d'apparition.
    // shortcut: un joueur qui arrive dans la dimension ou à portée ne reçoit pas les entités déjà en vol (quelques
    // secondes de vie), à faire si le culling des entités de mc-rs les prend un jour en charge
    pub fn spawn(&mut self, dimension: i32, request: EntityRequest) -> Broadcast {
        let packets = match request {
            EntityRequest::PrimedTnt {
                position,
                fuse,
                works_underwater,
            } => self.prime_tnt(
                dimension,
                crate::player_registry::next_entity_id(),
                position,
                fuse,
                works_underwater,
            ),
            EntityRequest::FallingBlock {
                position,
                block,
                unique_id,
            } => {
                // BDS 1.26.70.3 (`echafaudage/sable-tombe`) : position réseau partie de la base du bloc plus 0,5, et
                // deux pas dans le tick où l'entité apparaît, l'un avant l'AddActor, l'autre dans un mouvement
                // envoyé juste après. Rien ne l'arrête dans ces deux pas : le bloc du dessous peut être remplacé.
                let at = [
                    position[0] as f32 + 0.5,
                    position[1] as f32 + 0.5 - NETWORK_OFFSET,
                    position[2] as f32 + 0.5,
                ];
                let mut body = Body::with_id(unique_id, at, [0.0, 0.0, 0.0]);
                body.drag_first = true;
                body.step_with(|_| false);
                body.sent = body.position;
                // PMMP `FallingBlock::syncNetworkData` : VARIANT = identifiant réseau de l'état.
                let flags = entity_flags::HAS_GRAVITY | entity_flags::HAS_COLLISION;
                let metadata = vec![
                    (0, 7, MetadataValue::Long(flags)),
                    (2, 2, MetadataValue::Int(block as i32)),
                ];
                let add = body.add_packet("minecraft:falling_block", metadata);
                body.step_with(|_| false);
                let moved = body.move_packet();
                self.falling.push(FallingBlock {
                    dimension,
                    body,
                    block,
                    landing: None,
                    remove_in: None,
                });
                std::iter::once(add).chain(moved).collect()
            }
            // Items, flèches, effets de balise et explosions : gérés par la boucle principale (entités et joueurs).
            EntityRequest::TakeItem { .. }
            | EntityRequest::ThrowItem { .. }
            | EntityRequest::Projectile { .. }
            | EntityRequest::BeaconEffects { .. }
            | EntityRequest::NoteHeard { .. }
            | EntityRequest::Silverfish { .. }
            | EntityRequest::TrialMob { .. }
            | EntityRequest::TrialOmen { .. }
            | EntityRequest::DiscardMob { .. }
            | EntityRequest::OminousItemSpawner { .. }
            | EntityRequest::Explosion(_) => Vec::new(),
        };
        Broadcast { dimension, packets }
    }

    /// TNT amorcée par `/summon tnt` aux pieds `feet`, sous l'identifiant `unique_id` déjà attribué : la même
    /// entité qu'une TNT allumée chez BDS 1.26.66.1 (mêmes paquets, mèche de 80 ticks), sans le son d'allumage.
    pub fn summon_tnt(&mut self, dimension: i32, unique_id: i64, feet: [f32; 3]) -> Broadcast {
        let packets = self.prime_tnt(dimension, unique_id, feet, DEFAULT_FUSE, false);
        Broadcast { dimension, packets }
    }

    /// PMMP `TNT::ignite` puis `PrimedTNT` : petit saut dans une direction au hasard. Paquets relevés sur BDS
    /// 1.26.66.1 : AddActor sans le drapeau IGNITED et sans mèche (-1), puis dans le même tick un SetActorData qui
    /// pose IGNITED et la mèche moins un tick.
    // shortcut: le SetActorData ne porte que les drapeaux et la mèche, BDS y renvoie toutes les métadonnées de
    // l'AddActor, et l'AddActor n'a pas les quelque 60 clés de base de BDS (air, boîte de collision…) ; à
    // reprendre avec un modèle des entités non vivantes comme `data/mob_metadata_bds.json` pour les mobs
    fn prime_tnt(
        &mut self,
        dimension: i32,
        unique_id: i64,
        position: [f32; 3],
        fuse: u32,
        works_underwater: bool,
    ) -> Vec<(u32, Vec<u8>)> {
        let angle = rand::random::<f32>() * std::f32::consts::TAU;
        let motion = [-angle.sin() * 0.02, 0.2, -angle.cos() * 0.02];
        let body = Body::with_id(unique_id, position, motion);
        // PMMP `PrimedTNT::syncNetworkData` : VARIANT (sous l'eau).
        let flags = entity_flags::HAS_GRAVITY | entity_flags::HAS_COLLISION;
        let add = body.add_packet(
            "minecraft:tnt",
            vec![
                (0, 7, MetadataValue::Long(flags)),
                (2, 2, MetadataValue::Int(works_underwater as i32)),
                (FUSE_KEY, 2, MetadataValue::Int(-1)),
            ],
        );
        let ignite = body.data_packet(vec![
            (0, 7, MetadataValue::Long(flags | IGNITED)),
            (FUSE_KEY, 2, MetadataValue::Int(fuse as i32 - 1)),
        ]);
        self.tnt.push(PrimedTnt {
            dimension,
            body,
            fuse,
            flags: flags | IGNITED,
            moving: false,
        });
        vec![add, ignite]
    }

    /// Un tick de jeu de toutes les dimensions.
    pub fn tick(&mut self, worlds: &Worlds) -> TickOutput {
        let mut out = TickOutput::default();
        if self.is_empty() {
            return out;
        }
        for dim in 0..3 {
            if !self.tnt.iter().any(|t| t.dimension == dim)
                && !self.falling.iter().any(|f| f.dimension == dim)
            {
                continue;
            }
            if let Ok(mut cache) = worlds.get(dim).lock() {
                self.tick_dimension(dim, &mut cache, &mut out);
            }
        }
        out
    }

    /// Un tick de jeu des entités d'une dimension.
    pub fn tick_dimension(&mut self, dim: i32, cache: &mut ChunkCache, out: &mut TickOutput) {
        let mut packets = Vec::new();
        let mut w = BlockWorld::new(cache);

        let mut i = 0;
        while i < self.tnt.len() {
            if self.tnt[i].dimension != dim {
                i += 1;
                continue;
            }
            let tnt = &mut self.tnt[i];
            let before = tnt.body.position;
            tnt.body.step(&w);
            packets.extend(tnt.body.move_packet());
            // Drapeau MOVING d'après la distance parcourue pendant ce tick.
            let moved: f32 = (0..3)
                .map(|a| (tnt.body.position[a] - before[a]).powi(2))
                .sum();
            let moving = moved > MOVING_DISTANCE_SQ;
            let mut metadata = Vec::new();
            if moving != tnt.moving {
                tnt.moving = moving;
                let flags = tnt.flags | if moving { entity_flags::MOVING } else { 0 };
                metadata.push((0, 7, MetadataValue::Long(flags)));
            }
            // PMMP `PrimedTNT::entityBaseTick` : la mèche baisse, l'explosion à zéro. BDS 1.26.66.1 envoie la
            // mèche restante moins un à chaque tick, jusqu'à 0 au tick qui précède l'explosion.
            tnt.fuse = tnt.fuse.saturating_sub(1);
            if tnt.fuse > 0 {
                metadata.push((FUSE_KEY, 2, MetadataValue::Int(tnt.fuse as i32 - 1)));
                packets.push(tnt.body.data_packet(metadata));
            }
            if tnt.fuse == 0 || tnt.body.in_void(dim) {
                let tnt = self.tnt.swap_remove(i);
                let remove = tnt.body.remove_packet();
                if tnt.fuse == 0 {
                    let mut middle = tnt.body.position;
                    middle[1] += SIZE * EXPLOSION_HEIGHT;
                    let radius = crate::explosion::ExplosionSource::Tnt.default_radius();
                    if let Some(hit) =
                        explode(&mut w, dim, middle, tnt.body.unique_id, remove, radius)
                    {
                        out.hits.push(hit);
                    }
                } else {
                    packets.push(remove);
                }
            } else {
                i += 1;
            }
        }

        let mut i = 0;
        while i < self.falling.len() {
            if self.falling[i].dimension != dim {
                i += 1;
                continue;
            }
            let falling = &mut self.falling[i];
            // Bloc posé : l'entité reste jusqu'au RemoveActor.
            if let Some(left) = falling.remove_in.as_mut() {
                *left -= 1;
                if *left == 0 {
                    packets.push(falling.body.remove_packet());
                    self.falling.swap_remove(i);
                } else {
                    i += 1;
                }
                continue;
            }
            // Arrivée décidée au tick précédent : le bloc se pose.
            if let Some((block, pos)) = falling.landing {
                if block.is_some_and(|block| land(&mut w, falling, pos, block)) {
                    falling.remove_in = Some(REMOVE_AFTER_LANDING);
                    i += 1;
                } else {
                    packets.push(falling.body.remove_packet());
                    self.falling.swap_remove(i);
                }
                continue;
            }
            let hit_ground = falling.body.step(&w);
            packets.extend(falling.body.move_packet());
            let mut block = Some(falling.block);
            if let Some(fallen) = hit_ground {
                // PMMP `FallingBlock::onHitGround` : dégâts aux entités dessous, usure de l'enclume.
                let damage = gravity::fall_damage(falling.block, fallen);
                if damage > 0.0 {
                    out.hits.push(Hit {
                        dimension: dim,
                        source_id: falling.body.unique_id as u64,
                        source_position: falling.body.position,
                        damage: Damage::FallingBlock { amount: damage },
                    });
                }
                block = gravity::on_hit_ground(falling.block, fallen, rand::random());
            }
            // PMMP `FallingBlock::entityBaseTick` : le bloc où se trouve le haut de l'entité.
            let half = SIZE / 2.0;
            let p = falling.body.position;
            let pos = block_of([p[0] - half, p[1] + SIZE, p[2] - half]);
            let target = gravity::tick_falling(&w, pos, falling.block);
            let gone = block.is_none() || falling.body.in_void(dim);
            if gone {
                let falling = self.falling.swap_remove(i);
                packets.push(falling.body.remove_packet());
            } else if let Some(target) = target {
                // Poudre de béton arrivée près de l'eau : posée tout de suite.
                if land(&mut w, falling, pos, target) {
                    falling.remove_in = Some(REMOVE_AFTER_LANDING);
                    i += 1;
                } else {
                    packets.push(falling.body.remove_packet());
                    self.falling.swap_remove(i);
                }
            } else {
                if falling.body.on_ground {
                    // BDS 1.26.70.3 pose le bloc au tick qui suit celui où l'entité touche le sol.
                    falling.landing = Some((block, pos));
                }
                i += 1;
            }
        }

        if !packets.is_empty() {
            out.broadcasts.push(Broadcast {
                dimension: dim,
                packets,
            });
        }
    }
}

/// PMMP `FallingBlock::entityBaseTick` à l'arrivée : le bloc se pose s'il le peut, sinon il tombe en item avec le
/// son de casse ; renvoie `true` s'il s'est posé. BDS 1.26.70.3 envoie le bloc posé lié à l'entité
/// (`UpdateBlockSynced`, entité vers bloc).
fn land(w: &mut BlockWorld, falling: &FallingBlock, pos: [i32; 3], result: u32) -> bool {
    let landed_off_grid = falling.body.on_ground
        && (falling.body.position[1] - falling.body.position[1].floor()).abs() > 0.001;
    if !behavior::can_be_replaced(w.get(pos)) || !w.is_loaded(pos) || landed_off_grid {
        // PMMP `Block::asItem` : l'item du bloc lui-même, ce que donne le Toucher de soie.
        let mut as_item = HeldTool::hand();
        as_item.silk_touch = true;
        let drops =
            crate::block_break::drop_stacks(falling.block, &as_item, &mut rand::thread_rng());
        for drop in drops.into_iter().take(1) {
            w.drop_item(falling.body.position, drop);
        }
        w.block_sound("break", pos, result);
        return false;
    }
    let entity = falling.body.unique_id as u64;
    if crate::block::families::scaffolding::is_scaffolding(result) {
        crate::block::families::scaffolding::land(w, pos, result, entity);
    } else {
        w.set_synced(
            pos,
            result,
            entity,
            mc_rs_proto::packets::world::UpdateBlockSynced::ENTITY_TO_BLOCK,
        );
    }
    if falling.body.on_ground {
        if let Some(event) = gravity::land_level_event(result) {
            w.level_event(event, center(pos), 0);
        }
    }
    true
}

/// PMMP `Explosion::explodeA` puis `explodeB` pour une TNT (rayon 4) : particules et son, TNT voisines amorcées
/// (mèche de 10 à 30 ticks), les autres blocs remplacés par de l'air avec une chance de drop de 1 sur 4 (PMMP
/// `$yield` = 100 / rayon). Renvoie les dégâts à infliger aux joueurs.
///
/// `remove` (RemoveActor de la TNT) part entre les particules et le son, comme chez BDS 1.26.66.1.
// shortcut: zone de l'explosion calculée en sphère par `explosion.rs` au lieu des rayons de PMMP freinés par la
// résistance des blocs, et la TNT sous l'eau casse les blocs comme ailleurs (PMMP ne le gère pas non plus), à
// reprendre avec le port de `Explosion::explodeA`
/// Outil de l'explosion pour les drops (PMMP `Explosion::explodeB`) : les blocs qui se cassent à la pioche
/// (`BlockBreakInfo::isExplosionHarvestable`) rendent les drops d'un outil compatible sans enchantement, les autres
/// ceux de la main. BDS 1.26.66.1 : la pierre cassée par un wagonnet à TNT rend de la pierre taillée.
pub(crate) fn explosion_tool(id: u32) -> HeldTool {
    use crate::block_break::tool_type;
    let harvestable =
        crate::block_break::profile(id).is_some_and(|p| p.tool_type & tool_type::PICKAXE != 0);
    if harvestable {
        let mut tool = HeldTool::hand();
        tool.tool_type = tool_type::PICKAXE;
        tool.harvest_level = u8::MAX;
        tool
    } else {
        HeldTool::hand()
    }
}

/// Explosion de TNT (bloc amorcé, wagonnet) : rien sans la règle `tntExplodes`, sinon `blast`. Les blocs cassés
/// lâchent toujours leurs objets, une fois sur `rayon` avec `tntExplosionDropDecay` (BDS 1.26.70.3, cube de terre
/// de 5 × 5 × 5 : 121 terres sur 121 blocs à faux, 29 à vrai ; harnais `survie-regles/tnt-sans-decroissance` et
/// `tnt-decroissance`).
pub(crate) fn explode(
    w: &mut BlockWorld,
    dim: i32,
    middle: [f32; 3],
    source: i64,
    remove: (u32, Vec<u8>),
    radius: f32,
) -> Option<Hit> {
    if !w.rules().tnt_explodes {
        w.packet(remove.0, remove.1);
        return None;
    }
    let explosion = crate::explosion::Explosion {
        radius,
        ..crate::explosion::Explosion::new(crate::explosion::ExplosionSource::Tnt, middle)
    };
    let drop_chance = if w.rules().tnt_explosion_drop_decay {
        1.0 / radius
    } else {
        1.0
    };
    Some(blast(
        w,
        dim,
        explosion,
        source as u64,
        Some(remove),
        drop_chance,
    ))
}

/// Explosion d'un bloc qui part avec elle (PMMP `RespawnAnchor::explode` : le bloc est remplacé par de l'air, puis
/// une explosion incendiaire de `source` au centre du bloc). Relevé sur BDS 1.26.70.3 pour l'ancre (harnais
/// `survie-regles/ancre-explose`) : particule de puissance 5, blocs cassés, feu, objets lâchés une fois sur `rayon`.
pub(crate) fn explode_block(
    w: &mut BlockWorld,
    pos: [i32; 3],
    source: crate::explosion::ExplosionSource,
) -> Hit {
    w.set(pos, BLOCKS.air);
    let explosion = crate::explosion::Explosion {
        fire_chance: crate::explosion::DEFAULT_FIRE_CHANCE,
        ..crate::explosion::Explosion::new(source, center(pos))
    };
    let drop_chance = 1.0 / explosion.radius;
    let dim = w.dimension();
    let mut hit = blast(w, dim, explosion, u64::MAX, None, drop_chance);
    if let Damage::Explosion { by_block, .. } = &mut hit.damage {
        *by_block = true;
    }
    hit
}

/// PMMP `Explosion::explodeA` puis `explodeB` : rayons, particules, son, blocs cassés (la TNT touchée s'allume),
/// objets lâchés avec la probabilité `drop_chance`, feu posé sur les blocs touchés dont le dessous porte, et les
/// dégâts à infliger. `remove` retire l'entité qui explose, entre les particules et le son.
fn blast(
    w: &mut BlockWorld,
    dim: i32,
    explosion: crate::explosion::Explosion,
    source_id: u64,
    remove: Option<(u32, Vec<u8>)>,
    drop_chance: f32,
) -> Hit {
    let middle = explosion.center;
    // Rayons de PMMP `Explosion::explodeA`. Depuis un liquide, aucun bloc ne casse : sa résistance (500) arrête
    // chaque rayon dès le bloc du centre (BDS 1.26.66.1 : wagonnet à TNT qui explose dans la lave, dalle intacte,
    // harnais `invocations/wagonnet-tnt-lave`).
    let mut result = explosion.compute_result(|x, y, z| {
        w.is_loaded([x, y, z])
            .then(|| crate::explosion::blast_resistance(w.get([x, y, z])))
    });
    let fire: Vec<[i32; 3]> = std::mem::take(&mut result.fire_positions)
        .into_iter()
        .filter(|&pos| {
            physics::support(w.get(Facing::Down.side(pos)), Facing::Up).is_full()
                && (w.get(pos) == BLOCKS.air || crate::explosion::breaks(w.get(pos)))
        })
        .collect();
    result
        .blocks_destroyed
        .retain(|&pos| crate::explosion::breaks(w.get(pos)));
    // Donnée de la particule : la puissance (4), relevée sur BDS 1.26.66.1 (harnais `evenements/explosion-de-tnt`).
    w.level_event(
        LevelEvent::PARTICLE_EXPLODE,
        middle,
        explosion.radius as i32,
    );
    // Particules des blocs détruits, que BDS 1.26.66.1 envoie juste après la particule de l'explosion.
    let blocks = mc_rs_proto::packets::world::LevelEventGeneric::block_explosion(
        middle,
        explosion.radius,
        &result.blocks_destroyed,
    );
    w.packet(packet_id::LEVEL_EVENT_GENERIC, blocks.encode());
    if let Some(remove) = remove {
        w.packet(remove.0, remove.1);
    }
    w.sound(LevelSoundEvent::EXPLODE, middle);
    let mut dropped = Vec::new();
    for pos in result.blocks_destroyed {
        let id = w.get(pos);
        if matches!(state::short_name(id), "tnt" | "underwater_tnt") {
            let fuse = w.rand_range(10, 30) as u32;
            fire::Tnt::ignite(w, pos, fuse);
            continue;
        }
        if w.rules().do_tile_drops && rand::random::<f32>() < drop_chance {
            let tool = explosion_tool(id);
            let drops =
                super::tiles::drop_stacks(w.block_entity(pos), id, &tool, &mut rand::thread_rng());
            for drop in drops {
                crate::explosion::merge_drop(&mut dropped, center(pos), drop);
            }
        }
        // PMMP `Explosion::explodeB` : `Tile::onBlockDestroyed` avant que le bloc parte.
        crate::block::behavior::on_tile_destroyed(w, pos, id);
        w.set(pos, BLOCKS.air);
    }
    for (position, item) in dropped {
        w.drop_item(position, item);
    }
    // PMMP `explodeB` : le bloc touché devient du feu si son dessous porte entièrement (lu avant la casse).
    for pos in fire {
        if w.get(pos) == BLOCKS.air {
            w.set(pos, BLOCKS.get("minecraft:fire"));
        }
    }
    Hit {
        dimension: dim,
        source_id,
        source_position: middle,
        damage: Damage::Explosion {
            center: middle,
            size: explosion.radius * 2.0,
            by_block: false,
        },
    }
}

/// Sauvegarde avec le monde (`entity_storage`).
#[path = "entities_storage.rs"]
mod storage;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};

    fn spawn_requests(cache: &mut ChunkCache, entities: &mut BlockEntities) {
        for request in cache.block_updates.take_effects().entities {
            entities.spawn(0, request);
        }
    }

    #[test]
    fn falling_sand_lands_on_the_ground() {
        let mut cache = flat_cache("falling");
        let y = ground(&mut cache);
        let sand = BLOCKS.get("minecraft:sand");
        cache.set_block(0, y + 10, 0, sand);
        let mut entities = BlockEntities::new();
        run(&mut cache, 3);
        spawn_requests(&mut cache, &mut entities);
        assert_eq!(entities.len(), 1);
        for _ in 0..100 {
            let mut out = TickOutput::default();
            entities.tick_dimension(0, &mut cache, &mut out);
            if entities.is_empty() {
                break;
            }
        }
        assert!(entities.is_empty());
        assert_eq!(block(&cache, [0, y, 0]), sand);
        assert_eq!(block(&cache, [0, y + 10, 0]), BLOCKS.air);
    }

    #[test]
    fn primed_tnt_explodes_and_chains() {
        let mut cache = flat_cache("tnt");
        let y = ground(&mut cache);
        let tnt = BLOCKS.get("minecraft:tnt");
        cache.set_block(0, y, 0, tnt);
        cache.set_block(2, y, 0, tnt);
        let mut entities = BlockEntities::new();
        fire::Tnt::ignite(&mut BlockWorld::new(&mut cache), [0, y, 0], 80);
        spawn_requests(&mut cache, &mut entities);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        let mut hits = 0;
        for _ in 0..80 {
            let mut out = TickOutput::default();
            entities.tick_dimension(0, &mut cache, &mut out);
            hits += out.hits.len();
        }
        assert_eq!(hits, 1);
        // Le sol sous la TNT est creusé, la TNT voisine est amorcée.
        assert_eq!(block(&cache, [0, y - 1, 0]), BLOCKS.air);
        assert_eq!(block(&cache, [2, y, 0]), BLOCKS.air);
        spawn_requests(&mut cache, &mut entities);
        assert_eq!(entities.len(), 1);
        let damage = Damage::Explosion {
            center: [0.5, y as f32 + 0.5, 0.5],
            size: 8.0,
            by_block: false,
        };
        assert!(damage
            .amount_at([0.0; 3], [0.5, y as f32, 0.5])
            .is_some_and(|d| d > 20.0));
        assert_eq!(damage.amount_at([0.0; 3], [20.0, y as f32, 0.5]), None);
    }
}
