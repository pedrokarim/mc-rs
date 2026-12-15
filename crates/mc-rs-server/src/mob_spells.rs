//! Sorts de l'évocateur, lus dans sa définition vanilla (`minecraft:behavior.summon_entity` et
//! `minecraft:behavior.send_event`), crocs d'évocateur et minuterie des vex qu'il invoque.
//!
//! Relevés sur BDS 1.26.66.1 (monde plat, difficulté normale, évocateur invoqué près du joueur en survie) :
//! - un sort commence au tick où l'évocateur a une cible : drapeau CASTING, couleur du sort en clé 77
//!   (`particle_color`, ARGB), puis au tick suivant le son de départ (`cast.spell`) et celui du premier
//!   élément de la séquence (`prepare.attack`, `prepare.summon`, `prepare.wololo`) ; le drapeau retombe au
//!   bout de `cast_duration`, et le sort suivant attend le `cooldown_time` du sort lancé ;
//! - chaque élément part `base_delay` après le précédent (le premier après le début du sort), avec le son
//!   de l'élément pour `summon_entity` ; une entité toutes les `delay_per_summon` secondes ;
//! - cercle : `num_entities_spawned` entités à `size` blocs de l'évocateur, la première vers la cible, les
//!   suivantes à angle croissant ; ligne : vers la cible, une entité tous les `size / nombre` blocs. Les
//!   positions sont arrondies au bloc inférieur (crocs en 1 −60 0 pour un évocateur en 2,5 −60 0,5) ;
//! - croc : AddActor avec la clé 78 (durée de vie) à 22, ramenée à 20 dans le même tick, puis −2 par
//!   tick ; au tick 1, ActorEvent 4 et un coup magique de 6 (le joueur passe de 20 à 14, recul depuis
//!   l'évocateur) ; au tick 2, sons `throw` (0,4 bloc plus haut) et `fang` ; clé 78 à −1 au tick 10 ;
//!   RemoveActor au tick 11 ;
//! - vex : trois, au bloc, à un bloc de l'évocateur, avec l'évocateur pour propriétaire (clé 5) et sa cible ;
//!   entre 30 et 119 s plus tard, la minuterie de `vex.json` lui retire 1 point par seconde (ActorEvent 2
//!   de cause −1) ;
//! - mouton bleu à moins de 16 blocs (évocateur sans cible) : il devient rouge 2 s après le début du sort.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, MetadataValue};
use mc_rs_proto::packets::world::LevelSoundEvent;
use rand::Rng;

use crate::ai::PlayerSnapshot;
use crate::entity::EntityBase;
use crate::event::entity::DamageCause;
use crate::mob_entities::{MobEntityManager, MobKind};
use crate::world::chunk_cache::ChunkCache;

/// Clé de métadonnée du propriétaire (`OWNER_EID`, long).
const OWNER_KEY: u32 = 5;
/// Couleur du sort en cours (`SPELL_CASTING_COLOR`, int).
const SPELL_COLOR_KEY: u32 = 77;
/// Durée de vie restante du croc (`LIFETIME_TICKS`, int).
const LIFETIME_KEY: u32 = 78;
/// Dégâts d'un croc (BDS 1.26.66.1, difficulté normale).
// shortcut: dégâts relevés en normal seulement ; à relever en facile et en difficile.
pub const FANG_DAMAGE: f32 = 6.0;
/// Ticks entre l'apparition d'un croc et son retrait.
const FANG_REMOVE_AT: u32 = 11;
/// Couleur de laine du mouton : bleu avant le sort, rouge après (événement `wololo` de `sheep.json`).
const BLUE: u8 = 11;
const RED: u8 = 14;
/// Minuterie des vex invoqués (`minecraft:start_damage_timer` de `vex.json`) : 30 à 119 s, puis
/// `minecraft:periodic_damage` (1 point par seconde).
const VEX_TIMER_SECONDS: std::ops::RangeInclusive<u32> = 30..=119;
const VEX_DAMAGE_INTERVAL: u32 = 20;

/// Un élément de séquence (`sequence` d'un `summon_choices`).
#[derive(Debug)]
struct Element {
    /// Ticks après l'élément précédent (ou le début du sort).
    delay: u32,
    per_summon: u32,
    count: u32,
    line: bool,
    size: f32,
    entity: &'static str,
    sound: Option<&'static str>,
    /// `summon_cap` et `summon_cap_radius`.
    cap: Option<(usize, f32)>,
    /// `summon_event` : `minecraft:add_damage_timer` pour les vex.
    damage_timer: bool,
}

