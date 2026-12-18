use base64::Engine;
use tracing::{debug, info, warn};

use mc_rs_crypto::ecdh;
use mc_rs_crypto::jwt;
use mc_rs_proto::io::ProtoReader;
use mc_rs_proto::packets::login::*;
use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::PlayerListAdd;

use crate::player_data;

use super::{Connection, ConnectionState};

impl Connection {
    /// `ClientCacheStatus` : le client dit s'il sait recevoir les chunks par le cache de blobs. BDS 1.26.70.3 ne
    /// répond rien (aucun paquet de cache dans les relevés du banc).
    // shortcut: chunks toujours envoyés entiers, sans cache de blobs ; à reprendre avec le chantier du
    // chargement par sous-chunks (`SubChunkPacket`), qui le porte chez BDS
    pub(super) fn handle_client_cache_status(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        match ClientCacheStatus::decode(reader) {
            Ok(status) => debug!(
                "[{}] cache de blobs du client : {}",
                self.addr, status.enabled
            ),
            Err(e) => debug!("[{}] ClientCacheStatus illisible : {e}", self.addr),
        }
        Vec::new()
    }

    pub(super) fn handle_request_network_settings(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        let Ok(pkt) = RequestNetworkSettings::decode(reader) else {
            return Vec::new();
        };

        info!(
            "[{}] RequestNetworkSettings: protocol={}",
            self.addr, pkt.protocol_version
        );

        if pkt.protocol_version != mc_rs_proto::CURRENT_PROTOCOL {
            warn!(
                "[{}] Incompatible protocol: {} (expected {})",
                self.addr,
                pkt.protocol_version,
                mc_rs_proto::CURRENT_PROTOCOL
            );
            // BDS 1.26.66.1 répond par un PlayStatus seul, sans Disconnect : client trop ancien, ou serveur
            // trop ancien (banc de parité, suite `refus-version` ; PocketMine-MP
            // `NetworkSession::disconnectIncompatibleProtocol`).
            let status = if (pkt.protocol_version as i64) < mc_rs_proto::CURRENT_PROTOCOL as i64 {
                PlayStatusType::LoginFailedClient
            } else {
                PlayStatusType::LoginFailedServer
            };
            return vec![
                self.encode_raw_packet(packet_id::PLAY_STATUS, &PlayStatus { status }.encode())
            ];
        }

        let mut settings = NetworkSettings::default_settings();
        // `compression-threshold` of BDS (`reglages-serveur/reseau-et-packs`).
        // shortcut: zlib only, BDS's `compression-algorithm = snappy` has no equivalent: the main loop shares zlib
        // batches between players. To do with a per-player batch algorithm.
        settings.compression_threshold = self.config.compression_threshold;
        let response = self.encode_raw_packet(packet_id::NETWORK_SETTINGS, &settings.encode());

        self.state = ConnectionState::Login;
        debug!("[{}] -> Login state", self.addr);

        vec![response]
    }

