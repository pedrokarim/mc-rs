//! Vue d'un monde (une dimension) pour les comportements de blocs : lecture et écriture des blocs, mises à jour
//! programmées, sons, particules, drops et entités à faire apparaître. Équivalent des méthodes de PMMP `World`
//! qu'appellent les classes `Block` (`setBlock`, `scheduleDelayedBlockUpdate`, `addSound`, `addParticle`,
//! `dropItem`, `useBreakOn` sans joueur).
//!
//! Tout ce qui doit partir vers les joueurs est rangé dans [`Effects`], vidé par la boucle principale à chaque
//! tick serveur et envoyé aux joueurs de la dimension.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};
use rand::Rng;

use super::facing::Facing;
use super::physics;
use super::updater::BlockUpdates;
use crate::world::block_registry::BLOCKS;
use crate::world::chunk_cache::ChunkCache;

/// Règles qui pilotent les blocs, recopiées à chaque tick depuis l'état du serveur.
#[derive(Debug, Clone)]
pub struct Rules {
    /// Règle `randomTickSpeed` (Bedrock : vitesse relative, 1 par défaut).
    pub random_tick_speed: i32,
    /// Règle `doFireTick`.
    pub do_fire_tick: bool,
    /// Règle `doTileDrops`.
    pub do_tile_drops: bool,
    /// Règle `tntExplodes`.
    pub tnt_explodes: bool,
    /// Baisse de la lumière du ciel selon l'heure (PMMP `World::getSkyLightReduction`, 0 à 11).
    pub sky_light_reduction: u8,
    /// Angle du soleil en radians (vanilla `Level::getSunAngle`, 0 à midi ; capteur de lumière).
    pub sun_angle: f32,
    /// Pluie en cours (PMMP `World::isRaining` ; utilisé par le feu).
    pub raining: bool,
    /// Heure du jour, de 0 à 23 999 (PMMP `World::getTimeOfDay` ; les lits ne servent que la nuit).
    pub time_of_day: i32,
    /// Difficulté (0 paisible à 3 difficile ; propagation du feu).
    pub difficulty: i32,
    /// Rayon (en chunks) des ticks aléatoires autour des joueurs (PMMP `chunkTickRadius`).
    pub tick_radius: i32,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            random_tick_speed: 1,
            do_fire_tick: true,
            do_tile_drops: true,
            tnt_explodes: true,
            sky_light_reduction: 0,
            sun_angle: 0.0,
            raining: false,
            time_of_day: 0,
            difficulty: 2,
            tick_radius: 4,
        }
    }
}

/// Entité demandée par un bloc (créée par la boucle principale).
#[derive(Debug, Clone, PartialEq)]
pub enum EntityRequest {
    /// Bloc soumis à la gravité qui commence à tomber (PMMP `FallableTrait::onNearbyBlockChange`).
    FallingBlock { position: [i32; 3], block: u32 },
    /// TNT allumée (PMMP `TNT::ignite`) : `fuse` en ticks de jeu.
    PrimedTnt {
        position: [f32; 3],
        fuse: u32,
        works_underwater: bool,
    },
    /// Un entonnoir a pris `count` items de l'item au sol `entity` (identifiant d'exécution).
    TakeItem { entity: u64, count: u16 },
    /// Item lancé par un dropper ou un distributeur : position, pile, vitesse en blocs par tick de jeu.
    ThrowItem {
        position: [f32; 3],
        item: ItemStack,
        motion: [f32; 3],
    },
    /// Flèche tirée par un distributeur : position, vitesse en blocs par tick de jeu.
    Arrow {
        position: [f32; 3],
        motion: [f32; 3],
    },
}

/// Ce qu'un tick ou une interaction a produit, à envoyer aux joueurs de la dimension.
#[derive(Default)]
pub struct Effects {
    /// Positions dont le bloc (première couche) a changé.
    pub changed: Vec<[i32; 3]>,
    /// Positions dont le liquide de la seconde couche a changé.
    pub liquid_changed: Vec<[i32; 3]>,
    /// Paquets à diffuser tels quels (sons, particules) : identifiant et charge utile.
    pub packets: Vec<(u32, Vec<u8>)>,
    /// Items à faire apparaître (position du centre, pile).
    pub drops: Vec<([f32; 3], ItemStack)>,
    pub entities: Vec<EntityRequest>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.liquid_changed.is_empty()
            && self.packets.is_empty()
            && self.drops.is_empty()
            && self.entities.is_empty()
    }
}

