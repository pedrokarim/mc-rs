//! Sauvegarde d'un mob (et d'un bateau, d'un wagonnet, d'un porte-armure) dans le monde : NBT de l'acteur aux
//! noms de BDS 1.26.66.1, relevés sur ses sauvegardes (`entity_storage`).
//!
//! Champs communs : `identifier`, `UniqueID`, `Pos` (position réseau : pieds + 0,375 pour un bateau, + 0,35
//! pour un wagonnet), `Rotation` (lacet, tangage), `Motion`, `OnGround`, `Tags`, `CustomName`. Mobs et
//! porte-armure : `Attributes`, `Air`, `Armor` (tête, torse, jambes, pieds, corps), `Mainhand`, `Offhand`,
//! `ActiveEffects`, `NaturalSpawn` et `Surface` (mob du spawner naturel), `Persistent` (mob invoqué, né, posé
//! par une structure, ou mob naturel qui ne disparaîtra plus), `OwnerNew`, `LeasherID`, `Sitting`, `IsTamed`,
//! `IsBaby` et `Age`, `InLove`, `BreedCooldown`, `LoveCause`, `Saddled`, `Chested`, `ChestItems`, `Color`,
//! `Sheared`, `Variant` et `MarkVariant` (omis à 0, comme BDS), `Size` du slime, `Temper` du cheval sauvage,
//! `properties`, `LinksTag` (passagers), et pour le villageois `PreferredProfession`, `TradeTier`,
//! `TradeExperience`, `Offers`.
//!
//! Module enfant de `mob_entities` pour lire l'état interne du mob.

use mc_rs_nbt::{NbtCompound, NbtTag};
use mc_rs_proto::packets::player::{entity_flags, ItemStack, MetadataValue};

use super::{MobEntity, MobKind, BABY_GROW_TICKS};
use crate::entity_interact::state::{self, keys, types, Profession};
use crate::entity_storage::keys::qualified_id;
use crate::entity_storage::nbt::{self as n, put};

/// Bateaux et wagonnets : ni attributs, ni équipement, ni `Persistent` dans la sauvegarde de BDS.
fn is_vehicle(kind: MobKind) -> bool {
    crate::entity_interact::objects::is_vehicle(kind)
}

fn horse_like(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::Llama
    )
}

/// Attributs gardés : la vie (`Base` = maximum, `Current` s'il diffère), puis ceux tirés à l'apparition du
/// cheval (vitesse, saut).
/// `HomePos` d'une abeille sans ruche (`i32::MIN` en flottant, relevé dans les sauvegardes de BDS 1.26.70.3).
const NO_HOME: f32 = i32::MIN as f32;
/// Joueur qui a commencé la guérison d'un zombie-villageois.
const CURED_BY: &str = "mcrs:CuredBy";

/// Niveau, expérience et offres d'un villageois relu (`TradeTier`, `TradeExperience`, `Offers`).
fn load_trades(v: &mut state::VillagerData, c: &NbtCompound) {
    v.tier = n::int(c, "TradeTier").unwrap_or(0).clamp(0, 4) as u8;
    v.experience = n::int(c, "TradeExperience").unwrap_or(0);
    if let Some(offers) = n::compound(c, "Offers") {
        v.offers = n::list(offers, "Recipes")
            .iter()
            .filter_map(|r| match r {
                NbtTag::Compound(r) => crate::entity_interact::trading::offer_from_recipe(r),
                _ => None,
            })
            .collect();
        v.generated_tiers = v.offers.iter().map(|o| o.tier + 1).max().unwrap_or(0);
    }
}

/// Remises de guérison d'un villageois (clés 114 et 115), gardées par BDS sous `LowTierCuredDiscount` et
/// `HighTierCuredDiscount`.
const CURED_KEYS: [u32; 2] = [
    crate::zombification::LOW_TIER_CURED_DISCOUNT_KEY,
    crate::zombification::HIGH_TIER_CURED_DISCOUNT_KEY,
];

const SAVED_ATTRIBUTES: [&str; 3] = [
    "minecraft:health",
    "minecraft:movement",
    "minecraft:horse.jump_strength",
];

/// Objet en main donné par un joueur (allay qui a un propriétaire).
fn given_by_player(mob: &MobEntity) -> bool {
    mob.kind == MobKind::Allay && mob.state.owner.is_some() && mob.equipment.mainhand.is_some()
}

impl MobEntity {
    /// Le mob est sauvegardé avec le monde (le dragon de l'End est géré par le combat, à part).
    pub(crate) fn saved_with_world(&self) -> bool {
        self.kind != MobKind::EnderDragon && (is_vehicle(self.kind) || self.health() > 0.0)
    }

