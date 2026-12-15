use std::sync::{Arc, Mutex};

use mc_rs_nbt::NbtTag;
use mc_rs_proto::packets::player::ItemStack;

use super::*;
use crate::effects::{EffectInstance, EffectKind};
use crate::entity_interact::state::{keys as meta, meta_int, Profession};
use crate::item_entities::PendingItemEntitySpawn;
use crate::mob_entities::MobKind;
use crate::mob_spawner::SpawnPlace;

/// Acteurs d'une sauvegarde de BDS 1.26.66.1 (monde plat), NBT little-endian bout à bout, dans cet ordre.
const BDS_ACTORS: &[u8] = include_bytes!("testdata/bds_1_26_66_actors.nbt");

fn bds_actors() -> Vec<NbtCompound> {
    let mut buf = BDS_ACTORS;
    let mut out = Vec::new();
    while !buf.is_empty() {
        out.push(mc_rs_nbt::read_nbt_le(&mut buf).unwrap().compound);
    }
    out
}

fn item_id(name: &str) -> i32 {
    crate::item_registry::network_id(name).expect(name)
}

fn stack(name: &str, count: u16) -> ItemStack {
    let id = item_id(name);
    let block = crate::inventory::item_to_block(id).unwrap_or(0) as i32;
    ItemStack::new(id, count, block)
}

fn named(item: &Option<ItemStack>) -> Option<&'static str> {
    item.as_ref()
        .and_then(|i| crate::item_registry::item_name_by_id(i.id))
}

fn mob(c: &NbtCompound) -> MobEntity {
    MobEntity::load_nbt(c, 0).unwrap_or_else(|| panic!("{:?}", c.get("identifier")))
}