/// Centre d'un bloc.
/// Pile de `count` items de nom `name` (`minecraft:candle`), `None` pour un item inconnu.
pub fn item_stack(name: &str, count: u16) -> Option<ItemStack> {
    let id = crate::item_registry::network_id(name)?;
    Some(ItemStack {
        id,
        count,
        ..ItemStack::AIR
    })
}

pub fn center(pos: [i32; 3]) -> [f32; 3] {
    [
        pos[0] as f32 + 0.5,
        pos[1] as f32 + 0.5,
        pos[2] as f32 + 0.5,
    ]
}

/// Accès d'un comportement de bloc au monde.
pub struct BlockWorld<'a> {
    pub cache: &'a mut ChunkCache,
}

impl<'a> BlockWorld<'a> {
    pub fn new(cache: &'a mut ChunkCache) -> Self {
        BlockWorld { cache }
    }

    fn updates(&mut self) -> &mut BlockUpdates {
        &mut self.cache.block_updates
    }

    pub fn rules(&self) -> &Rules {
        &self.cache.block_updates.rules
    }

    /// Tick de jeu courant de la dimension.
    pub fn current_tick(&self) -> u64 {
        self.cache.block_updates.tick
    }

    pub fn dimension(&self) -> i32 {
        self.cache.dimension()
    }

    /// Le chunk de la position est en mémoire et la hauteur est dans le monde.
    pub fn is_loaded(&self, pos: [i32; 3]) -> bool {
        self.cache.in_height(pos[1]) && self.cache.is_loaded(pos[0], pos[2])
    }

    /// Bloc à une position ; air hors du monde ou dans un chunk non chargé (jamais de chargement ici : PMMP
    /// `World::getBlockAt` rend de l'air dans un chunk absent).
    pub fn get(&self, pos: [i32; 3]) -> u32 {
        self.cache
            .peek_block(pos[0], pos[1], pos[2])
            .unwrap_or(BLOCKS.air)
    }

    /// Liquide de la seconde couche (eau d'un bloc gorgé d'eau).
    pub fn get_liquid(&self, pos: [i32; 3]) -> u32 {
        self.cache
            .peek_liquid(pos[0], pos[1], pos[2])
            .unwrap_or(BLOCKS.air)
    }

    pub fn side(&self, pos: [i32; 3], face: Facing) -> u32 {
        self.get(face.side(pos))
    }

    /// PMMP `World::setBlock` : écrit le bloc, prévient les voisins (au tick suivant) et l'envoie aux joueurs.
    pub fn set(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        let had_liquid = self.get_liquid(pos) != BLOCKS.air;
        self.cache.set_block(pos[0], pos[1], pos[2], id);
        self.updates().effects.changed.push(pos);
        if had_liquid && self.get_liquid(pos) == BLOCKS.air {
            self.updates().effects.liquid_changed.push(pos);
        }
    }

    /// PMMP `World::setBlock($pos, $block, update: false)` : écrit le bloc et l'envoie aux joueurs sans mettre à
    /// jour les voisins (changement d'état interne : âge d'un cactus, feuilles à vérifier).
    pub fn set_without_update(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache
            .set_block_without_update(pos[0], pos[1], pos[2], id);
        self.updates().effects.changed.push(pos);
    }

    /// Fixe le liquide de la seconde couche.
    pub fn set_liquid(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache.set_liquid(pos[0], pos[1], pos[2], id);
        self.updates().effects.liquid_changed.push(pos);
    }

    /// Retire le bloc : il reste l'eau qu'il contenait (waterlogging), sinon de l'air.
    pub fn remove(&mut self, pos: [i32; 3]) {
        let left = self.get_liquid(pos);
        self.set(pos, left);
        if left != BLOCKS.air {
            self.set_liquid(pos, BLOCKS.air);
        }
    }

    /// Appelle un événement annulable de PMMP ; `false` s'il a été annulé. Les gestionnaires sont appelés avec le
    /// monde verrouillé (comme le thread unique de PMMP) : ils ne doivent pas relire ce monde.
    pub fn call_event<E: crate::event::Cancellable>(&self, event: &mut E) -> bool {
        if let Some(events) = &self.cache.block_updates.events {
            if let Ok(mut events) = events.lock() {
                events.call(event);
            }
        }
        !event.is_cancelled()
    }

