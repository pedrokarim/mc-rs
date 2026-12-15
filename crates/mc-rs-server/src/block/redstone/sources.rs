//! Sources de puissance simples : bloc de redstone, bloc cible, capteur de lumière, plaques de pression, coffre
//! piégé ; valeurs que lit un comparateur ; capteurs d'entités (plaques, fil de déclenchement, rail détecteur)
//! appelés à chaque tick.

use super::{notify_source, MAX_POWER};
use mc_rs_proto::packets::player::ItemStack;

use crate::block::behavior::{Behavior, InteractContext, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::{BlockWorld, Rules};
use crate::block_entities::{BlockEntity, BlockEntityKind};
use crate::world::chunk_cache::ChunkCache;

const SIGNAL: &str = "redstone_signal";

fn signal(id: u32) -> u8 {
    state::get_int(id, SIGNAL).unwrap_or(0) as u8
}

// ------------------------------------------------------------------------------------- Entités des capteurs

/// Sorte d'entité, pour les capteurs qui en distinguent (plaque de pierre : êtres vivants seulement).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityKind {
    Player,
    Mob,
    Item,
    /// Flèche, trident, boule de neige…
    Projectile,
    /// Wagonnet (rail détecteur).
    Minecart,
    Other,
}

impl EntityKind {
    pub fn is_living(self) -> bool {
        matches!(self, EntityKind::Player | EntityKind::Mob)
    }
}

/// Boîte d'une entité de la dimension, relevée par la boucle principale avant le tick des blocs.
#[derive(Debug, Clone)]
pub struct EntityBox {
    pub kind: EntityKind,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Item au sol : identifiant d'exécution de l'entité et sa pile (aspirée par un entonnoir).
    pub item: Option<(u64, ItemStack)>,
}

impl EntityBox {
    /// Boîte d'une entité de largeur `width` et de hauteur `height` dont les pieds sont en `feet`.
    pub fn at_feet(kind: EntityKind, feet: [f32; 3], width: f32, height: f32) -> Self {
        let half = width / 2.0;
        EntityBox {
            kind,
            min: [feet[0] - half, feet[1], feet[2] - half],
            max: [feet[0] + half, feet[1] + height, feet[2] + half],
            item: None,
        }
    }

    pub fn intersects(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        (0..3).all(|i| self.min[i] < max[i] && self.max[i] > min[i])
    }
}

/// Entités qui touchent la boîte `[min, max]`.
pub fn entities_in(w: &BlockWorld, min: [f32; 3], max: [f32; 3]) -> Vec<EntityBox> {
    w.cache
        .block_updates
        .redstone
        .entities
        .iter()
        .filter(|e| e.intersects(min, max))
        .cloned()
        .collect()
}

/// Capteurs d'entités et block entities à chaque tick : plaques de pression, fil de déclenchement et rail
/// détecteur sous les entités ; capteurs de lumière toutes les 20 ticks.
pub fn tick(cache: &mut ChunkCache, players: &[(i32, i32)]) {
    // Blocs sous les entités.
    let entities = cache.block_updates.redstone.entities.clone();
    let mut touched: Vec<[i32; 3]> = Vec::new();
    for e in &entities {
        // Pieds tirés des yeux (y - 1,621) en f32 : 199,99998 pour un joueur debout en y = 200, qui doit compter
        // sur le bloc 200 (plaque de pression, banc de parité `survie-redstone/plaque`).
        let y = (e.min[1] + 0.001).floor() as i32;
        for x in (e.min[0].floor() as i32)..=(e.max[0].floor() as i32) {
            for z in (e.min[2].floor() as i32)..=(e.max[2].floor() as i32) {
                if !touched.contains(&[x, y, z]) {
                    touched.push([x, y, z]);
                }
            }
        }
    }
    for pos in touched {
        let mut w = BlockWorld::new(cache);
        let id = w.get(pos);
        let short = state::short_name(id);
        if short.ends_with("pressure_plate") {
            PressurePlate::on_entity_inside(&mut w, pos, id);
        } else if short == "trip_wire" {
            super::tripwire::on_entity_inside(&mut w, pos, id);
        } else if short == "detector_rail" {
            super::rail::on_entity_inside(&mut w, pos, id);
        }
    }
    // Capteurs de lumière : vanilla les met à jour toutes les 20 ticks.
    if cache.block_updates.tick.is_multiple_of(20) && !players.is_empty() {
        let chunks = super::ticking_chunks(cache, players);
        for pos in cache.block_entity_positions(&chunks, &[BlockEntityKind::DaylightSensor]) {
            let mut w = BlockWorld::new(cache);
            let id = w.get(pos);
            if DaylightDetector::is(id) {
                DaylightDetector::update(&mut w, pos, id);
            }
        }
    }
}

