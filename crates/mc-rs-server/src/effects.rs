//! Effets de potions — port sélectif de `.reference/PocketMine-MP/src/entity/effect/*`.
//!
//! Un effet = `EffectType` + durée + amplifier (0, 1, 2...) + visibility + is_ambient.
//! Les effets sont appliqués tick par tick par l'`EffectManager`. Certains sont
//! "instant" (applied une fois puis fini) — InstantHealth, InstantDamage.

/// Types d'effets vanilla PMMP (IDs réseau Bedrock).
/// Port de `src/entity/effect/VanillaEffects.php`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EffectKind {
    Speed = 1,
    Slowness = 2,
    Haste = 3,
    MiningFatigue = 4,
    Strength = 5,
    InstantHealth = 6,
    InstantDamage = 7,
    JumpBoost = 8,
    Nausea = 9,
    Regeneration = 10,
    Resistance = 11,
    FireResistance = 12,
    WaterBreathing = 13,
    Invisibility = 14,
    Blindness = 15,
    NightVision = 16,
    Hunger = 17,
    Weakness = 18,
    Poison = 19,
    Wither = 20,
    HealthBoost = 21,
    Absorption = 22,
    Saturation = 23,
    Levitation = 24,
    FatalPoison = 25,
    ConduitPower = 26,
    SlowFalling = 27,
    BadOmen = 28,
    HeroOfTheVillage = 29,
    Darkness = 30,
    // Identifiants 31 à 37 : Nukkit `Effect` ; 38 : relevé sur BDS 1.26.66 (`/effect … freezing`).
    TrialOmen = 31,
    WindCharged = 32,
    Weaving = 33,
    Oozing = 34,
    Infested = 35,
    RaidOmen = 36,
    BreathOfTheNautilus = 37,
    Freezing = 38,
}

impl EffectKind {
    /// Parse "minecraft:speed" / "speed" / un id numérique vers EffectKind.
    pub fn from_name_or_id(token: &str) -> Option<Self> {
        if let Ok(id) = token.parse::<u8>() {
            return Self::from_id(id);
        }
        let short = token
            .strip_prefix("minecraft:")
            .unwrap_or(token)
            .to_ascii_lowercase();
        match short.as_str() {
            "speed" => Some(Self::Speed),
            "slowness" => Some(Self::Slowness),
            "haste" => Some(Self::Haste),
            "mining_fatigue" => Some(Self::MiningFatigue),
            "strength" => Some(Self::Strength),
            "instant_health" | "healing" => Some(Self::InstantHealth),
            "instant_damage" | "harming" => Some(Self::InstantDamage),
            "jump_boost" | "jump" => Some(Self::JumpBoost),
            "nausea" | "confusion" => Some(Self::Nausea),
            "regeneration" => Some(Self::Regeneration),
            "resistance" | "damage_resistance" => Some(Self::Resistance),
            "fire_resistance" => Some(Self::FireResistance),
            "water_breathing" => Some(Self::WaterBreathing),
            "invisibility" => Some(Self::Invisibility),
            "blindness" => Some(Self::Blindness),
            "night_vision" => Some(Self::NightVision),
            "hunger" => Some(Self::Hunger),
            "weakness" => Some(Self::Weakness),
            "poison" => Some(Self::Poison),
            "wither" => Some(Self::Wither),
            "health_boost" => Some(Self::HealthBoost),
            "absorption" => Some(Self::Absorption),
            "saturation" => Some(Self::Saturation),
            "levitation" => Some(Self::Levitation),
            "fatal_poison" => Some(Self::FatalPoison),
            "conduit_power" => Some(Self::ConduitPower),
            "slow_falling" => Some(Self::SlowFalling),
            "bad_omen" => Some(Self::BadOmen),
            // `village_hero` : nom de l'énumération Effect de BDS.
            "hero_of_the_village" | "village_hero" => Some(Self::HeroOfTheVillage),
            "darkness" => Some(Self::Darkness),
            "trial_omen" => Some(Self::TrialOmen),
            "wind_charged" => Some(Self::WindCharged),
            "weaving" => Some(Self::Weaving),
            "oozing" => Some(Self::Oozing),
            "infested" => Some(Self::Infested),
            "raid_omen" => Some(Self::RaidOmen),
            "breath_of_the_nautilus" => Some(Self::BreathOfTheNautilus),
            "freezing" => Some(Self::Freezing),
            _ => None,
        }
    }

