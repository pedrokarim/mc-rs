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
use super::updater::{BlockUpdates, PopKind};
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
    /// Règle `tntExplosionDropDecay` : à vrai, un bloc cassé par la TNT ne lâche ses objets qu'une fois sur
    /// `rayon` ; à faux (défaut), il les lâche toujours.
    pub tnt_explosion_drop_decay: bool,
    /// Règle `respawnBlocksExplode` : l'ancre de réapparition explose hors du Nether.
    pub respawn_blocks_explode: bool,
    /// Règle `projectilesCanBreakBlocks` : un projectile casse le pot décoré et la fleur de chorus qu'il touche.
    pub projectiles_can_break_blocks: bool,
    /// Règle `mobGriefing` : les projectiles des mobs (petite boule de feu du blaze) allument le bloc touché.
    pub mob_griefing: bool,
    /// Règle `doMobSpawning` : sans elle, le générateur d'épreuve ne détecte personne.
    pub do_mob_spawning: bool,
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
            tnt_explosion_drop_decay: false,
            respawn_blocks_explode: true,
            projectiles_can_break_blocks: true,
            mob_griefing: true,
            do_mob_spawning: true,
            sky_light_reduction: 0,
            sun_angle: 0.0,
            raining: false,
            time_of_day: 0,
            difficulty: 2,
            tick_radius: 4,
        }
    }
}

/// Joueur en jeu vu par les blocs d'une dimension au début du tick : coffre-fort et générateur d'épreuve.
#[derive(Debug, Clone, Default)]
pub struct TickPlayer {
    /// Identifiant d'exécution, celui que BDS met dans `connected_players` du coffre-fort.
    pub runtime_id: u64,
    /// Identifiant unique, celui que BDS garde dans `rewarded_players` et `registered_players`.
    pub unique_id: i64,
    /// Position des yeux.
    pub eyes: [f32; 3],
    pub creative: bool,
    pub spectator: bool,
    /// Omen effect the player carries, read by trial spawners.
    pub omen: Option<Omen>,
}

/// Omen that turns a trial spawner ominous (Java `TrialSpawnerData.findPlayerWithOminousEffect`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Omen {
    Trial,
    /// Bad omen, turned into trial omen by the spawner that detects the player.
    Bad {
        amplifier: u8,
    },
}

/// Entité demandée par un bloc (créée par la boucle principale).
#[derive(Debug, Clone, PartialEq)]
pub enum EntityRequest {
    /// Bloc soumis à la gravité qui commence à tomber (PMMP `FallableTrait::onNearbyBlockChange`).
    /// `unique_id` : identifiant de l'entité, déjà envoyé avec le bloc devenu air (`UpdateBlockSynced`).
    FallingBlock {
        position: [i32; 3],
        block: u32,
        unique_id: i64,
    },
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
    /// Projectile tiré par un distributeur (flèche, boule de neige, œuf) : position, vitesse en blocs par tick
    /// de jeu.
    Projectile {
        kind: crate::projectile::ProjectileKind,
        position: [f32; 3],
        motion: [f32; 3],
    },
    /// Explosion d'un bloc (ancre de réapparition, lit) : dégâts et recul à infliger aux joueurs et aux mobs.
    Explosion(super::entities::Hit),
    /// Effets d'une balise pour les joueurs à moins de `radius` blocs à l'horizontale (dragonfly
    /// `broadcastBeaconEffects`, toute la hauteur du monde).
    BeaconEffects {
        position: [i32; 3],
        radius: i32,
        effects: Vec<crate::effects::EffectInstance>,
    },
    /// Note jouée par un bloc musical : les allays proches l'entendent (`entity_interact::allay::hear_note`).
    NoteHeard { position: [i32; 3] },
    /// Poisson d'argent qui sort d'un bloc infesté cassé (`families::infested`), au coin du bloc.
    Silverfish { position: [i32; 3] },
    /// Bad omen of a player turned into trial omen by a trial spawner: trial omen added for `duration` ticks, bad
    /// omen removed (BDS 1.26.70.3).
    TrialOmen { player: i64, duration: i32 },
    /// Ominous item spawner of a trial spawner (`ominous_item_spawner.rs`).
    OminousItemSpawner {
        position: [f32; 3],
        item: mc_rs_proto::packets::player::ItemStack,
    },
    /// Mob of a trial spawner removed without dying when the spawner turns ominous (Java `Entity.discard`).
    DiscardMob { unique_id: i64 },
    /// Mob d'un générateur d'épreuve (`trial_spawner::mobs`).
    TrialMob {
        spawner: [i32; 3],
        entity: String,
        position: [f32; 3],
        baby: bool,
    },
}

