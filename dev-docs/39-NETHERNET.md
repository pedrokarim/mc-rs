# 39 - NetherNet

Depuis 1.26.6x, le vrai client Bedrock ne rejoint un serveur dédié qu'en NetherNet (signalisation HTTP, puis WebRTC). BDS 1.26.66.1 ne sert plus que ce transport, et le client 1.26.65 ne tente plus RakNet : sans NetherNet, il affiche « Terracotta » avec `InitialConnection-149` (`UnsupportedTransport`, voir [`35-CODES-ERREUR-CLIENT.md`](35-CODES-ERREUR-CLIENT.md)).

mc-rs sert les deux transports en même temps : RakNet sur le port UDP du serveur, pour les bots et les clients jusqu'à 1.26.5x, et NetherNet par le crate `crates/mc-rs-nethernet`.

## Références

- Guide Mojang : `.reference/bedrock-protocol-docs/additional_docs/NetherNetOnboardingGuide.md` (tag v1.26.65).
- go-nethernet (paquet `endpoint`, `doc.go`, `handler.go`) et dragonfly (`server/listener.go`, `NetherNetConfig`).
- BDS 1.26.66.1, observé : réponses HTTP, SDP, codes d'erreur, ping RakNet.

## Signalisation

Elle passe en HTTP clair sur le port TCP du serveur, au même numéro que le port UDP de RakNet, comme BDS. Le client sonde d'abord en HTTPS, puis en HTTP.

- `GET /v1/join` rend 200 et le JSON du serveur (nom, monde, protocole, joueurs). BDS rend un corps vide ; mc-rs suit le guide.
- `POST /v1/join/{networkId}` reçoit l'offre SDP complète et rend la réponse complète, candidats ICE compris.
- Offre sans corps : 400 « Missing SDP offer in request body », comme BDS.
- Identité absente, illisible ou empreintes non signées par la clé du jeton : statut 200, `application/sdp`, corps `37` (`ErrorCodeIdentityNotAllowed` de go-nethernet), comme BDS.

Le client ouvre ensuite `ReliableDataChannel` et `UnreliableDataChannel`. Chaque message commence par l'octet de découpage du § 6.1 du guide. Une connexion établie devient un pair de `RakNetServer` (`attach_peer`) : même boucle, mêmes batchs, même compression, sans l'octet `0xFE`.

Comme BDS, le serveur envoie `ServerToClientHandshake` mais ne chiffre pas le jeu, puisque le transport est déjà sous DTLS. RakNet, lui, chiffre toujours.

## Identités

L'offre du client doit porter un `a=identity`. Les empreintes DTLS doivent être signées par la clé `cpk` du jeton, et cette clé doit être celle du Login (contrôle `publicKeyConn` de gophertunnel), sinon le joueur est déconnecté avec `NotAuthenticated`. Un jeton expiré est refusé, comme dans go-nethernet. BDS ne vérifie pas la signature du jeton auprès du service d'authentification (mesuré : il accepte une signature altérée et un jeton expiré depuis une heure) ; mc-rs ne la vérifie pas non plus. Le joueur reste authentifié par la chaîne Xbox du Login.

La réponse porte l'identité du serveur, avec la disposition exacte de BDS. Elle est signée par une clé d'opérateur ES384 créée au premier démarrage dans `nethernet_identity_key.pem`, dans le dossier de lancement (donc `run/`). En HTTP clair, le client demande au joueur d'accepter cette clé à la première connexion (confiance au premier usage). Le serveur écrit son empreinte SHA-256 au démarrage, ligne « NetherNet : signalisation HTTP sur le port TCP … ». Changer de clé fait reposer la question à tous les joueurs.

## Réglages

Section `[nethernet]` de `server.toml` :

| Clé | Défaut | Rôle |
|---|---|---|
| `enabled` | `true` | Sert NetherNet. |
| `udp_port` | `0` | `0` : un port UDP éphémère par connexion, comme BDS sans `server-udp-ports`. Sinon, un seul port partagé. |
| `public_ip` | aucune | Adresse publique annoncée en candidats srflx, comme `server-udp-ports=<IP>:<public>:<local>` de BDS. |
| `public_port` | `0` | Port public redirigé par le NAT vers `udp_port` ; `0` : le même que `udp_port`. |
| `key_file` | `nethernet_identity_key.pem` | Clé d'opérateur. |
| `domain` | `self` | Comme BDS. |

