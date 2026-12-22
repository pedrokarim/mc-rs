use super::*;

#[test]
fn villager_flee_point_is_away_from_the_threat() {
    use rand::SeedableRng;
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);
    let (mob, threat) = ([0.5_f32, 64.0, 0.5], [5.5_f32, 64.0, 0.5]);
    for _ in 0..200 {
        let p = AvoidMobExecutor::flee_point(mob, threat, &mut rng).expect("a draw fits");
        let d = |x: f64, z: f64| (x - 5.5).powi(2) + (z - 0.5).powi(2);
        assert!(d(p[0], p[2]) > d(0.5, 0.5));
        assert!((p[0] - 0.5).abs() <= 16.5 && (p[2] - 0.5).abs() <= 16.5);
        assert_eq!(p[1], 64.0);
    }
}

#[test]
fn villager_flees_close_undead_once_rested() {
    use crate::ai::memory::{Memory, Threat};
    use crate::ai::species::flight_start_distance;
    let base = zombie_base([0.5, 64.0, 0.5]);
    let flees = AvoidMobExecutor::should_flee(8.0);
    let mut memory = Memory::new(0.1);
    let mut at = |kind, x: f32, rest| {
        memory.threats = vec![Threat {
            position: [0.5 + x, 64.0, 0.5],
            start_distance: flight_start_distance(kind),
        }];
        memory.flee_rest = rest;
        flees(&memory, &base, &[])
    };
    assert!(!at(MobKind::Zombie, 4.0, 0));
    assert!(at(MobKind::Zombie, 3.6, 0));
    assert!(!at(MobKind::Zombie, 2.0, 1));
    // A species that was not measured keeps the 8 blocks of the definition.
    assert!(at(MobKind::Pillager, 7.0, 0));
    assert!(!at(MobKind::Pillager, 9.0, 0));
}

#[test]
fn zombie_box_reaches_like_bds() {
    // Zombie : demi-largeur 0,3 + portée 0,8, hauteur 1,9 ; BDS frappe à 1,44 bloc.
    let feet = [0.5, 200.0, 0.5];
    assert!(box_touches([1.9, 200.0, 0.5], 1.1, 1.9, feet));
    assert!(!box_touches([2.0, 200.0, 0.5], 1.1, 1.9, feet));
    assert!(!box_touches([1.0, 202.5, 0.5], 1.1, 1.9, feet));
}
use crate::ai::{ExecCtx, PlayerSnapshot};
use crate::mob_entities::MobKind;

fn zombie_base(pos: [f32; 3]) -> EntityBase {
    use crate::entity::{health_attributes, living_metadata};
    EntityBase::new(
        "minecraft:zombie",
        "zombie",
        "Zombie",
        pos,
        health_attributes(20.0),
        living_metadata(0.6, 1.9, None),
    )
}

