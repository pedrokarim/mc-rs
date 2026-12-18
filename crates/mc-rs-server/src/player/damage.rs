//! Source de dégâts et modificateurs, port de PMMP `EntityDamageEvent`,
//! `EntityDamageByEntityEvent`, `EntityDamageByChildEntityEvent`, `EntityDamageByBlockEvent`,
//! puis des calculs de `Living::applyDamageModifiers` et `Human::applyDamageModifiers`.
//!
//! Tout ce qui est ici est pur (pas d'accès à la connexion) pour être testé contre les formules
//! de PMMP ; l'application au joueur est dans `connection/health.rs`.

use rand::Rng;

pub use crate::event::entity::DamageCause;

/// PMMP `Living::DEFAULT_KNOCKBACK_FORCE` et `DEFAULT_KNOCKBACK_VERTICAL_LIMIT`.
pub const DEFAULT_KNOCKBACK_FORCE: f32 = 0.4;
pub const DEFAULT_KNOCKBACK_VERTICAL_LIMIT: f32 = 0.4;
/// PMMP `EntityDamageEvent::$attackCooldown` par défaut (ticks).
pub const DEFAULT_ATTACK_COOLDOWN: i32 = 10;

/// Chaque niveau de Faiblesse multiplie les dégâts et le bonus d'enchantement par 0,8.
pub(super) fn weakness_damage_multiplier(level: u32) -> f32 {
    0.8_f32.powf(level as f32)
}

/// PMMP `EntityDamageEvent::MODIFIER_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DamageModifier {
    Armor,
    Strength,
    Weakness,
    Resistance,
    Absorption,
    ArmorEnchantments,
    Critical,
    Totem,
    WeaponEnchantments,
    PreviousDamageCooldown,
    ArmorHelmet,
    /// Bonus du coup écrasant de la masse, Densité comprise (`mace::smash_bonus`).
    Smash,
}

/// Qui frappe : un joueur ou un mob (PMMP : le `damager` d'un `EntityDamageByEntityEvent`).
#[derive(Debug, Clone, PartialEq)]
pub enum AttackerKind {
    Player {
        name: String,
    },
    Mob {
        actor_type: String,
    },
    /// Fusée d'artifice (message `death.attack.fireworks`).
    Firework,
    /// Entité qui n'est pas un être vivant : TNT amorcée, bloc qui tombe.
    Object {
        actor_type: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attacker {
    pub runtime_id: u64,
    pub position: [f32; 3],
    pub kind: AttackerKind,
}

impl Attacker {
    /// Nom affiché dans un message de mort : nom du joueur, ou clé de traduction du mob
    /// (`%entity.zombie.name`, que le client traduit).
    pub fn display_name(&self) -> String {
        match &self.kind {
            AttackerKind::Player { name } => name.clone(),
            AttackerKind::Mob { actor_type } => {
                format!(
                    "%entity.{}.name",
                    actor_type.strip_prefix("minecraft:").unwrap_or(actor_type)
                )
            }
            AttackerKind::Firework => "%entity.fireworks_rocket.name".to_string(),
            AttackerKind::Object { actor_type } => format!(
                "%entity.{}.name",
                actor_type.strip_prefix("minecraft:").unwrap_or(actor_type)
            ),
        }
    }

    pub fn is_living(&self) -> bool {
        !matches!(
            self.kind,
            AttackerKind::Firework | AttackerKind::Object { .. }
        )
    }
}

/// Projectile intermédiaire (PMMP `EntityDamageByChildEntityEvent::getChild`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChildProjectile {
    pub is_trident: bool,
    /// Mouvement du projectile au moment du coup : sert au recul (PMMP `Living::attack`).
    pub motion: [f32; 3],
}

/// Événement de dégâts (PMMP `EntityDamageEvent` et ses sous-classes).
#[derive(Debug, Clone)]
pub struct DamageSource {
    pub cause: DamageCause,
    base: f32,
    modifiers: Vec<(DamageModifier, f32)>,
    pub knockback: f32,
    pub vertical_knockback_limit: f32,
    /// Level of the Knockback enchantment of the weapon that hit a player, added to the hit's knockback
    /// ([`enchanted_knockback`]).
    pub knockback_enchantment: u8,
    pub attack_cooldown: i32,
    pub attacker: Option<Attacker>,
    pub child: Option<ChildProjectile>,
    /// Point d'où vient un coup sans attaquant ni projectile (impact d'une potion jetée) : le recul part à
    /// l'opposé.
    pub knockback_from: Option<[f32; 3]>,
    /// Hit without a direction that knocks straight up: the instant effect of a lingering cloud (BDS 1.26.70.3,
    /// `nuages/persistant-degats`: SetActorMotion (0, 0.4, 0) at each hurt, the player beside the cloud too).
    pub knockback_up: bool,
    /// Bloc responsable (`EntityDamageByBlockEvent`), nom `minecraft:…`.
    pub block: Option<&'static str>,
    /// Bloc tombé (`FallingBlock`) : vrai pour une enclume.
    pub falling_anvil: bool,
    /// Coup qui désactive le bouclier paré : hache en main (Allay `shouldDisableShield`).
    pub disables_shield: bool,
    /// Coup paré par un bouclier (annulé aussi) : ni feu ni recul de Frappe.
    pub blocked_by_shield: bool,
    /// Part de la réduction d'armure retirée par Brèche (`mace::breach`).
    pub armor_breach: f32,
    pub cancelled: bool,
}

impl DamageSource {
    /// `new EntityDamageEvent($entity, $cause, $damage)`.
    pub fn new(cause: DamageCause, base: f32) -> Self {
        Self {
            cause,
            base,
            modifiers: Vec::new(),
            knockback: DEFAULT_KNOCKBACK_FORCE,
            vertical_knockback_limit: DEFAULT_KNOCKBACK_VERTICAL_LIMIT,
            attack_cooldown: DEFAULT_ATTACK_COOLDOWN,
            attacker: None,
            child: None,
            knockback_from: None,
            knockback_up: false,
            knockback_enchantment: 0,
            block: None,
            falling_anvil: false,
            disables_shield: false,
            blocked_by_shield: false,
            armor_breach: 0.0,
            cancelled: false,
        }
    }

