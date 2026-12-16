//! Port de `.reference/PocketMine-MP/src/entity/Attribute.php` +
//! `AttributeFactory.php` + `AttributeMap.php`.
//!
//! Les attributs sont des valeurs numériques syncées au client via
//! `UpdateAttributesPacket` : santé, faim, vitesse, niveau d'XP, etc.

use std::collections::HashMap;

/// IDs d'attributs standards. PMMP `Attribute::XXX` (string constants
/// "minecraft:...").
pub mod ids {
    pub const ABSORPTION: &str = "minecraft:absorption";
    pub const SATURATION: &str = "minecraft:player.saturation";
    pub const EXHAUSTION: &str = "minecraft:player.exhaustion";
    pub const KNOCKBACK_RESISTANCE: &str = "minecraft:knockback_resistance";
    pub const HEALTH: &str = "minecraft:health";
    pub const MOVEMENT_SPEED: &str = "minecraft:movement";
    pub const FOLLOW_RANGE: &str = "minecraft:follow_range";
    pub const HUNGER: &str = "minecraft:player.hunger";
    pub const ATTACK_DAMAGE: &str = "minecraft:attack_damage";
    pub const EXPERIENCE_LEVEL: &str = "minecraft:player.level";
    pub const EXPERIENCE: &str = "minecraft:player.experience";
    pub const UNDERWATER_MOVEMENT: &str = "minecraft:underwater_movement";
    pub const LUCK: &str = "minecraft:luck";
    pub const FALL_DAMAGE: &str = "minecraft:fall_damage";
    pub const LAVA_MOVEMENT: &str = "minecraft:lava_movement";
    pub const FRICTION_MODIFIER: &str = "minecraft:friction_modifier";
    pub const BOUNCINESS: &str = "minecraft:bounciness";
    pub const AIR_DRAG_MODIFIER: &str = "minecraft:air_drag_modifier";
    pub const HORSE_JUMP_STRENGTH: &str = "minecraft:horse.jump_strength";
    pub const ZOMBIE_SPAWN_REINFORCEMENTS: &str = "minecraft:zombie.spawn_reinforcements";
}

/// Port de `Attribute.php`. Représente un attribut unique avec bornes et
/// valeur courante, suivant s'il est désynchronisé (à re-envoyer au client).
#[derive(Debug, Clone)]
pub struct Attribute {
    pub id: String,
    pub min_value: f32,
    pub max_value: f32,
    pub default_value: f32,
    pub current_value: f32,
    /// Si true, cet attribut est envoyé au client via UpdateAttributesPacket.
    pub should_send: bool,
    pub desynchronized: bool,
    /// Modificateurs envoyés avec la valeur (Vitesse des âmes sur `minecraft:movement`).
    pub modifiers: Vec<mc_rs_proto::packets::player::AttributeModifier>,
}

impl Attribute {
    pub fn new(id: &str, min: f32, max: f32, default: f32, should_send: bool) -> Self {
        assert!(
            min <= max && default >= min && default <= max,
            "Invalid attribute range for {id}: min={min}, max={max}, default={default}"
        );
        Self {
            id: id.to_string(),
            min_value: min,
            max_value: max,
            default_value: default,
            current_value: default,
            should_send,
            desynchronized: true,
            modifiers: Vec::new(),
        }
    }

    pub fn set_value(&mut self, value: f32, fit: bool) {
        let v = if !fit {
            if value < self.min_value || value > self.max_value {
                panic!(
                    "Value {value} outside range [{}, {}] for {}",
                    self.min_value, self.max_value, self.id
                );
            }
            value
        } else {
            value.clamp(self.min_value, self.max_value)
        };
        if (self.current_value - v).abs() > f32::EPSILON {
            self.current_value = v;
            self.desynchronized = true;
        }
    }

    pub fn reset_to_default(&mut self) {
        let d = self.default_value;
        self.set_value(d, true);
    }

    pub fn mark_synchronized(&mut self) {
        self.desynchronized = false;
    }

    pub fn is_desynchronized(&self) -> bool {
        self.should_send && self.desynchronized
    }
}

