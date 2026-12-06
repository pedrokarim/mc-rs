# Bibliothèques corrigées

Copies de crates publiés, branchées à la place de la version de crates.io par `[patch.crates-io]` dans le
`Cargo.toml` racine. Elles restent hors du workspace (`exclude`) : ni `cargo fmt`, ni `cargo clippy`, ni
`cargo test` ne les parcourent.

## webrtc-ice 0.17.3

Copie de `webrtc-ice` 0.17.3 (src, `Cargo.toml` normalisé de crates.io sans l'exemple, licences MIT et
Apache 2.0), dont dépend `webrtc` 0.17.3, le transport NetherNet de `mc-rs-nethernet`. Une seule
modification, dans `src/agent/agent_selector.rs` : `same_transport_address`.

Le défaut corrigé : pour accepter la réponse à un test de connectivité, l'agent ICE compare l'adresse à
laquelle il a envoyé le test à celle d'où vient la réponse, deux `SocketAddr` comparés en entier. Quand le
client teste depuis une adresse IPv6 locale au lien (`fe80::…`), le candidat « peer-reflexive » créé pour
elle n'a pas de numéro de zone, alors que l'adresse de la réponse en a un (`fe80::…%13`). Les deux ne sont
jamais égales, la paire ne réussit jamais, et si le client l'a nommée, l'ICE de mc-rs reste en « checking »
jusqu'à l'abandon : le client voit la poignée de main DTLS échouer (« start DTLS: handshake error »). La
comparaison porte maintenant sur l'IP et le port, comme `find_remote_candidate` du même crate. Mesure et
méthode : [`dev-docs/39-NETHERNET.md`](../../dev-docs/39-NETHERNET.md).

Le défaut est encore dans la branche `v0.17.x` de webrtc-rs au 6 décembre 2026. À retirer quand une version
publiée le corrige, ou au passage à webrtc 0.21 : supprimer ce dossier, la section `[patch.crates-io]` et
l'entrée `exclude`, puis rejouer `bds-capture nethernet`.