    /// `new EntityDamageByEntityEvent(...)` : `addAttackerModifiers` lit Force et Faiblesse de
    /// l'attaquant, passées en niveaux (0 = absent).
    pub fn by_entity(
        attacker: Attacker,
        cause: DamageCause,
        base: f32,
        strength_level: u32,
        weakness_level: u32,
    ) -> Self {
        let mut s = Self::new(cause, base);
        if attacker.is_living() {
            if strength_level > 0 {
                s.set_modifier(DamageModifier::Strength, base * 0.3 * strength_level as f32);
            }
            if weakness_level > 0
                && matches!(cause, DamageCause::EntityAttack | DamageCause::MaceSmash)
            {
                // BDS 1.26.66.1 (`cx-enchant-weakness-bds`) : chaque niveau applique
                // dégâts × 0,8 − 0,5. Le plancher à zéro intervient après les bonus.
                s.set_modifier(
                    DamageModifier::Weakness,
                    (base + 2.5) * (weakness_damage_multiplier(weakness_level) - 1.0),
                );
            }
        }
        s.attacker = Some(attacker);
        s
    }

    /// `new EntityDamageByChildEntityEvent(...)` : un projectile tiré par `attacker`.
    pub fn by_child(attacker: Option<Attacker>, child: ChildProjectile, base: f32) -> Self {
        let mut s = Self::new(DamageCause::Projectile, base);
        s.attacker = attacker;
        s.child = Some(child);
        s
    }

    /// `new EntityDamageByBlockEvent(...)`.
    pub fn by_block(block: &'static str, cause: DamageCause, base: f32) -> Self {
        let mut s = Self::new(cause, base);
        s.block = Some(block);
        s
    }

    pub fn base_damage(&self) -> f32 {
        self.base
    }

    pub fn set_base_damage(&mut self, base: f32) {
        self.base = base;
    }

    /// `setModifier` : remplace la valeur d'un modificateur déjà posé.
    pub fn set_modifier(&mut self, kind: DamageModifier, value: f32) {
        match self.modifiers.iter_mut().find(|(k, _)| *k == kind) {
            Some(entry) => entry.1 = value,
            None => self.modifiers.push((kind, value)),
        }
    }

