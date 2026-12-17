//! Cassage de blocs par un joueur.
//!
//! Port de PMMP : `InGamePacketHandler::handlePlayerActionFromData` (START_BREAK, CONTINUE_DESTROY_BLOCK,
//! ABORT_BREAK, STOP_BREAK, CRACK_BREAK, PREDICT_DESTROY_BLOCK) et `syncBlocksNearby`,
//! `Player::attackBlock` / `continueBreakBlock` / `stopBreakBlock` / `breakBlock` / `canInteract`,
//! `SurvivalBlockBreakHandler`, `World::useBreakOn`. Règles et données : `crate::block_break`.

use tracing::{debug, info};

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent, UpdateBlock};

use crate::block_break::{self, BreakProfile, HeldTool, MinerState};
use crate::effects::EffectKind;
use crate::enchantments::EnchantmentKind;
use crate::world::block_registry::BLOCKS;

use super::Connection;

/// Actions de `PlayerBlockActions` traitées ici (PMMP `PlayerAction`).
pub(super) mod player_action {
    pub const START_BREAK: i32 = 0;
    pub const ABORT_BREAK: i32 = 1;
    pub const STOP_BREAK: i32 = 2;
    pub const CRACK_BREAK: i32 = 18;
    pub const CREATIVE_PLAYER_DESTROY_BLOCK: i32 = 13;
    pub const PREDICT_DESTROY_BLOCK: i32 = 26;
    pub const CONTINUE_DESTROY_BLOCK: i32 = 27;
}

/// PMMP `Player::MAX_REACH_DISTANCE_CREATIVE` / `MAX_REACH_DISTANCE_SURVIVAL`.
const MAX_REACH_DISTANCE_CREATIVE: f32 = 13.0;
const MAX_REACH_DISTANCE_SURVIVAL: f32 = 7.0;
/// Distance au-delà de laquelle le cassage en cours s'arrête (PMMP `attackBlock` : 16).
const MAX_BREAK_DISTANCE: f32 = 16.0;
/// PMMP `SurvivalBlockBreakHandler::DEFAULT_FX_INTERVAL_TICKS`.
const FX_INTERVAL_TICKS: u32 = 5;
/// PMMP `Entity::getEyeHeight` pour un joueur : la position reçue est celle des yeux.
const EYE_HEIGHT: f32 = 1.62;

/// Marge d'arrondi sur la progression : la terre, à 15 ticks pile, casse au quinzième chez BDS.
const PROGRESS_EPSILON: f64 = 1e-6;

/// Cassage en cours en survie (PMMP `SurvivalBlockBreakHandler`), avancé comme chez BDS 1.26.70.3 : un pas
/// par PlayerAuthInput, celui du StartBreak compris (suite de banc `casse-duree`).
pub(crate) struct BlockBreakHandler {
    pub(super) pos: [i32; 3],
    runtime_id: u32,
    face: i32,
    break_speed: f32,
    progress: f64,
    fx_ticker: u32,
    /// Le client a prédit la destruction trop tôt : BDS a refusé, renvoyé le bloc, et finit le cassage
    /// lui-même malgré le StopBreak qui suit.
    predicted: bool,
}

fn level_event_position(pos: [i32; 3]) -> [f32; 3] {
    [pos[0] as f32, pos[1] as f32, pos[2] as f32]
}

fn block_center(pos: [i32; 3]) -> [f32; 3] {
    [
        pos[0] as f32 + 0.5,
        pos[1] as f32 + 0.5,
        pos[2] as f32 + 0.5,
    ]
}

/// Position voisine selon une face (PMMP `Facing` : 0 bas, 1 haut, 2 nord, 3 sud, 4 ouest, 5 est).
fn side(pos: [i32; 3], face: i32) -> [i32; 3] {
    let [x, y, z] = pos;
    match face {
        0 => [x, y - 1, z],
        1 => [x, y + 1, z],
        2 => [x, y, z - 1],
        3 => [x, y, z + 1],
        4 => [x - 1, y, z],
        _ => [x + 1, y, z],
    }
}

