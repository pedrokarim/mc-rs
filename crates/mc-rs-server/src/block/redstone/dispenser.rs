//! Distributeur et dropper : au front montant de la puissance (`triggered_bit`), 4 ticks de jeu plus tard, un
//! item pris dans une case au hasard est lancé devant le bloc. Le dropper le verse dans le conteneur qui lui fait
//! face s'il y en a un ; le distributeur s'en sert selon l'item (flèche tirée, TNT amorcée, seau vidé ou rempli,
//! briquet, poudre d'os), sinon le lance comme le dropper.
//!
//! Port d'Allay (`BlockDispenserBaseComponentImpl`, `BlockEntityDispenserBaseComponentImpl`,
//! `block/dispenser/*DispenseBehavior`), qui suit vanilla. Le contenu est celui du block entity
//! (`crate::block::container`).

use crate::projectile::ProjectileKind;
use rand::Rng;

use super::is_powered;
use crate::block::behavior::{
    self, Behavior, InteractContext, ItemChange, PlaceContext, Transaction, UiRequest,
};
use crate::block::container;
use crate::block::facing::Facing;
use crate::block::families::fire::{self, Tnt};
use crate::block::physics;
use crate::block::state;
use crate::block::world::{center, item_stack, BlockWorld, EntityRequest};
use crate::liquid_flow::{Kind, Liquid};
use crate::world::block_registry::BLOCKS;
use mc_rs_proto::packets::player::ItemStack;

/// Délai entre le front montant et le tir (Allay `DISPENSE_DELAY`, 200 ms).
const DISPENSE_DELAY: u64 = 4;

/// BedrockProtocol `LevelEvent::PARTICLE_SHOOT`.
const PARTICLE_SHOOT: i32 = 2000;

/// Mèche de la TNT lancée (Allay `TNTDispenseBehavior`).
const TNT_FUSE: u32 = 80;

/// `dispenser` et `dropper`.
pub struct Dispenser;

fn facing(id: u32) -> Facing {
    state::get_int(id, "facing_direction")
        .and_then(Facing::from_index)
        .unwrap_or(Facing::Down)
}

fn triggered(id: u32) -> bool {
    state::get_bool(id, "triggered_bit").unwrap_or(false)
}

fn is_dropper(id: u32) -> bool {
    state::short_name(id) == "dropper"
}

/// `facing_direction` tourné vers le joueur, haut et bas compris (Allay `calculateFacing`) : distributeur,
/// dropper, tonneau.
pub fn place_toward_player(ctx: &PlaceContext, tx: &mut Transaction) -> bool {
    let mut face = super::piston::placement_facing(ctx);
    if face.is_horizontal() {
        face = face.opposite();
    }
    let id =
        state::with_int(ctx.block, "facing_direction", face.index() as i32).unwrap_or(ctx.block);
    tx.add(ctx.replace_pos, id);
    true
}

impl Behavior for Dispenser {
    fn place(&self, _w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        place_toward_player(ctx, tx)
    }

    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        container::inventory_mut(w, pos);
        self.on_nearby_block_change(w, pos, id);
    }

    fn on_interact(
        &self,
        _w: &mut BlockWorld,
        _pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        ctx.ui = Some(UiRequest::Container);
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let powered = is_powered(w, pos);
        if powered && !triggered(id) {
            if let Some(next) = state::with_bool(id, "triggered_bit", true) {
                w.set(pos, next);
            }
            w.schedule(pos, DISPENSE_DELAY);
        } else if !powered && triggered(id) {
            if let Some(next) = state::with_bool(id, "triggered_bit", false) {
                w.set(pos, next);
            }
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        dispense(w, pos, id);
    }
}

/// Résultat d'un tir : `None` si rien n'est parti (son d'échec, l'item reste), sinon ce qui remplace l'item
/// utilisé (seau rempli ou vidé, briquet usé).
type Outcome = Option<Option<ItemStack>>;