#[test]
fn skeleton_walks_in_then_shoots_every_three_seconds() {
    let spec = RangedSpec {
        min_ticks: 60.0,
        max_ticks: 60.0,
        radius: 15.0,
        sight_ticks: 20,
    };
    let mut exec = BowAttackExecutor::new(0.25, 16.0, 4.0, 12.0, 0.28, 3.0, 30).with_ranged(spec);
    let mut base = zombie_base([2.5, 64.0, 0.5]);
    let mut memory = Memory::new(0.25);
    memory.nearest_player = Some(7);
    let players = vec![PlayerSnapshot {
        runtime_id: 7,
        position: [0.5, 64.0, 0.5],
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();
    exec.on_start(&mut memory, &mut base);
    let mut shots = Vec::new();
    for tick in 1..=130 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Skeleton,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
        // À 2 blocs, il marche vers le joueur au lieu de reculer, puis s'arrête.
        if tick == 10 {
            assert!(memory.move_target.is_some(), "marche vers la cible");
        }
        if tick == 25 {
            assert!(memory.move_target.is_none(), "arrêté après 20 ticks de vue");
        }
        if !effects.is_empty() {
            shots.push(tick);
            effects.clear();
        }
    }
    assert_eq!(shots, vec![61, 121]);
}

#[test]
fn melee_emits_attack_when_in_range_after_cooldown() {
    let mut exec = MeleeAttackExecutor::new(0.23, 16.0, 2.0, 5);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.23);
    memory.nearest_player = Some(7);
    let players = vec![PlayerSnapshot {
        runtime_id: 7,
        position: [1.0, 64.0, 0.0], // distance 1 < portée 2
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();

    // Avant la fin du cooldown : pas d'attaque.
    for _ in 0..4 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Zombie,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
    }
    assert!(effects.is_empty(), "pas d'attaque avant la fin du cooldown");

    // Cinquième tick : le cooldown de 5 ticks est écoulé, le mob frappe.
    let mut ctx = ExecCtx {
        base: &mut base,
        kind: MobKind::Zombie,
        memory: &mut memory,
        players: &players,
        effects: &mut effects,
    };
    exec.execute(&mut ctx);
    assert_eq!(effects.len(), 1, "une attaque émise");
    match effects[0] {
        AiEffect::Attack {
            damage,
            target_runtime_id,
            ..
        } => {
            assert_eq!(target_runtime_id, 7);
            assert_eq!(damage, 3.0);
        }
        _ => panic!("attendu une attaque mêlée"),
    }
}

/// Fuite après un coup : immobile 25 ticks, puis une course vers un point à moins de 5 blocs, finie à
/// l'arrivée.
#[test]
fn panic_waits_then_runs_once_within_five_blocks() {
    let mut exec = PanicExecutor::new(0.3);
    let mut base = zombie_base([0.5, 64.0, 0.5]);
    let mut memory = Memory::new(0.25);
    memory.panic = Some(PANIC_DELAY_TICKS);
    let mut effects = Vec::new();
    exec.on_start(&mut memory, &mut base);
    for tick in 1..=PANIC_DELAY_TICKS {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &[],
            effects: &mut effects,
        };
        assert!(exec.execute(&mut ctx));
        assert_eq!(memory.move_target.is_some(), tick == PANIC_DELAY_TICKS);
    }
    let target = memory.move_target.unwrap();
    let (dx, dz) = (target[0] - 0.5, target[2] - 0.5);
    assert!(dx * dx + dz * dz <= 25.0 && (dx, dz) != (0.0, 0.0));
    // Arrivée : la panique s'arrête.
    base.position = [target[0] as f32, 64.0, target[2] as f32];
    let mut ctx = ExecCtx {
        base: &mut base,
        kind: MobKind::Cow,
        memory: &mut memory,
        players: &[],
        effects: &mut effects,
    };
    assert!(!exec.execute(&mut ctx));
    assert_eq!(memory.panic, None);
}

/// `look_at_player` : un joueur à portée est regardé pendant `look_time`, puis le regard se libère ;
/// hors de portée, rien.
#[test]
fn idle_look_follows_a_near_player_for_its_look_time() {
    let params = LookParams {
        probability: 1.0,
        distance: 6.0,
        ticks: (3, 3),
    };
    let mut exec = IdleLookExecutor::new(Some(params), None);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.25);
    let mut effects = Vec::new();
    let mut players = vec![PlayerSnapshot {
        runtime_id: 4,
        position: [3.0, 64.0, 0.0],
        gamemode: 1,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut looks = Vec::new();
    for _ in 0..6 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        assert!(exec.execute(&mut ctx));
        looks.push(memory.idle_look);
    }
    // Tick 1 : choix du joueur ; ticks 2 à 4 : regard (à hauteur des yeux) ; tick 5 : fin, nouveau
    // choix ; tick 6 : regard.
    assert_eq!(looks[0], None);
    assert_eq!(looks[1], Some([3.0, 64.0 + 1.62, 0.0]));
    assert!(looks[1..4].iter().all(|l| l.is_some()));
    assert_eq!(looks[4], None);
    assert!(looks[5].is_some());

    players[0].position = [10.0, 64.0, 0.0];
    let mut exec = IdleLookExecutor::new(Some(params), None);
    for _ in 0..3 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
        assert_eq!(memory.idle_look, None, "joueur à 10 blocs, portée 6");
    }
}

