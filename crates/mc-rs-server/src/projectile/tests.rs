use super::*;

#[test]
fn piercing_four_wounds_five_still_targets_in_a_row() {
    // Six cibles immobiles alignées, comme `armes/arbalete-perforation` : Perforation IV en blesse cinq.
    let targets: Vec<Target> = (0..6)
        .map(|i| Target {
            runtime_id: 10 + i,
            bbox: Aabb::of_entity([0.5, 200.0, 3.5 + i as f64], 0.6, 1.9),
            eye: [0.5, 201.6, 3.5 + i as f64],
            is_player: false,
            actor_type: "minecraft:zombie",
        })
        .collect();
    let mut arrow = Projectile::new(
        ProjectileKind::Arrow,
        [0.5, 201.52, 0.5],
        [0.0, 0.0, 3.15],
        0.0,
        0.0,
        1,
        0,
    );
    arrow.crossbow = true;
    arrow.piercing_level = 4;
    let mut cache = crate::block::testing::flat_cache("cx-piercing-row");
    let mut events = Vec::new();
    for _ in 0..8 {
        arrow.update(&mut cache, &targets, false, &mut events);
    }
    let wounded: Vec<u64> = events
        .iter()
        .filter_map(|e| match e {
            Event::Damage { target, .. } => Some(target.runtime_id),
            _ => None,
        })
        .collect();
    assert_eq!(wounded, [10, 11, 12, 13, 14]);
}

#[test]
fn piercing_spends_one_pass_per_impact_and_stops_at_its_limit() {
    let target = |runtime_id, z| Target {
        runtime_id,
        bbox: Aabb::of_entity([0.0, 0.0, z], 0.6, 2.0),
        eye: [0.0, 1.5, z],
        is_player: false,
        actor_type: "minecraft:husk",
    };
    let start = [0.0, 1.5, 0.0];
    let end = [0.0, 1.5, 3.0];
    let search = Aabb::of_entity(start, 2.0, 2.0).add_coord([0.0, 0.0, 3.0]);
    let targets = [target(3, 2.2), target(2, 1.1)];
    let mut arrow = Projectile::new(ProjectileKind::Arrow, start, end, 0.0, 0.0, 1, 0);
    arrow.piercing_level = 1;
    let cache = crate::block::testing::flat_cache("cx-trident-piercing");
    let mut events = Vec::new();
    let Some((HitObject::Entity(first), _)) =
        arrow.first_entity_hit(start, end, search, &targets, &[])
    else {
        panic!("cible proche manquante");
    };
    assert_eq!(first.runtime_id, 2);
    assert!(arrow.on_hit_entity(first, &cache, false, &mut events));
    assert!(!arrow.despawn);
    // Retouchée au tick suivant : ni dégât ni traversée de plus.
    let damages = events.len();
    assert!(arrow.on_hit_entity(first, &cache, false, &mut events));
    assert_eq!(events.len(), damages);
    let Some((HitObject::Entity(second), _)) =
        arrow.first_entity_hit(start, end, search, &targets, &[first.runtime_id])
    else {
        panic!("seconde cible manquante");
    };
    assert_eq!(second.runtime_id, 3);
    assert!(!arrow.on_hit_entity(second, &cache, false, &mut events));
    assert!(arrow.despawn);
    assert_eq!(events.len(), 2);
}

#[test]
fn drag_comes_before_gravity() {
    // `Entity::tryChangeMovement` : y = y × 0,99 − 0,05 pour une flèche.
    let mut p = Projectile::new(
        ProjectileKind::Arrow,
        [0.5, 100.0, 0.5],
        [0.0, 1.0, 0.0],
        0.0,
        0.0,
        1,
        0,
    );
    let friction = 1.0 - p.kind.drag();
    let my = p.motion[1] * friction - p.kind.gravity();
    p.motion[1] = my;
    assert!((p.motion[1] - 0.94).abs() < 1e-12);
}

#[test]
fn arrow_damage_follows_speed() {
    let mut p = Projectile::new(
        ProjectileKind::Arrow,
        [0.0; 3],
        [0.0, 0.0, 3.0],
        0.0,
        0.0,
        1,
        0,
    );
    let mut rng = rand::thread_rng();
    // ceil(3 × ceil(2)) = 6.
    assert_eq!(p.result_damage(&mut rng), 6.0);
    // Puissance V : 2 + 3 = 5 → ceil(3 × 5) = 15.
    p.damage += 3.0;
    assert_eq!(p.result_damage(&mut rng), 15.0);
    // Critique : 15 + [0, 9[.
    p.critical = true;
    let d = p.result_damage(&mut rng);
    assert!((15.0..24.0).contains(&d));
    let snowball = Projectile::new(ProjectileKind::Snowball, [0.0; 3], [0.0; 3], 0.0, 0.0, 1, 0);
    assert_eq!(snowball.result_damage(&mut rng), 0.0);
    let potion = Projectile::new(
        ProjectileKind::SplashPotion,
        [0.0; 3],
        [0.0; 3],
        0.0,
        0.0,
        1,
        0,
    );
    assert_eq!(potion.result_damage(&mut rng), -1.0);
}

