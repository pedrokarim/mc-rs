//! Running a command line on the [`TestRuntime`], from an origin, the console or a player.

use super::context::{CommandCx, CommandOutputBuffer, ExecOrigin};
use super::test_runtime::TestRuntime;
use super::{engine, ServerCommandSystem};

impl TestRuntime {
    /// Exécute une ligne depuis l'origine donnée et renvoie la réponse.
    pub fn run_as(
        &mut self,
        system: &ServerCommandSystem,
        origin: ExecOrigin,
        line: &str,
    ) -> CommandOutputBuffer {
        let mut cx = CommandCx::new(origin);
        engine::run_line(system, self, &mut cx, line);
        cx.out
    }

    /// Exécute une ligne depuis la console.
    pub fn run(&mut self, system: &ServerCommandSystem, line: &str) -> CommandOutputBuffer {
        let origin = self.console_origin();
        self.run_as(system, origin, line)
    }

    /// Exécute une ligne comme le joueur nommé.
    pub fn run_by(
        &mut self,
        system: &ServerCommandSystem,
        name: &str,
        line: &str,
    ) -> CommandOutputBuffer {
        let origin = self.origin_of(name);
        self.run_as(system, origin, line)
    }
}