    pub fn modifier(&self, kind: DamageModifier) -> f32 {
        self.modifiers
            .iter()
            .find(|(k, _)| *k == kind)
            .map_or(0.0, |(_, v)| *v)
    }

    /// `getFinalDamage` : base plus modificateurs, jamais négatif.
    pub fn final_damage(&self) -> f32 {
        (self.base + self.modifiers.iter().map(|(_, v)| v).sum::<f32>()).max(0.0)
    }

    /// `canBeReducedByArmor`.
    pub fn can_be_reduced_by_armor(&self) -> bool {
        self.cause.reduced_by_armor()
    }

    pub fn is_fire(&self) -> bool {
        matches!(
            self.cause,
            DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava
        )
    }

    pub fn is_explosion(&self) -> bool {
        matches!(
            self.cause,
            DamageCause::BlockExplosion | DamageCause::EntityExplosion
        )
    }
}

/// Enchantements de protection, PMMP `ProtectionEnchantment` (`typeModifier`, causes visées).
fn protection_type_modifier(kind: crate::enchantments::EnchantmentKind) -> Option<f32> {
    use crate::enchantments::EnchantmentKind as E;
    Some(match kind {
        E::Protection => 0.75,
        E::FireProtection => 1.25,
        E::FeatherFalling => 2.5,
        E::BlastProtection => 1.5,
        E::ProjectileProtection => 1.5,
        _ => return None,
    })
}

fn protection_applies(kind: crate::enchantments::EnchantmentKind, cause: DamageCause) -> bool {
    use crate::enchantments::EnchantmentKind as E;
    match kind {
        E::Protection => true,
        E::FireProtection => matches!(
            cause,
            DamageCause::Fire | DamageCause::FireTick | DamageCause::Lava
        ),
        E::FeatherFalling => cause == DamageCause::Fall,
        E::BlastProtection => matches!(
            cause,
            DamageCause::BlockExplosion | DamageCause::EntityExplosion
        ),
        E::ProjectileProtection => cause == DamageCause::Projectile,
        _ => false,
    }
}

/// `ProtectionEnchantment::getProtectionFactor` : `floor((6 + niveau²) × typeModifier / 3)`.
pub fn protection_factor(kind: crate::enchantments::EnchantmentKind, level: u8) -> i32 {
    protection_type_modifier(kind).map_or(0, |m| {
        ((6.0 + f32::from(level).powi(2)) * m / 3.0).floor() as i32
    })
}

/// `Armor::getEnchantmentProtectionFactor` sommé sur les pièces portées. `enchants` : pour chaque
/// pièce, ses enchantements (type, niveau).
pub fn armor_epf(
    pieces: &[Vec<(crate::enchantments::EnchantmentKind, u8)>],
    cause: DamageCause,
) -> i32 {
    pieces
        .iter()
        .flatten()
        .filter(|(kind, _)| protection_applies(*kind, cause))
        .map(|(kind, level)| protection_factor(*kind, *level))
        .sum()
}

/// Part des dégâts retirée par l'effet Résistance de niveau `level` (PMMP `Living::applyDamageModifiers` : 20 % par
/// niveau, tout à partir du niveau 5), sauf pour le vide et `/kill`. Vaut pour les joueurs comme pour les mobs.
pub fn resistance_share(level: u32, cause: DamageCause) -> f32 {
    if level == 0 || cause == DamageCause::Void || cause == DamageCause::Suicide {
        return 0.0;
    }
    (0.2 * level as f32).min(1.0)
}

/// Ce que `applyDamageModifiers` lit sur la cible.
#[derive(Debug, Clone, Default)]
pub struct DefenseState {
    /// Base du dernier coup encaissé (`lastDamageCause`), si `attackTime > 0`.
    pub last_damage_base_in_cooldown: Option<f32>,
    pub armor_points: u32,
    /// Robustesse totale des pièces portées (2 par pièce de diamant, 3 par pièce de netherite).
    pub armor_toughness: u32,
    /// Niveau de Résistance (0 = absent).
    pub resistance_level: u32,
    /// EPF total des pièces portées pour cette cause.
    pub armor_epf: i32,
    pub absorption: f32,
    pub wears_helmet: bool,
    pub health: f32,
    /// Totem d'immortalité en main principale ou secondaire (`Human::applyDamageModifiers`).
    pub holds_totem: bool,
}

/// Tirage `mt_rand(50, 100) / 100` de la réduction par enchantements.
pub fn epf_roll(rng: &mut impl Rng) -> f32 {
    rng.gen_range(50..=100) as f32 / 100.0
}

/// `Living::applyDamageModifiers` puis la part `Human` (totem). Non appelé pour un suicide.
/// `roll` : tirage [`epf_roll`] (PMMP le tire même quand l'EPF est nul).
pub fn apply_damage_modifiers(source: &mut DamageSource, target: &DefenseState, roll: f32) {
    if let Some(last_base) = target.last_damage_base_in_cooldown {
        if last_base >= source.base_damage() {
            source.cancelled = true;
        }
        source.set_modifier(DamageModifier::PreviousDamageCooldown, -last_base);
    }
    if source.can_be_reduced_by_armor() {
        // Java `CombatRules::getDamageAfterAbsorb`, que suit BDS 1.26.66.1 : 7 points de /damage avec un casque de
        // fer (2 points d'armure) en perdent 0,112, 3 points de zombie avec un plastron de fer (6) en perdent 0,54
        // (santé relevée dans `survie-sauvegarde` et `survie-combat`). PMMP retire 4 % par point d'armure.
        let damage = source.final_damage();
        let reduced = crate::armor::armor_reduction_with_breach(
            damage,
            target.armor_points as f32,
            target.armor_toughness as f32,
            source.armor_breach,
        );
        source.set_modifier(DamageModifier::Armor, reduced - damage);
    }
    let cause = source.cause;
    let share = resistance_share(target.resistance_level, cause);
    if share > 0.0 {
        let v = -source.final_damage() * share;
        source.set_modifier(DamageModifier::Resistance, v);
    }

    let epf = (target.armor_epf.min(25) as f32 * roll).ceil().min(20.0);
    let v = -source.final_damage() * epf * 0.04;
    source.set_modifier(DamageModifier::ArmorEnchantments, v);

    let v = -target.absorption.min(source.final_damage());
    source.set_modifier(DamageModifier::Absorption, v);

    if cause == DamageCause::FallingBlock && target.wears_helmet {
        let v = -(source.final_damage() / 4.0);
        source.set_modifier(DamageModifier::ArmorHelmet, v);
    }

    if cause != DamageCause::Suicide && cause != DamageCause::Void && target.holds_totem {
        let compensation = target.health - source.final_damage() - 1.0;
        if compensation <= -1.0 {
            source.set_modifier(DamageModifier::Totem, compensation);
        }
    }
}

/// Dégâts d'une chute : partie entière de `chute - 3 - saut amélioré`. BDS 1.26.66.1 tronque là où PMMP
/// (`Living::calculateFallDamage`) arrondit au-dessus : envols de Charge venteuse de 12,36, 17,93 et 20,04
/// blocs, 9, 14 et 17 points (`cx-mace-windpig`). La chute s'additionne tick après tick à partir des
/// positions du client, en `f32` : une chute de 10 blocs pile vaut 9,999 999 ou 10,000 001, d'où l'arrondi
/// au millième (7 points, harnais `survie-vie/chute` de dev-docs/38-PARITE-BDS.md).
pub fn fall_damage(fall_distance: f32, jump_boost: f32) -> f32 {
    let blocks = (f64::from(fall_distance) * 1000.0).round() / 1000.0;
    (blocks - 3.0 - f64::from(jump_boost)).floor().max(0.0) as f32
}

/// `Living::knockBack` pour un joueur dont le serveur ne suit pas le mouvement (mouvement
/// courant pris nul) : `(x, z)` direction, `force`, `vertical_limit`. `None` si la direction est
/// nulle ou si la résistance au recul l'emporte (`roll` : tirage uniforme dans [0, 1)).
pub fn knockback_motion(
    dx: f32,
    dz: f32,
    force: f32,
    vertical_limit: f32,
    knockback_resistance: f32,
    current_motion: [f32; 3],
    roll: f32,
) -> Option<[f32; 3]> {
    let f = (dx * dx + dz * dz).sqrt();
    if f <= 0.0 {
        return None;
    }
    if roll <= knockback_resistance {
        return None;
    }
    let inv = 1.0 / f;
    let mut motion = [
        current_motion[0] / 2.0 + dx * inv * force,
        current_motion[1] / 2.0 + force,
        current_motion[2] / 2.0 + dz * inv * force,
    ];
    if motion[1] > vertical_limit {
        motion[1] = vertical_limit;
    }
    Some(motion)
}

/// [`knockback_motion`] of a hit without a direction ([`DamageSource::knockback_up`]): straight up.
pub fn knockup_motion(
    force: f32,
    vertical_limit: f32,
    knockback_resistance: f32,
    roll: f32,
) -> Option<[f32; 3]> {
    (roll > knockback_resistance).then_some([0.0, force.min(vertical_limit), 0.0])
}

/// Knockback of a player hit by a weapon with the Knockback enchantment, as BDS 1.26.70.3 gives it
/// (`reculs/coup-ignore-recul-1` and `-2`): a second knockback on top of the hit's own `base`, which it halves, of
/// 0.46 per level horizontally and 0.138 per level vertically, capped at 0.4. Level I from (-0.4, 0.4) gives
/// (-0.66, 0.338), level II (-1.12, 0.4).
pub fn enchanted_knockback(base: [f32; 3], dx: f32, dz: f32, level: u8) -> [f32; 3] {
    const HORIZONTAL_PER_LEVEL: f32 = 0.46;
    const VERTICAL_PER_LEVEL: f32 = 0.138;
    let f = (dx * dx + dz * dz).sqrt();
    let (x, z) = if f > 0.0 {
        (dx / f, dz / f)
    } else {
        (0.0, 0.0)
    };
    let level = f32::from(level);
    [
        base[0] / 2.0 + x * HORIZONTAL_PER_LEVEL * level,
        (base[1] / 2.0 + VERTICAL_PER_LEVEL * level).min(DEFAULT_KNOCKBACK_VERTICAL_LIMIT),
        base[2] / 2.0 + z * HORIZONTAL_PER_LEVEL * level,
    ]
}

/// `PlayerDeathEvent::deriveMessage`: translation key and parameters. The `starve` and
/// `freeze` keys (causes PMMP leaves to the generic message or does not know) are vanilla's.
pub fn death_message(name: &str, cause: Option<&DamageSource>) -> (String, Vec<String>) {
    let generic = || ("death.attack.generic".to_string(), vec![name.to_string()]);
    let Some(source) = cause else {
        return generic();
    };
    let one = |key: &str| (key.to_string(), vec![name.to_string()]);
    let two = |key: &str, other: String| (key.to_string(), vec![name.to_string(), other]);
    match source.cause {
        // shortcut: smash attack announced as an ordinary hit, BDS message never measured; to measure
        // with two players
        DamageCause::EntityAttack | DamageCause::MaceSmash => match &source.attacker {
            Some(a) if matches!(a.kind, AttackerKind::Player { .. }) => {
                two("death.attack.player", a.display_name())
            }
            Some(a) if a.is_living() => two("death.attack.mob", a.display_name()),
            _ => generic(),
        },
        DamageCause::Projectile => match (&source.attacker, &source.child) {
            (Some(a), Some(child)) if a.is_living() => {
                if child.is_trident {
                    two("death.attack.trident", a.display_name())
                } else {
                    two("death.attack.arrow", a.display_name())
                }
            }
            _ => generic(),
        },
        DamageCause::Suicide => generic(),
        DamageCause::Void => one("death.attack.outOfWorld"),
        DamageCause::Fall => {
            if source.final_damage() > 2.0 {
                one("death.fell.accident.generic")
            } else {
                one("death.attack.fall")
            }
        }
        DamageCause::Suffocation => one("death.attack.inWall"),
        DamageCause::Lava => one("death.attack.lava"),
        DamageCause::Fire => one("death.attack.onFire"),
        DamageCause::FireTick => one("death.attack.inFire"),
        DamageCause::Drowning => one("death.attack.drown"),
        DamageCause::Contact => {
            if source.block == Some("minecraft:cactus") {
                one("death.attack.cactus")
            } else {
                generic()
            }
        }
        DamageCause::BlockExplosion | DamageCause::EntityExplosion => match &source.attacker {
            Some(a) if a.kind == AttackerKind::Firework => one("death.attack.fireworks"),
            Some(a) if a.is_living() => two("death.attack.explosion.player", a.display_name()),
            // Exploding block without attacker (end crystal, bed, anchor): key measured on BDS 1.26.70.3 for the
            // crystal (`dragon/cristal-frappe`).
            None if source.cause == DamageCause::BlockExplosion => {
                one("death.attack.explosion.by.bed")
            }
            _ => one("death.attack.explosion"),
        },
        DamageCause::Magic => one("death.attack.magic"),
        DamageCause::FallingBlock => {
            if source.falling_anvil {
                one("death.attack.anvil")
            } else {
                one("death.attack.fallingBlock")
            }
        }
        DamageCause::Starvation => one("death.attack.starve"),
        DamageCause::Freezing => one("death.attack.freeze"),
        DamageCause::Wither => one("death.attack.wither"),
        // Key from the BDS 1.26.66.1 language file (`en_US.lang`).
        DamageCause::Lightning => one("death.attack.lightningBolt"),
        DamageCause::Custom => generic(),
    }
}

#[cfg(test)]
mod tests {
    /// The values BDS sends for a punch from two blocks east with Knockback I and II.
    #[test]
    fn enchanted_knockback_matches_bds() {
        let base = [-0.4, 0.4, 0.0];
        let one = super::enchanted_knockback(base, -2.0, 0.0, 1);
        assert!((one[0] + 0.66).abs() < 1e-6 && (one[1] - 0.338).abs() < 1e-6 && one[2] == 0.0);
        let two = super::enchanted_knockback(base, -2.0, 0.0, 2);
        assert!((two[0] + 1.12).abs() < 1e-6 && (two[1] - 0.4).abs() < 1e-6);
    }

