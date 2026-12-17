//! Blocs à appui posés par commande et mis à jour par leurs voisins, relevés sur BDS 1.26.70.3 (suite de banc
//! `appui`, `scripts/dev/bds_capture/harnesses/67-appui.json`, et `dev-docs/36-CASSAGE-DE-BLOCS.md` § 1 quater).
//!
//! BDS ne met pas à jour un bloc que `/setblock` ou `/fill` vient de poser : seuls ses voisins sont prévenus. Une
//! échelle, une fleur ou un bambou posés en l'air restent donc en place jusqu'au premier changement d'un voisin.
//! Quelques blocs vérifient leur appui à la pose même (bouton, torche, rail, bannière, cadre, plantes doubles) :
//! pour eux mc-rs garde la mise à jour du bloc posé, qui le fait tomber. Les plantes aquatiques posées hors de
//! l'eau tombent aussi, et laissent une source d'eau.
//!
//! Les noms relevés sont étendus aux autres essences, couleurs ou tailles du même bloc (tapis, pousses, fleurs,
//! bougies, plaques de pression, portes, coraux), que la suite ne pose pas une à une.

use super::facing::Facing;
use super::state;
use super::world::BlockWorld;
use crate::world::block_registry::BLOCKS;

/// Ce que devient un bloc posé par commande, avant tout changement de ses voisins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandPlacement {
    /// Il reste, même sans appui.
    Stays,
    /// Hors de l'eau, il tombe et laisse une source d'eau (cornichon de mer, varech, herbe marine, éventails de
    /// corail).
    LeavesWater,
    /// Il reste, et BDS le renvoie au tick suivant, inchangé (fil de déclenchement). Les blocs à tuile renvoyés
    /// (feu de camp, chaudron) passent par `block::command_tiles`.
    // shortcut: renvoi du fil relevé sans cause connue (calcul d'état ?), seulement à la pose par commande ; à
    // relever à la pose par le joueur.
    Resent,
}

/// Son de pose joué par BDS 1.26.70.3 au `/setblock` d'une tête, d'un crâne, d'un éventail de corail (vivant ou
/// mort, au sol ou mural) ou d'une plante de corail morte, seuls blocs à le faire dans `blocs-masse`. Pas mesuré au
/// `/fill`.
pub fn command_place_sound(w: &mut BlockWorld, pos: [i32; 3]) {
    let id = w.get(pos);
    let short = super::state::short_name(id);
    if places_with_sound(short) || super::families::oriented::is_mob_head(short) {
        w.block_sound(mc_rs_proto::packets::world::LevelSoundEvent::PLACE, pos, id);
    }
}

/// Éventail de corail ou plante de corail morte : son de pose au `/setblock`, état posé dans le son de pose du
/// joueur.
pub fn places_with_sound(short: &str) -> bool {
    short.ends_with("_coral_fan")
        || short.ends_with("_coral_wall_fan")
        || (short.starts_with("dead_") && short.ends_with("_coral"))
}

/// Comportement à la pose par commande ; `None` : la mise à jour du bloc posé reste celle de PMMP (le bloc
/// vérifie son appui comme après le changement d'un voisin).
pub fn command_placement(short: &str) -> Option<CommandPlacement> {
    if short == "trip_wire" {
        return Some(CommandPlacement::Resent);
    }
    // Feux de camp et chaudron : renvoyés au tick suivant avec leur tuile (`block::command_tiles`).
    if matches!(short, "campfire" | "soul_campfire" | "cauldron") {
        return Some(CommandPlacement::Stays);
    }
    if stays_on_command(short) {
        return Some(CommandPlacement::Stays);
    }
    let water_plant = matches!(short, "sea_pickle" | "kelp" | "seagrass")
        || (!short.starts_with("dead_")
            && (short.ends_with("_coral_fan") || short.ends_with("_coral_wall_fan")));
    water_plant.then_some(CommandPlacement::LeavesWater)
}