Avec `public_ip`, `udp_port` doit être fixé : le serveur refuse de démarrer s'il vaut 0, car le NAT doit rediriger un port connu. Sans `public_ip`, seuls les candidats de l'hôte sont annoncés, et un joueur hors du réseau local, derrière un NAT, ne peut pas se connecter.

Les journaux de webrtc-rs sont réduits aux erreurs, sauf si `RUST_LOG` nomme une de leurs cibles (`webrtc_ice=debug`, par exemple).

## Ping et découverte

La réponse au ping RakNet reprend celle de BDS 1.26.66.1 : `MCPE;<motd>;2225;1.26.66;<joueurs>;<max>;<guid non signé>;<monde>;Survival;1;<port v4>;<port v6>;0;1;0;`.

BDS 1.26.66.1 n'ouvre pas le port 7551, même avec `enable-lan-visibility=true`. BDS 1.26.70.3 ne répond plus au ping RakNet et annonce son nom, son monde et ses joueurs par la découverte LAN NetherNet : le client envoie une demande sur le port UDP 7551, chaque serveur répond à l'adresse de la demande. Format de go-nethernet (`discovery`) : HMAC-SHA256 du clair, puis le clair chiffré en AES-256-ECB, clé = SHA-256 de 0xdeadbeef en u64 little-endian. La réponse porte un `ServerData` en hexadécimal, relevé sur BDS 1.26.70.3 au banc (`refus-plein/ping-plein`, doc 38, « Refus de connexion »).

mc-rs répond de même (`crates/mc-rs-nethernet/src/discovery.rs`) avec `lan_visibility = true` dans `[nethernet]`, désactivé par défaut : BDS annonce le type de connexion 4, signalisation par le réseau local (offre, réponse et candidats WebRTC échangés en messages sur le port 7551), que mc-rs ne sert pas encore. Un client qui choisirait mc-rs dans l'onglet des parties en réseau local ne pourrait pas s'y connecter ; il le joint par son adresse, en signalisation HTTP. `lan_discovery_port` (7551 par défaut) ne sert qu'au banc, où BDS tient déjà 7551.

## Limites

- **IPv6** : annoncé seulement avec un port éphémère (`udp_port = 0`), parce que le multiplexeur de webrtc-ice partage une seule connexion entre tous les candidats. Sous Windows, mc-rs relit lui-même les adresses IPv6 des interfaces (`interfaces.rs`) : webrtc-util 0.17.3 inverse les octets de chaque groupe.
- **Pare-feu Windows** : pour une autre machine du réseau, il faut laisser passer `mc-rs-server.exe` en TCP et en UDP. Une règle sur le programme couvre les ports éphémères ; une règle sur un port ne suffit que si `udp_port` est fixé.

## Tester sans le vrai client

- `bds-capture capture -network nethernet -addr http://127.0.0.1:<port>` rejoint mc-rs en NetherNet.
- `bds-capture parity -mcrs-network nethernet` joue tout le banc par ce transport (voir [`38-PARITE-BDS.md`](38-PARITE-BDS.md)).

- `bds-capture nethernet -target mcrs|bds -n 300 -parallel 10` ouvre des connexions en boucle au niveau du
  transport seul (offre, réponse, ICE, DTLS, SCTP, les deux canaux), avec une identité auto-signée comme le
  client hors ligne, et donne la part de réussites et les durées d'ouverture et de fermeture. `-mcrs-log`
  règle le filtre `RUST_LOG` de mc-rs, par exemple `info,mc_rs_nethernet=debug` pour l'état ICE et DTLS de
  chaque connexion, et le journal de go-nethernet va dans `run/nethernet/`.

Banc complet en NetherNet le 6 décembre 2026, deux fois : 190 harnais réussis sur 221 sur le dernier
lancement (vingt et une suites), 158 sur 192 sur le premier (vingt suites). Sur le premier, la connexion du
bot à mc-rs avait échoué trois fois au premier essai : « start DTLS: handshake error » côté bot,
« n'a pas ouvert ses canaux de données » côté mc-rs.

