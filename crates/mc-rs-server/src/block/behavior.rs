//! Comportement d'un bloc : les crochets de PMMP `Block` (`place`, `onInteract`, `onBreak`,
//! `onNearbyBlockChange`, `ticksRandomly` / `onRandomTick`, `onScheduledUpdate`), et la table qui donne le
//! comportement de chaque runtime ID.
//!
//! Un bloc sans comportement se pose dans son état par défaut, ne réagit à rien et se casse en laissant de l'air
//! (ou l'eau qu'il contenait). Les familles sont dans `block/families/`.
//!
//! **Redstone** : la puissance se branchera ici. Un bloc qui émet (levier, bouton) déclare
//! `weak_power` / `strong_power` ; un bloc qui change d'état d'alimentation appelle
//! `BlockWorld::notify_redstone` (aujourd'hui : simple mise à jour des voisins, comme PMMP
//! `World::notifyNeighbourBlockUpdate`), que le moteur de redstone remplacera par sa propagation. Les
//! récepteurs (portes, trappes, lampes) recevront un crochet `on_redstone_update` à ce moment-là.

use std::sync::LazyLock;

use mc_rs_proto::packets::player::ItemStack;

use super::facing::Facing;
use super::families;
use super::state;
use super::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

/// Joueur qui pose un bloc ou interagit (ce que PMMP lit sur `Player`).
#[derive(Debug, Clone, Copy)]
pub struct PlayerView {
    pub yaw: f32,
    pub pitch: f32,
    /// Position des yeux.
    pub eyes: [f32; 3],
    /// Position des pieds (PMMP `Entity::getPosition`).
    pub position: [f32; 3],
    pub sneaking: bool,
    /// Mode créatif (ressources infinies).
    pub creative: bool,
    /// Faim pas au maximum (PMMP `HungerManager::isHungry`).
    pub hungry: bool,
    /// Identifiant unique du joueur (joueurs récompensés du coffre-fort).
    pub unique_id: i64,
}

/// Contexte d'une pose (PMMP `Block::place` : item, bloc remplacé, bloc cliqué, face, point cliqué, joueur).
#[derive(Debug, Clone)]
pub struct PlaceContext {
    /// Nom de l'item utilisé.
    pub item_name: String,
    /// État du bloc à poser (celui de l'item).
    pub block: u32,
    pub replace_pos: [i32; 3],
    pub replace_id: u32,
    pub clicked_pos: [i32; 3],
    pub clicked_id: u32,
    /// Face cliquée (`Up` quand le bloc cliqué est remplacé, comme PMMP `World::useItemOn`).
    pub face: Facing,
    /// Point cliqué, relatif au bloc cliqué (0 à 1).
    pub click: [f32; 3],
    pub player: Option<PlayerView>,
}

/// Blocs à écrire par une pose (PMMP `BlockTransaction`).
#[derive(Debug, Default, Clone)]
pub struct Transaction {
    pub blocks: Vec<([i32; 3], u32)>,
}

impl Transaction {
    pub fn add(&mut self, pos: [i32; 3], id: u32) -> &mut Self {
        self.blocks.push((pos, id));
        self
    }
}

/// Changement de l'item tenu après une interaction.
#[derive(Debug, Clone, Default)]
pub enum ItemChange {
    #[default]
    None,
    /// Consommer ce nombre d'items (sauf en créatif).
    Consume(u8),
    /// Usure de l'outil (PMMP `Durable::applyDamage`).
    Damage(u32),
    /// Remplacer l'item tenu (seau vidé, etc.).
    Replace(ItemStack),
}

/// Interface à ouvrir côté joueur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiRequest {
    /// Inventaire du bloc, gardé dans sa block entity (coffre simple ou double, tonneau, boîte de Shulker,
    /// entonnoir, distributeur, dropper, fours, alambic, crafteur).
    Container,
    /// Coffre de l'Ender : inventaire propre au joueur.
    EnderChest,
    /// Poste aux cases temporaires (établi, enclume, table d'enchantement, meule…).
    Station(crate::station::Station),
    /// Livre d'un pupitre (`ContainerOpen` de type `LECTERN`, sans fenêtre côté serveur).
    Lectern,
    /// Éditeur d'un panneau (`OpenSign`), recto ou verso.
    SignEditor { front: bool },
}

