//! Mécaniques du joueur : santé et dégâts, effets, usage des objets, états (sprint, nage, vol
//! plané, sommeil). Port de PMMP `Living`, `Human` et `Player`.
//!
//! L'état vit dans [`PlayerState`] (un champ de `Connection`) ; la logique qui touche la connexion
//! est dans `connection/health.rs` et `connection/item_use.rs`. Ce que le joueur demande au reste
//! du serveur (paquets pour les autres joueurs, objets lâchés, projectiles…) passe par
//! [`Outbox`], vidée à chaque tick serveur par [`world::flush`].

pub mod blocks;
pub mod damage;
pub mod items;
pub mod presence;
pub mod world;

use std::collections::HashMap;

use mc_rs_proto::packets::player::ItemStack;

use crate::effects::EffectManager;
use damage::DamageSource;

/// Réserve d'air d'un joueur en ticks (PMMP `Living::DEFAULT_BREATH_TICKS`).
pub const MAX_AIR_TICKS: i32 = 300;
/// Hauteur des yeux (PMMP `Human::getInitialSizeInfo`) : `Connection::position` est celle des yeux.
pub const EYE_HEIGHT: f32 = 1.62;
/// Ticks avant de retirer un joueur mort de la vue des autres (PMMP `Living::$maxDeadTicks`).
pub const MAX_DEAD_TICKS: i32 = 25;
/// Gel maximal dans la neige poudreuse (Allay `EntityLivingComponent::MAX_FREEZE_TICKS`).
pub const MAX_FREEZE_TICKS: i32 = 140;

/// Ce qu'un joueur demande au monde, traité par [`world::flush`] qui a accès aux autres joueurs
/// et aux gestionnaires d'entités.
#[derive(Debug, Clone)]
pub enum WorldRequest {
    /// `World::dropItem` : objet lâché avec une petite dispersion.
    DropItem {
        stack: ItemStack,
        position: [f32; 3],
    },
    /// `Player::dropItem` : objet lancé vers le regard.
    ThrowItem {
        stack: ItemStack,
        position: [f32; 3],
        direction: [f32; 3],
        /// Identifiant unique du joueur qui jette l'objet.
        owner: i64,
    },
    /// `World::dropExperience`.
    DropXp {
        position: [f32; 3],
        amount: u32,
    },
    /// Message à tous les joueurs (`Server::broadcastMessage`), payload de TextPacket.
    BroadcastText(Vec<u8>),
    EffectReaction(crate::effect_reactions::Reaction),
    /// Dégâts infligés à une autre entité (épines, joueur ou mob).
    DamageEntity {
        runtime_id: u64,
        source: Box<DamageSource>,
    },
    /// Recul d'une autre entité, poussée à l'opposé de `from` (attaquant repoussé par un bouclier).
    KnockBack {
        runtime_id: u64,
        from: [f32; 3],
        force: f32,
        vertical_limit: f32,
    },
}

/// Paquets et demandes produits par le joueur pendant un tick.
#[derive(Debug, Default)]
pub struct Outbox {
    /// Paquets pour le joueur lui-même.
    pub to_self: Vec<(u32, Vec<u8>)>,
    /// Paquets pour les joueurs qui le voient (même dimension), lui exclu.
    pub to_viewers: Vec<(u32, Vec<u8>)>,
    pub requests: Vec<WorldRequest>,
}

impl Outbox {
    /// Paquet pour le joueur et ceux qui le voient (PMMP `broadcastSound`, `broadcastAnimation`
    /// avec le joueur parmi les destinataires).
    pub fn to_all(&mut self, id: u32, payload: Vec<u8>) {
        self.to_viewers.push((id, payload.clone()));
        self.to_self.push((id, payload));
    }

    pub fn is_empty(&self) -> bool {
        self.to_self.is_empty() && self.to_viewers.is_empty() && self.requests.is_empty()
    }
}

