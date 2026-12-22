//! Feu (PMMP `Fire`, `SoulFire`), allumage au briquet (`FlintSteel::onInteractBlock`) et TNT (`TNT`).
//!
//! La règle `doFireTick` à faux arrête la propagation et l'extinction naturelle du feu, comme dans le jeu ; PMMP
//! n'a pas de règles de jeu. Les propriétés `minecraft:connection_*` du feu (protocole 2225 : côtés où il brûle
//! le bloc voisin) sont relevées sur BDS 1.26.66.1 (`with_connections`).

use super::connections::connection_key;
use crate::block::behavior::{Behavior, InteractContext, ItemChange};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::{center, BlockWorld, EntityRequest};
use crate::world::block_registry::BLOCKS;

const MAX_AGE: i32 = 15;

fn age(id: u32) -> i32 {
    state::get_int(id, "age").unwrap_or(0)
}

fn fire_with_age(id: u32, age: i32) -> u32 {
    state::with_int(id, "age", age.min(MAX_AGE)).unwrap_or(id)
}

/// Faces du feu qui portent une connexion (le bas n'en a pas).
const CONNECTED_FACES: [Facing; 5] = [
    Facing::North,
    Facing::East,
    Facing::South,
    Facing::West,
    Facing::Up,
];

/// Connexion vers chaque voisin inflammable (côtés et dessus), quel que soit le bloc du dessous : relevé sur BDS
/// 1.26.66.1, où un feu posé sur de la pierre ou sur des planches s'accroche aussi aux planches voisines
/// (dragonfly ne connecte pas un feu qui repose sur un bloc).
pub fn with_connections(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
    let mut new = id;
    for face in CONNECTED_FACES {
        let burns = physics::is_flammable(w.get(face.side(pos)));
        new = state::with_bool(new, connection_key(face), burns).unwrap_or(new);
    }
    new
}

/// PMMP `SoulFire::canBeSupportedBy`.
fn supports_soul_fire(id: u32) -> bool {
    matches!(state::short_name(id), "soul_sand" | "soul_soil")
}

/// PMMP `Block::burnsForever` : netherrack, magma, bedrock marquée `infiniburn_bit`, et toute bedrock dans
/// l'End (étiquette `infiniburn_end` de Java). Relevé sur BDS 1.26.66.1 : un feu posé sur la bedrock du portail
/// de sortie brûle encore après 60 s à `randomTickSpeed` 300, le même feu sur de la bedrock de l'Overworld
/// s'éteint en 22 s à la vitesse 1.
fn burns_forever(id: u32, dimension: i32) -> bool {
    match state::short_name(id) {
        "netherrack" | "magma" => true,
        "bedrock" => dimension == 2 || state::get_bool(id, "infiniburn_bit") == Some(true),
        _ => false,
    }
}

/// PMMP `FlintSteel::onInteractBlock` : du feu à la place de l'air, son `ignite`. `false` si la place n'est pas
/// libre.
pub fn light(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    if w.get(pos) != BLOCKS.air {
        return false;
    }
    let fire = with_connections(w, pos, BLOCKS.get("minecraft:fire"));
    w.set(pos, fire);
    w.sound("ignite", center(pos));
    true
}

/// Feu posé sans briquet, sans son : bloc d'air au-dessus d'un bloc qui le porte (explosion de la boule de feu du
/// ghast, Java `Explosion::finalizeExplosion`) ou bloc touché par la petite boule de feu du blaze. `false` si la place
/// n'est pas libre ou rien ne porte le feu.
pub fn set_fire(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    Fire::can_be_supported_by(w.get([pos[0], pos[1] - 1, pos[2]])) && place(w, pos)
}

/// Feu à la place de l'air, sans son ni condition d'appui (Java `SmallFireball::onHitBlock`). `false` si la place
/// n'est pas libre.
pub fn place(w: &mut BlockWorld, pos: [i32; 3]) -> bool {
    if w.get(pos) != BLOCKS.air {
        return false;
    }
    let fire = with_connections(w, pos, BLOCKS.get("minecraft:fire"));
    w.set(pos, fire);
    true
}

pub fn is_lava(id: u32) -> bool {
    matches!(state::short_name(id), "lava" | "flowing_lava")
}

