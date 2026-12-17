//! Wither : construction par le joueur, charge d'apparition, explosion de fin de charge, passage sous la moitié
//! de sa vie, animation de mort. Relevés sur BDS 1.26.70.3 en difficulté normale (suite `wither`, harnais
//! `scripts/dev/bds_capture/harnesses/86-wither.json`).
//!
//! - Construction : le joueur pose le dernier des trois crânes de wither squelette sur un T de sable des âmes
//!   dont les deux coins du bas sont vides. Un crâne posé par `/setblock` ne construit rien
//!   (`construction-setblock`), un coin occupé non plus (`construction-coin`). Les sept blocs passent à l'air,
//!   sans particule, et le wither apparaît au centre du bloc du bas, décalé d'un bloc vers les x ou les z
//!   croissants selon l'orientation du T, quel que soit le côté du joueur (`construction-est`, `-ouest`).
//! - Charge : la clé 48 part de 200 et perd 1 par tick, la vie part de 1 et gagne 3 par tick ; le wither ne
//!   bouge pas (vitesse 0) et joue son son d'apparition à des valeurs fixes du compte à rebours. À 0, il
//!   explose (puissance 7, 2,7 blocs au-dessus des pieds) et prend sa vitesse de 0,6.
//! - Sous la moitié de sa vie : la clé 52 passe à 0 au coup, puis 8 ticks plus tard il explose (2 blocs
//!   au-dessus des pieds) et invoque trois wither squelettes un bloc sous ses pieds.
//! - Coup reçu : 20 ticks plus tard, il casse les blocs de sa boîte agrandie d'un bloc de chaque côté
//!   (`blocs-casses` de la suite `wither-restes`).
//! - Mort : 200 ticks pendant lesquels la clé 48 redescend de 199 à 0 et la clé 52 clignote, avec trois sons ;
//!   puis une dernière explosion (1,7 bloc au-dessus des pieds), le retrait, l'étoile du Nether et l'XP.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{
    entity_flags, ItemStack, MetadataValue, PlayerAttribute, UpdateAttributes,
};
use mc_rs_proto::packets::world::LevelSoundEvent;

use crate::mob_entities::{MobEntity, MobKind};
use crate::world::block_registry::BLOCKS;

/// Clé `WITHER_INVULNERABLE_TICKS` (PMMP `EntityMetadataProperties`), int : compte à rebours de la charge, puis
/// de l'animation de mort.
pub const INVULNERABLE_KEY: u32 = 48;
/// Clé `WITHER_AERIAL_ATTACK` (PMMP), short : 1 au-dessus de la moitié de la vie, 0 en dessous ; clignote pendant
/// la mort.
pub const AERIAL_ATTACK_KEY: u32 = 52;
/// Clé `BOUNDING_BOX_HEIGHT` : 3,5 dans l'AddActor, 3 (`collision_box` de `wither.json`) au premier tick.
const BOX_HEIGHT_KEY: u32 = 54;
const SPAWN_BOX_HEIGHT: f32 = 3.5;
const BOX_HEIGHT: f32 = 3.0;
/// Types des valeurs de métadonnées (int, short, float).
const TYPE_SHORT: u32 = 1;
const TYPE_INT: u32 = 2;
const TYPE_FLOAT: u32 = 3;

/// Durée de la charge, en ticks de jeu.
pub const CHARGE_TICKS: u16 = 200;
/// Vie rendue à chaque tick de la charge : 1 dans l'AddActor, puis 4, 7, 10… jusqu'au maximum.
const CHARGE_HEAL: f32 = 3.0;
/// Valeurs de la clé 48 auxquelles BDS joue le son d'apparition pendant la charge : identiques dans les six
/// relevés (`invocation`, `construction-est`, `-ouest`, `mi-vie`, `mort`, `charge-invulnerable`).
const CHARGE_SOUNDS: [u16; 17] = [
    184, 161, 143, 127, 113, 101, 89, 78, 68, 58, 49, 40, 32, 24, 16, 8, 1,
];
/// Vitesse (`minecraft:movement`) après la charge, envoyée en UpdateAttributes au tick de l'explosion.
const MOVEMENT: f32 = 0.6;
/// Puissance des explosions : la particule `LevelEvent` 2025 porte 7 aux trois.
pub const EXPLOSION_POWER: f32 = 7.0;
const CHARGE_EXPLOSION_HEIGHT: f32 = 2.7;
const HALF_EXPLOSION_HEIGHT: f32 = 2.0;
const DEATH_EXPLOSION_HEIGHT: f32 = 1.7;
/// Ticks entre le coup qui fait passer sous la moitié et l'explosion : 377 ms relevés.
const HALF_DELAY: u8 = 8;
const HALF_SKELETONS: usize = 3;