fn stays_on_command(short: &str) -> bool {
    matches!(
        short,
        "ladder"
            | "bamboo"
            | "bamboo_sapling"
            | "cocoa"
            | "pointed_dripstone"
            | "chorus_plant"
            | "chorus_flower"
            | "lever"
            | "vine"
            | "soul_torch"
            | "short_grass"
            | "fern"
            | "sweet_berry_bush"
            | "wheat"
            | "carrots"
            | "potatoes"
            | "beetroot"
            | "mangrove_propagule"
            | "brown_mushroom"
            | "red_mushroom"
            | "nether_wart"
            | "crimson_fungus"
            | "warped_fungus"
            | "crimson_roots"
            | "warped_roots"
            | "reeds"
            | "cactus"
            | "cactus_flower"
            | "snow_layer"
            | "redstone_wire"
            | "unpowered_repeater"
            | "powered_repeater"
            | "unpowered_comparator"
            | "powered_comparator"
            | "lantern"
            | "soul_lantern"
            | "bell"
            | "small_amethyst_bud"
            | "medium_amethyst_bud"
            | "large_amethyst_bud"
            | "amethyst_cluster"
            | "waterlily"
            | "big_dripleaf"
            | "small_dripleaf_block"
            | "spore_blossom"
            | "hanging_roots"
            | "cave_vines"
            | "cave_vines_body_with_berries"
            | "cave_vines_head_with_berries"
            | "weeping_vines"
            | "twisting_vines"
            | "flower_pot"
            | "cake"
            | "azalea"
            | "flowering_azalea"
            | "deadbush"
            | "pink_petals"
            | "leaf_litter"
            | "wildflowers"
            | "firefly_bush"
            | "glow_lichen"
            | "sculk_vein"
            | "resin_clump"
            | "tube_coral"
            | "brain_coral"
            | "bubble_coral"
            | "fire_coral"
            | "horn_coral"
            // Relevés par la suite `blocs-tuiles` : un seul UpdateBlock chez BDS, l'état posé.
            | "border_block"
            | "lit_furnace"
            | "lit_blast_furnace"
            | "lit_smoker"
            | "melon_stem"
            | "pumpkin_stem"
            | "daylight_detector_inverted"
            | "azalea_leaves_flowered"
    ) || is_flower(short)
        || short.ends_with("_leaves")
        || short.ends_with("_sapling")
        || short.ends_with("_carpet")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_door")
        || short.ends_with("candle")
        // Panneau mural posé dans le vide : BDS le garde (`blocs-tuiles`).
        || short.ends_with("wall_sign")
}

/// Fleurs simples (PMMP `Flower`) : posées par le joueur, seulement sur de la terre ou de la boue
/// (`Flower::canBeSupportedAt` ; pissenlit refusé sur la pierre par BDS, `appui/joueur-sol-pissenlit`).
pub fn is_flower(short: &str) -> bool {
    matches!(
        short,
        "dandelion"
            | "poppy"
            | "allium"
            | "azure_bluet"
            | "blue_orchid"
            | "cornflower"
            | "lily_of_the_valley"
            | "orange_tulip"
            | "oxeye_daisy"
            | "pink_tulip"
            | "red_tulip"
            | "white_tulip"
            | "torchflower"
    )
}

/// Blocs des étiquettes `dirt` et `mud` de PMMP, sur lesquels une fleur se pose.
// shortcut: étiquettes de PMMP, non relevées sur BDS bloc par bloc (mousse, terre racinée), à mesurer si une fleur
// doit tenir sur un autre sol.
pub fn is_flower_soil(short: &str) -> bool {
    matches!(
        short,
        "dirt"
            | "coarse_dirt"
            | "dirt_with_roots"
            | "farmland"
            | "grass_block"
            | "mycelium"
            | "podzol"
            | "mud"
            | "muddy_mangrove_roots"
    )
}