## Échec intermittent de la connexion (corrigé le 6 décembre 2026)

`bds-capture nethernet` le reproduisait sur 4 % des connexions (8 sur 200, une à une), contre aucune sur
BDS dans les mêmes conditions. mc-rs restait en ICE « checking » alors que le bot se croyait connecté, et
ne commençait donc jamais la poignée de main DTLS, dont il est le client.

La cause est dans webrtc-ice 0.17.3. Le bot (pion) teste aussi les paires depuis son adresse IPv6 locale
au lien (`fe80::…%Wi-Fi`), absente de son offre. mc-rs en fait un candidat « peer-reflexive » sans numéro
de zone, puis rejette chaque réponse à ses propres tests sur cette paire, parce que l'adresse de la réponse
en porte un (`fe80::…%13`) et que la comparaison porte sur le `SocketAddr` entier. Quand le bot nomme cette
paire, ce qui arrivait dans 12 connexions sur 300, la connexion ne s'établit jamais. Le correctif compare
l'IP et le port seulement, dans une copie de webrtc-ice branchée par `[patch.crates-io]`
([`crates/vendor/README.md`](../crates/vendor/README.md)).

Mesure après correctif, le 6 décembre 2026, 300 connexions par série :

| Série | mc-rs | BDS 1.26.66.1 |
|---|---|---|
| une à une | 300 / 300, ouverture p50 109 ms, p99 1,6 s | 100 / 100 (série de 100, durée avec la fermeture), p50 659 ms, p99 1,7 s |
| dix à la fois | 300 / 300, ouverture p50 255 ms, p99 1,2 s | 300 / 300, ouverture p50 618 ms, p99 3,1 s |

On ne sait pas si le vrai client teste lui aussi depuis une adresse IPv6 locale au lien ; le correctif
vaut dans les deux cas.

Avant de demander un essai avec le vrai client, un bot doit s'être connecté par ce transport (règle de `AGENTS.md`).

## Premier essai du vrai client (6 décembre 2026)

Le jeu 1.26.6x de Karim a rejoint mc-rs `1a98149` en NetherNet (login Xbox Live, packs, apparition) sur un
monde neuf `noise`, graine 4230451894214757421. Le journal montrait la boucle principale bloquée
(`FREEZE … phase [2] accept_peers`) et 15 s entre `NetherNet : … connecté` et `RequestNetworkSettings`.

La cause n'était pas le transport. `Connection::new`, appelé à l'acceptation de chaque pair, cherchait le
point d'apparition d'un monde sans `/setworldspawn` en lisant le monde autour de l'origine, cache tenu, chunks
chargés ou générés sur place. Sur cette graine, l'origine est dans l'océan : la recherche va jusqu'au rayon
de 128 blocs, soit 289 chunks générés sur la boucle. Elle se fait maintenant une fois, sur un thread à part,
avec les chunks demandés aux workers (`world/default_spawn.rs`), et la boucle garde le pair en attente tant
que le point n'est pas trouvé (voir [`40-PERFORMANCE.md`](40-PERFORMANCE.md), « Point d'apparition cherché
hors de la boucle »).

Reproduit avec `bds-capture capture -network nethernet` sur la même graine, monde neuf. Délai entre l'envoi de
`RequestNetworkSettings` par le bot et la réception de `NetworkSettings`, lu dans la capture :

| Serveur | Délai |
|---|---|
| mc-rs `1a98149`, première connexion | 14 497 ms, gel de la boucle signalé par le chien de garde |
| mc-rs corrigé, trois connexions | 4 à 33 ms, aucun gel |
| BDS 1.26.66.1, trois connexions | 7 à 16 ms |

Après le correctif, l'écart entre `connecté` et `RequestNetworkSettings` dans le journal de mc-rs est de 80 à
360 ms, une fois 3,2 s pendant une compilation sur la machine ; la réponse est arrivée 33 ms après l'envoi du
bot, les 3,2 s précèdent donc l'envoi de sa demande (ouverture des canaux ou bot), la boucle était libre. Un bot RakNet connecté pendant la
recherche (monde neuf, 9,5 s de recherche) attend sa réponse jusqu'à la fin de celle-ci, sans gel de la boucle.