/// Durée de l'animation de mort, en ticks de jeu.
pub const DEATH_TICKS: u32 = 200;
/// Valeurs de la clé 48 où la clé 52 bascule pendant la mort, au-dessus de 120 ; à partir de 120, elle bascule
/// à chaque tick. Identiques dans les trois morts relevées.
const DEATH_FLICKER: [u16; 13] = [
    185, 172, 161, 152, 145, 140, 137, 136, 130, 128, 125, 124, 122,
];
/// Sons de la mort, à 1,55 bloc au-dessus des pieds, selon la clé 48.
const DEATH_SOUNDS: [(u16, &str); 3] = [
    (199, "death.min.volume"),
    (120, LevelSoundEvent::DEATH),
    (60, "death.mid.volume"),
];
const DEATH_SOUND_HEIGHT: f32 = 1.55;
/// Hauteur du son d'apparition d'un wither invoqué, au tick de l'AddActor (0,85 × 3,5).
const SUMMON_SOUND_HEIGHT: f32 = 2.975;
/// Barre de boss renvoyée toutes les secondes, comme BDS (1,0 à 1,05 s entre deux envois).
pub const BOSS_BAR_PERIOD: u64 = 20;
pub const BOSS_BAR_TITLE: &str = "entity.wither.name";
/// Couleur de la barre (`Colour` du BossEvent de BDS).
pub const BOSS_BAR_COLOR: u8 = 6;

/// État propre au wither vivant.
#[derive(Clone, Debug, Default)]
pub struct WitherState {
    /// Ticks de charge restants (clé 48) ; 0 quand la charge est finie.
    pub charge: u16,
    /// Le wither est passé sous la moitié de sa vie.
    pub half: bool,
    /// Ticks avant l'explosion et les wither squelettes de la moitié de vie.
    half_delay: Option<u8>,
    /// Ticks avant les blocs cassés qui suivent un coup.
    break_delay: Option<u8>,
}

impl WitherState {
    pub fn charging(&self) -> bool {
        self.charge > 0
    }
}

/// Wither en train de mourir, gardé avec son corps.
#[derive(Clone, Debug)]
pub struct Dying {
    pub runtime_id: u64,
    pub position: [f32; 3],
    /// Valeur courante de la clé 52.
    aerial: i16,
    /// Butin, lâché à la fin de l'animation.
    pub drops: Vec<ItemStack>,
}

/// Ce qu'un tick des withers demande à la boucle principale.
#[derive(Default)]
pub struct WitherOutput {
    /// Paquets aux joueurs qui voient le wither : (identifiant unique, paquet, octets).
    pub viewer_packets: Vec<(i64, u32, Vec<u8>)>,
    /// Sons à diffuser dans la dimension.
    pub sounds: Vec<(i32, Vec<u8>)>,
    /// Explosions : (runtime id du wither, centre).
    pub explosions: Vec<(u64, [f32; 3])>,
    /// Blocs à casser autour des withers, avec leur dimension.
    pub block_breaks: Vec<BlockBreak>,
}

/// Blocs qu'un wither casse après un coup : du coin `min` au coin `max`, inclus.
#[derive(Clone, Debug)]
pub struct BlockBreak {
    pub dimension: i32,
    pub min: [i32; 3],
    pub max: [i32; 3],
}

/// Ticks entre un coup et les blocs cassés : 1 018 ms relevées sur BDS 1.26.70.3 (`wither-restes/blocs-casses`).
const BREAK_DELAY: u8 = 20;
/// Marge ajoutée à la boîte du wither (largeur 1, hauteur 3) : posé en (0,5 ; 200 ; 0,5) dans un cube de pierre,
/// il casse les 4 × 4 × 6 blocs de x = −1 à 2, de y = 199 à 204 et de z = −1 à 2.
const BREAK_MARGIN: f32 = 1.0;
/// Son `break.block` du wither, à 1,5 bloc au-dessus de ses pieds, joué une fois.
const BREAK_SOUND_HEIGHT: f32 = 1.5;