// --------------------------------------------------------------------------------------- Bloc de redstone

/// Bloc de redstone : puissance faible 15 vers toutes ses faces, aucune puissance forte (il n'alimente pas un
/// bloc à travers lequel passerait le courant), comme vanilla.
pub struct RedstoneBlock;

impl Behavior for RedstoneBlock {
    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], _id: u32, _face: Facing) -> u8 {
        MAX_POWER
    }
}

// ------------------------------------------------------------------------------------------ Coffre piégé

/// Coffre piégé : un coffre qui émet autant de puissance faible que de joueurs le regardent (15 au plus), et la
/// même puissance forte vers le bloc du dessous (vanilla `TrappedChestBlock`).
pub struct TrappedChest;

fn chest() -> &'static dyn Behavior {
    crate::block::families::ui::behavior_for("chest").expect("comportement du coffre")
}

impl Behavior for TrappedChest {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        chest().place(w, ctx, tx)
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        chest().on_post_place(w, pos, id)
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        chest().on_interact(w, pos, id, ctx)
    }

    fn weak_power(&self, w: &BlockWorld, pos: [i32; 3], _id: u32, _face: Facing) -> u8 {
        w.cache
            .block_updates
            .redstone
            .viewers
            .get(&pos)
            .map_or(0, |&n| n.min(MAX_POWER as u32) as u8)
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if face == Facing::Down {
            self.weak_power(w, pos, id, face)
        } else {
            0
        }
    }
}

// ------------------------------------------------------------------------------------------- Bloc cible

/// Bloc cible : touché par un projectile, il émet une puissance d'autant plus forte que le coup est près du
/// centre, 20 ticks pour une flèche ou un trident, 8 sinon (vanilla `TargetBlock`). Bedrock n'a pas de propriété
/// d'état : la puissance est gardée dans l'état passager du moteur.
pub struct Target;

impl Target {
    /// Un projectile touche la face `face` du bloc cible en `pos`, au point `hit` (coordonnées du monde).
    pub fn hit(w: &mut BlockWorld, pos: [i32; 3], face: Facing, hit: [f32; 3], arrow: bool) {
        if state::short_name(w.get(pos)) != "target" {
            return;
        }
        // Vanilla `getRedstoneStrength` : distance au centre de la face touchée, sur les deux axes de la face.
        let local = [
            (hit[0] - pos[0] as f32 - 0.5).abs(),
            (hit[1] - pos[1] as f32 - 0.5).abs(),
            (hit[2] - pos[2] as f32 - 0.5).abs(),
        ];
        let axis = match face {
            Facing::Down | Facing::Up => 1,
            Facing::North | Facing::South => 2,
            Facing::West | Facing::East => 0,
        };
        let distance = (0..3)
            .filter(|&i| i != axis)
            .map(|i| local[i])
            .fold(0.0f32, f32::max);
        let strength = ((0.5 - distance) / 0.5 * 15.0).ceil().clamp(1.0, 15.0) as u8;
        w.redstone().target_power.insert(pos, strength);
        notify_source(w, pos);
        w.schedule(pos, if arrow { 20 } else { 8 });
    }
}

/// Un projectile allant de `start` à `end` s'arrête dans le bloc `pos` (flèche plantée, boule de feu) : si c'est
/// un bloc cible, il s'allume selon le point d'entrée. `arrow` : flèche ou trident (impulsion de 20 ticks).
pub fn projectile_hit(
    cache: &mut ChunkCache,
    pos: [i32; 3],
    start: [f32; 3],
    end: [f32; 3],
    arrow: bool,
) {
    let mut w = BlockWorld::new(cache);
    if state::short_name(w.get(pos)) != "target" {
        return;
    }
    // Entrée du segment dans le cube (méthode des tranches) : la face est celle de l'axe qui entre en dernier.
    let dir = [end[0] - start[0], end[1] - start[1], end[2] - start[2]];
    let mut entry = (0.0f32, Facing::Up);
    for (axis, faces) in [
        (0, (Facing::West, Facing::East)),
        (1, (Facing::Down, Facing::Up)),
        (2, (Facing::North, Facing::South)),
    ] {
        if dir[axis].abs() < 1e-6 {
            continue;
        }
        let (near, face) = if dir[axis] > 0.0 {
            (pos[axis] as f32, faces.0)
        } else {
            (pos[axis] as f32 + 1.0, faces.1)
        };
        let t = (near - start[axis]) / dir[axis];
        if t > entry.0 || entry.0 == 0.0 {
            entry = (t, face);
        }
    }
    let t = entry.0.clamp(0.0, 1.0);
    let hit = [
        start[0] + dir[0] * t,
        start[1] + dir[1] * t,
        start[2] + dir[2] * t,
    ];
    Target::hit(&mut w, pos, entry.1, hit, arrow);
}