    pub fn from_id(id: u8) -> Option<Self> {
        match id {
            1 => Some(Self::Speed),
            2 => Some(Self::Slowness),
            3 => Some(Self::Haste),
            4 => Some(Self::MiningFatigue),
            5 => Some(Self::Strength),
            6 => Some(Self::InstantHealth),
            7 => Some(Self::InstantDamage),
            8 => Some(Self::JumpBoost),
            9 => Some(Self::Nausea),
            10 => Some(Self::Regeneration),
            11 => Some(Self::Resistance),
            12 => Some(Self::FireResistance),
            13 => Some(Self::WaterBreathing),
            14 => Some(Self::Invisibility),
            15 => Some(Self::Blindness),
            16 => Some(Self::NightVision),
            17 => Some(Self::Hunger),
            18 => Some(Self::Weakness),
            19 => Some(Self::Poison),
            20 => Some(Self::Wither),
            21 => Some(Self::HealthBoost),
            22 => Some(Self::Absorption),
            23 => Some(Self::Saturation),
            24 => Some(Self::Levitation),
            25 => Some(Self::FatalPoison),
            26 => Some(Self::ConduitPower),
            27 => Some(Self::SlowFalling),
            28 => Some(Self::BadOmen),
            29 => Some(Self::HeroOfTheVillage),
            30 => Some(Self::Darkness),
            31 => Some(Self::TrialOmen),
            32 => Some(Self::WindCharged),
            33 => Some(Self::Weaving),
            34 => Some(Self::Oozing),
            35 => Some(Self::Infested),
            36 => Some(Self::RaidOmen),
            37 => Some(Self::BreathOfTheNautilus),
            38 => Some(Self::Freezing),
            _ => None,
        }
    }

    pub fn id(&self) -> u8 {
        *self as u8
    }

    /// Clé de traduction du nom de l'effet : PMMP `VanillaEffectsInputs` (`KnownTranslationFactory::potion_*`,
    /// `effect_darkness`), paramètre de `commands.effect.success` chez BDS (`%potion.moveSpeed`).
    /// shortcut: slow_falling, bad_omen et hero_of_the_village manquent à PMMP ; leurs clés sont prises
    /// dans en_US.lang sans relevé BDS, à vérifier avec un /effect de chacun sur BDS.
    pub fn translation_key(&self) -> &'static str {
        match self {
            Self::Speed => "potion.moveSpeed",
            Self::Slowness => "potion.moveSlowdown",
            Self::Haste => "potion.digSpeed",
            Self::MiningFatigue => "potion.digSlowDown",
            Self::Strength => "potion.damageBoost",
            Self::InstantHealth => "potion.heal",
            Self::InstantDamage => "potion.harm",
            Self::JumpBoost => "potion.jump",
            Self::Nausea => "potion.confusion",
            Self::Regeneration => "potion.regeneration",
            Self::Resistance => "potion.resistance",
            Self::FireResistance => "potion.fireResistance",
            Self::WaterBreathing => "potion.waterBreathing",
            Self::Invisibility => "potion.invisibility",
            Self::Blindness => "potion.blindness",
            Self::NightVision => "potion.nightVision",
            Self::Hunger => "potion.hunger",
            Self::Weakness => "potion.weakness",
            Self::Poison | Self::FatalPoison => "potion.poison",
            Self::Wither => "potion.wither",
            Self::HealthBoost => "potion.healthBoost",
            Self::Absorption => "potion.absorption",
            Self::Saturation => "potion.saturation",
            Self::Levitation => "potion.levitation",
            Self::ConduitPower => "potion.conduitPower",
            Self::SlowFalling => "potion.slowFalling",
            Self::BadOmen => "effect.badOmen",
            Self::HeroOfTheVillage => "effect.villageHero",
            Self::Darkness => "effect.darkness",
        }
    }

    /// Liste de tous les noms vanilla d'effets — utilisée pour populer
    /// la SoftEnum d'autocomplétion `/effect`.
    pub fn all_names() -> &'static [&'static str] {
        &[
            "speed",
            "slowness",
            "haste",
            "mining_fatigue",
            "strength",
            "instant_health",
            "instant_damage",
            "jump_boost",
            "nausea",
            "regeneration",
            "resistance",
            "fire_resistance",
            "water_breathing",
            "invisibility",
            "blindness",
            "night_vision",
            "hunger",
            "weakness",
            "poison",
            "wither",
            "health_boost",
            "absorption",
            "saturation",
            "levitation",
            "fatal_poison",
            "conduit_power",
            "slow_falling",
            "bad_omen",
            "hero_of_the_village",
            "darkness",
            "trial_omen",
            "wind_charged",
            "weaving",
            "oozing",
            "infested",
            "raid_omen",
            "breath_of_the_nautilus",
            "freezing",
        ]
    }

    /// Effets "instantanés" qui ne s'appliquent qu'une fois au ajout.
    /// Port PMMP `InstantEffect::isInstantEffect()`.
    pub fn is_instant(&self) -> bool {
        matches!(self, Self::InstantHealth | Self::InstantDamage)
    }

    /// Retourne la couleur RGB de l'effet (utile pour les particules).
    /// PMMP `Effect::getColor()`.
    pub fn color(&self) -> (u8, u8, u8) {
        match self {
            Self::Speed => (124, 175, 198),
            Self::Slowness => (90, 108, 129),
            Self::Haste => (217, 192, 67),
            Self::MiningFatigue => (74, 66, 23),
            Self::Strength => (147, 36, 36),
            Self::InstantHealth => (248, 36, 35),
            Self::InstantDamage => (67, 10, 9),
            Self::JumpBoost => (34, 255, 76),
            Self::Nausea => (85, 29, 74),
            Self::Regeneration => (205, 92, 171),
            Self::Resistance => (153, 69, 58),
            Self::FireResistance => (228, 154, 58),
            Self::WaterBreathing => (46, 82, 153),
            Self::Invisibility => (127, 131, 146),
            Self::Blindness => (31, 31, 35),
            Self::NightVision => (31, 31, 161),
            Self::Hunger => (88, 118, 53),
            Self::Weakness => (72, 77, 72),
            Self::Poison => (78, 147, 49),
            Self::Wither => (53, 42, 39),
            Self::HealthBoost => (248, 125, 35),
            Self::Absorption => (36, 107, 251),
            Self::Saturation => (255, 0, 255),
            Self::Levitation => (206, 255, 255),
            Self::FatalPoison => (78, 147, 49),
            Self::ConduitPower => (29, 192, 213),
            Self::SlowFalling => (240, 240, 240),
            Self::BadOmen => (116, 129, 61),
            Self::HeroOfTheVillage => (68, 255, 68),
            Self::Darkness => (41, 39, 35),
            // shortcut: couleurs absentes de PMMP et de Nukkit (qui met 0), à reprendre quand une
            // potion de mc-rs portera l'un de ces effets.
            Self::TrialOmen
            | Self::WindCharged
            | Self::Weaving
            | Self::Oozing
            | Self::Infested
            | Self::RaidOmen
            | Self::BreathOfTheNautilus
            | Self::Freezing => (0, 0, 0),
        }
    }
}

