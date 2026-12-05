//! Œil de l'Ender lancé (`minecraft:eye_of_ender_signal`). PMMP n'en a pas : comportement lu dans BDS 1.26.52.3
//! (`EnderEyeItem::use`, `EyeOfEnder::signalTo`, son tick et sa fin) et vérifié sur des relevés de BDS 1.26.66.1.
//!
//! L'œil part de la tête du joueur, 0,5 bloc plus loin sur chaque axe. Sa cible est à 12 blocs dans la direction
//! du fort le plus proche et 8 blocs plus haut, ou le fort lui-même s'il est à 12 blocs ou moins. L'œil traverse
//! les blocs. Après 80 ticks il disparaît : quatre fois sur cinq il redevient un objet, sinon il se brise.

use mc_rs_proto::packets::packet_id;
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue};
use mc_rs_proto::packets::world::LevelEvent;

use super::meta;
use crate::entity::EntityBase;
use crate::mob_network::{self, NetState};
use crate::player::world::World;
use crate::world::worldgen::ore_features::{mce_cos, mce_sin};

/// Identifiant de l'entité.
pub const ACTOR_TYPE: &str = "minecraft:eye_of_ender_signal";
/// Ticks de vol : l'œil disparaît au tick qui suit le 80ᵉ.
const LIFETIME: u32 = 80;
/// Au-delà de cette distance horizontale, l'œil vise un point à cette distance dans la direction du fort.
const SIGNAL_REACH: f32 = 12.0;
/// Hauteur de la cible au-dessus du point de départ quand le fort est loin.
const SIGNAL_RISE: f32 = 8.0;
/// Hauteur visée quand le fort est à moins de 12 blocs.
// shortcut: BDS vise la pièce de départ du fort, que mc-rs ne génère pas ; 32 est la hauteur relevée sur le fort
// (-878, -1438) de la graine 4817747595384169343, à remplacer par celle de la pièce quand les forts seront générés
const STRONGHOLD_Y: f32 = 32.0;
/// Distance (pieds du joueur le plus proche) sous laquelle BDS annonce `Ticks` = 0 dans MoveActorDelta.
// shortcut: seuil relevé entre 11,3 et 11,96 blocs sur un seul lancer, pris au milieu, à affiner par un relevé
// dédié
const NO_INTERPOLATION_DISTANCE: f32 = 11.6;
/// `180 / π` en simple précision, la constante de BDS.
const DEGREES: f32 = 57.295_776;
/// LevelEvent envoyé avec les particules quand l'œil se brise (gophertunnel le nomme `SoundItemFrameBreak`).
const SOUND_EYE_SHATTER: i32 = 1041;
/// Donnée des particules de l'œil brisé.
const SHATTER_PARTICLE_DATA: i32 = 10;

/// Un œil en vol.
#[derive(Clone)]
pub struct EnderEye {
    base: EntityBase,
    motion: [f32; 3],
    target: [f32; 3],
    life: u32,
    /// L'œil redevient un objet à la fin (BDS : `nextInt(5) > 0` sur l'aléa du monde).
    survives: bool,
    /// L'objet lancé, rendu s'il survit.
    item: ItemStack,
    net: NetState,
    pub despawn: bool,
}

impl std::fmt::Debug for EnderEye {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnderEye")
            .field("position", &self.base.position)
            .field("target", &self.target)
            .field("life", &self.life)
            .finish()
    }
}

/// Ce que l'œil laisse à sa disparition.
#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    /// L'objet lancé, en cette position.
    Drop(ItemStack, [f32; 3]),
    /// Particules et son de l'œil brisé en cette position.
    Shatter([f32; 3]),
}

/// `fmod(v + 180, 360)` ramené dans [-180, 180[, comme le tick de BDS.
fn wrap_degrees(v: f32) -> f32 {
    let mut r = (v + 180.0) % 360.0;
    if r < 0.0 {
        r += 360.0;
    }
    r - 180.0
}