/// Attributs que BDS 1.26.70.3 renvoie au joueur après les deux Respawn de la connexion, dans cet ordre, doublons
/// compris (57 entrées de même valeur, harnais `connexion/paquets-de-connexion`).
const SPAWN_RESYNC_ORDER: [&str; 57] = [
    "minecraft:health",
    "minecraft:absorption",
    "minecraft:movement",
    "minecraft:underwater_movement",
    "minecraft:lava_movement",
    "minecraft:luck",
    "minecraft:friction_modifier",
    "minecraft:bounciness",
    "minecraft:air_drag_modifier",
    "minecraft:health",
    "minecraft:movement",
    "minecraft:underwater_movement",
    "minecraft:lava_movement",
    "minecraft:absorption",
    "minecraft:luck",
    "minecraft:friction_modifier",
    "minecraft:bounciness",
    "minecraft:air_drag_modifier",
    "minecraft:health",
    "minecraft:player.hunger",
    "minecraft:player.exhaustion",
    "minecraft:player.saturation",
    "minecraft:player.level",
    "minecraft:player.experience",
    "minecraft:movement",
    "minecraft:movement",
    "minecraft:player.exhaustion",
    "minecraft:player.hunger",
    "minecraft:player.saturation",
    "minecraft:player.exhaustion",
    "minecraft:player.level",
    "minecraft:player.experience",
    "minecraft:health",
    "minecraft:movement",
    "minecraft:underwater_movement",
    "minecraft:lava_movement",
    "minecraft:absorption",
    "minecraft:luck",
    "minecraft:friction_modifier",
    "minecraft:bounciness",
    "minecraft:air_drag_modifier",
    "minecraft:player.hunger",
    "minecraft:player.saturation",
    "minecraft:player.exhaustion",
    "minecraft:player.level",
    "minecraft:player.experience",
    "minecraft:health",
    "minecraft:movement",
    "minecraft:underwater_movement",
    "minecraft:lava_movement",
    "minecraft:absorption",
    "minecraft:luck",
    "minecraft:friction_modifier",
    "minecraft:bounciness",
    "minecraft:air_drag_modifier",
    "minecraft:player.level",
    "minecraft:player.experience",
];

/// Ordre des attributs du joueur dans l'UpdateAttributes de spawn de BDS.
const PLAYER_ATTRIBUTE_ORDER: &[&str] = &[
    ids::HUNGER,
    ids::SATURATION,
    ids::EXHAUSTION,
    ids::EXPERIENCE_LEVEL,
    ids::EXPERIENCE,
    ids::HEALTH,
    ids::FOLLOW_RANGE,
    ids::KNOCKBACK_RESISTANCE,
    ids::MOVEMENT_SPEED,
    ids::UNDERWATER_MOVEMENT,
    ids::LAVA_MOVEMENT,
    ids::ATTACK_DAMAGE,
    ids::ABSORPTION,
    ids::LUCK,
    ids::FRICTION_MODIFIER,
    ids::BOUNCINESS,
    ids::AIR_DRAG_MODIFIER,
];

/// Port de `AttributeMap.php`. Conteneur d'attributs par-entité.
#[derive(Debug, Clone, Default)]
pub struct AttributeMap {
    pub attrs: HashMap<String, Attribute>,
}

