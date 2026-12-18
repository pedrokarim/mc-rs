//! Coffre-fort (`vault`) des chambres d'épreuve : une clé l'ouvre une fois par joueur, et il éjecte alors un butin
//! tiré dans sa table. Comportement relevé sur BDS 1.26.70.3 (suite `chambres-epreuve`), dans l'ordre de Java
//! (`VaultBlockEntity`, `VaultState`) quand la mesure le confirme :
//!
//! - l'état (`vault_state`) avance à l'échéance `state_updating_resumes_at` : toutes les 20 ticks en « inactive » et
//!   « active », 14 ticks après la clé (« unlocking »), puis un objet toutes les 20 ticks (« ejecting ») ;
//! - BDS envoie l'événement d'un changement (activation 9811, désactivation 9812, éjection 9813) un tick avant le
//!   changement : bloc, tuile, son et objet partent au tick suivant ;
//! - un joueur est relié quand ses yeux sont à 4 blocs au plus du centre du coffre (`activation_range`), et le reste
//!   jusqu'à 4,5 (`deactivation_range`) ; un joueur déjà récompensé ne l'est jamais ;
//! - l'objet montré change toutes les 20 ticks de jeu tant que le coffre est actif, tiré dans la table du butin.
//!
//! BDS sauvegarde `config` et `data` dans la tuile ; les joueurs reliés et l'objet montré ne vivent qu'en mémoire
//! ([`Shared`]) et partent dans la tuile réseau, faite des seuls `connected_particle_range`, `connected_players` et
//! `display_item`.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;
use rand::Rng;

use super::behavior::{Behavior, InteractContext};
use super::state;
use super::world::{BlockWorld, EntityRequest, TickPlayer};
use crate::block_entities::{BlockEntity, BlockEntityKind};

const STATE: &str = "vault_state";

/// Délai entre deux mises à jour de l'état (Java `UPDATE_CONNECTED_PLAYERS_TICK_RATE`), entre deux objets éjectés,
/// et période de l'objet montré (`DISPLAY_CYCLE_TICK_RATE`).
const PERIOD: u64 = 20;
/// Délai entre la clé et l'ouverture (Java `UNLOCKING_DELAY_TICKS`, 14 ticks chez BDS).
const UNLOCK_DELAY: u64 = 14;

/// Événements de niveau du coffre-fort (gophertunnel `LevelEventAnimationVault*`), donnée 0 chez BDS, coffre
/// sinistre compris.
const EVENT_ACTIVATE: i32 = 9811;
const EVENT_DEACTIVATE: i32 = 9812;
const EVENT_EJECT: i32 = 9813;

/// État du bloc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultState {
    Inactive,
    Active,
    Unlocking,
    Ejecting,
}

impl VaultState {
    fn of(id: u32) -> Option<Self> {
        Some(match state::get_str(id, STATE)? {
            "inactive" => Self::Inactive,
            "active" => Self::Active,
            "unlocking" => Self::Unlocking,
            "ejecting" => Self::Ejecting,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Unlocking => "unlocking",
            Self::Ejecting => "ejecting",
        }
    }
}

pub fn is_vault(id: u32) -> bool {
    state::short_name(id) == "vault"
}

/// Ce que BDS garde en mémoire sans le sauvegarder (Java `VaultSharedData`, et le compte de l'éjection).
#[derive(Debug, Clone)]
pub struct Shared {
    /// Joueurs reliés, par identifiant d'exécution.
    pub connected: Vec<u64>,
    pub display: ItemStack,
    /// Objets de l'éjection en cours, pour la hauteur du son (`ejectionProgress`).
    total_ejections: usize,
    /// Tuile changée hors de la mise à jour du coffre (clé) : renvoyée aux drapeaux 2 à partir de ce tick.
    resend_at: Option<u64>,
    /// Changement décidé, appliqué au tick donné : BDS en envoie l'événement un tick avant.
    pending: Option<(u64, VaultState)>,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            connected: Vec::new(),
            display: ItemStack::AIR,
            total_ejections: 0,
            resend_at: None,
            pending: None,
        }
    }
}

/// Réglages du coffre (`config` de la tuile).
struct Config {
    activation_range: f32,
    deactivation_range: f32,
    /// Clé attendue : nom, nombre, valeur de `Damage`.
    key: Option<(String, u16, i16)>,
    loot_table: String,
    display_table: String,
}

