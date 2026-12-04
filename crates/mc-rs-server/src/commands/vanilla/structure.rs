//! `/structure save|load|delete` : fichiers `.mcstructure` du monde, structures en mémoire et
//! structures des packs de comportement.

use mc_rs_command::ParsedCommand;
use rand::{Rng, SeedableRng};

use super::blocks::{in_world, MAX_Y, MIN_Y};
use super::Env;
use crate::commands::context::CommandCx;
use crate::commands::mcstructure::McStructure;

/// Taille maximale d'une structure (BDS `commands.structure.size.tooBig`).
const MAX_SIZE: [i32; 3] = [64, 384, 64];

/// Nom complet : `nom` → `mystructure:nom`, comme BDS.
fn full_id(name: &str) -> String {
    if name.contains(':') {
        name.to_string()
    } else {
        format!("mystructure:{name}")
    }
}

/// `/structure save|load|delete …`.
pub fn structure(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let name = parsed.text("name").unwrap_or_default().to_string();
    if name.is_empty() || name.matches(':').count() > 1 {
        cx.out.error("commands.structure.invalid.name", Vec::new());
        return;
    }
    let id = full_id(&name);
    match parsed.text("action").unwrap_or_default() {
        "save" => save(env, cx, parsed, id),
        "load" => load(env, cx, parsed, id, name),
        "delete" => {
            let state = env.rt.command_state();
            let in_memory = state.memory_structures.remove(&id).is_some();
            let on_disk = std::fs::remove_file(state.structure_file(&id)).is_ok();
            if in_memory || on_disk {
                cx.out
                    .success("commands.structure.delete.success", vec![id]);
                cx.out.count(1);
            } else {
                cx.out.error("commands.structure.notFound", vec![id]);
            }
        }
        _ => cx
            .out
            .error("commands.structure.unknown.action", Vec::new()),
    }
}

fn save(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, id: String) {
    let (Some(from), Some(to)) = (
        super::block_position(cx, parsed, "from"),
        super::block_position(cx, parsed, "to"),
    ) else {
        return;
    };
    let min = [from[0].min(to[0]), from[1].min(to[1]), from[2].min(to[2])];
    let max = [from[0].max(to[0]), from[1].max(to[1]), from[2].max(to[2])];
    let size = [
        max[0] - min[0] + 1,
        max[1] - min[1] + 1,
        max[2] - min[2] + 1,
    ];
    if (0..3).any(|i| size[i] > MAX_SIZE[i]) {
        let mut params: Vec<String> = MAX_SIZE.iter().map(i32::to_string).collect();
        params.extend(size.iter().map(i32::to_string));
        cx.out.error("commands.structure.size.tooBig", params);
        return;
    }
    if parsed.bool_enum("includeBlocks") == Some(false)
        && parsed.bool_enum("includeEntities") == Some(false)
    {
        cx.out.error("commands.structure.empty.save", Vec::new());
        return;
    }
    let include_blocks = parsed.bool_enum("includeBlocks").unwrap_or(true);
    let mut structure = McStructure {
        size,
        origin: min,
        blocks: vec![None; McStructure::volume(size)],
        extra: vec![None; McStructure::volume(size)],
    };
    if include_blocks {
        for i in 0..structure.blocks.len() {
            let [x, y, z] = structure.local(i);
            structure.blocks[i] = Some(env.rt.world_block_at(min[0] + x, min[1] + y, min[2] + z));
        }
    }
    // shortcut: les entités ne sont pas enregistrées (pas de sérialisation NBT des mobs), à faire avec la sauvegarde des entités du monde.
    let state = env.rt.command_state();
    if parsed.enum_value("saveMode") == Some("memory") {
        state.memory_structures.insert(id.clone(), structure);
    } else {
        let path = state.structure_file(&id);
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| std::fs::write(&path, structure.encode()));
        if let Err(error) = written {
            tracing::warn!(
                "structure {id} non écrite dans {} : {error}",
                path.display()
            );
            cx.out.error("commands.structure.error", Vec::new());
            return;
        }
        state.memory_structures.remove(&id);
    }
    cx.out.success("commands.structure.save.success", vec![id]);
    cx.out.count(1);
}