/// Face de l'appui des blocs qui ne vérifient leur appui que lorsque ce voisin-là change (levier, torche des
/// âmes, améthyste, grande foliole, stalagmite) : un changement sur une autre face les laisse en place.
pub fn support_side_only(id: u32) -> Option<Facing> {
    match state::short_name(id) {
        "lever" => Some(match state::get_str(id, "lever_direction")? {
            "down_east_west" | "down_north_south" => Facing::Up,
            "up_east_west" | "up_north_south" => Facing::Down,
            "east" => Facing::West,
            "west" => Facing::East,
            "south" => Facing::North,
            "north" => Facing::South,
            _ => return None,
        }),
        "soul_torch" => Some(match state::get_str(id, "torch_facing_direction")? {
            "east" => Facing::West,
            "west" => Facing::East,
            "north" => Facing::South,
            "south" => Facing::North,
            _ => Facing::Down,
        }),
        "small_amethyst_bud"
        | "medium_amethyst_bud"
        | "large_amethyst_bud"
        | "amethyst_cluster" => Some(match state::get_str(id, "minecraft:block_face")? {
            "up" => Facing::Down,
            "down" => Facing::Up,
            "north" => Facing::South,
            "south" => Facing::North,
            "west" => Facing::East,
            "east" => Facing::West,
            _ => return None,
        }),
        "big_dripleaf" => Some(Facing::Down),
        "pointed_dripstone" if state::get_bool(id, "hanging") == Some(false) => Some(Facing::Down),
        _ => None,
    }
}

/// État que BDS pose réellement pour un état demandé par commande : une échelle tournée vers le bas ou le haut
/// regarde le sud, une liane ou un bloc à faces multiples sans face les prend toutes (`appui/echelle-0`,
/// `liane-0`, `lichen-0`, `veine-de-sculk-0`).
pub fn command_state(id: u32) -> u32 {
    match state::short_name(id) {
        "ladder" if matches!(state::get_int(id, "facing_direction"), Some(0 | 1)) => {
            state::with_int(id, "facing_direction", 3).unwrap_or(id)
        }
        "vine" if state::get_int(id, "vine_direction_bits") == Some(0) => {
            state::with_int(id, "vine_direction_bits", 15).unwrap_or(id)
        }
        "glow_lichen" | "sculk_vein" | "resin_clump"
            if state::get_int(id, "multi_face_direction_bits") == Some(0) =>
        {
            state::with_int(id, "multi_face_direction_bits", 63).unwrap_or(id)
        }
        _ => id,
    }
}

/// Bloc dont BDS 1.26.70.3 envoie l'état deux fois dans le même UpdateSubChunkBlocks après un `/setblock` : la
/// mousse pâle suspendue, recalculée à la pose (`blocs-masse/plantes-1`).
pub fn command_sent_twice(short: &str) -> bool {
    short == "pale_hanging_moss"
}

/// Moitié haute que `/setblock` pose avec la moitié basse d'une porte ou d'une plante double (BDS 1.26.70.3,
/// `appui/porte`, `hautes-herbes`, `tournesol` : les deux moitiés arrivent ensemble).
pub fn command_upper_half(pos: [i32; 3], id: u32) -> Option<([i32; 3], u32)> {
    let short = state::short_name(id);
    let double = short.ends_with("_door")
        || matches!(
            short,
            "tall_grass" | "large_fern" | "sunflower" | "lilac" | "rose_bush" | "peony"
        );
    if !double || state::get_bool(id, "upper_block_bit") != Some(false) {
        return None;
    }
    let upper = state::with_bool(id, "upper_block_bit", true)?;
    Some(([pos[0], pos[1] + 1, pos[2]], upper))
}

/// Autre moitié d'une porte ou d'une plante double, posées ensemble par `/setblock` (`command_upper_half`).
pub fn command_pair_partner(pos: [i32; 3], id: u32) -> Option<[i32; 3]> {
    let short = state::short_name(id);
    if !short.ends_with("_door") {
        return double_plant_partner(pos, id);
    }
    let dy = if state::get_bool(id, "upper_block_bit")? {
        -1
    } else {
        1
    };
    Some([pos[0], pos[1] + dy, pos[2]])
}

/// Autre moitié d'une plante double (hautes herbes, grande fougère, tournesol, lilas, rosier, pivoine).
pub fn double_plant_partner(pos: [i32; 3], id: u32) -> Option<[i32; 3]> {
    if !matches!(
        state::short_name(id),
        "tall_grass" | "large_fern" | "sunflower" | "lilac" | "rose_bush" | "peony"
    ) {
        return None;
    }
    let dy = if state::get_bool(id, "upper_block_bit")? {
        -1
    } else {
        1
    };
    Some([pos[0], pos[1] + dy, pos[2]])
}

