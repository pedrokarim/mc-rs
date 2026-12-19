//! The projectiles, effect clouds, fireworks, hooks and eyes of ender of the server, ticked and synced.

use super::*;

impl ProjectileManager {
    /// Explosions des charges arrivées depuis le dernier appel.
    pub fn take_charge_explosions(
        &mut self,
    ) -> Vec<(i32, crate::explosion::Explosion, Option<u64>)> {
        std::mem::take(&mut self.charge_explosions)
    }

    /// Cloud left by a mob (flames of the perched dragon).
    pub fn spawn_cloud(&mut self, cloud: EffectCloud) {
        self.queued_clouds.push(cloud);
    }

    /// Projectile tiré par un mob ou un distributeur.
    pub fn launch(&mut self, projectile: Projectile) {
        self.queued.push(projectile);
    }

    /// Projectile de `/summon` (`Projectile::summoned`).
    pub fn summon(&mut self, projectile: Projectile) {
        self.summoned.push(projectile);
    }

    /// Fusée de `/summon` (`Firework::summoned`).
    pub fn summon_firework(&mut self, firework: Firework) {
        self.summoned_fireworks.push(firework);
    }

    /// Projectiles et fusées vus par les sélecteurs des commandes (`object_entities.rs`).
    pub fn objects(&self) -> Vec<crate::object_entities::ObjectEntity> {
        let projectiles = self
            .projectiles
            .iter()
            .chain(&self.queued)
            .chain(&self.summoned)
            .filter(|p| !p.despawn)
            .map(|p| {
                let (width, height) = p.kind.size();
                crate::object_entities::ObjectEntity {
                    runtime_id: p.runtime_id(),
                    actor_type: p.actor_type(),
                    position: to_f32(p.position),
                    dimension: p.dimension,
                    size: [width as f32, height as f32],
                }
            });
        let fireworks = self
            .fireworks
            .iter()
            .chain(&self.summoned_fireworks)
            .filter(|f| !f.despawn)
            .map(|f| crate::object_entities::ObjectEntity {
                runtime_id: f.runtime_id(),
                actor_type: "minecraft:fireworks_rocket",
                position: f.position(),
                dimension: f.dimension,
                size: [0.25, 0.25],
            });
        projectiles.chain(fireworks).collect()
    }

    /// `/kill` : le projectile ou la fusée disparaît au prochain tick de jeu, sans effet (BDS 1.26.66.1 : seul
    /// le RemoveActor part). `false` si l'identifiant n'est pas à ce module.
    pub fn remove(&mut self, runtime_id: u64) -> bool {
        self.summoned.retain(|p| p.runtime_id() != runtime_id);
        self.summoned_fireworks
            .retain(|f| f.runtime_id() != runtime_id);
        if let Some(p) = self
            .projectiles
            .iter_mut()
            .chain(self.queued.iter_mut())
            .find(|p| p.runtime_id() == runtime_id)
        {
            p.despawn = true;
            return true;
        }
        if let Some(f) = self
            .fireworks
            .iter_mut()
            .find(|f| f.runtime_id() == runtime_id)
        {
            f.despawn = true;
            return true;
        }
        false
    }

    /// `/tp` : nouvelle position, envoyée au prochain `sync`. Une flèche plantée reste plantée, en l'air s'il le
    /// faut (BDS 1.26.66.1).
    pub fn teleport(&mut self, runtime_id: u64, feet: [f32; 3]) -> bool {
        if let Some(p) = self
            .projectiles
            .iter_mut()
            .chain(self.queued.iter_mut())
            .chain(self.summoned.iter_mut())
            .find(|p| p.runtime_id() == runtime_id)
        {
            p.position = to_f64(feet);
            p.last_position = p.position;
            p.send_move = true;
            return true;
        }
        if let Some(f) = self
            .fireworks
            .iter_mut()
            .chain(self.summoned_fireworks.iter_mut())
            .find(|f| f.runtime_id() == runtime_id)
        {
            f.teleport(feet);
            return true;
        }
        false
    }