/// Lava sets fire to what burns around it (vanilla `LavaFluid.randomTick`; BDS 1.26.70.3 burns the planks around four
/// sources in 15 s at speed 100, `liquides/lave-allume`; PMMP does not have it).
pub fn lava_random_tick(w: &mut BlockWorld, pos: [i32; 3]) {
    if !w.rules().do_fire_tick {
        return;
    }
    let steps = w.rand_range(0, 2);
    let beside = |w: &mut BlockWorld, p: [i32; 3], dy: i32| {
        [
            p[0] + w.rand_range(-1, 1),
            p[1] + dy,
            p[2] + w.rand_range(-1, 1),
        ]
    };
    if steps == 0 {
        for _ in 0..3 {
            let target = beside(w, pos, 0);
            let above = Facing::Up.side(target);
            if w.is_loaded(target) && physics::is_flammable(w.get(target)) {
                spread_from_lava(w, above, pos);
            }
        }
        return;
    }
    let mut target = pos;
    for _ in 0..steps {
        target = beside(w, target, 1);
        if !w.is_loaded(target) {
            return;
        }
        let id = w.get(target);
        if id == BLOCKS.air {
            if Fire::has_adjacent_flammable_blocks(w, target) {
                spread_from_lava(w, target, pos);
                return;
            }
        } else if physics::is_solid(id) {
            return;
        }
    }
}

fn spread_from_lava(w: &mut BlockWorld, target: [i32; 3], source: [i32; 3]) {
    if w.get(target) == BLOCKS.air {
        let fire = with_connections(w, target, BLOCKS.get("minecraft:fire"));
        w.spread(target, fire, source);
    }
}

/// Feu (`age` 0 à 15).
pub struct Fire;

impl Fire {
    fn can_be_supported_by(id: u32) -> bool {
        physics::support(id, Facing::Up).is_full()
    }

    fn has_adjacent_flammable_blocks(w: &BlockWorld, pos: [i32; 3]) -> bool {
        Facing::ALL
            .iter()
            .any(|f| physics::is_flammable(w.get(f.side(pos))))
    }

    /// PMMP `Fire::burnBlock`.
    fn burn_block(w: &mut BlockWorld, pos: [i32; 3], id: u32, target: [i32; 3], chance_bound: i32) {
        let block = w.get(target);
        if w.rand_range(0, chance_bound) >= physics::flammability(block) as i32 {
            return;
        }
        let mut ev = crate::event::block::BlockBurnEvent {
            position: target,
            block_runtime_id: block,
            cause_position: pos,
            cancelled: false,
        };
        if !w.call_event(&mut ev) {
            return;
        }
        on_incinerate(w, target, block);
        if w.get(target) != block {
            return;
        }
        let fire_age = age(id);
        let mut spread = false;
        if w.rand_range(0, fire_age + 9) < 5 {
            let new = fire_with_age(id, fire_age + (w.rand_range(0, 4) >> 2));
            spread = w.spread(target, new, pos);
        }
        if !spread {
            w.set(target, BLOCKS.air);
        }
    }

    /// PMMP `Fire::spreadFire` : feu gagnant l'air voisin d'un bloc qui l'attise.
    fn spread_fire(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let difficulty_chance_increase = w.rules().difficulty * 7;
        let fire_age = age(id);
        let age_divisor = fire_age + 30;
        for y in -1..=4 {
            let random_bound = 100 + if y > 1 { (y - 1) * 100 } else { 0 };
            for z in -1..=1 {
                for x in -1..=1 {
                    if x == 0 && y == 0 && z == 0 {
                        continue;
                    }
                    let target = [pos[0] + x, pos[1] + y, pos[2] + z];
                    if !w.is_loaded(target) || w.get(target) != BLOCKS.air {
                        continue;
                    }
                    let encouragement = Facing::ALL
                        .iter()
                        .map(|f| physics::flame_encouragement(w.get(f.side(target))) as i32)
                        .max()
                        .unwrap_or(0);
                    if encouragement <= 0 {
                        continue;
                    }
                    let max_chance =
                        (encouragement + 40 + difficulty_chance_increase) / age_divisor;
                    if max_chance > 0 && w.rand_range(0, random_bound - 1) <= max_chance {
                        let new = fire_with_age(id, fire_age + (w.rand_range(0, 4) >> 2));
                        w.spread(target, new, pos);
                    }
                }
            }
        }
    }
}

/// PMMP `Block::onIncinerate` : la TNT s'allume quand le feu la prend.
fn on_incinerate(w: &mut BlockWorld, pos: [i32; 3], id: u32) {
    if Tnt::is_tnt(id) {
        Tnt::ignite(w, pos, 80);
    }
}

