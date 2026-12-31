//! Tuile neuve d'un bloc posé par commande, telle que l'envoie BDS 1.26.70.3.
//!
//! Après un `/setblock`, BDS envoie un BlockActorData avec l'UpdateBlock pour une partie des blocs à tuile (coffre,
//! tonneau, crafteur, boîte de Shulker, pot de fleurs, cloche, tête, chaudron, générateur…) et rien pour d'autres
//! (fours, alambic, distributeur, dropper, entonnoir). Le contenu est la tuile neuve : `BlockEntityVersion` 0,
//! `id`, les champs propres au bloc et la position (sauf crafteur et générateur d'épreuve), sans `isMovable`. Feux de
//! camp, chaudron, blocs de commande, têtes et statues la reçoivent une seconde fois au tick suivant avec un
//! UpdateBlock aux drapeaux 19, le lutrin et le juke-box avec des drapeaux 3.
//!
//! La table `data/command_tiles_bds.json` est relevée par la suite `blocs-tuiles` (chaque bloc de la palette posé
//! par `/setblock` à son état par défaut) et écrite par `scripts/dev/build_command_tiles.py`. Lits, panneaux et
//! étagères n'y sont pas : leur tuile vient de `bed`, `sign` et `shelf`, mesurés par leurs propres suites.
// shortcut: tuile relevée pour l'état par défaut de chaque bloc ; un champ qui suit l'état demandé (orientation de la
// tête ou de la boîte de Shulker) garde la valeur par défaut, à relever par une suite qui pose ces blocs orientés.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::packet_id;
use serde_json::Value;

/// Paquets d'une tuile posée par commande : à envoyer avec l'UpdateBlock (`now`), puis au tick de jeu suivant
/// (`next_tick`).
#[derive(Default)]
pub struct CommandTile {
    pub now: Vec<(u32, Vec<u8>)>,
    pub next_tick: Vec<(u32, Vec<u8>)>,
}

pub fn initial_nbt(id: u32) -> Option<NbtCompound> {
    Some(TABLE.get(super::state::name(id))?.nbt.clone())
}

struct Entry {
    nbt: NbtCompound,
    /// BDS met la position (`x`, `y`, `z`) dans la tuile ; pas pour le crafteur ni le générateur d'épreuve.
    position: bool,
    /// Drapeaux de l'UpdateBlock avec lequel BDS renvoie le bloc et la tuile au tick suivant (19 pour le feu de camp,
    /// 3 pour le lutrin et le juke-box), s'il les renvoie.
    again: Option<u32>,
    /// Tuile renvoyée au tick suivant quand elle diffère de la première (`FinishedRecording` du juke-box).
    again_nbt: Option<NbtCompound>,
}

static TABLE: LazyLock<HashMap<String, Entry>> = LazyLock::new(|| {
    let raw: HashMap<String, Value> =
        serde_json::from_str(include_str!("../../data/command_tiles_bds.json"))
            .expect("data/command_tiles_bds.json illisible");
    raw.into_iter()
        .filter_map(|(name, entry)| {
            let Some(NbtTag::Compound(nbt)) = entry.get("nbt").and_then(tag) else {
                return None;
            };
            let again = entry.get("again").and_then(Value::as_u64).map(|f| f as u32);
            let again_nbt = match entry.get("again_nbt").and_then(tag) {
                Some(NbtTag::Compound(c)) => Some(c),
                _ => None,
            };
            let position = entry
                .get("position")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            Some((
                name,
                Entry {
                    nbt,
                    position,
                    again,
                    again_nbt,
                },
            ))
        })
        .collect()
});

/// Tag NBT d'une valeur au format typé des captures du banc (`{"int": 0}`, `{"compound": {…}}`, `{"list": […]}`).
fn tag(value: &Value) -> Option<NbtTag> {
    let (kind, inner) = value.as_object()?.iter().next()?;
    Some(match kind.as_str() {
        "byte" => NbtTag::Byte(inner.as_i64()? as i8),
        "short" => NbtTag::Short(inner.as_i64()? as i16),
        "int" => NbtTag::Int(inner.as_i64()? as i32),
        "long" => NbtTag::Long(inner.as_i64()?),
        "float" => NbtTag::Float(inner.as_f64()? as f32),
        "double" => NbtTag::Double(inner.as_f64()?),
        "string" => NbtTag::String(inner.as_str()?.to_string()),
        "list" => NbtTag::List(inner.as_array()?.iter().filter_map(tag).collect()),
        "compound" => {
            let mut c = NbtCompound::new();
            for (k, v) in inner.as_object()? {
                c.insert(k.clone(), tag(v)?);
            }
            NbtTag::Compound(c)
        }
        _ => return None,
    })
}