/// Ce qu'un tick ou une interaction a produit, à envoyer aux joueurs de la dimension.
#[derive(Default)]
pub struct Effects {
    /// Blocs écrits (première couche), dans l'ordre : position et état écrit.
    pub changed: Vec<([i32; 3], u32)>,
    /// Écritures de `changed` liées à une entité qui tombe : indice, identifiant de l'entité, transition
    /// (`UpdateBlockSynced::BLOCK_TO_ENTITY` ou `ENTITY_TO_BLOCK`).
    pub synced: Vec<(usize, u64, u64)>,
    /// Indices de `changed` envoyés même s'ils répètent l'écriture qui précède à cette position : BDS renvoie
    /// l'état d'un échafaudage dans le tick où il le calcule (`Self::resend`).
    pub repeated: Vec<usize>,
    /// Indices de `changed` envoyés aux drapeaux 2 (réseau seul), comme le renvoi d'un bloc dont la tuile a changé
    /// (coffre-fort de BDS 1.26.70.3).
    pub network_only: Vec<usize>,
    /// Positions dont le liquide de la seconde couche a changé.
    pub liquid_changed: Vec<[i32; 3]>,
    /// Second layer writes sent with the blocks of their sub-chunk (`Extra` of the UpdateSubChunkBlocks): position,
    /// state, flags. BDS 1.26.70.3 sends the water of a bubble column that way.
    pub extra: Vec<([i32; 3], u32, u32)>,
    /// Paquets à diffuser tels quels (sons, particules) : identifiant et charge utile.
    pub packets: Vec<(u32, Vec<u8>)>,
    /// UpdateBlock des commandes (`/setblock`, `/fill`), envoyés avant les changements du tick : BDS écrit le bloc
    /// dans le tick de la commande, puis le monde le met à jour (bouton posé en l'air puis retiré, `blocs-tuiles`).
    pub leading: Vec<(u32, Vec<u8>)>,
    /// Paquets à diffuser au tick de jeu suivant celui où partent ces effets : BDS renvoie la tuile et le bloc d'un
    /// lit, d'un feu de camp ou d'un cadre posés par `/setblock` un tick après les avoir envoyés.
    pub next_tick: Vec<(u32, Vec<u8>)>,
    /// Items à faire apparaître (position du centre, pile).
    pub drops: Vec<([f32; 3], ItemStack)>,
    /// Objets d'un bloc cassé par un joueur (position du bloc, pile) : départ tiré au hasard dans le bloc
    /// (`PendingItemEntitySpawn::from_block`).
    pub block_drops: Vec<([i32; 3], ItemStack)>,
    /// Objets d'un bloc cassé, à lâcher au tick de jeu suivant celui où partent ces effets (bloc cassé par un
    /// projectile : BDS retire le bloc au tick de l'impact et lâche ses objets au suivant).
    pub block_drops_next_tick: Vec<([i32; 3], ItemStack)>,
    /// XP d'un bloc cassé par un joueur (position du bloc, points).
    pub block_xp: Vec<([i32; 3], u32)>,
    pub entities: Vec<EntityRequest>,
    /// Changements que le client d'un joueur a prédits : la mise à jour de ces positions ne lui est pas envoyée,
    /// comme chez BDS (`Connection::mark_predicted`).
    pub predicted: Vec<([i32; 3], std::net::SocketAddr)>,
}