fn all_sides(pos: [i32; 3]) -> [[i32; 3]; 6] {
    [0, 1, 2, 3, 4, 5].map(|face| side(pos, face))
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

impl Connection {
    /// Traite une action de cassage ; `false` si l'action n'en relève pas.
    pub(super) fn handle_block_break_action(
        &mut self,
        action: i32,
        pos: [i32; 3],
        face: i32,
        responses: &mut Vec<Vec<u8>>,
    ) -> bool {
        use player_action::*;
        // PMMP `validateFacing` : une face hors de 0..=5 est une erreur de paquet.
        if matches!(
            action,
            START_BREAK | CONTINUE_DESTROY_BLOCK | CRACK_BREAK | PREDICT_DESTROY_BLOCK
        ) && !(0..=5).contains(&face)
        {
            debug!(
                "[{}] action {action} ignorée : face {face} invalide",
                self.addr
            );
            return true;
        }
        match action {
            START_BREAK | CONTINUE_DESTROY_BLOCK => {
                // Le client renvoie CONTINUE_DESTROY_BLOCK pour le bloc déjà ciblé juste avant
                // PREDICT_DESTROY_BLOCK : PMMP l'ignore, sinon l'animation repart de zéro.
                if self.last_block_attacked == Some(pos) {
                    debug!(
                        "[{}] action {action} ignorée sur {pos:?} : déjà en cours",
                        self.addr
                    );
                    return true;
                }
                if !self.attack_block(pos, face, responses) {
                    self.sync_blocks_nearby(pos, Some(face), responses);
                }
                self.last_block_attacked = Some(pos);
            }
            ABORT_BREAK => {
                self.stop_break_block(pos);
                self.last_block_attacked = None;
            }
            STOP_BREAK => {
                // BDS 1.26.70.3 répond au StopBreak par la fin des fissures (`LevelEvent` 3601 en (0, 0, 0)), que
                // le bloc soit cassé ou non, et poursuit un cassage dont la prédiction a été refusée
                // (`casse-duree`, `blocs/casse-terre-main-nue`).
                self.broadcast_level_event(LevelEvent::BLOCK_STOP_BREAK, [0.0; 3], 0, responses);
                if self
                    .block_break_handler
                    .as_ref()
                    .is_some_and(|h| h.pos == pos && !h.predicted)
                {
                    self.block_break_handler = None;
                }
                self.last_block_attacked = None;
            }
            CRACK_BREAK => {
                if let Some(handler) = &mut self.block_break_handler {
                    if handler.pos == pos {
                        handler.face = face;
                    }
                }
                self.last_block_attacked = Some(pos);
            }
            // En cassage autoritatif serveur, PREDICT_DESTROY_BLOCK arrive aussi en créatif.
            CREATIVE_PLAYER_DESTROY_BLOCK => {}
            PREDICT_DESTROY_BLOCK => {
                if self.prediction_too_early(pos) {
                    // BDS refuse une destruction prédite avant que sa propre progression atteigne 1, renvoie le
                    // bloc, puis casse le bloc lui-même à la fin de sa progression.
                    debug!("[{}] cassage prédit trop tôt en {pos:?}", self.addr);
                    if let Some(handler) = &mut self.block_break_handler {
                        handler.predicted = true;
                    }
                    self.sync_predicted_break(pos, face, responses);
                } else if !self.break_block(pos, responses) {
                    self.sync_predicted_break(pos, face, responses);
                }
                self.last_block_attacked = None;
            }
            _ => return false,
        }
        true
    }

    /// Destruction prédite avant la fin du cassage, en survie et en aventure : progression sous 1, ou
    /// aucun cassage commencé sur ce bloc (sauf bloc instantané).
    fn prediction_too_early(&mut self, pos: [i32; 3]) -> bool {
        if self.gamemode != 0 && self.gamemode != 2 {
            return false;
        }
        if let Some(handler) = self.block_break_handler.as_ref().filter(|h| h.pos == pos) {
            return handler.progress < 1.0 - PROGRESS_EPSILON;
        }
        let target = match self.chunk_cache.lock() {
            Ok(mut cache) => cache.get_block(pos[0], pos[1], pos[2]),
            Err(_) => return true,
        };
        // shortcut: prédiction sans StartBreak refusée sans relevé de BDS (le bot envoie toujours le
        // StartBreak), à mesurer si un client légitime le fait.
        target != BLOCKS.air
            && !block_break::profile(target).is_some_and(BreakProfile::breaks_instantly)
    }

    pub(super) fn held_tool(&self) -> HeldTool {
        HeldTool::from_stack(&self.inventory.slots[self.inventory.held_slot as usize].item)
    }

    /// Conditions de cassage du joueur (PMMP `calculateBreakProgressPerTick`).
    fn miner_state(&self) -> MinerState {
        let helmet = self
            .inventory
            .armor
            .first()
            .map(|w| {
                crate::item_extra_data::enchantment_level(&w.item, EnchantmentKind::AquaAffinity)
            })
            .unwrap_or(0);
        MinerState {
            on_ground: self.on_ground,
            // PMMP n'autorise le vol (`allowFlight`) qu'en créatif et spectateur, modes où aucun
            // cassage progressif n'a lieu.
            flying: false,
            underwater_without_aqua_affinity: helmet == 0 && self.is_underwater(),
            haste: self.player.effects.level(EffectKind::Haste),
            conduit_power: self.player.effects.level(EffectKind::ConduitPower),
            mining_fatigue: self.player.effects.level(EffectKind::MiningFatigue),
        }
    }

    /// PMMP `Entity::isUnderwater` : yeux dans un bloc d'eau, sous la surface du liquide.
    pub(crate) fn is_underwater(&self) -> bool {
        let eye = self.position;
        let block_y = eye[1].floor();
        // Chunk pas encore chargé (joueur en avance sur ses chunks) : pas d'eau, sans générer le chunk dans la
        // boucle principale (`World::getBlockAt` de PMMP rend de l'air).
        let block = match self.chunk_cache.lock() {
            Ok(cache) => {
                match cache.peek_block(eye[0].floor() as i32, block_y as i32, eye[2].floor() as i32)
                {
                    Some(block) => block,
                    None => return false,
                }
            }
            Err(_) => return false,
        };
        match crate::liquids::water_height_percent(block) {
            Some(height) => eye[1] < block_y + 1.0 - (height - 0.111_111_1),
            None => false,
        }
    }

    fn break_progress_per_tick(&self, runtime_id: u32) -> f32 {
        block_break::profile(runtime_id).map_or(0.0, |profile| {
            block_break::break_progress_per_tick(
                profile,
                block_break::speed_group(runtime_id),
                &self.held_tool(),
                &self.miner_state(),
            )
        })
    }

    /// PMMP `Player::canInteract` : distance aux yeux et cible devant le joueur.
    fn can_interact(&self, target: [f32; 3], max_distance: f32) -> bool {
        let eye = self.position;
        if distance_squared(eye, target) > max_distance * max_distance {
            return false;
        }
        let (pitch, yaw) = (self.pitch.to_radians(), self.yaw.to_radians());
        let xz = pitch.cos();
        let dir = [-xz * yaw.sin(), -pitch.sin(), xz * yaw.cos()];
        let dot = |v: [f32; 3]| dir[0] * v[0] + dir[1] * v[1] + dir[2] * v[2];
        dot(target) - dot(eye) >= -(3f32.sqrt() / 2.0)
    }

    /// Envoie un LevelEvent au joueur et aux autres (PMMP `broadcastPacketToViewers`).
    fn broadcast_level_event(
        &mut self,
        event_id: i32,
        position: [f32; 3],
        event_data: i32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let payload = LevelEvent {
            event_id,
            position,
            event_data,
        }
        .encode();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_EVENT, &payload));
        self.broadcasts.push((packet_id::LEVEL_EVENT, payload));
    }

    fn broadcast_sound(&mut self, sound: LevelSoundEvent, responses: &mut Vec<Vec<u8>>) {
        let payload = sound.encode();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_SOUND_EVENT, &payload));
        self.broadcasts
            .push((packet_id::LEVEL_SOUND_EVENT, payload));
    }

    /// Casse le bloc à `pos` (il reste l'eau qu'il contenait, sinon de l'air) et envoie les deux couches.
    pub(super) fn break_block_and_broadcast(
        &mut self,
        pos: [i32; 3],
        responses: &mut Vec<Vec<u8>>,
    ) {
        let (left, had_liquid) = match self.chunk_cache.lock() {
            Ok(mut cache) => {
                let had_liquid = cache.get_liquid(pos[0], pos[1], pos[2]) != BLOCKS.air;
                (cache.break_block(pos[0], pos[1], pos[2]), had_liquid)
            }
            Err(_) => return,
        };
        self.broadcast_block_layer(pos, left, 0, responses);
        if had_liquid {
            self.broadcast_block_layer(pos, BLOCKS.air, 1, responses);
        }
    }

    /// Envoie un `UpdateBlock` pour une couche (0 blocs, 1 liquide) à ce joueur et aux autres.
    pub(super) fn broadcast_block_layer(
        &mut self,
        pos: [i32; 3],
        runtime_id: u32,
        layer: u32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let payload = UpdateBlock {
            position: pos,
            runtime_id,
            flags: 3, // FLAG_NEIGHBORS | FLAG_NETWORK
            layer,
        }
        .encode();
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
        self.broadcasts.push((packet_id::UPDATE_BLOCK, payload));
    }

    fn set_block_and_broadcast(
        &mut self,
        pos: [i32; 3],
        runtime_id: u32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        if let Ok(mut cache) = self.chunk_cache.lock() {
            cache.set_block(pos[0], pos[1], pos[2], runtime_id);
        }
        let payload = UpdateBlock {
            position: pos,
            runtime_id,
            flags: 3, // FLAG_NEIGHBORS | FLAG_NETWORK
            layer: 0,
        }
        .encode();
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
        self.broadcasts.push((packet_id::UPDATE_BLOCK, payload));
    }

    /// Remplace le cassage en cours. PMMP envoie BLOCK_STOP_BREAK à la position de l'ancien
    /// (`SurvivalBlockBreakHandler::__destruct`) ; BDS 1.26.70.3 n'envoie jamais de 3601 placé (toutes les
    /// suites de cassage : 3601 en (0, 0, 0), en réponse au StopBreak seulement, `blocs-de-lumiere-*`).
    fn replace_block_break_handler(&mut self, handler: Option<BlockBreakHandler>) {
        self.block_break_handler = handler;
    }

    /// PMMP `Player::attackBlock` : clic gauche sur un bloc ; `false` si l'action est refusée.
    fn attack_block(&mut self, pos: [i32; 3], face: i32, responses: &mut Vec<Vec<u8>>) -> bool {
        let feet = [
            self.position[0],
            self.position[1] - EYE_HEIGHT,
            self.position[2],
        ];
        if distance_squared(level_event_position(pos), feet) > 10_000.0 {
            return false;
        }
        // PlayerInteractEvent (LEFT_CLICK_BLOCK) : annulé en spectateur.
        if self.gamemode == 3 {
            return false;
        }
        // PMMP lève le bras pour les autres joueurs ; BDS 1.26.70.3 n'envoie aucun Animate quand un joueur commence à
        // casser (`blocs-vus/cassage-vu`).

        // `Block::onAttack` (cadre garni et pupitre : l'objet tombe ; œuf de dragon : téléporté).
        let creative = self.gamemode == 1;
        let attacked = self.chunk_cache.lock().is_ok_and(|mut cache| {
            let id = cache.get_block(pos[0], pos[1], pos[2]);
            let mut w = crate::block::world::BlockWorld::new(&mut cache);
            crate::block::behavior::on_attack(&mut w, pos, id, creative)
        });
        if attacked {
            return true;
        }

        // Feu sur la face visée : éteint (PMMP `BlockTypeTags::FIRE`).
        let side_pos = side(pos, face);
        let side_id = self
            .chunk_cache
            .lock()
            .map(|mut cache| cache.get_block(side_pos[0], side_pos[1], side_pos[2]))
            .unwrap_or(BLOCKS.air);
        if matches!(
            BLOCKS.name_for(side_id),
            Some("minecraft:fire" | "minecraft:soul_fire")
        ) {
            self.set_block_and_broadcast(side_pos, BLOCKS.air, responses);
            self.broadcast_sound(
                LevelSoundEvent::block_sound(
                    LevelSoundEvent::EXTINGUISH_FIRE,
                    block_center(side_pos),
                    -1,
                ),
                responses,
            );
            return true;
        }

        let target = self
            .chunk_cache
            .lock()
            .map(|mut cache| cache.get_block(pos[0], pos[1], pos[2]))
            .unwrap_or(BLOCKS.air);
        // En créatif, BDS casse le bloc dès le StartBreak ; la prédiction qui suit trouve de l'air et reçoit les
        // blocs de `sync_predicted_break` (`blocs/casse-creatif`).
        if self.gamemode == 1 {
            if self.break_block(pos, responses) {
                self.sync_server_break(pos, responses);
            }
            return true;
        }
        // Clic sur l'air (`casse-vitesses/vitesses-23` : cacao tombé avant le clic) : BDS envoie le 3600 à 0, sans
        // commencer de cassage (ni fissures, ni vitesse, ni 3601 au bloc suivant).
        if target == BLOCKS.air {
            // Le cassage en cours s'arrête : BDS cesse les fissures de l'eau laissée par un éventail
            // (`blocs-masse/coraux-*`).
            self.replace_block_break_handler(None);
            self.broadcast_level_event(
                LevelEvent::BLOCK_START_BREAK,
                level_event_position(pos),
                0,
                responses,
            );
            return true;
        }
        // BDS commence aussi le cassage d'un bloc instantané (LevelEvent 3600 à 65 535), et celui d'un bloc
        // incassable (barrière, bedrock, bloc de lumière : 3600 à 0, puis fissures à vitesse 0 tant que le joueur
        // tape, `blocs-masse/commandes` et `blocs-de-lumiere-*`). PMMP n'envoie rien à vitesse nulle.
        let break_speed = self.break_progress_per_tick(target);
        self.broadcast_level_event(
            LevelEvent::BLOCK_START_BREAK,
            level_event_position(pos),
            (65535.0 * break_speed) as i32,
            responses,
        );
        self.replace_block_break_handler(Some(BlockBreakHandler {
            pos,
            runtime_id: target,
            face,
            break_speed,
            // Le tick du StartBreak compte.
            progress: f64::from(break_speed),
            fx_ticker: 0,
            predicted: false,
        }));
        if f64::from(break_speed) < 1.0 - PROGRESS_EPSILON {
            self.send_crack_effects(pos, target, face, break_speed, responses);
        } else if self.break_block(pos, responses) {
            // Bloc instantané : BDS 1.26.70.3 le casse au StartBreak, avec le 3600 (`echafaudage/casse-bas`,
            // échafaudage cassé à la main : 3600 et particule de destruction dans le même paquet).
            self.continue_on_remaining_block(pos, face, responses);
            self.sync_server_break(pos, responses);
        } else {
            self.replace_block_break_handler(None);
            self.sync_blocks_nearby(pos, Some(face), responses);
        }
        true
    }

    /// Bloc instantané cassé au StartBreak qui laisse un bloc à sa place (l'eau d'un éventail de corail gorgé
    /// d'eau) : BDS 1.26.70.3 poursuit le cassage sur ce bloc, fissures et vitesse dans le même paquet que la
    /// particule de destruction, puis à chaque tick jusqu'au cassage suivant (`blocs-masse/coraux-*`).
    // shortcut: relevé sur l'eau d'un éventail seulement ; à revoir si un autre bloc instantané laisse autre chose.
    fn continue_on_remaining_block(
        &mut self,
        pos: [i32; 3],
        face: i32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let remaining = self
            .chunk_cache
            .lock()
            .map(|mut cache| cache.get_block(pos[0], pos[1], pos[2]))
            .unwrap_or(BLOCKS.air);
        if remaining == BLOCKS.air {
            self.replace_block_break_handler(None);
            return;
        }
        let break_speed = self.break_progress_per_tick(remaining);
        self.replace_block_break_handler(Some(BlockBreakHandler {
            pos,
            runtime_id: remaining,
            face,
            break_speed,
            progress: f64::from(break_speed),
            fx_ticker: 0,
            predicted: false,
        }));
        self.send_crack_effects(pos, remaining, face, break_speed, responses);
    }

    /// Effets de chaque pas de cassage sous 1, StartBreak compris, comme BDS 1.26.70.3 (`blocs/casse-terre-main-nue`) :
    /// particules de fissure sur la face visée (`LevelEvent` 3603 + face, état du bloc au centre du bloc), puis la
    /// vitesse (3602). Le pas qui casse le bloc n'en envoie pas.
    fn send_crack_effects(
        &mut self,
        pos: [i32; 3],
        runtime_id: u32,
        face: i32,
        speed: f32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        self.broadcast_level_event(
            LevelEvent::PARTICLE_CRACK_BLOCK_DOWN + face,
            block_center(pos),
            runtime_id as i32,
            responses,
        );
        self.broadcast_level_event(
            LevelEvent::BLOCK_BREAK_SPEED,
            level_event_position(pos),
            (65535.0 * speed) as i32,
            responses,
        );
    }

    /// PMMP `Player::stopBreakBlock`.
    fn stop_break_block(&mut self, pos: [i32; 3]) {
        if self
            .block_break_handler
            .as_ref()
            .is_some_and(|h| h.pos == pos)
        {
            self.replace_block_break_handler(None);
        }
    }

    /// Avance le cassage en cours d'un PlayerAuthInput, avant ses actions de bloc ; le bloc est cassé par le
    /// serveur quand la progression atteint 1, prédiction du client ou non (BDS 1.26.70.3, suite `casse-duree`).
    /// Vitesse recalculée à chaque pas (PMMP `SurvivalBlockBreakHandler::update`).
    pub(super) fn advance_block_break(&mut self, responses: &mut Vec<Vec<u8>>) {
        let Some(handler) = &self.block_break_handler else {
            return;
        };
        let (pos, runtime_id, face) = (handler.pos, handler.runtime_id, handler.face);
        let feet = [
            self.position[0],
            self.position[1] - EYE_HEIGHT,
            self.position[2],
        ];
        if distance_squared(feet, block_center(pos)) > MAX_BREAK_DISTANCE * MAX_BREAK_DISTANCE {
            self.replace_block_break_handler(None);
            return;
        }
        // Bloc retiré entre deux pas (par `/fill`) : BDS cesse d'envoyer les fissures, sans 3601
        // (`blocs-de-lumiere-*`). Un bloc qui change d'état sous les coups (minerai de redstone allumé) se casse
        // jusqu'au bout.
        let current = self
            .chunk_cache
            .lock()
            .map(|mut cache| cache.get_block(pos[0], pos[1], pos[2]))
            .unwrap_or(BLOCKS.air);
        if current == BLOCKS.air {
            self.replace_block_break_handler(None);
            return;
        }
        let new_speed = self.break_progress_per_tick(runtime_id);
        let Some(handler) = &mut self.block_break_handler else {
            return;
        };
        handler.break_speed = new_speed;
        handler.progress += f64::from(new_speed);
        if handler.progress < 1.0 - PROGRESS_EPSILON {
            self.send_crack_effects(pos, runtime_id, face, new_speed, responses);
            return;
        }
        if self.break_block(pos, responses) {
            self.sync_server_break(pos, responses);
        } else {
            self.replace_block_break_handler(None);
            self.sync_blocks_nearby(pos, Some(face), responses);
        }
    }

    /// Effets du cassage en cours à chaque tick de jeu (PMMP `SurvivalBlockBreakHandler::update`, appelé par
    /// `Player::onUpdate`) : son de coup tous les 5 ticks, pour les autres joueurs.
    pub(super) fn tick_block_break(&mut self) {
        let Some(handler) = &mut self.block_break_handler else {
            return;
        };
        let (pos, runtime_id) = (handler.pos, handler.runtime_id);
        let fx = handler.fx_ticker % FX_INTERVAL_TICKS == 0 && handler.progress < 1.0;
        handler.fx_ticker += 1;
        if fx {
            // BDS 1.26.70.3 (`blocs-vus/cassage-vu`) : les autres joueurs reçoivent le son de coup au centre du bloc,
            // ni la particule de coup (2014) ni le geste du bras de PMMP (BDS relaie l'`Animate` du client, il n'en
            // fabrique pas). Le joueur qui casse ne reçoit pas ce son (`blocs/casse-terre-main-nue`).
            let hit = LevelSoundEvent::block_sound(
                LevelSoundEvent::HIT,
                block_center(pos),
                runtime_id as i32,
            )
            .encode();
            self.broadcasts.push((packet_id::LEVEL_SOUND_EVENT, hit));
        }
    }

    /// PMMP `Player::breakBlock` : le client a cassé le bloc ; `false` s'il faut le resynchroniser.
    fn break_block(&mut self, pos: [i32; 3], responses: &mut Vec<Vec<u8>>) -> bool {
        let reach = if self.gamemode == 1 {
            MAX_REACH_DISTANCE_CREATIVE
        } else {
            MAX_REACH_DISTANCE_SURVIVAL
        };
        if !self.can_interact(block_center(pos), reach) {
            debug!("[{}] cassage refusé en {pos:?} : hors de portée", self.addr);
            return false;
        }
        // Cassage terminé sans fin de fissures : BDS l'envoie au StopBreak qui suit.
        if self
            .block_break_handler
            .as_ref()
            .is_some_and(|h| h.pos == pos)
        {
            self.block_break_handler = None;
        }
        if self.use_break_on(pos, responses) {
            // PMMP `HungerManager::exhaust(0.005, CAUSE_MINING)`.
            if self.gamemode == 0 || self.gamemode == 2 {
                self.hunger.exhaust(&mut self.attributes, 0.005);
            }
            return true;
        }
        false
    }

    /// PMMP `World::useBreakOn` avec un joueur : validation, destruction, drops, XP, usure de l'outil.
    fn use_break_on(&mut self, pos: [i32; 3], responses: &mut Vec<Vec<u8>>) -> bool {
        let air = BLOCKS.air;
        let target = match self.chunk_cache.lock() {
            Ok(mut cache) => cache.get_block(pos[0], pos[1], pos[2]),
            Err(_) => return false,
        };
        let Some(profile) = block_break::profile(target) else {
            return false;
        };
        let tool = self.held_tool();
        let creative = self.gamemode == 1;
        let finite_resources = !creative;

        // BlockBreakEvent annulé : air, bloc incassable en survie, spectateur, aventure sans CanDestroy.
        if target == air || self.gamemode == 3 || (self.gamemode == 0 && !profile.is_breakable()) {
            return false;
        }
        if self.gamemode == 2 && !self.held_item_can_destroy(target) {
            return false;
        }

        // `doTileDrops` à faux : rien ne tombe (banc de parité, `survie-regles/sans-drops-de-blocs`).
        // shortcut: l'XP des minerais reste lâchée avec la règle à faux, à mesurer sur BDS avec un minerai cassé
        // Drops lus dans la tuile (lit, bannière, pot, cadre, boîte de Shulker…) : `block::tiles`.
        let drops = if finite_resources && self.game_rules.bool("doTileDrops") {
            match self.chunk_cache.lock() {
                Ok(mut cache) => {
                    let w = crate::block::world::BlockWorld::new(&mut cache);
                    crate::block::tiles::drop_stacks(
                        w.block_entity(pos),
                        target,
                        &tool,
                        &mut rand::thread_rng(),
                    )
                }
                Err(_) => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let xp = if finite_resources {
            crate::block_break::xp_for(target, profile, &tool, &mut rand::thread_rng())
        } else {
            0
        };

        let mut ev = crate::event::block::BlockBreakEvent {
            player_addr: self.addr,
            player_name: self.display_name.clone().unwrap_or_default(),
            position: pos,
            old_block_runtime_id: target,
            new_block_runtime_id: air,
            drops,
            xp_drop: xp,
            cancelled: false,
        };
        if let Ok(mut events) = self.events.lock() {
            events.call(&mut ev);
        }
        if ev.cancelled {
            return false;
        }

        // Lit : BDS 1.26.70.3 envoie d'abord l'autre moitié en particules sans son (2021), à sa position entière
        // (`casse-tuiles/lit-bleu`, lit de paille de `blocs-masse`).
        let other_half = crate::block::bed::other_half_pos(pos, target).and_then(|o| {
            let other = self.chunk_cache.lock().ok()?.get_block(o[0], o[1], o[2]);
            crate::block::bed::pairs(target, other).then_some((o, other))
        });
        if let Some((o, other)) = other_half {
            self.broadcast_level_event(
                LevelEvent::PARTICLE_DESTROY_NO_SOUND,
                [o[0] as f32, o[1] as f32, o[2] as f32],
                other as i32,
                responses,
            );
        }
        // `destroyBlockInternal` : particules de destruction, bloc remplacé par de l'air.
        self.broadcast_level_event(
            LevelEvent::PARTICLE_DESTROY,
            block_center(pos),
            target as i32,
            responses,
        );
        // Pas de son de casse : BDS 1.26.70.3 ne l'envoie à personne, le client le joue avec la particule 2001
        // (`blocs/casse-*`, `casse-duree`, et pour les autres joueurs `blocs-vus/cassage-vu`).
        // `Block::onBreak` : le bloc et ses autres parties (porte, lit) ; les voisins sans appui tombent à la
        // mise à jour des voisins suivante.
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let mut world = crate::block::world::BlockWorld::new(&mut cache);
            crate::block::behavior::on_break(&mut world, pos, target);
            crate::block::families::scaffolding::on_broken_below(&mut world, pos);
            crate::block::families::snow::on_player_break(
                &mut world,
                pos,
                target,
                finite_resources,
                tool.silk_touch,
            );
            crate::block::families::infested::on_player_break(
                &mut world,
                pos,
                target,
                tool.silk_touch,
                self.game_rules.bool("doTileDrops"),
            );
            crate::block::redstone::sculk::vibrate(
                &mut world,
                pos,
                crate::block::redstone::sculk::BLOCK_DESTROY,
            );
        }

        // `Item::onDestroyBlock` : usure de l'outil.
        if finite_resources {
            self.wear_held_tool(block_break::destroy_damage(profile, &tool), tool.unbreaking);
        }

        // Objets et XP partent avec le changement du monde, au tick de jeu qui suit (`block::server::drain`).
        if let Ok(mut cache) = self.chunk_cache.lock() {
            let updates = &mut cache.block_updates;
            // Les objets du bloc d'abord, puis ceux que sa casse a lâchés dans le même tick (disque du juke-box,
            // BDS 1.26.70.3, `juke-box/casse`).
            let released = std::mem::take(&mut updates.effects.block_drops);
            updates
                .effects
                .block_drops
                .extend(ev.drops.into_iter().map(|drop| (pos, drop)));
            updates.effects.block_drops.extend(released);
            if ev.xp_drop > 0 {
                updates.effects.block_xp.push((pos, ev.xp_drop));
            }
        }
        info!(
            "[{}] bloc cassé en {pos:?} : {} ({})",
            self.addr,
            BLOCKS.name_for(target).unwrap_or("?"),
            profile.class.as_deref().unwrap_or(&profile.source)
        );
        true
    }

    /// Mode aventure : l'item tenu doit lister le bloc dans `CanDestroy` (PMMP `useBreakOn`, qui
    /// compare le type de bloc ; ici par identifiant, avec ou sans espace de noms).
    fn held_item_can_destroy(&self, target: u32) -> bool {
        let Some(name) = BLOCKS.name_for(target) else {
            return false;
        };
        let item = &self.inventory.slots[self.inventory.held_slot as usize].item;
        crate::item_extra_data::ItemExtraData::parse(&item.extra_data).is_some_and(|data| {
            data.can_destroy.iter().any(|entry| {
                entry == name || name.strip_prefix("minecraft:") == Some(entry.as_str())
            })
        })
    }

    /// Applique l'usure à l'item tenu (PMMP `Durable::applyDamage` avec Solidité).
    pub(super) fn wear_held_tool(&mut self, amount: u32, unbreaking: u8) {
        if amount == 0 {
            return;
        }
        let amount =
            amount - block_break::unbreaking_reduction(amount, unbreaking, &mut rand::thread_rng());
        if amount == 0 {
            return;
        }
        let held_slot = self.inventory.held_slot as usize;
        let mut item = self.inventory.slots[held_slot].item.clone();
        // Tout objet usable, pas seulement les outils à niveau : le briquet s'use aussi (PMMP `Durable::applyDamage`).
        if crate::durability::max_durability(&item).is_none() {
            return;
        }
        let broken = crate::durability::apply_damage(&mut item, amount);
        let new_item = if broken {
            info!("[{}] outil cassé (id={})", self.addr, item.id);
            mc_rs_proto::packets::player::ItemStack::AIR
        } else {
            item
        };
        self.inventory_manager.set_slot(
            &mut self.inventory,
            crate::inventory_manager::InvKey::Main,
            held_slot,
            new_item,
        );
    }

    /// Blocs que BDS 1.26.66.1 renvoie au joueur dès qu'il pose un bloc ou vide ou remplit un seau (banc de
    /// parité : `survie-blocs/coffre`, `torche`, `porte`, `seau-d-eau`, `survie-outils/four`, et une sonde de
    /// pose sur chacune des faces, le 2026-12-05) : le bloc cliqué, celui du dessus et celui du dessous, puis
    /// de même pour son voisin côté face, quelle que soit la face. Le client a déjà prédit le résultat ; ces
    /// six envois corrigent une prédiction fausse.
    pub(super) fn sync_used_blocks(
        &mut self,
        clicked: [i32; 3],
        face: i32,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let target = side(clicked, face);
        let blocks = [
            clicked,
            side(clicked, 1),
            side(clicked, 0),
            target,
            side(target, 1),
            side(target, 0),
        ];
        self.send_blocks(&blocks, responses);
    }

    /// Blocs que BDS 1.26.70.3 renvoie quand il refuse une destruction prédite, ou quand elle arrive après
    /// qu'il a cassé le bloc lui-même (suites `casse-duree`, face est, et `blocs/casse-terre-main-nue`, face
    /// haute) : le bloc, celui du dessus, le voisin côté face et le bloc au-dessus de ce voisin, dans cet
    /// ordre et sans dédoublonner.
    fn sync_predicted_break(&mut self, pos: [i32; 3], face: i32, responses: &mut Vec<Vec<u8>>) {
        let target = side(pos, face);
        self.send_blocks(&[pos, side(pos, 1), target, side(target, 1)], responses);
    }

    /// Blocs que BDS 1.26.70.3 envoie quand il casse lui-même le bloc, au bout de la progression ou au clic en
    /// créatif (suites `casse-duree`, `blocs/casse-terre-main-nue`, `casse-pierre-pioche`, `casse-creatif`) :
    /// le bloc et celui du dessus, deux fois, avec la particule de destruction ; le changement du monde renvoie le
    /// bloc ensuite. Une prédiction acceptée n'envoie que ce dernier.
    fn sync_server_break(&mut self, pos: [i32; 3], responses: &mut Vec<Vec<u8>>) {
        let above = side(pos, 1);
        self.send_blocks(&[pos, above, pos, above], responses);
    }

    /// Renvoie au joueur l'état actuel de `blocks`, dans l'ordre (UpdateBlock, couche 0).
    fn send_blocks(&mut self, blocks: &[[i32; 3]], responses: &mut Vec<Vec<u8>>) {
        let ids: Vec<u32> = match self.chunk_cache.lock() {
            Ok(mut cache) => blocks
                .iter()
                .map(|b| cache.get_block(b[0], b[1], b[2]))
                .collect(),
            Err(_) => return,
        };
        for (&block, runtime_id) in blocks.iter().zip(ids) {
            let payload = UpdateBlock {
                position: block,
                runtime_id,
                flags: 3,
                layer: 0,
            }
            .encode();
            responses.push(self.encode_compressed_packet(packet_id::UPDATE_BLOCK, &payload));
        }
    }

    /// PMMP `InGamePacketHandler::syncBlocksNearby` : renvoie les blocs autour d'une action refusée.
    pub(super) fn sync_blocks_nearby(
        &mut self,
        pos: [i32; 3],
        face: Option<i32>,
        responses: &mut Vec<Vec<u8>>,
    ) {
        let feet = [
            self.position[0],
            self.position[1] - EYE_HEIGHT,
            self.position[2],
        ];
        if distance_squared(level_event_position(pos), feet) >= 10_000.0 {
            return;
        }
        let mut blocks: Vec<[i32; 3]> = all_sides(pos).to_vec();
        match face {
            Some(face) => blocks.extend(all_sides(side(pos, face))),
            None => blocks.push(pos),
        }
        blocks.sort_unstable();
        blocks.dedup();
        self.send_blocks(&blocks, responses);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides_follow_pmmp_facing() {
        assert_eq!(side([0, 0, 0], 0), [0, -1, 0]);
        assert_eq!(side([0, 0, 0], 1), [0, 1, 0]);
        assert_eq!(side([0, 0, 0], 2), [0, 0, -1]);
        assert_eq!(side([0, 0, 0], 3), [0, 0, 1]);
        assert_eq!(side([0, 0, 0], 4), [-1, 0, 0]);
        assert_eq!(side([0, 0, 0], 5), [1, 0, 0]);
    }
}