/// Un sort (`summon_choices` ou `event_choices`).
#[derive(Debug)]
struct Choice {
    cast: u32,
    cooldown: u32,
    min: f32,
    max: f32,
    weight: u32,
    color: i32,
    start_sound: Option<&'static str>,
    sequence: Vec<Element>,
    /// `event_choices` : événement envoyé au mob visé (`wololo`) et ticks avant l'envoi.
    event: Option<(&'static str, u32)>,
}

#[derive(Debug, Default)]
struct Spells {
    summons: Vec<Choice>,
    events: Vec<Choice>,
}

fn ticks(v: Option<&serde_json::Value>) -> u32 {
    (v.and_then(|v| v.as_f64()).unwrap_or(0.0) * 20.0).round() as u32
}

/// `#AARRGGBB` → entier signé, comme la clé 77 de BDS (`#FF664D59` → −10 072 743).
fn argb(v: Option<&serde_json::Value>) -> i32 {
    v.and_then(|v| v.as_str())
        .and_then(|s| u32::from_str_radix(s.trim_start_matches('#'), 16).ok())
        .map_or(0, |c| c as i32)
}

fn choice(c: &'static serde_json::Value) -> Choice {
    let num = |k: &str| c.get(k).and_then(|v| v.as_f64()).map(|v| v as f32);
    let sequence: &'static [serde_json::Value] = c
        .get("sequence")
        .and_then(|s| s.as_array())
        .map_or(&[], |a| a.as_slice());
    let elements = sequence
        .iter()
        .map(|e| {
            let s = |k: &str| e.get(k).and_then(|v| v.as_str());
            Element {
                delay: ticks(e.get("base_delay")),
                per_summon: ticks(e.get("delay_per_summon")),
                count: e
                    .get("num_entities_spawned")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1) as u32,
                line: s("shape") == Some("line"),
                size: e.get("size").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32,
                entity: s("entity_type").unwrap_or_default(),
                sound: s("sound_event"),
                cap: e.get("summon_cap").and_then(|v| v.as_u64()).map(|cap| {
                    let radius = e.get("summon_cap_radius").and_then(|v| v.as_f64());
                    (cap as usize, radius.unwrap_or(0.0) as f32)
                }),
                damage_timer: s("summon_event") == Some("minecraft:add_damage_timer"),
            }
        })
        .collect::<Vec<_>>();
    let event = sequence.first().and_then(|e| {
        let name = e.get("event")?.as_str()?;
        Some((name, ticks(e.get("base_delay"))))
    });
    Choice {
        cast: ticks(c.get("cast_duration")),
        cooldown: ticks(c.get("cooldown_time")),
        // shortcut: bornes par défaut (absentes chez le vex) prises à 0 et à l'infini : la cible n'existe
        // qu'à moins de 20 blocs (`nearest_attackable_target`) ; à relever avec un évocateur visé de loin.
        min: num("min_activation_range").unwrap_or(0.0),
        max: num("max_activation_range").unwrap_or(f32::MAX),
        weight: c.get("weight").and_then(|v| v.as_u64()).unwrap_or(1) as u32,
        color: argb(c.get("particle_color")),
        start_sound: c.get("start_sound_event").and_then(|v| v.as_str()),
        sequence: elements,
        event,
    }
}

/// Sorts par type d'entité, lus dans `mob_definitions`.
static SPELLS: LazyLock<HashMap<&'static str, Spells>> = LazyLock::new(|| {
    let mut out = HashMap::new();
    for kind in MobKind::ALL.iter().copied() {
        let Some(definition) = crate::mob_definitions::get(kind.actor_type()) else {
            continue;
        };
        let list = |behavior: &str, key: &str| -> Vec<Choice> {
            definition
                .behaviors
                .get(behavior)
                .and_then(|b| b.get(key))
                .and_then(|c| c.as_array())
                .map(|a| a.iter().map(choice).collect())
                .unwrap_or_default()
        };
        let spells = Spells {
            summons: list("summon_entity", "summon_choices"),
            events: list("send_event", "event_choices"),
        };
        if !spells.summons.is_empty() || !spells.events.is_empty() {
            out.insert(kind.actor_type(), spells);
        }
    }
    out
});

fn spells_of(kind: MobKind) -> Option<&'static Spells> {
    SPELLS.get(kind.actor_type())
}

/// Vrai si l'espèce lance des sorts (évocateur).
pub fn casts_spells(kind: MobKind) -> bool {
    spells_of(kind).is_some()
}

#[derive(Debug, Clone, Copy)]
enum CastKind {
    Summon(usize),
    /// Sort d'événement et mob visé (runtime id).
    Event(usize, u64),
}