/// Position d'arrivée d'un bloc local après rotation (sens horaire vu du dessus) et miroir.
fn transform(local: [i32; 3], size: [i32; 3], rotation: &str, mirror: &str) -> [i32; 3] {
    let [mut x, y, mut z] = local;
    if mirror.contains('x') {
        z = size[2] - 1 - z;
    }
    if mirror.contains('z') {
        x = size[0] - 1 - x;
    }
    match rotation {
        "90_degrees" => [size[2] - 1 - z, y, x],
        "180_degrees" => [size[0] - 1 - x, y, size[2] - 1 - z],
        "270_degrees" => [z, y, size[0] - 1 - x],
        _ => [x, y, z],
    }
}

fn load(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand, id: String, name: String) {
    let Some(to) = super::block_position(cx, parsed, "to") else {
        return;
    };
    let Some(structure) = env.rt.command_state().find_structure(&id) else {
        cx.out.error("commands.structure.notFound", vec![id]);
        return;
    };
    let rotation = parsed.enum_value("rotation").unwrap_or("0_degrees");
    let mirror = parsed.enum_value("mirror").unwrap_or("none");
    if to[1] < MIN_Y {
        cx.out
            .error("commands.structure.y.tooLow", vec![MIN_Y.to_string()]);
        return;
    }
    if to[1] + structure.size[1] - 1 > MAX_Y {
        cx.out.error(
            "commands.structure.y.tooHigh",
            vec![(MAX_Y - structure.size[1] + 1).to_string()],
        );
        return;
    }
    let integrity = parsed.float("integrity").unwrap_or(100.0);
    if !(0.0..=100.0).contains(&integrity) {
        cx.out
            .error("commands.structure.invalid.integrity", Vec::new());
        return;
    }
    if parsed.float("animationSeconds").is_some_and(|s| s < 0.0) {
        cx.out
            .error("commands.structure.invalid.animationTime", Vec::new());
        return;
    }
    let include_blocks = parsed.bool_enum("includeBlocks").unwrap_or(true);
    let seed = parsed.text("seed").unwrap_or_default();
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed_of(seed));
    let mut changes = Vec::new();
    if include_blocks {
        for (i, block) in structure.blocks.iter().enumerate() {
            let Some(block) = *block else {
                continue;
            };
            if integrity < 100.0 && rng.gen::<f32>() * 100.0 >= integrity {
                continue;
            }
            let [x, y, z] = transform(structure.local(i), structure.size, rotation, mirror);
            let pos = [to[0] + x, to[1] + y, to[2] + z];
            if in_world(pos) {
                changes.push((pos, block));
            }
        }
    }
    // shortcut: rotation et miroir déplacent les blocs sans tourner leurs états (direction, axe), à faire avec une table de rotation des états.
    // shortcut: la seconde couche (eau des blocs immergés), les entités et l'animation ne sont pas posées, à faire avec la seconde couche du cache de chunks.
    env.rt.set_blocks(&changes, true, false);
    cx.out
        .success("commands.structure.load.success", vec![name]);
    cx.out.count(1);
}

/// Graine d'intégrité : nombre écrit, sinon hachage du texte (vide : 0).
fn seed_of(text: &str) -> u64 {
    if text.is_empty() {
        return 0;
    }
    text.parse::<u64>().unwrap_or_else(|_| {
        text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_keeps_the_box() {
        let size = [3, 1, 2];
        assert_eq!(transform([0, 0, 0], size, "90_degrees", "none"), [1, 0, 0]);
        assert_eq!(transform([2, 0, 1], size, "180_degrees", "none"), [0, 0, 0]);
        assert_eq!(transform([0, 0, 0], size, "0_degrees", "z"), [2, 0, 0]);
    }
}