/// Zone cassée par un wither aux pieds en `feet` : sa boîte agrandie de [`BREAK_MARGIN`], blocs touchés inclus.
pub fn break_area(feet: [f32; 3]) -> ([i32; 3], [i32; 3]) {
    let half = 0.5 + BREAK_MARGIN;
    let min = [
        (feet[0] - half).floor() as i32,
        (feet[1] - BREAK_MARGIN).floor() as i32,
        (feet[2] - half).floor() as i32,
    ];
    let max = [
        (feet[0] + half).floor() as i32,
        (feet[1] + BOX_HEIGHT + BREAK_MARGIN).floor() as i32,
        (feet[2] + half).floor() as i32,
    ];
    (min, max)
}

/// Vie maximale selon la difficulté, relevée sur BDS 1.26.70.3 : 300 en facile, 450 en normal, 600 en difficile (la
/// `minecraft:health` de `wither.json`) ; suites `wither` et `wither-restes` (`vie-facile`, `vie-difficile`).
pub fn max_health(difficulty: i32) -> f32 {
    match difficulty {
        ..=1 => 300.0,
        2 => 450.0,
        _ => 600.0,
    }
}

/// Wither neuf (`MobEntity::spawn`) : vie 1 sur 450, vitesse nulle, clé 54 à 3,5, gravité et IA actives côté
/// client, comme l'AddActor de BDS.
pub fn on_spawn(mob: &mut MobEntity) {
    mob.wither.charge = CHARGE_TICKS;
    set_attribute(mob, "minecraft:health", 1.0, Some(max_health(2)));
    set_attribute(mob, "minecraft:movement", 0.0, None);
    mob.base.set_metadata(
        BOX_HEIGHT_KEY,
        TYPE_FLOAT,
        MetadataValue::Float(SPAWN_BOX_HEIGHT),
    );
    mob.base
        .set_metadata(INVULNERABLE_KEY, TYPE_INT, MetadataValue::Int(200));
    mob.base
        .set_metadata(AERIAL_ATTACK_KEY, TYPE_SHORT, MetadataValue::Short(1));
    mob.base.set_entity_flag(entity_flags::NO_AI, false);
    mob.base.set_entity_flag(entity_flags::HAS_GRAVITY, true);
}

/// Vie maximale du monde (`/summon`, construction), tant que la charge n'a pas commencé.
pub fn apply_difficulty(mob: &mut MobEntity, difficulty: i32) {
    if mob.kind == MobKind::Wither && mob.wither.charge == CHARGE_TICKS {
        set_attribute(mob, "minecraft:health", 1.0, Some(max_health(difficulty)));
    }
}

/// Son d'apparition d'un wither invoqué, au tick de l'AddActor.
pub fn summon_sound_height() -> f32 {
    SUMMON_SOUND_HEIGHT
}

fn set_attribute(mob: &mut MobEntity, name: &str, current: f32, max: Option<f32>) {
    if let Some(a) = mob.base.attributes.iter_mut().find(|a| a.name == name) {
        a.current = current;
        if let Some(max) = max {
            a.max = max;
        }
    }
}

fn attribute_packet(mob: &MobEntity, name: &str) -> Option<Vec<u8>> {
    let a = mob.base.attributes.iter().find(|a| a.name == name)?;
    Some(
        UpdateAttributes {
            runtime_entity_id: mob.base.entity_runtime_id,
            attributes: vec![PlayerAttribute {
                name: a.name.clone(),
                min: a.min,
                max: a.max,
                current: a.current,
                // BDS garde en `Default` la valeur de l'AddActor : 1 pour la vie, 0,6 pour la vitesse.
                default: if name == "minecraft:health" {
                    1.0
                } else {
                    a.current
                },
                modifiers: Vec::new(),
            }],
            tick: 0,
        }
        .encode(),
    )
}

fn sound(name: &'static str, position: [f32; 3], unique: i64) -> Vec<u8> {
    LevelSoundEvent::actor_sound(name, position, MobKind::Wither.actor_type(), unique, false)
        .encode()
}

