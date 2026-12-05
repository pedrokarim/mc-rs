//! Porte-armure : clic droit qui l'habille ou lui reprend une pièce, coups qui le secouent ou le
//! cassent. PMMP n'a pas de porte-armure : l'échange vient de Java (`ArmorStand.swapItem`, `hurt`),
//! que Nukkit reprend pour Bedrock ; la pièce visée et les paquets sont relevés sur BDS 1.26.66.1
//! (`objects.json` à `objects4.json`, `standgrid.json`), qui lit la position du clic en
//! coordonnées du monde :
//! - pièce posée ou reprise : MobEquipment des deux mains (emplacement 0 fenêtre 0, emplacement 1
//!   fenêtre 119), MobArmourEquipment, Animate du joueur (source « interact »), puis le son
//!   d'équipement de la pièce s'il y en a une de posée et « mob.armor_stand.place » au centre du
//!   bloc ;
//! - coup en survie : LevelEvent 1061 et secousse (clé 11 de 9 à 0, clé 12 ±1, clé 1 à −10) ; un
//!   second coup dans les 5 ticks de jeu le casse : 1061, 2017, 1060, RemoveActor, puis le
//!   porte-armure et son équipement lâchés ; en créatif, un coup le casse sans rien lâcher.

use std::net::SocketAddr;

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::ItemStack;
use mc_rs_proto::packets::world::{LevelEvent, LevelSoundEvent};

use super::objects::HURT_TICKS;
use super::Ctx;
use crate::armor::{SLOT_CHEST, SLOT_FEET, SLOT_HEAD, SLOT_LEGS};
use crate::mob_equipment::Equipment;

/// Un coup qui arrive au plus 5 ticks de jeu après le précédent casse le porte-armure (Java
/// `ArmorStand.hurt` ; BDS : cassé par deux coups à 0,2 s, pas par deux coups à 0,6 s).
const BREAK_WINDOW: i32 = 5;
/// Clé 1 du porte-armure : 1 à la pose, −10 dès le premier coup (BDS).
pub const SPAWN_INTEGRITY: i32 = 1;
const HIT_INTEGRITY: i32 = -10;
/// Hauteur des objets lâchés au-dessus des pieds (BDS : 1,125 en position réseau).
const DROP_HEIGHT: f32 = 1.0;

/// Emplacement du porte-armure que le joueur atteint (jamais l'autre main chez BDS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Armor(usize),
    MainHand,
}

fn get(equipment: &Equipment, slot: Slot) -> &Option<ItemStack> {
    match slot {
        Slot::Armor(i) => &equipment.armor[i],
        Slot::MainHand => &equipment.mainhand,
    }
}

fn set(equipment: &mut Equipment, slot: Slot, item: Option<ItemStack>) {
    match slot {
        Slot::Armor(i) => equipment.armor[i] = item,
        Slot::MainHand => equipment.mainhand = item,
    }
}

/// Pièce visée par une main vide, d'après la hauteur du clic au-dessus des pieds. Relevé sur BDS
/// 1.26.66.1 (`standgrid.json`, 33 clics) : des tranches qui ne se chevauchent pas, la main avant
/// le torse, jamais l'autre main ; une tranche vide ne renvoie à aucune autre pièce. Les bornes
/// 0,1 ; 0,55 ; 0,9 et 1,6 sont celles de Java, que les clics encadrent.
pub fn clicked_slot(y: f32, equipment: &Equipment) -> Option<Slot> {
    let slot = if y < 0.1 {
        return None;
    } else if y < 0.55 {
        Slot::Armor(SLOT_FEET)
    } else if y < 0.9 {
        Slot::Armor(SLOT_LEGS)
    } else if y < 1.6 {
        if equipment.mainhand.is_some() {
            Slot::MainHand
        } else {
            Slot::Armor(SLOT_CHEST)
        }
    } else {
        Slot::Armor(SLOT_HEAD)
    };
    get(equipment, slot).is_some().then_some(slot)
}

/// Emplacement où va l'objet tenu : armure (et têtes, citrouille, élytres), sinon la main.
pub fn item_slot(item: &ItemStack) -> Slot {
    match crate::armor::wear_slot(item.id) {
        Some(i) => Slot::Armor(i),
        None => Slot::MainHand,
    }
}

/// Résultat d'un échange : ce que le joueur tient ensuite, `None` s'il garde son objet (créatif).
#[derive(Debug, PartialEq)]
pub enum Swap {
    Refused,
    Done { hand: Option<ItemStack> },
}