    /// Dimension et pieds de chaque projectile en vol ou planté (plaques de pression, fil).
    pub fn positions(&self) -> impl Iterator<Item = (i32, [f32; 3])> + '_ {
        self.projectiles
            .iter()
            .chain(&self.queued)
            .map(|p| (p.dimension, to_f32(p.position)))
    }

    /// Un tick de jeu des yeux de l'Ender : vol, diffusion, puis l'objet ou l'œil brisé à la fin.
    fn tick_ender_eyes(&mut self, world: &mut World) {
        for eye in &mut self.ender_eyes {
            let ending = eye.update();
            eye.sync(world);
            if let Some(ending) = ending {
                eye_of_ender::EnderEye::end(world, eye.dimension(), ending);
            }
        }
        self.ender_eyes.retain(|e| !e.despawn);
    }

    /// Un tick serveur : prend les projectiles lancés par les joueurs (`spawnToAll`), et tous
    /// les 5 ticks fait avancer projectiles et nuages d'un tick de jeu.
    pub fn tick(
        &mut self,
        worlds: &Worlds,
        world: &mut World,
        weather: &WorldState,
        lightning: &mut Lightning,
    ) {
        self.take_launched(world);

        self.accumulator += 1;
        if self.accumulator < SERVER_TICKS_PER_GAME_TICK {
            return;
        }
        self.accumulator = 0;
        self.tick_ender_eyes(world);
        if self.projectiles.is_empty()
            && self.clouds.is_empty()
            && self.queued_clouds.is_empty()
            && self.fireworks.is_empty()
            && self.hooks.is_empty()
        {
            return;
        }
        self.reel_hooks(world);

        let dimensions = self.dimensions();
        // Joueurs qui peuvent reprendre leur trident (vivants, hors spectateurs).
        let owners: Vec<(u64, i32, Vec3)> = world
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.is_alive() && c.gamemode != 3)
            .map(|c| (c.entity_runtime_id, c.current_dimension, to_f64(c.position)))
            .collect();
        let feet_of = feet_of(world);
        for projectile in &mut self.projectiles {
            projectile.owner_eye = projectile.owner.and_then(|o| {
                owners
                    .iter()
                    .find(|(id, _, _)| *id == o)
                    .map(|&(_, dim, eye)| (dim, eye))
            });
        }

        let mut hits = Hits::default();
        for dimension in dimensions {
            self.update_dimension(worlds, world, weather, dimension, &feet_of, &mut hits);
        }
        let after_sync = self.apply_events(world, lightning, hits.events);
        apply_hits(
            world,
            &self.fireworks,
            hits.blasts,
            hits.hooks,
            !after_sync.is_empty(),
        );
        self.sync_all(world);
        for event in after_sync {
            apply(world, lightning, event);
        }
        self.projectiles.retain(|p| !p.despawn);
        self.clouds.retain(|c| !c.despawn);
        self.fireworks.retain(|f| !f.despawn);
        self.hooks.retain(|h| !h.despawn);
    }

    /// Projectiles, fireworks, hooks and eyes of ender launched since the last server tick, `/summon` included:
    /// taken in and shown.
    fn take_launched(&mut self, world: &mut World) {
        let mut launched = std::mem::take(&mut self.queued);
        let mut fireworks = Vec::new();
        let mut hooks = Vec::new();
        let mut eyes = Vec::new();
        for conn in world.connections.values_mut() {
            launched.append(&mut conn.player.launched);
            fireworks.append(&mut conn.player.fireworks);
            hooks.extend(conn.player.cast_hook.take());
            eyes.append(&mut conn.player.ender_eyes);
        }
        for eye in &mut eyes {
            eye.sync(world);
        }
        // `/summon` : AddActor, puis le son `disappeared` et les métadonnées dans le même tick.
        let mut summoned = std::mem::take(&mut self.summoned);
        for projectile in &mut summoned {
            sync(world, projectile);
            projectile.pending = projectile.summoned_spawn_packets();
            let extra = std::mem::take(&mut projectile.after_spawn);
            projectile.pending.splice(1..1, extra);
            sync(world, projectile);
        }
        launched.append(&mut summoned);
        fireworks.append(&mut self.summoned_fireworks);
        self.ender_eyes.append(&mut eyes);
        if !launched.is_empty() {
            for projectile in launched.iter_mut().filter(|p| !p.hidden_until_moved) {
                sync(world, projectile);
                if !projectile.after_spawn.is_empty() {
                    projectile.pending = std::mem::take(&mut projectile.after_spawn);
                    sync(world, projectile);
                }
            }
            self.projectiles.append(&mut launched);
        }
        for firework in &mut fireworks {
            firework.sync(world);
        }
        self.fireworks.append(&mut fireworks);
        for hook in &mut hooks {
            hook.sync(world);
        }
        self.hooks.append(&mut hooks);
    }

    /// Dimensions that hold a projectile, a cloud, a firework or a hook.
    fn dimensions(&self) -> Vec<i32> {
        let mut dimensions: Vec<i32> = self
            .projectiles
            .iter()
            .map(|p| p.dimension)
            .chain(self.clouds.iter().map(|c| c.dimension))
            .chain(self.fireworks.iter().map(|f| f.dimension))
            .chain(self.hooks.iter().map(|h| h.dimension))
            .collect();
        dimensions.sort_unstable();
        dimensions.dedup();
        dimensions
    }

    /// One game tick of the projectiles, fireworks, hooks and clouds of `dimension`, then the pickups there.
    fn update_dimension(
        &mut self,
        worlds: &Worlds,
        world: &mut World,
        weather: &WorldState,
        dimension: i32,
        feet_of: &[(u64, i32, Vec3)],
        hits: &mut Hits,
    ) {
        let mut rng = rand::thread_rng();
        let thundering = weather.is_thunderstorm();
        let targets = targets_in(world, dimension);
        let cache_arc = worlds.arc(dimension);
        let Ok(mut cache) = cache_arc.lock() else {
            return;
        };
        for projectile in self
            .projectiles
            .iter_mut()
            .filter(|p| p.dimension == dimension && !p.despawn)
        {
            // Tronçon déchargé : l'entité part avec lui.
            let (x, z) = (
                projectile.position[0].floor() as i32,
                projectile.position[2].floor() as i32,
            );
            if !cache.is_loaded(x, z) {
                projectile.despawn = true;
                continue;
            }
            projectile.update(&mut cache, &targets, thundering, &mut hits.events);
        }
        for (index, firework) in self.fireworks.iter_mut().enumerate() {
            if firework.dimension != dimension || firework.despawn {
                continue;
            }
            let owner_feet = firework.attached_to().and_then(|o| {
                feet_of
                    .iter()
                    .find(|(id, dim, _)| *id == o && *dim == dimension)
                    .map(|&(_, _, feet)| feet)
            });
            if let Some(blast) = firework.update(&mut cache, owner_feet, &targets) {
                hits.blasts.push((index, blast));
            }
        }
        for hook in self
            .hooks
            .iter_mut()
            .filter(|h| h.dimension == dimension && !h.despawn)
        {
            let owner = feet_of
                .iter()
                .find(|(id, _, _)| *id == hook.owner)
                .map(|&(_, dimension, feet)| fishing::Owner { feet, dimension });
            if let Some(target) =
                hook.update(&mut cache, owner, &targets, weather.is_raining, &mut rng)
            {
                hits.hooks.push((hook.owner, target));
            }
        }
        drop(cache);
        for cloud in self
            .clouds
            .iter_mut()
            .filter(|c| c.dimension == dimension && !c.despawn)
        {
            for (runtime_id, effects) in cloud.update(&targets) {
                apply_cloud_effects(world, runtime_id, &effects);
            }
        }
        self.pick_up(world, dimension, &targets);
    }

    /// Applies the events of the tick, the queued clouds first; returns those to apply after the sync.
    fn apply_events(
        &mut self,
        world: &mut World,
        lightning: &mut Lightning,
        events: Vec<Event>,
    ) -> Vec<Event> {
        let queued_clouds = std::mem::take(&mut self.queued_clouds);
        let mut after_sync = Vec::new();
        for event in queued_clouds
            .into_iter()
            .map(|cloud| Event::Cloud(Box::new(cloud)))
            .chain(events)
        {
            match event {
                Event::Cloud(mut cloud) => {
                    cloud.sync(world);
                    self.clouds.push(*cloud);
                }
                Event::AfterSync(event) => after_sync.push(*event),
                Event::WitherSkull {
                    dimension,
                    center,
                    owner,
                    hit,
                } => {
                    if let Some(target) = hit {
                        wither_effect(world, target);
                    }
                    let explosion = crate::explosion::Explosion {
                        radius: crate::mob_wither::SKULL_EXPLOSION_POWER,
                        ..crate::explosion::Explosion::new(
                            crate::explosion::ExplosionSource::Wither,
                            center,
                        )
                    };
                    self.charge_explosions.push((dimension, explosion, owner));
                }
                Event::ChargeExplosion {
                    dimension,
                    explosion,
                    owner,
                } => self.charge_explosions.push((dimension, explosion, owner)),
                event => apply(world, lightning, event),
            }
        }
        after_sync
    }

    /// Sends what moved: projectiles, clouds, fireworks and hooks, and frees the rod of a hook that despawned.
    fn sync_all(&mut self, world: &mut World) {
        for projectile in &mut self.projectiles {
            sync(world, projectile);
        }
        for cloud in &mut self.clouds {
            cloud.sync(world);
        }
        for firework in &mut self.fireworks {
            firework.sync(world);
        }
        for hook in &mut self.hooks {
            hook.sync(world);
            if hook.despawn {
                if let Some(owner) = player_mut(world, hook.owner) {
                    if owner.player.fishing_hook == Some(hook.unique_id()) {
                        owner.player.fishing_hook = None;
                    }
                    owner.release_fishing_rod(hook.unique_id());
                }
            }
        }
    }
}

