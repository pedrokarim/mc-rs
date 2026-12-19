//! Status effects: `/effect`, measured on BDS 1.26.70.3 (suite `commandes-effect`).

use mc_rs_command::{ParsedCommand, SelectorEntity};

use super::give::count_in_range;
use super::{addr_of, name_of, targets_or_self, Env};
use crate::commands::context::CommandCx;
use crate::commands::names;
use crate::effects::{EffectInstance, EffectKind};

/// Longest duration `/effect` gives, in seconds: BDS answers 1000000 for more.
const MAX_SECONDS: i32 = 1_000_000;

/// What `/effect` gives an effect to: a player (`Connection::add_effect`) or a mob (`mob_effects`).
#[derive(Clone, Copy)]
enum EffectHolder {
    Player(std::net::SocketAddr),
    Mob(u64),
}

impl EffectHolder {
    fn of(env: &Env<'_>, target: &SelectorEntity) -> Option<Self> {
        match addr_of(env, target) {
            Some(addr) => Some(Self::Player(addr)),
            None if crate::mob_entities::MobKind::parse(&target.entity_type).is_some() => {
                Some(Self::Mob(target.id))
            }
            None => None,
        }
    }

    fn effects(self, env: &Env<'_>) -> Vec<EffectInstance> {
        match self {
            Self::Player(addr) => env.rt.player_effects(addr),
            Self::Mob(id) => env.rt.mob_effects(id),
        }
    }

    fn add(self, env: &mut Env<'_>, effect: EffectInstance) {
        match self {
            Self::Player(addr) => {
                env.rt.add_player_effect(addr, effect);
            }
            Self::Mob(id) => {
                env.rt.add_mob_effect(id, effect);
            }
        }
    }

    fn remove(self, env: &mut Env<'_>, kind: EffectKind) -> bool {
        match self {
            Self::Player(addr) => env.rt.remove_player_effect(addr, kind),
            Self::Mob(id) => env.rt.remove_mob_effect(id, kind),
        }
    }
}

/// `/effect <target> clear [effect]`, `/effect <target> <effect> [seconds] [amplifier] [hideParticles]`,
/// `/effect <target> <effect> infinite …`. The effects go through the player's (`Connection::add_effect`) or the
/// mob's (`mob_effects`): MobEffect packets, attributes and countdown on the tick.
pub fn effect(env: &mut Env<'_>, cx: &mut CommandCx, parsed: &ParsedCommand) {
    let Some(targets) = targets_or_self(env, cx, parsed, "player") else {
        return;
    };
    // BDS 1.26.70.3 checks the amplifier, then the duration, once it has its targets (`/effect Nobody speed -1`
    // answers noTargetMatch, `/effect @s speed -1 256` tooBig).
    let seconds = parsed.int("seconds");
    let amplifier = parsed.int("amplifier").unwrap_or(0);
    if !count_in_range(cx, amplifier, 0, 255)
        || !count_in_range(cx, seconds.unwrap_or(0), 0, i32::MAX)
    {
        return;
    }
    let clear = parsed.enum_value("Mode") == Some("clear");
    let infinite = parsed.enum_value("Mode") == Some("infinite");
    let hide = parsed.bool_enum("hideParticles").unwrap_or(false);
    let info = parsed.text("effect").and_then(names::effect);
    let kind = info.and_then(|i| u8::try_from(i.id).ok().and_then(EffectKind::from_id));
    let key = info.map(|i| format!("%{}", i.key)).unwrap_or_default();
    let mut done = 0;
    let mut cleared = Vec::new();
    for target in &targets {
        let name = name_of(target);
        let Some(holder) = EffectHolder::of(env, target) else {
            cx.out.error("commands.effect.failure.notAMob", vec![name]);
            continue;
        };
        if clear {
            let removed = match kind {
                Some(kind) => holder.remove(env, kind),
                None if info.is_some() => false,
                None => {
                    let active = holder.effects(env);
                    for effect in &active {
                        holder.remove(env, effect.kind);
                    }
                    !active.is_empty()
                }
            };
            match (removed, info.is_some()) {
                (false, true) => cx
                    .out
                    .error("commands.effect.failure.notActive", vec![key.clone(), name]),
                (false, false) => cx
                    .out
                    .error("commands.effect.failure.notActive.all", vec![name]),
                (true, true) => cx
                    .out
                    .success("commands.effect.success.removed", vec![key.clone(), name]),
                (true, false) => cleared.push(name),
            }
            done += u32::from(removed);
            continue;
        }
        let Some(kind) = kind else {
            continue;
        };
        let seconds = seconds.unwrap_or(30).min(MAX_SECONDS);
        if !infinite && seconds == 0 {
            // A zero duration removes the effect; BDS answers `removed` even for a target without it.
            holder.remove(env, kind);
            cx.out
                .success("commands.effect.success.removed", vec![key.clone(), name]);
            done += 1;
            continue;
        }
        // An instant effect reads its duration in ticks: `instant_health 40` lasts 40 ticks and is answered as
        // 2 s, the default 30 as 1 s (BDS 1.26.66.1 already answered 0 for `instant_health 1 4`).
        let duration = match (infinite, kind.is_instant()) {
            (true, _) => -1,
            (false, true) => seconds,
            (false, false) => seconds * 20,
        };
        let mut effect = EffectInstance::new(kind, duration, amplifier as u8);
        effect.visible &= !hide;
        // The answer does not depend on the merge: a stronger effect already active stays (PMMP `EffectCommand`).
        holder.add(env, effect);
        if infinite {
            cx.out.success(
                "commands.effect.success.infinite",
                vec![key.clone(), amplifier.to_string(), name],
            );
        } else {
            let shown = (duration / 20).to_string();
            cx.out.success(
                "commands.effect.success",
                vec![key.clone(), amplifier.to_string(), name, shown],
            );
        }
        done += 1;
    }
    // `clear` that removes every effect names all its targets in one answer ("Cow, Cow"); the other answers come
    // one per target.
    if !cleared.is_empty() {
        cx.out.success(
            "commands.effect.success.removed.all",
            vec![cleared.join(", ")],
        );
    }
    cx.out.count(done);
}