#[test]
fn bds_actors_come_back_in_mc_rs() {
    let actors = bds_actors();
    assert_eq!(actors.len(), 23);

    let zombie = mob(&actors[0]);
    assert_eq!(zombie.kind, MobKind::Zombie);
    assert_eq!(zombie.base.position, [6.636756, -60.0, 9.331787]);
    assert_eq!(
        named(&zombie.equipment.armor[0]),
        Some("minecraft:iron_helmet")
    );
    assert_eq!(
        named(&zombie.equipment.mainhand),
        Some("minecraft:iron_sword")
    );
    let speed = zombie.effects.get(EffectKind::Speed).unwrap();
    assert_eq!((speed.amplifier, speed.duration_ticks), (1, 11883));
    assert!(zombie.natural.is_none());

    let wild = mob(&actors[1]);
    assert_eq!(wild.natural, Some(SpawnPlace::Surface));
    assert_eq!(wild.health(), 19.0);

    let cow = mob(&actors[2]);
    assert_eq!(cow.base.tags, ["savetag"]);
    let calf = mob(&actors[3]);
    assert!(calf.baby);
    assert_eq!(calf.baby_age, 24_000 - 23_623);

    assert_eq!(mob(&actors[4]).state.custom_name.as_deref(), Some("Bob"));
    assert_eq!(mob(&actors[5]).state.color, 14);
    assert!(mob(&actors[6]).sheared);

    let horse = mob(&actors[7]);
    assert!(horse.state.saddled && horse.state.owner.is_some());
    assert_eq!(
        named(&horse.equipment.body),
        Some("minecraft:iron_horse_armor")
    );
    let foal = mob(&actors[8]);
    assert!(foal.baby);
    assert_eq!(meta_int(&foal.base, meta::VARIANT), Some(4));
    assert_eq!(meta_int(&foal.base, meta::MARK_VARIANT), Some(3));

    let donkey = mob(&actors[9]);
    assert!(donkey.state.chested && donkey.state.saddled);
    assert_eq!(donkey.state.chest_items.len(), 15);
    let llama = mob(&actors[10]);
    assert_eq!(named(&llama.equipment.body), Some("minecraft:red_carpet"));

    let wolf = mob(&actors[11]);
    assert_eq!(wolf.state.owner, Some(-4_294_967_295));
    assert!(wolf.state.sitting);
    assert_eq!(wolf.state.color, 14);
    assert_eq!(mob(&actors[12]).state.leash_holder, Some(-4_294_967_295));

    let villager = mob(&actors[13]);
    let data = villager.state.villager.as_ref().unwrap();
    assert_eq!(data.profession, Profession::Shepherd);
    assert_eq!(meta_int(&villager.base, meta::VARIANT), Some(3));
    // Un villageois relu qui a un métier porte la clé 102 à 4, comme à l'apparition chez BDS.
    assert_eq!(meta_int(&villager.base, meta::MAX_TRADE_TIER), Some(4));
    let first = &data.offers[0];
    assert_eq!(
        crate::item_registry::item_name_by_id(first.want_a.id),
        Some("minecraft:black_wool")
    );
    assert_eq!((first.want_a.count, first.want_a.meta), (18, 0));
    assert_eq!(
        crate::item_registry::item_name_by_id(first.gives.id),
        Some("minecraft:emerald")
    );

    let slime = mob(&actors[14]);
    assert_eq!(meta_int(&slime.base, meta::VARIANT), Some(2));
    assert_eq!(slime.natural, Some(SpawnPlace::Surface));

    let boat = mob(&actors[15]);
    assert_eq!(boat.kind, MobKind::Boat);
    assert_eq!(meta_int(&boat.base, meta::VARIANT), Some(1));
    assert_eq!(
        boat.base.network_position()[1],
        actors[15].get("Pos").map_or(0.0, |p| match p {
            NbtTag::List(l) => match l[1] {
                NbtTag::Float(y) => y,
                _ => 0.0,
            },
            _ => 0.0,
        })
    );
    let chest_boat = mob(&actors[16]);
    assert_eq!(
        named(&Some(chest_boat.state.chest_items[0].clone())),
        Some("minecraft:diamond")
    );
    assert_eq!(chest_boat.state.chest_items[0].count, 3);
    let cart = mob(&actors[17]);
    assert_eq!(cart.kind, MobKind::ChestMinecart);
    assert_eq!(cart.state.chest_items[2].count, 4);
    let stand = mob(&actors[18]);
    assert_eq!(
        named(&stand.equipment.armor[0]),
        Some("minecraft:diamond_helmet")
    );

    let mut items = ItemEntityManager::new();
    assert!(objects::load_item(&actors[19], 0, &mut items));
    let wool = items.all().next().unwrap();
    assert_eq!(
        crate::item_registry::item_name_by_id(wool.item.id),
        Some("minecraft:red_wool")
    );
    assert_eq!(
        wool.position[1],
        actors[19].get("Pos").map_or(0.0, |p| match p {
            NbtTag::List(l) => match l[1] {
                NbtTag::Float(y) => y - 0.125,
                _ => 0.0,
            },
            _ => 0.0,
        })
    );

    let painting = objects::load_painting(&actors[20], 0).unwrap();
    assert_eq!(painting.motive.name, "unpacked");
    assert_eq!(painting.facing, crate::painting::WEST);
    assert_eq!(painting.position(), [502.96875, -58.0, 1.0]);

    // Orbe d'XP et flèche plantée.
    let orb = objects::load_orb(&actors[21], 0).unwrap();
    assert!(orb.xp_value > 0);
    let arrow = Projectile::load_arrow(&actors[22], 0).unwrap();
    assert_eq!(arrow.position, [12.5, -60.0, 5.5]);
}