fn above(position: [f32; 3], height: f32) -> [f32; 3] {
    [position[0], position[1] + height, position[2]]
}

/// Un tick de jeu d'un wither vivant : charge, puis moitié de vie.
pub fn tick(mob: &mut MobEntity, out: &mut WitherOutput) {
    let unique = mob.base.entity_unique_id;
    let dimension = mob.base.dimension;
    if mob.wither.charging() {
        let first = mob.wither.charge == CHARGE_TICKS;
        mob.wither.charge -= 1;
        let charge = mob.wither.charge;
        mob.base.set_metadata(
            INVULNERABLE_KEY,
            TYPE_INT,
            MetadataValue::Int(i32::from(charge)),
        );
        let packet = if first {
            mob.base
                .set_metadata(BOX_HEIGHT_KEY, TYPE_FLOAT, MetadataValue::Float(BOX_HEIGHT));
            mob.base
                .metadata_delta_packet(&[INVULNERABLE_KEY, BOX_HEIGHT_KEY])
        } else {
            mob.base.metadata_delta_packet(&[INVULNERABLE_KEY])
        };
        out.viewer_packets
            .push((unique, packet_id::SET_ACTOR_DATA, packet));
        let max = mob.max_health();
        let health = (mob.health() + CHARGE_HEAL).min(max);
        if health != mob.health() {
            set_attribute(mob, "minecraft:health", health, None);
            if let Some(bytes) = attribute_packet(mob, "minecraft:health") {
                out.viewer_packets
                    .push((unique, packet_id::UPDATE_ATTRIBUTES, bytes));
            }
        }
        if CHARGE_SOUNDS.contains(&charge) {
            out.sounds.push((
                dimension,
                sound(LevelSoundEvent::SPAWN, mob.base.position, unique),
            ));
        }
        if charge == 0 {
            out.explosions.push((
                mob.base.entity_runtime_id,
                above(mob.base.position, CHARGE_EXPLOSION_HEIGHT),
            ));
            set_attribute(mob, "minecraft:movement", MOVEMENT, None);
            if let Some(bytes) = attribute_packet(mob, "minecraft:movement") {
                out.viewer_packets
                    .push((unique, packet_id::UPDATE_ATTRIBUTES, bytes));
            }
        }
        return;
    }
    if let Some(delay) = mob.wither.break_delay {
        if delay <= 1 {
            mob.wither.break_delay = None;
            let (min, max) = break_area(mob.base.position);
            out.block_breaks.push(BlockBreak {
                dimension,
                min,
                max,
            });
            out.sounds.push((
                dimension,
                sound(
                    "break.block",
                    above(mob.base.position, BREAK_SOUND_HEIGHT),
                    unique,
                ),
            ));
        } else {
            mob.wither.break_delay = Some(delay - 1);
        }
    }
    if let Some(delay) = mob.wither.half_delay {
        if delay <= 1 {
            mob.wither.half_delay = None;
            out.explosions.push((
                mob.base.entity_runtime_id,
                above(mob.base.position, HALF_EXPLOSION_HEIGHT),
            ));
        } else {
            mob.wither.half_delay = Some(delay - 1);
        }
    }
}

/// Les deux crânes du wither : noir, et bleu (un tir sur quatre).
pub fn is_skull(actor_type: &str) -> bool {
    matches!(
        actor_type,
        "minecraft:wither_skull" | "minecraft:wither_skull_dangerous"
    )
}

/// Puissance de l'explosion d'un crâne à l'arrivée (`minecraft:explode` de `wither_skull.json`, sans feu, soumise à
/// `mobGriefing`). BDS 1.26.70.3 envoie la particule d'explosion de donnée 1 (`wither/attaque`).
pub const SKULL_EXPLOSION_POWER: f32 = 1.0;

/// Effet d'un crâne sur l'entité touchée : Wither II, 10 s en normal, 40 s en difficile, rien en facile
/// (`mob_effect` de `wither_skull.json` et `wither_skull_dangerous.json`).
// shortcut: durées lues dans les définitions de bedrock-samples, pas encore relevées sur BDS ; à reprendre avec un harnais où le crâne touche le joueur.
pub fn skull_effect(difficulty: i32) -> Option<crate::effects::EffectInstance> {
    let ticks = match difficulty {
        0 | 1 => return None,
        2 => 200,
        _ => 800,
    };
    Some(crate::effects::EffectInstance::new(
        crate::effects::EffectKind::Wither,
        ticks,
        1,
    ))
}