/// `config` d'un coffre posé par commande ou par un joueur, comme BDS 1.26.70.3 le sauvegarde (coffre normal ou
/// sinistre).
fn default_config() -> NbtCompound {
    let mut key = NbtCompound::new();
    key.insert("Count".into(), NbtTag::Byte(1));
    key.insert("Damage".into(), NbtTag::Short(0));
    key.insert("Name".into(), NbtTag::String("minecraft:trial_key".into()));
    key.insert("WasPickedUp".into(), NbtTag::Byte(0));
    let mut c = NbtCompound::new();
    c.insert("activation_range".into(), NbtTag::Float(4.0));
    c.insert("deactivation_range".into(), NbtTag::Float(4.5));
    c.insert("key_item".into(), NbtTag::Compound(key));
    c.insert(
        "loot_table".into(),
        NbtTag::String("loot_tables/chests/trial_chambers/reward.json".into()),
    );
    c.insert(
        "override_loot_table_to_display".into(),
        NbtTag::String(String::new()),
    );
    c
}

fn default_data() -> NbtCompound {
    let mut c = NbtCompound::new();
    c.insert("items_to_eject".into(), NbtTag::List(Vec::new()));
    c.insert("rewarded_players".into(), NbtTag::List(Vec::new()));
    c.insert("state_updating_resumes_at".into(), NbtTag::Long(0));
    c
}

/// Tuile neuve d'un coffre-fort (`BlockEntityVersion` 0, `config` et `data` de BDS).
pub fn new_tile(pos: [i32; 3]) -> BlockEntity {
    let mut be = BlockEntity::new(BlockEntityKind::Vault, pos);
    be.extra_nbt
        .insert("BlockEntityVersion".into(), NbtTag::Int(0));
    be.extra_nbt
        .insert("config".into(), NbtTag::Compound(default_config()));
    be.extra_nbt
        .insert("data".into(), NbtTag::Compound(default_data()));
    be
}

fn compound<'a>(be: &'a BlockEntity, key: &str) -> Option<&'a NbtCompound> {
    match be.extra_nbt.get(key)? {
        NbtTag::Compound(c) => Some(c),
        _ => None,
    }
}

fn data_mut(be: &mut BlockEntity) -> &mut NbtCompound {
    if !matches!(be.extra_nbt.get("data"), Some(NbtTag::Compound(_))) {
        be.extra_nbt
            .insert("data".into(), NbtTag::Compound(default_data()));
    }
    match be.extra_nbt.get_mut("data") {
        Some(NbtTag::Compound(c)) => c,
        _ => unreachable!(),
    }
}

fn config(be: &BlockEntity) -> Config {
    let defaults = default_config();
    let c = compound(be, "config").unwrap_or(&defaults);
    let float = |k: &str, d: f32| match c.get(k) {
        Some(NbtTag::Float(v)) => *v,
        _ => d,
    };
    let string = |k: &str| match c.get(k) {
        Some(NbtTag::String(s)) => s.clone(),
        _ => String::new(),
    };
    let key = match c.get("key_item") {
        Some(NbtTag::Compound(k)) => match k.get("Name") {
            Some(NbtTag::String(name)) if !name.is_empty() => {
                let count = match k.get("Count") {
                    Some(NbtTag::Byte(n)) => (*n).max(1) as u16,
                    _ => 1,
                };
                let damage = match k.get("Damage") {
                    Some(NbtTag::Short(d)) => *d,
                    _ => 0,
                };
                Some((name.clone(), count, damage))
            }
            _ => None,
        },
        _ => None,
    };
    let loot_table = string("loot_table");
    let display = string("override_loot_table_to_display");
    Config {
        activation_range: float("activation_range", 4.0),
        deactivation_range: float("deactivation_range", 4.5),
        key,
        display_table: if display.is_empty() {
            loot_table.clone()
        } else {
            display
        },
        loot_table,
    }
}

fn long(c: &NbtCompound, key: &str) -> i64 {
    match c.get(key) {
        Some(NbtTag::Long(v)) => *v,
        _ => 0,
    }
}