/// Allay `tryDispense` : une case non vide tirée au hasard (échantillonnage à réservoir), son item part seul.
fn dispense(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    let Some(slots) = container::inventory(w, pos) else {
        return;
    };
    let mut rng = w.rng();
    let mut seen = 0;
    let mut chosen = None;
    for (i, stack) in slots.iter().enumerate() {
        if !stack.is_air() && stack.count > 0 {
            seen += 1;
            if rng.gen_range(0..seen) == 0 {
                chosen = Some(i);
            }
        }
    }
    let Some(slot) = chosen else {
        w.world_sound("block.click.fail", center(pos));
        return;
    };
    let item = slots[slot].clone();
    let face = facing(id);
    let outcome = if is_dropper(id) {
        drop_into(w, pos, face, &item)
    } else {
        dispense_item(w, pos, face, &item)
    };
    let Some(remaining) = outcome else {
        w.world_sound("block.click.fail", center(pos));
        return;
    };
    let Some(slots) = container::inventory_mut(w, pos) else {
        return;
    };
    let stack = &mut slots[slot];
    stack.count -= 1;
    if stack.count == 0 {
        *stack = ItemStack::AIR;
    }
    // Allay `handleRemainingItem` : dans la case vidée, sinon ailleurs dans le bloc, sinon par terre.
    if let Some(remaining) = remaining.filter(|r| !r.is_air()) {
        let size = slots.len();
        let rest = if slots[slot].is_air() {
            slots[slot] = remaining;
            ItemStack::AIR
        } else {
            container::insert(slots, 0..size, remaining)
        };
        if !rest.is_air() {
            w.drop_item(center(pos), rest);
        }
    }
    w.update_around(pos);
}

/// BedrockProtocol `LevelEvent::SOUND_SHOOT`, envoyé par BDS 1.26.66.1 avant les particules d'une flèche tirée.
const SOUND_SHOOT: i32 = 1002;

/// Donnée du `SOUND_SHOOT` d'une flèche chez BDS 1.26.66.1 (banc de parité, `survie-redstone/distributeur`).
const SOUND_SHOOT_ARROW_DATA: i32 = 78_642;

/// Ce qui part du bloc, pour les sons du tir.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shot {
    /// Flèche : `SOUND_SHOOT` avant les particules.
    Projectile,
    /// Item lancé ou action sur le bloc d'en face.
    Item,
    /// Item lâché par un dropper : un second clic au coin du bloc.
    Dropped,
}

/// Sons et particules d'un tir réussi, dans l'ordre de BDS 1.26.66.1 (banc de parité, `survie-redstone` :
/// `distributeur`, `distributeur-galet`, `dropper`) : particules (Allay `ShootParticle`) puis `block.click` à leur
/// position, devant la face. Pour une flèche, un `SOUND_SHOOT` précède les particules ; un dropper qui lance un
/// item ajoute un `block.click` au coin nord-ouest du bas du bloc (sa position entière).
fn effects(w: &mut BlockWorld, pos: [i32; 3], face: Facing, shot: Shot) {
    let (data, shoot) = shoot_point(pos, face);
    if shot == Shot::Projectile {
        w.level_event(SOUND_SHOOT, shoot, SOUND_SHOOT_ARROW_DATA);
    }
    w.level_event(PARTICLE_SHOOT, shoot, data);
    w.world_sound("block.click", shoot);
    if shot == Shot::Dropped {
        w.world_sound("block.click", [pos[0] as f32, pos[1] as f32, pos[2] as f32]);
    }
}

/// Loi normale centrée réduite (Box-Muller), pour l'écart aléatoire des tirs (Java `nextGaussian`).
pub(crate) fn gaussian(rng: &mut impl Rng) -> f32 {
    let u1: f32 = rng.gen_range(f32::EPSILON..1.0);
    let u2: f32 = rng.gen();
    (-2.0 * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
}

fn short_item(item: &ItemStack) -> &'static str {
    crate::item_registry::item_name_by_id(item.id)
        .map(|n| n.strip_prefix("minecraft:").unwrap_or(n))
        .unwrap_or("")
}