impl AttributeMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Attributs d'un joueur, avec les bornes et valeurs par défaut que BDS
    /// 1.26.52.3 envoie au spawn (`dev-docs/34-BDS-RETRO-INGENIERIE.md`) ; la
    /// structure reste celle de PMMP `AttributeFactory`. Écarts avec PMMP :
    /// saturation initiale 5 (20 chez PMMP), épuisement borné à 20 (5),
    /// absorption à 16, dégâts d'attaque fixés à 1, résistance au recul dès −2,
    /// trois attributs de physique en plus et pas de `fall_damage`. L'épuisement
    /// part au client à chaque changement, comme chez BDS 1.26.70.3 (`armes/lance-ruee` :
    /// UpdateAttributes du seul épuisement après un coup) ; PMMP ne l'envoie pas.
    pub fn default_for_player() -> Self {
        let mut map = Self::new();
        let f = f32::MAX;
        map.add(Attribute::new(ids::HUNGER, 0.0, 20.0, 20.0, true));
        map.add(Attribute::new(ids::SATURATION, 0.0, 20.0, 5.0, true));
        map.add(Attribute::new(ids::EXHAUSTION, 0.0, 20.0, 0.0, true));
        map.add(Attribute::new(
            ids::EXPERIENCE_LEVEL,
            0.0,
            24791.0,
            0.0,
            true,
        ));
        map.add(Attribute::new(ids::EXPERIENCE, 0.0, 1.0, 0.0, true));
        map.add(Attribute::new(ids::HEALTH, 0.0, 20.0, 20.0, true));
        map.add(Attribute::new(ids::FOLLOW_RANGE, 0.0, 2048.0, 16.0, false));
        map.add(Attribute::new(
            ids::KNOCKBACK_RESISTANCE,
            -2.0,
            1.0,
            0.0,
            true,
        ));
        map.add(Attribute::new(ids::MOVEMENT_SPEED, 0.0, f, 0.1, true));
        map.add(Attribute::new(ids::UNDERWATER_MOVEMENT, 0.0, f, 0.02, true));
        map.add(Attribute::new(ids::LAVA_MOVEMENT, 0.0, f, 0.02, true));
        map.add(Attribute::new(ids::ATTACK_DAMAGE, 1.0, 1.0, 1.0, false));
        map.add(Attribute::new(ids::ABSORPTION, 0.0, 16.0, 0.0, true));
        map.add(Attribute::new(ids::LUCK, -1024.0, 1024.0, 0.0, true));
        map.add(Attribute::new(
            ids::FRICTION_MODIFIER,
            0.0,
            256.0,
            1.0,
            true,
        ));
        map.add(Attribute::new(ids::BOUNCINESS, 0.0, 1.0, 0.0, true));
        map.add(Attribute::new(
            ids::AIR_DRAG_MODIFIER,
            0.0,
            256.0,
            1.0,
            true,
        ));
        map
    }

    pub fn add(&mut self, attr: Attribute) {
        self.attrs.insert(attr.id.clone(), attr);
    }

    pub fn get(&self, id: &str) -> Option<&Attribute> {
        self.attrs.get(id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Attribute> {
        self.attrs.get_mut(id)
    }

    /// Renvoi des attributs qui suit les deux Respawn de la connexion, comme BDS (`SPAWN_RESYNC_ORDER`).
    pub fn spawn_resync(&self) -> Vec<Attribute> {
        SPAWN_RESYNC_ORDER
            .iter()
            .map(|id| self.must_get(id).clone())
            .collect()
    }

    pub fn must_get(&self, id: &str) -> &Attribute {
        self.attrs
            .get(id)
            .unwrap_or_else(|| panic!("Attribute {id} not registered"))
    }

    pub fn must_get_mut(&mut self, id: &str) -> &mut Attribute {
        self.attrs
            .get_mut(id)
            .unwrap_or_else(|| panic!("Attribute {id} not registered"))
    }

    /// Tous les attributs, marqués synchronisés : envoi complet du pré-spawn,
    /// PMMP `PreSpawnPacketHandler` (`syncAttributes(getAttributeMap()->getAll())`).
    /// Ne pas se contenter des attributs désynchronisés à cet endroit : leurs
    /// drapeaux peuvent avoir été consommés avant le spawn, et le client
    /// affiche alors une barre de faim vide.
    pub fn sync_all(&mut self) -> Vec<Attribute> {
        let mut out = Vec::with_capacity(self.attrs.len());
        for attr in self.attrs.values_mut() {
            attr.mark_synchronized();
            out.push(attr.clone());
        }
        // Ordre de BDS, puis alphabétique pour les attributs qu'il n'envoie pas.
        out.sort_by_key(|a| {
            let rank = PLAYER_ATTRIBUTE_ORDER
                .iter()
                .position(|&id| id == a.id)
                .unwrap_or(PLAYER_ATTRIBUTE_ORDER.len());
            (rank, a.id.clone())
        });
        out
    }

    /// Retourne les attributs désynchronisés (à envoyer via UpdateAttributes),
    /// et les marque comme synchronisés.
    pub fn drain_desync(&mut self) -> Vec<Attribute> {
        let mut out = Vec::new();
        for attr in self.attrs.values_mut() {
            if attr.is_desynchronized() {
                out.push(attr.clone());
                attr.mark_synchronized();
            }
        }
        out
    }
}

#[cfg(test)]
mod sync_all_tests {
    use super::*;

    #[test]
    fn sync_all_returns_every_attribute_even_already_synchronized() {
        let mut map = AttributeMap::default_for_player();
        let total = map.attrs.len();
        // Simule une boucle de tick qui a déjà consommé les drapeaux.
        let _ = map.drain_desync();
        assert!(map.drain_desync().is_empty());
        let all = map.sync_all();
        assert_eq!(all.len(), total);
        assert!(all.iter().any(|a| a.id == ids::HUNGER));
        assert!(map.drain_desync().is_empty());
    }
}

// ── Hunger management — port de `HungerManager.php` ──

/// Épuisement consommé par point de saturation ou de faim (PMMP
/// `HungerManager::exhaust`).
const EXHAUSTION_PER_FOOD_POINT: f32 = 4.0;

/// Port de `HungerManager.php` : faim, saturation, épuisement, régénération et famine.
#[derive(Debug, Clone)]
pub struct HungerManager {
    /// PMMP `setEnabled` : faux hors survie/aventure.
    pub enabled: bool,
    /// Compteur de soin ou de famine, 0..80 (`foodTickTimer`) : il n'avance que pendant que le joueur peut
    /// guérir (faim ≥ 18 et santé incomplète) ou qu'il meurt de faim, et repart de zéro sinon.
    pub food_tick_timer: i32,
    /// Compteur libre des soins de la difficulté paisible (PMMP : `foodTickTimer` modulo 10 et 20).
    pub peaceful_timer: i32,
}

/// Ce que demande un tick de faim ; le joueur l'applique (PMMP appelle `heal`/`attack` sur
/// l'entité depuis `HungerManager::tick`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HungerTick {
    /// Soin de saturation (`EntityRegainHealthEvent::CAUSE_SATURATION`).
    pub heal: f32,
    /// Épuisement à appliquer après un soin réussi (6.0, `CAUSE_HEALTH_REGEN`).
    pub exhaust_after_heal: f32,
    /// Dégâts de famine (`CAUSE_STARVATION`, 1).
    pub starve: bool,
    /// Faim ≤ 6 : le joueur ne peut plus sprinter.
    pub stop_sprint: bool,
}

