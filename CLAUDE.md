# MC-RS pour Claude Code

Les règles du projet, communes à tous les agents, sont dans `AGENTS.md`, importé ci-dessous. Ce fichier
garde seulement ce qui est propre à Claude Code. Une règle qui vaut pour tous les agents s'écrit dans
`AGENTS.md`.

@AGENTS.md

## Propre à Claude Code

- Les skills du projet s'appellent par leur nom (`/build`, `/launch`, `/restart`, `/logs`, `/stop`,
  `/test`, `/commit`, `/update-protocol`, `/update-refs`). Ils viennent de `.agents/skills/` :
  `.claude/skills/` n'en contient que des liens, posés au démarrage de la session par le hook de
  `.claude/settings.json`. Un skill absent de la liste : lancer `node scripts/dev/sync-agent-skills.mjs`.
- `.claude/settings.json` est versionné et vaut pour tous ; les permissions personnelles vont dans
  `.claude/settings.local.json`, ignoré par git.