    pub(super) fn handle_login(&mut self, reader: &mut ProtoReader) -> Vec<Vec<u8>> {
        let Ok(pkt) = Login::decode(reader) else {
            warn!("[{}] Failed to decode Login packet", self.addr);
            return Vec::new();
        };

        info!("[{}] Login: protocol={}", self.addr, pkt.protocol_version);

        // `online_mode` : jeton OpenID vérifié (`xbox_auth.rs`). Un joueur hors ligne ou mal authentifié reçoit,
        // comme chez BDS 1.26.66.1, un Disconnect `NotAuthenticated` sans message, juste après NetworkSettings
        // (banc de parité, suite `refus-hors-ligne`).
        if let Some(auth) = self.config.xbox_auth.clone() {
            if let Err(reason) = verify_online_login(&auth, &pkt) {
                warn!("[{}] Not authenticated: {reason}", self.addr);
                let disconnect = Disconnect {
                    reason: DisconnectReason::NotAuthenticated,
                    message: Some(String::new()),
                };
                return vec![
                    self.encode_compressed_packet(packet_id::DISCONNECT, &disconnect.encode())
                ];
            }
        }

        // Parse authInfoJson to extract identity and public key
        let mut authenticated = false;
        match jwt::extract_login_identity(&pkt.chain_data) {
            Ok(identity) => {
                authenticated = identity.authenticated;
                // Liste d'autorisation active : un joueur absent reçoit, comme chez BDS 1.26.70.3, un Disconnect
                // `NotAllowed` sans message juste après NetworkSettings (harnais `liste-autorisation/allowlist-refus`).
                if self.config.allowlist.refuses(&identity.display_name) {
                    info!(
                        "[{}] {} absent de la liste d'autorisation, connexion refusée",
                        self.addr, identity.display_name
                    );
                    let disconnect = Disconnect {
                        reason: DisconnectReason::NotAllowed,
                        message: Some(String::new()),
                    };
                    return vec![
                        self.encode_compressed_packet(packet_id::DISCONNECT, &disconnect.encode())
                    ];
                }
                self.client_pub_key_b64 = Some(identity.public_key_b64);
                self.display_name = Some(identity.display_name);
                self.xuid = if identity.xuid.is_empty() {
                    None
                } else {
                    Some(identity.xuid)
                };
                if !identity.uuid_str.is_empty() {
                    self.uuid = uuid::Uuid::parse_str(&identity.uuid_str).ok();
                } else if let Some(ref xuid) = self.xuid {
                    // Authentification Xbox : le jeton ne porte pas d'UUID, il se
                    // déduit du XUID (sinon tous les joueurs ont l'UUID nul).
                    self.uuid = Some(uuid_from_xuid(xuid));
                }
                let self_signed_id = jwt::decode_jwt(&pkt.client_data_jwt)
                    .ok()
                    .and_then(|data| data.claims["SelfSignedId"].as_str().map(str::to_string))
                    .unwrap_or_default();
                self.save_key = player_data::save_key(
                    identity.authenticated,
                    self.xuid.as_deref(),
                    &self_signed_id,
                );
                // Load saved player data if exists
                if let Some(ref key) = self.save_key {
                    if let Some(save) = player_data::load_player(
                        &crate::config::world_dir(&self.config.world_name),
                        key,
                    ) {
                        self.loaded_save = true;
                        self.position = [
                            save.position[0] as f32,
                            save.position[1] as f32,
                            save.position[2] as f32,
                        ];
                        self.yaw = save.rotation[0];
                        self.pitch = save.rotation[1];
                        self.gamemode = save.gamemode;
                        if let Some(spawn_position) = save.spawn_position {
                            let saved = [
                                spawn_position[0] as f32,
                                spawn_position[1] as f32,
                                spawn_position[2] as f32,
                            ];
                            // Les sauvegardes d'avant `has_personal_spawn` portent le point du monde : il ne
                            // devient pas un point propre au joueur.
                            self.has_personal_spawn = saved != self.spawn_position;
                            self.spawn_position = saved;
                            self.spawn_dimension = save.spawn_dimension;
                            self.spawn_anchor = save.spawn_anchor;
                        }
                        self.restore_saved_survival(&save);
                        self.inventory = save.inventory.into_runtime();
                        self.restore_saved_health(save.health, save.hunger);
                        self.tags = save.tags.into_iter().collect();
                        self.seen_credits = save.seen_credits;
                        self.screen_options = super::screen_options::ScreenOptions::from_save(
                            save.inventory_options,
                            &save.furnace_options,
                        );
                        self.recipe_unlocks = crate::recipe_unlocks::RecipeUnlocks::from_saved(
                            save.unlocked_recipes.clone(),
                        );
                        if let Some(unique) = save.unique_id {
                            self.entity_unique_id = unique;
                        }
                        // Restaure la dimension : on bascule le cache de chunks vers le
                        // bon monde pour que StartGame + le chargement initial s'y fassent.
                        self.current_dimension = save.dimension;
                        self.chunk_cache = self.worlds.arc(save.dimension);
                        info!(
                            "[{}] Restored position: {:.1}, {:.1}, {:.1} (gamemode={}, dim={})",
                            self.addr,
                            self.position[0],
                            self.position[1],
                            self.position[2],
                            self.gamemode,
                            self.current_dimension,
                        );
                    }
                }

                // BDS : à sa première venue, le joueur reçoit un identifiant unique de la session (démarrage du
                // monde, compteur), puis il garde celui de sa sauvegarde.
                if self.entity_unique_id == self.entity_runtime_id as i64 {
                    let start = self
                        .chunk_cache
                        .lock()
                        .map(|c| c.actor_world_start())
                        .unwrap_or(0);
                    self.entity_unique_id =
                        crate::entity_storage::keys::qualified_id(start, self.entity_unique_id);
                }
                crate::player_registry::set_player_unique_id(
                    self.entity_runtime_id,
                    self.entity_unique_id,
                );
                info!(
                    "[{}] Player: {} (xuid={}, auth={})",
                    self.addr,
                    self.display_name.as_deref().unwrap_or("?"),
                    self.xuid.as_deref().unwrap_or("none"),
                    if identity.authenticated {
                        "xbox"
                    } else {
                        "offline"
                    },
                );
            }
            Err(e) => {
                warn!("[{}] Login identity parse failed: {}", self.addr, e);
                // Fallback: try to get the key from the client data JWT header
                if !pkt.client_data_jwt.is_empty() {
                    if let Ok(decoded) = jwt::decode_jwt(&pkt.client_data_jwt) {
                        if let Some(key) = decoded.header.get("x5u").and_then(|v| v.as_str()) {
                            debug!("[{}] Got client key from client_data JWT x5u", self.addr);
                            self.client_pub_key_b64 = Some(key.to_string());
                        }
                    }
                }
            }
        }

        // Parse skin depuis client_data_jwt (claims = SkinData PMMP). Pas critique
        // si ça échoue — broadcast tombera sur SerializedSkin::default.
        if !pkt.client_data_jwt.is_empty() {
            if let Ok(decoded) = jwt::decode_jwt(&pkt.client_data_jwt) {
                self.build_platform = decoded
                    .claims
                    .get("DeviceOS")
                    .and_then(|v| v.as_i64())
                    .map_or(PlayerListAdd::BUILD_PLATFORM_UNKNOWN, |os| {
                        PlayerListAdd::build_platform(os)
                    });
                if let Some(mut skin) = crate::skins::Skin::from_client_data(&decoded.claims) {
                    // BDS 1.26.70.3 keeps the PlayFab identifier of an Xbox login only: a player whose identity is
                    // self-signed has none in PlayerList (`connexion/liste-des-joueurs` with the bench player
                    // offline).
                    if !authenticated {
                        skin.play_fab_id.clear();
                    }
                    let claims = &decoded.claims;
                    let count = |key: &str| {
                        claims
                            .get(key)
                            .and_then(|v| v.as_array())
                            .map_or(0, |a| a.len())
                    };
                    info!(
                        "[{}] Skin: id={} image={}x{} ({} octets) cape={}x{} ({} octets) \
                         persona={} pieces={} tints={} animations={} geometry={} octets \
                         arm={} color={} playfab={}",
                        self.addr,
                        skin.skin_id,
                        skin.skin_width,
                        skin.skin_height,
                        skin.skin_data.len(),
                        skin.cape_width,
                        skin.cape_height,
                        skin.cape_data.len(),
                        skin.persona,
                        count("PersonaPieces"),
                        count("PieceTintColors"),
                        count("AnimatedImageData"),
                        skin.geometry_data.len(),
                        skin.arm_size,
                        skin.skin_color,
                        skin.play_fab_id,
                    );
                    self.skin = Some(if self.config.disable_custom_skins {
                        skin.without_custom_appearance()
                    } else {
                        skin
                    });
                }
            }
        }

        // Set up encryption
        let Some(ref client_pub_b64) = self.client_pub_key_b64 else {
            warn!("[{}] No client public key found", self.addr);
            return Vec::new();
        };

        // NetherNet : la clé du Login doit être celle qui a signé les empreintes DTLS de l'offre
        // (gophertunnel `publicKeyConn`), sinon c'est un Login rejoué sur une autre connexion.
        if let mc_rs_raknet::PeerTransport::NetherNet { identity_key } = &self.transport {
            let same = match (
                ecdh::parse_client_public_key(identity_key),
                ecdh::parse_client_public_key(client_pub_b64),
            ) {
                (Ok(a), Ok(b)) => a == b,
                _ => false,
            };
            if !same {
                warn!(
                    "[{}] NetherNet : clé du Login différente de celle de l'offre",
                    self.addr
                );
                let disconnect = Disconnect {
                    reason: DisconnectReason::NotAuthenticated,
                    message: None,
                };
                return vec![
                    self.encode_compressed_packet(packet_id::DISCONNECT, &disconnect.encode())
                ];
            }
        }

        let client_pub_key = match ecdh::parse_client_public_key(client_pub_b64) {
            Ok(key) => key,
            Err(e) => {
                warn!(
                    "[{}] Failed to parse client public key: {} (key_b64_len={}, first_chars={})",
                    self.addr,
                    e,
                    client_pub_b64.len(),
                    &client_pub_b64[..client_pub_b64.len().min(40)]
                );
                return Vec::new();
            }
        };

        // Generate salt
        let mut salt = [0u8; 16];
        rand::Rng::fill(&mut rand::thread_rng(), &mut salt);

        // Derive AES key
        let aes_key = self.server_keypair.derive_aes_key(&client_pub_key, &salt);

        // Create handshake JWT
        let server_pub_b64 = self.server_keypair.public_key_base64();
        let salt_b64 = base64::engine::general_purpose::STANDARD.encode(salt);
        let keypair = self.server_keypair.clone();
        let handshake_jwt =
            jwt::create_handshake_jwt(&server_pub_b64, &salt_b64, |data| keypair.sign(data));

        let handshake_pkt = ServerToClientHandshake { jwt: handshake_jwt };
        let response = self.encode_compressed_packet(
            packet_id::SERVER_TO_CLIENT_HANDSHAKE,
            &handshake_pkt.encode(),
        );

        // DON'T enable encryption yet -- the ServerToClientHandshake must be sent unencrypted.
        // Store the key to activate AFTER this packet is sent.
        self.pending_encryption_key = Some(aes_key);

        self.state = ConnectionState::Handshake;
        debug!("[{}] -> Handshake state (encryption pending)", self.addr);

        vec![response]
    }

