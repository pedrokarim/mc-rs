//! One mob's tick: timers, despawn, teleport, then what the world does to it once it moved.

use super::movement::move_mob;
use super::signals::think;
use super::*;

/// One mob's tick: timers, AI, movement, then what the world does to it. True when it despawns.
pub(super) fn tick_mob(
    entity_id: u64,
    entity: &mut MobEntity,
    mut ai: Option<&mut AiComponent>,
    chunk_cache: &mut ChunkCache,
    context: &TickContext,
    out: &mut TickResult,
    bee_requests: &mut BeeRequests,
) -> bool {
    if let Some(ai) = ai.as_deref_mut() {
        ai.memory.mate_target = if entity.in_love > 0 {
            mate_for(
                &context.lovers,
                entity_id,
                entity.kind,
                entity.base.position,
            )
        } else {
            None
        };
        entity.mate_ticks = match ai.memory.mate_target {
            Some(_) => entity.mate_ticks + 1,
            None => 0,
        };
    }

    // Ne ticke que les mobs de la dimension de ce cache (refactor entités
    // par dimension) : un mob du Nether ne doit pas être tické/déplacé
    // contre le terrain de l'overworld.
    if entity.base.dimension != chunk_cache.dimension() {
        return false;
    }
    if entity.kind == MobKind::Bat {
        entity.net.initialize(&entity.base);
    }
    if std::mem::take(&mut entity.defer_initial_tick) {
        return false;
    }
    // Hors de la zone simulée, comme une entité au-delà de la distance de simulation de BDS : sa
    // physique et son IA liraient un chunk absent, chargé alors sur la boucle principale.
    if !neighbour_chunks_loaded(chunk_cache, entity.base.position) {
        return false;
    }

    entity.attack_time = entity.attack_time.saturating_sub(1);
    if despawns(entity, context.players) {
        return true;
    }
    grow(entity, out);
    if teleport(entity, chunk_cache, context.is_day, out) {
        return false;
    }

    // --- IA : sensors → behaviors → controllers (marche demandée, saut, regard) ---
    // Tournée AVANT la physique, qui applique ensuite la marche demandée
    // (`mob_physics::travel`). `self.ai` et
    // `self.entities` sont des champs disjoints → emprunts mut OK.
    // Monture dirigée par un joueur : sa position vient du joueur
    // (`entity_interact::riding`), ni IA ni physique ici.
    // Villageois couché : immobile jusqu'au réveil (`entity_interact::villager_life`).
    if entity.state.player_controlled || entity.state.vehicle.is_some() || entity.state.sleeping() {
        return false;
    }
    if waits_for_shoulder(
        entity_id,
        entity,
        ai.as_deref_mut(),
        context.players,
        bee_requests,
    ) {
        return false;
    }
    let ai_enabled = run_ai(
        entity_id,
        entity,
        ai.as_deref_mut(),
        chunk_cache,
        context,
        out,
        bee_requests,
    );

    let old_position = entity.base.position;
    let (walk, jump) = walk_intent(entity, ai.as_deref(), ai_enabled);
    let Some(feet_in_water) = move_mob(
        entity_id,
        entity,
        chunk_cache,
        walk,
        jump,
        old_position,
        out,
    ) else {
        return false;
    };
    show_moving(entity, old_position, out);
    burn_in_daylight(
        entity_id,
        entity,
        chunk_cache,
        context.is_day,
        feet_in_water,
        out,
    );
    if context.mob_griefing {
        eat_grass(entity, chunk_cache, out);
    }
    false
}

/// Kinetic weapon handed to the AI, then the AI's turn unless the mob casts a spell. Returns whether the AI may
/// move the mob this tick.
fn run_ai(
    entity_id: u64,
    entity: &mut MobEntity,
    mut ai: Option<&mut AiComponent>,
    chunk_cache: &mut ChunkCache,
    context: &TickContext,
    out: &mut TickResult,
    bee_requests: &mut BeeRequests,
) -> bool {
    // Assis (loup, chat, perroquet apprivoisés) ou objet : pas d'IA. Pendant un sort, l'évocateur
    // reste sur place (`mob_spells`).
    // Wither en charge : immobile, sans attaque (`mob_wither`).
    let ai_enabled = !entity.state.frozen() && !entity.wither.charging();
    if let Some(ai) = ai.as_deref_mut() {
        ai.memory.kinetic_wielder = context.drivers.get(&entity_id).copied().or_else(|| {
            kinetic::has_spear(entity).then(|| Wielder {
                runtime_id: entity_id,
                position: entity.base.position,
                speed: entity.kind.movement_speed(),
                mounted: false,
            })
        });
    }
    if let (true, Some(ai)) = (ai_enabled, ai) {
        if entity.spell.casting() {
            ai.memory.move_target = None;
            ai.memory.walk = None;
            ai.memory.route.clear();
            ai.memory.clear_move_direction();
        } else {
            think(
                entity_id,
                entity,
                ai,
                chunk_cache,
                context,
                out,
                bee_requests,
            );
        }
    }
    ai_enabled
}