impl HungerManager {
    pub fn new() -> Self {
        Self {
            enabled: true,
            food_tick_timer: 0,
            peaceful_timer: 0,
        }
    }

    /// `HungerManager::setFood`. Le compteur de soin n'est pas remis à zéro ici comme chez PMMP : il repart de
    /// lui-même quand la faim passe sous 18 (`tick`).
    pub fn set_food(&mut self, attrs: &mut AttributeMap, new: f32) {
        attrs.must_get_mut(ids::HUNGER).set_value(new, true);
    }

    /// `HungerManager::addFood`.
    pub fn add_food(&mut self, attrs: &mut AttributeMap, amount: f32) {
        let a = attrs.must_get(ids::HUNGER);
        let v = (a.current_value + amount).min(a.max_value).max(a.min_value);
        self.set_food(attrs, v);
    }

    /// `HungerManager::addSaturation` (bornée par la faim, `fit`).
    ///
    /// BDS 1.26.66.1 annonce cette borne : après un repas, le maximum de l'attribut (Max et DefaultMax) vaut la
    /// faim (18 après une miche de pain à 13, `survie-vie/faim-et-repas`). La faim qui baisse ne le change pas.
    pub fn add_saturation(&self, attrs: &mut AttributeMap, amount: f32) {
        let sat = attrs.must_get(ids::SATURATION).current_value;
        let food = attrs.must_get(ids::HUNGER).current_value;
        let attr = attrs.must_get_mut(ids::SATURATION);
        if (attr.max_value - food).abs() > f32::EPSILON {
            attr.max_value = food;
            attr.desynchronized = true;
        }
        attr.set_value((sat + amount).min(food), true);
    }