    /// PMMP `BlockEventHelper::grow` : `BlockGrowEvent`, puis le nouveau bloc.
    pub fn grow(&mut self, pos: [i32; 3], new_id: u32) -> bool {
        let mut ev = crate::event::block::BlockGrowEvent {
            position: pos,
            old_block_runtime_id: self.get(pos),
            new_block_runtime_id: new_id,
            cancelled: false,
        };
        if !self.call_event(&mut ev) {
            return false;
        }
        self.set(pos, ev.new_block_runtime_id);
        true
    }

    /// PMMP `StructureGrowEvent` puis `BlockTransaction::apply` : la structure qui pousse depuis `origin`.
    pub fn grow_structure(&mut self, origin: [i32; 3], blocks: Vec<([i32; 3], u32)>) -> bool {
        let mut ev = crate::event::block::StructureGrowEvent {
            position: origin,
            blocks,
            cancelled: false,
        };
        if !self.call_event(&mut ev) {
            return false;
        }
        for (pos, id) in ev.blocks {
            self.set(pos, id);
        }
        true
    }

    /// PMMP `BlockEventHelper::spread` : `BlockSpreadEvent`, puis le nouveau bloc.
    pub fn spread(&mut self, pos: [i32; 3], new_id: u32, source: [i32; 3]) -> bool {
        let mut ev = crate::event::block::BlockSpreadEvent {
            position: pos,
            old_block_runtime_id: self.get(pos),
            new_block_runtime_id: new_id,
            source_position: source,
            cancelled: false,
        };
        if !self.call_event(&mut ev) {
            return false;
        }
        self.set(pos, ev.new_block_runtime_id);
        true
    }

    /// PMMP `BlockEventHelper::form` : `BlockFormEvent`, puis le nouveau bloc.
    pub fn form(&mut self, pos: [i32; 3], new_id: u32) -> bool {
        let mut ev = crate::event::block::BlockFormEvent {
            position: pos,
            old_block_runtime_id: self.get(pos),
            new_block_runtime_id: new_id,
            cancelled: false,
        };
        if !self.call_event(&mut ev) {
            return false;
        }
        self.set(pos, ev.new_block_runtime_id);
        true
    }

    /// PMMP `BlockEventHelper::melt` : `BlockMeltEvent`, puis le nouveau bloc.
    pub fn melt(&mut self, pos: [i32; 3], new_id: u32) -> bool {
        let mut ev = crate::event::block::BlockMeltEvent {
            position: pos,
            old_block_runtime_id: self.get(pos),
            new_block_runtime_id: new_id,
            cancelled: false,
        };
        if !self.call_event(&mut ev) {
            return false;
        }
        self.set(pos, ev.new_block_runtime_id);
        true
    }

    /// PMMP `World::notifyNeighbourBlockUpdate` : met à jour le bloc et ses six voisins (au plus tard dans le
    /// tick en cours), sans rien changer.
    pub fn update_around(&mut self, pos: [i32; 3]) {
        self.cache.notify_neighbours(pos);
    }

    /// Un composant de redstone a changé de sortie : met à jour ses voisins et les voisins des conducteurs qui
    /// le touchent (`crate::block::redstone::notify_around`).
    pub fn notify_redstone(&mut self, pos: [i32; 3]) {
        super::redstone::notify_around(self, pos);
    }

    /// État passager du moteur de redstone de la dimension.
    pub fn redstone(&mut self) -> &mut super::redstone::RedstoneState {
        &mut self.cache.block_updates.redstone
    }

    /// Une mise à jour programmée attend à cette position.
    pub fn is_scheduled(&self, pos: [i32; 3]) -> bool {
        self.cache.block_updates.is_scheduled(pos)
    }

    /// Annule la mise à jour programmée d'une position.
    pub fn unschedule(&mut self, pos: [i32; 3]) {
        self.updates().unschedule(pos);
    }

    /// PMMP `World::scheduleDelayedBlockUpdate`.
    pub fn schedule(&mut self, pos: [i32; 3], delay: u64) {
        self.updates().schedule(pos, delay);
    }

    pub fn packet(&mut self, id: u32, payload: Vec<u8>) {
        self.updates().effects.packets.push((id, payload));
    }

    pub fn level_event(&mut self, event_id: i32, position: [f32; 3], data: i32) {
        let payload = LevelEvent {
            event_id,
            position,
            event_data: data,
        }
        .encode();
        self.packet(packet_id::LEVEL_EVENT, payload);
    }

    /// Son lié à un bloc (`extra_data` = runtime ID), comme dragonfly `Session::playSound`.
    pub fn block_sound(&mut self, sound: &'static str, pos: [i32; 3], block: u32) {
        let payload = LevelSoundEvent::block_sound(sound, center(pos), block as i32).encode();
        self.packet(packet_id::LEVEL_SOUND_EVENT, payload);
    }

