#!/usr/bin/env node
/*
 * Rend les skills du dépôt visibles par Claude Code.
 *
 * Une seule copie de chaque skill, dans `.agents/skills/<nom>/` : Codex et Copilot les lisent là.
 * Claude Code ne lit que `.claude/skills/` ; ce script y pose un lien (jonction sous Windows, lien
 * symbolique ailleurs) vers chaque skill, et retire les liens dont le skill a disparu. Les liens ne sont
 * pas versionnés (`.claude/skills/` est ignoré par git).
 *
 * Usage :
 *   node scripts/dev/sync-agent-skills.mjs          compte rendu complet
 *   node scripts/dev/sync-agent-skills.mjs --hook   n'écrit que les problèmes (hook SessionStart)
 *
 * Le script ne remplace jamais un vrai dossier de `.claude/skills/` : il le signale et n'y touche pas.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const source = path.join(root, '.agents', 'skills');
const claudeSkills = path.join(root, '.claude', 'skills');
const hook = process.argv.includes('--hook');

/** Cible absolue d'un lien, ou null si `where` n'est pas un lien. */
function linkTarget(where) {
  try {
    if (!fs.lstatSync(where).isSymbolicLink()) return null;
    return path.resolve(path.dirname(where), fs.readlinkSync(where));
  } catch {
    return null;
  }
}

function listSkills() {
  if (!fs.existsSync(source)) return [];
  return fs
    .readdirSync(source, { withFileTypes: true })
    .filter((entry) => entry.isDirectory() && fs.existsSync(path.join(source, entry.name, 'SKILL.md')))
    .map((entry) => entry.name)
    .sort();
}

/** Pose le lien `where` vers `target` ; rend ce qui a été fait, ou un problème préfixé par « ! ». */
function ensureLink(where, target) {
  const current = linkTarget(where);
  if (current && path.resolve(current) === path.resolve(target)) return 'déjà lié';
  if (current) {
    fs.rmSync(where, { force: true });
  } else if (fs.existsSync(where)) {
    return '! vrai dossier à la place du lien, non remplacé : à comparer avec .agents/skills à la main';
  }
  // Une jonction ne demande pas de droits administrateur sous Windows ; ailleurs, le type est ignoré.
  fs.symlinkSync(target, where, 'junction');
  return 'lié';
}

fs.mkdirSync(claudeSkills, { recursive: true });
const report = [];
const skills = listSkills();
for (const name of skills) {
  report.push(`${name} : ${ensureLink(path.join(claudeSkills, name), path.join(source, name))}`);
}
for (const name of fs.readdirSync(claudeSkills)) {
  const where = path.join(claudeSkills, name);
  const target = linkTarget(where);
  if (target && path.resolve(target).startsWith(source) && !fs.existsSync(target)) {
    fs.rmSync(where, { force: true });
    report.push(`${name} : lien mort retiré`);
  }
}

const problems = report.filter((line) => line.includes(': !'));
if (!hook) {
  console.log(`Skills dans .agents/skills : ${skills.length}`);
  for (const line of report) console.log(`- ${line}`);
} else if (problems.length) {
  console.log(`sync-agent-skills : ${problems.join(' ; ')}`);
}
process.exitCode = problems.length ? 1 : 0;