    pub(super) fn handle_client_to_server_handshake(
        &mut self,
        _reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        info!(
            "[{}] ClientToServerHandshake received ({})",
            self.addr,
            if self.encryption.is_some() {
                "encryption verified"
            } else {
                "NetherNet, no game encryption"
            }
        );

        // Serveur plein : BDS 1.26.66.1 répond au ClientToServerHandshake par un Disconnect `ServerFull`
        // sans message (suite `refus-plein`).
        if !self.holds_slot {
            if !self.config.slots.try_take() {
                info!("[{}] Server full, connection refused", self.addr);
                let disconnect = Disconnect {
                    reason: DisconnectReason::ServerFull,
                    message: Some(String::new()),
                };
                return vec![
                    self.encode_compressed_packet(packet_id::DISCONNECT, &disconnect.encode())
                ];
            }
            self.holds_slot = true;
        }

        // Send PlayStatus(LOGIN_SUCCESS)
        let play_status = PlayStatus {
            status: PlayStatusType::LoginSuccess,
        };
        let response = self.encode_compressed_packet(packet_id::PLAY_STATUS, &play_status.encode());

        self.state = ConnectionState::ResourcePacks;
        debug!("[{}] -> ResourcePacks state", self.addr);

        // Also send ResourcePacksInfo immediately
        let mut responses = vec![response];
        responses.extend(self.send_resource_packs_info());
        responses
    }