    /// NBT de l'acteur pour la sauvegarde, au démarrage `start` du monde.
    pub(crate) fn save_nbt(&self, start: u32) -> NbtCompound {
        let mut c = NbtCompound::new();
        let base = &self.base;
        put(
            &mut c,
            "identifier",
            NbtTag::String(self.kind.actor_type().to_string()),
        );
        put(
            &mut c,
            "UniqueID",
            NbtTag::Long(qualified_id(start, base.entity_unique_id)),
        );
        put(&mut c, "Pos", n::float_list(&base.network_position()));
        put(&mut c, "Rotation", n::float_list(&[base.yaw, base.pitch]));
        put(&mut c, "Motion", n::float_list(&base.velocity));
        put(&mut c, "OnGround", NbtTag::Byte(i8::from(base.on_ground)));
        if self.kind == MobKind::Bat {
            put(
                &mut c,
                "BatFlags",
                NbtTag::Byte(i8::from(base.has_entity_flag(entity_flags::RESTING))),
            );
        }
        put(
            &mut c,
            "Tags",
            NbtTag::List(base.tags.iter().cloned().map(NbtTag::String).collect()),
        );
        if let Some(name) = self.name_tag() {
            put(&mut c, "CustomName", NbtTag::String(name));
            put(&mut c, "CustomNameVisible", NbtTag::Byte(1));
        }
        let owner = self.state.owner.map_or(-1, |o| qualified_id(start, o));
        put(&mut c, "OwnerNew", NbtTag::Long(owner));
        put(
            &mut c,
            "Sitting",
            NbtTag::Byte(i8::from(self.state.sitting)),
        );
        self.save_variants(&mut c);
        self.save_links(&mut c, start);
        if self.kind == MobKind::Parrot && self.state.shoulder_owner.is_some() {
            // Perroquet sur une épaule, sauvegardé par BDS 1.26.70.3 (relevé `volants_shoulder`) avec ses groupes :
            // c'est `parrot_riding_player` qui le fait remonter sur l'épaule de son propriétaire au retour.
            const COLORS: [&str; 5] = ["red", "blue", "green", "cyan", "silver"];
            let variant = state::meta_int(&self.base, keys::VARIANT).unwrap_or(0);
            let color = COLORS.get(variant as usize).copied().unwrap_or("red");
            let groups = [
                "+minecraft:parrot".to_owned(),
                format!("+minecraft:parrot_{color}"),
                "+minecraft:parrot_adult".to_owned(),
                "-minecraft:parrot_wild".to_owned(),
                "+minecraft:parrot_tame".to_owned(),
                "-minecraft:parrot_not_riding_player".to_owned(),
                "+minecraft:parrot_riding_player".to_owned(),
            ];
            put(
                &mut c,
                "definitions",
                NbtTag::List(groups.into_iter().map(NbtTag::String).collect()),
            );
        }
        if self.zombie_rider {
            // cx-chevaux-definitions-bds : le groupe du cavalier survit à la descente de selle.
            put(
                &mut c,
                "definitions",
                NbtTag::List(vec![
                    NbtTag::String("+minecraft:zombie".to_owned()),
                    NbtTag::String("+minecraft:zombie_adult".to_owned()),
                    NbtTag::String("+minecraft:zombie_rider".to_owned()),
                ]),
            );
        }
        if let Some(role) = self.state.illager_role {
            // Groupe du capitaine ou du suiveur, rendu au chargement (`crate::raid::captain`).
            put(
                &mut c,
                "definitions",
                NbtTag::List(vec![
                    NbtTag::String(format!("+{}", self.kind.actor_type())),
                    NbtTag::String(format!("+{}", role.component_group())),
                ]),
            );
        }
        if is_vehicle(self.kind) {
            if self.kind == MobKind::HopperMinecart {
                // Les 5 cases aspirées (`hopper_minecart.rs`), sous la clé des autres coffres d'entité.
                // shortcut: clé `ChestItems` supposée comme pour le wagonnet à coffre, sauvegarde de BDS non relevée ;
                // à vérifier sur un monde de BDS avec un wagonnet à entonnoir rempli
                let list = (0..crate::hopper_minecart::SLOTS)
                    .map(|i| {
                        let stack = self
                            .state
                            .chest_items
                            .get(i)
                            .cloned()
                            .unwrap_or(ItemStack::AIR);
                        n::chest_slot(i, &stack)
                    })
                    .collect();
                put(&mut c, "ChestItems", NbtTag::List(list));
            }
            if crate::entity_interact::entity_inventory::is_chest_entity(self.kind) {
                self.save_chest(&mut c);
                if let Some(loot) = &self.state.loot {
                    put(&mut c, "LootTable", NbtTag::String(loot.table.clone()));
                    put(&mut c, "LootTableSeed", NbtTag::Int(loot.seed));
                }
            }
            return c;
        }
        self.save_living(&mut c, start);
        c
    }