/// What the projectiles of a tick hit, applied once every dimension moved.
#[derive(Default)]
struct Hits {
    events: Vec<Event>,
    /// Fireworks that blew up, by index.
    blasts: Vec<(usize, firework::Blast)>,
    /// Entities caught by a hook: owner, target.
    hooks: Vec<(u64, Target)>,
}

/// Feet of the living players: runtime id, dimension, position.
fn feet_of(world: &World) -> Vec<(u64, i32, Vec3)> {
    // Pieds des joueurs vivants, pour les fusées accrochées.
    world
        .connections
        .values()
        .filter(|c| c.is_in_game() && c.is_alive())
        .map(|c| {
            (
                c.entity_runtime_id,
                c.current_dimension,
                to_f64(c.feet_position()),
            )
        })
        .collect()
}

/// Firework blasts and hook hits of the tick; `flush` when events wait for after the sync.
fn apply_hits(
    world: &mut World,
    fireworks: &[Firework],
    blasts: Vec<(usize, firework::Blast)>,
    hooks: Vec<(u64, Target)>,
    flush: bool,
) {
    for (index, blast) in blasts {
        explode_firework(world, &fireworks[index], blast);
    }
    // Allay `EntityFishingHookPhysicsComponentImpl::onHitEntity` : une attaque sans dégâts.
    for (owner, target) in hooks {
        apply_damage(
            world,
            Some(owner),
            target,
            0.0,
            [0.0; 3],
            false,
            false,
            0.0,
            true,
            false,
        );
    }
    if flush {
        // Ordre de BDS pour une flèche plantée dans un joueur : le coup (ActorEvent, santé), le retrait
        // de la flèche, puis `bow.hit`.
        world.flush();
    }
}