impl Behavior for Target {
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if w.redstone().target_power.remove(&pos).is_some() {
            notify_source(w, pos);
        }
    }

    fn weak_power(&self, w: &BlockWorld, pos: [i32; 3], _id: u32, _face: Facing) -> u8 {
        w.cache
            .block_updates
            .redstone
            .target_power
            .get(&pos)
            .copied()
            .unwrap_or(0)
    }

    fn strong_power(&self, w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> u8 {
        self.weak_power(w, pos, id, face)
    }
}

// -------------------------------------------------------------------------------------- Capteur de lumière

/// Capteur de lumière (`daylight_detector`, inversé : `daylight_detector_inverted`), block entity
/// `DaylightDetector`. Puissance `redstone_signal`, faible vers toutes les faces.
pub struct DaylightDetector;

impl DaylightDetector {
    fn is(id: u32) -> bool {
        matches!(
            state::short_name(id),
            "daylight_detector" | "daylight_detector_inverted"
        )
    }

    /// Vanilla `DaylightDetectorBlock::updateSignalStrength` : lumière du ciel moins l'assombrissement de
    /// l'heure, pondérée par l'angle du soleil ; l'inversé donne 15 moins la lumière.
    pub fn power(sky_light: u8, rules: &Rules, inverted: bool) -> u8 {
        let mut light = sky_light as i32 - rules.sky_light_reduction as i32;
        let mut angle = rules.sun_angle;
        if inverted {
            light = 15 - light;
        } else if light > 0 {
            let target = if angle < std::f32::consts::PI {
                0.0
            } else {
                std::f32::consts::TAU
            };
            angle += (target - angle) * 0.2;
            light = (light as f32 * angle.cos()).round() as i32;
        }
        light.clamp(0, 15) as u8
    }

    fn update(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let inverted = state::short_name(id) == "daylight_detector_inverted";
        let sky = w.potential_sky_light(pos);
        let power = Self::power(sky, w.rules(), inverted);
        if power != signal(id) {
            if let Some(new_id) = state::with_int(id, SIGNAL, power as i32) {
                w.set(pos, new_id);
            }
        }
    }
}

impl Behavior for DaylightDetector {
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::DaylightSensor, pos));
        Self::update(w, pos, id);
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        // Capteur posé par commande ou venu d'un monde ancien : il lui faut son block entity pour être mis à
        // jour.
        if w.block_entity(pos).is_none() {
            w.set_block_entity(BlockEntity::new(BlockEntityKind::DaylightSensor, pos));
        }
    }

    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        _ctx: &mut InteractContext,
    ) -> bool {
        let name = if state::short_name(id) == "daylight_detector" {
            "minecraft:daylight_detector_inverted"
        } else {
            "minecraft:daylight_detector"
        };
        if let Some(new_id) = state::convert(id, name) {
            w.set(pos, new_id);
            Self::update(w, pos, new_id);
        }
        true
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        w.remove_block_entity(pos);
        w.remove(pos);
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        signal(id)
    }
}

// ------------------------------------------------------------------------------------ Plaques de pression

/// Plaques de pression (Allay `BlockPressurePlateBaseComponentImpl`, vanilla `BasePressurePlateBlock`) : bois
/// (toutes les entités), pierre et pierre noire polie (êtres vivants), pondérées légère (une par entité, 15 au
/// plus) et lourde (une par tranche de 10). Vérifiées toutes les 20 ticks (10 pour les pondérées) tant
/// qu'elles sont enfoncées.
pub struct PressurePlate;

#[derive(Clone, Copy, PartialEq, Eq)]
enum PlateKind {
    Wood,
    Stone,
    Light,
    Heavy,
}

impl PressurePlate {
    fn kind(id: u32) -> PlateKind {
        match state::short_name(id) {
            "stone_pressure_plate" | "polished_blackstone_pressure_plate" => PlateKind::Stone,
            "light_weighted_pressure_plate" => PlateKind::Light,
            "heavy_weighted_pressure_plate" => PlateKind::Heavy,
            _ => PlateKind::Wood,
        }
    }

    fn interval(id: u32) -> u64 {
        match Self::kind(id) {
            PlateKind::Light | PlateKind::Heavy => 10,
            _ => 20,
        }
    }

    /// Vanilla `getSignalStrength` : entités dans la boîte de détection (le dessus de la plaque).
    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u8 {
        let min = [
            pos[0] as f32 + 0.0625,
            pos[1] as f32,
            pos[2] as f32 + 0.0625,
        ];
        let max = [
            pos[0] as f32 + 0.9375,
            pos[1] as f32 + 0.25,
            pos[2] as f32 + 0.9375,
        ];
        let entities = entities_in(w, min, max);
        match Self::kind(id) {
            PlateKind::Wood => {
                if entities.is_empty() {
                    0
                } else {
                    MAX_POWER
                }
            }
            PlateKind::Stone => {
                if entities.iter().any(|e| e.kind.is_living()) {
                    MAX_POWER
                } else {
                    0
                }
            }
            PlateKind::Light => entities.len().min(15) as u8,
            PlateKind::Heavy => entities.len().min(150).div_ceil(10) as u8,
        }
    }