/// The walk and jump the AI asked for, the walk scaled by the mob's speed effects.
fn walk_intent(
    entity: &MobEntity,
    ai: Option<&AiComponent>,
    ai_enabled: bool,
) -> (Option<crate::mob_physics::WalkIntent>, bool) {
    match ai {
        Some(ai) if ai_enabled => (
            ai.memory.walk.map(|mut w| {
                w.speed *= crate::mob_effects::speed_factor(entity);
                w
            }),
            ai.memory.jump,
        ),
        _ => (None, false),
    }
}

/// MOVING flag of the zombie horse and its rider, from how far they went this tick.
fn show_moving(entity: &mut MobEntity, old_position: [f32; 3], out: &mut TickResult) {
    if entity.kind == MobKind::ZombieHorse || entity.zombie_rider {
        let [x, _, z] = entity.base.position;
        let moving = (x - old_position[0]).hypot(z - old_position[2]) > 0.02;
        if entity.base.set_entity_flag(entity_flags::MOVING, moving) {
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.metadata_delta_packet(&[0]),
            ));
        }
    }
}

/// Disparition loin des joueurs.
fn despawns(entity: &mut MobEntity, players: &[PlayerSnapshot]) -> bool {
    entity.no_action_ticks = entity.no_action_ticks.saturating_add(1);
    // Le cavalier créé par addrider disparaît aussi. BDS n'écrit ni NaturalSpawn ni
    // Persistent dans sa sauvegarde (cx-rythme-nuit-base-bds-05).
    if (entity.natural.is_some() || entity.zombie_rider)
        && entity.kind.can_despawn()
        && !entity.state.persistent(entity.kind)
        && !entity.persistence_required
        && !players.is_empty()
    {
        let nearest_sq = players
            .iter()
            .map(|p| {
                let dx = (p.position[0] - entity.base.position[0]) as f64;
                let dy = (p.position[1] - entity.base.position[1]) as f64;
                let dz = (p.position[2] - entity.base.position[2]) as f64;
                dx * dx + dy * dy + dz * dz
            })
            .fold(f64::MAX, f64::min);
        return should_despawn(
            &mut entity.no_action_ticks,
            nearest_sq,
            &mut rand::thread_rng(),
        );
    }
    false
}

/// Timers de reproduction + croissance des bébés.
fn grow(entity: &mut MobEntity, out: &mut TickResult) {
    if entity.in_love > 0 {
        entity.in_love -= 1;
        if entity.in_love == 0 && entity.base.set_entity_flag(entity_flags::IN_LOVE, false) {
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.actor_data_packet(),
            ));
        }
    }
    if entity.breed_cooldown > 0 {
        entity.breed_cooldown -= 1;
    }
    if entity.baby {
        entity.baby_age += 1;
        if entity.baby_age >= BABY_GROW_TICKS {
            entity.baby = false;
            entity.base.set_entity_flag(entity_flags::BABY, false);
            entity.base.set_scale(1.0);
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.actor_data_packet(),
            ));
        }
    }
}

/// Téléportation de l'enderman (`mob_teleport`) : au hasard, au soleil, ou blessé. True when it jumped, which
/// ends its tick.
fn teleport(
    entity: &mut MobEntity,
    chunk_cache: &mut ChunkCache,
    is_day: bool,
    out: &mut TickResult,
) -> bool {
    if !entity.kind.teleports() {
        return false;
    }
    let height = entity.box_size().1;
    let in_sunlight = is_day && sky_exposed(chunk_cache, entity.base.position, height);
    let random = crate::mob_teleport::due(&mut entity.teleport_delay, in_sunlight);
    // shortcut: blessé, l'enderman essaie jusqu'à 64 destinations (`EnderMan::hurt` de Java), la téléportation sur coup n'a pas pu être relevée sur BDS (`special2.json`, coup manqué) ; à mesurer avec un coup qui porte.
    let attempts = if entity.teleport_pending {
        64
    } else {
        u32::from(random)
    };
    entity.teleport_pending = false;
    let from = entity.base.position;
    let Some(to) = (0..attempts).find_map(|_| crate::mob_teleport::destination(chunk_cache, from))
    else {
        return false;
    };
    entity.base.position = to;
    entity.base.velocity = [0.0, 0.0, 0.0];
    // Saut net côté client (ForceMove du prochain MoveActorDelta).
    entity.net.force_move = true;
    for (packet, bytes) in crate::mob_teleport::sounds(from, to) {
        out.viewer_packets
            .push((entity.base.entity_unique_id, packet, bytes));
    }
    // physique reprend au tick suivant
    true
}