#[derive(Debug, Clone, Copy)]
struct Cast {
    kind: CastKind,
    tick: u32,
}

/// État des sorts d'un mob.
#[derive(Debug, Clone, Default)]
pub struct Caster {
    cooldown: u32,
    event_cooldown: u32,
    cast: Option<Cast>,
    /// Minuterie d'un vex invoqué : ticks avant les dégâts, puis ticks avant le prochain point retiré.
    damage_timer: Option<(u32, u32)>,
}

impl Caster {
    /// Vrai pendant un sort : le lanceur reste sur place.
    pub fn casting(&self) -> bool {
        self.cast.is_some()
    }
}

/// Croc d'évocateur, en attente puis visible.
pub struct Fang {
    base: EntityBase,
    owner: u64,
    delay: u32,
    age: Option<u32>,
}

/// Coup de croc à porter à un joueur : lanceur, sa position, joueur.
pub struct FangHit {
    pub owner: u64,
    pub owner_position: [f32; 3],
    pub player: u64,
}

/// Ce que les sorts d'un tick produisent.
#[derive(Default)]
pub struct SpellOutput {
    /// Paquets pour toute la dimension.
    pub packets: Vec<(i32, u32, Vec<u8>)>,
    /// SetActorData d'un mob : (identifiant unique, octets).
    pub metadata: Vec<(i64, Vec<u8>)>,
    pub hits: Vec<FangHit>,
    /// Dégâts aux mobs : (runtime id, montant, cause).
    pub damage: Vec<(u64, f32, DamageCause)>,
}

fn fang_entity(owner_unique: i64, position: [f32; 3]) -> EntityBase {
    let mut base = EntityBase::new(
        "minecraft:evocation_fang",
        "evocation_fang",
        "Evocation Fang",
        position,
        Vec::new(),
        crate::entity::living_metadata(1.0, 0.8, None),
    );
    base.set_metadata(0, 7, MetadataValue::Long(0));
    base.set_metadata(OWNER_KEY, 7, MetadataValue::Long(owner_unique));
    base.set_metadata(LIFETIME_KEY, 2, MetadataValue::Int(22));
    base
}

/// Sol d'un croc en (x, z) : le premier bloc libre posé sur un bloc plein, de `top` à `bottom` (Java
/// `Evoker.createSpellEntity`, qui cherche entre les hauteurs de l'évocateur et de sa cible). Sur le monde
/// plat de BDS, les crocs sont en −60.
fn fang_floor(cache: &mut ChunkCache, x: i32, z: i32, bottom: i32, top: i32) -> Option<f32> {
    let solid = |cache: &mut ChunkCache, y| crate::ai::route::solid_block(cache, x, y, z);
    (bottom..=top)
        .rev()
        .find(|&y| solid(cache, y - 1) && !solid(cache, y))
        .map(|y| y as f32)
}

/// Positions d'un élément : cercle autour de `center` ou ligne vers `aim`, au bloc inférieur. Calcul en
/// double précision : en simple, le vex à 300° tombe en 7 −1 au lieu du 6 −1 de BDS (cos 300° = 0,5 pile, à
/// l'arrondi près).
fn element_positions(element: &Element, center: [f32; 3], aim: [f32; 3]) -> Vec<(f32, f32)> {
    let (cx, cz) = (f64::from(center[0]), f64::from(center[2]));
    let angle = (f64::from(aim[2]) - cz).atan2(f64::from(aim[0]) - cx);
    let (count, size) = (f64::from(element.count), f64::from(element.size));
    (0..element.count)
        .map(|i| {
            let i = f64::from(i);
            let (dx, dz) = if element.line {
                let d = size / count * (i + 1.0);
                (angle.cos() * d, angle.sin() * d)
            } else {
                let a = angle + i * std::f64::consts::TAU / count;
                (a.cos() * size, a.sin() * size)
            };
            ((cx + dx).floor() as f32, (cz + dz).floor() as f32)
        })
        .collect()
}

fn sound(name: &'static str, position: [f32; 3], ty: &str, unique: i64) -> Vec<u8> {
    LevelSoundEvent::actor_sound(name, position, ty, unique, false).encode()
}

impl MobEntityManager {
    /// Un tick de jeu des sorts et des crocs de la dimension de `cache`.
    pub(crate) fn tick_spells(
        &mut self,
        cache: &mut ChunkCache,
        players: &[PlayerSnapshot],
        out: &mut SpellOutput,
    ) {
        let dimension = cache.dimension();
        let casters: Vec<u64> = self
            .all()
            .filter(|m| m.base.dimension == dimension && casts_spells(m.kind))
            .map(|m| m.base.entity_runtime_id)
            .collect();
        for id in casters {
            self.tick_caster(id, cache, players, out);
        }
        self.tick_damage_timers(dimension, out);
        self.tick_fangs(dimension, players, out);
    }

