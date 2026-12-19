//! Effets de potions — port sélectif de `.reference/PocketMine-MP/src/entity/effect/*`.
//!
//! Un effet = `EffectType` + durée + amplifier (0, 1, 2...) + visibility + is_ambient.
//! Effects are applied tick by tick by the `EffectManager`. Instant effects (InstantHealth, InstantDamage,
//! Saturation) act on every tick they last.

use mc_rs_proto::packets::world::MobEffect;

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
            "village_hero",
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

    /// Instant effects (PMMP `InstantEffect`, saturation included). They act on every tick they last, and `/effect`
    /// reads their duration in ticks (BDS 1.26.70.3, suite `commandes-effect`: `instant_health 20` heals for 20 ticks).
    pub fn is_instant(&self) -> bool {
        matches!(
            self,
            Self::InstantHealth | Self::InstantDamage | Self::Saturation
        )
    }

    /// Couleur RGB de l'effet (bulles, potions) : celles de dragonfly (`entity/effect/*.go`), qui sont
    /// celles de Bedrock (BDS 1.26.66.1 : potion jetable de poison 87A363, de dégâts A9656A) ; PMMP
    /// (`Effect::getColor`) garde les anciennes couleurs de Java, gardées ici pour le mauvais présage
    /// et le héros du village, absents de dragonfly.
    pub fn color(&self) -> (u8, u8, u8) {
        match self {
            Self::Speed => (51, 235, 255),
            Self::Slowness => (139, 175, 224),
            Self::Haste => (217, 192, 67),
            Self::MiningFatigue => (74, 66, 23),
            Self::Strength => (255, 199, 0),
            Self::InstantHealth => (248, 36, 35),
            Self::InstantDamage => (169, 101, 106),
            Self::JumpBoost => (253, 255, 132),
            Self::Nausea => (85, 29, 74),
            Self::Regeneration => (205, 92, 171),
            Self::Resistance => (145, 70, 240),
            Self::FireResistance => (255, 153, 0),
            Self::WaterBreathing => (152, 218, 192),
            Self::Invisibility => (246, 246, 246),
            Self::Blindness => (31, 31, 35),
            Self::NightVision => (194, 255, 102),
            Self::Hunger => (88, 118, 83),
            Self::Weakness => (72, 77, 72),
            Self::Poison => (135, 163, 99),
            Self::Wither => (115, 97, 86),
            Self::HealthBoost => (248, 125, 35),
            Self::Absorption => (37, 82, 165),
            Self::Saturation => (248, 36, 35),
            Self::Levitation => (206, 255, 255),
            Self::FatalPoison => (78, 147, 49),
            Self::ConduitPower => (29, 194, 209),
            Self::SlowFalling => (243, 207, 185),
            Self::BadOmen => (116, 129, 61),
            Self::HeroOfTheVillage => (68, 255, 68),
            Self::Darkness => (41, 39, 33),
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
    /// A weaker effect of the same kind that outlasts this one and takes over when it runs out (BDS 1.26.70.3,
    /// suite `commandes-effect`); its duration runs down meanwhile.
    // shortcut: the player's save keeps no hidden effect; to do once a reconnection with one is measured on BDS.
    pub hidden: Option<Box<EffectInstance>>,
}

/// `a` lasts longer than `b`, an infinite duration being the longest.
fn outlasts(a: i32, b: i32) -> bool {
    match (a < 0, b < 0) {
        (true, false) => true,
        (false, false) => a > b,
        _ => false,
    }
}

impl EffectInstance {
    pub fn new(kind: EffectKind, duration_ticks: i32, amplifier: u8) -> Self {
        Self {
            kind,
            duration_ticks,
            amplifier,
            // BDS 1.26.70.3 gives `bad_omen` (16 records) and `darkness` (suite `commandes-effect`) without particles,
            // even through `/effect` without `hideParticles`.
            visible: !matches!(kind, EffectKind::BadOmen | EffectKind::Darkness),
            ambient: false,
            hidden: None,
        }
    }

    /// The same effect without its hidden ones, as a client sees it.
    fn shown(&self) -> EffectInstance {
        EffectInstance {
            hidden: None,
            ..self.clone()
        }
    }

    /// The effect given again, as BDS 1.26.70.3 merges it (suite `commandes-effect`). A stronger effect takes the
    /// place of this one; this one stays hidden under it when it lasts longer and nothing is hidden yet, otherwise
    /// it is dropped. A weaker effect that lasts longer is hidden, below the hidden ones that it outlasts. The
    /// same level that lasts longer only extends the duration. The particles always follow the new effect.
    fn merge(&mut self, other: EffectInstance) {
        let (visible, ambient) = (other.visible, other.ambient);
        if other.amplifier > self.amplifier {
            if outlasts(self.duration_ticks, other.duration_ticks) && self.hidden.is_none() {
                self.hidden = Some(Box::new(self.shown()));
            }
            self.amplifier = other.amplifier;
            self.duration_ticks = other.duration_ticks;
        } else if outlasts(other.duration_ticks, self.duration_ticks) {
            if other.amplifier == self.amplifier {
                self.duration_ticks = other.duration_ticks;
            } else {
                self.hide(other);
            }
        }
        // Java `MobEffectInstance.update`: an ambient effect stops being ambient when a plain one comes.
        if !ambient {
            self.ambient = false;
        }
        self.visible = visible;
    }

    /// The MobEffect packet of this effect. BDS 1.26.66.1 keeps the amplifier, the particles and the remaining
    /// duration in a REMOVE (574 ticks for `/effect clear` one second after a 30 s effect, 0 when it runs out),
    /// where PMMP (`MobEffectPacket::remove`) sends zeros; an infinite effect is sent with -1.
    pub fn packet(&self, actor_runtime_id: u64, event_id: u8, tick: u64) -> MobEffect {
        MobEffect {
            actor_runtime_id,
            event_id,
            effect_id: i32::from(self.kind.id()),
            amplifier: i32::from(self.amplifier),
            particles: self.visible,
            duration_ticks: if self.is_infinite() {
                -1
            } else {
                self.duration_ticks.max(0)
            },
            tick,
            ambient: self.ambient,
        }
    }

    /// Puts `other` in the hidden chain, under the hidden effects that last longer.
    fn hide(&mut self, other: EffectInstance) {
        match &mut self.hidden {
            None => self.hidden = Some(Box::new(other.shown())),
            Some(hidden) if outlasts(other.duration_ticks, hidden.duration_ticks) => {
                hidden.hide(other)
            }
            Some(_) => {}
        }
    }

    /// One tick of the hidden chain: durations run down, an expired hidden effect leaves the chain.
    fn tick_hidden(&mut self) {
        let Some(hidden) = &mut self.hidden else {
            return;
        };
        hidden.tick_hidden();
        if !hidden.is_infinite() {
            hidden.duration_ticks -= 1;
            if hidden.duration_ticks <= 0 {
                self.hidden = hidden.hidden.take();
            }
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
    /// Dégâts magiques (Poison, Wither, Dégâts instantanés). `wither` : cause Wither chez BDS (donnée 15
    /// de l'ActorEvent d'un mob), Magie pour les autres.
    Damage {
        amount: f32,
        fatal_poison: bool,
        wither: bool,
    },
    /// Épuisement (Faim).
    Exhaust(f32),
    /// Saturation effect: food `+level`.
    Feed(f32),
    /// L'effet a été ajouté : paquet MobEffect ADD/MODIFY et effets de bord (`Effect::add`).
    Added {
        effect: EffectInstance,
        replaced: Option<EffectInstance>,
    },
    /// L'effet a été retiré : paquet MobEffect REMOVE et effets de bord (`Effect::remove`).
    Removed(EffectInstance),
    /// The effect was given again and did not change: BDS 1.26.70.3 still sends a MobEffect MODIFY with its
    /// current state (suite `commandes-effect`).
    Refreshed(EffectInstance),
}

impl EffectAction {
    /// False for an effect given again that did not change.
    pub fn changed(&self) -> bool {
        !matches!(self, Self::Refreshed(_))
    }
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

    /// Adds an effect, merged with the active one of its kind ([`EffectInstance::merge`]). `Added` when the effect
    /// a client sees changed (with the one it replaced, whose side effects the owner undoes first), `Refreshed`
    /// when it did not.
    pub fn add(&mut self, effect: EffectInstance) -> EffectAction {
        let Some(active) = self.effects.iter_mut().find(|e| e.kind == effect.kind) else {
            let effect = effect.shown();
            self.effects.push(effect.clone());
            return EffectAction::Added {
                effect,
                replaced: None,
            };
        };
        let before = active.shown();
        active.merge(effect);
        let after = active.shown();
        if after == before {
            EffectAction::Refreshed(after)
        } else {
            EffectAction::Added {
                effect: after,
                replaced: Some(before),
            }
        }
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
            e.tick_hidden();
            if !e.is_infinite() {
                e.duration_ticks -= 1;
                if e.duration_ticks <= 0 {
                    // The hidden effect takes over, sent as a MobEffect MODIFY (BDS 1.26.70.3).
                    match e.hidden.take() {
                        Some(hidden) => {
                            let ended = e.shown();
                            *e = *hidden;
                            out.push(EffectAction::Added {
                                effect: e.shown(),
                                replaced: Some(ended),
                            });
                        }
                        None => expired.push(e.kind),
                    }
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

/// Métadonnée 131 (`VISIBLE_MOB_EFFECTS`) : les 8 premiers effets, 6 bits d'identifiant et 1 bit
/// « ambiant » chacun (PMMP `Living::onEffectAdded`, BDS 1.26.66.1 : 2 pour Vitesse, 38 pour Poison).
pub fn pack_visible_effects(effects: impl Iterator<Item = (u8, bool)>) -> i64 {
    let mut visible: Vec<(u8, bool)> = effects.collect();
    visible.sort_unstable_by_key(|(id, _)| *id);
    let mut bits = 0i64;
    for (id, ambient) in visible.into_iter().take(8) {
        bits = (bits << 7) | ((i64::from(id) & 0x3f) << 1) | i64::from(ambient);
    }
    bits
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
            wither: false,
        }),
        EffectKind::FatalPoison => out.push(EffectAction::Damage {
            amount: 1.0,
            fatal_poison: true,
            wither: false,
        }),
        EffectKind::Wither => out.push(EffectAction::Damage {
            amount: 1.0,
            fatal_poison: false,
            wither: true,
        }),
        // PMMP `HungerEffect` épuise de 0,1 × niveau par tick ; BDS 1.26.66.1 de 0,005 × niveau
        // (`/effect @s hunger 4 99` : +0,5 par tick, faim de 20 à 15 et saturation de 5 à 0 en 4 s,
        // harnais `joueur/faim-effet` de dev-docs/38-PARITE-BDS.md).
        EffectKind::Hunger => out.push(EffectAction::Exhaust(0.005 * level)),
        // BDS 1.26.70.3 only feeds: `/effect @s saturation 1 0` gives one food point and leaves the saturation as it
        // was, where PMMP adds twice the level (suite `commandes-effect`, harness `effect-9`).
        EffectKind::Saturation => out.push(EffectAction::Feed(level)),
        EffectKind::InstantHealth if health < max_health => {
            out.push(EffectAction::Heal((4u32 << amp) as f32 * potency))
        }
        EffectKind::InstantDamage => out.push(EffectAction::Damage {
            amount: (6u32 << amp) as f32 * potency,
            fatal_poison: false,
            wither: false,
        }),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_merges_like_bds() {
        let mut mgr = EffectManager::new();
        let speed = |ticks, amplifier| EffectInstance::new(EffectKind::Speed, ticks, amplifier);
        assert!(matches!(
            mgr.add(speed(100, 0)),
            EffectAction::Added { replaced: None, .. }
        ));
        assert!(matches!(
            mgr.add(speed(50, 1)),
            EffectAction::Added {
                replaced: Some(_),
                ..
            }
        ));
        // Weaker, or as strong and shorter: unchanged, still announced.
        assert_eq!(mgr.add(speed(10, 1)), EffectAction::Refreshed(speed(50, 1)));
        assert!(matches!(mgr.add(speed(60, 1)), EffectAction::Added { .. }));
        assert_eq!(mgr.get(EffectKind::Speed).unwrap().duration_ticks, 60);
        // The particles follow the last command.
        let mut hidden = speed(60, 1);
        hidden.visible = false;
        assert!(matches!(mgr.add(hidden), EffectAction::Added { .. }));
    }

    // Expected values: the MobEffect packets of BDS 1.26.70.3 (suite `commandes-effect`, harnesses `effect-5` to
    // `effect-7`).
    fn run(mgr: &mut EffectManager, ticks: usize) -> Vec<EffectAction> {
        (0..ticks).flat_map(|_| mgr.tick(20.0, 20.0)).collect()
    }

    #[test]
    fn a_stronger_shorter_effect_hides_the_first_one() {
        let mut mgr = EffectManager::new();
        let haste = |ticks, amplifier| EffectInstance::new(EffectKind::Haste, ticks, amplifier);
        mgr.add(haste(600, 0));
        mgr.add(haste(80, 1));
        mgr.add(haste(40, 2));
        // haste II is dropped: haste I comes back when haste III runs out.
        let back = run(&mut mgr, 40);
        assert!(
            matches!(&back[..], [EffectAction::Added { effect, .. }] if effect.amplifier == 0
            && effect.duration_ticks == 560)
        );
        let mut mgr = EffectManager::new();
        mgr.add(haste(100, 0));
        mgr.add(haste(40, 2));
        mgr.add(haste(400, 1));
        // haste II waits under haste I, which lasts less.
        run(&mut mgr, 40);
        assert_eq!(mgr.get(EffectKind::Haste).unwrap().amplifier, 0);
        let last = run(&mut mgr, 60);
        assert!(
            matches!(&last[..], [EffectAction::Added { effect, .. }] if effect.amplifier == 1
            && effect.duration_ticks == 300)
        );
    }

    #[test]
    fn a_stronger_longer_effect_replaces_the_first_one() {
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::Speed, 100, 0));
        mgr.add(EffectInstance::new(EffectKind::Speed, 200, 1));
        let actions = run(&mut mgr, 200);
        assert!(matches!(&actions[..], [EffectAction::Removed(_)]));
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
    fn hunger_exhausts_like_bds() {
        // BDS 1.26.66.1, `/effect @s hunger 4 99` : +0,5 d'épuisement par tick du joueur.
        let mut mgr = EffectManager::new();
        mgr.add(EffectInstance::new(EffectKind::Hunger, 80, 99));
        let actions = mgr.tick(20.0, 20.0);
        assert!(actions
            .iter()
            .any(|a| matches!(a, EffectAction::Exhaust(e) if (e - 0.5).abs() < 1e-6)));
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
            fatal_poison: false,
            wither: false,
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