impl EnderEye {
    /// Œil `item` lancé depuis la tête `eyes` d'un joueur, vers le fort `stronghold` (bloc `x`, `z` de
    /// `/locate`).
    pub fn new(
        item: ItemStack,
        eyes: [f32; 3],
        stronghold: (i32, i32),
        dimension: i32,
        survives: bool,
    ) -> Self {
        let position = [eyes[0] + 0.5, eyes[1] + 0.5, eyes[2] + 0.5];
        let mut base =
            EntityBase::new(ACTOR_TYPE, ACTOR_TYPE, "", position, Vec::new(), metadata());
        base.dimension = dimension;
        // `EyeOfEnder::signalTo`.
        let (sx, sz) = (stronghold.0 as f32, stronghold.1 as f32);
        let (dx, dz) = (sx - position[0], sz - position[2]);
        let distance = (dx * dx + dz * dz).sqrt();
        let target = if distance > SIGNAL_REACH {
            [
                dx / distance * SIGNAL_REACH + position[0],
                position[1] + SIGNAL_RISE,
                dz / distance * SIGNAL_REACH + position[2],
            ]
        } else {
            [sx, STRONGHOLD_Y, sz]
        };
        let mut net = NetState::default();
        // L'AddActor porte l'état de départ : le premier MoveActorDelta n'envoie que ce qui a changé depuis.
        let _ = mob_network::next_delta(&base, &mut net, 1);
        Self {
            base,
            motion: [0.0; 3],
            target,
            life: 0,
            survives,
            item,
            net,
            despawn: false,
        }
    }

    pub fn dimension(&self) -> i32 {
        self.base.dimension
    }

    pub fn position(&self) -> [f32; 3] {
        self.base.position
    }

    /// Un tick de jeu (BDS : le déplacement, puis l'orientation tirée du mouvement, puis le nouveau mouvement).
    /// Renvoie ce que l'œil laisse quand il disparaît.
    pub fn update(&mut self) -> Option<Ending> {
        let pos = &mut self.base.position;
        for (p, m) in pos.iter_mut().zip(self.motion) {
            *p += m;
        }
        let [mx, my, mz] = self.motion;
        // BDS tire le tangage de (y, z) et le lacet de (x, z) ; l'orientation ne rattrape que 20 % de l'écart.
        let pitch = my.atan2(mz) * DEGREES;
        let yaw = mx.atan2(mz) * DEGREES;
        self.base.pitch += wrap_degrees(pitch - self.base.pitch) * 0.2;
        self.base.yaw += wrap_degrees(yaw - self.base.yaw) * 0.2;

        let pos = self.base.position;
        let (dx, dz) = (self.target[0] - pos[0], self.target[2] - pos[2]);
        let speed_now = (mx * mx + mz * mz).sqrt();
        let distance = (dx * dx + dz * dz).sqrt();
        let angle = dz.atan2(dx);
        let mut speed = speed_now + (distance - speed_now) * 0.0025;
        let mut vertical = my;
        if distance < 1.0 {
            speed *= 0.8;
            vertical *= 0.8;
        }
        let sign = if pos[1] < self.target[1] { 1.0 } else { -1.0 };
        self.motion = [
            mce_cos(angle) * speed,
            vertical + (sign - vertical) * 0.015,
            mce_sin(angle) * speed,
        ];

        self.life += 1;
        if self.life <= LIFETIME {
            return None;
        }
        self.despawn = true;
        Some(if self.survives {
            Ending::Drop(self.item.clone(), pos)
        } else {
            Ending::Shatter(pos)
        })
    }

    /// Diffuse l'œil à ceux qui le voient : apparition, MoveActorDelta à chaque tick où il bouge, disparition.
    pub fn sync(&mut self, world: &mut World) {
        let dimension = self.base.dimension;
        let nearest = world
            .connections
            .values()
            .filter(|c| c.is_in_game() && c.current_dimension == dimension)
            .map(|c| {
                let feet = c.feet_position();
                (0..3)
                    .map(|i| (feet[i] - self.base.position[i]).powi(2))
                    .sum::<f32>()
                    .sqrt()
            })
            .fold(f32::MAX, f32::min);
        let mut packets = Vec::new();
        if !self.despawn {
            let interval = mob_network::update_interval(nearest);
            if let Some(mut delta) = mob_network::next_delta(&self.base, &mut self.net, interval) {
                if nearest < NO_INTERPOLATION_DISTANCE {
                    delta.ticks = 0;
                }
                packets.push((packet_id::MOVE_ACTOR_DELTA, delta.encode()));
            }
        }
        let base = &self.base;
        super::sync_entity(
            world,
            base.entity_unique_id,
            dimension,
            base.position,
            self.despawn,
            &packets,
            || base.add_actor_packet(),
        );
    }

    /// Ce que l'œil laisse : l'objet, ou les particules et le son de l'œil brisé.
    pub fn end(world: &mut World, dimension: i32, ending: Ending) {
        match ending {
            Ending::Drop(item, position) => super::drop_item(world, dimension, position, item),
            Ending::Shatter(position) => {
                for (event_id, event_data) in [
                    (LevelEvent::PARTICLE_EYE_DESPAWN, SHATTER_PARTICLE_DATA),
                    (SOUND_EYE_SHATTER, 0),
                ] {
                    let payload = LevelEvent {
                        event_id,
                        position,
                        event_data,
                    }
                    .encode();
                    super::broadcast_near(
                        world,
                        dimension,
                        position,
                        packet_id::LEVEL_EVENT,
                        &payload,
                    );
                }
            }
        }
    }
}

