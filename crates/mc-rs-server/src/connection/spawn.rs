use tracing::{debug, info};

use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::chunks::*;
use mc_rs_proto::packets::login::*;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::*;
use mc_rs_proto::packets::world::*;

use crate::item_registry;

use super::{Connection, ConnectionState};

/// Encode UpdateAttributesPacket — format protocol 944 (dragonfly/gophertunnel).
///
/// Layout par attribut :
///   f32 Min, f32 Max, f32 Value, f32 DefaultMin, f32 DefaultMax, f32 Default,
///   string Name, VarU32 ModifierCount (+ modifiers)
///
/// PMMP 924 n'avait que `Min, Max, Value, Default` (4 floats). Protocol 944
/// a ajouté `DefaultMin` et `DefaultMax`. Sans ces deux champs, le client
/// désaligne le parsing et **crash** (observé : disconnect 280-400ms après
/// réception du paquet UpdateAttributes).
fn encode_update_attrs_inline(
    entity_runtime_id: u64,
    attrs: &[crate::attribute::Attribute],
) -> Vec<u8> {
    let mut w = mc_rs_proto::io::ProtoWriter::with_capacity(128);
    w.write_var_u64(entity_runtime_id);
    w.write_var_u32(attrs.len() as u32);
    for a in attrs {
        w.write_f32_le(a.min_value);
        w.write_f32_le(a.max_value);
        w.write_f32_le(a.current_value);
        // Protocol 944 : DefaultMin + DefaultMax juste avant Default.
        w.write_f32_le(a.min_value); // DefaultMin = same as Min (vanilla behavior)
        w.write_f32_le(a.max_value); // DefaultMax = same as Max
        w.write_f32_le(a.default_value);
        w.write_string(&a.id);
        w.write_var_u32(0); // modifier count
    }
    w.write_var_u64(0); // tick
    w.into_bytes()
}

/// Hauteur des yeux au-dessus des pieds : la position d'un joueur est celle de ses yeux. BDS 1.26.66.1
/// envoie 1,62 (MovePlayer de `/tp`, Respawn) ; PMMP `Human::getOffsetPosition` ajoutait 0,001.
pub(crate) const PLAYER_EYE_HEIGHT: f32 = 1.62;

pub(super) use crate::world::default_spawn::find_surface_in_loaded_world;

/// Height of a world spawn that BDS has not placed yet (`level.dat` and `StartGame` of a new world).
const UNKNOWN_SPAWN_Y: i32 = 32767;

impl Connection {
    /// Paquets d'avant l'apparition, dans l'ordre de BDS 1.26.70.3 (harnais `connexion/paquets-de-connexion`) :
    /// joueurs endormis, entrée du joueur dans la liste, horloge, structures, StartGame, registres, réglages et
    /// capacités, liste et capacités renvoyées, biomes, entités, brouillard, caméras, attributs, créatif,
    /// garnitures, inventaire, case de barre, recettes. AvailableCommands part ensuite de la boucle principale,
    /// suivi de `after_commands_packets`.
    pub(super) fn send_pre_spawn_packets(&mut self) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();

        // Compte des joueurs endormis, premier paquet du lot de StartGame chez BDS.
        let rank = self.worlds.roster().join(self.entity_runtime_id);
        self.list_colour = crate::world::player_roster::PlayerRoster::list_colour(rank);
        self.player_index = rank as i32 + 1;
        let sleeping = self.sleeping_players_packet();
        responses.push(self.encode_compressed_packet(packet_id::LEVEL_EVENT_GENERIC, &sleeping));

        // Le joueur dans la liste des joueurs, avant StartGame comme chez BDS, renvoyé après les règles de jeu.
        let player_list = self.self_player_list();
        if !super::prespawn_debug_empty("playerlist") {
            responses.push(self.encode_compressed_packet(packet_id::PLAYER_LIST, &player_list));
        }

        // Horloge du monde : état avant StartGame, registre après ItemRegistry (ordre de BDS, voir
        // `world_clock`).
        let time = crate::world_clock::current_time();
        responses.push(self.encode_compressed_packet(
            packet_id::SYNC_WORLD_CLOCKS,
            &crate::world_clock::sync_state(time, crate::world_clock::current_paused()),
        ));