    /// `LinksTag` de BDS : un mob passager par siège, `entityID` (son identifiant unique) et `linkID` (le siège).
    /// Les joueurs passagers ne sont pas gardés avec la monture.
    fn save_links(&self, c: &mut NbtCompound, start: u32) {
        let links: Vec<NbtTag> = self
            .state
            .riders
            .iter()
            .enumerate()
            .filter(|(_, u)| !crate::player_registry::is_player_unique(**u))
            .map(|(seat, u)| {
                let mut link = NbtCompound::new();
                put(&mut link, "entityID", NbtTag::Long(qualified_id(start, *u)));
                put(&mut link, "linkID", NbtTag::Int(seat as i32));
                NbtTag::Compound(link)
            })
            .collect();
        if !links.is_empty() {
            put(c, "LinksTag", NbtTag::List(links));
        }
    }

    /// Nom posé par `/summon` ou une étiquette (clé 4).
    fn name_tag(&self) -> Option<String> {
        self.state.custom_name.clone().or_else(|| {
            self.base
                .metadata
                .iter()
                .find_map(|(k, _, v)| match (k, v) {
                    (&keys::NAME, MetadataValue::String(s)) if !s.is_empty() => Some(s.clone()),
                    _ => None,
                })
        })
    }

    fn save_variants(&self, c: &mut NbtCompound) {
        for (key, name) in [
            (keys::VARIANT, "Variant"),
            (keys::MARK_VARIANT, "MarkVariant"),
            (keys::SKIN_ID, "SkinID"),
            (CURED_KEYS[0], "LowTierCuredDiscount"),
            (CURED_KEYS[1], "HighTierCuredDiscount"),
        ] {
            if let Some(v) = state::meta_int(&self.base, key).filter(|v| *v != 0) {
                put(c, name, NbtTag::Int(v));
            }
        }
        if self.slime_size > 0 {
            put(c, "Size", NbtTag::Byte(self.slime_size as i8));
        }
        if self.kind == MobKind::Bee {
            // BDS écrit toujours `HomePos`, à -2 147 483 648 sur les trois axes quand l'abeille n'a pas de ruche.
            let home = self
                .state
                .hive
                .map_or([NO_HOME; 3], |hive| hive.map(|axis| axis as f32));
            put(c, "HomePos", n::float_list(&home));
            put(c, "HomeDimensionId", NbtTag::Int(self.base.dimension));
        }
    }