impl Effects {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.leading.is_empty()
            && self.liquid_changed.is_empty()
            && self.packets.is_empty()
            && self.next_tick.is_empty()
            && self.drops.is_empty()
            && self.block_drops.is_empty()
            && self.block_drops_next_tick.is_empty()
            && self.block_xp.is_empty()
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

    /// Tick auquel appartient ce qui se passe maintenant (`BlockUpdates::now`).
    pub fn now_tick(&self) -> u64 {
        self.cache.block_updates.now()
    }

    pub fn dimension(&self) -> i32 {
        self.cache.dimension()
    }

    /// What ice leaves when it breaks or melts, and what a water bucket pours: water, nothing in the Nether (vanilla
    /// `IceBlock`, `BucketItem`). Water placed there by a command stays (BDS 1.26.70.3, `liquides-nether/eau-evaporee`).
    // shortcut: ice and the dispenser in the Nether follow vanilla, only the bucket of a player is recorded on BDS; to
    // check with a harness that breaks ice there in survival.
    pub fn poured_water(&self) -> u32 {
        if self.dimension() == 1 {
            BLOCKS.air
        } else {
            BLOCKS.water
        }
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
        self.updates().effects.changed.push((pos, id));
        if had_liquid && self.get_liquid(pos) == BLOCKS.air {
            self.updates().effects.liquid_changed.push(pos);
        }
    }

