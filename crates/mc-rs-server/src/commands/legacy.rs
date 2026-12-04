//! Commandes à arguments en texte libre : commandes propres à mc-rs et commandes des plugins.

use super::*;

type ServerCommandHandler = dyn for<'runtime, 'invocation> Fn(
        &'runtime mut (dyn ServerCommandRuntime + 'runtime),
        &'invocation CommandInvocation,
    ) -> Result<(), CommandDispatchError>
    + Send
    + Sync;

struct ServerCommandEntry {
    definition: CommandDefinition,
    handler: Box<ServerCommandHandler>,
}

pub struct ServerCommandMap {
    commands: Vec<ServerCommandEntry>,
    name_to_index: HashMap<String, usize>,
}

impl Default for ServerCommandMap {
    fn default() -> Self {
        Self::new()
    }
}

impl ServerCommandMap {
    pub fn new() -> Self {
        Self {
            commands: Vec::new(),
            name_to_index: HashMap::new(),
        }
    }

    pub fn register(
        &mut self,
        mut definition: CommandDefinition,
        handler: impl for<'runtime, 'invocation> Fn(
                &'runtime mut (dyn ServerCommandRuntime + 'runtime),
                &'invocation CommandInvocation,
            ) -> Result<(), CommandDispatchError>
            + Send
            + Sync
            + 'static,
    ) -> Result<(), RegistrationError> {
        let name = normalize_command_label(&definition.name);
        if name.is_empty() {
            return Err(RegistrationError::EmptyName);
        }
        if self.name_to_index.contains_key(&name) {
            return Err(RegistrationError::DuplicateName(name));
        }

        definition.name = name.clone();
        definition.aliases = definition
            .aliases
            .into_iter()
            .map(|alias| normalize_command_label(&alias))
            .collect();
        definition.permissions = definition
            .permissions
            .into_iter()
            .map(|permission| permission.to_ascii_lowercase())
            .collect();

        let index = self.commands.len();
        self.name_to_index.insert(name, index);
        for alias in &definition.aliases {
            if alias.is_empty() {
                return Err(RegistrationError::EmptyName);
            }
            if self.name_to_index.contains_key(alias) {
                return Err(RegistrationError::DuplicateName(alias.clone()));
            }
            self.name_to_index.insert(alias.clone(), index);
        }

        self.commands.push(ServerCommandEntry {
            definition,
            handler: Box::new(handler),
        });
        Ok(())
    }

    pub fn definitions(&self) -> impl Iterator<Item = &CommandDefinition> {
        self.commands.iter().map(|entry| &entry.definition)
    }

    pub fn definition(&self, name: &str) -> Option<&CommandDefinition> {
        let index = self
            .name_to_index
            .get(&normalize_command_label(name))
            .copied()?;
        self.commands.get(index).map(|entry| &entry.definition)
    }

    pub fn unregister(&mut self, name: &str) -> Option<CommandDefinition> {
        let canonical = normalize_command_label(name);
        let index = *self.name_to_index.get(&canonical)?;
        let removed = self.commands.remove(index);
        self.rebuild_name_index();
        Some(removed.definition)
    }

    pub fn unregister_owner(&mut self, owner: &str) -> Vec<CommandDefinition> {
        let owner = owner.to_ascii_lowercase();
        let mut removed = Vec::new();
        self.commands.retain(|entry| {
            let should_remove = entry
                .definition
                .owner
                .as_deref()
                .map(|value| value.eq_ignore_ascii_case(&owner))
                .unwrap_or(false);
            if should_remove {
                removed.push(entry.definition.clone());
            }
            !should_remove
        });
        if !removed.is_empty() {
            self.rebuild_name_index();
        }
        removed
    }

    /// Plugin propriétaire d'une commande (nom ou alias), `None` pour une commande du serveur ou inconnue.
    pub fn command_owner(&self, label: &str) -> Option<&str> {
        let index = *self.name_to_index.get(&label.to_ascii_lowercase())?;
        self.commands[index].definition.owner.as_deref()
    }

    pub fn dispatch(
        &self,
        runtime: &mut (dyn ServerCommandRuntime + '_),
        command_line: &str,
    ) -> Result<(), CommandDispatchError> {
        let parsed =
            mc_rs_command::parse_command_line(command_line).map_err(CommandDispatchError::Parse)?;
        let Some(index) = self.name_to_index.get(&parsed.label).copied() else {
            return Err(CommandDispatchError::NotFound(parsed.label));
        };
        let entry = &self.commands[index];

        if !entry.definition.permissions.is_empty()
            && !entry
                .definition
                .permissions
                .iter()
                .any(|permission| runtime.sender_has_permission(permission))
        {
            return Err(CommandDispatchError::PermissionDenied(
                entry
                    .definition
                    .permission_message
                    .clone()
                    .unwrap_or_else(|| {
                        format!(
                            "You do not have permission to use /{}.",
                            entry.definition.name
                        )
                    }),
            ));
        }

        info!(
            "[CMD] {} executed /{} {}",
            runtime.sender_name(),
            entry.definition.name,
            parsed.raw_args
        );

        let invocation = CommandInvocation {
            original: parsed.original,
            label: parsed.label,
            command_name: entry.definition.name.clone(),
            args: parsed.args,
            raw_args: parsed.raw_args,
        };
        (entry.handler)(runtime, &invocation)
    }

    fn rebuild_name_index(&mut self) {
        self.name_to_index.clear();
        for (index, entry) in self.commands.iter().enumerate() {
            self.name_to_index
                .insert(entry.definition.name.clone(), index);
            for alias in &entry.definition.aliases {
                self.name_to_index.insert(alias.clone(), index);
            }
        }
    }
}

pub(super) fn register_command<H>(
    permissions: &mut PermissionRegistry,
    map: &mut ServerCommandMap,
    definition: CommandDefinition,
    default_permission: PermissionDefault,
    handler: H,
) where
    H: for<'runtime, 'invocation> Fn(
            &'runtime mut (dyn ServerCommandRuntime + 'runtime),
            &'invocation CommandInvocation,
        ) -> Result<(), CommandDispatchError>
        + Send
        + Sync
        + 'static,
{
    if let Some(permission) = definition.permissions.first() {
        permissions.register(
            permission.clone(),
            PermissionDefinition::new(default_permission),
        );
    }
    map.register(definition, handler).unwrap();
}

pub(super) fn normalize_command_label(label: &str) -> String {
    label.trim().trim_start_matches('/').to_ascii_lowercase()
}