impl EffectKind {
    /// Intervalle d'application en ticks (PMMP `Effect::getApplyInterval`), 0 = jamais appliqué.
    pub fn apply_interval(self, amplifier: u8) -> i32 {
        match self {
            Self::Regeneration => (50 >> amplifier.min(31)).max(1),
            Self::Poison | Self::FatalPoison => (25 >> amplifier.min(31)).max(1),
            Self::Wither => (40 >> amplifier.min(31)).max(1),
            Self::Hunger | Self::Levitation => 1,
            k if k.is_instant() => 1,
            _ => 0,
        }
    }

    /// Effet néfaste (PMMP `Effect::isBad`).
    /// `Effect::hasBubbles` : Obscurité, Dégâts et Soin instantanés n'ont pas de bulles.
    pub fn has_bubbles(self) -> bool {
        !matches!(
            self,
            Self::Darkness | Self::InstantDamage | Self::InstantHealth
        )
    }

    pub fn is_bad(self) -> bool {
        matches!(
            self,
            Self::Slowness
                | Self::MiningFatigue
                | Self::InstantDamage
                | Self::Nausea
                | Self::Blindness
                | Self::Hunger
                | Self::Weakness
                | Self::Poison
                | Self::Wither
                | Self::FatalPoison
                | Self::Darkness
                // Nukkit `Effect` : effets néfastes parmi les récents.
                | Self::WindCharged
                | Self::Weaving
                | Self::Oozing
                | Self::Infested
        )
    }
}

/// Instance d'un effet, PMMP `EffectInstance`.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectInstance {
    pub kind: EffectKind,
    /// Durée restante en ticks (20 par seconde) ; -1 = infini (`EffectInstance::isInfinite`).
    pub duration_ticks: i32,
    /// Amplificateur (0 = niveau I).
    pub amplifier: u8,
    pub visible: bool,
    pub ambient: bool,
}