    /// Writes the block and the liquid of its second layer, sent in one packet: `layers` lists the writes of the second
    /// layer (state, flags) in the order BDS sends them, the last one stays.
    pub fn set_with_liquid(&mut self, pos: [i32; 3], id: u32, layers: &[(u32, u32)]) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache.set_block(pos[0], pos[1], pos[2], id);
        if let Some(&(liquid, _)) = layers.last() {
            self.cache.set_liquid(pos[0], pos[1], pos[2], liquid);
        }
        let effects = &mut self.updates().effects;
        effects.changed.push((pos, id));
        effects
            .extra
            .extend(layers.iter().map(|&(liquid, flags)| (pos, liquid, flags)));
    }

    /// Écrit le bloc comme [`Self::set`], lié à l'entité qui tombe `entity` (`UpdateBlockSynced`).
    pub fn set_synced(&mut self, pos: [i32; 3], id: u32, entity: u64, transition: u64) {
        if !self.is_loaded(pos) {
            return;
        }
        self.set(pos, id);
        let effects = &mut self.updates().effects;
        let index = effects.changed.len() - 1;
        effects.synced.push((index, entity, transition));
    }

    /// Renvoie l'état actuel du bloc aux joueurs, sans rien écrire, même s'il vient de partir dans ce tick ;
    /// `synced` : lié à une entité qui tombe (identifiant, transition).
    pub fn resend(&mut self, pos: [i32; 3], synced: Option<(u64, u64)>) {
        if !self.is_loaded(pos) {
            return;
        }
        let id = self.get(pos);
        let effects = &mut self.updates().effects;
        let index = effects.changed.len();
        effects.changed.push((pos, id));
        effects.repeated.push(index);
        if let Some((entity, transition)) = synced {
            effects.synced.push((index, entity, transition));
        }
    }

    /// Renvoie l'état actuel du bloc aux drapeaux 2 (réseau seul), même s'il vient de partir dans ce tick : BDS
    /// renvoie ainsi le coffre-fort dont la tuile a changé (`sendBlockUpdated`).
    pub fn resend_network(&mut self, pos: [i32; 3]) {
        if !self.is_loaded(pos) {
            return;
        }
        let id = self.get(pos);
        let effects = &mut self.updates().effects;
        let index = effects.changed.len();
        effects.changed.push((pos, id));
        effects.repeated.push(index);
        effects.network_only.push(index);
    }

    /// PMMP `World::setBlock($pos, $block, update: false)` : écrit le bloc et l'envoie aux joueurs sans mettre à
    /// jour les voisins (changement d'état interne : âge d'un cactus, feuilles à vérifier).
    pub fn set_without_update(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache
            .set_block_without_update(pos[0], pos[1], pos[2], id);
        self.updates().effects.changed.push((pos, id));
    }

    /// Écrit le bloc sans prévenir les voisins ni l'envoyer aux joueurs : changement interne que BDS 1.26.66.1
    /// garde pour lui (âge d'un cactus). Si le bloc part déjà aux joueurs dans ce tick, il part dans ce nouvel
    /// état, comme chez BDS qui envoie en fin de tick l'état du bloc : un cactus qui vient de pousser et vieillit
    /// dans le même tick arrive à l'âge 1.
    pub fn set_silently(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache
            .set_block_without_update(pos[0], pos[1], pos[2], id);
        if let Some(write) = self
            .updates()
            .effects
            .changed
            .iter_mut()
            .rev()
            .find(|(p, _)| *p == pos)
        {
            write.1 = id;
        }
    }

    /// Fixe le liquide de la seconde couche, envoyé aux joueurs en fin de tick ; le bloc et ses voisins sont
    /// prévenus, pour que l'eau coule ou que celle qui coulait sèche.
    pub fn set_liquid(&mut self, pos: [i32; 3], id: u32) {
        if !self.is_loaded(pos) {
            return;
        }
        self.cache.set_liquid(pos[0], pos[1], pos[2], id);
        self.updates().effects.liquid_changed.push(pos);
        self.update_around(pos);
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

    /// Is an update of `pos` due in this tick, or late?
    pub fn is_due(&self, pos: [i32; 3]) -> bool {
        self.cache.block_updates.is_due(pos)
    }

    /// See `BlockUpdates::schedule_liquid`.
    pub fn schedule_liquid(&mut self, pos: [i32; 3], delay: u64) {
        self.updates().schedule_liquid(pos, delay);
    }

    /// PMMP `World::scheduleDelayedBlockUpdate`.
    pub fn schedule(&mut self, pos: [i32; 3], delay: u64) {
        self.updates().schedule(pos, delay);
    }

    pub fn packet(&mut self, id: u32, payload: Vec<u8>) {
        self.updates().effects.packets.push((id, payload));
    }

    /// Paquet envoyé avec les changements du tick de jeu suivant.
    pub fn packet_next_tick(&mut self, id: u32, payload: Vec<u8>) {
        self.updates().effects.next_tick.push((id, payload));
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

    /// Son d'un bloc joué en `position` plutôt qu'au centre du bloc.
    pub fn block_sound_at(&mut self, sound: &'static str, position: [f32; 3], block: u32) {
        let payload = LevelSoundEvent::block_sound(sound, position, block as i32).encode();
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

    /// Son « monde » envoyé avec les changements du tick de jeu suivant (casse du frai de grenouille).
    pub fn world_sound_next_tick(&mut self, sound: &'static str, position: [f32; 3]) {
        let payload = LevelSoundEvent::world_sound(sound, position).encode();
        self.packet_next_tick(packet_id::LEVEL_SOUND_EVENT, payload);
    }

    /// Son « monde » qui porte l'état du bloc (`extra_data`), au coin du bloc : relevé sur BDS 1.26.66.1 pour
    /// l'ampoule de cuivre.
    pub fn world_block_sound(&mut self, sound: &'static str, pos: [i32; 3], id: u32) {
        self.world_sound_with_data(
            sound,
            [pos[0] as f32, pos[1] as f32, pos[2] as f32],
            id as i32,
        );
    }

    /// Son « monde » (type vide) avec une donnée (`extra_data`) : BDS 1.26.66.1 envoie ainsi l'ouverture et la
    /// fermeture d'un coffre, au centre du bloc, avec l'état du coffre.
    pub fn world_sound_with_data(&mut self, sound: &'static str, position: [f32; 3], data: i32) {
        let mut event = LevelSoundEvent::world_sound(sound, position);
        event.extra_data = data;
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
        self.send_block_entity_nbt(pos, &nbt);
    }

    /// Renvoie au tick de jeu suivant le bloc (UpdateBlock aux drapeaux 19) et sa tuile, comme BDS 1.26.70.3 après le
    /// `/setblock` d'un panneau ou d'une étagère (`blocs-tuiles`).
    pub fn resend_with_tile_next_tick(&mut self, pos: [i32; 3]) {
        let Some(nbt) = self.block_entity(pos).map(|be| be.network_nbt()) else {
            return;
        };
        let block = mc_rs_proto::packets::world::UpdateBlock {
            position: pos,
            runtime_id: self.get(pos),
            flags: 19,
            layer: 0,
        };
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
        writer.write_var_i32(pos[0]);
        writer.write_var_i32(pos[1]);
        writer.write_var_i32(pos[2]);
        writer.write_raw(&nbt);
        self.packet_next_tick(packet_id::UPDATE_BLOCK, block.encode());
        self.packet_next_tick(packet_id::BLOCK_ACTOR_DATA, writer.into_bytes());
    }

    /// Envoie les données client d'une animation sans les sauvegarder avec le bloc.
    pub fn send_block_entity_nbt(&mut self, pos: [i32; 3], nbt: &[u8]) {
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(nbt.len() + 12);
        writer.write_var_i32(pos[0]);
        writer.write_var_i32(pos[1]);
        writer.write_var_i32(pos[2]);
        writer.write_raw(nbt);
        self.packet(packet_id::BLOCK_ACTOR_DATA, writer.into_bytes());
    }

    /// PMMP `World::dropItem`.
    pub fn drop_item(&mut self, position: [f32; 3], item: ItemStack) {
        if item.is_air() {
            return;
        }
        self.updates().effects.drops.push((position, item));
    }

    /// Objet lâché au hasard dans le bloc `pos`, comme un bloc cassé (`PendingItemEntitySpawn::from_block`), après
    /// les objets du bloc cassé par le joueur.
    pub fn drop_in_block(&mut self, pos: [i32; 3], item: ItemStack) {
        if item.is_air() {
            return;
        }
        self.updates().effects.block_drops.push((pos, item));
    }

    pub fn spawn(&mut self, request: EntityRequest) {
        self.updates().effects.entities.push(request);
    }

    /// Bloc qui tombe faute d'appui : particule de destruction tout de suite, bloc retiré et objets lâchés au tick
    /// suivant, comme BDS 1.26.70.3 (`super::updater::PendingPop`).
    pub fn break_naturally(&mut self, pos: [i32; 3]) {
        self.pop(pos, PopKind::Natural);
    }

    /// Pot décoré brisé par un projectile : particule tout de suite, le reste au tick suivant
    /// (`super::projectile_hit`).
    pub fn shatter_pot(&mut self, pos: [i32; 3]) {
        self.pop(pos, PopKind::ShatterPot);
    }

    /// Plante aquatique hors de l'eau : tombe comme [`Self::break_naturally`] et laisse une source d'eau.
    pub fn pop_to_water(&mut self, pos: [i32; 3]) {
        self.pop(pos, PopKind::ToWater);
    }

    fn pop(&mut self, pos: [i32; 3], kind: PopKind) {
        let id = self.get(pos);
        if id == BLOCKS.air || self.updates().pending_pops.iter().any(|p| p.pos == pos) {
            return;
        }
        self.level_event(LevelEvent::PARTICLE_DESTROY, center(pos), id as i32);
        let updates = self.updates();
        let due = if updates.in_tick {
            updates.tick + 1
        } else {
            updates.now()
        };
        updates
            .pending_pops
            .push(super::updater::PendingPop { pos, id, kind, due });
        // Les deux moitiés d'une plante double tombent ensemble, chacune avec sa particule (BDS 1.26.70.3,
        // `appui/hautes-herbes`, `tournesol`) ; une porte tombe moitié par moitié (`appui/porte`).
        if let Some(other) = super::support::double_plant_partner(pos, id) {
            if super::state::same_type(self.get(other), id) {
                self.pop(other, PopKind::Natural);
            }
        }
    }

    /// Fin de la chute d'un bloc (`super::updater::PendingPop`) : objets, comportement `on_break`, eau laissée.
    pub fn remove_popped(&mut self, pop: super::updater::PendingPop) {
        let (pos, id) = (pop.pos, pop.id);
        if pop.kind == PopKind::ShatterPot {
            super::projectile_hit::finish_shatter(self, pos, id);
            return;
        }
        let drops = self.natural_drops(pos, id);
        if pop.kind == PopKind::ToWater {
            self.set(pos, BLOCKS.water);
        } else {
            super::families::scaffolding::before_pop(self, pos, id);
            super::behavior::on_break(self, pos, id);
        }
        for drop in drops {
            self.drop_item(center(pos), drop);
        }
    }

    /// PMMP `World::useBreakOn($pos)` sans joueur ni item, en une fois : particules et son de destruction,
    /// comportement `on_break` du bloc, drops à la main (règle `doTileDrops`). Pour les blocs cassés par un piston
    /// ou un projectile, dont la chute n'est pas relevée en deux temps.
    pub fn break_naturally_now(&mut self, pos: [i32; 3]) {
        let id = self.get(pos);
        if id == BLOCKS.air {
            return;
        }
        self.level_event(LevelEvent::PARTICLE_DESTROY, center(pos), id as i32);
        self.destroy_naturally(pos);
    }

    /// Bloc cassé par un projectile : particule et retrait tout de suite, objets au tick suivant, partis d'un point
    /// tiré au hasard dans le bloc (BDS 1.26.70.3, `blocs-restes/projectile-*`).
    pub fn break_by_projectile(&mut self, pos: [i32; 3]) {
        let id = self.get(pos);
        if id == BLOCKS.air {
            return;
        }
        self.level_event(LevelEvent::PARTICLE_DESTROY, center(pos), id as i32);
        let drops = self.natural_drops(pos, id);
        super::behavior::on_break(self, pos, id);
        let effects = &mut self.updates().effects;
        effects
            .block_drops_next_tick
            .extend(drops.into_iter().filter(|d| !d.is_air()).map(|d| (pos, d)));
    }

    /// [`Self::break_naturally_now`] sans la particule, déjà envoyée (bloc fragile devant un piston).
    pub fn destroy_naturally(&mut self, pos: [i32; 3]) {
        let id = self.get(pos);
        if id == BLOCKS.air {
            return;
        }
        let drops = self.natural_drops(pos, id);
        super::behavior::on_break(self, pos, id);
        for drop in drops {
            self.drop_item(center(pos), drop);
        }
    }

    /// Objets lâchés par un bloc cassé à la main, selon `doTileDrops`.
    fn natural_drops(&self, pos: [i32; 3], id: u32) -> Vec<ItemStack> {
        if self.rules().do_tile_drops {
            super::tiles::drop_stacks(
                self.block_entity(pos),
                id,
                &crate::block_break::HeldTool::hand(),
                &mut rand::thread_rng(),
            )
        } else {
            Vec::new()
        }
    }

    /// Lumière du ciel à une position, moins la baisse due à l'heure (PMMP `World::getRealBlockSkyLightAt`). 0 hors
    /// de l'Overworld.
    pub fn sky_light(&self, pos: [i32; 3]) -> u8 {
        self.potential_sky_light(pos)
            .saturating_sub(self.rules().sky_light_reduction)
    }

    /// Lumière du ciel sans la baisse due à l'heure (PMMP `World::getPotentialBlockSkyLightAt`).
    pub fn potential_sky_light(&self, pos: [i32; 3]) -> u8 {
        self.cache.potential_sky_light_at(pos[0], pos[1], pos[2])
    }

    /// PMMP `World::getBlockLightAt($pos) >= $min`.
    pub fn block_light_at_least(&self, pos: [i32; 3], min: u8) -> bool {
        self.block_light(pos) >= min
    }

    /// PMMP `World::getFullLightAt($pos) >= $min`.
    pub fn light_at_least(&self, pos: [i32; 3], min: u8) -> bool {
        self.cache
            .full_light_at(pos[0], pos[1], pos[2], self.rules().sky_light_reduction)
            >= min
    }

    /// Lumière émise par les blocs à une position (PMMP `World::getBlockLightAt`).
    pub fn block_light(&self, pos: [i32; 3]) -> u8 {
        self.cache.block_light_at(pos[0], pos[1], pos[2])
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