/// Fil de déclenchement posé par commande : suspendu si le bloc du dessous n'a pas de face pleine en haut (BDS
/// 1.26.70.3 le pose suspendu en l'air, même demandé non suspendu : `appui/fil-de-declenchement`,
/// `fil-suspendu-0`).
// shortcut: seul le cas en l'air est relevé ; le fil posé sur un bloc plein est supposé non suspendu, à mesurer.
pub fn command_trip_wire(id: u32, below: u32) -> u32 {
    if state::short_name(id) != "trip_wire" {
        return id;
    }
    let suspended = !super::physics::support(below, Facing::Up).is_full();
    state::with_bool(id, "suspended_bit", suspended).unwrap_or(id)
}

/// Plante aquatique posée hors de l'eau : elle tombe (particule, puis objets au tick suivant) et laisse une source
/// d'eau, qui coule aussitôt (`appui/cornichon-de-mer`, `algue`, `herbe-marine`, `eventail-*`).
///
/// Un éventail de corail au sol qui a un appui (PMMP `FloorCoralFan::canBeSupportedAt`) reste, gorgé d'une source
/// d'eau en seconde couche, qui coule ensuite (`blocs-masse/coraux-*`).
// shortcut: appui relevé pour l'éventail au sol seulement ; varech, herbe marine, cornichon de mer et éventail
// mural posés sur un appui restent à mesurer.
pub fn leave_water(w: &mut BlockWorld, pos: [i32; 3]) {
    if w.get_liquid(pos) != BLOCKS.air {
        return;
    }
    let id = w.get(pos);
    let below = w.get([pos[0], pos[1] - 1, pos[2]]);
    if super::state::has(id, "coral_fan_direction")
        && super::physics::support(below, super::facing::Facing::Up).has_center_support()
    {
        w.set_liquid(pos, BLOCKS.water);
        return;
    }
    w.pop_to_water(pos);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_state_lookup::resolve;

    #[test]
    fn command_states_follow_bds() {
        let ladder = |f: i32| resolve(&format!("ladder[facing_direction={f}]")).unwrap();
        assert_eq!(command_state(ladder(0)), ladder(3));
        assert_eq!(command_state(ladder(1)), ladder(3));
        assert_eq!(command_state(ladder(5)), ladder(5));
        let vine = |b: i32| resolve(&format!("vine[vine_direction_bits={b}]")).unwrap();
        assert_eq!(command_state(vine(0)), vine(15));
        assert_eq!(command_state(vine(1)), vine(1));
        let lichen =
            |b: i32| resolve(&format!("glow_lichen[multi_face_direction_bits={b}]")).unwrap();
        assert_eq!(command_state(lichen(0)), lichen(63));
    }

    #[test]
    fn placement_kinds() {
        assert_eq!(command_placement("ladder"), Some(CommandPlacement::Stays));
        assert_eq!(
            command_placement("white_carpet"),
            Some(CommandPlacement::Stays)
        );
        assert_eq!(
            command_placement("dandelion"),
            Some(CommandPlacement::Stays)
        );
        assert_eq!(
            command_placement("kelp"),
            Some(CommandPlacement::LeavesWater)
        );
        assert_eq!(
            command_placement("tube_coral_wall_fan"),
            Some(CommandPlacement::LeavesWater)
        );
        assert_eq!(command_placement("dead_tube_coral_fan"), None);
        // Bouton, torche : vérifient leur appui à la pose.
        assert_eq!(command_placement("stone_button"), None);
        assert_eq!(command_placement("torch"), None);
    }

    #[test]
    fn support_sides() {
        let lever = resolve("lever[lever_direction=down_east_west,open_bit=false]").unwrap();
        assert_eq!(support_side_only(lever), Some(Facing::Up));
        let bud = resolve("small_amethyst_bud[minecraft:block_face=up]").unwrap();
        assert_eq!(support_side_only(bud), Some(Facing::Down));
        assert_eq!(support_side_only(BLOCKS.stone), None);
    }
}