impl EffectInstance {
    pub fn new(kind: EffectKind, duration_ticks: i32, amplifier: u8) -> Self {
        Self {
            kind,
            duration_ticks,
            amplifier,
            visible: true,
            ambient: false,
        }
    }

    /// Niveau affiché (1 pour l'amplificateur 0), PMMP `getEffectLevel`.
    pub fn effect_level(&self) -> u32 {
        u32::from(self.amplifier) + 1
    }

    pub fn is_infinite(&self) -> bool {
        self.duration_ticks < 0
    }
}

/// Ce que produit un tick, un ajout ou un retrait d'effet ; appliqué par le propriétaire (le
/// joueur) : PMMP fait ces appels directement sur l'entité depuis `applyEffect`, `add`, `remove`.
#[derive(Debug, Clone, PartialEq)]
pub enum EffectAction {
    /// Soin magique (Régénération, Soin instantané), `EntityRegainHealthEvent::CAUSE_MAGIC`.
    Heal(f32),
    /// Dégâts magiques (Poison, Wither, Dégâts instantanés).
    Damage { amount: f32, fatal_poison: bool },
    /// Épuisement (Faim).
    Exhaust(f32),
    /// Saturation : nourriture `+niveau`, saturation `+niveau × 2`.
    Feed { food: f32, saturation: f32 },
    /// L'effet a été ajouté : paquet MobEffect ADD/MODIFY et effets de bord (`Effect::add`).
    Added {
        effect: EffectInstance,
        replaced: Option<EffectInstance>,
    },
    /// L'effet a été retiré : paquet MobEffect REMOVE et effets de bord (`Effect::remove`).
    Removed(EffectInstance),
}

/// Effets d'une entité, port de PMMP `EffectManager` + `EffectCollection` (sans événements de
/// plugin pour l'instant).
#[derive(Debug, Clone, Default)]
pub struct EffectManager {
    effects: Vec<EffectInstance>,
}

impl EffectManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn all(&self) -> &[EffectInstance] {
        &self.effects
    }

    pub fn get(&self, kind: EffectKind) -> Option<&EffectInstance> {
        self.effects.iter().find(|e| e.kind == kind)
    }

    pub fn has(&self, kind: EffectKind) -> bool {
        self.get(kind).is_some()
    }

    /// Niveau de l'effet (0 = absent).
    pub fn level(&self, kind: EffectKind) -> u32 {
        self.get(kind).map_or(0, EffectInstance::effect_level)
    }

    /// `EffectCollection::canAdd` : refusé si l'existant est plus fort, ou aussi fort et plus long.
    pub fn can_add(&self, effect: &EffectInstance) -> bool {
        match self.get(effect.kind) {
            Some(old) => {
                !(effect.amplifier < old.amplifier
                    || (effect.amplifier == old.amplifier
                        && effect.duration_ticks < old.duration_ticks))
            }
            None => true,
        }
    }

    /// `EffectManager::add`. Renvoie l'action `Added` (avec l'effet remplacé, dont le
    /// propriétaire défait d'abord les effets de bord), ou `None` si refusé.
    pub fn add(&mut self, effect: EffectInstance) -> Option<EffectAction> {
        if !self.can_add(&effect) {
            return None;
        }
        let replaced = self
            .effects
            .iter()
            .position(|e| e.kind == effect.kind)
            .map(|i| self.effects.remove(i));
        self.effects.push(effect.clone());
        Some(EffectAction::Added { effect, replaced })
    }

    /// `EffectManager::remove`.
    pub fn remove(&mut self, kind: EffectKind) -> Option<EffectAction> {
        let i = self.effects.iter().position(|e| e.kind == kind)?;
        Some(EffectAction::Removed(self.effects.remove(i)))
    }

    /// `EffectCollection::clear`.
    pub fn clear(&mut self) -> Vec<EffectAction> {
        std::mem::take(&mut self.effects)
            .into_iter()
            .map(EffectAction::Removed)
            .collect()
    }

    /// `EffectManager::tick` : chaque effet dont l'intervalle tombe s'applique, puis la durée
    /// baisse ; un effet expiré est retiré. `health` sert à la condition du Poison (PMMP lit la
    /// vie de l'entité au moment de l'application).
    pub fn tick(&mut self, health: f32, max_health: f32) -> Vec<EffectAction> {
        let mut out = Vec::new();
        let mut expired = Vec::new();
        for e in &mut self.effects {
            let interval = e.kind.apply_interval(e.amplifier);
            if interval > 0 && e.duration_ticks % interval == 0 {
                apply_effect(e, health, max_health, 1.0, &mut out);
            }
            if !e.is_infinite() {
                e.duration_ticks -= 1;
                if e.duration_ticks <= 0 {
                    expired.push(e.kind);
                }
            }
        }
        for kind in expired {
            if let Some(a) = self.remove(kind) {
                out.push(a);
            }
        }
        out
    }
}