impl Behavior for Fire {
    fn can_be_replaced(&self, _id: u32) -> bool {
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let down = w.get(Facing::Down.side(pos));
        if supports_soul_fire(down) {
            w.set(pos, BLOCKS.get("minecraft:soul_fire"));
        } else if !Self::can_be_supported_by(down) && !Self::has_adjacent_flammable_blocks(w, pos) {
            w.set(pos, BLOCKS.air);
        } else {
            // Les connexions ne changent que l'apparence : voisins non prévenus (dragonfly).
            let connected = with_connections(w, pos, id);
            if connected != id {
                w.set_without_update(pos, connected);
            }
            let delay = w.rand_range(30, 40) as u64;
            w.schedule(pos, delay);
        }
    }

    fn ticks_randomly(&self, _id: u32) -> bool {
        true
    }

    fn on_random_tick(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if !w.rules().do_fire_tick {
            return;
        }
        let down = w.get(Facing::Down.side(pos));
        let mut result = None;
        let mut fire = id;
        if age(id) < MAX_AGE && w.rand_range(0, 2) == 0 {
            fire = fire_with_age(id, age(id) + 1);
            result = Some(fire);
        }
        let mut can_spread = true;
        if !burns_forever(down, w.dimension()) {
            if age(fire) == MAX_AGE {
                if !physics::is_flammable(down) && w.rand_range(0, 3) == 3 {
                    can_spread = false;
                    result = Some(BLOCKS.air);
                }
            } else if !Self::has_adjacent_flammable_blocks(w, pos) {
                can_spread = false;
                if physics::is_transparent(down) || age(fire) > 3 {
                    result = Some(BLOCKS.air);
                }
            }
        }
        // BDS 1.26.66.1 n'envoie pas l'âge du feu aux joueurs, seulement son extinction (banc de parité,
        // `survie-cultures/feu-ticks`, `feu-briquet`).
        match result {
            Some(new) if new == BLOCKS.air => w.set(pos, new),
            Some(new) => w.set_silently(pos, new),
            None => {}
        }
        let delay = w.rand_range(30, 40) as u64;
        w.schedule(pos, delay);
        if can_spread {
            for face in Facing::HORIZONTAL {
                Self::burn_block(w, pos, fire, face.side(pos), 300);
            }
            Self::burn_block(w, pos, fire, Facing::Up.side(pos), 350);
            Self::burn_block(w, pos, fire, Facing::Down.side(pos), 350);
            Self::spread_fire(w, pos, fire);
        }
    }

    /// Avec `randomTickSpeed` à 0, le feu de BDS 1.26.66.1 ne s'éteint pas (feu allumé au briquet sur de la
    /// pierre, encore là après 10 s ; éteint après 12 s à la vitesse 1 : banc de parité,
    /// `survie-cultures/feu-briquet`, `feu-vitesse-1`). Le tick reste programmé pour reprendre quand la vitesse
    /// remonte.
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if w.rules().random_tick_speed <= 0 {
            // shortcut: reprise du feu après un retour de randomTickSpeed au-dessus de 0 non mesurée sur BDS, à
            // relever par un harnais qui remonte la vitesse si un écart apparaît.
            let delay = w.rand_range(30, 40) as u64;
            w.schedule(pos, delay);
            return;
        }
        self.on_random_tick(w, pos, id);
    }
}

/// Feu des âmes : s'éteint sans sable ni terre des âmes dessous.
pub struct SoulFire;

impl Behavior for SoulFire {
    fn can_be_replaced(&self, _id: u32) -> bool {
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !supports_soul_fire(w.get(Facing::Down.side(pos))) {
            w.set(pos, BLOCKS.air);
        }
    }
}

/// TNT (`explode_bit` = PMMP `unstable`), TNT sous-marine (`underwater_tnt`, PMMP `worksUnderwater`).
pub struct Tnt;

impl Tnt {
    fn is_tnt(id: u32) -> bool {
        matches!(state::short_name(id), "tnt" | "underwater_tnt")
    }

    /// PMMP `TNT::ignite` : le bloc devient une TNT amorcée (entité créée par la boucle principale, `block::entities`)
    /// avec une mèche de `fuse` ticks.
    pub fn ignite(w: &mut BlockWorld, pos: [i32; 3], fuse: u32) {
        // `tntExplodes` à faux : BDS 1.26.66.1 laisse le bloc de TNT tel quel, sans l'amorcer (banc de parité,
        // `survie-regles/tnt-inerte`).
        if !w.rules().tnt_explodes {
            return;
        }
        let id = w.get(pos);
        w.set(pos, BLOCKS.air);
        w.spawn(EntityRequest::PrimedTnt {
            position: [pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5],
            fuse,
            works_underwater: state::short_name(id) == "underwater_tnt",
        });
        // PMMP `IgniteSound` : LevelEvent `SOUND_IGNITE`.
        w.level_event(
            1005,
            [pos[0] as f32 + 0.5, pos[1] as f32, pos[2] as f32 + 0.5],
            0,
        );
    }
}