/// Java `ArmorStand.swapItem` : en créatif, une pièce posée sur un emplacement vide est copiée ;
/// sinon l'objet tenu (un seul) et la pièce s'échangent, et d'une pile on ne pose qu'un objet, sur
/// un emplacement vide.
pub fn swap(equipment: &mut Equipment, slot: Slot, held: &ItemStack, creative: bool) -> Swap {
    let current = get(equipment, slot).clone();
    let one = |s: &ItemStack| ItemStack {
        count: 1,
        ..s.clone()
    };
    if creative && current.is_none() && !held.is_air() {
        set(equipment, slot, Some(one(held)));
        return Swap::Done { hand: None };
    }
    if held.is_air() || held.count <= 1 {
        set(equipment, slot, (!held.is_air()).then(|| held.clone()));
        return Swap::Done {
            hand: Some(current.unwrap_or(ItemStack::AIR)),
        };
    }
    if current.is_some() {
        return Swap::Refused;
    }
    set(equipment, slot, Some(one(held)));
    Swap::Done {
        hand: Some(ItemStack {
            count: held.count - 1,
            ..held.clone()
        }),
    }
}

/// Clic droit du joueur `addr` sur le porte-armure `target`, à la hauteur `click_y` au-dessus de
/// ses pieds.
pub fn interact(ctx: &mut Ctx, addr: SocketAddr, target: u64, click_y: f32) {
    let held = ctx.held(addr);
    let creative = !ctx.survival(addr);
    let Some(player_rid) = ctx.connections.get(&addr).map(|c| c.entity_runtime_id) else {
        return;
    };
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let slot = if held.is_air() {
        let Some(slot) = clicked_slot(click_y, &mob.equipment) else {
            return;
        };
        slot
    } else {
        item_slot(&held)
    };
    let Swap::Done { hand } = swap(&mut mob.equipment, slot, &held, creative) else {
        return;
    };
    let placed = get(&mob.equipment, slot).clone();
    let packets = mob.equipment.all_packets(target);
    let (unique, dimension, feet) = (
        mob.base.entity_unique_id,
        mob.base.dimension,
        mob.base.position,
    );
    let height = mob.kind.size().1;
    for (id, payload) in packets {
        ctx.send_viewers(unique, id, &payload);
    }
    if let Some(hand) = hand {
        // shortcut: seule la case tenue est renvoyée ; BDS renvoie tout l'inventaire (InventoryContent) après le clic, à reprendre si le client se désynchronise.
        ctx.set_held(addr, hand);
    }
    let swing = crate::combat_packets::arm_swing_from(player_rid, Some("interact"));
    ctx.send_dimension(dimension, packet_id::ANIMATE, &swing);
    if let Some(sound) = placed.as_ref().and_then(equip_sound) {
        let at = [
            feet[0],
            feet[1] + equip_sound_height(slot) * height,
            feet[2],
        ];
        let bytes = LevelSoundEvent::actor_sound(sound, at, "minecraft:armor_stand", unique, false)
            .encode();
        ctx.send_dimension(dimension, packet_id::LEVEL_SOUND_EVENT, &bytes);
    }
    let block_center = feet.map(|v| v.floor() + 0.5);
    let bytes = LevelSoundEvent::world_sound("mob.armor_stand.place", block_center).encode();
    ctx.send_dimension(dimension, packet_id::LEVEL_SOUND_EVENT, &bytes);
}

/// Son d'une pièce posée : celui de son matériau pour ce qui se porte, le son générique pour le
/// bouclier, rien pour le reste (épée : BDS ne joue que « mob.armor_stand.place »).
fn equip_sound(item: &ItemStack) -> Option<&'static str> {
    let name = crate::item_registry::item_name_by_id(item.id)?;
    (crate::armor::wear_slot(item.id).is_some() || name == "minecraft:shield")
        .then(|| crate::player::items::armor_equip_sound(name))
}

/// Hauteur du son d'équipement, en fraction de la taille du porte-armure (BDS : tête 0,85, torse,
/// jambes et main 0,5, pieds 0).
fn equip_sound_height(slot: Slot) -> f32 {
    match slot {
        Slot::Armor(SLOT_HEAD) => 0.85,
        Slot::Armor(SLOT_FEET) => 0.0,
        _ => 0.5,
    }
}

fn level_event(ctx: &mut Ctx, dimension: i32, event_id: i32, position: [f32; 3], data: i32) {
    let bytes = LevelEvent {
        event_id,
        position,
        event_data: data,
    }
    .encode();
    ctx.send_dimension(dimension, packet_id::LEVEL_EVENT, &bytes);
}

