//! Connexions entre blocs voisins, calculées par le serveur depuis 1.26.50 (clôtures, murs, vitres et barreaux)
//! et 1.26.60 (plante de chorus ; le feu est dans `fire.rs`) : état choisi à la pose, puis recalculé à chaque mise
//! à jour d'un voisin.
//!
//! PMMP ne connaît pas ces propriétés (le client les calculait). Références : dragonfly (`model/fence.go`,
//! `model/thin.go`, `wall.go`), Allay (`BlockWallBaseComponentImpl`), états relevés sur BDS 1.26.66.1 par
//! `bds-capture connections` (`scripts/dev/check_connections.py`).

use crate::block::behavior::{Behavior, PlaceContext, Transaction};
use crate::block::facing::Facing;
use crate::block::physics;
use crate::block::state;
use crate::block::world::BlockWorld;

/// Propriété de connexion d'une face (`minecraft:connection_north`…).
pub fn connection_key(face: Facing) -> &'static str {
    match face {
        Facing::North => "minecraft:connection_north",
        Facing::East => "minecraft:connection_east",
        Facing::South => "minecraft:connection_south",
        Facing::West => "minecraft:connection_west",
        Facing::Up => "minecraft:connection_up",
        Facing::Down => "minecraft:connection_down",
    }
}

/// Écrit les booléens de connexion des faces données, les autres faces gardant leur valeur.
fn with_connections(mut id: u32, faces: &[Facing], connects: impl Fn(Facing) -> bool) -> u32 {
    for &face in faces {
        id = state::with_bool(id, connection_key(face), connects(face)).unwrap_or(id);
    }
    id
}

/// Remplace l'état si le calcul a changé quelque chose. Les connexions ne changent que l'apparence du bloc :
/// ses voisins ne sont pas prévenus (dragonfly `DisableBlockUpdates`).
fn update(w: &mut BlockWorld, pos: [i32; 3], old: u32, new: u32) {
    if new != old {
        w.set_without_update(pos, new);
    }
}

/// Clôture (bois ou briques du Nether).
pub fn is_fence(id: u32) -> bool {
    let short = state::short_name(id);
    short.ends_with("_fence") && state::has(id, "minecraft:connection_north")
}

/// Portillon.
pub fn is_fence_gate(id: u32) -> bool {
    state::has(id, "in_wall_bit")
}

/// Mur (`wall_post_bit`).
pub fn is_wall(id: u32) -> bool {
    state::has(id, "wall_post_bit")
}

/// Bloc fin : vitres et barreaux (dragonfly `model.Thin`).
pub fn is_thin(id: u32) -> bool {
    let short = state::short_name(id);
    (short.ends_with("glass_pane") || short.ends_with("_bars"))
        && state::has(id, "minecraft:connection_north")
}

/// Portillon voisin du côté `face`, tourné en travers de la liaison (sa direction est perpendiculaire à `face`) :
/// relevé sur BDS 1.26.66.1 pour les clôtures et les murs.
fn gate_across(other: u32, face: Facing) -> bool {
    is_fence_gate(other)
        && state::get_str(other, "minecraft:cardinal_direction")
            .and_then(Facing::from_cardinal_name)
            .is_some_and(|f| f.axis() != face.axis())
}

/// Face pleine du voisin tournée vers ce bloc (dragonfly `FaceSolid`).
fn neighbour_face_full(w: &BlockWorld, pos: [i32; 3], face: Facing) -> bool {
    physics::support(w.get(face.side(pos)), face.opposite()).is_full()
}

// -------------------------------------------------------------------------------------------- Clôtures

/// Clôture : se relie aux clôtures de la même famille (bois entre elles, briques du Nether entre elles), aux
/// portillons tournés en travers et aux faces pleines ; ni aux murs ni aux vitres (relevé sur BDS 1.26.66.1).
pub struct Fence;