    /// `redstone_signal` d'une plaque qui émet `power` : BDS 1.26.66.1 écrit 1 pour une plaque de bois ou de
    /// pierre enfoncée, qui émet pourtant 15 (banc de parité, `survie-redstone/plaque` et `plaque-bois`) ; les
    /// plaques pondérées gardent leur puissance.
    fn stored(id: u32, power: u8) -> u8 {
        match Self::kind(id) {
            PlateKind::Wood | PlateKind::Stone => power.min(1),
            PlateKind::Light | PlateKind::Heavy => power,
        }
    }

    /// Puissance émise par la plaque `id`.
    fn power(id: u32) -> u8 {
        match Self::kind(id) {
            PlateKind::Wood | PlateKind::Stone if signal(id) > 0 => MAX_POWER,
            _ => signal(id),
        }
    }

    fn update(w: &mut BlockWorld, pos: [i32; 3], id: u32, new: u8) {
        let old = signal(id);
        let new = Self::stored(id, new);
        if new == old {
            return;
        }
        let Some(new_id) = state::with_int(id, SIGNAL, new as i32) else {
            return;
        };
        w.set(pos, new_id);
        // Son au ras de la plaque (BDS : y + 0,1).
        let at = [
            pos[0] as f32 + 0.5,
            pos[1] as f32 + 0.1,
            pos[2] as f32 + 0.5,
        ];
        if new > 0 && old == 0 {
            w.block_sound_at("pressure_plate.click_on", at, new_id);
        } else if new == 0 && old > 0 {
            w.block_sound_at("pressure_plate.click_off", at, new_id);
        }
    }

    pub fn on_entity_inside(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if signal(id) > 0 {
            return;
        }
        let new = Self::compute(w, pos, id);
        if new > 0 {
            Self::update(w, pos, id, new);
            w.schedule(pos, Self::interval(id));
        }
    }

    fn supported(w: &BlockWorld, pos: [i32; 3]) -> bool {
        physics::support(w.side(pos, Facing::Down), Facing::Up).has_center_support()
    }
}

impl Behavior for PressurePlate {
    fn can_be_placed_at(&self, w: &BlockWorld, ctx: &PlaceContext, _is_clicked: bool) -> bool {
        crate::block::behavior::can_be_replaced(ctx.replace_id)
            && Self::supported(w, ctx.replace_pos)
    }

    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        tx.add(ctx.replace_pos, ctx.block);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::supported(w, pos) {
            w.break_naturally(pos);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        Self::update(w, pos, id, new);
        if new > 0 {
            w.schedule(pos, Self::interval(id));
        }
    }

    fn weak_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, _face: Facing) -> u8 {
        Self::power(id)
    }

    fn strong_power(&self, _w: &BlockWorld, _pos: [i32; 3], id: u32, face: Facing) -> u8 {
        if face == Facing::Down {
            Self::power(id)
        } else {
            0
        }
    }
}

// --------------------------------------------------------------------------------------- Comparateurs

/// Valeur que lit un comparateur sur le bloc en `pos` (vanilla `getAnalogOutputSignal`), `None` si le bloc n'en
/// donne pas.
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3], id: u32) -> Option<u8> {
    let short = state::short_name(id);
    match short {
        "cake" => {
            let bites = state::get_int(id, "bite_counter").unwrap_or(0);
            Some(((7 - bites) * 2).clamp(0, 15) as u8)
        }
        "composter" => Some(state::get_int(id, "composter_fill_level").unwrap_or(0) as u8),
        "end_portal_frame" => Some(if state::get_bool(id, "end_portal_eye_bit") == Some(true) {
            15
        } else {
            0
        }),
        "respawn_anchor" => {
            let charges = state::get_int(id, "respawn_anchor_charge").unwrap_or(0);
            Some((charges * 15 / 4) as u8)
        }
        "beehive" | "bee_nest" => Some(state::get_int(id, "honey_level").unwrap_or(0) as u8),
        "lectern" => Some(super::lectern::comparator_value(w, pos)),
        s if crate::block::shelf::is_shelf_name(s) => {
            Some(crate::block::shelf::comparator_value(w, pos))
        }
        s if super::consumers::is_copper_bulb(s) => {
            Some(if super::consumers::copper_bulb_lit(id) {
                super::MAX_POWER
            } else {
                0
            })
        }
        _ => crate::block::container::comparator_level(w, pos, id),
    }
}
