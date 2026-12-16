//! Juke-box : un disque tenu y entre, la musique part pour tous les joueurs, un clic l'éjecte. Relevé sur BDS
//! 1.26.70.3 (suites `objets`, `disque-*`, et `juke-box`, harnais `scripts/dev/bds_capture/harnesses/89-juke-box.json`) :
//! - disque posé : message « record.nowPlaying » au joueur (texte de type 4, nom du morceau), `PlaySound`
//!   `record.<disque>` au centre du bloc, entendu sans limite de distance, avec une poignée de son, puis
//!   `RecordStarted` avec la même poignée ; le bloc et sa tuile reviennent au tick suivant ;
//! - clic sur un juke-box qui joue, quel que soit l'objet tenu (même un autre disque) : la tuile sans disque part
//!   tout de suite puis au tick suivant, le disque saute du bloc au-dessus et `ClientboundUpdateSoundData` arrête la
//!   musique ;
//! - juke-box cassé pendant la musique : le disque tombe avec le bloc, la musique s'arrête ;
//! - un comparateur lit le signal propre au disque (13 donne 1, cat 2… 5 donne 15).

use std::sync::atomic::{AtomicU64, Ordering};

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{stop_sound_handle, PlaySound, RecordStarted};

use super::behavior::{Behavior, InteractContext, ItemChange};
use super::redstone::notify_around;
use super::state;
use super::world::{center, BlockWorld};
use crate::block_entities::{BlockEntity, BlockEntityKind};

/// `jukebox`.
pub struct Jukebox;

pub static JUKEBOX: Jukebox = Jukebox;

/// Disque : nom sans `minecraft:music_disc_`, signal du comparateur (relevé sur BDS 1.26.70.3, suite `juke-box`),
/// nom du morceau (`item.record_<disque>.desc` de `en_US.lang`, que BDS envoie tel quel).
const DISCS: [(&str, u8, &str); 23] = [
    ("13", 1, "C418 - 13"),
    ("cat", 2, "C418 - cat"),
    ("blocks", 3, "C418 - blocks"),
    ("chirp", 4, "C418 - chirp"),
    ("far", 5, "C418 - far"),
    ("mall", 6, "C418 - mall"),
    ("mellohi", 7, "C418 - mellohi"),
    ("stal", 8, "C418 - stal"),
    ("strad", 9, "C418 - strad"),
    ("ward", 10, "C418 - ward"),
    ("11", 11, "C418 - 11"),
    ("wait", 12, "C418 - wait"),
    ("pigstep", 13, "Lena Raine - Pigstep"),
    ("otherside", 14, "Lena Raine - otherside"),
    ("5", 15, "Samuel Åberg - 5"),
    ("relic", 14, "Aaron Cherof - Relic"),
    ("creator", 12, "Lena Raine - Creator"),
    ("creator_music_box", 11, "Lena Raine - Creator (Music Box)"),
    ("precipice", 13, "Aaron Cherof - Precipice"),
    ("tears", 10, "Amos Roddy - Tears"),
    ("lava_chicken", 9, "Hyper Potions - Lava Chicken"),
    ("bounce", 8, "fingerspit - Bounce"),
    ("flurry", 7, "Hyper Potions - Flurry"),
];

/// Message du juke-box quand un disque commence.
pub const NOW_PLAYING: &str = "record.nowPlaying";

/// Poignées des sons lancés par le serveur : BDS les numérote à partir de 1 depuis son démarrage.
static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

fn disc(item_name: &str) -> Option<&'static (&'static str, u8, &'static str)> {
    let short = item_name.strip_prefix("minecraft:music_disc_")?;
    DISCS.iter().find(|(name, _, _)| *name == short)
}

/// Disque dans le juke-box de `pos`.
fn record<'w>(w: &'w BlockWorld, pos: [i32; 3]) -> Option<&'w ItemStack> {
    w.block_entity(pos)
        .filter(|be| be.kind == BlockEntityKind::Jukebox)?
        .items
        .first()
        .filter(|item| !item.is_air())
}

/// Sortie du comparateur : le signal du disque, 0 sans disque.
pub fn comparator_value(w: &BlockWorld, pos: [i32; 3]) -> u8 {
    record(w, pos)
        .and_then(|item| crate::item_registry::item_name_by_id(item.id))
        .and_then(disc)
        .map_or(0, |(_, signal, _)| *signal)
}

/// Retire le disque et arrête sa musique ; rend le disque.
fn take_record(w: &mut BlockWorld, pos: [i32; 3]) -> Option<ItemStack> {
    let item = record(w, pos)?.clone();
    let handle = w.block_entity(pos).and_then(|be| be.record_handle);
    w.set_block_entity(BlockEntity::new(BlockEntityKind::Jukebox, pos));
    if let Some(handle) = handle {
        w.packet(
            packet_id::CLIENTBOUND_UPDATE_SOUND_DATA,
            stop_sound_handle(handle),
        );
    }
    Some(item)
}