/// Allay `DefaultDispenseBehavior::dropItem` : un item lancé devant le bloc.
fn throw(w: &mut BlockWorld, pos: [i32; 3], face: Facing, item: &ItemStack) {
    let c = center(pos);
    let o = face.offset();
    let lower = if face.is_horizontal() { 0.15625 } else { 0.125 };
    let position = [
        c[0] + o[0] as f32 * 0.7,
        c[1] + o[1] as f32 * 0.7 - lower,
        c[2] + o[2] as f32 * 0.7,
    ];
    let mut rng = w.rng();
    let speed = rng.gen::<f32>() * 0.1 + 0.2;
    let spread = 0.0075 * 6.0;
    let motion = [
        o[0] as f32 * speed + gaussian(&mut rng) * spread,
        0.2 + gaussian(&mut rng) * spread,
        o[2] as f32 * speed + gaussian(&mut rng) * spread,
    ];
    w.spawn(EntityRequest::ThrowItem {
        position,
        item: ItemStack {
            count: 1,
            ..item.clone()
        },
        motion,
    });
}

/// Allay `DefaultDispenseBehavior::dispense`.
fn default_dispense(w: &mut BlockWorld, pos: [i32; 3], face: Facing, item: &ItemStack) -> Outcome {
    // shortcut: l'armure n'est pas mise sur l'entité qui se tient devant (Allay `tryEquipArmor`), elle est lancée
    // comme un autre item ; à faire quand les blocs pourront équiper une entité de la boucle principale.
    throw(w, pos, face, item);
    effects(w, pos, face, Shot::Item);
    Some(None)
}

/// Allay `DropperDispenseBehavior` : dans le conteneur d'en face (par la face qui regarde le dropper), sinon lancé.
fn drop_into(w: &mut BlockWorld, pos: [i32; 3], face: Facing, item: &ItemStack) -> Outcome {
    let target = face.side(pos);
    if container::kind_of(w.get(target)).is_some() {
        let one = ItemStack {
            count: 1,
            ..item.clone()
        };
        if container::give(w, target, face == Facing::Down, one) {
            w.update_around(target);
            return Some(None);
        }
    }
    throw(w, pos, face, item);
    effects(w, pos, face, Shot::Dropped);
    Some(None)
}