    /// `HungerManager::exhaust` : chaque tranche de 4.0 retire 1 de saturation, sinon 1 de faim.
    pub fn exhaust(&mut self, attrs: &mut AttributeMap, amount: f32) {
        if !self.enabled {
            return;
        }
        let mut exhaustion = attrs.must_get(ids::EXHAUSTION).current_value + amount;
        while exhaustion >= EXHAUSTION_PER_FOOD_POINT {
            exhaustion -= EXHAUSTION_PER_FOOD_POINT;
            let saturation = attrs.must_get(ids::SATURATION).current_value;
            if saturation > 0.0 {
                attrs
                    .must_get_mut(ids::SATURATION)
                    .set_value((saturation - 1.0).max(0.0), true);
            } else {
                let food = attrs.must_get(ids::HUNGER).current_value;
                if food > 0.0 {
                    self.set_food(attrs, (food - 1.0).max(0.0));
                }
            }
        }
        attrs
            .must_get_mut(ids::EXHAUSTION)
            .set_value(exhaustion, true);
    }

    /// `HungerManager::tick`, une fois par tick de jeu. `health` : santé exacte du joueur (PMMP
    /// `getHealth`, pas la valeur arrondie de l'attribut). `difficulty` : 0 paisible … 3
    /// difficile. `natural_regeneration` : règle `naturalRegeneration` (les soins de saturation,
    /// comme vanilla ; PMMP n'a pas de règles de jeu).
    ///
    /// Minuteur du soin comme BDS 1.26.66.1, qui suit Java (`FoodData::tick`) et non PMMP : il n'avance que
    /// pendant que le joueur peut guérir et repart de zéro sinon. Relevé sur le banc de parité (sonde à
    /// reconnexions et redémarrage) : premier soin 80 ticks après des dégâts reçus en pleine santé, 80 ticks
    /// après l'arrivée d'un joueur blessé, 80 ticks après un repas qui ramène la faim à 18 ou plus ; pas de soin
    /// rapide de Java quand la saturation reste (un point toutes les 4 s à faim 20).
    pub fn tick(
        &mut self,
        attrs: &mut AttributeMap,
        health: f32,
        difficulty: i32,
        natural_regeneration: bool,
    ) -> HungerTick {
        let mut out = HungerTick::default();
        if !self.enabled || health <= 0.0 {
            return out;
        }
        let max_health = attrs.must_get(ids::HEALTH).max_value;
        let mut food = attrs.must_get(ids::HUNGER).current_value;
        let max_food = attrs.must_get(ids::HUNGER).max_value;

        self.peaceful_timer = (self.peaceful_timer + 1) % 80;
        if difficulty == 0 && self.peaceful_timer % 10 == 0 {
            if food < max_food {
                self.add_food(attrs, 1.0);
                food = attrs.must_get(ids::HUNGER).current_value;
            }
            if self.peaceful_timer % 20 == 0 && health < max_health && natural_regeneration {
                out.heal += 1.0;
            }
        }

        if natural_regeneration && food >= 18.0 && health < max_health {
            self.food_tick_timer += 1;
            if self.food_tick_timer >= 80 {
                self.food_tick_timer = 0;
                out.heal += 1.0;
                out.exhaust_after_heal = 6.0;
            }
        } else if food <= 0.0 {
            self.food_tick_timer += 1;
            if self.food_tick_timer >= 80 {
                self.food_tick_timer = 0;
                out.starve = (difficulty == 1 && health > 10.0)
                    || (difficulty == 2 && health > 1.0)
                    || difficulty == 3;
            }
        } else {
            self.food_tick_timer = 0;
        }

        out.stop_sprint = food <= 6.0;
        out
    }
}

impl Default for HungerManager {
    fn default() -> Self {
        Self::new()
    }
}

// ── Experience management — port de `ExperienceManager.php` (simplifié) ──

/// Port partiel de `ExperienceManager.php`. Level + progress (0..1).
/// La formule PMMP pour xp-to-next-level est :
///   level < 16 : 2*level + 7
///   level < 31 : 5*level - 38
///   level >= 31: 9*level - 158
#[derive(Debug, Clone)]
pub struct ExperienceManager;

impl ExperienceManager {
    /// XP requis pour passer du niveau `level` au `level+1`.
    pub fn xp_to_next_level(level: i32) -> i32 {
        if level < 16 {
            2 * level + 7
        } else if level < 31 {
            5 * level - 38
        } else {
            9 * level - 158
        }
    }