    fn tick_caster(
        &mut self,
        id: u64,
        cache: &mut ChunkCache,
        players: &[PlayerSnapshot],
        out: &mut SpellOutput,
    ) {
        let target = self.target_of(id).and_then(|t| {
            players
                .iter()
                .find(|p| p.runtime_id == t && p.is_attackable())
                .map(|p| (t, p.position))
        });
        let Some(mob) = self.get_mut(id) else {
            return;
        };
        let Some(spells) = spells_of(mob.kind) else {
            return;
        };
        mob.spell.cooldown = mob.spell.cooldown.saturating_sub(1);
        mob.spell.event_cooldown = mob.spell.event_cooldown.saturating_sub(1);
        let (feet, unique, ty, dimension) = (
            mob.base.position,
            mob.base.entity_unique_id,
            mob.kind.actor_type(),
            mob.base.dimension,
        );
        let Some(cast) = mob.spell.cast else {
            self.try_start(id, spells, target, out);
            return;
        };
        let tick = cast.tick + 1;
        let choice = match cast.kind {
            CastKind::Summon(i) => &spells.summons[i],
            CastKind::Event(i, _) => &spells.events[i],
        };
        if let Some(mob) = self.get_mut(id) {
            mob.spell.cast = Some(Cast { tick, ..cast });
            if let Some((_, aim)) = target {
                let yaw = (-(aim[0] - feet[0])).atan2(aim[2] - feet[2]).to_degrees();
                mob.base.yaw = yaw;
                mob.base.head_yaw = yaw;
                mob.base.body_yaw = yaw;
            }
        }
        if tick == 1 {
            let at = [feet[0], feet[1], feet[2]];
            for name in choice
                .start_sound
                .into_iter()
                .chain(choice.sequence.first().and_then(|e| e.sound))
            {
                out.packets.push((
                    dimension,
                    packet_id::LEVEL_SOUND_EVENT,
                    sound(name, at, ty, unique),
                ));
            }
        }
        match cast.kind {
            CastKind::Summon(_) => {
                let mut at = 0;
                for element in &choice.sequence {
                    at += element.delay;
                    if tick == at {
                        self.perform(id, element, target.map(|t| t.1), cache, out);
                    }
                }
            }
            CastKind::Event(_, victim) => {
                if choice.event.is_some_and(|(_, delay)| tick == delay) {
                    self.wololo(victim, out);
                }
            }
        }
        if tick >= choice.cast {
            let Some(mob) = self.get_mut(id) else {
                return;
            };
            mob.spell.cast = None;
            match cast.kind {
                CastKind::Summon(_) => mob.spell.cooldown = choice.cooldown,
                CastKind::Event(..) => mob.spell.event_cooldown = choice.cooldown,
            }
            if mob.base.set_entity_flag(entity_flags::CASTING, false) {
                out.metadata
                    .push((unique, mob.base.metadata_delta_packet(&[0])));
            }
        }
    }