#[test]
fn splash_color_mixes_levels() {
    use crate::effects::{EffectInstance, EffectKind};
    assert_eq!(mix_effect_colors(&[]), None);
    // Couleurs de BDS 1.26.66.1 (`special.json`) : potions jetables de poison et de dégâts.
    let poison = mix_effect_colors(&[EffectInstance::new(EffectKind::Poison, 900, 0)]);
    assert_eq!(poison.map(|c| c as i32), Some(-7888029));
    let harming = mix_effect_colors(&[EffectInstance::new(EffectKind::InstantDamage, 1, 0)]);
    assert_eq!(harming.map(|c| c as i32), Some(-5675670));
    // Une seule couleur : elle-même, opaque.
    let c = mix_effect_colors(&[EffectInstance::new(EffectKind::Speed, 100, 0)]).unwrap();
    assert_eq!(c, 0xFF33_EBFF);
    // Niveau II compte deux fois.
    let c = mix_effect_colors(&[
        EffectInstance::new(EffectKind::Speed, 100, 1),
        EffectInstance::new(EffectKind::Poison, 100, 0),
    ])
    .unwrap();
    let expect = |a: u32, b: u32| (2 * a + b) / 3;
    assert_eq!(
        c,
        0xFF00_0000 | expect(51, 135) << 16 | expect(235, 163) << 8 | expect(255, 99)
    );
}

#[test]
fn loyal_trident_comes_back_then_is_handed_over() {
    let mut t = Projectile::new(
        ProjectileKind::Trident,
        [0.0, 64.0, 10.0],
        [0.0; 3],
        0.0,
        0.0,
        1,
        0,
    );
    t.loyalty = 3;
    t.returning = true;
    t.owner_eye = Some((0, [0.0, 65.62, 0.0]));
    let mut events = Vec::new();
    t.update_returning(&mut events);
    // 15 % de la distance par tick au niveau III.
    assert!((t.motion[2] + 1.5).abs() < 1e-9);
    for _ in 0..40 {
        if t.despawn {
            break;
        }
        t.update_returning(&mut events);
    }
    assert!(t.despawn);
    assert!(matches!(
        events.last(),
        Some(Event::GiveTrident { owner: 1, .. })
    ));
    // Lanceur parti : le trident tombe au sol.
    let mut lost = t.clone();
    lost.despawn = false;
    lost.owner_eye = None;
    let mut events = Vec::new();
    lost.update_returning(&mut events);
    assert!(lost.despawn && matches!(events[0], Event::DropItem { .. }));
}

#[test]
fn trident_applies_impaling_and_channels_only_in_exposed_thunder() {
    use crate::enchantments::{add_enchantment, EnchantmentInstance};

    let mut cache = crate::block::testing::flat_cache("cx-trident-impact");
    let y = crate::block::testing::ground(&mut cache);
    let feet = [0.5, f64::from(y), 2.6];
    let target = Target {
        runtime_id: 2,
        bbox: Aabb::of_entity(feet, 1.4, 2.7),
        eye: [feet[0], feet[1] + 1.5, feet[2]],
        is_player: false,
        actor_type: "minecraft:iron_golem",
    };
    let mut item = crate::block::world::item_stack("minecraft:trident", 1).unwrap();
    add_enchantment(
        &mut item,
        EnchantmentInstance::new(EnchantmentKind::Impaling, 3),
    );
    add_enchantment(
        &mut item,
        EnchantmentInstance::new(EnchantmentKind::Channeling, 1),
    );
    cache.block_updates.rules.raining = true;

    for (thundering, roof, damage, strike) in [
        (false, false, 15.5, None),
        (true, false, 15.5, Some([0.0, y as f32, 2.0])),
        (true, true, 8.0, None),
    ] {
        if roof {
            cache.set_block(0, y + 4, 2, BLOCKS.stone);
        }
        let mut trident = Projectile::new(
            ProjectileKind::Trident,
            target.eye,
            [0.0; 3],
            0.0,
            0.0,
            1,
            0,
        );
        trident.item = item.clone();
        let mut events = Vec::new();
        assert!(!trident.on_hit_entity(target, &cache, thundering, &mut events));
        assert!(matches!(events[0], Event::Damage { damage: actual, .. } if actual == damage));
        let lightning = events.iter().find_map(|event| match event {
            Event::StrikeLightning { position, .. } => Some(*position),
            _ => None,
        });
        assert_eq!(lightning, strike);
    }
}

#[test]
fn crossbow_arrow_deals_allay_critical_damage() {
    let mut a = Projectile::new(
        ProjectileKind::Arrow,
        [0.0; 3],
        [0.0, 0.0, 5.25],
        0.0,
        0.0,
        1,
        0,
    );
    a.crossbow = true;
    a.critical = true;
    assert_eq!(a.result_damage(&mut rand::thread_rng()), 10.0);
}

#[test]
fn direction_matches_pmmp() {
    let d = direction(0.0, 0.0);
    assert!(d[0].abs() < 1e-9 && d[1].abs() < 1e-9 && (d[2] - 1.0).abs() < 1e-9);
    let d = direction(90.0, 0.0);
    assert!((d[0] + 1.0).abs() < 1e-9);
    let d = direction(0.0, -90.0);
    assert!((d[1] - 1.0).abs() < 1e-9);
}