/// `Effect::applyEffect` des effets qui agissent sur la vie ou la faim. `potency` : facteur des
/// effets instantanés (potion jetée selon la distance, PMMP `SplashPotion::onHit`).
pub fn apply_effect(
    effect: &EffectInstance,
    health: f32,
    max_health: f32,
    potency: f32,
    out: &mut Vec<EffectAction>,
) {
    let level = effect.effect_level() as f32;
    let amp = u32::from(effect.amplifier).min(24);
    match effect.kind {
        EffectKind::Regeneration if health < max_health => out.push(EffectAction::Heal(1.0)),
        EffectKind::Poison if health > 1.0 => out.push(EffectAction::Damage {
            amount: 1.0,
            fatal_poison: false,
        }),
        EffectKind::FatalPoison => out.push(EffectAction::Damage {
            amount: 1.0,
            fatal_poison: true,
        }),
        EffectKind::Wither => out.push(EffectAction::Damage {
            amount: 1.0,
            fatal_poison: false,
        }),
        EffectKind::Hunger => out.push(EffectAction::Exhaust(0.1 * level)),
        EffectKind::Saturation => out.push(EffectAction::Feed {
            food: level,
            saturation: level * 2.0,
        }),
        EffectKind::InstantHealth if health < max_health => {
            out.push(EffectAction::Heal((4u32 << amp) as f32 * potency))
        }
        EffectKind::InstantDamage => out.push(EffectAction::Damage {
            amount: (6u32 << amp) as f32 * potency,
            fatal_poison: false,
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_stronger_replaces_and_weaker_is_refused() {
        let mut mgr = EffectManager::new();
        assert!(mgr
            .add(EffectInstance::new(EffectKind::Speed, 100, 0))
            .is_some());
        let action = mgr
            .add(EffectInstance::new(EffectKind::Speed, 50, 1))
            .unwrap();
        assert!(matches!(
            action,
            EffectAction::Added {
                replaced: Some(_),
                ..
            }
        ));
        assert!(mgr
            .add(EffectInstance::new(EffectKind::Speed, 500, 0))
            .is_none());
        // Même niveau, plus court : refusé ; plus long : accepté.
        assert!(mgr
            .add(EffectInstance::new(EffectKind::Speed, 10, 1))
            .is_none());
        assert!(mgr
            .add(EffectInstance::new(EffectKind::Speed, 60, 1))
            .is_some());
        assert_eq!(mgr.get(EffectKind::Speed).unwrap().duration_ticks, 60);
    }

    #[test]
    fn regeneration_ii_heals_every_25_ticks() {
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::Regeneration, 100, 1));
        let heals: usize = (0..100)
            .map(|_| {
                mgr.tick(10.0, 20.0)
                    .iter()
                    .filter(|a| matches!(a, EffectAction::Heal(_)))
                    .count()
            })
            .sum();
        // Durées 100, 75, 50, 25 (0 n'est jamais atteinte avant l'expiration).
        assert_eq!(heals, 4);
        assert!(!mgr.has(EffectKind::Regeneration));
    }

    #[test]
    fn poison_spares_last_health_point() {
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::Poison, 25, 0));
        assert!(mgr
            .tick(1.0, 20.0)
            .iter()
            .all(|a| !matches!(a, EffectAction::Damage { .. })));
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::Poison, 25, 0));
        assert!(mgr
            .tick(5.0, 20.0)
            .iter()
            .any(|a| matches!(a, EffectAction::Damage { .. })));
    }

    #[test]
    fn instant_effects_apply_once_then_expire() {
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::InstantDamage, 1, 1));
        let actions = mgr.tick(20.0, 20.0);
        assert!(actions.contains(&EffectAction::Damage {
            amount: 12.0,
            fatal_poison: false
        }));
        assert!(actions
            .iter()
            .any(|a| matches!(a, EffectAction::Removed(_))));
        assert!(!mgr.has(EffectKind::InstantDamage));
    }

    #[test]
    fn infinite_effects_never_expire() {
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::NightVision, -1, 0));
        for _ in 0..1000 {
            mgr.tick(20.0, 20.0);
        }
        assert!(mgr.has(EffectKind::NightVision));
    }
}