impl ProjectileManager {
    /// Moulinets demandés depuis le dernier tick (Allay `ItemFishingRodBaseComponentImpl::reelIn`) : prise et
    /// expérience, entité tirée vers le joueur, usure de la canne si une entité était accrochée.
    fn reel_hooks(&mut self, world: &mut World) {
        let requests: Vec<(u64, Vec3)> = world
            .connections
            .values_mut()
            .filter_map(|c| {
                std::mem::take(&mut c.player.reel_request)
                    .then(|| (c.entity_runtime_id, to_f64(c.feet_position())))
            })
            .collect();
        let mut rng = rand::thread_rng();
        for (owner, feet) in requests {
            let Some(hook) = self
                .hooks
                .iter_mut()
                .find(|h| h.owner == owner && !h.despawn)
            else {
                continue;
            };
            let reel = hook.reel(feet, &mut rng);
            let dimension = hook.dimension;
            if let Some((item, position, velocity)) = reel.catch {
                if !item.is_air() {
                    let spawn = crate::item_entities::PendingItemEntitySpawn {
                        item,
                        position,
                        velocity,
                        dimension,
                        pickup_delay: crate::item_entities::DEFAULT_PICKUP_DELAY,
                        owner: crate::item_entities::NO_OWNER,
                    };
                    crate::spawn_and_broadcast_item_entity(
                        "fishing",
                        world.connections,
                        world.raknet,
                        world.item_entities,
                        spawn,
                    );
                }
            }
            if let Some((position, amount)) = reel.experience {
                crate::spawn_and_broadcast_xp_orb(
                    world.connections,
                    world.raknet,
                    world.passive_entities,
                    dimension,
                    position,
                    amount,
                );
            }
            if let Some((target, is_player, motion)) = reel.pull {
                if is_player {
                    if let Some(conn) = player_mut(world, target) {
                        conn.add_motion(motion);
                    }
                } else if let Some(mob) = world.mob_entities.get_mut(target) {
                    mob.base.velocity = motion;
                }
            }
            if reel.caught_entity {
                if let Some(conn) = player_mut(world, owner) {
                    conn.damage_held_item(fishing::DURABILITY_COST_ENTITY);
                }
            }
        }
    }