    /// Choisit et commence un sort : sort d'invocation contre la cible, sinon sort d'événement sur un mob
    /// proche.
    fn try_start(
        &mut self,
        id: u64,
        spells: &'static Spells,
        target: Option<(u64, [f32; 3])>,
        out: &mut SpellOutput,
    ) {
        let Some(mob) = self.get(id) else {
            return;
        };
        let feet = mob.base.position;
        let dist = |p: [f32; 3]| {
            ((p[0] - feet[0]).powi(2) + (p[1] - feet[1]).powi(2) + (p[2] - feet[2]).powi(2)).sqrt()
        };
        let kind = match target {
            Some((_, aim)) if mob.spell.cooldown == 0 => {
                let d = dist(aim);
                let ready: Vec<usize> = (0..spells.summons.len())
                    .filter(|&i| {
                        let c = &spells.summons[i];
                        d >= c.min && d <= c.max && !self.capped(feet, c)
                    })
                    .collect();
                let total: u32 = ready.iter().map(|&i| spells.summons[i].weight).sum();
                if total == 0 {
                    return;
                }
                let mut roll = rand::thread_rng().gen_range(0..total);
                let picked = ready.into_iter().find(|&i| {
                    let w = spells.summons[i].weight;
                    if roll < w {
                        true
                    } else {
                        roll -= w;
                        false
                    }
                });
                match picked {
                    Some(i) => CastKind::Summon(i),
                    None => return,
                }
            }
            // shortcut: sort d'événement seulement sans cible, comme `EvokerWololoSpellGoal` de Java ; BDS
            // n'a été relevé qu'avec un évocateur sans cible.
            None if mob.spell.event_cooldown == 0 => {
                let found = spells.events.iter().enumerate().find_map(|(i, c)| {
                    self.all()
                        .filter(|m| m.kind == MobKind::Sheep && m.state.color == BLUE)
                        .filter(|m| m.base.dimension == mob.base.dimension && m.health() > 0.0)
                        .map(|m| (dist(m.base.position), m.base.entity_runtime_id))
                        .filter(|(d, _)| *d >= c.min && *d <= c.max)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, sheep)| CastKind::Event(i, sheep))
                });
                match found {
                    Some(kind) => kind,
                    None => return,
                }
            }
            _ => return,
        };
        let choice = match kind {
            CastKind::Summon(i) => &spells.summons[i],
            CastKind::Event(i, _) => &spells.events[i],
        };
        let Some(mob) = self.get_mut(id) else {
            return;
        };
        mob.spell.cast = Some(Cast { kind, tick: 0 });
        mob.base.set_entity_flag(entity_flags::CASTING, true);
        mob.base
            .set_metadata(SPELL_COLOR_KEY, 2, MetadataValue::Int(choice.color));
        out.metadata.push((
            mob.base.entity_unique_id,
            mob.base.metadata_delta_packet(&[0, SPELL_COLOR_KEY]),
        ));
    }

    /// Vrai si le sort invoque des vex et que leur plafond est atteint autour de `feet`.
    fn capped(&self, feet: [f32; 3], choice: &Choice) -> bool {
        choice.sequence.iter().any(|e| {
            let Some((cap, radius)) = e.cap else {
                return false;
            };
            let Some(kind) = MobKind::parse(e.entity) else {
                return false;
            };
            let near = self
                .all()
                .filter(|m| m.kind == kind)
                .filter(|m| {
                    let p = m.base.position;
                    (p[0] - feet[0]).powi(2) + (p[1] - feet[1]).powi(2) + (p[2] - feet[2]).powi(2)
                        <= radius * radius
                })
                .count();
            near >= cap
        })
    }

    /// Un élément de séquence : crocs (programmés) ou mobs invoqués.
    fn perform(
        &mut self,
        id: u64,
        element: &Element,
        aim: Option<[f32; 3]>,
        cache: &mut ChunkCache,
        out: &mut SpellOutput,
    ) {
        let Some(mob) = self.get(id) else {
            return;
        };
        let (feet, unique, ty, dimension) = (
            mob.base.position,
            mob.base.entity_unique_id,
            mob.kind.actor_type(),
            mob.base.dimension,
        );
        let aim_at = aim.unwrap_or([feet[0] + 1.0, feet[1], feet[2]]);
        if let Some(name) = element.sound {
            out.packets.push((
                dimension,
                packet_id::LEVEL_SOUND_EVENT,
                sound(name, feet, ty, unique),
            ));
        }
        let positions = element_positions(element, feet, aim_at);
        if element.entity == "minecraft:evocation_fang" {
            let bottom = feet[1].min(aim_at[1]).floor() as i32 - 1;
            let top = feet[1].max(aim_at[1]).floor() as i32 + 1;
            for (i, (x, z)) in positions.into_iter().enumerate() {
                let Some(y) = fang_floor(cache, x as i32, z as i32, bottom, top) else {
                    continue;
                };
                let mut base = fang_entity(unique, [x, y, z]);
                base.dimension = dimension;
                self.fangs.push(Fang {
                    base,
                    owner: id,
                    delay: i as u32 * element.per_summon,
                    age: None,
                });
            }
            return;
        }
        let Some(kind) = MobKind::parse(element.entity) else {
            return;
        };
        let target = self.target_of(id);
        let difficulty = self.difficulty;
        for (x, z) in positions {
            let mut summoned = self.spawn(kind, [x, feet[1], z]);
            let rid = summoned.base.entity_runtime_id;
            summoned.spawned_in_world(&[], difficulty);
            summoned.base.dimension = dimension;
            summoned
                .base
                .set_metadata(OWNER_KEY, 7, MetadataValue::Long(unique));
            if element.damage_timer {
                let seconds = rand::thread_rng().gen_range(VEX_TIMER_SECONDS);
                summoned.spell.damage_timer = Some((seconds * 20, 0));
            }
            if let Some(stored) = self.get_mut(rid) {
                stored.base = summoned.base;
                stored.equipment = summoned.equipment;
                stored.spell = summoned.spell;
            }
            // Le vex reçoit la cible de l'évocateur (clé 6 dès le tick d'apparition chez BDS).
            if let Some(target) = target {
                self.set_aggro(rid, target);
            }
        }
    }

    /// Événement `wololo` : le mouton bleu devient rouge.
    fn wololo(&mut self, sheep: u64, out: &mut SpellOutput) {
        use crate::entity_interact::state::{keys, set_meta, types};
        let Some(mob) = self.get_mut(sheep) else {
            return;
        };
        if mob.state.color != BLUE || mob.health() <= 0.0 {
            return;
        }
        mob.state.color = RED;
        set_meta(
            &mut mob.base,
            keys::COLOR,
            types::BYTE,
            MetadataValue::Byte(RED),
        );
        out.metadata.push((
            mob.base.entity_unique_id,
            mob.base.metadata_delta_packet(&[keys::COLOR]),
        ));
    }

    /// Minuterie des vex invoqués : un point retiré par seconde une fois le délai écoulé.
    fn tick_damage_timers(&mut self, dimension: i32, out: &mut SpellOutput) {
        for mob in self.all_mut() {
            if mob.base.dimension != dimension {
                continue;
            }
            let Some((delay, next)) = mob.spell.damage_timer else {
                continue;
            };
            mob.spell.damage_timer = Some(if delay > 0 {
                (delay - 1, 0)
            } else if next == 0 {
                out.damage
                    .push((mob.base.entity_runtime_id, 1.0, DamageCause::Custom));
                (0, VEX_DAMAGE_INTERVAL - 1)
            } else {
                (0, next - 1)
            });
        }
    }

    /// Crocs : apparition à la fin de leur délai, coup au tick 1, sons au tick 2, retrait au tick 11.
    fn tick_fangs(&mut self, dimension: i32, players: &[PlayerSnapshot], out: &mut SpellOutput) {
        let mut fangs = std::mem::take(&mut self.fangs);
        fangs.retain_mut(|fang| {
            if fang.base.dimension != dimension {
                return true;
            }
            let age = match fang.age {
                None if fang.delay > 0 => {
                    fang.delay -= 1;
                    return true;
                }
                None => 0,
                Some(age) => age + 1,
            };
            fang.age = Some(age);
            let (pos, unique) = (fang.base.position, fang.base.entity_unique_id);
            let rid = fang.base.entity_runtime_id;
            let ty = "minecraft:evocation_fang";
            match age {
                0 => {
                    out.packets.push((
                        dimension,
                        packet_id::ADD_ACTOR,
                        fang.base.add_actor_packet(),
                    ));
                }
                FANG_REMOVE_AT => {
                    out.packets.push((
                        dimension,
                        packet_id::REMOVE_ACTOR,
                        fang.base.remove_packet(),
                    ));
                    return false;
                }
                1 => {
                    out.packets.push((
                        dimension,
                        packet_id::ACTOR_EVENT,
                        crate::combat_packets::encode_actor_event(
                            rid,
                            crate::combat_packets::actor_event::ARM_SWING,
                            0,
                        ),
                    ));
                    self.fang_bite(fang, players, out);
                }
                2 => {
                    let above = [pos[0], pos[1] + 0.4, pos[2]];
                    out.packets.push((
                        dimension,
                        packet_id::LEVEL_SOUND_EVENT,
                        sound("throw", above, ty, unique),
                    ));
                    out.packets.push((
                        dimension,
                        packet_id::LEVEL_SOUND_EVENT,
                        sound("fang", pos, ty, unique),
                    ));
                }
                _ => {}
            }
            let lifetime = if age >= 10 { -1 } else { 20 - 2 * age as i32 };
            fang.base
                .set_metadata(LIFETIME_KEY, 2, MetadataValue::Int(lifetime));
            out.packets.push((
                dimension,
                packet_id::SET_ACTOR_DATA,
                fang.base.metadata_delta_packet(&[LIFETIME_KEY]),
            ));
            true
        });
        fangs.append(&mut self.fangs);
        self.fangs = fangs;
    }

    /// Coup d'un croc : joueurs et mobs dont la boîte touche la sienne (largeur 1, hauteur 0,8), sauf son
    /// lanceur.
    fn fang_bite(&self, fang: &Fang, players: &[PlayerSnapshot], out: &mut SpellOutput) {
        let p = fang.base.position;
        let touches = |feet: [f32; 3], half: f32, height: f32| {
            (feet[0] - p[0]).abs() < 0.5 + half
                && (feet[2] - p[2]).abs() < 0.5 + half
                && feet[1] < p[1] + 0.8
                && feet[1] + height > p[1]
        };
        let owner_position = self.get(fang.owner).map_or(p, |m| m.base.position);
        for player in players {
            if player.is_attackable() && touches(player.position, 0.3, 1.8) {
                out.hits.push(FangHit {
                    owner: fang.owner,
                    owner_position,
                    player: player.runtime_id,
                });
            }
        }
        // shortcut: les illageois sont épargnés comme dans Java (`isAlliedTo`), sans relevé sur BDS ; à
        // mesurer avec un vindicateur dans les crocs.
        for mob in self.all() {
            let id = mob.base.entity_runtime_id;
            let illager = crate::mob_definitions::get(mob.kind.actor_type())
                .is_some_and(|d| d.families.iter().any(|f| f == "illager"));
            let (width, height) = mob.box_size();
            if id != fang.owner
                && !illager
                && mob.base.dimension == fang.base.dimension
                && mob.health() > 0.0
                && touches(mob.base.position, width / 2.0, height)
            {
                out.damage.push((id, FANG_DAMAGE, DamageCause::Magic));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evoker_spells() -> &'static Spells {
        spells_of(MobKind::Evoker).expect("sorts de l'évocateur")
    }

    #[test]
    fn evoker_reads_its_three_spells_and_the_wololo() {
        let s = evoker_spells();
        assert_eq!(s.summons.len(), 3);
        let near = &s.summons[0];
        assert_eq!((near.cast, near.cooldown, near.max), (40, 100, 3.0));
        assert_eq!(near.color, -10_072_743);
        assert_eq!(near.sequence[0].delay, 20);
        assert_eq!(near.sequence[1].delay, 3);
        let vex = &s.summons[2];
        assert_eq!((vex.cast, vex.cooldown, vex.weight), (100, 340, 1));
        assert_eq!(vex.color, -5_000_244);
        assert!(vex.sequence[0].damage_timer);
        assert_eq!(vex.sequence[0].cap, Some((8, 16.0)));
        let wololo = &s.events[0];
        assert_eq!(wololo.color, -5_013_453);
        assert_eq!(wololo.event, Some(("wololo", 40)));
    }

    #[test]
    fn fang_circles_land_where_bds_puts_them() {
        let s = evoker_spells();
        let center = [2.5, -60.0, 0.5];
        let aim = [0.5, -60.0, 0.5];
        let mut first = element_positions(&s.summons[0].sequence[0], center, aim);
        first.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(
            first,
            [(1.0, 0.0), (2.0, -1.0), (2.0, 1.0), (3.0, -1.0), (3.0, 1.0)]
        );
        let mut second = element_positions(&s.summons[0].sequence[1], center, aim);
        second.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(
            second,
            [
                (0.0, -2.0),
                (0.0, 0.0),
                (0.0, 2.0),
                (2.0, -2.0),
                (2.0, 3.0),
                (4.0, -2.0),
                (4.0, 2.0),
                (5.0, 0.0)
            ]
        );
    }

    #[test]
    fn vexes_appear_around_the_evoker_like_bds() {
        let vex = &evoker_spells().summons[2].sequence[0];
        let mut at = element_positions(vex, [6.5, -60.0, 0.5], [0.5, -60.0, 0.5]);
        at.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(at, [(5.0, 0.0), (6.0, -1.0), (7.0, 1.0)]);
    }

    /// Évocateur à deux blocs d'un joueur en survie sur le monde plat : il lance un sort dès qu'il a sa
    /// cible, reste sur place pendant le sort, et ses crocs (ou ses vex) finissent par toucher le joueur.
    #[test]
    fn evoker_casts_at_its_target_and_fangs_bite() {
        let dir = std::env::temp_dir().join(format!("mc-rs-spells-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        cache.get_chunk(0, 0);
        let mut mobs = MobEntityManager::new();
        let evoker = mobs
            .spawn(MobKind::Evoker, [2.5, -60.0, 0.5])
            .base
            .entity_runtime_id;
        mobs.set_aggro(evoker, 7);
        let players = [PlayerSnapshot {
            runtime_id: 7,
            position: [0.5, -60.0, 0.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        }];
        let first = mobs.tick(&mut cache, &players, true);
        assert!(mobs.get(evoker).unwrap().spell.casting());
        assert!(mobs
            .get(evoker)
            .unwrap()
            .base
            .has_entity_flag(entity_flags::CASTING));
        assert!(!first.metadata_updates.is_empty());
        let start = mobs.get(evoker).unwrap().base.position;
        let (mut fangs_seen, mut bitten, mut vexes) = (false, false, 0);
        for _ in 0..30 {
            let r = mobs.tick(&mut cache, &players, true);
            // Il ne marche plus (glissement de son élan seulement).
            let now = mobs.get(evoker).unwrap().base.position;
            assert!((now[0] - start[0]).abs() + (now[2] - start[2]).abs() < 0.05);
            fangs_seen |= r
                .dimension_packets
                .iter()
                .any(|(_, id, _)| *id == packet_id::ADD_ACTOR);
            bitten |= r
                .fang_hits
                .iter()
                .any(|h| h.player == 7 && h.owner == evoker);
            vexes = mobs.all().filter(|m| m.kind == MobKind::Vex).count();
        }
        // Sort du cercle (poids 3) ou des vex (poids 1, qui arrivent au bout de 5 s).
        assert!(fangs_seen == bitten);
        assert!(bitten || vexes == 0);
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Sans cible, l'évocateur rougit le mouton bleu proche 2 s après le début du sort, puis attend 5 s.
    #[test]
    fn wololo_turns_the_blue_sheep_red() {
        let dir = std::env::temp_dir().join(format!("mc-rs-wololo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut cache = ChunkCache::new(&dir, 1, "flat");
        cache.get_chunk(0, 0);
        let mut mobs = MobEntityManager::new();
        let evoker = mobs
            .spawn(MobKind::Evoker, [1.5, -60.0, 6.5])
            .base
            .entity_runtime_id;
        let sheep = mobs
            .spawn(MobKind::Sheep, [4.5, -60.0, 4.5])
            .base
            .entity_runtime_id;
        mobs.get_mut(sheep).unwrap().state.color = BLUE;
        let mut out = SpellOutput::default();
        for tick in 0..=40 {
            mobs.tick_spells(&mut cache, &[], &mut out);
            let color = mobs.get(sheep).unwrap().state.color;
            assert_eq!(color, if tick < 40 { BLUE } else { RED }, "tick {tick}");
        }
        assert!(mobs.get(evoker).unwrap().spell.casting());
        // Une seule clé 3 dans les métadonnées du mouton, à rouge (le paquet envoyé la reprend).
        let colors: Vec<_> = mobs
            .get(sheep)
            .unwrap()
            .base
            .metadata
            .iter()
            .filter(|(k, _, _)| *k == crate::entity_interact::state::keys::COLOR)
            .map(|(_, _, v)| v.clone())
            .collect();
        assert_eq!(colors, vec![MetadataValue::Byte(RED)]);
        for _ in 0..20 {
            mobs.tick_spells(&mut cache, &[], &mut out);
        }
        let caster = &mobs.get(evoker).unwrap().spell;
        assert!(!caster.casting());
        assert!(caster.event_cooldown > 0);
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Vex invoqué : rien pendant le délai, puis un point par seconde (cause −1).
    #[test]
    fn summoned_vex_loses_a_point_every_second() {
        let mut mobs = MobEntityManager::new();
        let vex = mobs
            .spawn(MobKind::Vex, [0.5, -59.0, 0.5])
            .base
            .entity_runtime_id;
        mobs.get_mut(vex).unwrap().spell.damage_timer = Some((3, 0));
        let mut hits = Vec::new();
        for tick in 0..45 {
            let mut out = SpellOutput::default();
            mobs.tick_damage_timers(0, &mut out);
            hits.extend(out.damage.iter().map(|d| (tick, d.1, d.2)));
        }
        assert_eq!(
            hits,
            [
                (3, 1.0, DamageCause::Custom),
                (23, 1.0, DamageCause::Custom),
                (43, 1.0, DamageCause::Custom)
            ]
        );
    }

    #[test]
    fn evoker_always_drops_a_totem() {
        // BDS 1.26.66.1 : un totem d'immortalité à chaque mort (deux évocateurs tués).
        let drops = crate::loot_table::roll_entity_loot(
            "minecraft:evocation_illager",
            crate::loot_table::LootContext {
                killed_by_player: true,
                killed_by_pet: false,
                is_baby: false,
                on_fire: false,
                looting_level: 0,
            },
        );
        assert!(drops
            .iter()
            .any(|(name, n)| name == "minecraft:totem" && *n == 1));
    }

    #[test]
    fn line_of_fangs_starts_next_to_the_evoker() {
        let line = &evoker_spells().summons[1].sequence[0];
        assert_eq!((line.count, line.per_summon), (16, 1));
        let at = element_positions(line, [16.3, -60.0, 4.32], [0.5, -60.0, 0.5]);
        assert_eq!(
            &at[..4],
            [(15.0, 4.0), (13.0, 3.0), (12.0, 3.0), (11.0, 3.0)]
        );
    }
}