/// Hauteurs des sons d'un crâne tiré au-dessus des pieds du wither (BDS 1.26.70.3, `wither/attaque`).
const SHOT_SKULL_SOUND_HEIGHT: f32 = 3.156;
const SHOT_BOW_SOUND_HEIGHT: f32 = 1.5;

/// Sons d'un crâne tiré, dans l'ordre de BDS : `shoot` du wither à ses pieds, `disappeared` du crâne au-dessus de
/// sa tête, `bow` sans type à mi-hauteur.
pub fn shot_sounds(mob: &MobEntity, projectile: &'static str) -> Vec<Vec<u8>> {
    let feet = mob.base.position;
    let unique = mob.base.entity_unique_id;
    vec![
        sound(LevelSoundEvent::SHOOT, feet, unique),
        LevelSoundEvent::actor_sound(
            LevelSoundEvent::DISAPPEARED,
            above(feet, SHOT_SKULL_SOUND_HEIGHT),
            projectile,
            unique,
            false,
        )
        .encode(),
        LevelSoundEvent::actor_sound(
            LevelSoundEvent::BOW,
            above(feet, SHOT_BOW_SOUND_HEIGHT),
            "",
            unique,
            false,
        )
        .encode(),
    ]
}

/// Wither squelettes de la moitié de vie : nombre et position, un bloc sous les pieds du wither. `None` si
/// l'explosion n'est pas celle de la moitié.
pub fn half_skeletons(mob: &MobEntity, center: [f32; 3]) -> Option<(usize, [f32; 3])> {
    let feet = mob.base.position;
    let half = (center[1] - feet[1] - HALF_EXPLOSION_HEIGHT).abs() < 1e-3 && mob.wither.half;
    half.then_some((HALF_SKELETONS, [feet[0], feet[1] - 1.0, feet[2]]))
}

/// Coup reçu : renvoie vrai s'il faut l'ignorer. BDS 1.26.70.3 (`wither/insensible`) :
///
/// - pendant la charge, tout coup hors `/kill` ;
/// - l'effet Wither, que `/effect` pose sur le wither sans qu'il perde un point ;
/// - le coup d'un mort-vivant (`damage_sensor` de wither.json, `deals_damage: no` pour la famille `undead`),
///   dont le wither lui-même quand il passe dans son propre crâne : `/damage` répond
///   « commands.damage.failed », mais les blocs autour du wither cassent quand même 20 ticks plus tard.
// shortcut: seul `/damage` est relevé pendant la charge (`charge-invulnerable`, « commands.damage.failed ») ; projectiles et explosions suivent la même règle sans relevé, à reprendre si un harnais les couvre.
pub fn ignores_damage(
    mob: &mut MobEntity,
    cause: crate::event::entity::DamageCause,
    attacker: Option<MobKind>,
) -> bool {
    use crate::event::entity::DamageCause;
    if mob.kind != MobKind::Wither || cause == DamageCause::Suicide {
        return false;
    }
    if mob.wither.charging() || cause == DamageCause::Wither {
        return true;
    }
    if !attacker.is_some_and(MobKind::is_undead) {
        return false;
    }
    if mob.wither.break_delay.is_none() {
        mob.wither.break_delay = Some(BREAK_DELAY);
    }
    true
}

/// Après un coup qui laisse le wither en vie : blocs cassés 20 ticks plus tard (un coup pendant ce délai ne le
/// relance pas), passage sous la moitié de sa vie. Renvoie le SetActorData de la clé 52 à diffuser.
pub fn on_hurt(mob: &mut MobEntity, health: f32) -> Option<Vec<u8>> {
    if mob.kind != MobKind::Wither {
        return None;
    }
    if mob.wither.break_delay.is_none() {
        mob.wither.break_delay = Some(BREAK_DELAY);
    }
    if mob.wither.half || health > mob.max_health() / 2.0 {
        return None;
    }
    mob.wither.half = true;
    mob.wither.half_delay = Some(HALF_DELAY);
    mob.base
        .set_metadata(AERIAL_ATTACK_KEY, TYPE_SHORT, MetadataValue::Short(0));
    Some(mob.base.metadata_delta_packet(&[AERIAL_ATTACK_KEY]))
}

