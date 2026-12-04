//! Métier à tisser : port de dragonfly `handleLoomCraft` (PMMP n'en a pas). Une bannière (pas celle des
//! illageois), un colorant et, pour certains motifs, le modèle de bannière correspondant ; le motif est ajouté en
//! dernière couche de la liste `Patterns` de la bannière (`Pattern` : identifiant court, `Color` : couleur
//! inversée, dragonfly `BannerPatternLayer::EncodeNBT`).

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::ItemStack;

use super::{short_name, Craft};
use crate::item_extra_data::{edit_nbt, nbt_of};

pub const SLOT_BANNER: usize = 0;
pub const SLOT_DYE: usize = 1;
pub const SLOT_PATTERN: usize = 2;

/// Couleurs dans l'ordre de dragonfly `item.Colours` (blanc 0 à noir 15) ; la NBT des bannières garde l'inverse.
const COLOURS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Motifs connus (dragonfly `banner_pattern_type_register.go`).
const PATTERNS: [&str; 42] = [
    "bo", "bri", "mc", "cre", "cr", "cbo", "lud", "rd", "ld", "rud", "flo", "gra", "gru", "hh",
    "hhb", "vh", "vhr", "moj", "mr", "sku", "ss", "bl", "br", "tl", "tr", "sc", "bs", "cs", "dls",
    "drs", "ls", "ms", "rs", "ts", "bt", "tt", "bts", "tts", "glb", "pig", "flw", "gus",
];

/// Modèle de bannière exigé par un motif (dragonfly `bannerPatternType::Item`).
pub fn required_pattern_item(pattern: &str) -> Option<&'static str> {
    Some(match pattern {
        "bri" => "field_masoned_banner_pattern",
        "cre" => "creeper_banner_pattern",
        "cbo" => "bordure_indented_banner_pattern",
        "flo" => "flower_banner_pattern",
        "moj" => "mojang_banner_pattern",
        "sku" => "skull_banner_pattern",
        "glb" => "globe_banner_pattern",
        "pig" => "piglin_banner_pattern",
        "flw" => "flow_banner_pattern",
        "gus" => "guster_banner_pattern",
        _ => return None,
    })
}

/// Couleur d'un colorant, inversée comme dans la NBT de la bannière (noir 0, blanc 15).
fn dye_colour(item: &ItemStack) -> Option<i32> {
    let colour = short_name(item).strip_suffix("_dye")?;
    let index = COLOURS.iter().position(|c| *c == colour)?;
    Some(15 - index as i32)
}

fn is_illager_banner(item: &ItemStack) -> bool {
    nbt_of(item).is_some_and(|nbt| matches!(nbt.get("Type"), Some(NbtTag::Int(1))))
}

/// Ajoute une couche de motif à une bannière.
pub fn add_layer(banner: &mut ItemStack, pattern: &str, colour: i32) {
    edit_nbt(banner, |nbt| {
        let mut layers = match nbt.remove("Patterns") {
            Some(NbtTag::List(list)) => list,
            _ => Vec::new(),
        };
        let mut layer = NbtCompound::new();
        layer.insert("Pattern".into(), NbtTag::String(pattern.to_string()));
        layer.insert("Color".into(), NbtTag::Int(colour));
        layers.push(NbtTag::Compound(layer));
        nbt.insert("Patterns".into(), NbtTag::List(layers));
    });
}

pub fn craft(slots: &[ItemStack], pattern: &str, times: u8) -> Result<Craft, String> {
    let times = u16::from(times);
    if times < 1 {
        return Err("times crafted must be at least 1".into());
    }
    let banner = slots.get(SLOT_BANNER).cloned().unwrap_or(ItemStack::AIR);
    if banner.count < times {
        return Err("not enough banners".into());
    }
    if short_name(&banner) != "banner" || is_illager_banner(&banner) {
        return Err("input item is not a plain banner".into());
    }
    let dye = slots.get(SLOT_DYE).cloned().unwrap_or(ItemStack::AIR);
    if dye.count < times {
        return Err("not enough dye".into());
    }
    let colour = dye_colour(&dye).ok_or("dye item is not a dye")?;
    if !PATTERNS.contains(&pattern) {
        return Err(format!("unknown banner pattern {pattern:?}"));
    }
    if let Some(required) = required_pattern_item(pattern) {
        let item = slots.get(SLOT_PATTERN).cloned().unwrap_or(ItemStack::AIR);
        if short_name(&item) != required {
            return Err(format!("pattern {pattern} needs {required}"));
        }
    }
    let mut output = banner;
    output.count = times;
    add_layer(&mut output, pattern, colour);
    Ok(Craft {
        output,
        consume: vec![(SLOT_BANNER, times), (SLOT_DYE, times)],
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::station::stack;

    #[test]
    fn adds_a_layer_with_inverted_colour() {
        let banner = stack("minecraft:banner", 2).unwrap();
        let dye = stack("minecraft:red_dye", 3).unwrap();
        let craft = craft(&[banner.clone(), dye.clone(), ItemStack::AIR], "cr", 2).unwrap();
        assert_eq!(craft.output.count, 2);
        assert_eq!(craft.consume, vec![(0, 2), (1, 2)]);
        let nbt = nbt_of(&craft.output).unwrap();
        let Some(NbtTag::List(layers)) = nbt.get("Patterns") else {
            panic!("pas de motifs");
        };
        let NbtTag::Compound(layer) = &layers[0] else {
            panic!()
        };
        assert_eq!(layer.get("Color"), Some(&NbtTag::Int(1)));
        // Le motif de la tête de creeper demande son modèle.
        assert!(super::craft(&[banner, dye, ItemStack::AIR], "cre", 1).is_err());
    }
}
