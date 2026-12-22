//! Mob passager d'un autre mob : `/ride` avec un mob, passagers relus d'une sauvegarde (`LinksTag`).
//!
//! BDS 1.26.66.1 (relevé avec un bébé husk sur un cochon et une vache dans un bateau, puis relus après un
//! redémarrage) : le passager se tient au siège du composant `minecraft:rideable` actif de la monture, compté
//! depuis sa position réseau ; il reçoit les métadonnées de siège (clés 56 à 60) d'un joueur, sans la hauteur
//! propre au joueur, et la monture joue le son `mount`. Relu, chacun garde son acteur et BDS renvoie le lien
//! (SetActorLink) après les deux AddActor.
//!
//! shortcut: les passagers autres que le zombie du cheval zombie suivent seulement le siège, à
//! reprendre avec le squelette sur araignée et le bébé zombie sur poulet.

use mc_rs_proto::packets::entity::{link_type, EntityLink};

use super::state::{keys, set_meta};
use crate::mob_entities::{MobEntity, MobEntityManager, MobKind};
use mc_rs_proto::packets::player::entity_flags;

/// Composant `minecraft:rideable` actif d'une monture, pour un mob passager (bedrock-samples 1.26.60) : sièges
/// et familles admises (`None` : toutes).
struct Rideable {
    seats: &'static [[f32; 3]],
    families: Option<&'static [&'static str]>,
}

const BABY_UNDEAD: &[&str] = &["baby_undead"];
const PLAYER: &[&str] = &["player"];