    /// Son sans bloc ni entité (`extra_data` -1, type `:`), dragonfly `Session::playSound`.
    pub fn sound(&mut self, sound: &'static str, position: [f32; 3]) {
        let payload = LevelSoundEvent::block_sound(sound, position, -1).encode();
        self.packet(packet_id::LEVEL_SOUND_EVENT, payload);
    }

    /// Son « monde » sans bloc ni entité (`extra_data` -1, type vide), comme BDS l'envoie pour un piston.
    pub fn world_sound(&mut self, sound: &'static str, position: [f32; 3]) {
        let payload = LevelSoundEvent::world_sound(sound, position).encode();
        self.packet(packet_id::LEVEL_SOUND_EVENT, payload);
    }

    /// Son « monde » qui porte l'état du bloc (`extra_data`), au coin du bloc : relevé sur BDS 1.26.66.1 pour
    /// l'ampoule de cuivre.
    pub fn world_block_sound(&mut self, sound: &'static str, pos: [i32; 3], id: u32) {
        let mut event =
            LevelSoundEvent::world_sound(sound, [pos[0] as f32, pos[1] as f32, pos[2] as f32]);
        event.extra_data = id as i32;
        self.packet(packet_id::LEVEL_SOUND_EVENT, event.encode());
    }

    /// Son sans entité avec une donnée (`extra_data`), comme PMMP `LevelSoundEventPacket::nonActorSound`.
    pub fn sound_with_data(&mut self, sound: &'static str, position: [f32; 3], data: i32) {
        let payload = LevelSoundEvent::block_sound(sound, position, data).encode();
        self.packet(packet_id::LEVEL_SOUND_EVENT, payload);
    }

    /// Block entity d'une position (coffre, bloc de notes…).
    pub fn block_entity(&self, pos: [i32; 3]) -> Option<&crate::block_entities::BlockEntity> {
        self.cache.block_entity(pos)
    }

    /// Block entity modifiable d'une position (le chunk sera sauvegardé).
    pub fn block_entity_mut(
        &mut self,
        pos: [i32; 3],
    ) -> Option<&mut crate::block_entities::BlockEntity> {
        self.cache.block_entity_mut(pos)
    }

    pub fn set_block_entity(&mut self, be: crate::block_entities::BlockEntity) {
        self.cache.set_block_entity(be);
    }

    pub fn remove_block_entity(&mut self, pos: [i32; 3]) {
        self.cache.remove_block_entity(pos);
    }

    /// Envoie aux joueurs le block entity d'une position (`BlockActorData` : position en trois VarInt32 puis NBT
    /// réseau, gophertunnel `packet.BlockActorData`).
    pub fn send_block_entity(&mut self, pos: [i32; 3]) {
        let Some(nbt) = self.block_entity(pos).map(|be| be.network_nbt()) else {
            return;
        };
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
        writer.write_var_i32(pos[0]);
        writer.write_var_i32(pos[1]);
        writer.write_var_i32(pos[2]);
        writer.write_raw(&nbt);
        self.packet(packet_id::BLOCK_ACTOR_DATA, writer.into_bytes());
    }

    /// PMMP `World::dropItem`.
    pub fn drop_item(&mut self, position: [f32; 3], item: ItemStack) {
        if item.is_air() {
            return;
        }
        self.updates().effects.drops.push((position, item));
    }

    pub fn spawn(&mut self, request: EntityRequest) {
        self.updates().effects.entities.push(request);
    }

    /// PMMP `World::useBreakOn($pos)` sans joueur ni item : particules et son de destruction, comportement
    /// `on_break` du bloc, drops à la main (règle `doTileDrops`).
    pub fn break_naturally(&mut self, pos: [i32; 3]) {
        let id = self.get(pos);
        if id == BLOCKS.air {
            return;
        }
        self.level_event(LevelEvent::PARTICLE_DESTROY, center(pos), id as i32);
        let drops = if self.rules().do_tile_drops {
            crate::block_break::drop_stacks(
                id,
                &crate::block_break::HeldTool::hand(),
                &mut rand::thread_rng(),
            )
        } else {
            Vec::new()
        };
        super::behavior::on_break(self, pos, id);
        for drop in drops {
            self.drop_item(center(pos), drop);
        }
    }