    /// `Player::checkNearEntities` puis `onCollideWithPlayer` des flèches et tridents plantés.
    fn pick_up(&mut self, world: &mut World, dimension: i32, targets: &[Target]) {
        for projectile in self.projectiles.iter_mut().filter(|p| {
            p.dimension == dimension
                && !p.despawn
                && p.block_hit.is_some()
                && matches!(p.kind, ProjectileKind::Arrow | ProjectileKind::Trident)
        }) {
            let bbox = projectile.bbox();
            let Some(player) = targets
                .iter()
                .filter(|t| t.is_player)
                .find(|t| t.bbox.expanded(1.0, 0.5, 1.0).intersects(&bbox))
            else {
                continue;
            };
            let Some(conn) = world
                .connections
                .values_mut()
                .find(|c| c.entity_runtime_id == player.runtime_id)
            else {
                continue;
            };
            let picked = match projectile.kind {
                ProjectileKind::Arrow => conn.pick_up_arrow(projectile.pickup),
                _ => conn.pick_up_trident(&projectile.item, projectile.spawned_in_creative),
            };
            if picked {
                let payload = TakeItemActor {
                    item_actor_runtime_id: projectile.runtime_id(),
                    taker_actor_runtime_id: player.runtime_id,
                }
                .encode();
                projectile
                    .pending
                    .push((packet_id::TAKE_ITEM_ACTOR, payload));
                projectile.despawn = true;
            }
        }
    }
}

/// Joueurs (hors spectateurs) et mobs vivants de la dimension.
pub(super) fn targets_in(world: &World, dimension: i32) -> Vec<Target> {
    let mut out: Vec<Target> = world
        .connections
        .values()
        .filter(|c| {
            c.is_in_game() && c.current_dimension == dimension && c.is_alive() && c.gamemode != 3
        })
        .map(|c| Target {
            runtime_id: c.entity_runtime_id,
            bbox: Aabb::of_entity(to_f64(c.feet_position()), PLAYER_WIDTH, PLAYER_HEIGHT),
            eye: to_f64(c.position),
            is_player: true,
            actor_type: "minecraft:player",
        })
        .collect();
    out.extend(
        world
            .mob_entities
            .all()
            .filter(|m| m.base.dimension == dimension)
            .map(|m| {
                let (width, height) = m.kind.size();
                let (width, height) = (f64::from(width), f64::from(height));
                let feet = to_f64(m.base.position);
                // `EntitySizeInfo` : yeux à mi-hauteur + 0,1 par défaut.
                let eye_height = (height / 2.0 + 0.1).min(height);
                Target {
                    runtime_id: m.base.entity_runtime_id,
                    bbox: Aabb::of_entity(feet, width, height),
                    eye: [feet[0], feet[1] + eye_height, feet[2]],
                    is_player: false,
                    actor_type: m.kind.actor_type(),
                }
            }),
    );
    out
}

