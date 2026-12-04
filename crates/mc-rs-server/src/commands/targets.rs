//! Résolution des cibles (`@a`, `@e[…]`, nom de joueur) sur le monde du serveur.

use mc_rs_command::selector::{HasItemFilter, SelectorWorld};
use mc_rs_command::{SelectorEntity, SelectorError, TargetArg};

use super::context::ExecOrigin;
use super::ServerCommandRuntime;

/// Le monde vu par les sélecteurs.
pub struct RuntimeWorld<'a>(pub &'a dyn ServerCommandRuntime);

impl SelectorWorld for RuntimeWorld<'_> {
    fn selector_candidates(&self) -> Vec<SelectorEntity> {
        self.0.selector_entities()
    }

    fn selector_score(&self, entity: &SelectorEntity, objective: &str) -> Option<i32> {
        self.0.selector_score(entity, objective)
    }

    fn selector_item_count(&self, entity: &SelectorEntity, filter: &HasItemFilter) -> u32 {
        self.0.selector_item_count(entity, filter)
    }

    fn selector_input_permission(&self, entity: &SelectorEntity, permission: &str) -> Option<bool> {
        self.0.selector_input_permission(entity, permission)
    }
}

/// Entités visées. Liste vide : `commands.generic.noTargetMatch`, comme BDS.
pub fn resolve_targets(
    runtime: &dyn ServerCommandRuntime,
    origin: &ExecOrigin,
    target: &TargetArg,
) -> Result<Vec<SelectorEntity>, SelectorError> {
    let found = match target {
        TargetArg::Selector(selector) => {
            let world = RuntimeWorld(runtime);
            let mut random = |upper: usize| {
                if upper <= 1 {
                    0
                } else {
                    rand::Rng::gen_range(&mut rand::thread_rng(), 0..upper)
                }
            };
            selector.resolve(&origin.selector_origin(), &world, &mut random)
        }
        TargetArg::Name(name) => runtime
            .selector_entities()
            .into_iter()
            .filter(|e| {
                e.is_player
                    && e.name
                        .as_deref()
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
            })
            .take(1)
            .collect(),
    };
    if found.is_empty() {
        return Err(SelectorError::no_target());
    }
    Ok(found)
}

/// Joueurs visés (les autres entités sont écartées).
pub fn resolve_players(
    runtime: &dyn ServerCommandRuntime,
    origin: &ExecOrigin,
    target: &TargetArg,
) -> Result<Vec<SelectorEntity>, SelectorError> {
    let players: Vec<SelectorEntity> = resolve_targets(runtime, origin, target)?
        .into_iter()
        .filter(|e| e.is_player)
        .collect();
    if players.is_empty() {
        return Err(SelectorError::no_target());
    }
    Ok(players)
}

/// Nom affiché d'une cible dans une réponse : nom du joueur, nom donné, sinon le nom anglais du type
/// (`Cow`, comme BDS), à défaut la clé `%entity.<type>.name`.
pub fn display_name(entity: &SelectorEntity) -> String {
    if let Some(name) = entity
        .name
        .as_deref()
        .or(entity.display.as_deref())
        .filter(|n| !n.is_empty())
    {
        return name.to_string();
    }
    let short = entity
        .entity_type
        .strip_prefix("minecraft:")
        .unwrap_or(&entity.entity_type);
    format!("%entity.{short}.name")
}

/// Liste de noms séparés par des virgules, comme dans les réponses de BDS.
pub fn join_names(entities: &[SelectorEntity]) -> String {
    entities
        .iter()
        .map(display_name)
        .collect::<Vec<_>>()
        .join(", ")
}
