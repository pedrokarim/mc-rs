"""Informations d'une release de MC-RS, lues dans le dépôt (jamais recopiées à la main).

    python scripts/release/release_info.py version     version de MC-RS ([workspace.package] du Cargo.toml)
    python scripts/release/release_info.py minecraft   MINECRAFT_VERSION de crates/mc-rs-proto/src/lib.rs
    python scripts/release/release_info.py protocol    CURRENT_PROTOCOL de crates/mc-rs-proto/src/lib.rs
    python scripts/release/release_info.py notes       texte de la release GitHub : téléchargements, démarrage,
                                                       puis l'entrée de la version dans dev-docs/43-VERSIONS.md
    python scripts/release/release_info.py check-tag <tag>   échoue si le tag n'est pas v<version>

Règles et procédure : dev-docs/43-VERSIONS.md.
"""

import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REPOSITORY = "https://github.com/pedrokarim/mc-rs"


def version() -> str:
    with (ROOT / "Cargo.toml").open("rb") as f:
        return tomllib.load(f)["workspace"]["package"]["version"]


def proto_constant(name: str) -> str:
    source = (ROOT / "crates" / "mc-rs-proto" / "src" / "lib.rs").read_text(encoding="utf-8")
    match = re.search(rf"pub const {name}: [^=]+= \"?([^\";]+)\"?;", source)
    if not match:
        sys.exit(f"{name} introuvable dans mc-rs-proto")
    return match.group(1)


def journal_entry(ver: str) -> str:
    """Entrée `### <version> – <date>` du journal des versions, sans son titre."""
    doc = (ROOT / "dev-docs" / "43-VERSIONS.md").read_text(encoding="utf-8")
    match = re.search(rf"^### {re.escape(ver)} – .*?\n(.*?)(?=^### |\Z)", doc, re.S | re.M)
    if not match:
        sys.exit(f"pas d'entrée {ver} dans le journal de dev-docs/43-VERSIONS.md")
    # Les liens du journal sont relatifs à dev-docs/ ; sur GitHub, ils pointent vers le tag de la release.
    return re.sub(r"\]\((?!https?:)([^)]+)\)", rf"]({REPOSITORY}/blob/v{ver}/dev-docs/\1)", match.group(1)).strip()


def unwrap(markdown: str) -> str:
    """Rejoint les lignes coupées d'un paragraphe ou d'un élément de liste : GitHub affiche chaque retour à la
    ligne d'une release comme un saut de ligne."""
    lines: list[str] = []
    for line in markdown.split("\n"):
        starts_block = not line.strip() or re.match(r"(- |\d+\. |\||#)", line.lstrip())
        if lines and lines[-1].strip() and not starts_block and not lines[-1].lstrip().startswith(("|", "#")):
            lines[-1] = lines[-1].rstrip() + " " + line.strip()
        else:
            lines.append(line)
    return "\n".join(lines)


def notes() -> str:
    ver, minecraft, protocol = version(), proto_constant("MINECRAFT_VERSION"), proto_constant("CURRENT_PROTOCOL")
    return unwrap(f"""Serveur Minecraft Bedrock écrit en Rust, en bêta. Pour le client **Minecraft Bedrock {minecraft}**
(protocole {protocol}) ; les autres versions du jeu sont refusées à la connexion.

## Télécharger

| Système | Archive |
|---|---|
| Windows 10 et 11 (x64) | [`mc-rs-windows-x64.zip`]({REPOSITORY}/releases/download/v{ver}/mc-rs-windows-x64.zip) |
| Linux x86_64 (glibc 2.35 ou plus récente : Ubuntu 22.04, Debian 12 et suivantes) | [`mc-rs-linux-x64.tar.gz`]({REPOSITORY}/releases/download/v{ver}/mc-rs-linux-x64.tar.gz) |

Chaque archive a son fichier `.sha256`.

## Démarrer

1. Extraire l'archive dans un dossier.
2. Windows : double-cliquer sur `start.bat` (exécutable non signé : « Informations complémentaires », puis
   « Exécuter quand même »). Linux : `./start.sh`.
3. Dans Minecraft : Jouer, Serveurs, Ajouter un serveur, adresse `127.0.0.1` (ou l'IP de l'ordinateur du
   serveur sur le réseau local), port `19132`. Accepter la demande de confiance à la première connexion.

Au premier démarrage, le serveur crée `server.toml` (réglages commentés), le monde et les journaux dans son
dossier. `LISEZMOI.txt`, dans l'archive, explique comment ouvrir le serveur aux joueurs d'Internet.

## Changements

{journal_entry(ver)}

Signaler un bug : [issues]({REPOSITORY}/issues), avec le journal du jour (`logs/server.<date>.log`) et, après
un plantage, le fichier `logs/CRASH-*.log`.
""")


def main() -> None:
    sys.stdout.reconfigure(encoding="utf-8")
    command = sys.argv[1] if len(sys.argv) > 1 else ""
    if command == "version":
        print(version())
    elif command == "minecraft":
        print(proto_constant("MINECRAFT_VERSION"))
    elif command == "protocol":
        print(proto_constant("CURRENT_PROTOCOL"))
    elif command == "notes":
        print(notes())
    elif command == "check-tag" and len(sys.argv) == 3:
        if sys.argv[2] != f"v{version()}":
            sys.exit(f"le tag {sys.argv[2]} ne correspond pas à la version du Cargo.toml (v{version()})")
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main()