    pub(super) fn handle_resource_pack_client_response(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        use mc_rs_proto::packets::login::ResourcePackClientResponse;

        let response = match ResourcePackClientResponse::decode(reader) {
            Ok(response) => response,
            Err(e) => {
                warn!(
                    "[{}] Failed to decode ResourcePackClientResponse: {}",
                    self.addr, e
                );
                return Vec::new();
            }
        };
        debug!("[{}] ResourcePackClientResponse: {:?}", self.addr, response);

        match response {
            // Le client refuse les packs, il se déconnecte.
            ResourcePackClientResponse::Cancel => {
                info!("[{}] Resource packs refused — disconnecting", self.addr);
                Vec::new()
            }
            // Pour chaque pack demandé ("<uuid>_<version>"), envoyer
            // ResourcePackDataInfo. Le client suivra avec
            // ResourcePackChunkRequest pour chaque chunk.
            ResourcePackClientResponse::Downloading(requested_packs) => {
                info!(
                    "[{}] Client requesting {} resource packs",
                    self.addr,
                    requested_packs.len()
                );
                let mut out = Vec::with_capacity(requested_packs.len());
                for id in requested_packs {
                    // Le client envoie "<uuid>_<version>" — on ne matche que
                    // sur l'UUID (préfixe).
                    let uuid_part = id.split('_').next().unwrap_or(&id);
                    if let Some(pack) = self
                        .resource_packs
                        .iter()
                        .find(|p| p.uuid().eq_ignore_ascii_case(uuid_part))
                    {
                        out.push(self.encode_resource_pack_data_info(pack, &id));
                    } else {
                        warn!(
                            "[{}] Client requested unknown resource pack id={}",
                            self.addr, id
                        );
                    }
                }
                out
            }
            ResourcePackClientResponse::DownloadingFinished => {
                info!(
                    "[{}] Downloads finished — sending ResourcePackStack ({} packs)",
                    self.addr,
                    self.resource_packs.len()
                );
                self.send_resource_pack_stack()
            }
            ResourcePackClientResponse::ResourcePackStackFinished => {
                info!("[{}] Resource packs completed", self.addr);
                self.state = ConnectionState::PreSpawn;
                debug!("[{}] -> PreSpawn state", self.addr);
                self.send_pre_spawn_packets()
            }
        }
    }

