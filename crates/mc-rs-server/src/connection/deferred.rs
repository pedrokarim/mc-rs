use super::*;

impl Connection {
    /// Paquets du lot reçu qui attendent l'exécution d'une commande.
    pub fn has_deferred_packets(&self) -> bool {
        !self.deferred_packets.is_empty()
    }

    /// Traite les paquets du lot en attente, jusqu'à la prochaine commande comprise : BDS exécute une commande à la
    /// lecture de son paquet, avant les paquets qui la suivent (ordre du lot : `commands_before_inputs`).
    /// `server/peer_events.rs` exécute la commande (`take_pending_commands`) puis rappelle cette fonction.
    pub fn handle_deferred_packets(&mut self) -> Vec<Vec<u8>> {
        let mut responses = Vec::new();
        while let Some(pkt_data) = self.deferred_packets.pop_front() {
            let mut reader = ProtoReader::new(&pkt_data);
            let Ok((pkt_id, _, _)) = codec::decode_packet_header(&mut reader) else {
                continue;
            };
            if !self.limits.accept(pkt_id) {
                continue;
            }
            dump_incoming_packet(pkt_id, reader.remaining_bytes());

            let response_packets = self.handle_packet(pkt_id, &mut reader);
            for resp in response_packets {
                responses.push(resp);
            }
            if pkt_id == packet_id::COMMAND_REQUEST && !self.pending_commands.is_empty() {
                break;
            }
        }

        // PMMP `flushPendingUpdates` à la fin du traitement des paquets : envoie
        // tout `pending_sync` queued par les listeners (block place,
        // pickup-via-add_item, /give, etc.). Sans ça, les mutations server-side
        // n'arrivent jamais au client.
        if self.is_in_game() {
            for pkt in self.tick_inventory_flush() {
                responses.push(pkt);
            }
        }

        responses
    }
}