#[test]
fn melee_stops_without_target() {
    let mut exec = MeleeAttackExecutor::new(0.23, 16.0, 2.0, 5);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.23); // nearest_player = None
    let mut effects = Vec::new();
    let mut ctx = ExecCtx {
        base: &mut base,
        kind: MobKind::Zombie,
        memory: &mut memory,
        players: &[],
        effects: &mut effects,
    };
    assert!(!exec.execute(&mut ctx), "sans cible → behavior terminé");
}

#[test]
fn creeper_explodes_after_fuse_in_range() {
    let mut exec = CreeperSwellExecutor::new(0.25, 16.0, 3.0, 3); // fuse 3 ticks
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.25);
    memory.nearest_player = Some(9);
    let players = vec![PlayerSnapshot {
        runtime_id: 9,
        position: [1.0, 64.0, 0.0], // distance 1 < portée d'amorçage 3
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();
    let mut alive = true;
    let mut fuses = Vec::new();
    for _ in 0..4 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Creeper,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        alive = exec.execute(&mut ctx);
        fuses.push(memory.fuse);
    }
    // Comme BDS : mèche de 2 à 0, explosion au tick suivant.
    assert_eq!(fuses, vec![Some(2), Some(1), Some(0), None]);
    assert!(!alive, "explose à la fin du fuse → behavior terminé");
    assert_eq!(effects.len(), 1, "un effet Explode émis");
    assert!(matches!(effects[0], AiEffect::Explode { .. }));
}

#[test]
fn creeper_does_not_explode_out_of_range() {
    let mut exec = CreeperSwellExecutor::new(0.25, 16.0, 3.0, 3);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.25);
    memory.nearest_player = Some(9);
    let players = vec![PlayerSnapshot {
        runtime_id: 9,
        position: [8.0, 64.0, 0.0], // hors portée d'amorçage → traque, pas de fuse
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();
    for _ in 0..10 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Creeper,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        assert!(exec.execute(&mut ctx), "continue de traquer hors de portée");
    }
    assert!(
        effects.is_empty(),
        "pas d'explosion hors de portée d'amorçage"
    );
}

#[test]
fn roam_waits_then_eventually_picks_a_target() {
    let mut exec = FlatRandomRoamExecutor::new(0.2, 8);
    let mut base = zombie_base([100.0, 64.0, 100.0]);
    let mut memory = Memory::new(0.2);
    exec.on_start(&mut memory, &mut base);
    // Pas de pick immédiat (fidèle à Allay `calNextTargetImmediately=false`) :
    // le mob démarre à l'arrêt.
    assert!(
        memory.move_target.is_none(),
        "le roam démarre à l'arrêt, sans cible immédiate"
    );

    // Le gate 1/ROAM_INTERVAL finit par engager une balade (P(jamais sur
    // 20000 ticks) ≈ (1-1/120)^20000, négligeable).
    let players: Vec<PlayerSnapshot> = Vec::new();
    let mut effects = Vec::new();
    let mut picked = false;
    for _ in 0..20000 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
        if memory.move_target.is_some() {
            picked = true;
            break;
        }
    }
    assert!(
        picked,
        "le roam finit par choisir une destination après le gate d'intervalle"
    );
    // Le regard reste libre : le corps suit la route, la tête le rattrape (LookController).
    assert_eq!(memory.look_target, None);
}

#[test]
fn creaking_freezes_when_watched_else_chases() {
    let mut exec = CreakingExecutor::new(0.4, 16.0, 2.0, 4.0, 20);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.4);
    memory.nearest_player = Some(1);

    // Joueur en x=5 regardant vers -X (donc vers le creaking) → figé.
    let watching = vec![PlayerSnapshot {
        runtime_id: 1,
        position: [5.0, 64.0, 0.0],
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [-1.0, 0.0, 0.0],
        mob: false,
    }];
    {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Creaking,
            memory: &mut memory,
            players: &watching,
            effects: &mut Vec::new(),
        };
        exec.execute(&mut ctx);
    }
    assert!(
        memory.move_target.is_none(),
        "figé quand un joueur le regarde"
    );

    // Même joueur mais regardant ailleurs (+X) → le creaking fonce.
    let away = vec![PlayerSnapshot {
        look_dir: [1.0, 0.0, 0.0],
        mob: false,
        ..watching[0]
    }];
    let mut ctx = ExecCtx {
        base: &mut base,
        kind: MobKind::Creaking,
        memory: &mut memory,
        players: &away,
        effects: &mut Vec::new(),
    };
    exec.execute(&mut ctx);
    assert!(
        memory.move_target.is_some(),
        "fonce quand on ne le regarde pas"
    );
}