impl Dying {
    pub fn new(mob: &MobEntity, drops: Vec<ItemStack>) -> Self {
        Self {
            runtime_id: mob.base.entity_runtime_id,
            position: mob.base.position,
            aerial: if mob.wither.half { 0 } else { 1 },
            drops,
        }
    }

    /// Un tick de l'animation : `left` ticks restent après celui-ci. Renvoie le SetActorData et le son du tick.
    pub fn tick(&mut self, left: u32) -> (Vec<u8>, Option<Vec<u8>>) {
        let count = left.min(u32::from(u16::MAX)) as u16;
        let mut metadata = vec![(
            INVULNERABLE_KEY,
            TYPE_INT,
            MetadataValue::Int(i32::from(count)),
        )];
        if count > 0 && (count <= 120 || DEATH_FLICKER.contains(&count)) {
            self.aerial = 1 - self.aerial;
            metadata.push((
                AERIAL_ATTACK_KEY,
                TYPE_SHORT,
                MetadataValue::Short(self.aerial),
            ));
        }
        let packet = mc_rs_proto::packets::player::SetActorData {
            runtime_entity_id: self.runtime_id,
            metadata,
            tick: 0,
        }
        .encode();
        let sound = DEATH_SOUNDS
            .iter()
            .find(|(at, _)| *at == count)
            .map(|(_, name)| {
                self::sound(
                    name,
                    above(self.position, DEATH_SOUND_HEIGHT),
                    self.runtime_id as i64,
                )
            });
        (packet, sound)
    }

    /// Centre de la dernière explosion.
    pub fn explosion_center(&self) -> [f32; 3] {
        above(self.position, DEATH_EXPLOSION_HEIGHT)
    }

    /// Orbes d'XP de la fin : un bloc sous les pieds (BDS, `mort` et `construction-est`).
    pub fn xp_position(&self) -> [f32; 3] {
        [self.position[0], self.position[1] - 1.0, self.position[2]]
    }
}

const SKULL: &str = "minecraft:wither_skeleton_skull";

fn is(id: u32, name: &str) -> bool {
    BLOCKS.name_for(id) == Some(name)
}

/// Sable ou terre des âmes (Java `WitherSkullBlock`, prédicat `WITHER_SUMMON_BASE_BLOCKS`).
// shortcut: terre des âmes reprise de Java sans relevé sur BDS ; à vérifier avec un harnais de construction sur terre des âmes.
fn is_soul(id: u32) -> bool {
    is(id, "minecraft:soul_sand") || is(id, "minecraft:soul_soil")
}

/// Wither formé par le crâne posé en `skull`, d'après `get` (état du bloc à une position) : blocs à retirer et
/// position d'apparition.
pub fn detect(
    mut get: impl FnMut([i32; 3]) -> u32,
    skull: [i32; 3],
) -> Option<(Vec<[i32; 3]>, [f32; 3])> {
    if !is(get(skull), SKULL) {
        return None;
    }
    for (dx, dz) in [(1, 0), (0, 1)] {
        for offset in -1..=1 {
            let middle = [skull[0] - offset * dx, skull[1], skull[2] - offset * dz];
            let heads: Vec<[i32; 3]> = (-1..=1)
                .map(|i| [middle[0] + i * dx, middle[1], middle[2] + i * dz])
                .collect();
            let arms: Vec<[i32; 3]> = heads.iter().map(|h| [h[0], h[1] - 1, h[2]]).collect();
            let bottom = [middle[0], middle[1] - 2, middle[2]];
            let corners = [
                [bottom[0] - dx, bottom[1], bottom[2] - dz],
                [bottom[0] + dx, bottom[1], bottom[2] + dz],
            ];
            if heads.iter().all(|h| is(get(*h), SKULL))
                && arms.iter().all(|a| is_soul(get(*a)))
                && is_soul(get(bottom))
                && corners.iter().all(|c| get(*c) == BLOCKS.air)
            {
                let mut blocks = heads;
                blocks.extend(arms);
                blocks.push(bottom);
                // Décalage d'un bloc perpendiculaire au T, vers les coordonnées croissantes.
                let position = [
                    bottom[0] as f32 + 0.5 + dz as f32,
                    bottom[1] as f32 + 0.05,
                    bottom[2] as f32 + 0.5 + dx as f32,
                ];
                return Some((blocks, position));
            }
        }
    }
    None
}