    use super::*;
    use crate::enchantments::EnchantmentKind as E;

    /// Tirage d'enchantement maximal (`mt_rand` = 100).
    const MAX_ROLL: f32 = 1.0;

    fn defense() -> DefenseState {
        DefenseState {
            health: 20.0,
            ..Default::default()
        }
    }

    #[test]
    fn final_damage_sums_modifiers_and_clamps() {
        let mut s = DamageSource::new(DamageCause::Custom, 5.0);
        s.set_modifier(DamageModifier::Armor, -2.0);
        s.set_modifier(DamageModifier::Armor, -3.0);
        assert_eq!(s.final_damage(), 2.0);
        s.set_modifier(DamageModifier::Resistance, -10.0);
        assert_eq!(s.final_damage(), 0.0);
    }

    #[test]
    fn armor_absorbs_like_java_and_bds() {
        // Relevés de BDS : casque de fer (2) contre 7 points, plastron de fer (6) contre 3 points.
        for (armor, damage, expected) in [(2, 7.0, 6.888), (6, 3.0, 2.46)] {
            let mut s = DamageSource::new(DamageCause::EntityAttack, damage);
            let mut d = defense();
            d.armor_points = armor;
            apply_damage_modifiers(&mut s, &d, MAX_ROLL);
            assert!(
                (s.final_damage() - expected).abs() < 1e-4,
                "{armor} contre {damage}"
            );
        }
        // Diamant complet (20, robustesse 8) contre 10 : 20 - 10 / 4 = 17,5 points, 70 % retirés.
        let mut s = DamageSource::new(DamageCause::EntityAttack, 10.0);
        let mut d = defense();
        d.armor_points = 20;
        d.armor_toughness = 8;
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert!((s.final_damage() - 3.0).abs() < 1e-5);
    }