/// Perroquet sauvegardé sur une épaule, ou dont le joueur s'est reconnecté (nouvel identifiant
/// d'exécution) : il attend son propriétaire sans bouger, puis remonte à sa place. Relevé `volants_shoulder`
/// (BDS 1.26.70.3) : après un redémarrage, SetActorData de la clé 56 puis SetActorLink de type 1 dès que
/// le joueur est en jeu. True while the parrot waits, which ends its tick.
fn waits_for_shoulder(
    entity_id: u64,
    entity: &MobEntity,
    ai: Option<&mut AiComponent>,
    players: &[PlayerSnapshot],
    bee_requests: &mut BeeRequests,
) -> bool {
    let Some(owner) = entity.state.shoulder_owner else {
        return false;
    };
    let carrier = players
        .iter()
        .find(|p| crate::player_registry::unique_id_of(p.runtime_id) == owner);
    let riding = ai.as_deref().and_then(|ai| ai.memory.shoulder);
    match carrier {
        None => true,
        Some(p) if riding != Some(p.runtime_id) => {
            if let Some(ai) = ai {
                ai.memory.shoulder = None;
            }
            bee_requests.push((
                entity_id,
                FlightRequest::Mount {
                    player: p.runtime_id,
                },
            ));
            true
        }
        Some(_) => false,
    }
}

/// Sun-burning : morts-vivants brûlant en plein jour à découvert.
fn burn_in_daylight(
    entity_id: u64,
    entity: &mut MobEntity,
    chunk_cache: &ChunkCache,
    is_day: bool,
    feet_in_water: bool,
    out: &mut TickResult,
) {
    if !entity.kind.burns_in_daylight() {
        return;
    }
    let height = entity.box_size().1;
    let burning =
        is_day && !feet_in_water && sky_exposed(chunk_cache, entity.base.position, height);
    // Toggle du flag ONFIRE (broadcast SetActorData uniquement si changement).
    if entity.base.set_entity_flag(entity_flags::ONFIRE, burning) {
        out.metadata_updates.push((
            entity.base.entity_unique_id,
            entity.base.actor_data_packet(),
        ));
    }
    if burning {
        // 1 PV dès le premier tick au soleil, puis toutes les 20 ticks : sur BDS
        // 1.26.66.1, le zombie invoqué en plein jour prend son premier point de feu
        // dans le même paquet que son AddActor (survie-combat), puis un par seconde.
        if entity.fire_tick.is_multiple_of(20) {
            out.damage_requests
                .push((entity_id, 1.0, DamageCause::FireTick));
        }
        entity.fire_tick += 1;
    } else {
        entity.fire_tick = 0;
    }
}

/// Mouton tondu qui mange l'herbe → repousse sa laine (C3).
fn eat_grass(entity: &mut MobEntity, chunk_cache: &mut ChunkCache, out: &mut TickResult) {
    if entity.kind != MobKind::Sheep || !entity.sheared || entity.baby {
        return;
    }
    let fx = entity.base.position[0].floor() as i32;
    let fy = entity.base.position[1].floor() as i32 - 1; // bloc sous les pieds
    let fz = entity.base.position[2].floor() as i32;
    if chunk_cache.get_block(fx, fy, fz) == BLOCKS.grass_block {
        entity.eat_grass_timer += 1;
        // ~5 s de broutage (100 ticks de jeu).
        if entity.eat_grass_timer >= 100 {
            entity.eat_grass_timer = 0;
            chunk_cache.set_block(fx, fy, fz, BLOCKS.dirt);
            out.block_changes.push(([fx, fy, fz], BLOCKS.dirt));
            // Repousse la laine.
            entity.sheared = false;
            entity.base.set_entity_flag(entity_flags::SHEARED, false);
            out.metadata_updates.push((
                entity.base.entity_unique_id,
                entity.base.actor_data_packet(),
            ));
        }
    } else {
        entity.eat_grass_timer = 0;
    }
}
