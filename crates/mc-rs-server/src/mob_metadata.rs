//! Métadonnées d'AddActor de chaque mob, relevées sur BDS.
//!
//! BDS 1.26.66.1 envoyait de 61 à 78 métadonnées dans l'AddActor d'un mob (air, intervalle des cris,
//! boîte de collision, multiplicateur de chute, drapeaux du type comme CAN_WALK ou CAN_CLIMB…) ; mc-rs
//! n'en écrivait que 10. Le modèle de chaque type est lu dans `data/mob_metadata_bds.json`
//! (`scripts/dev/build_mob_metadata.py`, scénario `mobs_summon.json`, relevé sur BDS 1.26.70.3 le 2026-12-15) ; les clés que mc-rs pose
//! lui-même (nom, taille, échelle, variante, couleur…) gardent leur valeur, les drapeaux des deux
//! côtés s'additionnent.

use std::collections::HashMap;
use std::sync::LazyLock;

use mc_rs_nbt::{NbtCompound, NbtRoot, NbtTag};
use mc_rs_proto::packets::player::MetadataValue;
use serde::Deserialize;

const TEMPLATES_JSON: &str = include_str!("../data/mob_metadata_bds.json");

#[derive(Deserialize)]
struct RawFile {
    entities: HashMap<String, RawTemplate>,
}

#[derive(Deserialize)]
struct RawTemplate {
    metadata: Vec<(u32, u32, serde_json::Value)>,
}

/// Clés des deux champs de drapeaux (`Flags`, `FlagsTwo`) : ceux du modèle s'ajoutent à ceux de mc-rs.
const FLAG_KEYS: [u32; 2] = [0, 92];

/// Métadonnées d'un type : `(clé, type réseau, valeur)`.
type Template = Vec<(u32, u32, MetadataValue)>;

static TEMPLATES: LazyLock<HashMap<String, Template>> = LazyLock::new(|| {
    let raw: RawFile = serde_json::from_str(TEMPLATES_JSON).expect("mob_metadata_bds.json valide");
    raw.entities
        .into_iter()
        .map(|(id, t)| {
            let entries = t
                .metadata
                .into_iter()
                .map(|(key, ty, v)| {
                    let value = to_value(ty, &v)
                        .unwrap_or_else(|| panic!("{id} : métadonnée {key} illisible ({v})"));
                    (key, ty, value)
                })
                .collect();
            (id, entries)
        })
        .collect()
});

fn to_value(ty: u32, v: &serde_json::Value) -> Option<MetadataValue> {
    let f = |v: &serde_json::Value| v.as_f64().map(|x| x as f32);
    Some(match ty {
        0 => MetadataValue::Byte(v.as_u64()? as u8),
        1 => MetadataValue::Short(v.as_i64()? as i16),
        2 => MetadataValue::Int(v.as_i64()? as i32),
        3 => MetadataValue::Float(f(v)?),
        4 => MetadataValue::String(v.as_str()?.to_string()),
        5 => {
            let NbtTag::Compound(compound) = typed_nbt(v)? else {
                return None;
            };
            let mut bytes = Vec::new();
            mc_rs_nbt::write_nbt_network(&mut bytes, &NbtRoot::new("", compound));
            MetadataValue::Compound(bytes)
        }
        6 => {
            let a = v.as_array()?;
            MetadataValue::Pos([
                a.first()?.as_i64()? as i32,
                a.get(1)?.as_i64()? as i32,
                a.get(2)?.as_i64()? as i32,
            ])
        }
        7 => MetadataValue::Long(v.as_i64()?),
        8 => {
            let a = v.as_array()?;
            MetadataValue::Vec3([f(a.first()?)?, f(a.get(1)?)?, f(a.get(2)?)?])
        }
        _ => return None,
    })
}

/// NBT typé du décodeur de bds-capture (`{"compound": {"Max": {"float": 1}}}`) vers un tag.
fn typed_nbt(v: &serde_json::Value) -> Option<NbtTag> {
    let (kind, inner) = v.as_object()?.iter().next()?;
    Some(match kind.as_str() {
        "byte" => NbtTag::Byte(inner.as_i64()? as i8),
        "short" => NbtTag::Short(inner.as_i64()? as i16),
        "int" => NbtTag::Int(inner.as_i64()? as i32),
        "long" => NbtTag::Long(inner.as_i64()?),
        "float" => NbtTag::Float(inner.as_f64()? as f32),
        "double" => NbtTag::Double(inner.as_f64()?),
        "string" => NbtTag::String(inner.as_str()?.to_string()),
        "list" => NbtTag::List(
            inner
                .as_array()?
                .iter()
                .map(typed_nbt)
                .collect::<Option<Vec<_>>>()?,
        ),
        "compound" => {
            let mut c = NbtCompound::new();
            for (name, tag) in inner.as_object()? {
                c.insert(name.clone(), typed_nbt(tag)?);
            }
            NbtTag::Compound(c)
        }
        _ => return None,
    })
}