    fn save_living(&self, c: &mut NbtCompound, start: u32) {
        // BDS 1.26.66.1 : `NaturalSpawn` pour un mob du spawner naturel, `Surface` 1 s'il vient du passage de
        // surface (absent sinon, relevé sous un plafond de pierre), `Persistent` 1 pour tout mob qui ne doit
        // pas disparaître, naturel compris une fois nommé ou après avoir ramassé un objet.
        if let Some(place) = self.natural {
            put(c, "NaturalSpawn", NbtTag::Byte(1));
            if place == crate::mob_spawner::SpawnPlace::Surface {
                put(c, "Surface", NbtTag::Byte(1));
            }
        }
        if (self.natural.is_none() && !self.zombie_rider)
            || self.state.persistent(self.kind)
            || self.persistence_required
        {
            put(c, "Persistent", NbtTag::Byte(1));
        }
        let attributes = self
            .base
            .attributes
            .iter()
            .filter(|a| SAVED_ATTRIBUTES.contains(&a.name.as_str()))
            .map(|a| {
                let mut t = NbtCompound::new();
                put(&mut t, "Name", NbtTag::String(a.name.clone()));
                if a.name == "minecraft:health" {
                    put(&mut t, "Base", NbtTag::Float(a.max));
                    if a.current != a.max {
                        put(&mut t, "Current", NbtTag::Float(a.current));
                    }
                    put(&mut t, "DefaultMax", NbtTag::Float(a.max));
                } else {
                    put(&mut t, "Base", NbtTag::Float(a.current));
                    put(&mut t, "DefaultMax", NbtTag::Float(a.max));
                }
                put(&mut t, "DefaultMin", NbtTag::Float(a.min));
                NbtTag::Compound(t)
            })
            .collect();
        put(c, "Attributes", NbtTag::List(attributes));
        put(c, "Air", NbtTag::Short(self.air));
        if self.kind == MobKind::Allay {
            // Réserve de l'allay (`minecraft:inventory` d'une case) : sauvegarde de BDS 1.26.70.3, la case est
            // écrite même vide.
            let stack = self
                .state
                .chest_items
                .first()
                .cloned()
                .unwrap_or(ItemStack::AIR);
            put(
                c,
                "ChestItems",
                NbtTag::List(vec![n::chest_slot(0, &stack)]),
            );
        }
        let eq = &self.equipment;
        let armor = eq
            .armor
            .iter()
            .map(|a| n::slot(a.as_ref()))
            .chain([n::slot(eq.body.as_ref())])
            .collect();
        put(c, "Armor", NbtTag::List(armor));
        let mut mainhand = n::slot(eq.mainhand.as_ref());
        if let (NbtTag::Compound(item), true) = (&mut mainhand, given_by_player(self)) {
            // Objet donné par le joueur à l'allay : BDS 1.26.70.3 le marque ramassé (relevé `volants_allay2`).
            put(item, "WasPickedUp", NbtTag::Byte(1));
        }
        put(c, "Mainhand", NbtTag::List(vec![mainhand]));
        put(
            c,
            "Offhand",
            NbtTag::List(vec![n::slot(eq.offhand.as_ref())]),
        );
        let effects: Vec<NbtTag> = self
            .effects
            .all()
            .iter()
            .map(|e| {
                let mut t = NbtCompound::new();
                put(&mut t, "Id", NbtTag::Byte(e.kind.id() as i8));
                put(&mut t, "Amplifier", NbtTag::Byte(e.amplifier as i8));
                put(&mut t, "Ambient", NbtTag::Byte(i8::from(e.ambient)));
                put(&mut t, "ShowParticles", NbtTag::Byte(i8::from(e.visible)));
                put(&mut t, "DisplayOnScreenTextureAnimation", NbtTag::Byte(0));
                for name in ["Duration", "DurationEasy", "DurationNormal", "DurationHard"] {
                    put(&mut t, name, NbtTag::Int(e.duration_ticks));
                }
                NbtTag::Compound(t)
            })
            .collect();
        if !effects.is_empty() {
            put(c, "ActiveEffects", NbtTag::List(effects));
        }
        let s = &self.state;
        let leasher = s.leash_holder.map_or(-1, |h| qualified_id(start, h));
        put(c, "LeasherID", NbtTag::Long(leasher));
        if s.owner.is_some() {
            put(c, "IsTamed", NbtTag::Byte(1));
        }
        if self.baby {
            put(c, "IsBaby", NbtTag::Byte(1));
            put(
                c,
                "Age",
                NbtTag::Int(self.baby_age as i32 - BABY_GROW_TICKS as i32),
            );
            put(c, "GrowthPaused", NbtTag::Byte(0));
        }
        if self.kind.is_breedable() {
            put(c, "InLove", NbtTag::Int(self.in_love as i32));
            put(c, "BreedCooldown", NbtTag::Int(self.breed_cooldown as i32));
            let cause = s.love_cause.map_or(0, |p| qualified_id(start, p));
            put(c, "LoveCause", NbtTag::Long(cause));
        }
        if s.saddled {
            put(c, "Saddled", NbtTag::Byte(1));
        }
        if s.chested {
            put(c, "Chested", NbtTag::Byte(1));
        }
        if s.color != 0 {
            put(c, "Color", NbtTag::Byte(s.color as i8));
        }
        if self.sheared {
            put(c, "Sheared", NbtTag::Byte(1));
        }
        if horse_like(self.kind) {
            self.save_chest(c);
            if s.owner.is_none() && s.temper > 0 {
                put(c, "Temper", NbtTag::Int(s.temper as i32));
            }
        }
        // Le zombie-villageois garde le métier, le niveau et les offres du villageois qu'il était.
        if let Some(v) = s.villager.as_ref().or(s.former_villager.as_deref()) {
            if let Some(name) = profession_name(v.profession) {
                put(c, "PreferredProfession", NbtTag::String(name.to_string()));
            }
            put(c, "TradeTier", NbtTag::Int(i32::from(v.tier)));
            put(c, "TradeExperience", NbtTag::Int(v.experience));
            let mut offers = NbtCompound::new();
            put(
                &mut offers,
                "Recipes",
                NbtTag::List(crate::entity_interact::trading::recipe_tags(
                    v,
                    false,
                    crate::entity_interact::trading::Pricing::default(),
                )),
            );
            put(c, "Offers", NbtTag::Compound(offers));
        }
        if let Some(cure) = &s.cure {
            // Clé propre à mc-rs : BDS 1.26.70.3 finit la guérison dès le rechargement du monde
            // (`villages-explo/guerison-redemarrage`), seul le joueur qui l'a commencée reste à garder.
            put(c, CURED_BY, NbtTag::Long(cure.by));
        }
        if let Some(properties) = save_properties(self.kind.actor_type(), &self.base.properties) {
            put(c, "properties", NbtTag::Compound(properties));
        }
    }