/// Paquets de la tuile neuve de `id` posé en `pos` par commande, ou `None` si BDS n'en envoie pas pour ce bloc.
pub fn packets(pos: [i32; 3], id: u32) -> Option<CommandTile> {
    let entry = TABLE.get(super::state::name(id))?;
    let tile = tile_packet(pos, &entry.nbt, entry.position);
    let mut out = CommandTile {
        now: vec![tile.clone()],
        next_tick: Vec::new(),
    };
    if let Some(flags) = entry.again {
        let block = mc_rs_proto::packets::world::UpdateBlock {
            position: pos,
            runtime_id: id,
            flags,
            layer: 0,
        };
        let again = match &entry.again_nbt {
            Some(nbt) => tile_packet(pos, nbt, entry.position),
            None => tile,
        };
        out.next_tick = vec![(packet_id::UPDATE_BLOCK, block.encode()), again];
    }
    Some(out)
}

/// Blocs dont BDS 1.26.70.3 envoie la tuile quand un joueur les pose, comme après un `/setblock` : têtes et statues
/// (`blocs-masse/tetes`, `cuivre-*`), chaudron, conduit, juke-box, magnétite, générateurs (`divers-1`, `divers-2`),
/// sable et gravier suspects (`vegetaux-2`), coffre-fort (`epreuves`).
// shortcut: liste des blocs relevés par la suite blocs-masse ; les autres blocs de la table (coffres, tonneaux,
// fours…) gardent leur propre envoi, à relever par une suite qui les pose au clic avant de les ajouter.
fn sends_tile_when_placed(short: &str) -> bool {
    super::families::oriented::is_mob_head(short)
        || short.ends_with("copper_golem_statue")
        || matches!(
            short,
            "cauldron"
                | "conduit"
                | "jukebox"
                | "lodestone"
                | "mob_spawner"
                | "trial_spawner"
                | "vault"
                | "suspicious_sand"
                | "suspicious_gravel"
        )
}

/// Bloc à tuile posé par un joueur (`sends_tile_when_placed`) : BDS 1.26.70.3 envoie la tuile neuve avec le bloc,
/// puis, pour ceux qu'il renvoie après un `/setblock`, le bloc et la tuile au tick suivant. Au sol, la tête porte la
/// rotation du joueur en degrés, par pas de 22,5 de −180 à 157,5 (PMMP `MobHead::place`).
pub fn on_player_placed(w: &mut super::world::BlockWorld, pos: [i32; 3], yaw: Option<f32>) {
    let id = w.get(pos);
    let short = super::state::short_name(id);
    if !sends_tile_when_placed(short) {
        return;
    }
    let Some(entry) = TABLE.get(super::state::name(id)) else {
        return;
    };
    let mut nbt = entry.nbt.clone();
    if let Some(yaw) = yaw.filter(|_| super::state::get_int(id, "facing_direction") == Some(1)) {
        let index = ((yaw * 16.0 / 360.0 + 0.5).floor() as i32) & 0xf;
        let mut degrees = index as f32 * 22.5;
        if degrees >= 180.0 {
            degrees -= 360.0;
        }
        nbt.insert("Rotation".into(), NbtTag::Float(degrees));
    }
    let tile = tile_packet(pos, &nbt, entry.position);
    w.packet(tile.0, tile.1.clone());
    if let Some(flags) = entry.again {
        let block = mc_rs_proto::packets::world::UpdateBlock {
            position: pos,
            runtime_id: id,
            flags,
            layer: 0,
        };
        let again = match &entry.again_nbt {
            Some(nbt) => tile_packet(pos, nbt, entry.position),
            None => tile,
        };
        w.packet_next_tick(packet_id::UPDATE_BLOCK, block.encode());
        w.packet_next_tick(again.0, again.1);
    }
}

/// BlockActorData de la tuile `nbt` en `pos`, avec sa position dans la tuile si BDS l'y met.
fn tile_packet(pos: [i32; 3], nbt: &NbtCompound, position: bool) -> (u32, Vec<u8>) {
    let mut nbt = nbt.clone();
    if position {
        nbt.insert("x".into(), NbtTag::Int(pos[0]));
        nbt.insert("y".into(), NbtTag::Int(pos[1]));
        nbt.insert("z".into(), NbtTag::Int(pos[2]));
    }
    let mut bytes = Vec::new();
    mc_rs_nbt::write_nbt_network(&mut bytes, &NbtRoot::new("", nbt));
    let mut writer = mc_rs_proto::io::ProtoWriter::with_capacity(bytes.len() + 12);
    writer.write_var_i32(pos[0]);
    writer.write_var_i32(pos[1]);
    writer.write_var_i32(pos[2]);
    writer.write_raw(&bytes);
    (packet_id::BLOCK_ACTOR_DATA, writer.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block_registry::BLOCKS;

    #[test]
    fn chest_tile_has_bds_fields() {
        let id = BLOCKS.get("minecraft:chest");
        let tile = packets([1, 2, 3], id).expect("tuile du coffre");
        assert_eq!(tile.now.len(), 1);
        assert!(tile.next_tick.is_empty());
    }

    #[test]
    fn furnace_sends_nothing() {
        assert!(packets([0, 0, 0], BLOCKS.get("minecraft:furnace")).is_none());
    }

    #[test]
    fn campfire_is_sent_again() {
        let tile = packets([0, 0, 0], BLOCKS.get("minecraft:campfire")).expect("feu de camp");
        assert_eq!(tile.next_tick.len(), 2);
    }
}