/// Le comportement du distributeur pour chaque item (Allay `DispenserBehaviorRegistryLoader`).
fn dispense_item(w: &mut BlockWorld, pos: [i32; 3], face: Facing, item: &ItemStack) -> Outcome {
    let front = face.side(pos);
    match short_item(item) {
        // Allay `DispenserBehaviorRegistryLoader` : `ProjectileDispenseBehavior(ARROW, 1.5)`, `(SNOWBALL, 1.0)`,
        // `EggProjectileDispenseBehavior` (vitesse 1,0).
        "arrow" => shoot(w, pos, face, ProjectileKind::Arrow, 1.5),
        "snowball" => shoot(w, pos, face, ProjectileKind::Snowball, 1.0),
        "egg" => shoot(w, pos, face, ProjectileKind::Egg, 1.0),
        "tnt" => {
            // Allay `TNTDispenseBehavior` : TNT amorcée devant le bloc, mèche de 80 ticks.
            // shortcut: la TNT part sans la petite poussée vers le haut d'Allay, à ajouter quand `PrimedTnt`
            // portera une vitesse initiale.
            w.spawn(EntityRequest::PrimedTnt {
                position: [
                    front[0] as f32 + 0.5,
                    front[1] as f32,
                    front[2] as f32 + 0.5,
                ],
                fuse: TNT_FUSE,
                works_underwater: false,
            });
            effects(w, pos, face, Shot::Item);
            Some(None)
        }
        "flint_and_steel" => {
            // Allay `FlintAndSteelDispenseBehavior` : allume la TNT d'en face, ou du feu sur un bloc qui le porte.
            let target = w.get(front);
            let used = if matches!(state::short_name(target), "tnt" | "underwater_tnt") {
                Tnt::ignite(w, front, TNT_FUSE);
                true
            } else {
                target == BLOCKS.air
                    && physics::support(w.get(Facing::Down.side(front)), Facing::Up).is_full()
                    && fire::light(w, front)
            };
            if !used {
                return default_dispense(w, pos, face, item);
            }
            effects(w, pos, face, Shot::Item);
            Some(Some(damaged(item)))
        }
        "bucket" => {
            // Allay `BucketDispenseBehavior::handleEmptyBucket` : une source de liquide d'en face remplit le seau.
            match Liquid::from_id(w.get(front)).filter(|l| l.is_source()) {
                Some(liquid) => {
                    w.set(front, BLOCKS.air);
                    effects(w, pos, face, Shot::Item);
                    let name = match liquid.kind {
                        Kind::Water => "minecraft:water_bucket",
                        Kind::Lava => "minecraft:lava_bucket",
                    };
                    Some(item_stack(name, 1))
                }
                None => default_dispense(w, pos, face, item),
            }
        }
        "water_bucket" | "lava_bucket" => {
            // Allay `handleFilledBucket` : le liquide coule devant le bloc s'il y a la place.
            let kind = if short_item(item) == "water_bucket" {
                Kind::Water
            } else {
                Kind::Lava
            };
            if !behavior::can_be_replaced(w.get(front)) {
                return default_dispense(w, pos, face, item);
            }
            let source = match kind {
                Kind::Water => w.poured_water(),
                Kind::Lava => Liquid::new(kind, 0, false).id(),
            };
            if source == BLOCKS.air {
                w.world_sound("fizz", center(front));
            } else {
                w.set(front, source);
            }
            effects(w, pos, face, Shot::Item);
            Some(item_stack("minecraft:bucket", 1))
        }
        "bone_meal" => {
            // Vanilla `BoneMealItem` par le distributeur : la plante d'en face pousse comme sous la main d'un
            // joueur ; rien ne part si elle ne peut pas pousser.
            let target = w.get(front);
            let mut ctx = InteractContext::new(
                item.clone(),
                "minecraft:bone_meal".to_string(),
                face.opposite(),
                center(front),
            );
            let handled =
                behavior::of(target).is_some_and(|b| b.on_interact(w, front, target, &mut ctx));
            if handled && matches!(ctx.item_change, ItemChange::Consume(_)) {
                effects(w, pos, face, Shot::Item);
                Some(None)
            } else {
                None
            }
        }
        // shortcut: charges de vent, potions, fioles d'expérience, tridents, boules de feu, fusées, œufs
        // d'apparition et bateaux partent comme des items ; la charge de vent attend sa rafale à l'impact dans
        // `projectile/`, les autres leur port depuis Allay
        _ => default_dispense(w, pos, face, item),
    }
}

/// Allay `PacketEncoder::ShootParticle` : direction codée sur 0..8 et point de tir, décalé du centre vers la face.
/// BDS 1.26.70.3 fait aussi partir ses projectiles de ce point (son `disappeared` de la boule de neige et de l'œuf à
/// 11,2 pour un distributeur en 10 tourné vers l'est, harnais `survie-regles/distributeur-projectiles`).
fn shoot_point(pos: [i32; 3], face: Facing) -> (i32, [f32; 3]) {
    let c = center(pos);
    let (data, offset) = match face {
        Facing::Down => (4, [0.0, -0.9, 0.0]),
        Facing::Up => (4, [0.0, 0.5, 0.0]),
        Facing::North => (1, [0.0, -0.2, -0.7]),
        Facing::South => (7, [0.0, -0.2, 0.7]),
        Facing::West => (3, [-0.7, -0.2, 0.0]),
        Facing::East => (5, [0.7, -0.2, 0.0]),
    };
    (data, [c[0] + offset[0], c[1] + offset[1], c[2] + offset[2]])
}

/// Allay `ProjectileDispenseBehavior::dispense` : projectile lancé du point de tir vers la face un peu relevée (+0,1 en
/// hauteur), à `speed` blocs par tick, dispersion gaussienne de 0,0075 × 6, son et particule du tir.
fn shoot(
    w: &mut BlockWorld,
    pos: [i32; 3],
    face: Facing,
    kind: ProjectileKind,
    speed: f32,
) -> Outcome {
    let o = face.offset();
    let (dx, dy, dz) = (o[0] as f32, o[1] as f32 + 0.1, o[2] as f32);
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    let mut rng = w.rng();
    let spread = 0.0075 * 6.0;
    let motion = [
        dx / len * speed + gaussian(&mut rng) * spread,
        dy / len * speed + gaussian(&mut rng) * spread,
        dz / len * speed + gaussian(&mut rng) * spread,
    ];
    w.spawn(EntityRequest::Projectile {
        kind,
        position: shoot_point(pos, face).1,
        motion,
    });
    effects(w, pos, face, Shot::Projectile);
    Some(None)
}