/// Particules de la construction : 120 `LevelEvent` 2009 de donnée 15, tirés dans une colonne d'un bloc de côté
/// qui part du point d'apparition vers les x et z croissants, de 2 blocs sous à 2 blocs au-dessus du bloc du bas.
const BUILD_PARTICLES: usize = 120;
const BUILD_PARTICLE_EVENT: i32 = 2009;
const BUILD_PARTICLE_DATA: i32 = 15;

/// Pose d'un crâne par un joueur : si le crâne complète un wither, retire ses blocs (et les tuiles des crânes),
/// envoie les particules et renvoie la position d'apparition. À appeler avant l'envoi de la tuile du crâne posé :
/// BDS ne la renvoie pas quand le wither se forme.
pub fn on_player_placed(
    world: &mut crate::block::world::BlockWorld,
    skull: [i32; 3],
) -> Option<[f32; 3]> {
    let (blocks, position) = detect(|p| world.get(p), skull)?;
    let mut rng = world.rng();
    let floor = position[1].floor();
    for _ in 0..BUILD_PARTICLES {
        use rand::Rng as _;
        let at = [
            position[0] + rng.gen::<f32>(),
            floor - 2.0 + rng.gen::<f32>() * 4.0,
            position[2] + rng.gen::<f32>(),
        ];
        world.level_event(BUILD_PARTICLE_EVENT, at, BUILD_PARTICLE_DATA);
    }
    for p in &blocks {
        world.remove_block_entity(*p);
        world.set(*p, BLOCKS.air);
    }
    Some(position)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn break_area_is_the_box_grown_by_one_block() {
        assert_eq!(break_area([0.5, 200.0, 0.5]), ([-1, 199, -1], [2, 204, 2]));
    }

    #[test]
    fn charge_heals_three_per_tick_and_explodes_at_zero() {
        let mut wither = MobEntity::spawn(MobKind::Wither, [0.5, 200.0, 0.5]);
        assert_eq!(wither.health(), 1.0);
        assert_eq!(wither.max_health(), 450.0);
        let mut out = WitherOutput::default();
        tick(&mut wither, &mut out);
        assert_eq!(wither.health(), 4.0);
        for _ in 1..CHARGE_TICKS {
            tick(&mut wither, &mut out);
        }
        assert_eq!(wither.health(), 450.0);
        assert!(!wither.wither.charging());
        assert_eq!(out.explosions.len(), 1);
        assert_eq!(out.explosions[0].1[1], 202.7);
        assert_eq!(out.sounds.len(), CHARGE_SOUNDS.len());
    }

    #[test]
    fn half_health_arms_the_second_explosion() {
        let mut wither = MobEntity::spawn(MobKind::Wither, [0.5, 200.0, 0.5]);
        wither.wither.charge = 0;
        assert!(on_hurt(&mut wither, 300.0).is_none());
        assert!(on_hurt(&mut wither, 225.0).is_some());
        assert!(on_hurt(&mut wither, 100.0).is_none(), "une seule fois");
        let mut out = WitherOutput::default();
        for _ in 0..HALF_DELAY {
            tick(&mut wither, &mut out);
        }
        assert_eq!(out.explosions.len(), 1);
        let center = out.explosions[0].1;
        assert_eq!(
            half_skeletons(&wither, center),
            Some((3, [0.5, 199.0, 0.5]))
        );
    }

    #[test]
    fn death_flicker_ends_on_zero_after_two_hundred_ticks() {
        let wither = MobEntity::spawn(MobKind::Wither, [0.5, 200.0, 0.5]);
        let mut dying = Dying::new(&wither, Vec::new());
        let mut sounds = 0;
        for left in (0..DEATH_TICKS).rev() {
            let (_, sound) = dying.tick(left);
            sounds += usize::from(sound.is_some());
        }
        assert_eq!(dying.aerial, 0, "BDS finit sur 52 = 0 (relevé `mort`)");
        assert_eq!(sounds, 3);
    }
}
