use crate::io::reader::ProtoReadError;
use crate::io::{ProtoReader, ProtoWriter};

// ── Primitives Cereal (protocole 2168+) ──
//
// Depuis la conversion « Cereal » des paquets (changelog Mojang 2168), les
// champs optionnels sont précédés d'un booléen de présence. Les optionnels
// « doubles » de 2168 (booléen externe toujours vrai, puis présence et valeur)
// et les booléens de présence imposés à vrai d'InventoryTransaction ont
// disparu en 2193 (gophertunnel v1.62.0 retire `DoubleOptionalFunc`,
// CloudburstProtocol `PlayerAuthInputSerializer_v2193`,
// `InventoryTransactionSerializer_v2193`).

/// Taille maximale d'une liste générique (gophertunnel `maxSliceLength`).
const MAX_LIST_LENGTH: u32 = 1024;
/// Maximum d'actions par transaction, requête ou bloc d'actions (schémas
/// Mojang 2193 : `maxItems: 100`).
const MAX_ACTIONS: u32 = 100;
/// Nombre de drapeaux PlayerAuthInput : identifiants 0 à 65 (gophertunnel
/// `InputFlagCount`). Le 65, ajouté en 2168, s'appelle `InternalUpdate` chez
/// gophertunnel et `SwapOffhand` dans le schéma Mojang 2225
/// (`PlayerAuthInputData.json`, `x-enum-binary-value`) ; même valeur.
const INPUT_FLAG_COUNT: u32 = 66;

/// Lit un optionnel (booléen de présence, puis valeur).
fn read_optional<T>(
    reader: &mut ProtoReader,
    read: impl FnOnce(&mut ProtoReader) -> Result<T, ProtoReadError>,
) -> Result<Option<T>, ProtoReadError> {
    if !reader.read_bool()? {
        return Ok(None);
    }
    read(reader).map(Some)
}

/// Lit un nombre d'éléments et le borne au maximum du protocole.
fn read_count(
    reader: &mut ProtoReader,
    what: &'static str,
    max: u32,
) -> Result<u32, ProtoReadError> {
    let count = reader.read_var_u32()?;
    if count > max {
        return Err(ProtoReadError::LimitExceeded {
            what,
            value: u64::from(count),
            max: u64::from(max),
        });
    }
    Ok(count)
}

mod abilities;
mod actors;
mod chat;
mod input;
mod items;
mod metadata;
mod movement;
mod player_list;

pub use abilities::*;
pub use actors::*;
pub use chat::*;
pub use input::*;
pub use items::*;
pub use metadata::*;
pub use movement::*;
pub use player_list::*;

#[cfg(test)]
mod tests;
