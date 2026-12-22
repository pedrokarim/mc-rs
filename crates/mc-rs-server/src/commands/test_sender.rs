//! The simulated server of the command tests seen as the sender of a command: the console, with every permission,
//! and the online players as soft enum values. Also the packets it sent.

use mc_rs_command::{CommandSender, SoftEnumSource};

use super::test_runtime::TestRuntime;

impl CommandSender for TestRuntime {
    fn sender_name(&self) -> &str {
        "Console"
    }

    fn sender_is_player(&self) -> bool {
        false
    }

    fn sender_position(&self) -> [f32; 3] {
        [0.0, 0.0, 0.0]
    }

    fn sender_entity_id(&self) -> Option<u64> {
        None
    }

    fn sender_is_op(&self) -> bool {
        true
    }

    fn sender_has_permission(&self, _permission: &str) -> bool {
        true
    }
}

impl SoftEnumSource for TestRuntime {
    fn soft_enum_values(&self, name: &str) -> Vec<String> {
        if name.eq_ignore_ascii_case("online_players") {
            let mut values: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
            values.sort();
            values
        } else {
            Vec::new()
        }
    }
}

impl TestRuntime {
    /// Packets of one ID sent so far.
    pub fn sent(&self, packet_id: u32) -> Vec<&[u8]> {
        self.packets
            .iter()
            .filter(|(_, id, _)| *id == packet_id)
            .map(|(_, _, p)| p.as_slice())
            .collect()
    }
}