/// Propriétaire, laisse, passagers, orbe, flèche, TNT amorcée et bloc qui tombe passent un redémarrage.
#[test]
fn links_and_short_lived_entities_survive_a_restart() {
    let dir = temp_world("links");
    // Le joueur garde son identifiant unique d'une session à l'autre (démarrage 1, compteur 1, comme BDS).
    let player = crate::entity_storage::keys::qualified_id(1, 1);
    {
        let storage = Arc::new(Mutex::new(WorldStorage::open(&dir).unwrap()));
        let worlds = Worlds::from_shared_storage(Some(storage.clone()), 1, "flat");
        let mut mobs = MobEntityManager::new();
        let wolf = mobs
            .spawn(MobKind::Wolf, [1.5, -60.0, 1.5])
            .base
            .entity_runtime_id;
        crate::entity_interact::animals::set_tamed(mobs.get_mut(wolf).unwrap(), player);
        let cow = mobs
            .spawn(MobKind::Cow, [2.5, -60.0, 3.5])
            .base
            .entity_runtime_id;
        mobs.get_mut(cow).unwrap().state.leash_holder = Some(player);
        let pig = mobs
            .spawn(MobKind::Pig, [3.5, -60.0, 0.5])
            .base
            .entity_runtime_id;
        let husk = mobs
            .spawn_baby(MobKind::Husk, [3.5, -60.0, 2.5])
            .base
            .entity_runtime_id;
        assert!(crate::entity_interact::mob_riding::mount(&mut mobs, husk, pig).is_some());
        let mut items = ItemEntityManager::new();
        let mut passive = PassiveEntityManager::new();
        let mut orb = ExperienceOrbEntity::new(900, 900, [9.5, -60.0, 2.5], 3);
        orb.age_ticks = 57;
        passive.spawn_xp_orb(orb);
        let mut projectiles = ProjectileManager::new();
        projectiles.launch(Projectile::from_dispenser(
            crate::projectile::ProjectileKind::Arrow,
            [12.5, -59.0, 5.5],
            [0.0, -0.5, 0.0],
            0,
        ));
        let mut blocks = BlockEntities::new();
        blocks.spawn(
            0,
            crate::block::world::EntityRequest::PrimedTnt {
                position: [12.5, -60.0, 0.5],
                fuse: 56,
                works_underwater: false,
            },
        );
        blocks.spawn(
            0,
            crate::block::world::EntityRequest::FallingBlock {
                position: [15, -25, 0],
                block: crate::world::block_registry::BLOCKS.get("minecraft:sand"),
                unique_id: crate::player_registry::next_entity_id(),
            },
        );
        worlds.overworld().lock().unwrap().get_chunk(0, 0);
        let e = Entities {
            mobs: &mut mobs,
            items: &mut items,
            passive: &mut passive,
            projectiles: &mut projectiles,
            blocks: &mut blocks,
        };
        save_all(&worlds, &e, true);
        assert_eq!(actor_keys(&storage).len(), 8);
    }

    let storage = Arc::new(Mutex::new(WorldStorage::open(&dir).unwrap()));
    let worlds = Worlds::from_shared_storage(Some(storage.clone()), 1, "flat");
    let (mut mobs, mut items, mut passive) = (
        MobEntityManager::new(),
        ItemEntityManager::new(),
        PassiveEntityManager::new(),
    );
    let (mut projectiles, mut blocks) = (ProjectileManager::new(), BlockEntities::new());
    let loaded = {
        let mut cache = worlds.overworld().lock().unwrap();
        cache.get_chunk(0, 0);
        spawn_loaded(
            &mut cache,
            &mut Entities {
                mobs: &mut mobs,
                items: &mut items,
                passive: &mut passive,
                projectiles: &mut projectiles,
                blocks: &mut blocks,
            },
        )
    };
    let find = |kind| mobs.all().find(|m| m.kind == kind).unwrap();
    assert_eq!(find(MobKind::Wolf).state.owner, Some(player));
    assert_eq!(find(MobKind::Cow).state.leash_holder, Some(player));
    let (pig, husk) = (find(MobKind::Pig), find(MobKind::Husk));
    assert_eq!(husk.state.vehicle, Some(pig.base.entity_runtime_id));
    assert_eq!(pig.state.riders, [husk.base.entity_unique_id]);
    assert!((husk.base.position[1] - -59.3).abs() < 1e-4);
    assert_eq!(loaded.orbs.len(), 1);
    assert_eq!((loaded.orbs[0].xp_value, loaded.orbs[0].age_ticks), (3, 57));
    assert_eq!(projectiles.saved_arrows(2).len(), 1);
    assert_eq!(blocks.saved(2).len(), 2);
    assert_eq!(loaded.broadcasts.len(), 2);
    drop(worlds);
    drop(storage);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ce que mc-rs écrit, il le relit à l'identique (aux identifiants près).
#[test]
fn saved_mobs_read_back_the_same() {
    let mut horse = MobEntity::spawn(MobKind::Horse, [1.5, -60.0, 2.5]);
    crate::entity_interact::animals::set_tamed(&mut horse, 7);
    horse.state.saddled = true;
    horse.equipment.body = Some(stack("minecraft:golden_horse_armor", 1));
    horse.base.yaw = 45.0;
    let mut donkey = MobEntity::spawn(MobKind::Donkey, [3.5, -60.0, 2.5]);
    donkey.state.chested = true;
    donkey.state.chest_items = vec![ItemStack::AIR; 15];
    donkey.state.chest_items[4] = stack("minecraft:apple", 5);
    let mut sheep = MobEntity::spawn_baby(MobKind::Sheep, [5.5, -60.0, 2.5]);
    sheep.state.color = 5;
    crate::entity_interact::state::set_meta(
        &mut sheep.base,
        meta::COLOR,
        crate::entity_interact::state::types::BYTE,
        mc_rs_proto::packets::player::MetadataValue::Byte(5),
    );
    sheep.baby_age = 1200;
    let mut zombie = MobEntity::spawn(MobKind::Zombie, [7.5, -60.0, 2.5]);
    zombie.equipment.armor[1] = Some(stack("minecraft:chainmail_chestplate", 1));
    zombie.natural = Some(SpawnPlace::Cave);
    let _ = crate::mob_effects::add(
        &mut zombie,
        EffectInstance::new(EffectKind::Strength, 400, 2),
    );
    let mut cart = MobEntity::spawn(MobKind::ChestMinecart, [9.5, -60.0, 2.5]);
    cart.state.chest_items = vec![ItemStack::AIR; 27];
    cart.state.chest_items[26] = stack("minecraft:stone", 64);
    // Les 5 cases du wagonnet à entonnoir (`hopper_minecart.rs`).
    let mut hopper = MobEntity::spawn(MobKind::HopperMinecart, [11.5, -60.0, 2.5]);
    hopper.state.chest_items = vec![ItemStack::AIR; crate::hopper_minecart::SLOTS];
    hopper.state.chest_items[3] = stack("minecraft:dirt", 2);

    for original in [horse, donkey, sheep, zombie, cart, hopper] {
        let c = original.save_nbt(3);
        let back = MobEntity::load_nbt(&c, 0).unwrap();
        assert_eq!(back.kind, original.kind);
        assert_eq!(
            back.base.position, original.base.position,
            "{:?}",
            original.kind
        );
        assert_eq!(back.base.yaw, original.base.yaw);
        assert_eq!(back.health(), original.health());
        // Le propriétaire de la session est écrit avec son démarrage (`qualified_id`), comme BDS.
        let owner = original.state.owner.map(|o| keys::qualified_id(3, o));
        assert_eq!(back.state.owner, owner);
        assert_eq!(back.state.saddled, original.state.saddled);
        assert_eq!(back.state.chested, original.state.chested);
        assert_eq!(back.state.color, original.state.color);
        assert_eq!(back.baby, original.baby);
        assert_eq!(back.baby_age, original.baby_age);
        assert_eq!(back.natural, original.natural);
        assert_eq!(back.effects.all(), original.effects.all());
        let ids = |items: &[ItemStack]| items.iter().map(|i| (i.id, i.count)).collect::<Vec<_>>();
        assert_eq!(
            ids(&back.state.chest_items),
            ids(&original.state.chest_items)
        );
        let body = |m: &MobEntity| m.equipment.body.as_ref().map(|i| i.id);
        assert_eq!(body(&back), body(&original));
        let torso = |m: &MobEntity| m.equipment.armor[1].as_ref().map(|i| i.id);
        assert_eq!(torso(&back), torso(&original));
        for key in [meta::VARIANT, meta::MARK_VARIANT, meta::COLOR] {
            assert_eq!(meta_int(&back.base, key), meta_int(&original.base, key));
        }
        let movement = |m: &MobEntity| {
            m.base
                .attributes
                .iter()
                .find(|a| a.name == "minecraft:movement")
                .map(|a| a.current)
        };
        if original.kind == MobKind::Horse {
            assert_eq!(movement(&back), movement(&original));
        }
    }
}

fn temp_world(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("mc-rs-entities-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// `Entities` des gestionnaires donnés, projectiles et entités de blocs vides.
macro_rules! entities {
    ($mobs:ident, $items:ident, $passive:ident) => {
        Entities {
            mobs: &mut $mobs,
            items: &mut $items,
            passive: &mut $passive,
            projectiles: &mut ProjectileManager::new(),
            blocks: &mut BlockEntities::new(),
        }
    };
}

fn actor_keys(storage: &Arc<Mutex<WorldStorage>>) -> Vec<Vec<u8>> {
    let mut guard = storage.lock().unwrap();
    let mut it = guard.db_mut().new_iter().unwrap();
    let mut out = Vec::new();
    while let Some((k, _)) = rusty_leveldb::LdbIterator::next(&mut it) {
        if k.starts_with(keys::ACTOR_PREFIX) {
            out.push(k);
        }
    }
    out
}

/// Un monde sauvé par mc-rs puis rouvert rend les mêmes entités, sous de nouvelles clés ; l'acteur qu'il ne
/// connaît pas reste sur le disque.
#[test]
fn world_saved_by_mc_rs_reloads_its_entities() {
    let dir = temp_world("reload");
    // Une flèche de BDS déguisée en acteur que mc-rs ne connaît pas.
    let mut arrow = bds_actors().remove(22);
    nbt::put(
        &mut arrow,
        "identifier",
        mc_rs_nbt::NbtTag::String("minecraft:lightning_bolt".into()),
    );
    // Démarrage 9 : aucune clé de mc-rs (démarrages 1 et 2) ne peut la recouvrir.
    let arrow_key: ActorKey = [0, 0, 0, 9, 0, 0, 0, 0x24];
    {
        let storage = Arc::new(Mutex::new(WorldStorage::open(&dir).unwrap()));
        {
            // Une flèche écrite par BDS dans le chunk (0, 0).
            let mut s = storage.lock().unwrap();
            let mut bytes = Vec::new();
            mc_rs_nbt::write_nbt_le(&mut bytes, &NbtRoot::new("", arrow));
            s.db_mut()
                .put(&keys::actor_key(&arrow_key), &bytes)
                .unwrap();
            s.db_mut()
                .put(&keys::digest_key((0, 0, 0)), &arrow_key)
                .unwrap();
        }
        let worlds = Worlds::from_shared_storage(Some(storage.clone()), 1, "flat");
        let mut mobs = MobEntityManager::new();
        let mut horse = MobEntity::spawn(MobKind::Horse, [3.5, -60.0, 4.5]);
        crate::entity_interact::animals::set_tamed(&mut horse, 1);
        horse.state.saddled = true;
        mobs.insert(horse);
        mobs.insert(MobEntity::spawn(MobKind::Cow, [20.5, -60.0, -3.5]));
        let mut boat = MobEntity::spawn(MobKind::Boat, [-5.5, 70.0, 7.5]);
        boat.base.dimension = 1;
        mobs.insert(boat);
        let mut items = ItemEntityManager::new();
        items.spawn(PendingItemEntitySpawn::stationary(
            stack("minecraft:diamond", 2),
            [4.5, -60.0, 4.5],
        ));
        let mut passive = PassiveEntityManager::new();
        let motive = crate::painting::MOTIVES
            .iter()
            .find(|m| m.name == "Kebab")
            .unwrap();
        let painting =
            crate::painting::Painting::new(0, [6, -59, 6], crate::painting::NORTH, motive);
        passive
            .paintings
            .by_id
            .insert(painting.runtime_id, painting);
        worlds.overworld().lock().unwrap().get_chunk(0, 0);
        save_all(&worlds, &entities!(mobs, items, passive), true);
        assert_eq!(actor_keys(&storage).len(), 6);
        // Rien n'a bougé : la sauvegarde suivante ne réécrit rien.
        let start = storage.lock().unwrap().actors.world_start;
        let live: Vec<_> = mobs
            .all()
            .map(|m| {
                let chunk = chunk_of(m.base.dimension, m.base.position);
                (
                    chunk,
                    keys::storage_key(start, m.base.entity_unique_id),
                    m.save_nbt(start),
                )
            })
            .chain(items.all().map(|i| {
                let key = keys::storage_key(start, i.entity_unique_id);
                (
                    chunk_of(0, i.position),
                    key,
                    objects::item_nbt(i, start).unwrap(),
                )
            }))
            .chain(passive.paintings.by_id.values().map(|p| {
                let key = keys::storage_key(start, p.unique_id);
                let chunk = chunk_of(0, p.block.map(|v| v as f32));
                (chunk, key, objects::painting_nbt(p, start))
            }))
            .collect();
        assert_eq!(write(&mut storage.lock().unwrap(), live), 0);
    }

    // Deuxième lancement.
    let storage = Arc::new(Mutex::new(WorldStorage::open(&dir).unwrap()));
    assert_eq!(storage.lock().unwrap().actors.world_start, 2);
    let worlds = Worlds::from_shared_storage(Some(storage.clone()), 1, "flat");
    let mut mobs = MobEntityManager::new();
    let mut items = ItemEntityManager::new();
    let mut passive = PassiveEntityManager::new();
    for (dim, cx, cz) in [(0, 0, 0), (0, 1, -1), (1, -1, 0)] {
        let mut cache = worlds.get(dim).lock().unwrap();
        cache.get_chunk(cx, cz);
        spawn_loaded(&mut cache, &mut entities!(mobs, items, passive));
    }
    let mut kinds: Vec<_> = mobs
        .all()
        .map(|m| (m.kind, m.base.dimension, m.base.position))
        .collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(
        kinds,
        [
            (MobKind::Boat, 1, [-5.5, 70.0, 7.5]),
            (MobKind::Cow, 0, [20.5, -60.0, -3.5]),
            (MobKind::Horse, 0, [3.5, -60.0, 4.5]),
        ]
    );
    let horse = mobs.all().find(|m| m.kind == MobKind::Horse).unwrap();
    assert!(horse.state.saddled);
    assert_eq!(horse.state.owner, Some(1 - (1i64 << 32)));
    assert_eq!(items.all().count(), 1);
    assert_eq!(passive.paintings.by_id.len(), 1);

    // Sauvegarde : les entités relues prennent une clé du démarrage 2, les anciennes disparaissent, la
    // flèche de BDS reste.
    save_all(&worlds, &entities!(mobs, items, passive), true);
    let keys_now = actor_keys(&storage);
    assert_eq!(keys_now.len(), 6);
    assert!(keys_now.contains(&keys::actor_key(&arrow_key)));
    assert!(keys_now
        .iter()
        .filter(|k| **k != keys::actor_key(&arrow_key))
        .all(|k| k[keys::ACTOR_PREFIX.len()..][..4] == [0, 0, 0, 2]));
    let digest = storage
        .lock()
        .unwrap()
        .db_mut()
        .get(&keys::digest_key((0, 0, 0)))
        .unwrap();
    assert!(keys::parse_digest(&digest).contains(&arrow_key));
    drop(worlds);
    drop(storage);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un chunk déchargé emporte ses entités sur le disque, comme chez BDS ; la sauvegarde suivante les y laisse,
/// et elles reviennent quand le chunk est relu (mobs, objet, peinture, orbe d'XP et flèche). Une entité sauvée
/// plus tôt dans un autre chunk quitte la liste de ce chunk.
#[test]
fn unloaded_chunk_takes_its_entities_to_disk() {
    let dir = temp_world("unload");
    let storage = Arc::new(Mutex::new(WorldStorage::open(&dir).unwrap()));
    let worlds = Worlds::from_shared_storage(Some(storage.clone()), 1, "flat");
    let mut mobs = MobEntityManager::new();
    let cow = MobEntity::spawn(MobKind::Cow, [4.5, -60.0, 4.5]);
    let cow_id = cow.base.entity_runtime_id;
    mobs.insert(cow);
    mobs.insert(MobEntity::spawn(MobKind::Pig, [100.5, -60.0, 100.5]));
    let mut items = ItemEntityManager::new();
    items.spawn(PendingItemEntitySpawn::stationary(
        stack("minecraft:diamond", 2),
        [20.5, -60.0, 4.5],
    ));
    let mut passive = PassiveEntityManager::new();
    let motive = crate::painting::MOTIVES
        .iter()
        .find(|m| m.name == "Kebab")
        .unwrap();
    let painting = crate::painting::Painting::new(0, [6, -59, 6], crate::painting::NORTH, motive);
    passive
        .paintings
        .by_id
        .insert(painting.runtime_id, painting);
    passive.spawn_xp_orb(ExperienceOrbEntity::new(900, 900, [9.5, -60.0, 2.5], 3));
    let mut projectiles = ProjectileManager::new();
    projectiles.launch(Projectile::from_dispenser(
        crate::projectile::ProjectileKind::Arrow,
        [12.5, -59.0, 5.5],
        [0.0, -0.5, 0.0],
        0,
    ));
    let mut blocks = BlockEntities::new();
    macro_rules! all {
        () => {
            Entities {
                mobs: &mut mobs,
                items: &mut items,
                passive: &mut passive,
                projectiles: &mut projectiles,
                blocks: &mut blocks,
            }
        };
    }
    {
        let mut cache = worlds.overworld().lock().unwrap();
        for (cx, cz) in [(0, 0), (1, 0), (6, 6)] {
            cache.get_chunk(cx, cz);
        }
    }
    // La vache est sauvée dans le chunk (0, 0), puis passe dans le chunk (1, 0).
    save_all(&worlds, &all!(), true);
    mobs.get_mut(cow_id).unwrap().base.position = [20.5, -60.0, 8.5];

    let unloaded: HashSet<(i32, i32)> = [(0, 0), (1, 0)].into();
    let removed = {
        let mut cache = worlds.overworld().lock().unwrap();
        let removed = unload_chunks(&mut cache, &unloaded, &mut all!());
        cache.run_on_saver(Box::new(|| {}), true);
        removed
    };
    assert_eq!(removed.len(), 5);
    assert_eq!(mobs.all().count(), 1, "le cochon du chunk (6, 6) reste");
    assert_eq!(items.all().count(), 0);
    assert!(passive.paintings.by_id.is_empty());
    assert!(passive.xp_orbs.is_empty());
    assert_eq!(projectiles.saved_arrows(1).len(), 0);

    // La sauvegarde suivante ne voit que le cochon et laisse les cinq autres sur le disque.
    save_all(&worlds, &all!(), true);
    assert_eq!(actor_keys(&storage).len(), 6);
    let digest = |cx: i32, cz: i32| {
        let bytes = storage
            .lock()
            .unwrap()
            .db_mut()
            .get(&keys::digest_key((0, cx, cz)))
            .unwrap_or_default();
        keys::parse_digest(&bytes).len()
    };
    assert_eq!(
        (digest(0, 0), digest(1, 0)),
        (3, 2),
        "peinture, orbe et flèche ; vache et diamant"
    );

    // Le chunk relu rend ses entités, sous de nouvelles clés ; les anciennes partent à la sauvegarde.
    let spawned_orb;
    {
        let mut cache = worlds.overworld().lock().unwrap();
        cache.save_dirty();
        cache.execute_light_updates();
        let in_use: HashSet<(i32, i32)> = [(6, 6)].into();
        let now = std::time::Instant::now();
        cache.unload_unused(&in_use, now);
        let gone = cache.unload_unused(&in_use, now + std::time::Duration::from_secs(31));
        assert!(gone.contains(&(0, 0)) && gone.contains(&(1, 0)));
        for (cx, cz) in [(0, 0), (1, 0)] {
            cache.get_chunk(cx, cz);
        }
        let spawned = spawn_loaded(&mut cache, &mut all!());
        assert_eq!(spawned.orbs.len(), 1);
        spawned_orb = spawned.orbs.into_iter().next();
    }
    let mut kinds: Vec<_> = mobs.all().map(|m| m.kind).collect();
    kinds.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(kinds, [MobKind::Cow, MobKind::Pig]);
    assert_eq!(items.all().count(), 1);
    assert_eq!(passive.paintings.by_id.len(), 1);
    assert_eq!(projectiles.saved_arrows(1).len(), 1);
    passive.spawn_xp_orb(spawned_orb.unwrap());
    save_all(&worlds, &all!(), true);
    assert_eq!(actor_keys(&storage).len(), 6);
    drop(worlds);
    drop(storage);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Mesure (ignorée) : relit les entités de toute une base écrite par BDS, sur une copie
/// (`MCRS_BDS_DB=<copie>/db cargo test -p mc-rs-server -- --ignored bds_world_entities --nocapture`).
#[test]
#[ignore]
fn bds_world_entities() {
    let path = std::env::var("MCRS_BDS_DB").expect("MCRS_BDS_DB");
    let mut db = rusty_leveldb::DB::open(&path, crate::world::storage::leveldb_options()).unwrap();
    let mut chunks = Vec::new();
    {
        let mut it = db.new_iter().unwrap();
        while let Some((k, _)) = rusty_leveldb::LdbIterator::next(&mut it) {
            if let Some(rest) = k.strip_prefix(keys::DIGEST_PREFIX) {
                let x = i32::from_le_bytes(rest[0..4].try_into().unwrap());
                let z = i32::from_le_bytes(rest[4..8].try_into().unwrap());
                let dim = rest
                    .get(8..12)
                    .map_or(0, |d| i32::from_le_bytes(d.try_into().unwrap()));
                chunks.push((dim, x, z));
            }
        }
    }
    let (mut total, mut loaded) = (0, 0);
    let mut unknown = std::collections::BTreeMap::new();
    let mut items = ItemEntityManager::new();
    for chunk in chunks {
        let (_, actors) = read_actors(&mut db, chunk).unwrap();
        for actor in actors {
            total += 1;
            let identifier = nbt::string(&actor.nbt, "identifier")
                .unwrap_or_default()
                .to_string();
            let ok = match identifier.as_str() {
                "minecraft:item" => objects::load_item(&actor.nbt, chunk.0, &mut items),
                "minecraft:painting" => objects::load_painting(&actor.nbt, chunk.0).is_some(),
                "minecraft:xp_orb" => objects::load_orb(&actor.nbt, chunk.0).is_some(),
                "minecraft:arrow" => Projectile::load_arrow(&actor.nbt, chunk.0).is_some(),
                "minecraft:tnt" => BlockEntities::new().load_tnt(&actor.nbt, chunk.0).is_some(),
                "minecraft:falling_block" => BlockEntities::new()
                    .load_falling_block(&actor.nbt, chunk.0)
                    .is_some(),
                _ => MobEntity::load_nbt(&actor.nbt, chunk.0).is_some(),
            };
            if ok {
                loaded += 1;
            } else {
                *unknown.entry(identifier).or_insert(0) += 1;
            }
        }
    }
    println!("{loaded} acteurs relus sur {total} ; non relus : {unknown:?}");
    assert!(total > 0);
}

/// Allay : la réserve d'une case (`ChestItems`, case 0, écrite même vide) et l'objet donné par le joueur
/// (`WasPickedUp` 1), comme la sauvegarde de BDS 1.26.70.3 relevée par `volants_allay2`.
#[test]
fn allay_reserve_round_trip() {
    let mut allay = MobEntity::spawn(MobKind::Allay, [2.5, -59.0, 0.5]);
    let empty = allay.save_nbt(3);
    let NbtTag::List(slots) = empty.get("ChestItems").expect("ChestItems écrit vide") else {
        panic!("ChestItems n'est pas une liste");
    };
    assert_eq!(slots.len(), 1);

    allay.state.chest_items = vec![stack("minecraft:cobblestone", 5)];
    allay.equipment.mainhand = Some(stack("minecraft:dirt", 1));
    allay.state.owner = Some(7);
    let c = allay.save_nbt(3);
    let NbtTag::List(hand) = c.get("Mainhand").unwrap() else {
        panic!("Mainhand n'est pas une liste");
    };
    let NbtTag::Compound(hand) = &hand[0] else {
        panic!("case de main vide");
    };
    assert!(matches!(hand.get("WasPickedUp"), Some(NbtTag::Byte(1))));
    let back = MobEntity::load_nbt(&c, 0).unwrap();
    let ids = |items: &[ItemStack]| items.iter().map(|i| (i.id, i.count)).collect::<Vec<_>>();
    assert_eq!(ids(&back.state.chest_items), ids(&allay.state.chest_items));

    // À la mort : la réserve en une pile, et l'objet donné par le joueur.
    let mut dead = back;
    let drops = crate::entity_interact::entity_inventory::take_on_death(&mut dead);
    assert_eq!(
        ids(&drops),
        vec![
            (item_id("minecraft:cobblestone"), 5),
            (item_id("minecraft:dirt"), 1)
        ]
    );
    // Objet mis en main par `/replaceitem` (sans propriétaire) : il reste.
    let mut commanded = MobEntity::spawn(MobKind::Allay, [2.5, -59.0, 0.5]);
    commanded.equipment.mainhand = Some(stack("minecraft:stone", 1));
    assert!(crate::entity_interact::entity_inventory::take_on_death(&mut commanded).is_empty());
}

/// Perroquet posé sur une épaule : sauvegardé avec `+minecraft:parrot_riding_player` et relu avec son
/// propriétaire comme joueur à rejoindre (relevé `volants_shoulder`).
#[test]
fn shoulder_parrot_round_trip() {
    let mut parrot = MobEntity::spawn(MobKind::Parrot, [0.4, -58.38, 0.1]);
    crate::entity_interact::animals::set_tamed(&mut parrot, -4294967295);
    parrot.state.shoulder_owner = Some(-4294967295);
    let c = parrot.save_nbt(3);
    let NbtTag::List(groups) = c.get("definitions").expect("groupes écrits") else {
        panic!("definitions n'est pas une liste");
    };
    assert!(groups
        .iter()
        .any(|g| matches!(g, NbtTag::String(s) if s == "+minecraft:parrot_riding_player")));
    let back = MobEntity::load_nbt(&c, 0).unwrap();
    assert_eq!(back.state.shoulder_owner, Some(-4294967295));

    // Perroquet apprivoisé au sol : rien à rejoindre.
    parrot.state.shoulder_owner = None;
    let back = MobEntity::load_nbt(&parrot.save_nbt(3), 0).unwrap();
    assert_eq!(back.state.shoulder_owner, None);
}