    /// `ChestItems` : la fenêtre de l'entité case par case. BDS garde l'armure du cheval dans `Armor` (la
    /// case 1 de son `ChestItems` reste vide) ; le tapis du lama est aux deux endroits.
    fn save_chest(&self, c: &mut NbtCompound) {
        let mut items = crate::entity_interact::entity_inventory::window_items(self);
        if self.kind == MobKind::Horse {
            if let Some(armor) = items.get_mut(1) {
                *armor = ItemStack::AIR;
            }
        }
        let list = items
            .iter()
            .enumerate()
            .map(|(i, stack)| n::chest_slot(i, stack))
            .collect();
        put(c, "ChestItems", NbtTag::List(list));
    }

    /// Mob relu d'une sauvegarde (de mc-rs ou de BDS), dans la dimension `dimension`, avec un nouvel
    /// identifiant. `None` pour un type que mc-rs ne connaît pas.
    pub(crate) fn load_nbt(c: &NbtCompound, dimension: i32) -> Option<MobEntity> {
        let kind = MobKind::parse(n::string(c, "identifier")?)?;
        let pos = n::floats::<3>(c, "Pos")?;
        let mut mob = if n::flag(c, "IsBaby") {
            MobEntity::spawn_baby(kind, pos)
        } else {
            MobEntity::spawn(kind, pos)
        };
        let base = &mut mob.base;
        base.position[1] -= base.network_y_offset;
        base.dimension = dimension;
        if let Some([yaw, pitch]) = n::floats::<2>(c, "Rotation") {
            (base.yaw, base.head_yaw, base.body_yaw, base.pitch) = (yaw, yaw, yaw, pitch);
        }
        if let Some(motion) = n::floats::<3>(c, "Motion") {
            base.velocity = motion;
        }
        base.on_ground = n::flag(c, "OnGround");
        if kind == MobKind::Bat {
            base.set_entity_flag(entity_flags::RESTING, n::flag(c, "BatFlags"));
        }
        base.tags = n::list(c, "Tags")
            .iter()
            .filter_map(|t| match t {
                NbtTag::String(s) => Some(s.clone()),
                _ => None,
            })
            .collect();
        if let Some(name) = n::string(c, "CustomName").filter(|s| !s.is_empty()) {
            mob.state.custom_name = Some(name.to_string());
            mob.base.display_name = name.to_string();
            state::set_meta(
                &mut mob.base,
                keys::NAME,
                types::STRING,
                MetadataValue::String(name.to_string()),
            );
            mob.base
                .set_entity_flag(entity_flags::CAN_SHOW_NAMETAG, true);
        }
        mob.load_variants(c);
        if kind == MobKind::HopperMinecart {
            mob.state.chest_items = n::read_chest(c, crate::hopper_minecart::SLOTS, 0);
        }
        if crate::entity_interact::entity_inventory::is_chest_entity(kind) {
            mob.state.chest_items = n::read_chest(
                c,
                crate::entity_interact::entity_inventory::ENTITY_CHEST_SLOTS,
                0,
            );
            mob.state.loot =
                n::string(c, "LootTable").map(|table| crate::block_entities::PendingLoot {
                    table: table.to_string(),
                    seed: n::int(c, "LootTableSeed").unwrap_or(0),
                });
        }
        if !is_vehicle(kind) {
            mob.load_living(c);
        }
        Some(mob)
    }

    fn load_variants(&mut self, c: &NbtCompound) {
        if self.kind.has_sizes() {
            if let Some(size) = n::byte(c, "Size").filter(|s| *s > 0) {
                self.apply_slime_size(size as u8);
            }
        }
        for (key, name) in [
            (keys::VARIANT, "Variant"),
            (keys::MARK_VARIANT, "MarkVariant"),
            (keys::SKIN_ID, "SkinID"),
            (CURED_KEYS[0], "LowTierCuredDiscount"),
            (CURED_KEYS[1], "HighTierCuredDiscount"),
        ] {
            let value = n::int(c, name).unwrap_or(0);
            if state::meta_int(&self.base, key).is_some() || value != 0 {
                state::set_meta(&mut self.base, key, types::INT, MetadataValue::Int(value));
            }
        }
    }

