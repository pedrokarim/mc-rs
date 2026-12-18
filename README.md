<p align="center"><a href="README.fr.md">Français</a></p>

<p align="center">
  <img src="docs/logo-clean.png" alt="MC-RS" width="420">
</p>

<p align="center">
  Minecraft Bedrock server written in Rust, compared continuously against Mojang's official server.<br>
  Bedrock 1.26.70, protocol 2259. MIT license.
</p>

<p align="center">
  <a href="https://pedrokarim.github.io/mc-rs/">Documentation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/pages/install.html">Installation</a> ·
  <a href="https://pedrokarim.github.io/mc-rs/pages/configuration.html">Build your configuration</a>
</p>

<p align="center">
  <img src="docs/img/map-compare.png" alt="The same seed in BDS, on the left, and in MC-RS, on the right, seen from above" width="720">
</p>

MC-RS is checked against BDS 1.26.70.3, Mojang's dedicated server: a bot
plays the same scenario on both servers and compares the packets it receives. As of December 17, 2026, 931 of the
bench's 951 scenarios give the same packets, across the 49 suites whose full report is kept in the repository. The
next goal is a plugin platform: plugins that add items, blocks, entities and interfaces without the player
installing anything.

## Server status

- Connections over NetherNet (WebRTC), the game's transport since 1.26.60, and over RakNet for older clients, on
  the same port. Login sequence and server-authoritative inventory as in BDS.
- World generation as in BDS: identical biomes on 99.4% of columns, aquifers at 99.6%, Nether at 99.7% and above,
  End main island at 100%. Villages, strongholds, mineshafts, temples and monuments in the same places as in BDS.
- A survival game from the first logs to the Nether: 149 of 149 checks identical to BDS.
- Block breaking, drops captured on BDS for 23,511 of 25,047 states, BDS recipes, workstations, redstone, crops,
  item use, loot tables and villager trades.
- Mobs measured against BDS: combat, wither, blaze, ghast, phantom, villages, patrols and raids.
- All 82 BDS commands with their completion, 76 of them executed, plus 19 commands specific to MC-RS.
- Resource packs served by the server, Menu Forge menus. The plugin system is being rebuilt on WebAssembly.
- Web admin panel, RCON, Query.

What is still missing (player movement simulated by the server, loading by sub-chunks, water from generation that
does not flow, command blocks): [roadmap](https://pedrokarim.github.io/mc-rs/pages/roadmap.html).
Comparison method and results suite by suite: [Parity with BDS](https://pedrokarim.github.io/mc-rs/pages/parity.html).

Progress domain by domain, counted over everything BDS contains (blocks, items, entities, packets,
commands…): [inventory](dev-docs/40-INVENTAIRE-BDS.md), and its bars on the
[Overview page](https://pedrokarim.github.io/mc-rs/pages/overview.html#avancement).

## Download

| System | Latest version |
|---|---|
| Windows 10 and 11 (x64) | [mc-rs-windows-x64.zip](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-windows-x64.zip) |
| Linux x86_64 (glibc 2.35 or later) | [mc-rs-linux-x64.tar.gz](https://github.com/pedrokarim/mc-rs/releases/latest/download/mc-rs-linux-x64.tar.gz) |

Extract the archive, then run `start.bat` (Windows) or `./start.sh` (Linux). In Minecraft, add the server
`127.0.0.1`, port `19132`. The `LISEZMOI.txt` notice in the archive and the
[Install and run](https://pedrokarim.github.io/mc-rs/pages/install.html) page cover the next steps: firewall,
local network, access from the Internet. Versions and their changes are on the
[Releases](https://github.com/pedrokarim/mc-rs/releases) page.

## Building

```sh
cargo build --release
mkdir run
cd run
../target/release/mc-rs-server
```

On first launch, the server writes `server.toml` to its working directory, then keeps the worlds, the logs and
its databases there. In this repository, that directory is `run/`, ignored by git. To serve the repository's
packs and Menu Forge export:

```toml
[resource_pack]
directory = "../resource_packs"

[menu_forge]
directory = "../menu_forge/export"
```

All options: [Configuration](https://pedrokarim.github.io/mc-rs/pages/configuration.html), with a form that
writes the file.

## Web panel

<p align="center">
  <img src="docs/img/web-panel-dashboard.png" alt="Web panel dashboard" width="48%">
  <img src="docs/img/web-panel-console.png" alt="Web panel console" width="48%">
</p>

Off by default. Set `[webui] enabled = true` in `server.toml`, then open `http://127.0.0.1:8080`: the first visit
creates the administrator account. Details: [Web panel](https://pedrokarim.github.io/mc-rs/pages/web-panel.html).

## The repository

| Folder | Contents |
|---|---|
| `crates/` | The code: `mc-rs-server` (the executable), networking (`mc-rs-raknet`, `mc-rs-nethernet`, `mc-rs-crypto`), formats (`mc-rs-proto`, `mc-rs-nbt`), `mc-rs-command`, `mc-rs-console`, `mc-rs-webui`, `mc-rs-sim` |
| `resource_packs/`, `menu_forge/` | Packs and menus shipped as examples |
| `plugins/` | Empty until the WebAssembly plugin system |
| `scripts/` | Game data import, tools for comparing with BDS, site build |
| `docs/` | The documentation site, published on GitHub Pages |
| `dev-docs/` | Development notes, one per work item |

Checks before a commit:

```sh
cargo fmt && cargo clippy --all-targets -- -D warnings && cargo test
```

## Acknowledgements

Much of the server logic is inspired by PocketMine-MP, our main reference for how a server handles packets and
inventories. Thanks to Shoghi Cervantes for creating it and to the PMMP team led by dktapps for keeping it going.

Other projects were used as references along the way:

- Mojang's [bedrock-protocol-docs](https://github.com/Mojang/bedrock-protocol-docs) and
  [bedrock-samples](https://github.com/Mojang/bedrock-samples): packet schemas and vanilla data.
- [gophertunnel](https://github.com/Sandertv/gophertunnel): packet formats after 1.26.30, and the client behind
  the comparison bench.
- [dragonfly](https://github.com/df-mc/dragonfly), [CloudburstProtocol](https://github.com/CloudburstMC/Protocol)
  and [CloudburstData](https://github.com/CloudburstMC/Data).
- [Allay](https://github.com/AllayMC/Allay), [Nukkit](https://github.com/CloudburstMC/Nukkit) and
  [deepslate](https://github.com/misode/deepslate).

## License

[MIT](LICENSE). Minecraft is a trademark of Mojang; MC-RS is not affiliated with or endorsed by Mojang.
