//! Flèches dans la sauvegarde du monde, aux champs de BDS 1.26.66.1 (relevé : flèche plantée dans le sol,
//! `Pos` en 12,5 −60 5,5 au-dessus du bloc 12 −61 5 qu'elle touche).
//!
//! `StuckToBlockPos` (bloc touché), `OwnerID` et `OwnerNew` (tireur), `player` (ramassable) et `isCreative`
//! (ramassable en créatif seulement), `enchantPunch`, `enchantFlame`, `enchantPower`, `enchantInfinity`,
//! `auxValue` (potion), `HasLeftOwner`, `TargetID`, `mobEffects`.
//!
//! shortcut: une flèche relue n'a plus de tireur (mc-rs le désigne par son identifiant d'exécution, perdu au
//! redémarrage) ; à reprendre si un effet du jeu dépend du tireur d'une flèche plantée.
//! shortcut: tridents, boules de neige et autres projectiles en vol ne sont pas sauvegardés, à faire avec un
//! relevé de leur NBT sur BDS.

use mc_rs_nbt::{NbtCompound, NbtTag};

use super::{to_f32, to_f64, Pickup, Projectile, ProjectileKind, ProjectileManager};
use crate::entity_storage::keys::qualified_id;
use crate::entity_storage::nbt::{self as n, put};

impl Projectile {
    /// Vrai si la sauvegarde du monde écrit ce projectile (une flèche qui n'a pas disparu).
    pub(crate) fn saved_with_world(&self) -> bool {
        self.kind == ProjectileKind::Arrow && !self.despawn
    }

    /// NBT d'une flèche, `None` pour les autres projectiles.
    pub(crate) fn save_nbt(&self, start: u32) -> Option<NbtCompound> {
        if !self.saved_with_world() {
            return None;
        }
        let mut c = n::actor(
            "minecraft:arrow",
            qualified_id(start, self.unique_id),
            to_f32(self.position),
        );
        put(
            &mut c,
            "Rotation",
            n::float_list(&[self.yaw as f32, self.pitch as f32]),
        );
        n::motion(
            &mut c,
            to_f32(self.motion),
            self.on_ground,
            &["+minecraft:arrow"],
        );
        let owner = self.owner.map_or(-1, |o| {
            qualified_id(start, crate::player_registry::unique_id_of(o))
        });
        put(&mut c, "OwnerID", NbtTag::Long(owner));
        put(&mut c, "OwnerNew", NbtTag::Long(owner));
        put(&mut c, "TargetID", NbtTag::Long(-1));
        put(&mut c, "HasLeftOwner", NbtTag::Byte(1));
        if let Some(block) = self.block_hit {
            put(
                &mut c,
                "StuckToBlockPos",
                NbtTag::List(block.iter().map(|v| NbtTag::Int(*v)).collect()),
            );
        }
        // Puissance : la flèche garde ses dégâts, base 2 plus (niveau + 1) / 2.
        let power = if self.damage > 2.0 {
            (2.0 * (self.damage - 2.0) - 1.0).round() as i8
        } else {
            0
        };
        put(&mut c, "auxValue", NbtTag::Byte(0));
        put(
            &mut c,
            "enchantFlame",
            NbtTag::Byte(i8::from(self.fire_ticks > 0)),
        );
        put(&mut c, "enchantInfinity", NbtTag::Byte(0));
        put(&mut c, "enchantPower", NbtTag::Byte(power));
        put(&mut c, "enchantPunch", NbtTag::Byte(self.punch as i8));
        put(
            &mut c,
            "isCreative",
            NbtTag::Byte(i8::from(self.pickup == Pickup::Creative)),
        );
        put(
            &mut c,
            "player",
            NbtTag::Byte(i8::from(self.pickup != Pickup::None)),
        );
        put(&mut c, "mobEffects", NbtTag::List(Vec::new()));
        Some(c)
    }