    fn load_living(&mut self, c: &NbtCompound) {
        if crate::raid::captain::has_captains(self.kind) {
            let role = n::list(c, "definitions").iter().find_map(|tag| match tag {
                NbtTag::String(group) => group
                    .strip_prefix('+')
                    .and_then(crate::raid::captain::IllagerRole::from_component_group),
                _ => None,
            });
            if let Some(role) = role {
                crate::raid::captain::restore_role(self, role);
            }
        }
        self.zombie_rider = self.kind == MobKind::Zombie
            && n::list(c, "definitions").iter().any(
                |tag| matches!(tag, NbtTag::String(group) if group == "+minecraft:zombie_rider"),
            );
        self.natural = n::flag(c, "NaturalSpawn").then(|| {
            if n::flag(c, "Surface") {
                crate::mob_spawner::SpawnPlace::Surface
            } else {
                crate::mob_spawner::SpawnPlace::Cave
            }
        });
        self.persistence_required =
            (self.natural.is_some() || self.zombie_rider) && n::flag(c, "Persistent");
        if self.kind == MobKind::Allay {
            self.state.chest_items = n::read_chest(c, 1, 0)
                .into_iter()
                .filter(|item| !item.is_air())
                .collect();
        }
        for tag in n::list(c, "Attributes") {
            let NbtTag::Compound(t) = tag else {
                continue;
            };
            let (Some(name), Some(value)) = (n::string(t, "Name"), n::float(t, "Base")) else {
                continue;
            };
            let Some(a) = self.base.attributes.iter_mut().find(|a| a.name == name) else {
                continue;
            };
            if name == "minecraft:health" {
                a.max = value;
                a.current = n::float(t, "Current").unwrap_or(value).min(value);
            } else if SAVED_ATTRIBUTES.contains(&name) {
                a.current = value;
            }
        }
        if let Some(air) = n::short(c, "Air") {
            self.air = air;
        }
        let armor = n::list(c, "Armor");
        for (i, piece) in self.equipment.armor.iter_mut().enumerate() {
            *piece = n::read_slot(armor.get(i));
        }
        self.equipment.body = n::read_slot(armor.get(4));
        self.equipment.mainhand = n::read_slot(n::list(c, "Mainhand").first());
        self.equipment.offhand = n::read_slot(n::list(c, "Offhand").first());
        let kind = self.kind;
        let s = &mut self.state;
        s.sitting = n::flag(c, "Sitting");
        s.saddled = n::flag(c, "Saddled");
        s.chested = n::flag(c, "Chested");
        if let Some(color) = n::byte(c, "Color") {
            s.color = color as u8;
        }
        if let Some(temper) = n::int(c, "Temper") {
            s.temper = temper.clamp(0, 100) as u32;
        }
        s.love_cause = n::long(c, "LoveCause").filter(|id| *id != 0 && *id != -1);
        s.leash_holder = n::long(c, "LeasherID").filter(|id| *id != -1);
        if horse_like(kind) {
            if self.equipment.body.is_none() {
                // Monde plus ancien (sans `SkipBodySlotUpgrade`) : le corps est dans la case de la fenêtre.
                let slot = usize::from(kind == MobKind::Horse);
                self.equipment.body = n::read_chest(c, slot + 1, 0).pop().filter(|i| !i.is_air());
            }
            if s.chested {
                s.chest_items =
                    n::read_chest(c, crate::entity_interact::entity_inventory::CHEST_SLOTS, 1);
            }
        }
        self.in_love = n::int(c, "InLove").unwrap_or(0).max(0) as u32;
        self.breed_cooldown = n::int(c, "BreedCooldown").unwrap_or(0).max(0) as u32;
        if self.baby {
            let remaining = n::int(c, "Age").map_or(BABY_GROW_TICKS as i32, |a| -a);
            self.baby_age = BABY_GROW_TICKS.saturating_sub(remaining.max(0) as u32);
        }
        self.sheared = n::flag(c, "Sheared");
        if kind == MobKind::Bee {
            self.state.hive = n::floats::<3>(c, "HomePos")
                .filter(|home| home.iter().all(|axis| *axis != NO_HOME))
                .map(|home| home.map(|axis| axis.floor() as i32));
        }
        if let Some(properties) = n::compound(c, "properties") {
            if let Some(p) = load_properties(kind.actor_type(), properties) {
                self.base.properties = p;
            }
        }
        self.load_villager(c);
        self.apply_loaded_flags(c);
        for tag in n::list(c, "ActiveEffects") {
            let NbtTag::Compound(t) = tag else {
                continue;
            };
            let Some(kind) =
                n::byte(t, "Id").and_then(|id| crate::effects::EffectKind::from_id(id as u8))
            else {
                continue;
            };
            let mut effect = crate::effects::EffectInstance::new(
                kind,
                n::int(t, "Duration").unwrap_or(0),
                n::byte(t, "Amplifier").unwrap_or(0) as u8,
            );
            effect.ambient = n::flag(t, "Ambient");
            effect.visible = n::byte(t, "ShowParticles").is_none_or(|v| v != 0);
            if effect.duration_ticks != 0 {
                let _ = crate::mob_effects::add(self, effect);
            }
        }
    }