impl Fence {
    fn connects(w: &BlockWorld, pos: [i32; 3], id: u32, face: Facing) -> bool {
        let other = w.get(face.side(pos));
        if is_fence(other) {
            let nether = |i| state::short_name(i) == "nether_brick_fence";
            return nether(other) == nether(id);
        }
        gate_across(other, face) || (!is_fence_gate(other) && neighbour_face_full(w, pos, face))
    }

    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
        with_connections(id, &Facing::HORIZONTAL, |face| {
            Self::connects(w, pos, id, face)
        })
    }
}

impl Behavior for Fence {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        tx.add(
            ctx.replace_pos,
            Self::compute(w, ctx.replace_pos, ctx.block),
        );
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        update(w, pos, id, new);
    }
}

// -------------------------------------------------------------------------------------------- Vitres et barreaux

/// Vitre ou barreaux : se relie aux blocs fins (toutes couleurs, vitres et barreaux mêlés), aux murs et aux faces
/// pleines, pas aux clôtures (dragonfly `model.Thin::Connects`, confirmé sur BDS 1.26.66.1).
pub struct Thin;

impl Thin {
    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
        with_connections(id, &Facing::HORIZONTAL, |face| {
            let other = w.get(face.side(pos));
            is_thin(other) || is_wall(other) || neighbour_face_full(w, pos, face)
        })
    }
}

impl Behavior for Thin {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        tx.add(
            ctx.replace_pos,
            Self::compute(w, ctx.replace_pos, ctx.block),
        );
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        update(w, pos, id, new);
    }
}

// -------------------------------------------------------------------------------------------- Murs

fn wall_key(face: Facing) -> &'static str {
    match face {
        Facing::North => "wall_connection_type_north",
        Facing::East => "wall_connection_type_east",
        Facing::South => "wall_connection_type_south",
        _ => "wall_connection_type_west",
    }
}

/// Mur : bras `short` ou `tall` vers les murs, blocs fins, portillons en travers et faces pleines, pas vers les
/// clôtures ; poteau (`wall_post_bit`) d'après Allay `BlockWallBaseComponentImpl`. Bras hauts sous un bloc plein ou
/// sous un mur qui a le même bras, poteau imposé par une torche posée dessus : relevés sur BDS 1.26.66.1.
pub struct Wall;

impl Wall {
    fn connects(w: &BlockWorld, pos: [i32; 3], face: Facing) -> bool {
        let other = w.get(face.side(pos));
        if is_fence_gate(other) {
            return gate_across(other, face);
        }
        is_wall(other) || is_thin(other) || neighbour_face_full(w, pos, face)
    }

    /// Bras haut : le bloc du dessus descend jusqu'au bas de la case au-dessus du bras (Allay `connect`). Un mur
    /// au-dessus donne un bras haut s'il a un bras du même côté.
    // shortcut: forme du bloc du dessus réduite à sa face basse (pleine ou non), à revoir quand mc-rs aura les boîtes de collision de BDS (escalier renversé, trappe)
    fn tall(above: u32, face: Facing) -> bool {
        if is_wall(above) {
            return state::get_str(above, wall_key(face)).is_some_and(|v| v != "none");
        }
        physics::support(above, Facing::Down).is_full()
    }

    /// Le bloc du dessus impose un poteau (Allay `shouldHavePost`) : bannière debout, fil de déclenchement,
    /// panneau debout, torche posée dessus, mur à poteau.
    fn post_forced_by(above: u32) -> bool {
        let short = state::short_name(above);
        if is_wall(above) {
            return state::get_bool(above, "wall_post_bit") == Some(true);
        }
        if state::has(above, "torch_facing_direction") {
            return state::get_str(above, "torch_facing_direction") == Some("top");
        }
        short == "standing_banner" || short == "trip_wire" || short.ends_with("standing_sign")
    }

    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
        let above = w.get(Facing::Up.side(pos));
        let mut new = id;
        let mut arms: Vec<(Facing, &'static str)> = Vec::new();
        for face in Facing::HORIZONTAL {
            let value = if !Self::connects(w, pos, face) {
                "none"
            } else if Self::tall(above, face) {
                "tall"
            } else {
                "short"
            };
            if value != "none" {
                arms.push((face, value));
            }
            new = state::with_str(new, wall_key(face), value).unwrap_or(new);
        }
        // Sans poteau : exactement deux bras opposés de même hauteur.
        let post = Self::post_forced_by(above)
            || !(arms.len() == 2 && arms[0].1 == arms[1].1 && arms[0].0.opposite() == arms[1].0);
        state::with_bool(new, "wall_post_bit", post).unwrap_or(new)
    }
}