/// Le disque tombe au hasard dans le bloc au-dessus, comme les objets d'un bloc cassé : trois disques relevés sur
/// BDS 1.26.70.3 (`juke-box/retrait`, `remplace`, `casse`) partent de cette case avec la même vitesse.
fn eject(w: &mut BlockWorld, pos: [i32; 3], item: ItemStack) {
    w.drop_in_block([pos[0], pos[1] + 1, pos[2]], item);
}

/// Bloc écrit par commande (`/setblock`, `/fill`) là où était peut-être un juke-box : la tuile de l'ancien bloc
/// part, sa musique s'arrête, et un juke-box posé repart vide.
// shortcut: le disque d'un juke-box remplacé par commande disparaît et la musique s'arrête sans relevé de BDS ; à
// reprendre avec un `/setblock … air` sur un juke-box qui joue, relevé sur BDS.
pub fn on_command_set(w: &mut BlockWorld, pos: [i32; 3]) {
    let is_jukebox = state::short_name(w.get(pos)) == "jukebox";
    let had_tile = w
        .block_entity(pos)
        .is_some_and(|be| be.kind == BlockEntityKind::Jukebox);
    if !had_tile && !is_jukebox {
        return;
    }
    if let Some(handle) = w.block_entity(pos).and_then(|be| be.record_handle) {
        w.packet(
            packet_id::CLIENTBOUND_UPDATE_SOUND_DATA,
            stop_sound_handle(handle),
        );
    }
    if is_jukebox {
        w.set_block_entity(BlockEntity::new(BlockEntityKind::Jukebox, pos));
    } else {
        w.remove_block_entity(pos);
    }
}

impl Behavior for Jukebox {
    fn on_interact(
        &self,
        w: &mut BlockWorld,
        pos: [i32; 3],
        id: u32,
        ctx: &mut InteractContext,
    ) -> bool {
        if let Some(item) = take_record(w, pos) {
            // BDS renvoie le bloc et sa tuile vide tout de suite, puis encore au tick suivant.
            w.set(pos, id);
            w.send_block_entity(pos);
            w.resend_with_tile_next_tick(pos);
            eject(w, pos, item);
            w.schedule(pos, 1);
            return true;
        }
        let Some((short, _, title)) = disc(&ctx.item_name) else {
            return false;
        };
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        let mut be = BlockEntity::new(BlockEntityKind::Jukebox, pos);
        be.items = vec![ItemStack {
            count: 1,
            ..ctx.item.clone()
        }];
        be.record_handle = Some(handle);
        w.set_block_entity(be);
        let sound = PlaySound {
            bypass_listener_range_check: true,
            handle: Some(handle),
            playback_position_seconds: Some(0.0),
            ..PlaySound::simple(format!("record.{short}"), center(pos), 1.0, 1.0)
        };
        w.packet(packet_id::PLAY_SOUND, sound.encode());
        w.packet(
            packet_id::RECORD_STARTED,
            RecordStarted {
                position: pos,
                handle,
            }
            .encode(),
        );
        w.resend_with_tile_next_tick(pos);
        ctx.jukebox_title = Some(title);
        ctx.item_change = ItemChange::Consume(1);
        w.schedule(pos, 1);
        true
    }

    /// Le comparateur apprend le changement de disque au tick suivant, quand la tuile du juke-box se met à jour
    /// (BDS 1.26.70.3 : 3 ticks après le clic pour un disque posé, 4 pour un disque retiré).
    fn on_scheduled_update(&self, w: &mut BlockWorld, pos: [i32; 3], _id: u32) {
        notify_around(w, pos);
    }

    /// Le disque tombe avec le juke-box, après lui, et la musique s'arrête. BDS réécrit le juke-box vidé avant
    /// l'air (`UpdateSubChunkBlocks` avec les deux, `juke-box/casse`).
    fn on_break(&self, w: &mut BlockWorld, pos: [i32; 3], id: u32) {
        if let Some(item) = take_record(w, pos) {
            w.set(pos, id);
            eject(w, pos, item);
        }
        w.remove_block_entity(pos);
        w.remove(pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_disc_is_known() {
        for (short, _, _) in DISCS {
            let name = format!("minecraft:music_disc_{short}");
            assert!(
                crate::item_registry::network_id(&name).is_some(),
                "{name} absent du registre"
            );
        }
        assert_eq!(disc("minecraft:music_disc_5").map(|d| d.1), Some(15));
        assert!(disc("minecraft:disc_fragment_5").is_none());
    }
}