        // Données de jeu de BDS envoyées avant StartGame, dans son ordre :
        // structures jigsaw (exigées par le client 1.26.50+, sinon
        // `MissingStructureData`), puis formes de blocs. Voir `bds_packets.rs`.
        if !super::prespawn_debug_empty("jigsaw") {
            responses.push(self.encode_compressed_packet(
                packet_id::JIGSAW_STRUCTURE_DATA,
                crate::bds_packets::JIGSAW_STRUCTURE_DATA,
            ));
        }
        if !super::prespawn_debug_empty("voxel") {
            responses.push(self.encode_compressed_packet(
                packet_id::VOXEL_SHAPES,
                crate::bds_packets::VOXEL_SHAPES,
            ));
        }

        // StartGame
        let mut start_game = StartGame::default_with_id(self.entity_unique_id, self.position);
        start_game.actor_runtime_id = self.entity_runtime_id;
        // World spawn of a new world: BDS 1.26.70.3 keeps the column with the height still unknown, `(x, 32767, z)`,
        // and announces a player arriving there one block above (suite `apparition`).
        if let Some((x, z)) = self.world_spawn_column() {
            start_game.spawn_position = [x, UNKNOWN_SPAWN_Y, z];
        }
        if let Some((x, z)) = self.arrival_column() {
            start_game.player_position = Self::arrival_announced(x, z)[0];
        }
        // Valeurs protocole (PMMP PreSpawnPacketHandler : coreGameModeToProtocol), 5 pour le joueur dans le mode du
        // monde, comme BDS.
        start_game.player_gamemode = super::announced_game_type(self.gamemode, self.world_gamemode);
        start_game.world_gamemode = super::protocol_game_type(self.world_gamemode);
        start_game.difficulty = self.current_difficulty;
        // Permission par défaut du serveur (`PlayerPermissionLevel` : 1 membre, 2 opérateur), comme BDS 1.26.70.3
        // avec `default-player-permission-level` (harnais `connexion/startgame`, `membre-par-defaut/startgame`).
        start_game.default_player_permission = if self.config.default_operator { 2 } else { 1 };
        // Sans triches, BDS 1.26.70.3 annonce les commandes désactivées et les succès permis
        // (`sans-triche/startgame`).
        start_game.commands_enabled = self.config.allow_cheats;
        start_game.achievements_disabled = self.config.allow_cheats;
        // Settings of server.toml announced as BDS 1.26.70.3 announces its server.properties
        // (`reglages-serveur/startgame`). BDS leaves `PersonaDisabled` false even with `disable-persona`.
        start_game.server_chunk_tick_radius = self.config.tick_distance;
        start_game.chat_restriction_level = self.config.chat_restriction_level;
        start_game.disable_player_interactions = self.config.disable_player_interaction;
        start_game.disable_custom_skins = self.config.disable_custom_skins;
        start_game.world_name = self.config.world_name.clone();
        // BDS 1.26.70.3 (`connexion/startgame`): the level id is the world's name, the time is that of the world
        // clock, and the enchanting seed is the player's.
        start_game.level_id = self.config.world_name.clone();
        // shortcut: the clock equals the age of the world BDS sends on a new world only; to measure after `/time set`,
        // where the two may differ
        start_game.current_tick = time.max(0) as u64;
        start_game.enchantment_seed = self.inventory.enchantment_seed;
        start_game.seed = self.config.world_seed;
        start_game.generator = self.config.generator_id;
        // Spawn dans la dimension restaurée (ex. reconnexion dans le Nether/End).
        start_game.dimension = self.current_dimension;
        // Règles de jeu courantes, sous leurs noms réseau (BDS en envoie 39).
        start_game.game_rules = self.game_rules.wire_rules();
        // Blocs vanilla data-driven : sans leurs définitions, la palette du
        // client est incomplète (voir `world::data_driven_blocks`).
        start_game.block_properties = crate::world::data_driven_blocks::block_properties().to_vec();
        responses.push(self.encode_compressed_packet(packet_id::START_GAME, &start_game.encode()));
        // Propriétés d'entité par type, entre StartGame et ItemRegistry comme sur BDS.
        for payload in crate::entity_properties::sync_payloads() {
            responses.push(self.encode_compressed_packet(packet_id::SYNC_ACTOR_PROPERTY, &payload));
        }