pub(super) fn player_mut<'a>(world: &'a mut World, runtime_id: u64) -> Option<&'a mut Connection> {
    world
        .connections
        .values_mut()
        .find(|c| c.entity_runtime_id == runtime_id && c.is_in_game())
}

/// Envoie un paquet aux joueurs de la dimension qui ont `position` dans leur champ de vue
/// (PMMP : les joueurs qui ont le tronçon chargé).
pub(super) fn broadcast_near(
    world: &mut World,
    dimension: i32,
    position: [f32; 3],
    id: u32,
    payload: &[u8],
) {
    for (addr, conn) in world.connections.iter_mut() {
        if !conn.is_in_game()
            || conn.current_dimension != dimension
            || !entity_culling::is_within_view_for(conn, position)
        {
            continue;
        }
        let pkt = conn.encode_compressed_packet(id, payload);
        let prepared = conn.prepare_for_send(pkt);
        world
            .raknet
            .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
    }
}

/// Diffuse l'état d'un projectile à ceux qui le voient : apparition, disparition, puis paquets
/// en attente, mouvement et métadonnées (`Entity::spawnTo`, `updateMovement`, `sendData`).
fn sync(world: &mut World, projectile: &mut Projectile) {
    let position = to_f32(projectile.position);
    let base = projectile.base();
    let mut packets: Vec<(u32, Vec<u8>)> = std::mem::take(&mut projectile.pending);
    if projectile.send_move {
        packets.push((
            packet_id::MOVE_ACTOR_ABSOLUTE,
            base.move_absolute_packet(projectile.on_ground, false),
        ));
    }
    if projectile.send_motion {
        packets.push((packet_id::SET_ACTOR_MOTION, base.motion_packet()));
    }
    if projectile.metadata_dirty {
        packets.push((packet_id::SET_ACTOR_DATA, base.actor_data_packet()));
    }
    projectile.send_move = false;
    projectile.send_motion = false;
    projectile.metadata_dirty = false;
    sync_entity(
        world,
        projectile.unique_id,
        projectile.dimension,
        position,
        projectile.despawn,
        &packets,
        || base.add_actor_packet(),
    );
}

/// Visibilité d'une entité du module : `AddActor` en entrant dans la vue d'un joueur,
/// `RemoveActor` en sortant ou à la disparition, les autres paquets sinon.
pub(crate) fn sync_entity(
    world: &mut World,
    unique_id: i64,
    dimension: i32,
    position: [f32; 3],
    despawn: bool,
    packets: &[(u32, Vec<u8>)],
    add_packet: impl Fn() -> Vec<u8>,
) {
    let remove = mc_rs_proto::packets::player::RemoveEntity {
        entity_unique_id: unique_id,
    }
    .encode();
    for (addr, conn) in world.connections.iter_mut() {
        if !conn.is_in_game() {
            continue;
        }
        let mut send = |conn: &mut Connection, id: u32, payload: &[u8]| {
            let pkt = conn.encode_compressed_packet(id, payload);
            let prepared = conn.prepare_for_send(pkt);
            world
                .raknet
                .send_to_session(addr, prepared, Reliability::ReliableOrdered, true);
        };
        if conn.current_dimension != dimension {
            if conn.visible_entities.remove(&unique_id) {
                send(conn, packet_id::REMOVE_ACTOR, &remove);
            }
            continue;
        }
        let transition = entity_culling::classify_transition(
            &mut conn.visible_entities,
            unique_id,
            position,
            conn.position,
            conn.view_distance,
        );
        match transition {
            VisibilityTransition::StillHidden => {}
            VisibilityTransition::JustLeft => send(conn, packet_id::REMOVE_ACTOR, &remove),
            VisibilityTransition::JustEntered => {
                if !despawn {
                    send(conn, packet_id::ADD_ACTOR, &add_packet());
                } else {
                    conn.visible_entities.remove(&unique_id);
                }
            }
            VisibilityTransition::StillVisible => {
                for (id, payload) in packets {
                    send(conn, *id, payload);
                }
                if despawn {
                    conn.visible_entities.remove(&unique_id);
                    send(conn, packet_id::REMOVE_ACTOR, &remove);
                }
            }
        }
    }
}