    /// Lumière du ciel à une position, sans moteur d'éclairage : 15 moins la lumière filtrée par les blocs de la
    /// colonne au-dessus, moins la baisse due à l'heure. 0 hors de l'Overworld.
    // shortcut: pas de propagation horizontale de la lumière, à remplacer quand mc-rs aura un moteur d'éclairage
    pub fn sky_light(&self, pos: [i32; 3]) -> u8 {
        self.potential_sky_light(pos)
            .saturating_sub(self.rules().sky_light_reduction)
    }

    /// Lumière du ciel sans la baisse due à l'heure (même approximation que `sky_light`).
    pub fn potential_sky_light(&self, pos: [i32; 3]) -> u8 {
        if self.dimension() != 0 {
            return 0;
        }
        let mut light: i32 = 15;
        let top = self.cache.highest_loaded_y(pos[0], pos[2]);
        let mut y = pos[1] + 1;
        while y <= top && light > 0 {
            light -= physics::light_dampening(self.get([pos[0], y, pos[2]])) as i32;
            y += 1;
        }
        light.max(0) as u8
    }

    /// Lumière émise par les blocs voisins à une position : l'émetteur le plus fort, moins la distance de
    /// Manhattan, sans tenir compte des obstacles. Seuls les émetteurs assez proches pour atteindre `min` sont
    /// cherchés.
    // shortcut: lumière des blocs sans obstacles ni moteur d'éclairage, à remplacer quand mc-rs aura un moteur d'éclairage
    pub fn block_light_at_least(&self, pos: [i32; 3], min: u8) -> bool {
        let radius = 15 - min.min(15) as i32;
        if !self.emitters_near(pos, radius) {
            return false;
        }
        for dx in -radius..=radius {
            let rest_x = radius - dx.abs();
            for dy in -rest_x..=rest_x {
                let rest_y = rest_x - dy.abs();
                for dz in -rest_y..=rest_y {
                    let id = self.get([pos[0] + dx, pos[1] + dy, pos[2] + dz]);
                    let emission = physics::light_emission(id) as i32;
                    if emission > 0 && emission - (dx.abs() + dy.abs() + dz.abs()) >= min as i32 {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Un sous-chunk du cube de rayon `radius` autour de `pos` contient-il un bloc qui émet de la lumière ?
    fn emitters_near(&self, pos: [i32; 3], radius: i32) -> bool {
        let first_sub = self.cache.sub_chunk_index(pos[1] - radius);
        let last_sub = self.cache.sub_chunk_index(pos[1] + radius);
        for cx in (pos[0] - radius).div_euclid(16)..=(pos[0] + radius).div_euclid(16) {
            for cz in (pos[2] - radius).div_euclid(16)..=(pos[2] + radius).div_euclid(16) {
                if !self.cache.is_loaded(cx * 16, cz * 16) {
                    continue;
                }
                for sub in first_sub..=last_sub {
                    let found = self.cache.block_updates.has_emitters((cx, cz), sub, || {
                        self.cache
                            .sub_chunk_any(cx, cz, sub, |id| physics::light_emission(id) > 0)
                    });
                    if found {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// PMMP `World::getPotentialLightAt($pos) >= $min` : lumière du ciel sans la baisse due à l'heure, ou lumière
    /// des blocs (croissance des cultures).
    pub fn potential_light_at_least(&self, pos: [i32; 3], min: u8) -> bool {
        self.potential_sky_light(pos) >= min || self.block_light_at_least(pos, min)
    }

    /// PMMP `World::getFullLightAt($pos) >= $min`.
    pub fn light_at_least(&self, pos: [i32; 3], min: u8) -> bool {
        self.sky_light(pos) >= min || self.block_light_at_least(pos, min)
    }

    /// Lumière émise par les blocs à une position (PMMP `World::getBlockLightAt`), même approximation.
    pub fn block_light(&self, pos: [i32; 3]) -> u8 {
        (1..=15u8)
            .rev()
            .find(|&level| self.block_light_at_least(pos, level))
            .unwrap_or(0)
    }

    /// Tirage aléatoire (`mt_rand` de PMMP).
    pub fn rng(&self) -> rand::rngs::ThreadRng {
        rand::thread_rng()
    }

    /// Graine tirée au hasard (PMMP `new Random(mt_rand())`).
    pub fn rng_i64(&self) -> i64 {
        rand::thread_rng().gen()
    }

    /// `mt_rand(min, max)` inclus.
    pub fn rand_range(&self, min: i32, max: i32) -> i32 {
        rand::thread_rng().gen_range(min..=max)
    }
}