    #[test]
    fn fall_ignores_armor_but_not_feather_falling() {
        let mut s = DamageSource::new(DamageCause::Fall, 10.0);
        let mut d = defense();
        d.armor_points = 20;
        // Chute amortie IV : floor((6 + 16) × 2.5 / 3) = 18.
        d.armor_epf = armor_epf(&[vec![(E::FeatherFalling, 4)]], DamageCause::Fall);
        assert_eq!(d.armor_epf, 18);
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.modifier(DamageModifier::Armor), 0.0);
        // Tirage maximal : ceil(18 × 1.0) = 18 → -10 × 18 × 0.04.
        assert!((s.final_damage() - 2.8).abs() < 1e-5);
    }

    #[test]
    fn protection_factors_follow_pmmp() {
        assert_eq!(protection_factor(E::Protection, 4), 5); // floor(22 × 0.75 / 3)
        assert_eq!(protection_factor(E::FireProtection, 4), 9);
        assert_eq!(protection_factor(E::BlastProtection, 1), 3);
        assert_eq!(protection_factor(E::Sharpness, 5), 0);
        let pieces = vec![
            vec![(E::Protection, 4), (E::Unbreaking, 3)],
            vec![(E::FireProtection, 2)],
        ];
        assert_eq!(armor_epf(&pieces, DamageCause::EntityAttack), 5);
        assert_eq!(armor_epf(&pieces, DamageCause::Lava), 5 + 4);
    }