fn rewarded(be: &BlockEntity) -> Vec<i64> {
    match compound(be, "data").and_then(|d| d.get("rewarded_players")) {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                NbtTag::Long(v) => Some(*v),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn items_to_eject(be: &BlockEntity) -> Vec<ItemStack> {
    match compound(be, "data").and_then(|d| d.get("items_to_eject")) {
        Some(NbtTag::List(list)) => list
            .iter()
            .filter_map(|t| match t {
                NbtTag::Compound(c) => crate::entity_storage::nbt::read_item(c),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn set_items_to_eject(be: &mut BlockEntity, items: &[ItemStack]) {
    let list = items
        .iter()
        .filter_map(crate::entity_storage::nbt::item)
        .map(NbtTag::Compound)
        .collect();
    data_mut(be).insert("items_to_eject".into(), NbtTag::List(list));
}

fn set_resumes_at(be: &mut BlockEntity, tick: u64) {
    data_mut(be).insert(
        "state_updating_resumes_at".into(),
        NbtTag::Long(tick as i64),
    );
}

/// Échéance de la prochaine mise à jour. Une échéance lointaine vient d'une autre horloge (monde de BDS, ou
/// serveur relancé) : elle est ramenée à une période.
fn resumes_at(be: &BlockEntity, now: u64) -> u64 {
    let at = compound(be, "data")
        .map(|d| long(d, "state_updating_resumes_at"))
        .unwrap_or(0)
        .max(0) as u64;
    at.min(now + PERIOD)
}

/// Tuile réseau du coffre, telle que l'envoie BDS 1.26.70.3.
pub fn network_compound(be: &BlockEntity) -> NbtCompound {
    let shared = be.vault.as_deref().cloned().unwrap_or_default();
    let mut c = NbtCompound::new();
    c.insert(
        "connected_particle_range".into(),
        NbtTag::Float(config(be).deactivation_range),
    );
    c.insert(
        "connected_players".into(),
        NbtTag::List(
            shared
                .connected
                .iter()
                .map(|&id| NbtTag::Long(id as i64))
                .collect(),
        ),
    );
    let display = crate::entity_storage::nbt::item(&shared.display).unwrap_or_else(|| {
        let mut empty = NbtCompound::new();
        empty.insert("Count".into(), NbtTag::Byte(0));
        empty.insert("Damage".into(), NbtTag::Short(0));
        empty.insert("Name".into(), NbtTag::String(String::new()));
        empty.insert("WasPickedUp".into(), NbtTag::Byte(0));
        empty
    });
    c.insert("display_item".into(), NbtTag::Compound(display));
    c
}

/// Tuile du coffre de `pos`, créée si le bloc en est un et qu'elle manque.
fn tile<'a>(w: &'a mut BlockWorld, pos: [i32; 3]) -> Option<&'a mut BlockEntity> {
    if !is_vault(w.get(pos)) {
        return None;
    }
    if !w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Vault)
    {
        w.set_block_entity(new_tile(pos));
    }
    let be = w.block_entity_mut(pos)?;
    if be.vault.is_none() {
        be.vault = Some(Box::default());
    }
    Some(be)
}

/// Coffre posé ou retiré : tuile neuve pour un coffre, retirée quand le coffre part (`updater::state_changes`).
pub fn on_state_change(w: &mut BlockWorld, pos: [i32; 3], old: u32) {
    let id = w.get(pos);
    if is_vault(id) {
        tile(w, pos);
    } else if is_vault(old)
        && w.block_entity(pos)
            .is_some_and(|be| be.kind == BlockEntityKind::Vault)
    {
        w.remove_block_entity(pos);
    }
}

/// Joueurs à portée de `range` blocs du centre du coffre (yeux), hors spectateurs et joueurs récompensés.
fn players_in_range(
    players: &[TickPlayer],
    pos: [i32; 3],
    range: f32,
    rewarded: &[i64],
) -> Vec<u64> {
    let center = super::world::center(pos);
    players
        .iter()
        .filter(|p| !p.spectator && !rewarded.contains(&p.unique_id))
        .filter(|p| {
            let d: f32 = (0..3).map(|i| (p.eyes[i] - center[i]).powi(2)).sum();
            d <= range * range
        })
        .map(|p| p.runtime_id)
        .collect()
}

/// Objet tiré au hasard dans la table montrée (Java `getRandomDisplayItemFromLootTable`), ou l'air.
fn random_display(table: &str, rng: &mut impl Rng) -> ItemStack {
    let items = roll(table, rng);
    if items.is_empty() {
        return ItemStack::AIR;
    }
    items[rng.gen_range(0..items.len())].clone()
}

fn roll(table: &str, rng: &mut impl Rng) -> Vec<ItemStack> {
    let ctx = crate::loot_table::LootContext {
        killed_by_player: true,
        ..Default::default()
    };
    crate::loot_table::roll_items(&crate::loot_table::container_table_path(table), &ctx, rng)
}

/// Coffres des chunks actifs, un tick de jeu.
pub fn tick(cache: &mut crate::world::chunk_cache::ChunkCache, chunks: &[(i32, i32)]) {
    for pos in cache.block_entity_positions(chunks, &[BlockEntityKind::Vault]) {
        let mut w = BlockWorld::new(cache);
        tick_one(&mut w, pos);
    }
}

fn tick_one(w: &mut BlockWorld, pos: [i32; 3]) {
    let id = w.get(pos);
    let Some(current) = VaultState::of(id) else {
        w.remove_block_entity(pos);
        return;
    };
    let now = w.now_tick();
    let players = w.cache.block_updates.players.clone();
    let mut rng = rand::thread_rng();
    let (cfg, pending, due, mut resend) = {
        let Some(be) = tile(w, pos) else {
            return;
        };
        let cfg = config(be);
        let resumes = resumes_at(be, now);
        let shared = be.vault.as_deref_mut().expect("tuile du coffre");
        // Tuile changée par la clé au tick précédent : renvoyée aux drapeaux 2.
        let mut resend = shared.resend_at.is_some_and(|at| now >= at);
        if resend {
            shared.resend_at = None;
        }
        // Objet montré, toutes les 20 ticks de jeu tant que le coffre est actif.
        if current == VaultState::Active && now.is_multiple_of(PERIOD) {
            shared.display = random_display(&cfg.display_table, &mut rng);
            resend = true;
        }
        let pending = shared.pending.filter(|&(at, _)| now >= at);
        if pending.is_some() {
            shared.pending = None;
        }
        let due = pending.is_none() && shared.pending.is_none() && resumes <= now + 1;
        (cfg, pending, due, resend)
    };
    if let Some((_, next)) = pending {
        resend |= apply(w, pos, id, current, next, &players, &cfg, &mut rng);
    } else if due {
        decide(w, pos, current, &players, &cfg);
    }
    // Java `VaultBlockEntity.Server.tick` : tuile changée, bloc renvoyé aux drapeaux 2 avec elle.
    if resend {
        w.resend_network(pos);
        w.send_block_entity(pos);
    }
}

/// Mise à jour due au tick suivant : état visé et événement, envoyé dès maintenant comme chez BDS.
fn decide(
    w: &mut BlockWorld,
    pos: [i32; 3],
    current: VaultState,
    players: &[TickPlayer],
    cfg: &Config,
) {
    let now = w.now_tick();
    let Some(be) = w.block_entity_mut(pos) else {
        return;
    };
    let rewarded = rewarded(be);
    let items = items_to_eject(be);
    let next = match current {
        VaultState::Inactive => {
            if players_in_range(players, pos, cfg.activation_range, &rewarded).is_empty() {
                VaultState::Inactive
            } else {
                VaultState::Active
            }
        }
        VaultState::Active => {
            if players_in_range(players, pos, cfg.deactivation_range, &rewarded).is_empty() {
                VaultState::Inactive
            } else {
                VaultState::Active
            }
        }
        VaultState::Unlocking => VaultState::Ejecting,
        VaultState::Ejecting if !items.is_empty() => VaultState::Ejecting,
        VaultState::Ejecting => {
            if players_in_range(players, pos, cfg.deactivation_range, &rewarded).is_empty() {
                VaultState::Inactive
            } else {
                VaultState::Active
            }
        }
    };
    if let Some(shared) = be.vault.as_deref_mut() {
        shared.pending = Some((now + 1, next));
    }
    let event = match (current, next) {
        (VaultState::Inactive | VaultState::Ejecting, VaultState::Active) => Some(EVENT_ACTIVATE),
        (VaultState::Active | VaultState::Ejecting, VaultState::Inactive) => Some(EVENT_DEACTIVATE),
        (VaultState::Ejecting, VaultState::Ejecting) => Some(EVENT_EJECT),
        _ => None,
    };
    if let Some(event) = event {
        let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
        w.level_event(event, corner, 0);
    }
}

/// Changement décidé au tick précédent (Java `VaultState.tickAndGetNext` et `onTransition`). Rend vrai si les
/// joueurs reliés ou l'objet montré ont changé.
#[allow(clippy::too_many_arguments)]
fn apply(
    w: &mut BlockWorld,
    pos: [i32; 3],
    id: u32,
    current: VaultState,
    next: VaultState,
    players: &[TickPlayer],
    cfg: &Config,
    rng: &mut impl Rng,
) -> bool {
    let now = w.now_tick();
    let corner = [pos[0] as f32, pos[1] as f32, pos[2] as f32];
    let Some(be) = w.block_entity_mut(pos) else {
        return false;
    };
    let rewarded = rewarded(be);
    let mut items = items_to_eject(be);
    let shared = be.vault.as_deref_mut().expect("tuile du coffre");
    let old_connected = shared.connected.clone();
    let old_display = shared.display.clone();
    let mut ejected = None;
    match next {
        VaultState::Inactive => {
            shared.connected.clear();
            shared.display = ItemStack::AIR;
        }
        VaultState::Active => {
            let range = if current == VaultState::Inactive {
                cfg.activation_range
            } else {
                cfg.deactivation_range
            };
            shared.connected = players_in_range(players, pos, range, &rewarded);
            if shared.display.is_air() {
                shared.display = random_display(&cfg.display_table, rng);
            }
        }
        VaultState::Unlocking => {}
        VaultState::Ejecting if current == VaultState::Unlocking => {}
        VaultState::Ejecting => {
            // Java `ejectionProgress` : 0 pour le premier objet, 1 pour le dernier.
            let total = shared.total_ejections.max(items.len());
            let progress = if total <= 1 {
                1.0
            } else {
                1.0 - (items.len() as f32 - 1.0) / (total as f32 - 1.0)
            };
            if !items.is_empty() {
                let item = items.remove(0);
                shared.display = items.first().cloned().unwrap_or(ItemStack::AIR);
                ejected = Some((item, progress));
            }
        }
    }
    let shared_changed = shared.connected != old_connected || shared.display != old_display;
    if next != VaultState::Ejecting {
        shared.total_ejections = 0;
    }
    if ejected.is_some() {
        set_items_to_eject(be, &items);
    }
    set_resumes_at(be, now + PERIOD);
    if next != current {
        let new_id = state::with_str(id, STATE, next.name()).unwrap_or(id);
        w.set(pos, new_id);
        w.send_block_entity(pos);
    }
    match (current, next) {
        (VaultState::Unlocking, VaultState::Ejecting) => {
            w.world_sound("vault.open_shutter", corner)
        }
        (VaultState::Ejecting, VaultState::Inactive | VaultState::Active) => {
            w.world_sound("vault.close_shutter", corner)
        }
        _ => {}
    }
    if let Some((item, progress)) = ejected {
        eject(w, pos, item, progress, rng);
    }
    shared_changed
}

/// Objet éjecté au-dessus du coffre (Java `DefaultDispenseItemBehavior.spawnItem` vers le haut, vitesse 2), relevé
/// sur BDS à 1,2 bloc au-dessus du bas du coffre, centré : le son part de là, l'objet a ses pieds 0,125 plus bas
/// (Java retire 0,125 vers le haut, et la position réseau d'un objet est 0,125 au-dessus de ses pieds).
fn eject(w: &mut BlockWorld, pos: [i32; 3], item: ItemStack, progress: f32, rng: &mut impl Rng) {
    let position = [
        pos[0] as f32 + 0.5,
        pos[1] as f32 + 1.2,
        pos[2] as f32 + 0.5,
    ];
    let feet = [position[0], position[1] - 0.125, position[2]];
    let spread = 0.017_227_5 * 2.0;
    let up = rng.gen::<f64>() * 0.1 + 0.2;
    let mut motion = [0.0f32; 3];
    for (axis, mean) in motion.iter_mut().zip([0.0, up, 0.0]) {
        *axis = (mean + spread * (rng.gen::<f64>() - rng.gen::<f64>())) as f32;
    }
    w.spawn(EntityRequest::ThrowItem {
        position: feet,
        item,
        motion,
    });
    w.world_sound_with_data("vault.eject_item", position, (progress * 1000.0) as i32);
}

/// Clic d'un joueur sur un coffre actif avec un objet en main (Java `VaultBlock.useItemOn`, `tryInsertKey`) : la
/// bonne clé, d'un joueur pas encore récompensé, ouvre le coffre ; tout autre objet est refusé sans son ni pose,
/// comme chez BDS 1.26.70.3.
pub struct VaultBehavior;

impl Behavior for VaultBehavior {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if ctx.item.is_air() || VaultState::of(id) != Some(VaultState::Active) {
            return false;
        }
        let Some(player) = ctx.player else {
            return false;
        };
        let now = w.now_tick();
        let Some(be) = tile(w, pos) else {
            return false;
        };
        let cfg = config(be);
        // shortcut: clé d'un joueur déjà récompensé sur un coffre que d'autres gardent actif refusée sans son (Java
        // joue `vault.reject_rewarded_player`), à relever par un harnais à deux joueurs.
        if rewarded(be).contains(&player.unique_id) {
            return true;
        }
        let valid = cfg.key.as_ref().is_some_and(|(name, count, damage)| {
            *name == ctx.item_name && ctx.item.count >= *count && ctx.item.meta as i16 == *damage
        });
        if !valid {
            // Clé d'épreuve qui n'est pas celle du coffre : son d'échec (`objets/sur-bloc-ominous_trial_key`) ; un
            // autre objet est refusé en silence (terre, pierre).
            if matches!(
                ctx.item_name.as_str(),
                "minecraft:trial_key" | "minecraft:ominous_trial_key"
            ) {
                w.world_sound(
                    "vault.insert_item_fail",
                    [pos[0] as f32, pos[1] as f32, pos[2] as f32],
                );
            }
            return true;
        }
        let mut rng = rand::thread_rng();
        let items = roll(&cfg.loot_table, &mut rng);
        if items.is_empty() {
            return true;
        }
        let count = cfg.key.as_ref().map_or(1, |k| k.1);
        ctx.item_change = super::behavior::ItemChange::Consume(count as u8);
        // ItemUsed statistic for the key, use method 16 (BDS 1.26.70.3, `succes/cle-coffre-fort`).
        ctx.statistic = Some(super::behavior::Statistic::ItemUsed {
            item_id: ctx.item.id as i16,
            aux: i32::from(ctx.item.meta as i16),
            use_method: mc_rs_proto::packets::telemetry::ItemUsedEvent::VAULT_KEY,
            count: count as i32,
        });
        let mut list = match compound(be, "data").and_then(|d| d.get("rewarded_players")) {
            Some(NbtTag::List(l)) => l.clone(),
            _ => Vec::new(),
        };
        list.push(NbtTag::Long(player.unique_id));
        data_mut(be).insert("rewarded_players".into(), NbtTag::List(list));
        set_items_to_eject(be, &items);
        set_resumes_at(be, now + UNLOCK_DELAY);
        let shared = be.vault.as_deref_mut().expect("tuile du coffre");
        shared.total_ejections = items.len();
        shared.display = items[0].clone();
        shared.pending = None;
        shared.resend_at = Some(now + 1);
        let new_id = state::with_str(id, STATE, VaultState::Unlocking.name()).unwrap_or(id);
        w.set(pos, new_id);
        w.send_block_entity(pos);
        w.world_sound(
            "vault.insert_item",
            [pos[0] as f32, pos[1] as f32, pos[2] as f32],
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn player(id: u64, eyes: [f32; 3]) -> TickPlayer {
        TickPlayer {
            runtime_id: id,
            unique_id: -(1i64 << 32) + id as i64,
            eyes,
            ..Default::default()
        }
    }

    /// Portées relevées sur BDS 1.26.70.3 : coffre en (2, 200, 0), yeux à 1,62 au-dessus des pieds posés à y 200.
    /// À 3,8 blocs du centre à l'horizontale le joueur est relié, à 3,9 non ; il le reste à 4,3, plus à 4,4.
    #[test]
    fn ranges_match_bds() {
        let pos = [2, 200, 0];
        let at = |d: f32| player(1, [2.5 + d, 201.62, 0.5]);
        assert_eq!(players_in_range(&[at(3.8)], pos, 4.0, &[]), [1]);
        assert!(players_in_range(&[at(3.9)], pos, 4.0, &[]).is_empty());
        assert_eq!(players_in_range(&[at(4.3)], pos, 4.5, &[]), [1]);
        assert!(players_in_range(&[at(4.4)], pos, 4.5, &[]).is_empty());
        let rewarded = [at(1.0).unique_id];
        assert!(players_in_range(&[at(1.0)], pos, 4.0, &rewarded).is_empty());
    }

    #[test]
    fn network_tile_of_a_new_vault_is_bds_one() {
        let be = new_tile([0, 0, 0]);
        let c = network_compound(&be);
        assert_eq!(c.get("connected_particle_range"), Some(&NbtTag::Float(4.5)));
        assert_eq!(c.get("connected_players"), Some(&NbtTag::List(Vec::new())));
        let Some(NbtTag::Compound(item)) = c.get("display_item") else {
            panic!("display_item");
        };
        assert_eq!(item.get("Name"), Some(&NbtTag::String(String::new())));
        assert_eq!(c.len(), 3);
    }
}