/// Le composant actif de `vehicle` pour un passager de type `rider` (groupes de composants de son fichier
/// d'entité : sellé, bébé, tondu, apprivoisé…).
fn rideable(vehicle: &MobEntity, rider: MobKind) -> Option<Rideable> {
    let r = |seats: &'static [[f32; 3]], families| Some(Rideable { seats, families });
    let s = &vehicle.state;
    let wild = s.owner.is_none();
    match vehicle.kind {
        MobKind::Boat => r(&[[0.0, -0.2, 0.0], [0.0, -0.2, 0.0]], None),
        MobKind::ChestBoat => r(&[[0.2, -0.2, 0.0]], None),
        MobKind::Minecart => r(&[[0.0, -0.2, 0.0]], None),
        MobKind::Pig if s.saddled => r(&[[0.0, 0.63, 0.0]], Some(PLAYER)),
        MobKind::Pig => r(&[[0.0, 0.7, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Chicken if !vehicle.baby => r(&[[0.0, 0.48, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Spider if families(rider, false).contains(&"skeleton") => {
            if rider == MobKind::Bogged {
                r(&[[0.0, 0.325, -0.1]], Some(&["skeleton"]))
            } else {
                r(&[[0.0, 0.54, 0.0]], Some(&["skeleton"]))
            }
        }
        MobKind::Spider => r(&[[0.0, 0.54, -0.1]], Some(BABY_UNDEAD)),
        MobKind::CaveSpider => r(&[[0.0, 0.325, -0.1]], Some(&["baby_undead", "skeleton"])),
        MobKind::Cow | MobKind::Mooshroom if vehicle.baby => {
            r(&[[0.0, 1.0, 0.0]], Some(BABY_UNDEAD))
        }
        MobKind::Cow | MobKind::Mooshroom => r(&[[0.0, 1.15, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Sheep if vehicle.baby => r(&[[0.0, 0.7, -0.3]], Some(BABY_UNDEAD)),
        MobKind::Sheep if vehicle.sheared => r(&[[0.0, 0.9, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Sheep => r(&[[0.0, 0.975, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Wolf if wild => r(&[[0.0, 0.625, -0.1]], Some(BABY_UNDEAD)),
        MobKind::Cat | MobKind::Ocelot if wild => r(&[[0.0, 0.35, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Panda if vehicle.baby => r(&[[0.0, 0.75, -0.2]], Some(BABY_UNDEAD)),
        MobKind::Panda => r(&[[0.0, 1.025, 0.0]], Some(BABY_UNDEAD)),
        MobKind::Horse if wild => r(&[[0.0, 1.1, -0.2]], Some(&["player", "baby_undead"])),
        MobKind::Horse => r(&[[0.0, 1.1, -0.2]], Some(PLAYER)),
        // vanilla_1.26.30/__brarchive/entities.brarchive, zombie_horse.json, horse_wild.
        // Le siège réseau du mob est à 0,6 selon les AddActor de cx-rythme-nuit-base-bds-01.
        MobKind::ZombieHorse if wild && !vehicle.baby => {
            r(&[[0.0, 0.6, -0.2]], Some(&["zombie_rider", "baby_undead"]))
        }
        // Seat of `zombie_nautilus.json` (0.925), half a block lower on the network like the one of the zombie horse
        // (AddActor of BDS 1.26.70.3, suites `apparition-*`).
        MobKind::ZombieNautilus if wild => r(&[[0.0, 0.425, -0.2]], Some(&["drowned"])),
        // `camel_husk.json`, seats at 1.905 there and at 1.405 on the network (BDS 1.26.70.3, suite `apparition-nuit`, one
        // herd). shortcut: a husk reloaded from a save no longer has the family `husk_rider` and gets off, to redo when the
        // save keeps the component groups of the husk.
        MobKind::CamelHusk => r(
            &[[0.0, 1.405, 0.5], [0.0, 1.405, -0.5]],
            Some(&["player", "parched", "husk_rider"]),
        ),
        MobKind::Donkey if wild => r(&[[0.0, 0.925, -0.2]], Some(&["player", "baby_undead"])),
        MobKind::Donkey => r(&[[0.0, 0.925, -0.2]], Some(PLAYER)),
        MobKind::Mule if wild => r(&[[0.0, 0.975, -0.2]], Some(&["player", "baby_undead"])),
        MobKind::Mule => r(&[[0.0, 0.975, -0.2]], Some(PLAYER)),
        MobKind::Llama => r(&[[0.0, 1.17, -0.3]], Some(PLAYER)),
        MobKind::Camel if !vehicle.baby => {
            r(&[[0.0, 1.905, 0.5], [0.0, 1.905, -0.5]], Some(PLAYER))
        }
        MobKind::Strider if s.saddled => r(&[[0.0, 1.7, -0.2]], Some(PLAYER)),
        MobKind::Ravager => r(
            &[[0.0, 2.025, -0.3]],
            Some(&["pillager", "vindicator", "evocation_illager"]),
        ),
        MobKind::Hoglin if vehicle.baby => r(
            &[[0.0, 1.125, -0.3], [0.0, 2.625, -0.3], [0.0, 4.125, -0.3]],
            Some(&["piglin"]),
        ),
        MobKind::Zombie | MobKind::Husk | MobKind::ZombifiedPiglin | MobKind::ZombieVillager
            if !vehicle.baby =>
        {
            r(&[[0.0, 1.175, -0.35]], Some(BABY_UNDEAD))
        }
        _ => None,
    }
}

/// Familles (`minecraft:type_family`) d'un mob, celles que testent les montures.
fn families(kind: MobKind, baby: bool) -> &'static [&'static str] {
    match kind {
        MobKind::Zombie | MobKind::Husk | MobKind::Drowned | MobKind::ZombieVillager if baby => {
            &["zombie", "baby_undead"]
        }
        MobKind::Drowned => &["zombie", "drowned"],
        MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager => &["zombie"],
        MobKind::Parched => &["parched", "skeleton"],
        MobKind::ZombifiedPiglin if baby => &["zombie_pigman", "baby_undead"],
        MobKind::ZombifiedPiglin => &["zombie_pigman"],
        MobKind::Skeleton | MobKind::Stray | MobKind::WitherSkeleton | MobKind::Bogged => {
            &["skeleton"]
        }
        MobKind::Pillager => &["pillager"],
        MobKind::Vindicator => &["vindicator"],
        MobKind::Evoker => &["evocation_illager"],
        MobKind::Piglin => &["piglin"],
        MobKind::Strider => &["strider"],
        _ => &[],
    }
}

/// Siège `seat` de la monture `vehicle` qui porte `riders` passagers, relatif à sa position réseau et à son
/// regard.
fn seat_offset(vehicle: &MobEntity, rider: MobKind, seat: usize, riders: usize) -> [f32; 3] {
    if matches!(vehicle.kind, MobKind::Boat) {
        return super::riding::seat_position(vehicle.kind, seat, riders);
    }
    rideable(vehicle, rider)
        .and_then(|r| r.seats.get(seat).copied())
        .unwrap_or_default()
}

/// Position des pieds d'un passager assis à `offset` de la monture `vehicle` : le siège tourne avec le
/// regard de la monture.
fn seat_position(vehicle: &MobEntity, offset: [f32; 3]) -> [f32; 3] {
    let (sin, cos) = vehicle.base.yaw.to_radians().sin_cos();
    let origin = vehicle.base.network_position();
    [
        origin[0] + offset[0] * cos - offset[2] * sin,
        origin[1] + offset[1],
        origin[2] + offset[0] * sin + offset[2] * cos,
    ]
}

/// Le mob `rider` peut-il monter sur `vehicle` maintenant ?
fn can_mount(mobs: &MobEntityManager, rider: u64, vehicle: u64) -> bool {
    let (Some(r), Some(v)) = (mobs.get(rider), mobs.get(vehicle)) else {
        return false;
    };
    if rider == vehicle || r.state.vehicle.is_some() || !r.state.riders.is_empty() {
        return false;
    }
    let Some(rideable) = rideable(v, r.kind) else {
        return false;
    };
    let fits = rideable.families.is_none_or(|wanted| {
        families(r.kind, r.baby).iter().any(|f| wanted.contains(f))
            || (r.zombie_rider && wanted.contains(&"zombie_rider"))
    });
    fits && v.state.riders.len() < rideable.seats.len()
}

/// Mounts shown with their riders in one block, the link sent after the actors (`mob_network`).
pub(crate) fn announces_pair(vehicle: MobKind) -> bool {
    matches!(
        vehicle,
        MobKind::ZombieHorse | MobKind::ZombieNautilus | MobKind::CamelHusk
    )
}

/// Lien de monture entre deux acteurs.
fn link(vehicle: i64, rider: i64, kind: u8) -> EntityLink {
    EntityLink {
        ridden_unique_id: vehicle,
        rider_unique_id: rider,
        link_type: kind,
        immediate: false,
        rider_initiated: true,
        vehicle_angular_velocity: 0.0,
    }
}

pub(crate) const SPAWN_WITH_RIDER: &str = "minecraft:spawn_adult_with_rider";
pub(crate) const CAMEL_HUSK_RIDERS: &str = "minecraft:spawn_with_rider";
pub(crate) const AS_RIDER: &str = "minecraft:as_rider";

/// Riders or mount that the spawn event `event` gives to the mob `id`, shared by the natural spawner and `/summon`.
/// Returns the mobs created with their link.
pub(crate) fn spawn_event_pair(
    mobs: &mut MobEntityManager,
    id: u64,
    event: &str,
    difficulty: i32,
) -> Vec<(u64, EntityLink)> {
    let Some(mob) = mobs.get(id) else {
        return Vec::new();
    };
    match (mob.kind, event) {
        (MobKind::ZombieHorse, SPAWN_WITH_RIDER) => spawn_zombie_rider(mobs, id, difficulty)
            .into_iter()
            .collect(),
        // `minecraft:addrider` of camel_husk.json: the husk drives, the parched sits behind.
        (MobKind::CamelHusk, CAMEL_HUSK_RIDERS) => [MobKind::Husk, MobKind::Parched]
            .into_iter()
            .filter_map(|kind| spawn_husk_rider(mobs, id, kind, difficulty))
            .collect(),
        (MobKind::Drowned, AS_RIDER) => spawn_nautilus_mount(mobs, id, difficulty)
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

fn spawn_husk_rider(
    mobs: &mut MobEntityManager,
    camel: u64,
    kind: MobKind,
    difficulty: i32,
) -> Option<(u64, EntityLink)> {
    let vehicle = &mobs.get(camel)?.base;
    let mut rider = MobEntity::spawn(kind, vehicle.position);
    rider.base.dimension = vehicle.dimension;
    rider.equipment = if kind == MobKind::Husk {
        // Group `minecraft:zombie_husk_rider`.
        crate::mob_equipment::roll_equipment_table(
            "minecraft:zombie_rider_equipment",
            difficulty,
            &mut rand::thread_rng(),
        )
    } else {
        crate::mob_equipment::roll(kind.actor_type(), difficulty, &mut rand::thread_rng())
    };
    let rider_id = rider.base.entity_runtime_id;
    mobs.insert(rider);
    Some((rider_id, attach(mobs, rider_id, camel)?))
}

/// Zombie nautilus under the drowned `rider` (`minecraft:spawn_entity` of the group `minecraft:drowned_rider`), in the
/// middle of its block.
// shortcut: the nautilus swims at random with its rider, who does not drive it; to redo with the AI of the nautilus.
fn spawn_nautilus_mount(
    mobs: &mut MobEntityManager,
    rider: u64,
    difficulty: i32,
) -> Option<(u64, EntityLink)> {
    let drowned = mobs.get_mut(rider)?;
    drowned.equipment = crate::mob_equipment::roll_equipment_table(
        "minecraft:drowned_rider_equipment",
        difficulty,
        &mut rand::thread_rng(),
    );
    let center = drowned.base.position.map(|v| v.floor() + 0.5);
    let mut nautilus = MobEntity::spawn(MobKind::ZombieNautilus, center);
    nautilus.base.dimension = drowned.base.dimension;
    let id = nautilus.base.entity_runtime_id;
    mobs.insert(nautilus);
    Some((id, attach(mobs, rider, id)?))
}

/// Groupe addrider partagé entre le spawner naturel et l'événement de `/summon`.
pub(crate) fn spawn_zombie_rider(
    mobs: &mut MobEntityManager,
    horse: u64,
    difficulty: i32,
) -> Option<(u64, EntityLink)> {
    let vehicle = mobs.get(horse)?;
    let mut rider = MobEntity::spawn(MobKind::Zombie, vehicle.base.position);
    rider.zombie_rider = true;
    rider.base.dimension = vehicle.base.dimension;
    rider.base.yaw = vehicle.base.yaw;
    rider.base.body_yaw = vehicle.base.yaw;
    rider.base.head_yaw = vehicle.base.yaw;
    // vanilla_1.26.0/__brarchive/loot_tables/entities.brarchive. Tirage à part de celui de l'apparition : les tests
    // qui fixent l'apparition par un générateur constant ne doivent pas l'imposer à la table.
    rider.equipment = crate::mob_equipment::roll_equipment_table(
        "minecraft:zombie_rider_equipment",
        difficulty,
        &mut rand::thread_rng(),
    );
    rider.base.set_entity_flag(entity_flags::NO_AI, false);
    let rider_id = rider.base.entity_runtime_id;
    mobs.insert(rider);
    let Some(added) = mount(mobs, rider_id, horse) else {
        mobs.remove(rider_id);
        return None;
    };
    let vehicle = mobs.get_mut(horse)?;
    vehicle.base.set_entity_flag(entity_flags::NO_AI, false);
    vehicle.base.set_entity_flag(entity_flags::BREATHING, true);
    vehicle.base.velocity[1] = if vehicle.natural.is_some() {
        -0.0784
    } else {
        -0.00001
    };
    mobs.get_mut(rider_id)?.base.velocity[1] = -0.00001;
    Some((rider_id, added))
}

/// Le passager du premier siège dirige le cheval avec son comportement de lance.
pub(crate) fn kinetic_driver<'a>(
    mobs: &'a MobEntityManager,
    horse: &MobEntity,
) -> Option<&'a MobEntity> {
    let id = u64::try_from(*horse.state.riders.first()?).ok()?;
    let rider = mobs.get(id)?;
    (rider.state.vehicle == Some(horse.base.entity_runtime_id)
        && rider.base.dimension == horse.base.dimension
        && !rider.state.frozen()
        && crate::ai::kinetic::has_spear(rider))
    .then_some(rider)
}

pub(crate) fn aim_zombie_rider(rider: &mut MobEntity, aim: [f64; 3]) {
    use crate::ai::controller::{eye_height, pitch_from_vector, yaw_from_vector};
    let [x, y, z] = rider.base.position.map(f64::from);
    let dx = aim[0] - x;
    let dy = aim[1] - y - f64::from(eye_height(MobKind::Zombie));
    let dz = aim[2] - z;
    rider.base.head_yaw = yaw_from_vector(dx, dz) as f32;
    rider.base.pitch = pitch_from_vector(dx, dy, dz) as f32;
}

/// Fait monter le mob `rider` sur le mob `vehicle` ; renvoie le lien à envoyer aux joueurs, `None` si la
/// monture refuse (familles, places). Le lien est aussi gardé dans les deux acteurs, pour l'AddActor de ceux
/// qui les verront plus tard.
pub fn mount(mobs: &mut MobEntityManager, rider: u64, vehicle: u64) -> Option<EntityLink> {
    if !can_mount(mobs, rider, vehicle) {
        return None;
    }
    attach(mobs, rider, vehicle)
}

/// Puts `rider` on the next seat of `vehicle`, without asking whether it accepts it.
fn attach(mobs: &mut MobEntityManager, rider: u64, vehicle: u64) -> Option<EntityLink> {
    let rider_kind = mobs.get(rider)?.kind;
    let rider_unique = mobs.get(rider)?.base.entity_unique_id;
    let v = mobs.get_mut(vehicle)?;
    let seat = v.state.riders.len();
    v.state.riders.push(rider_unique);
    let kind = if seat == 0 {
        link_type::RIDER
    } else {
        link_type::PASSENGER
    };
    let added = link(v.base.entity_unique_id, rider_unique, kind);
    v.base.links.push(added.clone());
    let vehicle_kind = v.kind;
    let riders = v.state.riders.len();
    let offset = seat_offset(v, rider_kind, seat, riders);
    let feet = seat_position(v, offset);
    let r = mobs.get_mut(rider)?;
    r.state.vehicle = Some(vehicle);
    // Dans les relevés du cheval zombie et du nautile zombie, seul l'AddActor de la monture porte le lien.
    if !announces_pair(vehicle_kind) {
        r.base.links.push(added.clone());
    }
    r.base.position = feet;
    r.base.velocity = [0.0; 3];
    for (key, ty, value) in super::riding::seat_entries(vehicle_kind, Some(offset)) {
        set_meta(&mut r.base, key, ty, value);
    }
    Some(added)
}

/// Fait descendre le mob `rider` de sa monture ; renvoie le lien de retrait à envoyer aux joueurs.
pub fn dismount(
    mobs: &mut MobEntityManager,
    rider: u64,
    cache: Option<&mut crate::world::chunk_cache::ChunkCache>,
) -> Option<EntityLink> {
    let r = mobs.get_mut(rider)?;
    let vehicle = r.state.vehicle.take()?;
    let rider_unique = r.base.entity_unique_id;
    clear_seat(r);
    let v = mobs.get_mut(vehicle)?;
    v.state.riders.retain(|u| *u != rider_unique);
    v.base.links.retain(|l| l.rider_unique_id != rider_unique);
    let removed = link(v.base.entity_unique_id, rider_unique, link_type::REMOVE);
    if v.kind == MobKind::ZombieHorse && v.base.on_ground {
        let floor = v.base.position[1];
        let r = mobs.get_mut(rider)?;
        if let Some(cache) = cache.filter(|c| c.dimension() == r.base.dimension && r.zombie_rider) {
            land_zombie_dismount(r, floor, cache);
        }
    }
    Some(removed)
}

fn land_zombie_dismount(
    rider: &mut MobEntity,
    floor: f32,
    cache: &mut crate::world::chunk_cache::ChunkCache,
) {
    let [x, _, z] = rider.base.position;
    let (width, height) = rider.box_size();
    let (width, height) = (f64::from(width), f64::from(height));
    // cx-mounted-zombie-bds-01 : la commande déplace le cavalier d'un bloc vers +Z.
    // shortcut: pour un côté obstrué, essayer les autres cardinaux, à comparer avec BDS sur une pente.
    for (dx, dz) in [(0.0, 1.0), (0.0, -1.0), (1.0, 0.0), (-1.0, 0.0)] {
        let feet = [x + dx, floor + 0.001, z + dz];
        let below = [feet[0], floor - 0.01, feet[2]];
        if crate::mob_physics::fits(cache, feet.map(f64::from), width, height)
            && !crate::mob_physics::fits(cache, below.map(f64::from), width, height)
        {
            rider.base.position = feet;
            rider.base.on_ground = true;
            break;
        }
    }
}

fn clear_seat(rider: &mut MobEntity) {
    rider.base.links.clear();
    for (key, ty, value) in super::riding::seat_entries(MobKind::Pig, None) {
        set_meta(&mut rider.base, key, ty, value);
    }
}

/// À la mort du cavalier, le client reçoit le retrait du lien avec celui du corps.
pub(crate) fn rider_death_link(mobs: &MobEntityManager, rider: &MobEntity) -> Option<EntityLink> {
    let horse = mobs.get(rider.state.vehicle?)?;
    (horse.kind == MobKind::ZombieHorse && rider.zombie_rider).then(|| EntityLink {
        immediate: true,
        ..link(
            horse.base.entity_unique_id,
            rider.base.entity_unique_id,
            link_type::REMOVE,
        )
    })
}

/// Le cheval mort libère son cavalier dès la mort, avant le retrait de son corps.
pub(crate) fn horse_death_link(
    mobs: &mut MobEntityManager,
    horse: &MobEntity,
) -> Option<EntityLink> {
    if horse.kind != MobKind::ZombieHorse {
        return None;
    }
    let id = u64::try_from(*horse.state.riders.first()?).ok()?;
    let rider = mobs.get_mut(id)?;
    if !rider.zombie_rider || rider.state.vehicle != Some(horse.base.entity_runtime_id) {
        return None;
    }
    rider.state.vehicle = None;
    clear_seat(rider);
    Some(EntityLink {
        immediate: true,
        rider_initiated: false,
        ..link(
            horse.base.entity_unique_id,
            rider.base.entity_unique_id,
            link_type::REMOVE,
        )
    })
}

/// Clés de siège du passager.
const SEAT_KEYS: [u32; 5] = [
    keys::SEAT_OFFSET,
    keys::SEAT_LOCK_ROTATION,
    keys::SEAT_LOCK_ROTATION_DEGREES,
    keys::SEAT_HAS_ROTATION,
    keys::SEAT_ROTATION_OFFSET_DEGREES,
];

/// Montre aux joueurs un lien de monture posé ou retiré par [`mount`] ou [`dismount`] (`/ride`) : le lien,
/// les métadonnées de siège du passager et, à la montée, le son `mount` de la monture.
pub fn announce(ctx: &mut super::Ctx, rider: u64, vehicle: u64, link: EntityLink) {
    let mounted = link.link_type != link_type::REMOVE;
    let Some(dimension) = ctx.mobs.get(rider).map(|m| m.base.dimension) else {
        return;
    };
    super::riding::send_link(ctx, dimension, link);
    ctx.sync_mob(rider, &SEAT_KEYS);
    if mounted {
        ctx.mob_sound(vehicle, "mount");
    }
}

/// Monture d'un mob passager.
pub fn vehicle_of(mobs: &MobEntityManager, rider: u64) -> Option<u64> {
    mobs.get(rider)?.state.vehicle
}

/// Mobs passagers de la monture `vehicle`.
pub fn mob_riders(mobs: &MobEntityManager, vehicle: u64) -> Vec<u64> {
    mobs.all()
        .filter(|m| m.state.vehicle == Some(vehicle))
        .map(|m| m.base.entity_runtime_id)
        .collect()
}

/// Un tick : chaque mob passager suit son siège ; un passager dont la monture a disparu redescend.
pub fn follow(mobs: &mut MobEntityManager) {
    release_gone(mobs);
    let riding: Vec<(u64, u64)> = mobs
        .all()
        .filter_map(|m| Some((m.base.entity_runtime_id, m.state.vehicle?)))
        .collect();
    for (rider, vehicle) in riding {
        let Some(v) = mobs.get(vehicle) else {
            continue;
        };
        let Some(r) = mobs.get(rider) else {
            continue;
        };
        let unique = r.base.entity_unique_id;
        let seat = v
            .state
            .riders
            .iter()
            .position(|u| *u == unique)
            .unwrap_or(0);
        let offset = seat_offset(v, r.kind, seat, v.state.riders.len());
        let feet = seat_position(v, offset);
        let yaw = v.base.yaw;
        let mounted_zombie = v.kind == MobKind::ZombieHorse && r.zombie_rider;
        let on_ground = v.base.on_ground;
        if let Some(r) = mobs.get_mut(rider) {
            r.ride_at(feet, yaw);
            if mounted_zombie {
                r.base.on_ground = on_ground;
            }
        }
    }
}

/// Ends the links whose mount or rider is gone (dead, despawned): the rider gets off, the seat is free.
pub(crate) fn release_gone(mobs: &mut MobEntityManager) {
    let stranded: Vec<u64> = mobs
        .all()
        .filter(|m| m.state.vehicle.is_some_and(|v| mobs.get(v).is_none()))
        .map(|m| m.base.entity_runtime_id)
        .collect();
    for rider in stranded {
        if let Some(r) = mobs.get_mut(rider) {
            r.state.vehicle = None;
            clear_seat(r);
        }
    }
    // Passager mob disparu (mort, retiré) : sa place se libère. Les joueurs passagers restent.
    let gone: Vec<(u64, i64)> = mobs
        .all()
        .flat_map(|v| {
            v.state
                .riders
                .iter()
                .filter(|u| !crate::player_registry::is_player_unique(**u))
                .filter(|u| {
                    u64::try_from(**u)
                        .ok()
                        .and_then(|id| mobs.get(id))
                        .is_none_or(|r| r.state.vehicle != Some(v.base.entity_runtime_id))
                })
                .map(|u| (v.base.entity_runtime_id, *u))
                .collect::<Vec<_>>()
        })
        .collect();
    for (vehicle, rider) in gone {
        if let Some(v) = mobs.get_mut(vehicle) {
            v.state.riders.retain(|u| *u != rider);
            v.base.links.retain(|l| l.rider_unique_id != rider);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spawn(mobs: &mut MobEntityManager, kind: MobKind, at: [f32; 3]) -> u64 {
        mobs.spawn(kind, at).base.entity_runtime_id
    }

    #[test]
    fn baby_husk_rides_a_pig_like_bds() {
        let mut mobs = MobEntityManager::new();
        let pig = spawn(&mut mobs, MobKind::Pig, [3.5, -60.0, 0.5]);
        let husk = spawn(&mut mobs, MobKind::Husk, [3.5, -60.0, 2.5]);
        mobs.get_mut(husk).unwrap().baby = true;
        assert!(mount(&mut mobs, husk, pig).is_some());
        // BDS : husk à −59,3 sur un cochon à −60 (siège 0,7 du cochon sans selle).
        let p = mobs.get(husk).unwrap().base.position;
        assert!((p[1] - -59.3).abs() < 1e-4, "{p:?}");
        assert_eq!(mobs.get(pig).unwrap().state.riders.len(), 1);
    }

    #[test]
    fn adult_husk_is_refused_by_the_pig() {
        let mut mobs = MobEntityManager::new();
        let pig = spawn(&mut mobs, MobKind::Pig, [0.5, -60.0, 0.5]);
        let husk = spawn(&mut mobs, MobKind::Husk, [0.5, -60.0, 2.5]);
        mobs.get_mut(husk).unwrap().baby = false;
        assert!(mount(&mut mobs, husk, pig).is_none());
    }

    #[test]
    fn cow_sits_in_a_boat_and_follows_it() {
        let mut mobs = MobEntityManager::new();
        let boat = spawn(&mut mobs, MobKind::Boat, [6.7, -60.0, 0.7]);
        let cow = spawn(&mut mobs, MobKind::Cow, [6.7, -60.0, 2.7]);
        assert!(mount(&mut mobs, cow, boat).is_some());
        // BDS : bateau à −59,625 (réseau), vache à −59,825.
        let p = mobs.get(cow).unwrap().base.position;
        assert!((p[1] - -59.825).abs() < 1e-4, "{p:?}");
        mobs.get_mut(boat).unwrap().base.position[0] += 2.0;
        follow(&mut mobs);
        assert!((mobs.get(cow).unwrap().base.position[0] - 8.7).abs() < 1e-4);
        assert!(dismount(&mut mobs, cow, None).is_some());
        assert!(mobs.get(boat).unwrap().state.riders.is_empty());
    }

    #[test]
    fn zombie_horse_charges_for_its_rider_and_survives_him() {
        use crate::ai::{AiEffect, PlayerSnapshot};
        use crate::event::entity::DamageCause;
        use crate::world::chunk_cache::ChunkCache;

        let mut cache = ChunkCache::with_shared_storage(None, 7, "flat", 0);
        for x in [-16, 0, 16] {
            for z in [-16, 0, 16] {
                cache.get_block(x, -61, z);
            }
        }
        let mut mobs = MobEntityManager::new();
        let horse = spawn(&mut mobs, MobKind::ZombieHorse, [8.5, -60.0, 2.5]);
        let (rider, _) = spawn_zombie_rider(&mut mobs, horse, 2).unwrap();
        let player = PlayerSnapshot {
            runtime_id: 1,
            position: [8.5, -60.0, 12.5],
            gamemode: 0,
            alive: true,
            held_item: 0,
            look_dir: [0.0, 0.0, 1.0],
            mob: false,
        };
        let hit = (0..100).find_map(|_| {
            mobs.tick(&mut cache, &[player], false)
                .attack_requests
                .into_iter()
                .find(|effect| matches!(effect, AiEffect::Attack { .. }))
        });
        assert!(matches!(hit, Some(AiEffect::Attack {
            attacker_runtime_id, target_runtime_id: 1, damage, kinetic: Some(_), ..
        }) if attacker_runtime_id == rider && (5.0..=9.0).contains(&damage)));
        let horse_pos = mobs.get(horse).unwrap().base.position;
        let rider_pos = mobs.get(rider).unwrap().base.position;
        assert!(horse_pos[2] > 9.0);
        assert!((rider_pos[1] - horse_pos[1] - 0.6).abs() < 1e-4);

        assert!(
            mobs.apply_attack(rider, 100.0, None, DamageCause::Suicide, None)
                .unwrap()
                .died
        );
        let mut removal = None;
        for _ in 0..20 {
            let tick = mobs.tick(&mut cache, &[player], false);
            assert!(tick.attack_requests.is_empty());
            removal = tick
                .corpses_removed
                .into_iter()
                .find_map(|corpse| corpse.dismount)
                .or(removal);
        }
        let removal = removal.unwrap();
        assert_eq!(removal.link_type, link_type::REMOVE);
        assert!(removal.immediate && removal.rider_initiated);
        assert!(mobs.get(horse).unwrap().state.riders.is_empty());
    }
}