/// État de jeu d'un joueur.
#[derive(Debug)]
pub struct PlayerState {
    /// Santé exacte (`Entity::$health`), envoyée telle quelle au client comme chez BDS.
    pub health: f32,
    /// Ticks depuis la mort (`Living::$deadTicks`).
    pub dead_ticks: i32,
    pub effects: EffectManager,
    /// Dernier coup encaissé (`Entity::$lastDamageCause`) : refroidissement et message de mort.
    pub last_damage: Option<DamageSource>,
    /// Refroidissement entre deux coups (`Living::$attackTime`).
    pub attack_time: i32,
    /// Invulnérabilité (`Entity::$noDamageTicks`), 60 après la réapparition.
    pub no_damage_ticks: i32,
    /// Ticks de feu restants (`Entity::$fireTicks`).
    pub fire_ticks: i32,
    /// Distance de chute (`Entity::$fallDistance`).
    pub fall_distance: f32,
    /// Chute de plus de 2 blocs depuis le dernier tick des mobs : les perroquets descendent de ses épaules.
    pub shoulder_drop: bool,
    /// Réserve d'air en ticks et état « respire » (`Living::$breathTicks`, `$breathing`).
    pub air_ticks: i32,
    pub breathing: bool,
    /// Ticks de gel dans la neige poudreuse (Allay `freezeTicks`, 140 = gelé).
    pub freeze_ticks: i32,
    /// Ticks restants de l'attaque tournoyante d'un trident à Impulsion (drapeau SPIN_ATTACK).
    pub spin_attack_ticks: u32,
    /// Compteur de ticks de jeu, horloge de l'usage des objets.
    pub game_tick: u64,
    /// Début de l'usage de l'objet tenu (`Player::$startAction`), `None` si aucun.
    pub using_item_since: Option<u64>,
    /// Emplacement et objet tenus au début de l'usage : l'usage s'arrête s'ils changent.
    pub using_item_stack: Option<(u8, ItemStack)>,
    /// Fin des temps de recharge par catégorie (`Player::$usedItemsCooldown`).
    pub item_cooldowns: HashMap<String, u64>,
    /// Vol (abilities) : pas de dégâts de chute, pas de coup critique.
    pub flying: bool,
    pub gliding: bool,
    /// Ticks de vol plané, pour l'usure des élytres (dragonfly `Player::glideTicks`).
    pub glide_ticks: u32,
    /// Bouclier levé (`EntityMetadataFlags::BLOCKING`).
    pub blocking: bool,
    /// Lit occupé (`Player::$sleeping`).
    pub sleeping: Option<[i32; 3]>,
    /// Ticks de jeu depuis le dernier repos (`TimeSinceRest` chez BDS).
    pub time_since_rest: u32,
    /// Compte à rebours du sommeil à poser dans le monde (PMMP `World::setSleepTicks`), pris par `sleep::SleepClock`.
    pub sleep_ticks_request: Option<u32>,
    /// Lieu et dimension de la dernière mort (métadonnées `PLAYER_DEATH_POSITION`).
    pub death_position: Option<([i32; 3], i32)>,
    /// Destination d'une téléportation que le client n'a pas encore confirmée.
    pub teleport_pending: Option<[f32; 3]>,
    /// Derniers drapeaux d'entrée de PlayerAuthInput (`lastPlayerAuthInputFlags`).
    pub last_input_flags: Option<u128>,
    /// Contact avec la neige poudreuse pendant ce tick (Allay `inPowderSnow`).
    pub in_powder_snow: bool,
    /// Les autres joueurs ont retiré ce joueur mort de leur vue (`despawnFromAll`).
    pub despawned_for_viewers: bool,
    /// Les métadonnées ont changé : renvoyer SetActorData au prochain tick.
    pub metadata_dirty: bool,
    /// Une hauteur de boîte autre que la hauteur debout est partie (accroupi, attaque tournoyante) : la clé 54
    /// reste ensuite dans les métadonnées, à 1,8 debout.
    pub box_height_sent: bool,
    /// L'objet en main a changé : renvoyer MobEquipment aux autres joueurs.
    pub held_item_dirty: bool,
    /// Armure montrée aux autres joueurs par le dernier MobArmourEquipment ; `None` avant le premier tick en jeu.
    pub shown_armor: Option<[ItemStack; 4]>,
    /// Identifiants des pièces portées au dernier tick (armure, puis main secondaire), pour le son
    /// de pose ; `None` avant le premier tick en jeu (l'équipement chargé à la connexion ne sonne pas).
    pub worn_armor: Option<[i32; 5]>,
    /// Projectiles lancés pendant ce tick, pris par le gestionnaire de projectiles.
    pub launched: Vec<crate::projectile::Projectile>,
    /// Fusées d'artifice lancées pendant ce tick, prises par le gestionnaire de projectiles.
    pub fireworks: Vec<crate::projectile::firework::Firework>,
    /// Pris dans un raid en cours (`crate::raid::raids`), lu par la statistique `PlayerDied`.
    pub in_raid: bool,
    /// Yeux de l'Ender lancés pendant ce tick, pris par le gestionnaire de projectiles.
    pub ender_eyes: Vec<crate::projectile::eye_of_ender::EnderEye>,
    /// Cristaux de l'End à poser sur ces blocs pendant ce tick, pris par la boucle principale (qui vérifie la place).
    pub crystal_placements: Vec<[i32; 3]>,
    /// Cartes portées : identifiant de la carte et nombre de ticks depuis que le joueur la porte (`map`).
    pub map_views: HashMap<i64, u32>,
    /// Hameçon lancé par le joueur (identifiant d'entité), tant qu'il existe (Allay `fishingHook`).
    pub fishing_hook: Option<i64>,
    /// Hameçon lancé pendant ce tick, pris par le gestionnaire de projectiles.
    pub cast_hook: Option<crate::projectile::fishing::FishingHook>,
    /// Canne utilisée avec un hameçon lancé : le gestionnaire le ramène au tick suivant.
    pub reel_request: bool,
    /// Mouvement imposé au joueur pendant ce tick de jeu (recul), pour cumuler le recul de Frappe.
    pub tick_motion: Option<(u64, [f32; 3])>,
    pub out: Outbox,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            health: 20.0,
            dead_ticks: 0,
            effects: EffectManager::new(),
            last_damage: None,
            attack_time: 0,
            no_damage_ticks: 0,
            fire_ticks: 0,
            fall_distance: 0.0,
            shoulder_drop: false,
            air_ticks: MAX_AIR_TICKS,
            breathing: true,
            freeze_ticks: 0,
            spin_attack_ticks: 0,
            game_tick: 0,
            using_item_since: None,
            using_item_stack: None,
            item_cooldowns: HashMap::new(),
            flying: false,
            gliding: false,
            glide_ticks: 0,
            blocking: false,
            sleeping: None,
            time_since_rest: 0,
            sleep_ticks_request: None,
            death_position: None,
            teleport_pending: None,
            last_input_flags: None,
            in_powder_snow: false,
            launched: Vec::new(),
            fireworks: Vec::new(),
            in_raid: false,
            ender_eyes: Vec::new(),
            crystal_placements: Vec::new(),
            map_views: HashMap::new(),
            fishing_hook: None,
            cast_hook: None,
            reel_request: false,
            tick_motion: None,
            despawned_for_viewers: false,
            metadata_dirty: false,
            box_height_sent: false,
            held_item_dirty: false,
            shown_armor: None,
            worn_armor: None,
            out: Outbox::default(),
        }
    }
}

impl PlayerState {
    pub fn is_on_fire(&self) -> bool {
        self.fire_ticks > 0
    }

    pub fn is_using_item(&self) -> bool {
        self.using_item_since.is_some()
    }

    /// `Player::getItemUseDuration` : ticks depuis le début de l'usage, -1 sans usage.
    pub fn item_use_duration(&self) -> i64 {
        self.using_item_since
            .map_or(-1, |start| (self.game_tick - start) as i64)
    }

    /// `Player::setUsingItem`.
    pub fn set_using_item(&mut self, using: bool) {
        let new = using.then_some(self.game_tick);
        if new.is_some() != self.using_item_since.is_some() {
            self.metadata_dirty = true;
        }
        self.using_item_since = new;
    }

    /// `Player::hasItemCooldown` pour une catégorie.
    pub fn has_cooldown(&self, category: &str) -> bool {
        self.item_cooldowns
            .get(category)
            .is_some_and(|&until| until > self.game_tick)
    }
}