/// Briquet usé d'un point par le distributeur (Allay `damageItem`), cassé au bout de sa durabilité.
fn damaged(item: &ItemStack) -> ItemStack {
    let mut used = item.clone();
    if crate::durability::apply_damage(&mut used, 1) {
        ItemStack::AIR
    } else {
        used
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};
    use crate::world::chunk_cache::ChunkCache;

    fn put(cache: &mut ChunkCache, pos: [i32; 3], item: ItemStack) {
        let mut w = BlockWorld::new(cache);
        container::inventory_mut(&mut w, pos).unwrap()[0] = item;
    }

    fn count(cache: &mut ChunkCache, pos: [i32; 3]) -> u16 {
        let w = BlockWorld::new(cache);
        container::inventory(&w, pos)
            .unwrap_or(&[])
            .iter()
            .filter(|s| !s.is_air())
            .map(|s| s.count)
            .sum()
    }

    fn facing_east(name: &str) -> u32 {
        state::with_int(
            BLOCKS.get(name),
            "facing_direction",
            Facing::East.index() as i32,
        )
        .unwrap()
    }

    #[test]
    fn dropper_fills_the_chest_in_front_once_per_pulse() {
        let mut cache = flat_cache("dropper");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, facing_east("minecraft:dropper"));
        cache.set_block(1, y, 0, BLOCKS.get("minecraft:chest"));
        run(&mut cache, 1);
        put(
            &mut cache,
            [0, y, 0],
            item_stack("minecraft:cobblestone", 5).unwrap(),
        );
        cache.set_block(-1, y, 0, BLOCKS.get("minecraft:redstone_block"));
        run(&mut cache, 2);
        assert!(triggered(block(&cache, [0, y, 0])));
        assert_eq!(count(&mut cache, [1, y, 0]), 0);
        run(&mut cache, 5);
        assert_eq!(count(&mut cache, [1, y, 0]), 1);
        assert_eq!(count(&mut cache, [0, y, 0]), 4);
        // Toujours alimenté : pas de second tir.
        run(&mut cache, 10);
        assert_eq!(count(&mut cache, [1, y, 0]), 1);
        cache.set_block(-1, y, 0, BLOCKS.air);
        run(&mut cache, 2);
        assert!(!triggered(block(&cache, [0, y, 0])));
    }

    #[test]
    fn dispenser_fills_a_bucket_and_shoots_arrows() {
        let mut cache = flat_cache("dispenser");
        let y = ground(&mut cache);
        let water = Liquid::new(Kind::Water, 0, false).id();
        cache.set_block(0, y, 0, facing_east("minecraft:dispenser"));
        run(&mut cache, 1);
        put(
            &mut cache,
            [0, y, 0],
            item_stack("minecraft:bucket", 1).unwrap(),
        );
        cache.set_block(1, y, 0, water);
        let id = block(&cache, [0, y, 0]);
        let mut w = BlockWorld::new(&mut cache);
        dispense(&mut w, [0, y, 0], id);
        assert_eq!(block(&cache, [1, y, 0]), BLOCKS.air);
        let w = BlockWorld::new(&mut cache);
        let slot = container::inventory(&w, [0, y, 0]).unwrap()[0].clone();
        assert_eq!(short_item(&slot), "water_bucket");

        put(
            &mut cache,
            [0, y, 0],
            item_stack("minecraft:arrow", 2).unwrap(),
        );
        cache.block_updates.take_effects();
        let id = block(&cache, [0, y, 0]);
        let mut w = BlockWorld::new(&mut cache);
        dispense(&mut w, [0, y, 0], id);
        let spawned = cache.block_updates.take_effects().entities;
        assert!(matches!(
            spawned.as_slice(),
            [EntityRequest::Projectile { kind: ProjectileKind::Arrow, motion, .. }] if motion[0] > 1.3
        ));
        assert_eq!(count(&mut cache, [0, y, 0]), 1);
    }
}