        responses.push(
            self.encode_compressed_packet(packet_id::ITEM_REGISTRY, item_registry::payload()),
        );
        // Point de réapparition du joueur. Sans point propre, BDS 1.26.70.3 envoie un point indéfini : positions
        // `i32::MIN`, dimension 3 (harnais `connexion/paquets-de-connexion`).
        // shortcut: point propre (lit, ancre) non relevé à la connexion, rien n'est envoyé ; à mesurer avec un
        // joueur qui se reconnecte après avoir dormi
        if !self.has_personal_spawn {
            let spawn = SetSpawnPosition {
                spawn_type: 0,
                position: [i32::MIN; 3],
                dimension: 3,
                spawn_position: [i32::MIN; 3],
            };
            responses.push(
                self.encode_compressed_packet(packet_id::SET_SPAWN_POSITION, &spawn.encode()),
            );
        }
        responses.push(self.encode_compressed_packet(
            packet_id::SYNC_WORLD_CLOCKS,
            &crate::world_clock::registry(time, crate::world_clock::current_paused()),
        ));
        // Puis, chez BDS : difficulté, commandes permises (faux sans triches, harnais `sans-triche`), réglages
        // d'aventure, capacités et règles de jeu (déjà dans StartGame, renvoyées en entier par GameRulesChanged).
        let difficulty = mc_rs_proto::packets::world::SetDifficulty {
            difficulty: self.current_difficulty.max(0) as u32,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::SET_DIFFICULTY, &difficulty.encode()));
        responses.push(self.encode_compressed_packet(
            packet_id::SET_COMMANDS_ENABLED,
            &[u8::from(self.config.allow_cheats)],
        ));
        let adventure = UpdateAdventureSettings::default_survival();
        responses.push(
            self.encode_compressed_packet(
                packet_id::UPDATE_ADVENTURE_SETTINGS,
                &adventure.encode(),
            ),
        );
        let abilities = self.abilities(self.gamemode).encode();
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_ABILITIES, &abilities));
        let rules = mc_rs_proto::packets::world::GameRulesChanged {
            rules: self.game_rules.wire_rules(),
        };
        responses
            .push(self.encode_compressed_packet(packet_id::GAME_RULES_CHANGED, &rules.encode()));
        if !super::prespawn_debug_empty("playerlist") {
            responses.push(self.encode_compressed_packet(packet_id::PLAYER_LIST, &player_list));
        }
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_ABILITIES, &abilities));

        // BiomeDefinitionList complète de BDS, à sa place dans l'ordre de BDS (après
        // GameRulesChanged). Une liste vide remplaçait les définitions du client
        // (déconnexion « Block » en 1.26.45) ; voir `bds_packets.rs`.
        if !super::prespawn_debug_empty("biomes") {
            responses.push(self.encode_compressed_packet(
                packet_id::BIOME_DEFINITION_LIST,
                crate::bds_packets::BIOME_DEFINITION_LIST,
            ));
        }

        // AvailableActorIdentifiers -- real NBT from PMMP
        static ENTITY_IDENTIFIERS_NBT: &[u8] = include_bytes!("../../data/entity_identifiers.nbt");
        responses.push(self.encode_compressed_packet(
            packet_id::AVAILABLE_ACTOR_IDENTIFIERS,
            ENTITY_IDENTIFIERS_NBT,
        ));

        // Brouillard du joueur (pile vide), préréglages de caméra, visée assistée vanilla et trajectoires de
        // caméra (liste vide), comme BDS. `/camera … set <préréglage>` désigne les préréglages par indice.
        responses.push(self.encode_compressed_packet(packet_id::PLAYER_FOG, &[0]));
        responses.push(self.encode_compressed_packet(
            packet_id::CAMERA_PRESETS,
            &mc_rs_proto::packets::presentation::encode_camera_presets(
                &mc_rs_proto::packets::presentation::vanilla_camera_presets(),
            ),
        ));
        responses.push(self.encode_compressed_packet(
            packet_id::CAMERA_AIM_ASSIST_PRESETS,
            crate::bds_packets::CAMERA_AIM_ASSIST_PRESETS,
        ));
        responses.push(self.encode_compressed_packet(packet_id::CAMERA_SPLINE, &[0]));

        // Tous les attributs du joueur, comme BDS et PMMP (`AttributeMap::sync_all`).
        let all_attributes = self.attributes.sync_all();
        let payload = encode_update_attrs_inline(self.entity_runtime_id, &all_attributes);
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &payload));

        // CreativeContent — inventaire créatif vanilla 1.26.50 chargé
        // depuis `data/creative_items.nbt` (dragonfly v0.11.5) : groupes
        // avec icônes et noms i18n, entrées numérotées dans l'ordre.
        let (creative_groups, creative_items) = if super::prespawn_debug_empty("creative") {
            (Vec::new(), Vec::new())
        } else {
            (
                crate::creative_content::groups(),
                crate::creative_content::items(),
            )
        };
        responses.push(self.encode_compressed_packet(
            packet_id::CREATIVE_CONTENT,
            &CreativeContent::encode(&creative_groups, &creative_items),
        ));

        // TrimData — garnitures d'armure de BDS, juste après CreativeContent (voir `trim_data.rs`).
        if !super::prespawn_debug_empty("trim") {
            responses.push(
                self.encode_compressed_packet(packet_id::TRIM_DATA, crate::trim_data::payload()),
            );
        }

        // Inventaire, puis la case tenue sélectionnée par PlayerHotbar (`sync_all`), comme chez BDS (pas de
        // MobEquipment).
        self.push_inventory_sync(&mut responses);

        // CraftingData — recettes de BDS (`recipes_bds`) encodées au boot.
        // Fallback sur un paquet vide si le payload n'a pas été initialisé.
        let crafting_payload = crate::crafting::CRAFTING_DATA_PAYLOAD
            .get()
            .filter(|_| !super::prespawn_debug_empty("crafting"));
        let crafting_data = match crafting_payload {
            Some(payload) => self.encode_compressed_packet(packet_id::CRAFTING_DATA, payload),
            None => self
                .encode_compressed_packet(packet_id::CRAFTING_DATA, &CraftingData::encode_empty()),
        };
        responses.push(crafting_data);

        info!("[{}] Sent {} PreSpawn packets", self.addr, responses.len());

        responses
    }

    /// Paquets que BDS 1.26.70.3 envoie juste après AvailableCommands, avant que le client demande sa distance
    /// de vue : recherche du point d'apparition annoncée deux fois (`Respawn` état 0, aux yeux puis aux pieds),
    /// son d'apparition du joueur, métadonnées, structure où il se trouve (aucune).
    pub fn prepared_after_commands_packets(&mut self) -> Vec<Vec<u8>> {
        use mc_rs_proto::packets::dimension::{respawn_state, Respawn};
        let eyes = self.position;
        let feet = [eyes[0], eyes[1] - PLAYER_EYE_HEIGHT, eyes[2]];
        // At the world spawn of a new world, the search is announced on the column at the unknown height.
        let searched = self
            .arrival_column()
            .map_or([eyes, feet], |(x, z)| Self::arrival_announced(x, z));
        let mut responses = Vec::new();
        // Joueur qui revient : ses options d'affichage, avant la recherche du point d'apparition.
        for (id, payload) in self.screen_options.packets_after_commands() {
            responses.push(self.encode_compressed_packet(id, &payload));
        }
        for position in searched {
            let searching = Respawn {
                position,
                respawn_state: respawn_state::SEARCHING_FOR_SPAWN,
                actor_runtime_id: 0,
            };
            responses.push(self.encode_compressed_packet(packet_id::RESPAWN, &searching.encode()));
        }
        let sound = LevelSoundEvent {
            sound: LevelSoundEvent::SPAWN,
            position: [0.0; 3],
            extra_data: -1,
            entity_type: "minecraft:player".to_string(),
            is_baby_mob: false,
            disable_relative_volume: false,
            actor_unique_id: self.entity_unique_id,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::LEVEL_SOUND_EVENT, &sound.encode()));
        // Métadonnées complètes, sans « respire » : BDS 1.26.70.3 ne pose ce drapeau qu'à l'initialisation du joueur
        // (`handle_set_local_player_as_initialized`).
        let mut metadata = self.player_metadata();
        if let Some((_, _, MetadataValue::Long(flags))) =
            metadata.iter_mut().find(|(key, _, _)| *key == 0)
        {
            *flags &= !entity_flags::BREATHING;
        }
        let actor_data = SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata,
            tick: 0,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &actor_data.encode()));
        responses.push(self.encode_compressed_packet(packet_id::CURRENT_STRUCTURE_FEATURE, &[0]));
        let resync =
            encode_update_attrs_inline(self.entity_runtime_id, &self.attributes.spawn_resync());
        responses.push(self.encode_compressed_packet(packet_id::UPDATE_ATTRIBUTES, &resync));
        responses
            .into_iter()
            .map(|response| self.prepare_for_send(response))
            .collect()
    }

    /// Column of the world spawn when BDS has not placed its height: no `/setworldspawn` and a column chosen by the
    /// climate search (`noise` generator). It stays so in `level.dat`, for every player and after a restart.
    fn world_spawn_column(&self) -> Option<(i32, i32)> {
        self.world_spawn_block
            .is_none()
            .then(|| self.worlds.default_spawn_column())
            .flatten()
    }

    /// Column of the world spawn when this player arrives there: a player without a save, in the Overworld, on a
    /// world whose spawn height is unknown. A returning player is announced at their saved position, as BDS
    /// (`apparition/reconnexion`).
    fn arrival_column(&self) -> Option<(i32, i32)> {
        let arriving = !self.loaded_save && !self.has_personal_spawn && self.current_dimension == 0;
        arriving.then(|| self.world_spawn_column()).flatten()
    }

    /// Eyes then feet of the player announced on column `(x, z)` before the height is known, as BDS: feet one block
    /// above `UNKNOWN_SPAWN_Y`.
    fn arrival_announced(x: i32, z: i32) -> [[f32; 3]; 2] {
        let feet = [x as f32 + 0.5, (UNKNOWN_SPAWN_Y + 1) as f32, z as f32 + 0.5];
        [[feet[0], feet[1] + PLAYER_EYE_HEIGHT, feet[2]], feet]
    }

    /// Entrée du joueur dans la liste des joueurs, telle qu'il la reçoit à la connexion.
    fn self_player_list(&self) -> Vec<u8> {
        PlayerList {
            action: PlayerList::ACTION_ADD,
            entries: vec![crate::player::presence::list_entry(self)],
        }
        .encode()
    }

    pub(super) fn handle_request_chunk_radius(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let radius = reader.read_var_i32().unwrap_or(4);
        let clamped = radius.clamp(2, self.config.max_view_distance);
        self.view_distance = clamped;
        info!(
            "[{}] RequestChunkRadius: {} (responding with {})",
            self.addr, radius, clamped
        );

        let mut responses = Vec::new();

        // ChunkRadiusUpdated
        let radius_pkt = ChunkRadiusUpdated { radius: clamped };
        responses.push(
            self.encode_compressed_packet(packet_id::CHUNK_RADIUS_UPDATED, &radius_pkt.encode()),
        );

        // NetworkChunkPublisherUpdate
        let spawn_x = self.position[0] as i32;
        let spawn_y = self.position[1] as i32;
        let spawn_z = self.position[2] as i32;
        let publisher = NetworkChunkPublisherUpdate {
            position: [spawn_x, spawn_y, spawn_z],
            radius: (clamped * 16) as u32,
        };
        responses.push(self.encode_compressed_packet(
            packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
            &publisher.encode(),
        ));

        let spawn_chunk_x = spawn_x >> 4;
        let spawn_chunk_z = spawn_z >> 4;
        self.last_chunk_x = spawn_chunk_x;
        self.last_chunk_z = spawn_chunk_z;
        self.order_chunks();
        self.chunk_order_countdown = u32::MAX;
        responses.extend(self.send_chunk_batch());
        info!(
            "[{}] Queued spawn chunks (radius={}), first batch={}, remaining_queue={}",
            self.addr,
            clamped,
            self.sent_chunks.len(),
            self.chunk_load_queue.len()
        );

        // Point d'apparition trouvé (`Respawn` état 1, aux yeux), puis SetHealth juste avant PLAYER_SPAWN, comme
        // BDS 1.26.70.3.
        let ready = mc_rs_proto::packets::dimension::Respawn {
            position: self.position,
            respawn_state: mc_rs_proto::packets::dimension::respawn_state::READY_TO_SPAWN,
            actor_runtime_id: 0,
        };
        responses.push(self.encode_compressed_packet(packet_id::RESPAWN, &ready.encode()));
        // A player arriving on the column still sends a few inputs from the announced height (y = 32769.62, then
        // 32768) before taking the point found: they are ignored until the client reaches it, as after a
        // teleport, instead of being corrected as a climb of 32,000 blocks (BDS corrects nothing there).
        if self.arrival_column().is_some() {
            self.player.teleport_pending = Some(self.position);
        }
        // SetHealth juste avant PLAYER_SPAWN, comme BDS 1.26.66.1.
        let mut health = mc_rs_proto::io::ProtoWriter::with_capacity(4);
        health.write_var_i32(
            self.attributes
                .must_get(crate::attribute::ids::HEALTH)
                .current_value
                .ceil() as i32,
        );
        responses.push(self.encode_compressed_packet(packet_id::SET_HEALTH, health.as_bytes()));

        // PLAYER_SPAWN
        let spawn_status = PlayStatus {
            status: PlayStatusType::PlayerSpawn,
        };
        responses
            .push(self.encode_compressed_packet(packet_id::PLAY_STATUS, &spawn_status.encode()));
        self.state = ConnectionState::SpawnResponse;
        debug!("[{}] -> SpawnResponse state", self.addr);

        responses
    }

    /// Re-handle RequestChunkRadius en cours de jeu : le client peut renvoyer
    /// le paquet quand l'utilisateur change la "Render Distance" dans les
    /// settings vidéo. Contrairement à la version PreSpawn, on ne renvoie pas
    /// PLAY_STATUS et on ne change pas l'état — on se contente de mettre à
    /// jour le radius, re-queuer les chunks dans la nouvelle frontière, et
    /// notifier le client via ChunkRadiusUpdated + NetworkChunkPublisherUpdate.
    /// `order_chunks` retire les chunks devenus hors-vue de `sent_chunks` et
    /// queue les nouveaux qui entrent en vue.
    pub(super) fn handle_request_chunk_radius_ingame(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        let radius = reader.read_var_i32().unwrap_or(self.view_distance);
        let clamped = radius.clamp(2, self.config.max_view_distance);
        if clamped == self.view_distance {
            return Vec::new();
        }
        let previous = self.view_distance;
        self.view_distance = clamped;
        info!(
            "[{}] RequestChunkRadius (in-game): {} → {} (was {})",
            self.addr, radius, clamped, previous
        );

        let mut responses = Vec::new();

        let radius_pkt = ChunkRadiusUpdated { radius: clamped };
        responses.push(
            self.encode_compressed_packet(packet_id::CHUNK_RADIUS_UPDATED, &radius_pkt.encode()),
        );

        let px = self.position[0] as i32;
        let py = self.position[1] as i32;
        let pz = self.position[2] as i32;
        let publisher = NetworkChunkPublisherUpdate {
            position: [px, py, pz],
            radius: (clamped * 16) as u32,
        };
        responses.push(self.encode_compressed_packet(
            packet_id::NETWORK_CHUNK_PUBLISHER_UPDATE,
            &publisher.encode(),
        ));

        // Recalcule la liste des chunks à streamer. Si on a réduit, les chunks
        // hors-vue sont retirés de `sent_chunks` ; si on a élargi, les nouveaux
        // sont push en queue. Le streaming est piloté par `send_queued_chunks`
        // au tick suivant.
        self.order_chunks();
        self.chunk_order_countdown = 0;

        responses
    }

    #[allow(dead_code)]
    pub(super) fn send_player_spawn(&mut self) -> Vec<Vec<u8>> {
        if self.state != ConnectionState::PreSpawn {
            return Vec::new();
        }
        info!("[{}] Sending PlayStatus(PLAYER_SPAWN)", self.addr);
        let spawn_status = PlayStatus {
            status: PlayStatusType::PlayerSpawn,
        };
        let response =
            self.encode_compressed_packet(packet_id::PLAY_STATUS, &spawn_status.encode());
        self.state = ConnectionState::SpawnResponse;
        debug!("[{}] -> SpawnResponse state", self.addr);
        vec![response]
    }

    pub(super) fn handle_set_local_player_as_initialized(&mut self) -> Vec<Vec<u8>> {
        info!(
            "[{}] {} is now in-game!",
            self.addr,
            self.display_name.as_deref().unwrap_or("Player")
        );
        self.state = ConnectionState::InGame;
        // BDS 1.26.70.3 envoie alors les recettes débloquées (`UnlockedRecipes` type 1), puis les seuls drapeaux du
        // joueur, « respire » compris (connexion/login).
        let unlocked = self
            .recipe_unlocks
            .initial_packet(crate::recipe_unlocks::index());
        let mut out = vec![self.encode_compressed_packet(packet_id::UNLOCKED_RECIPES, &unlocked)];
        let flags = self
            .player_metadata()
            .into_iter()
            .filter(|(key, _, _)| *key == 0)
            .collect();
        let actor_data = SetActorData {
            runtime_entity_id: self.entity_runtime_id,
            metadata: flags,
            tick: 0,
        };
        out.push(self.encode_compressed_packet(packet_id::SET_ACTOR_DATA, &actor_data.encode()));
        out
    }
}