    #[test]
    fn epf_caps_at_20() {
        let mut s = DamageSource::new(DamageCause::EntityAttack, 10.0);
        let mut d = defense();
        d.armor_epf = 80;
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert!((s.final_damage() - 2.0).abs() < 1e-5);
    }

    #[test]
    fn resistance_and_absorption() {
        let mut s = DamageSource::new(DamageCause::Magic, 10.0);
        let mut d = defense();
        d.resistance_level = 2;
        d.absorption = 4.0;
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        // 10 × (1 - 0.4) = 6, puis absorption 4.
        assert!((s.modifier(DamageModifier::Resistance) + 4.0).abs() < 1e-5);
        assert_eq!(s.modifier(DamageModifier::Absorption), -4.0);
        assert!((s.final_damage() - 2.0).abs() < 1e-5);
        // Résistance V annule tout.
        let mut s = DamageSource::new(DamageCause::Fall, 10.0);
        d.resistance_level = 5;
        d.absorption = 0.0;
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.final_damage(), 0.0);
        // Le vide n'est pas réduit par Résistance.
        let mut s = DamageSource::new(DamageCause::Void, 10.0);
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.final_damage(), 10.0);
    }

    #[test]
    fn cooldown_cancels_weaker_hit_and_subtracts_previous() {
        let mut d = defense();
        d.last_damage_base_in_cooldown = Some(4.0);
        let mut weaker = DamageSource::new(DamageCause::EntityAttack, 3.0);
        apply_damage_modifiers(&mut weaker, &d, MAX_ROLL);
        assert!(weaker.cancelled);
        let mut stronger = DamageSource::new(DamageCause::EntityAttack, 7.0);
        apply_damage_modifiers(&mut stronger, &d, MAX_ROLL);
        assert!(!stronger.cancelled);
        assert_eq!(stronger.final_damage(), 3.0);
    }

    #[test]
    fn totem_leaves_one_health() {
        let mut d = defense();
        d.health = 5.0;
        d.holds_totem = true;
        let mut s = DamageSource::new(DamageCause::EntityAttack, 12.0);
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.modifier(DamageModifier::Totem), -8.0);
        assert_eq!(s.final_damage(), 4.0);
        // Pas de totem contre le vide.
        let mut s = DamageSource::new(DamageCause::Void, 12.0);
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.modifier(DamageModifier::Totem), 0.0);
        // Coup non mortel : rien.
        let mut s = DamageSource::new(DamageCause::EntityAttack, 2.0);
        apply_damage_modifiers(&mut s, &d, MAX_ROLL);
        assert_eq!(s.modifier(DamageModifier::Totem), 0.0);
    }

    #[test]
    fn strength_and_weakness_attacker_modifiers() {
        let attacker = Attacker {
            runtime_id: 1,
            position: [0.0; 3],
            kind: AttackerKind::Player { name: "A".into() },
        };
        let s = DamageSource::by_entity(attacker.clone(), DamageCause::EntityAttack, 10.0, 2, 1);
        assert!((s.modifier(DamageModifier::Strength) - 6.0).abs() < 1e-5);
        assert!((s.modifier(DamageModifier::Weakness) + 2.5).abs() < 1e-5);
        let s = DamageSource::by_entity(attacker, DamageCause::Projectile, 10.0, 0, 1);
        assert_eq!(s.modifier(DamageModifier::Weakness), 0.0);
    }

    #[test]
    fn weakness_reduces_melee_damage_as_on_bds() {
        let attacker = Attacker {
            runtime_id: 1,
            position: [0.0; 3],
            kind: AttackerKind::Player { name: "A".into() },
        };
        for (base, expected) in [
            (1.0, [0.3, 0.0, 0.0, 0.0]),
            (5.0, [3.5, 2.3, 1.34, 0.572]),
            (8.0, [5.9, 4.22, 2.876, 1.8008]),
        ] {
            for (index, damage) in expected.into_iter().enumerate() {
                let source = DamageSource::by_entity(
                    attacker.clone(),
                    DamageCause::EntityAttack,
                    base,
                    0,
                    index as u32 + 1,
                );
                assert!((source.final_damage() - damage).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn fall_of_ten_blocks_costs_seven_points() {
        // Somme des déplacements d'une chute de 10 blocs envoyés par le client, en f32.
        let mut fall = 0.0f32;
        let mut y = 211.62f32;
        let mut vy = 0.0f32;
        while y - vy > 201.62 {
            let next = y + vy;
            fall -= next - y;
            y = next;
            vy = (vy - 0.08) * 0.98;
        }
        fall -= 201.62 - y;
        assert!((fall - 10.0).abs() < 1e-3);
        assert_eq!(fall_damage(fall, 0.0), 7.0);
        assert_eq!(fall_damage(9.9996, 0.0), 7.0);
        // Chutes après un envol de Charge venteuse, sur BDS.
        assert_eq!(fall_damage(12.3637, 0.0), 9.0);
        assert_eq!(fall_damage(17.9327, 0.0), 14.0);
        assert_eq!(fall_damage(20.04, 0.0), 17.0);
        assert_eq!(fall_damage(3.0, 0.0), 0.0);
        assert_eq!(fall_damage(10.0, 1.0), 6.0);
    }

    #[test]
    fn knockback_follows_living_knockback() {
        let m = knockback_motion(3.0, 4.0, 0.4, 0.4, 0.0, [0.0; 3], 0.5).unwrap();
        assert!((m[0] - 0.24).abs() < 1e-5);
        assert!((m[1] - 0.4).abs() < 1e-5);
        assert!((m[2] - 0.32).abs() < 1e-5);
        assert!(knockback_motion(0.0, 0.0, 0.4, 0.4, 0.0, [0.0; 3], 0.5).is_none());
    }

    #[test]
    fn death_messages_follow_pmmp() {
        let player = Attacker {
            runtime_id: 2,
            position: [0.0; 3],
            kind: AttackerKind::Player {
                name: "Alex".into(),
            },
        };
        let zombie = Attacker {
            runtime_id: 3,
            position: [0.0; 3],
            kind: AttackerKind::Mob {
                actor_type: "minecraft:zombie".into(),
            },
        };
        let s = DamageSource::by_entity(player.clone(), DamageCause::EntityAttack, 1.0, 0, 0);
        assert_eq!(
            death_message("Steve", Some(&s)),
            (
                "death.attack.player".into(),
                vec!["Steve".into(), "Alex".into()]
            )
        );
        let s = DamageSource::by_entity(zombie, DamageCause::EntityAttack, 1.0, 0, 0);
        assert_eq!(death_message("Steve", Some(&s)).1[1], "%entity.zombie.name");
        let s = DamageSource::by_child(
            Some(player),
            ChildProjectile {
                is_trident: true,
                motion: [0.0; 3],
            },
            8.0,
        );
        assert_eq!(death_message("Steve", Some(&s)).0, "death.attack.trident");
        let s = DamageSource::new(DamageCause::Fall, 2.0);
        assert_eq!(death_message("Steve", Some(&s)).0, "death.attack.fall");
        let s = DamageSource::new(DamageCause::Fall, 3.0);
        assert_eq!(
            death_message("Steve", Some(&s)).0,
            "death.fell.accident.generic"
        );
        let s = DamageSource::by_block("minecraft:cactus", DamageCause::Contact, 1.0);
        assert_eq!(death_message("Steve", Some(&s)).0, "death.attack.cactus");
        assert_eq!(death_message("Steve", None).0, "death.attack.generic");
    }
}