/// Métadonnées de l'AddActor : drapeaux et boîte de collision de BDS.
// shortcut: BDS envoie 61 métadonnées (air, couleurs, données du joueur…), mc-rs ces trois-là ; à reprendre quand
// `mob_metadata_bds.json` couvrira les entités non vivantes
fn metadata() -> Vec<(u32, u32, MetadataValue)> {
    vec![
        (
            meta::FLAGS,
            meta::TYPE_LONG,
            MetadataValue::Long(entity_flags::HAS_COLLISION | entity_flags::HAS_GRAVITY),
        ),
        (
            meta::BOUNDING_BOX_WIDTH,
            meta::TYPE_FLOAT,
            MetadataValue::Float(0.25),
        ),
        (
            meta::BOUNDING_BOX_HEIGHT,
            meta::TYPE_FLOAT,
            MetadataValue::Float(0.25),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lancer relevé sur BDS 1.26.66.1 : joueur en (0,5, 120, 0,5), regard vers +z, fort le plus proche en
    /// (-878, -1438). Positions des MoveActorDelta n° 0, 1, 10, 40 et 69 (le premier suit le 2ᵉ tick), puis
    /// position des particules de l'œil brisé. Calculé en simple précision comme BDS, l'écart reste sous 1e-3 bloc
    /// (7,4e-4 au pire sur les 79 MoveActorDelta, près de la cible où la direction change vite).
    #[test]
    fn flight_matches_bds() {
        let mut eye = EnderEye::new(
            ItemStack::AIR,
            [0.5, 121.620_01, 0.5],
            (-878, -1438),
            0,
            false,
        );
        assert_eq!(eye.position(), [1.0, 122.120_01, 1.0]);
        let expected: [(usize, [f32; 3]); 5] = [
            (0, [0.984_362_84, 122.135_01, 0.974_397_66]),
            (1, [0.953_166_7, 122.164_79, 0.923_321]),
            (10, [0.003_911_45, 123.062_13, -0.630_869_8]),
            (40, [-5.276_113, 129.972_64, -9.275_362]),
            (69, [-5.255_385, 130.121_83, -9.240_613]),
        ];
        let mut positions = Vec::new();
        let mut ending = None;
        for _ in 0..90 {
            if let Some(end) = eye.update() {
                ending = Some(end);
                break;
            }
            positions.push(eye.position());
        }
        assert_eq!(positions.len(), 80, "l'œil disparaît au 81ᵉ tick");
        for (delta, want) in expected {
            let got = positions[delta + 1];
            for i in 0..3 {
                assert!(
                    (got[i] - want[i]).abs() < 1.0e-3,
                    "delta {delta} : {got:?}, attendu {want:?}"
                );
            }
        }
        let Some(Ending::Shatter(at)) = ending else {
            panic!("l'œil devait se briser : {ending:?}");
        };
        let want = [-5.255_384_4, 130.121_86, -9.240_613];
        for i in 0..3 {
            assert!((at[i] - want[i]).abs() < 1.0e-3, "{at:?}");
        }
    }

    /// Orientation des premiers MoveActorDelta du même lancer, en octets d'angle (BDS tronque vers zéro).
    #[test]
    fn rotation_follows_motion() {
        let mut eye = EnderEye::new(
            ItemStack::AIR,
            [0.5, 121.620_01, 0.5],
            (-878, -1438),
            0,
            true,
        );
        eye.update();
        eye.update();
        assert!((eye.base.pitch - 29.53).abs() < 1.41, "{}", eye.base.pitch);
        assert!((eye.base.yaw + 29.53).abs() < 1.41, "{}", eye.base.yaw);
        eye.update();
        assert!((eye.base.pitch - 53.44).abs() < 1.41, "{}", eye.base.pitch);
        assert!((eye.base.yaw + 53.44).abs() < 1.41, "{}", eye.base.yaw);
    }

    #[test]
    fn near_stronghold_aims_at_it() {
        let eye = EnderEye::new(
            ItemStack::AIR,
            [-871.5, 41.62, -1437.5],
            (-878, -1438),
            0,
            true,
        );
        assert_eq!(eye.target, [-878.0, STRONGHOLD_Y, -1438.0]);
        let far = EnderEye::new(ItemStack::AIR, [0.5, 121.62, 0.5], (-878, -1438), 0, true);
        assert!((far.target[1] - 130.12).abs() < 1.0e-3);
    }
}