    /// Handle ResourcePackChunkRequest (C→S, 0x54). Le client demande un
    /// chunk spécifique d'un pack. On répond avec ResourcePackChunkData.
    pub(super) fn handle_resource_pack_chunk_request(
        &mut self,
        reader: &mut ProtoReader,
    ) -> Vec<Vec<u8>> {
        let req = match mc_rs_proto::packets::world::ResourcePackChunkRequest::decode(reader) {
            Ok(r) => r,
            Err(e) => {
                debug!(
                    "[{}] Failed to decode ResourcePackChunkRequest: {:?}",
                    self.addr, e
                );
                return Vec::new();
            }
        };
        debug!(
            "[{}] ResourcePackChunkRequest pack_id={} chunk={}",
            self.addr, req.pack_id, req.chunk_index
        );

        let uuid_part = req.pack_id.split('_').next().unwrap_or(&req.pack_id);
        let Some(pack) = self
            .resource_packs
            .iter()
            .find(|p| p.uuid().eq_ignore_ascii_case(uuid_part))
        else {
            warn!(
                "[{}] Chunk requested for unknown pack id={}",
                self.addr, req.pack_id
            );
            return Vec::new();
        };

        let chunk_size = crate::pack_encoder::CHUNK_SIZE as usize;
        let offset = (req.chunk_index as u64) * (chunk_size as u64);
        let slice = pack.chunk(req.chunk_index, chunk_size);
        // Même identifiant que la requête (gophertunnel `handleResourcePackChunkRequest`).
        let response = mc_rs_proto::packets::world::ResourcePackChunkData {
            pack_id: req.pack_id.clone(),
            chunk_index: req.chunk_index,
            offset,
            data: slice.to_vec(),
        };
        vec![self.encode_compressed_packet(packet_id::RESOURCE_PACK_CHUNK_DATA, &response.encode())]
    }