#[test]
fn guardian_fires_laser_after_charge() {
    let mut exec = GuardianLaserExecutor::new(0.3, 16.0, 10.0, 6.0, 3); // charge 3 ticks
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.3);
    memory.nearest_player = Some(5);
    let players = vec![PlayerSnapshot {
        runtime_id: 5,
        position: [3.0, 64.0, 0.0], // distance 3 < portée de tir 10 → charge
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();
    for _ in 0..4 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Guardian,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
    }
    assert!(
        effects.iter().any(|e| matches!(e, AiEffect::Attack { .. })),
        "le rayon frappe une fois la charge écoulée"
    );
}

#[test]
fn fly_shooter_emits_fireball_in_range() {
    let mut exec = FlyShootExecutor::new(0.25, 20.0, 14.0, 0.8, 5.0, 3, "minecraft:small_fireball");
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.25);
    memory.nearest_player = Some(2);
    let players = vec![PlayerSnapshot {
        runtime_id: 2,
        position: [5.0, 64.0, 0.0], // distance 5 < portée 14
        gamemode: 0,
        alive: true,
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    let mut effects = Vec::new();
    for _ in 0..4 {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Blaze,
            memory: &mut memory,
            players: &players,
            effects: &mut effects,
        };
        exec.execute(&mut ctx);
    }
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, AiEffect::ShootFireball { .. })),
        "tire une boule de feu une fois en portée + cooldown écoulé"
    );
}

#[test]
fn tempt_follows_player_holding_food() {
    let wheat = crate::item_registry::network_id("minecraft:wheat").expect("wheat existe");
    let mut exec = TemptExecutor::new(0.2, vec![wheat], 10.0, 1.5);
    let mut base = zombie_base([0.0, 64.0, 0.0]);
    let mut memory = Memory::new(0.2);
    let mut effects = Vec::new();

    // Joueur tenant du blé à 4 blocs → le mob le suit.
    let holding = vec![PlayerSnapshot {
        runtime_id: 3,
        position: [4.0, 64.0, 0.0],
        gamemode: 0,
        alive: true,
        held_item: wheat,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
    }];
    {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &holding,
            effects: &mut effects,
        };
        assert!(
            exec.execute(&mut ctx),
            "suit le joueur tenant la nourriture"
        );
    }
    assert!(
        memory.move_target.is_some(),
        "cible de déplacement posée vers le joueur"
    );
    assert!(memory.tempted);

    // À 2 blocs de centre à centre (écart de boîtes 1,25 sous 1,5), la vache s'arrête.
    base.position = [2.0, 64.0, 0.0];
    {
        let mut ctx = ExecCtx {
            base: &mut base,
            kind: MobKind::Cow,
            memory: &mut memory,
            players: &holding,
            effects: &mut effects,
        };
        assert!(exec.execute(&mut ctx));
    }
    assert!(memory.move_target.is_none());

    // Joueur sans nourriture → le tempt s'arrête.
    let empty = vec![PlayerSnapshot {
        held_item: 0,
        look_dir: [0.0, 0.0, 1.0],
        mob: false,
        ..holding[0]
    }];
    let mut ctx = ExecCtx {
        base: &mut base,
        kind: MobKind::Cow,
        memory: &mut memory,
        players: &empty,
        effects: &mut effects,
    };
    assert!(
        !exec.execute(&mut ctx),
        "sans nourriture tenue → pas de tempt"
    );
}