    /// Ajoute `amount` XP à un joueur. Met à jour level + progress.
    /// Retourne le nouveau (level, progress).
    pub fn add_xp(attrs: &mut AttributeMap, amount: i32) -> (i32, f32) {
        if amount <= 0 {
            let lvl = attrs.must_get(ids::EXPERIENCE_LEVEL).current_value as i32;
            let p = attrs.must_get(ids::EXPERIENCE).current_value;
            return (lvl, p);
        }
        let mut level = attrs.must_get(ids::EXPERIENCE_LEVEL).current_value as i32;
        let mut progress = attrs.must_get(ids::EXPERIENCE).current_value;
        let mut xp_left = amount;
        loop {
            let to_next = Self::xp_to_next_level(level) as f32;
            let current_xp = progress * to_next;
            let remaining_for_level = (to_next - current_xp).ceil() as i32;
            if xp_left < remaining_for_level {
                progress = (current_xp + xp_left as f32) / to_next;
                break;
            }
            xp_left -= remaining_for_level;
            level += 1;
            progress = 0.0;
        }
        attrs
            .must_get_mut(ids::EXPERIENCE_LEVEL)
            .set_value(level as f32, true);
        attrs
            .must_get_mut(ids::EXPERIENCE)
            .set_value(progress, true);
        (level, progress)
    }

    /// Ajoute (ou retire, si négatif) des niveaux sans toucher à la progression, borné à [0, maximum de
    /// l'attribut] : PMMP `ExperienceManager::addXpLevels` / `subtractXpLevels`. Renvoie le nouveau niveau.
    pub fn add_levels(attrs: &mut AttributeMap, levels: i32) -> i32 {
        let attr = attrs.must_get_mut(ids::EXPERIENCE_LEVEL);
        let max = attr.max_value as i32;
        let level = (attr.current_value as i32)
            .saturating_add(levels)
            .clamp(0, max);
        attr.set_value(level as f32, true);
        level
    }