/// Contexte d'une interaction (PMMP `Block::onInteract($item, $face, $clickVector, $player, &$returnedItems)`).
#[derive(Debug, Clone)]
pub struct InteractContext {
    pub item: ItemStack,
    pub item_name: String,
    pub face: Facing,
    pub click: [f32; 3],
    pub player: Option<PlayerView>,
    // Sorties.
    pub item_change: ItemChange,
    /// Items rendus au joueur (inventaire, ou au sol s'il est plein).
    pub returned: Vec<ItemStack>,
    pub ui: Option<UiRequest>,
    /// Lit où le joueur se couche (PMMP `Player::sleepOn`), position de sa tête.
    pub sleep_on: Option<[i32; 3]>,
    /// Ancre de réapparition chargée, utilisée dans le Nether : elle devient le point de réapparition du joueur.
    pub respawn_anchor: Option<[i32; 3]>,
    /// Message au joueur (PMMP `Player::sendMessage`), en gris : texte du client, `%clé` traduite chez lui.
    pub message: Option<&'static str>,
    /// Nourriture mangée (PMMP `Human::applyConsumptionResults` : faim, saturation), gâteau.
    pub food: Option<(u8, f32)>,
    /// Étagères alimentées dont les cases s'échangent avec la barre du joueur, de gauche à droite (Allay
    /// `BlockShelfBaseComponentImpl::performMultiSwap`).
    pub hotbar_swap: Option<Vec<[i32; 3]>>,
    /// Disque posé dans un juke-box : nom du morceau, annoncé au joueur (« record.nowPlaying »).
    pub jukebox_title: Option<&'static str>,
    /// Statistic sent to the player for the client's achievements (`LegacyTelemetryEvent`).
    pub statistic: Option<Statistic>,
}

/// Statistic of a block interaction, sent to the player who acted (`LegacyTelemetryEvent`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Statistic {
    /// Copper waxed or unwaxed: numeric ID of the block before the change.
    WaxedOrUnwaxedCopper(i32),
    /// Item used on the block: network ID, aux value, use method and count.
    ItemUsed {
        item_id: i16,
        aux: i32,
        use_method: i32,
        count: i32,
    },
}

impl InteractContext {
    pub fn new(item: ItemStack, item_name: String, face: Facing, click: [f32; 3]) -> Self {
        InteractContext {
            item,
            item_name,
            face,
            click,
            player: None,
            item_change: ItemChange::None,
            returned: Vec::new(),
            ui: None,
            sleep_on: None,
            respawn_anchor: None,
            message: None,
            food: None,
            hotbar_swap: None,
            jukebox_title: None,
            statistic: None,
        }
    }

    /// Nom court de l'item (`wooden_hoe`).
    pub fn item_short(&self) -> &str {
        self.item_name
            .strip_prefix("minecraft:")
            .unwrap_or(&self.item_name)
    }

    pub fn creative(&self) -> bool {
        self.player.is_some_and(|p| p.creative)
    }
}

/// Crochets d'un bloc. Toutes les méthodes ont le comportement par défaut de PMMP `Block`.
pub trait Behavior: Sync + Send {
    /// PMMP `canBeReplaced` : un autre bloc peut prendre sa place.
    fn can_be_replaced(&self, id: u32) -> bool {
        is_replaceable_default(id)
    }

    /// PMMP `canBePlacedAt` (dalles qui se combinent).
    fn can_be_placed_at(&self, _w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        can_be_replaced(ctx.replace_id)
    }

    /// PMMP `place` : blocs à poser, `false` pour refuser.
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        tx.add(ctx.replace_pos, ctx.block);
        true
    }

    /// PMMP `onPostPlace`.
    fn on_post_place(&self, _w: &mut BlockWorld, _pos: [i32; 3], _id: u32) {}

    /// PMMP `onInteract` : `true` si quelque chose s'est passé.
    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        false
    }

    /// PMMP `onAttack` : clic gauche sur le bloc par un joueur (`creative` : en mode créatif) ; `true` arrête là le
    /// geste (pas de cassage).
    fn on_attack(&self, _w: &mut BlockWorld, _pos: [i32; 3], _id: u32, _creative: bool) -> bool {
        false
    }

    /// PMMP `onBreak` : retire le bloc (et ses autres parties).
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove(pos);
    }

    /// PMMP `onNearbyBlockChange`.
    fn on_nearby_block_change(&self, _w: &mut BlockWorld, _pos: [i32; 3], _id: u32) {}

    /// PMMP `ticksRandomly`.
    fn ticks_randomly(&self, _id: u32) -> bool {
        false
    }

    /// PMMP `onRandomTick`.
    fn on_random_tick(&self, _w: &mut BlockWorld, _pos: [i32; 3], _id: u32) {}

    /// PMMP `onScheduledUpdate`.
    fn on_scheduled_update(&self, _w: &mut BlockWorld, _pos: [i32; 3], _id: u32) {}

    /// Puissance de redstone faible émise vers le voisin situé du côté `face` de ce bloc. Aucun bloc ne la lit
    /// encore : point d'entrée du futur moteur de redstone.
    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], _id: u32, _face: Facing) -> u8 {
        0
    }

    /// Puissance forte vers le voisin du côté `face` (transmise à travers ce bloc, ex. le bloc d'appui d'un
    /// levier).
    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], _id: u32, _face: Facing) -> u8 {
        0
    }
}

/// PMMP `canBeReplaced` des blocs sans comportement : liste de `block_attachment::is_replaceable` (blocs
/// `replaceable` d'Allay / PMMP).
pub fn is_replaceable_default(id: u32) -> bool {
    crate::block_attachment::is_replaceable(state::name(id))
}

/// Comportement d'un runtime ID.
pub fn of(id: u32) -> Option<&'static dyn Behavior> {
    TABLE.behaviors.get(id as usize).copied().flatten()
}