    /// Zombie-villageois relu : données du villageois qu'il était, s'il en avait, et guérison en cours, qui
    /// finit au premier tick comme chez BDS 1.26.70.3.
    fn load_former_villager(&mut self, c: &NbtCompound) {
        if n::compound(c, "Offers").is_some() {
            let variant = state::meta_int(&self.base, keys::VARIANT).unwrap_or(0);
            let profession = n::string(c, "PreferredProfession")
                .and_then(profession_from_name)
                .unwrap_or_else(|| profession_from_variant(variant));
            let mut data = state::VillagerData::new(profession, false);
            load_trades(&mut data, c);
            self.state.former_villager = Some(Box::new(data));
        }
        if let Some(by) = n::long(c, CURED_BY) {
            self.state.cure = Some(crate::zombification::Cure {
                ticks_left: 1,
                remedy_due: false,
                by,
            });
        }
    }

    fn load_villager(&mut self, c: &NbtCompound) {
        if self.kind == MobKind::ZombieVillager {
            self.load_former_villager(c);
            return;
        }
        let Some(v) = self.state.villager.as_mut() else {
            return;
        };
        let variant = state::meta_int(&self.base, keys::VARIANT).unwrap_or(0);
        v.profession = n::string(c, "PreferredProfession")
            .and_then(profession_from_name)
            .unwrap_or_else(|| profession_from_variant(variant));
        load_trades(v, c);
        let (profession, tier, experience) = (v.profession, v.tier, v.experience);
        if v.wandering {
            state::set_meta(
                &mut self.base,
                keys::VARIANT,
                types::INT,
                MetadataValue::Int(profession as i32),
            );
        } else {
            // Variante, niveau maximal (clé 102) et partenaire (clé 68) comme à l'apparition.
            crate::entity_interact::villager_life::set_profession(self, profession);
        }
        state::set_meta(
            &mut self.base,
            keys::TRADE_TIER,
            types::INT,
            MetadataValue::Int(i32::from(tier)),
        );
        state::set_meta(
            &mut self.base,
            keys::TRADE_EXPERIENCE,
            types::INT,
            MetadataValue::Int(experience),
        );
    }

    /// Drapeaux et métadonnées qui suivent l'état relu : apprivoisé, assis, selle, coffre, laine, laisse,
    /// couleur.
    fn apply_loaded_flags(&mut self, c: &NbtCompound) {
        // Propriétaire et porteur de laisse : identifiant unique du joueur, gardé dans sa sauvegarde comme chez
        // BDS (`player_registry::set_player_unique_id`), donc le même après un redémarrage.
        // Animal apprivoisé sans propriétaire (`/summon … minecraft:on_tame` chez BDS : `IsTamed` 1 et
        // `OwnerNew` −1) : propriétaire −1, qui ne désigne aucun joueur.
        let owner = n::long(c, "OwnerNew")
            .filter(|id| *id != -1)
            .or_else(|| n::flag(c, "IsTamed").then_some(-1));
        if self.kind == MobKind::Allay {
            // L'allay n'est pas apprivoisé : propriétaire (clé 5) et USING_ITEM tant qu'il tient un objet, comme
            // après le don (`entity_interact::allay`).
            let holding = self
                .equipment
                .mainhand
                .as_ref()
                .is_some_and(|i| !i.is_air());
            self.state.owner = owner.filter(|_| holding);
            self.base.set_entity_flag(entity_flags::USING_ITEM, holding);
            crate::entity_interact::state::set_meta(
                &mut self.base,
                crate::entity_interact::state::keys::OWNER,
                crate::entity_interact::state::types::LONG,
                MetadataValue::Long(self.state.owner.unwrap_or(-1)),
            );
        } else if let Some(owner) = owner {
            // `set_tamed` pose le collier rouge du loup : la couleur relue reste celle de la sauvegarde.
            let color = self.state.color;
            crate::entity_interact::animals::set_tamed(self, owner);
            self.state.color = color;
            let riding = n::list(c, "definitions").iter().any(|tag| {
                matches!(tag, NbtTag::String(group) if group == "+minecraft:parrot_riding_player")
            });
            if self.kind == MobKind::Parrot && riding && owner != -1 {
                self.state.shoulder_owner = Some(owner);
            }
        }
        let s = &self.state;
        let flags = [
            (entity_flags::SITTING, s.sitting),
            (entity_flags::SADDLED, s.saddled),
            (entity_flags::CHESTED, s.chested),
            (entity_flags::LEASHED, s.leash_holder.is_some()),
            (entity_flags::SHEARED, self.sheared),
        ];
        for (flag, on) in flags {
            if on {
                self.base.set_entity_flag(flag, true);
            }
        }
        if let Some(holder) = self.state.leash_holder {
            state::set_meta(
                &mut self.base,
                keys::LEASH_HOLDER,
                types::LONG,
                MetadataValue::Long(holder),
            );
        }
        if state::meta_int(&self.base, keys::COLOR).is_some() || self.state.color != 0 {
            state::set_meta(
                &mut self.base,
                keys::COLOR,
                types::BYTE,
                MetadataValue::Byte(self.state.color),
            );
        }
    }
}