impl Behavior for Wall {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        tx.add(
            ctx.replace_pos,
            Self::compute(w, ctx.replace_pos, ctx.block),
        );
        true
    }

    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        // Le poteau change la forme du haut du mur : un mur posé dessus doit le revoir.
        if new != id {
            w.set(pos, new);
        }
    }
}

// -------------------------------------------------------------------------------------------- Plante de chorus

fn is_chorus(id: u32) -> bool {
    matches!(state::short_name(id), "chorus_plant" | "chorus_flower")
}

fn is_end_stone(id: u32) -> bool {
    state::short_name(id) == "end_stone"
}

/// Plante de chorus : connexions vers les plantes et fleurs de chorus voisines et vers la pierre de l'End en
/// dessous ; casse un tick après avoir perdu son appui, comme relevé sur BDS (règle `canSurvive` du jeu).
pub struct ChorusPlant;

impl ChorusPlant {
    fn compute(w: &BlockWorld, pos: [i32; 3], id: u32) -> u32 {
        with_connections(id, &Facing::ALL, |face| {
            let other = w.get(face.side(pos));
            is_chorus(other) || (face == Facing::Down && is_end_stone(other))
        })
    }

    /// Appui : plante ou pierre de l'End dessous, ou plante voisine elle-même appuyée, sauf si la plante est
    /// prise entre deux blocs au-dessus et au-dessous (elle ne peut alors pas partir de côté).
    fn can_survive(w: &BlockWorld, pos: [i32; 3]) -> bool {
        let below = w.get(Facing::Down.side(pos));
        let air = crate::world::block_registry::BLOCKS.air;
        let boxed = w.get(Facing::Up.side(pos)) != air && below != air;
        for face in Facing::HORIZONTAL {
            let side = face.side(pos);
            if state::short_name(w.get(side)) == "chorus_plant" {
                if boxed {
                    return false;
                }
                let under = w.get(Facing::Down.side(side));
                if state::short_name(under) == "chorus_plant" || is_end_stone(under) {
                    return true;
                }
            }
        }
        state::short_name(below) == "chorus_plant" || is_end_stone(below)
    }
}

impl Behavior for ChorusPlant {
    fn place(&self, w: &BlockWorld, ctx: &PlaceContext, tx: &mut Transaction) -> bool {
        if !Self::can_survive(w, ctx.replace_pos) {
            return false;
        }
        tx.add(
            ctx.replace_pos,
            Self::compute(w, ctx.replace_pos, ctx.block),
        );
        true
    }

    /// Connexions mises à jour d'abord, même quand la plante va casser (BDS envoie la connexion vers la nouvelle
    /// fleur, puis l'air au tick suivant).
    fn on_nearby_block_change(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        let new = Self::compute(w, pos, id);
        update(w, pos, id, new);
        if !Self::can_survive(w, pos) {
            w.schedule(pos, 1);
        }
    }

    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        if !Self::can_survive(w, pos) {
            w.break_naturally(pos);
        }
    }
}