    // -- Resource pack helpers --

    fn send_resource_packs_info(&self) -> Vec<Vec<u8>> {
        let packs = self.resource_packs.as_ref();
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(128 + 96 * packs.len());
        writer.write_bool(self.config.resource_pack_must_accept); // must_accept depuis server.toml
        writer.write_bool(false); // has_addons
        writer.write_bool(false); // has_scripts
                                  // force_disable_vibrant_visuals : le monde n'est pas conçu pour Vibrant
                                  // Visuals (rendu jugé mauvais en jeu), on impose le rendu classique.
        writer.write_bool(true);
        // worldTemplateId (nil UUID = 2 x i64_le zero)
        writer.write_i64_le(0);
        writer.write_i64_le(0);
        writer.write_string(""); // worldTemplateVersion
                                 // Nombre de packs en VarUInt32 depuis 2168 (u16 LE auparavant ;
                                 // gophertunnel `resource_packs_info.go` `Slice`).
        writer.write_var_u32(packs.len() as u32);

        for pack in packs {
            // PMMP putUUID = 2 x i64_le reversed des bytes UUID. On encode
            // via le format canonique 8 bytes / 8 bytes reverse.
            write_uuid_pmmp(&mut writer, pack.uuid());
            writer.write_string(&pack.version_string());
            writer.write_u64_le(pack.size());
            writer.write_string(""); // encryptionKey
            writer.write_string(""); // subPackName
            writer.write_string(""); // contentId
            writer.write_bool(false); // hasScripts
            writer.write_bool(false); // isAddonPack
            writer.write_bool(false); // isRtxCapable
            writer.write_string(""); // cdnUrl
        }

        vec![self.encode_compressed_packet(packet_id::RESOURCE_PACKS_INFO, writer.as_bytes())]
    }

    fn send_resource_pack_stack(&self) -> Vec<Vec<u8>> {
        let packs = self.resource_packs.as_ref();
        let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(64 + 48 * packs.len());
        writer.write_bool(self.config.resource_pack_must_accept); // must_accept depuis server.toml
        writer.write_var_u32(packs.len() as u32);
        for pack in packs {
            // PMMP ResourcePackStackEntry : pack_id en STRING ici (pas UUID
            // binaire), version en STRING, subPackName en STRING.
            writer.write_string(pack.uuid());
            writer.write_string(&pack.version_string());
            writer.write_string(""); // subPackName
        }
        writer.write_string(mc_rs_proto::BASE_GAME_VERSION); // baseGameVersion, `*` comme BDS
        writer.write_u32_le(0); // experiments count
        writer.write_bool(false); // hasPreviouslyUsedExperiments
        writer.write_u8(0); // editorPackTypes : champ de bits depuis 2259 (booléen avant), 0 = aucun

        vec![self.encode_compressed_packet(packet_id::RESOURCE_PACK_STACK, writer.as_bytes())]
    }