/// Clés que mc-rs pose pour toute entité vivante mais dont BDS donne une autre valeur à un mob qui
/// apparaît : laisse (37), 0 chez BDS et -1 chez mc-rs ; échelle (38), 1 chez mc-rs et propre à l'espèce chez BDS
/// 1.26.70.3 (poisson tropical 1,3, poisson-globe et wither squelette 1,2, chat 0,8, lapin 0,6). L'échelle d'un
/// petit est posée après (`MobEntity::spawn_baby`).
const TEMPLATE_WINS: [u32; 2] = [37, 38];

/// Drapeaux de toute entité vivante de mc-rs que BDS n'envoie pas pour certains types : HAS_GRAVITY, absent de
/// l'AddActor des poissons, des volants et du coussin chez BDS 1.26.70.3. Retirés quand le modèle ne les a pas.
const TEMPLATE_CLEARS: i64 = mc_rs_proto::packets::player::entity_flags::HAS_GRAVITY;

/// Drapeaux propres à l'individu relevé, retirés du modèle. Depuis le relevé de BDS 1.26.70.3, le générateur garde
/// les clés d'âge d'un adulte quand l'individu tiré était un petit (`build_mob_metadata.py`, `keep_adult`) ; le
/// zombie-villageois de 1.26.66.1 était un petit, la règle reste pour un modèle refait sans entrée d'adulte. Le
/// têtard, toujours petit, garde BABY.
fn individual_flags(identifier: &str) -> i64 {
    match identifier {
        "minecraft:zombie_villager_v2" => mc_rs_proto::packets::player::entity_flags::BABY,
        _ => 0,
    }
}

/// Complète les métadonnées `metadata` d'un mob `identifier` par le modèle de BDS : chaque clé absente
/// est ajoutée, les drapeaux du modèle s'ajoutent à ceux déjà posés, et les clés que BDS n'envoie pas
/// (84, texte du score) sont retirées.
pub fn apply(identifier: &str, metadata: &mut Vec<(u32, u32, MetadataValue)>) {
    let Some(template) = TEMPLATES.get(identifier) else {
        return;
    };
    metadata.retain(|(k, _, _)| template.iter().any(|(key, _, _)| key == k));
    let individual = individual_flags(identifier);
    for (key, ty, value) in template {
        match metadata.iter_mut().find(|(k, _, _)| k == key) {
            Some((_, _, MetadataValue::Long(mine))) if FLAG_KEYS.contains(key) => {
                if let MetadataValue::Long(bds) = value {
                    if *key == 0 {
                        *mine = (*mine & !(TEMPLATE_CLEARS & !*bds)) | (*bds & !individual);
                    } else {
                        *mine |= *bds;
                    }
                }
            }
            Some(entry) if TEMPLATE_WINS.contains(key) => entry.2 = value.clone(),
            Some(_) => {}
            None => metadata.push((*key, *ty, value.clone())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mc_rs_proto::packets::player::entity_flags;

    #[test]
    fn tropical_fish_takes_bds_scale_and_drops_gravity() {
        let mut meta = crate::entity::living_metadata(0.4, 0.4, None);
        apply("minecraft:tropicalfish", &mut meta);
        let get = |k: u32| {
            meta.iter()
                .find(|(key, _, _)| *key == k)
                .map(|e| e.2.clone())
        };
        // AddActor de BDS 1.26.70.3 : échelle 1,3, ni gravité.
        assert_eq!(get(38), Some(MetadataValue::Float(1.3)));
        let Some(MetadataValue::Long(flags)) = get(0) else {
            panic!("drapeaux");
        };
        assert_eq!(flags & entity_flags::HAS_GRAVITY, 0);
        assert_ne!(flags & entity_flags::HAS_COLLISION, 0);
    }

    #[test]
    fn zombie_gets_bds_keys_and_flags() {
        let mut meta = crate::entity::living_metadata(0.6, 1.9, Some("Bob"));
        apply("minecraft:zombie", &mut meta);
        let get = |k: u32| {
            meta.iter()
                .find(|(key, _, _)| *key == k)
                .map(|e| e.2.clone())
        };
        // Air (clé 7, short) et cri ambiant (clé 110, « ambient ») viennent du modèle.
        assert_eq!(get(7), Some(MetadataValue::Short(300)));
        assert_eq!(get(110), Some(MetadataValue::String("ambient".into())));
        // Le nom posé par mc-rs reste.
        assert_eq!(get(4), Some(MetadataValue::String("Bob".into())));
        let Some(MetadataValue::Long(flags)) = get(0) else {
            panic!("drapeaux");
        };
        assert_ne!(flags & entity_flags::HAS_GRAVITY, 0);
        // CAN_WALK (22) et CAN_CLIMB (19), posés par BDS.
        assert_ne!(flags & (1 << 22), 0);
        assert_ne!(flags & (1 << 19), 0);
        assert_eq!(meta.len(), TEMPLATES["minecraft:zombie"].len());
        assert_eq!(get(37), Some(MetadataValue::Long(0)));
        assert_eq!(get(84), None);
    }

    #[test]
    fn every_template_reads() {
        assert!(TEMPLATES.len() >= 89);
        // Boîte de collision du hoglin : compound non vide.
        let hoglin = &TEMPLATES["minecraft:hoglin"];
        let hitbox = hoglin.iter().find(|(k, _, _)| *k == 118).expect("hitbox");
        assert!(matches!(&hitbox.2, MetadataValue::Compound(b) if b.len() > 20));
    }
}