/// Cas relevés sur BDS 1.26.66.1 par `bds-capture connections`, rejoués sur un monde plat.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::block::testing::{block, flat_cache, ground, run, use_item};
    use crate::world::block_registry::BLOCKS;
    use crate::world::chunk_cache::ChunkCache;

    /// Pose au clic sur le dessus du bloc sous `pos`, joueur tourné vers l'est.
    fn place(cache: &mut ChunkCache, item: &str, pos: [i32; 3]) {
        let below = [pos[0], pos[1] - 1, pos[2]];
        use_item(cache, item, below, Facing::Up, [0.5, 1.0, 0.5], -90.0);
        run(cache, 1);
    }

    /// Bloc écrit comme par /setblock, voisins prévenus au tick suivant.
    fn put(cache: &mut ChunkCache, name: &str, pos: [i32; 3]) {
        cache.set_block(pos[0], pos[1], pos[2], BLOCKS.get(name));
        run(cache, 1);
    }

    fn connected(cache: &ChunkCache, pos: [i32; 3], face: Facing) -> bool {
        state::get_bool(block(cache, pos), connection_key(face)).unwrap()
    }

    fn arm(cache: &ChunkCache, pos: [i32; 3], face: Facing) -> String {
        state::get_str(block(cache, pos), wall_key(face))
            .unwrap()
            .to_string()
    }

    fn post(cache: &ChunkCache, pos: [i32; 3]) -> bool {
        state::get_bool(block(cache, pos), "wall_post_bit").unwrap()
    }

    #[test]
    fn fences_wood_nether_gates_and_full_faces() {
        let mut cache = flat_cache("fences");
        let y = ground(&mut cache);
        place(&mut cache, "minecraft:cobblestone_wall", [0, y, 0]);
        place(&mut cache, "minecraft:oak_fence", [1, y, 0]);
        place(&mut cache, "minecraft:spruce_fence", [2, y, 0]);
        place(&mut cache, "minecraft:nether_brick_fence", [3, y, 0]);
        // Clôture posée à côté d'un mur : ni l'une ni l'autre ne se relie.
        assert!(!connected(&cache, [1, y, 0], Facing::West));
        assert_eq!(arm(&cache, [0, y, 0], Facing::East), "none");
        assert!(connected(&cache, [1, y, 0], Facing::East));
        assert!(connected(&cache, [2, y, 0], Facing::West));
        assert!(!connected(&cache, [2, y, 0], Facing::East));
        assert!(!connected(&cache, [3, y, 0], Facing::West));

        put(&mut cache, "minecraft:stone", [4, y, 0]);
        assert!(connected(&cache, [3, y, 0], Facing::East));
        put(&mut cache, "minecraft:air", [4, y, 0]);
        assert!(!connected(&cache, [3, y, 0], Facing::East));

        put(&mut cache, "minecraft:glass", [1, y, 1]);
        assert!(connected(&cache, [1, y, 0], Facing::South));
        put(&mut cache, "minecraft:oak_slab", [1, y, -1]);
        assert!(!connected(&cache, [1, y, 0], Facing::North));

        // Portillon tourné vers l'est au sud : relié ; tourné vers le nord au nord : non.
        let gate = BLOCKS.get("minecraft:fence_gate");
        let east = state::with_str(gate, "minecraft:cardinal_direction", "east").unwrap();
        let north = state::with_str(gate, "minecraft:cardinal_direction", "north").unwrap();
        cache.set_block(2, y, 1, east);
        cache.set_block(3, y, -1, north);
        run(&mut cache, 1);
        assert!(connected(&cache, [2, y, 0], Facing::South));
        assert!(!connected(&cache, [3, y, 0], Facing::North));
    }

    #[test]
    fn walls_tall_arms_and_posts() {
        let mut cache = flat_cache("walls");
        let y = ground(&mut cache);
        for x in 0..3 {
            place(&mut cache, "minecraft:cobblestone_wall", [x, y, 0]);
        }
        assert_eq!(arm(&cache, [1, y, 0], Facing::West), "short");
        assert_eq!(arm(&cache, [1, y, 0], Facing::East), "short");
        assert!(!post(&cache, [1, y, 0]));
        assert!(post(&cache, [0, y, 0]));

        // Pierre au-dessus du mur du milieu, torche sur le troisième, mur sur le premier.
        put(&mut cache, "minecraft:stone", [1, y + 1, 0]);
        assert_eq!(arm(&cache, [1, y, 0], Facing::East), "tall");
        assert!(!post(&cache, [1, y, 0]));
        let torch = BLOCKS.get("minecraft:torch");
        let top = state::with_str(torch, "torch_facing_direction", "top").unwrap();
        cache.set_block(2, y + 1, 0, top);
        put(&mut cache, "minecraft:cobblestone_wall", [0, y + 1, 0]);
        run(&mut cache, 2);
        // Le mur du dessus se relie à la pierre, celui du dessous passe en bras haut.
        assert_eq!(arm(&cache, [0, y + 1, 0], Facing::East), "short");
        assert_eq!(arm(&cache, [0, y, 0], Facing::East), "tall");

        // Vitre au bout : relié, poteau maintenu par la torche malgré deux bras opposés.
        place(&mut cache, "minecraft:glass_pane", [3, y, 0]);
        assert!(connected(&cache, [3, y, 0], Facing::West));
        assert_eq!(arm(&cache, [2, y, 0], Facing::East), "short");
        assert!(post(&cache, [2, y, 0]));

        // Portillon tourné vers l'est au nord du mur du milieu : bras haut (pierre au-dessus), poteau.
        let gate = BLOCKS.get("minecraft:fence_gate");
        let east = state::with_str(gate, "minecraft:cardinal_direction", "east").unwrap();
        cache.set_block(1, y, -1, east);
        run(&mut cache, 1);
        assert_eq!(arm(&cache, [1, y, 0], Facing::North), "tall");
        assert!(post(&cache, [1, y, 0]));

        // Pierre retirée : les bras redescendent, y compris sous le mur du dessus qui perd son bras.
        put(&mut cache, "minecraft:air", [1, y + 1, 0]);
        run(&mut cache, 2);
        assert_eq!(arm(&cache, [1, y, 0], Facing::North), "short");
        assert_eq!(arm(&cache, [0, y + 1, 0], Facing::East), "none");
        assert_eq!(arm(&cache, [0, y, 0], Facing::East), "short");
    }

    #[test]
    fn panes_and_bars() {
        let mut cache = flat_cache("panes");
        let y = ground(&mut cache);
        place(&mut cache, "minecraft:glass_pane", [0, y, 0]);
        place(&mut cache, "minecraft:glass_pane", [1, y, 0]);
        place(&mut cache, "minecraft:iron_bars", [2, y, 0]);
        put(&mut cache, "minecraft:stone", [3, y, 0]);
        put(&mut cache, "minecraft:oak_fence", [1, y, 1]);
        put(&mut cache, "minecraft:red_stained_glass_pane", [0, y, 1]);
        put(&mut cache, "minecraft:cobblestone_wall", [2, y, 1]);
        assert!(connected(&cache, [1, y, 0], Facing::East));
        assert!(connected(&cache, [2, y, 0], Facing::West));
        assert!(connected(&cache, [2, y, 0], Facing::East));
        assert!(connected(&cache, [0, y, 0], Facing::South));
        assert!(!connected(&cache, [1, y, 0], Facing::South));
        assert!(connected(&cache, [2, y, 0], Facing::South));
        assert!(!connected(&cache, [1, y, 1], Facing::North));
        assert_eq!(arm(&cache, [2, y, 1], Facing::North), "short");
        assert_eq!(arm(&cache, [2, y, 1], Facing::West), "none");
    }

    #[test]
    fn chorus_plant_connects_and_breaks_when_boxed() {
        let mut cache = flat_cache("chorus");
        let y = ground(&mut cache);
        put(&mut cache, "minecraft:end_stone", [0, y, 0]);
        put(&mut cache, "minecraft:chorus_plant", [0, y + 1, 0]);
        put(&mut cache, "minecraft:chorus_plant", [0, y + 2, 0]);
        put(&mut cache, "minecraft:chorus_plant", [1, y + 2, 0]);
        assert!(connected(&cache, [0, y + 1, 0], Facing::Down));
        assert!(connected(&cache, [0, y + 1, 0], Facing::Up));
        assert!(connected(&cache, [0, y + 2, 0], Facing::East));
        assert!(connected(&cache, [1, y + 2, 0], Facing::West));

        // Fleur au-dessus d'une plante qui a une branche : la plante casse, puis sa branche.
        put(&mut cache, "minecraft:chorus_flower", [0, y + 3, 0]);
        run(&mut cache, 6);
        assert_eq!(block(&cache, [0, y + 2, 0]), BLOCKS.air);
        assert_eq!(block(&cache, [1, y + 2, 0]), BLOCKS.air);
        assert!(!connected(&cache, [0, y + 1, 0], Facing::Up));
    }
}