    /// `requested_id` est l'identifiant exact envoyé par le client (en général
    /// `<uuid>_<version>`) : depuis la 1.26.30, le client ne rattache la
    /// réponse à sa demande que si l'identifiant est identique, sinon il
    /// télécharge le pack puis échoue à le charger (« Rabbit »).
    /// Réf : gophertunnel b6c1273 « Align resource pack data IDs with client
    /// requests ».
    fn encode_resource_pack_data_info(
        &self,
        pack: &crate::resource_pack::ResourcePack,
        requested_id: &str,
    ) -> Vec<u8> {
        let chunk_size = crate::pack_encoder::CHUNK_SIZE as u32;
        let total = pack.size();
        let chunk_count = crate::pack_encoder::num_chunks(total) as u32;
        let info = mc_rs_proto::packets::world::ResourcePackDataInfo {
            pack_id: requested_id.to_string(),
            max_chunk_size: chunk_size,
            chunk_count,
            compressed_pack_size: total,
            sha256: pack.sha256, // RAW 32 bytes (cf. PMMP hash_file ..., true).
            is_premium: false,
            // Enum `ResourcePackType` du protocole : 1 addon, 2 cache, 3 protégé,
            // 4 comportements, 5 persona, 6 ressources, 7 skins, 8 modèle de monde
            // (gophertunnel `ResourcePackTypeResources`). 0 n'existe pas : le client
            // télécharge alors le pack mais échoue à le charger (« Rabbit »).
            pack_type: RESOURCE_PACK_TYPE_RESOURCES,
        };
        self.encode_compressed_packet(packet_id::RESOURCE_PACK_DATA_INFO, &info.encode())
    }
}

/// Type « ressources » de l'enum `ResourcePackType` du protocole Bedrock.
const RESOURCE_PACK_TYPE_RESOURCES: u8 = 6;

/// UUID d'un joueur authentifié par Xbox Live : MD5 de `pocket-auth-1-xuid:<xuid>`,
/// bits de version 3 et de variante RFC 4122. Réf : PMMP
/// `LoginPacketHandler::calculateUuidFromXuid` ; même valeur que BDS 1.26.52.3
/// dans PlayerList (`dev-docs/34-BDS-RETRO-INGENIERIE.md`).
fn uuid_from_xuid(xuid: &str) -> uuid::Uuid {
    use md5::{Digest, Md5};
    let digest = Md5::digest(format!("pocket-auth-1-xuid:{xuid}").as_bytes());
    uuid::Builder::from_md5_bytes(digest.into()).into_uuid()
}

/// PMMP `CommonTypes::putUUID` : 2 longs little-endian, bytes 7..0 puis 15..8.
/// Pour un UUID canonique "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx", on extrait
/// les 16 bytes raw puis on les reverse par moitié.
fn write_uuid_pmmp(writer: &mut mc_rs_proto::io::ProtoWriter, uuid_str: &str) {
    let bytes = uuid::Uuid::parse_str(uuid_str)
        .map(|u| *u.as_bytes())
        .unwrap_or([0u8; 16]);
    let mut p1 = [0u8; 8];
    let mut p2 = [0u8; 8];
    p1.copy_from_slice(&bytes[0..8]);
    p2.copy_from_slice(&bytes[8..16]);
    p1.reverse();
    p2.reverse();
    writer.write_raw(&p1);
    writer.write_raw(&p2);
}

/// Login d'un joueur authentifié par Xbox : type d'authentification 0 et jeton OpenID valide.
fn verify_online_login(
    auth: &std::sync::Arc<crate::xbox_auth::XboxAuth>,
    pkt: &Login,
) -> Result<(), String> {
    let info: serde_json::Value =
        serde_json::from_str(&pkt.chain_data).map_err(|e| format!("invalid auth info: {e}"))?;
    if info["AuthenticationType"].as_i64() != Some(0) {
        return Err("player is not logged into Xbox Live".into());
    }
    let token = info["Token"].as_str().ok_or("missing OpenID token")?;
    auth.verify(token, &pkt.client_data_jwt).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xuid_uuid_matches_bds() {
        // Valeur envoyée par BDS 1.26.52.3 dans PlayerList pour ce XUID.
        assert_eq!(
            uuid_from_xuid("2535438744446831").to_string(),
            "24c8f976-b2aa-3e43-ba79-44b5751886fe"
        );
    }
}