    /// Flèche relue d'une sauvegarde.
    pub(crate) fn load_arrow(c: &NbtCompound, dimension: i32) -> Option<Projectile> {
        let position = n::floats::<3>(c, "Pos")?;
        let motion = n::floats::<3>(c, "Motion").unwrap_or_default();
        let [yaw, pitch] = n::floats::<2>(c, "Rotation").unwrap_or_default();
        let mut arrow = Projectile::new(
            ProjectileKind::Arrow,
            to_f64(position),
            to_f64(motion),
            yaw,
            pitch,
            0,
            dimension,
        );
        arrow.owner = None;
        arrow.reappears = false;
        arrow.on_ground = n::flag(c, "OnGround");
        arrow.block_hit = match n::list(c, "StuckToBlockPos") {
            [NbtTag::Int(x), NbtTag::Int(y), NbtTag::Int(z)] => Some([*x, *y, *z]),
            _ => None,
        };
        arrow.pickup = if !n::flag(c, "player") {
            Pickup::None
        } else if n::flag(c, "isCreative") {
            Pickup::Creative
        } else {
            Pickup::Any
        };
        arrow.punch = f64::from(n::byte(c, "enchantPunch").unwrap_or(0).max(0));
        let power = n::byte(c, "enchantPower").unwrap_or(0);
        if power > 0 {
            arrow.damage += (f64::from(power) + 1.0) / 2.0;
        }
        if n::flag(c, "enchantFlame") {
            arrow.set_on_fire(100);
        }
        Some(arrow)
    }
}

impl ProjectileManager {
    /// Flèches à sauvegarder : (dimension, pieds, identifiant unique, NBT).
    pub(crate) fn saved_arrows(&self, start: u32) -> Vec<(i32, [f32; 3], i64, NbtCompound)> {
        self.projectiles
            .iter()
            .chain(&self.queued)
            .filter_map(|p| {
                let c = p.save_nbt(start)?;
                Some((p.dimension, to_f32(p.position), p.unique_id, c))
            })
            .collect()
    }

    /// Dimension et pieds des projectiles que la sauvegarde n'écrit pas : ils gardent leur chunk chargé.
    pub(crate) fn unsaved_positions(&self) -> impl Iterator<Item = (i32, [f32; 3])> + '_ {
        self.projectiles
            .iter()
            .chain(&self.queued)
            .filter(|p| !p.saved_with_world())
            .map(|p| (p.dimension, to_f32(p.position)))
    }

    /// Retire les flèches dont `leaving(dimension, pieds)` est vrai et les rend au format de [`Self::saved_arrows`]
    /// (chunk déchargé).
    pub(crate) fn take_saved_arrows(
        &mut self,
        start: u32,
        leaving: impl Fn(i32, [f32; 3]) -> bool,
    ) -> Vec<(i32, [f32; 3], i64, NbtCompound)> {
        let mut out = Vec::new();
        for list in [&mut self.projectiles, &mut self.queued] {
            list.retain(|p| {
                let feet = to_f32(p.position);
                if !leaving(p.dimension, feet) {
                    return true;
                }
                match p.save_nbt(start) {
                    Some(c) => {
                        out.push((p.dimension, feet, p.unique_id, c));
                        false
                    }
                    None => true,
                }
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stuck_arrow_reads_back_stuck() {
        let mut arrow = Projectile::new(
            ProjectileKind::Arrow,
            [12.5, -60.0, 5.5],
            [0.0; 3],
            0.0,
            -90.0,
            7,
            0,
        );
        arrow.on_ground = true;
        arrow.block_hit = Some([12, -61, 5]);
        arrow.punch = 2.0;
        let c = arrow.save_nbt(3).unwrap();
        assert_eq!(n::string(&c, "identifier"), Some("minecraft:arrow"));
        let back = Projectile::load_arrow(&c, 0).unwrap();
        assert_eq!(back.block_hit, Some([12, -61, 5]));
        assert!(back.on_ground);
        assert_eq!(back.pickup, Pickup::Any);
        assert_eq!(back.punch, 2.0);
        assert_eq!(back.position, [12.5, -60.0, 5.5]);
    }
}
