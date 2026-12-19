use super::*;

#[test]
fn visible_effects_are_packed_like_pmmp() {
    let mut player = PlayerState::default();
    player
        .effects
        .add(EffectInstance::new(EffectKind::Speed, 100, 0));
    let mut ambient = EffectInstance::new(EffectKind::Regeneration, 100, 0);
    ambient.ambient = true;
    player.effects.add(ambient);
    // Soin instantané : pas de bulles.
    player
        .effects
        .add(EffectInstance::new(EffectKind::InstantHealth, 1, 0));
    // Vitesse (1) puis Régénération (10, ambiant).
    assert_eq!(
        visible_effects_bits(&player),
        ((1 << 1) << 7) | (10 << 1) | 1
    );
}