/// `properties` de BDS : une valeur par propriété de la définition, nommée (texte pour une énumération,
/// octet pour un booléen, entier sinon).
fn save_properties(
    identifier: &str,
    values: &mc_rs_proto::packets::entity::ActorProperties,
) -> Option<NbtCompound> {
    let set = crate::mob_definitions::properties(identifier)?;
    let mut c = NbtCompound::new();
    for (index, value) in &values.ints {
        let Some(def) = set.list.get(*index as usize) else {
            continue;
        };
        let tag = match def.kind.as_str() {
            "enum" => NbtTag::String(def.values.get(*value as usize)?.clone()),
            "bool" => NbtTag::Byte(*value as i8),
            _ => NbtTag::Int(*value),
        };
        put(&mut c, &def.name, tag);
    }
    (!c.is_empty()).then_some(c)
}

fn load_properties(
    identifier: &str,
    c: &NbtCompound,
) -> Option<mc_rs_proto::packets::entity::ActorProperties> {
    let set = crate::mob_definitions::properties(identifier)?;
    let ints = set
        .list
        .iter()
        .enumerate()
        .map(|(i, def)| {
            let value = match c.get(&def.name) {
                Some(NbtTag::String(s)) => def.values.iter().position(|v| v == s).map(|p| p as i32),
                Some(NbtTag::Byte(b)) => Some(i32::from(*b)),
                Some(NbtTag::Int(v)) => Some(*v),
                _ => None,
            };
            (i as u32, value.unwrap_or(def.default))
        })
        .collect();
    Some(mc_rs_proto::packets::entity::ActorProperties {
        ints,
        floats: Vec::new(),
    })
}

/// Métier écrit par BDS dans `PreferredProfession` (`preferred_profession` des groupes de
/// `villager_v2.json` de 1.26.60) ; le sans-métier et le simplet n'en ont pas.
const PROFESSIONS: [(Profession, &str); 13] = [
    (Profession::Farmer, "farmer"),
    (Profession::Fisherman, "fisherman"),
    (Profession::Shepherd, "shepherd"),
    (Profession::Fletcher, "fletcher"),
    (Profession::Librarian, "librarian"),
    (Profession::Cartographer, "cartographer"),
    (Profession::Cleric, "cleric"),
    (Profession::Armorer, "armorer"),
    (Profession::Weaponsmith, "weaponsmith"),
    (Profession::Toolsmith, "toolsmith"),
    (Profession::Butcher, "butcher"),
    (Profession::Leatherworker, "leatherworker"),
    (Profession::Mason, "mason"),
];

pub(crate) fn profession_name(p: Profession) -> Option<&'static str> {
    PROFESSIONS
        .iter()
        .find(|(q, _)| *q == p)
        .map(|(_, name)| *name)
}

pub(crate) fn profession_from_name(name: &str) -> Option<Profession> {
    PROFESSIONS
        .iter()
        .find(|(_, n)| *n == name)
        .map(|(p, _)| *p)
}

/// Métier d'après la variante (clé 2), qui vaut l'indice du métier.
fn profession_from_variant(variant: i32) -> Profession {
    PROFESSIONS
        .iter()
        .map(|(p, _)| *p)
        .chain([Profession::Nitwit])
        .find(|p| *p as i32 == variant)
        .unwrap_or(Profession::Unskilled)
}