impl Behavior for Tnt {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        _id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        match ctx.item_short() {
            "fire_charge" => ctx.item_change = ItemChange::Consume(1),
            "flint_and_steel" => ctx.item_change = ItemChange::Damage(1),
            // shortcut: l'aura de feu (Fire Aspect) allume aussi la TNT chez PMMP, à ajouter quand InteractContext
            // portera les enchantements de l'item
            _ => return false,
        }
        Self::ignite(w, pos, 80);
        true
    }

    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if state::get_bool(id, "explode_bit") == Some(true) {
            Self::ignite(w, pos, 80);
        } else {
            w.remove(pos);
        }
    }

    /// Vanilla `TntBlock::onPlace` : posée contre une source active, elle s'allume.
    fn on_post_place(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        self.on_nearby_block_change(w, pos, id);
    }

    /// Vanilla `TntBlock::neighborChanged` : alimentée, elle s'allume (mèche de 80 ticks).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if crate::block::redstone::is_powered(w, pos) {
            Self::ignite(w, pos, 80);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run};

    #[test]
    fn fire_spreads_to_wood_and_dies_on_stone() {
        let mut cache = flat_cache("fire");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.stone);
        light(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:fire");
        // Sans rien d'inflammable autour, il finit par s'éteindre.
        run(&mut cache, 200 * 5);
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);

        // Entouré de planches, le feu en brûle.
        let planks = BLOCKS.get("minecraft:oak_planks");
        let around = [[1, y, 0], [-1, y, 0], [0, y, 1], [0, y, -1], [0, y + 1, 0]];
        for p in around {
            cache.set_block(p[0], p[1], p[2], planks);
        }
        light(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        run(&mut cache, 400 * 5);
        let burnt = around
            .iter()
            .filter(|&&p| block(&cache, p) != planks)
            .count();
        assert!(burnt > 0);
    }

    /// Connexions relevées sur BDS 1.26.66.1 : vers chaque voisin inflammable, même quand le feu repose sur un bloc.
    #[test]
    fn fire_connections_like_bds() {
        let mut cache = flat_cache("fire-connections");
        let y = ground(&mut cache);
        cache.block_updates.rules.do_fire_tick = false;
        let planks = BLOCKS.get("minecraft:oak_planks");
        let connected =
            |cache: &crate::world::chunk_cache::ChunkCache, pos: [i32; 3], face: Facing| {
                state::get_bool(block(cache, pos), connection_key(face)).unwrap()
            };

        // Au sol (herbe) : aucune connexion.
        light(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        assert!(Facing::HORIZONTAL
            .iter()
            .all(|&f| !connected(&cache, [0, y, 0], f)));

        // En l'air, planches à l'est, au sud et au-dessus.
        cache.set_block(4, y + 1, 0, planks);
        cache.set_block(3, y + 2, 0, planks);
        cache.set_block(3, y + 1, 1, planks);
        light(&mut BlockWorld::new(&mut cache), [3, y + 1, 0]);
        for (face, expected) in [
            (Facing::East, true),
            (Facing::South, true),
            (Facing::Up, true),
            (Facing::North, false),
            (Facing::West, false),
        ] {
            assert_eq!(connected(&cache, [3, y + 1, 0], face), expected, "{face:?}");
        }

        // Posé sur des planches, planche à l'est : relié à l'est.
        cache.set_block(6, y, 0, planks);
        cache.set_block(7, y + 1, 0, planks);
        light(&mut BlockWorld::new(&mut cache), [6, y + 1, 0]);
        assert!(connected(&cache, [6, y + 1, 0], Facing::East));

        // Planche posée après coup à côté d'un feu : la connexion suit.
        cache.set_block(-1, y, 0, planks);
        run(&mut cache, 1);
        assert!(connected(&cache, [0, y, 0], Facing::West));
    }

    #[test]
    fn do_fire_tick_false_keeps_fire() {
        let mut cache = flat_cache("fire-rule");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.stone);
        cache.block_updates.rules.do_fire_tick = false;
        light(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        run(&mut cache, 200 * 5);
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:fire");
    }

    #[test]
    fn soul_fire_on_soul_sand() {
        let mut cache = flat_cache("soul-fire");
        let y = ground(&mut cache);
        cache.set_block(0, y - 1, 0, BLOCKS.get("minecraft:soul_sand"));
        light(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        run(&mut cache, 1);
        assert_eq!(state::name(block(&cache, [0, y, 0])), "minecraft:soul_fire");
    }

    #[test]
    fn flint_and_steel_primes_tnt() {
        let mut cache = flat_cache("tnt");
        let y = ground(&mut cache);
        cache.set_block(0, y, 0, BLOCKS.get("minecraft:tnt"));
        let ctx = crate::block::testing::use_item(
            &mut cache,
            "minecraft:flint_and_steel",
            [0, y, 0],
            Facing::Up,
            [0.5; 3],
            0.0,
        )
        .unwrap();
        assert!(matches!(ctx.item_change, ItemChange::Damage(1)));
        assert_eq!(block(&cache, [0, y, 0]), BLOCKS.air);
        let effects = cache.block_updates.take_effects();
        assert!(matches!(
            effects.entities.as_slice(),
            [EntityRequest::PrimedTnt { fuse: 80, .. }]
        ));
    }

    /// BDS 1.26.70.3, `liquides/lave-allume`.
    #[test]
    fn lava_lights_the_planks_beside_it() {
        let mut cache = flat_cache("lava-fire");
        let y = ground(&mut cache);
        let planks = BLOCKS.get("minecraft:oak_planks");
        for x in -1..=1 {
            for z in -1..=1 {
                let block = if x == 0 && z == 0 {
                    BLOCKS.get("minecraft:lava")
                } else {
                    planks
                };
                cache.set_block(x, y, z, block);
            }
        }
        for _ in 0..200 {
            lava_random_tick(&mut BlockWorld::new(&mut cache), [0, y, 0]);
        }
        let lit = (-2..=2)
            .any(|x| (-2..=2).any(|z| state::short_name(cache.get_block(x, y + 1, z)) == "fire"));
        assert!(lit);
    }

    /// A lake of 8 × 8 lava sources level with the ground, and the ticks of its chunk at speed 100.
    fn lava_lake(name: &str) -> (crate::world::chunk_cache::ChunkCache, i32) {
        let mut cache = flat_cache(name);
        let y = ground(&mut cache);
        for x in 4..12 {
            for z in 4..12 {
                cache.set_block(x, y - 1, z, BLOCKS.get("minecraft:lava"));
            }
        }
        cache.block_updates.rules.random_tick_speed = 100;
        cache.block_updates.rules.tick_radius = 0;
        (cache, y)
    }

    fn fires(cache: &crate::world::chunk_cache::ChunkCache, y: i32) -> Vec<[i32; 3]> {
        let mut found = Vec::new();
        for x in 0..16 {
            for z in 0..16 {
                for dy in -1..=6 {
                    if state::short_name(block(cache, [x, y + dy, z])) == "fire" {
                        found.push([x, y + dy, z]);
                    }
                }
            }
        }
        found
    }

    /// A lake of the terrain lights nothing by itself, and its fire stays against what burns.
    #[test]
    fn a_lava_lake_only_burns_what_touches_its_fire() {
        let (mut cache, y) = lava_lake("lava-lake");
        for _ in 0..200 {
            crate::block::updater::tick(&mut cache, &[(0, 0)]);
        }
        assert!(fires(&cache, y).is_empty(), "fire over bare ground");

        let planks: Vec<[i32; 3]> = (4..12).map(|x| [x, y, 3]).collect();
        for p in &planks {
            cache.set_block(p[0], p[1], p[2], BLOCKS.get("minecraft:oak_planks"));
        }
        let mut lit = false;
        for _ in 0..400 {
            crate::block::updater::tick(&mut cache, &[(0, 0)]);
            for fire in fires(&cache, y) {
                lit = true;
                let near = planks
                    .iter()
                    .any(|p| (0..3).map(|axis| (p[axis] - fire[axis]).abs()).sum::<i32>() <= 1);
                assert!(near, "fire away from the planks: {fire:?}");
            }
        }
        assert!(lit);
    }

    #[test]
    fn lava_lights_nothing_without_do_fire_tick() {
        let (mut cache, y) = lava_lake("lava-rule");
        cache.block_updates.rules.do_fire_tick = false;
        for x in 4..12 {
            cache.set_block(x, y, 3, BLOCKS.get("minecraft:oak_planks"));
        }
        for _ in 0..300 {
            crate::block::updater::tick(&mut cache, &[(0, 0)]);
        }
        assert!(fires(&cache, y).is_empty());
    }
}