/// Coup du joueur `addr` sur le porte-armure `target`.
pub fn hit(ctx: &mut Ctx, addr: SocketAddr, target: u64) {
    let creative = !ctx.survival(addr);
    let Some(mob) = ctx.mobs.get_mut(target) else {
        return;
    };
    let (dimension, feet) = (mob.base.dimension, mob.base.position);
    if creative {
        level_event(
            ctx,
            dimension,
            LevelEvent::PARTICLE_ARMOR_STAND_DESTROY,
            feet,
            1,
        );
        level_event(ctx, dimension, LevelEvent::SOUND_ARMOR_STAND_BREAK, feet, 0);
        super::objects::destroy(ctx, target, false);
        return;
    }
    let breaks = mob.state.hurt_ticks >= HURT_TICKS - BREAK_WINDOW;
    if !breaks {
        let s = &mut mob.state;
        s.hurt_ticks = HURT_TICKS;
        // Le sens de la secousse alterne d'un coup à l'autre (BDS : −1 au premier).
        s.hurt_direction = if s.hurt_direction == 1 { -1 } else { 1 };
        s.integrity = HIT_INTEGRITY;
    }
    level_event(ctx, dimension, LevelEvent::SOUND_ARMOR_STAND_HIT, feet, 0);
    if !breaks {
        return;
    }
    level_event(
        ctx,
        dimension,
        LevelEvent::PARTICLE_ARMOR_STAND_DESTROY,
        feet,
        1,
    );
    level_event(ctx, dimension, LevelEvent::SOUND_ARMOR_STAND_BREAK, feet, 0);
    let equipment = ctx
        .mobs
        .get_mut(target)
        .map(|m| std::mem::take(&mut m.equipment))
        .unwrap_or_default();
    super::objects::destroy(ctx, target, true);
    if !ctx.rule("doEntityDrops") {
        return;
    }
    let at = [feet[0], feet[1] + DROP_HEIGHT, feet[2]];
    // Ordre de BDS : casque, plastron, puis la main.
    // shortcut: tout tombe au même point ; BDS éparpille l'équipement dans le porte-armure (trois relevés), loi à mesurer sur plus de casses
    let pieces = equipment
        .armor
        .into_iter()
        .chain([equipment.mainhand, equipment.offhand])
        .flatten();
    for item in pieces {
        ctx.drop_item(dimension, at, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(name: &str, count: u16) -> ItemStack {
        ItemStack {
            id: crate::item_registry::network_id(name).unwrap(),
            count,
            ..ItemStack::AIR
        }
    }

    #[test]
    fn empty_hand_takes_the_piece_at_the_click_height() {
        let mut eq = Equipment::default();
        eq.armor[SLOT_HEAD] = Some(stack("minecraft:iron_helmet", 1));
        eq.armor[SLOT_CHEST] = Some(stack("minecraft:diamond_chestplate", 1));
        eq.mainhand = Some(stack("minecraft:iron_sword", 1));
        // BDS : 1,75 → casque ; 1,1 → l'épée, pas le plastron ; 0,6 → jambières absentes, rien.
        assert_eq!(clicked_slot(1.75, &eq), Some(Slot::Armor(SLOT_HEAD)));
        assert_eq!(clicked_slot(1.1, &eq), Some(Slot::MainHand));
        assert_eq!(clicked_slot(0.6, &eq), None);
        eq.mainhand = None;
        assert_eq!(clicked_slot(1.1, &eq), Some(Slot::Armor(SLOT_CHEST)));
        // L'autre main ne se reprend pas (BDS : bouclier seul, clic à 1,0 : rien).
        eq.offhand = Some(stack("minecraft:shield", 1));
        eq.armor[SLOT_CHEST] = None;
        assert_eq!(clicked_slot(1.0, &eq), None);
        let taken = swap(&mut eq, Slot::Armor(SLOT_HEAD), &ItemStack::AIR, false);
        assert_eq!(
            taken,
            Swap::Done {
                hand: Some(stack("minecraft:iron_helmet", 1))
            }
        );
        assert!(eq.armor[SLOT_HEAD].is_none());
    }

    #[test]
    fn items_go_to_their_slot_and_stacks_give_one() {
        assert_eq!(
            item_slot(&stack("minecraft:iron_helmet", 1)),
            Slot::Armor(SLOT_HEAD)
        );
        assert_eq!(item_slot(&stack("minecraft:iron_sword", 1)), Slot::MainHand);
        // BDS : le bouclier va dans la main (Java le met dans l'autre main), avec le son générique ;
        // la citrouille va sur la tête, l'épée ne fait pas de son.
        assert_eq!(item_slot(&stack("minecraft:shield", 1)), Slot::MainHand);
        assert_eq!(
            item_slot(&stack("minecraft:carved_pumpkin", 1)),
            Slot::Armor(SLOT_HEAD)
        );
        assert_eq!(
            equip_sound(&stack("minecraft:shield", 1)),
            Some("armor.equip_generic")
        );
        assert_eq!(
            equip_sound(&stack("minecraft:golden_boots", 1)),
            Some("armor.equip_gold")
        );
        assert_eq!(equip_sound(&stack("minecraft:iron_sword", 1)), None);
        let mut eq = Equipment::default();
        let held = stack("minecraft:stick", 5);
        assert_eq!(
            swap(&mut eq, Slot::MainHand, &held, false),
            Swap::Done {
                hand: Some(stack("minecraft:stick", 4))
            }
        );
        // Emplacement pris et pile en main : refusé.
        assert_eq!(swap(&mut eq, Slot::MainHand, &held, false), Swap::Refused);
        // Créatif : copie sur un emplacement vide, la main garde son objet.
        assert_eq!(
            swap(&mut eq, Slot::Armor(SLOT_HEAD), &held, true),
            Swap::Done { hand: None }
        );
    }
}