    pub fn remove_xp(attrs: &mut AttributeMap, amount: i32) -> (i32, f32) {
        if amount <= 0 {
            let lvl = attrs.must_get(ids::EXPERIENCE_LEVEL).current_value as i32;
            let p = attrs.must_get(ids::EXPERIENCE).current_value;
            return (lvl, p);
        }
        let mut level = attrs.must_get(ids::EXPERIENCE_LEVEL).current_value as i32;
        let mut progress = attrs.must_get(ids::EXPERIENCE).current_value;
        let mut xp_left = amount;
        loop {
            let to_curr = Self::xp_to_next_level((level - 1).max(0)) as f32;
            let current_xp = progress * Self::xp_to_next_level(level) as f32;
            if xp_left as f32 <= current_xp {
                progress -= xp_left as f32 / Self::xp_to_next_level(level) as f32;
                if progress < 0.0 {
                    progress = 0.0;
                }
                break;
            }
            xp_left -= current_xp as i32;
            level -= 1;
            if level < 0 {
                level = 0;
                progress = 0.0;
                break;
            }
            progress = 1.0 - (1.0 / to_curr);
        }
        attrs
            .must_get_mut(ids::EXPERIENCE_LEVEL)
            .set_value(level as f32, true);
        attrs
            .must_get_mut(ids::EXPERIENCE)
            .set_value(progress.clamp(0.0, 1.0), true);
        (level, progress)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_player_attrs_set() {
        let attrs = AttributeMap::default_for_player();
        assert_eq!(attrs.must_get(ids::HEALTH).current_value, 20.0);
        assert_eq!(attrs.must_get(ids::HUNGER).current_value, 20.0);
        assert_eq!(attrs.must_get(ids::SATURATION).current_value, 5.0);
        assert_eq!(attrs.must_get(ids::MOVEMENT_SPEED).current_value, 0.1);
    }

    #[test]
    fn exhaust_decrements_saturation_first_then_hunger() {
        let mut mgr = HungerManager::new();
        let mut attrs = AttributeMap::default_for_player();
        mgr.exhaust(&mut attrs, 4.0);
        assert_eq!(attrs.must_get(ids::SATURATION).current_value, 4.0);
        assert_eq!(attrs.must_get(ids::HUNGER).current_value, 20.0);
        // Sous le palier : rien n'est consommé, l'épuisement s'accumule.
        mgr.exhaust(&mut attrs, 3.5);
        assert_eq!(attrs.must_get(ids::SATURATION).current_value, 4.0);
        // drain saturation puis faim
        for _ in 0..10 {
            mgr.exhaust(&mut attrs, 4.0);
        }
        assert_eq!(attrs.must_get(ids::SATURATION).current_value, 0.0);
        assert!(attrs.must_get(ids::HUNGER).current_value < 20.0);
    }

    /// BDS : après un repas, le maximum de la saturation vaut la faim (miche de pain mangée à 13 de faim).
    #[test]
    fn eating_caps_saturation_maximum_at_food() {
        let mut mgr = HungerManager::new();
        let mut attrs = AttributeMap::default_for_player();
        mgr.set_food(&mut attrs, 13.0);
        attrs.must_get_mut(ids::SATURATION).set_value(0.0, true);
        mgr.add_food(&mut attrs, 5.0);
        mgr.add_saturation(&mut attrs, 6.0);
        let sat = attrs.must_get(ids::SATURATION);
        assert_eq!((sat.current_value, sat.max_value), (6.0, 18.0));
    }

    #[test]
    fn hunger_tick_regenerates_every_80_ticks_when_fed() {
        let mut mgr = HungerManager::new();
        let mut attrs = AttributeMap::default_for_player();
        let heals: Vec<usize> = (1..=160)
            .filter(|_| mgr.tick(&mut attrs, 15.0, 2, true).heal > 0.0)
            .collect();
        assert_eq!(heals, vec![80, 160]);
        // Règle naturalRegeneration fausse : aucun soin.
        assert!((1..=160).all(|_| mgr.tick(&mut attrs, 15.0, 2, false).heal == 0.0));
    }

    #[test]
    fn starvation_depends_on_difficulty() {
        let mut attrs = AttributeMap::default_for_player();
        let mut mgr = HungerManager::new();
        mgr.set_food(&mut attrs, 0.0);
        let starved = |mgr: &mut HungerManager, attrs: &mut AttributeMap, health, d| {
            (0..80).any(|_| mgr.tick(attrs, health, d, true).starve)
        };
        // Facile : pas sous 10 ; normal : jusqu'à 1 ; difficile : toujours.
        assert!(!starved(&mut mgr, &mut attrs, 10.0, 1));
        assert!(starved(&mut mgr, &mut attrs, 10.0, 2));
        assert!(!starved(&mut mgr, &mut attrs, 1.0, 2));
        assert!(starved(&mut mgr, &mut attrs, 1.0, 3));
    }

    /// BDS 1.26.66.1 : le minuteur ne tourne pas en pleine santé (soin 80 ticks après les dégâts) et repart de
    /// zéro quand la faim passe sous 18.
    #[test]
    fn regeneration_timer_waits_for_damage_and_food() {
        let mut attrs = AttributeMap::default_for_player();
        let mut mgr = HungerManager::new();
        assert!((0..200).all(|_| mgr.tick(&mut attrs, 20.0, 2, true).heal == 0.0));
        let first = (1..=80).find(|_| mgr.tick(&mut attrs, 15.0, 2, true).heal > 0.0);
        assert_eq!(first, Some(80));
        (0..40).for_each(|_| {
            mgr.tick(&mut attrs, 15.0, 2, true);
        });
        mgr.set_food(&mut attrs, 17.0);
        mgr.tick(&mut attrs, 15.0, 2, true);
        mgr.set_food(&mut attrs, 20.0);
        let first = (1..=80).find(|_| mgr.tick(&mut attrs, 15.0, 2, true).heal > 0.0);
        assert_eq!(first, Some(80));
    }

    #[test]
    fn xp_to_next_level_matches_pmmp() {
        assert_eq!(ExperienceManager::xp_to_next_level(0), 7);
        assert_eq!(ExperienceManager::xp_to_next_level(15), 37);
        assert_eq!(ExperienceManager::xp_to_next_level(16), 42);
        assert_eq!(ExperienceManager::xp_to_next_level(30), 112);
        assert_eq!(ExperienceManager::xp_to_next_level(31), 121);
    }

    #[test]
    fn add_xp_levels_up() {
        let mut attrs = AttributeMap::default_for_player();
        let (lvl, _) = ExperienceManager::add_xp(&mut attrs, 7);
        assert_eq!(lvl, 1);
    }
}