struct Table {
    behaviors: Vec<Option<&'static dyn Behavior>>,
    random: Vec<bool>,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let count = state::state_count();
    let mut behaviors = Vec::with_capacity(count as usize);
    let mut random = Vec::with_capacity(count as usize);
    for id in 0..count {
        let behavior = families::behavior_for(state::short_name(id), id);
        let lava = families::fire::is_lava(id);
        random.push(lava || behavior.is_some_and(|b| b.ticks_randomly(id)));
        behaviors.push(behavior);
    }
    Table { behaviors, random }
});

/// PMMP `ticksRandomly`, en temps constant (tiré à chaque tick aléatoire).
pub fn ticks_randomly(id: u32) -> bool {
    TABLE.random.get(id as usize).copied().unwrap_or(false)
}

pub fn can_be_replaced(id: u32) -> bool {
    match of(id) {
        Some(b) => b.can_be_replaced(id),
        None => is_replaceable_default(id),
    }
}

/// PMMP `Tile::onBlockDestroyed` (`ContainerTrait::onBlockDestroyedHook`) : le contenu d'un conteneur tombe avec
/// le bloc, sauf celui d'une boîte de Shulker, qui part dans l'objet lâché (`tile\ShulkerBox`), puis celui du pot
/// décoré et de la bibliothèque sculptée (`tiles::take_contents`) ; l'autre moitié
/// d'un coffre double redevient simple (`tile\Chest::onBlockDestroyedHook`).
pub fn on_tile_destroyed(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    crate::station::chest::unpair(w, pos);
    let kind = super::container::kind_of(id);
    if kind.is_some() && kind != Some(crate::block_entities::BlockEntityKind::ShulkerBox) {
        for item in super::container::take_all(w, pos) {
            w.drop_item(super::world::center(pos), item);
        }
    }
    for item in super::tiles::take_contents(w, pos, id) {
        w.drop_item(super::world::center(pos), item);
    }
}

/// PMMP `Block::onAttack`, appelé par `Player::attackBlock` avant le cassage.
pub fn on_attack(w: &mut BlockWorld, pos: [i32; 3], id: u32, creative: bool) -> bool {
    of(id).is_some_and(|b| b.on_attack(w, pos, id, creative))
}

pub fn on_break(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    on_tile_destroyed(w, pos, id);
    match of(id) {
        Some(b) => b.on_break(w, pos, id),
        None => w.remove(pos),
    }
}

pub fn on_nearby_block_change(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if let Some(b) = of(id) {
        b.on_nearby_block_change(w, pos, id);
    }
}

/// Mise à jour d'un bloc que `/setblock` ou `/fill` vient de poser, sans changement de ses voisins : BDS ne la
/// fait pas, le bloc reste même sans appui, sauf les plantes aquatiques hors de l'eau (`block::support`). Les
/// autres blocs gardent la mise à jour de PMMP.
pub fn on_command_placed(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    use super::support::{command_placement, leave_water, CommandPlacement};
    if super::families::scaffolding::is_scaffolding(id) {
        super::families::scaffolding::on_command_placed(w, pos, id);
        return;
    }
    if super::families::bubble::is_column(id) {
        super::families::bubble::on_command_placed(w, pos);
        return;
    }
    if state::has(id, "torch_facing_direction")
        && super::families::attached::command_placed_torch(w, pos, id)
    {
        return;
    }
    match command_placement(state::short_name(id)) {
        Some(CommandPlacement::Stays) => {}
        Some(CommandPlacement::LeavesWater) => leave_water(w, pos),
        Some(CommandPlacement::Resent) => w.set_without_update(pos, id),
        None => on_nearby_block_change(w, pos, id),
    }
}

pub fn on_random_tick(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if families::fire::is_lava(id) {
        families::fire::lava_random_tick(w, pos);
        return;
    }
    if let Some(b) = of(id) {
        b.on_random_tick(w, pos, id);
    }
}

pub fn on_scheduled_update(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if let Some(b) = of(id) {
        b.on_scheduled_update(w, pos, id);
    }
}

/// PMMP `Block::onInteract`, puis, si le bloc n'a rien fait, les outils qui transforment des blocs sans
/// comportement propre (hache, cire, cisailles : `families::tools`).
pub fn on_interact(w: &mut BlockWorld, pos: [i32; 3], id: u32, ctx: &mut InteractContext) -> bool {
    of(id).is_some_and(|b| b.on_interact(w, pos, id, ctx))
        || families::tools::on_interact(w, pos, id, ctx)
}

/// Comportement par défaut d'une pose, utilisé par les blocs sans comportement.
struct Plain;
impl Behavior for Plain {}
static PLAIN: Plain = Plain;

/// Comportement de pose d'un état (le comportement du bloc, sinon celui par défaut).
pub fn placer(id: u32) -> &'static dyn Behavior {
    of(id).unwrap_or(&PLAIN)
}

/// Air (PMMP `Air` : remplaçable).
pub fn is_air(id: u32) -> bool {
    id == BLOCKS.air
}
