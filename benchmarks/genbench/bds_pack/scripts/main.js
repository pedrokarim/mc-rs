// /mcrs:genbench sur BDS : le pendant de /genbench de mc-rs (crates/mc-rs-server/src/gen_bench/), pour filmer
// le même trajet sur les deux serveurs. Même compte à rebours, même chrono, même barre d'action.
//
// BDS ne donne aux scripts ni compteur de génération ni la liste des chunks envoyés au client.
// `Dimension.isChunkLoaded` ne voit que les chunks simulés autour du joueur (tick-distance, 57 chunks à 4 sur
// les 797 d'une vue de 16 le 2026-12-11), quel que soit ce que le client a reçu. La barre n'affiche donc que le
// chrono, la distance et la vitesse ; les chiffres de chunks des deux serveurs viennent du banc
// `bds-capture genbench`, qui mesure ce que reçoit un client.
import {
  CommandPermissionLevel,
  CustomCommandParamType,
  CustomCommandStatus,
  system,
  world,
} from "@minecraft/server";

const COMMAND = "mcrs:genbench";
const ACTION_ENUM = "mcrs:genbench_action";
const TICKS_PER_SECOND = 20;
// Un relevé toutes les 0,1 s, débits sur une seconde glissante : comme gen_bench/mod.rs.
const SAMPLE_EVERY_TICKS = 2;
const RATE_WINDOW_SAMPLES = 10;
const COUNTDOWN_TICKS = 60;
const MAX_SECONDS = 3600;

/** @type {null | {
 *   player: import("@minecraft/server").Player,
 *   durationTicks: number | undefined,
 *   phase: "countdown" | "running",
 *   countdownLeft: number,
 *   ticks: number,
 *   distance: number,
 *   last: { x: number, z: number },
 *   samples: { t: number, distance: number }[],
 *   runId: number,
 * }} */
let session = null;

system.beforeEvents.startup.subscribe(({ customCommandRegistry }) => {
  customCommandRegistry.registerEnum(ACTION_ENUM, ["start", "stop", "status"]);
  customCommandRegistry.registerCommand(
    {
      name: COMMAND,
      description: "Measure chunk loading while you explore",
      permissionLevel: CommandPermissionLevel.GameDirectors,
      cheatsRequired: false,
      mandatoryParameters: [{ name: ACTION_ENUM, type: CustomCommandParamType.Enum }],
      optionalParameters: [{ name: "seconds", type: CustomCommandParamType.Integer }],
    },
    (origin, action, seconds) => {
      switch (action) {
        case "start":
          return start(origin.sourceEntity, seconds);
        case "stop":
          return stop();
        default:
          return ok(status() ?? "No benchmark is running.");
      }
    },
  );
});

function ok(message) {
  return { status: CustomCommandStatus.Success, message };
}

function failure(message) {
  return { status: CustomCommandStatus.Failure, message };
}

function start(source, seconds) {
  if (session) {
    return failure("A benchmark is already running: /mcrs:genbench stop to end it.");
  }
  if (!source || source.typeId !== "minecraft:player") {
    return failure("/mcrs:genbench start must be run by a player: the benchmark follows them.");
  }
  if (seconds !== undefined && (!Number.isInteger(seconds) || seconds < 1 || seconds > MAX_SECONDS)) {
    return failure(`Duration must be a whole number of seconds between 1 and ${MAX_SECONDS}.`);
  }
  const player = source;
  // Le rappel de la commande s'exécute en mode restreint : l'état du jeu se change au tick suivant.
  system.run(() => {
    const { x, z } = player.location;
    session = {
      player,
      durationTicks: seconds === undefined ? undefined : seconds * TICKS_PER_SECOND,
      phase: "countdown",
      countdownLeft: COUNTDOWN_TICKS,
      ticks: 0,
      distance: 0,
      last: { x, z },
      samples: [],
      runId: system.runInterval(tick, 1),
    };
  });
  const length = seconds === undefined ? "until /mcrs:genbench stop" : `for ${seconds} s`;
  return ok(`Benchmark starts in 3 s, ${length}.`);
}

function stop() {
  if (!session) {
    return failure("No benchmark is running.");
  }
  const cancelled = session.phase === "countdown";
  system.run(() => (cancelled ? end() : finish()));
  return ok(cancelled ? "Benchmark cancelled." : "Benchmark stopped.");
}

function status() {
  if (!session) {
    return undefined;
  }
  if (session.phase === "countdown") {
    return `Benchmark starting in ${Math.ceil(session.countdownLeft / TICKS_PER_SECOND)} s.`;
  }
  return `Benchmark running: ${clock(session.ticks)}, ${thousands(Math.round(session.distance))} blocks travelled.`;
}

function tick() {
  const s = session;
  if (!s) {
    return;
  }
  if (!s.player.isValid) {
    end();
    return;
  }
  if (s.phase === "countdown") {
    countdownTick(s);
  } else {
    runningTick(s);
  }
}

function countdownTick(s) {
  const display = s.player.onScreenDisplay;
  if (s.countdownLeft % TICKS_PER_SECOND === 0) {
    // 3, 2, 1, puis GO : mêmes couleurs et mêmes durées que mc-rs (SetTitle::times(0, 25, 5)).
    display.setTitle(`§l§9${s.countdownLeft / TICKS_PER_SECOND}`, {
      fadeInDuration: 0,
      stayDuration: 25,
      fadeOutDuration: 5,
    });
  }
  s.countdownLeft--;
  if (s.countdownLeft === 0) {
    display.setTitle("§l§aGO", { fadeInDuration: 0, stayDuration: 25, fadeOutDuration: 5 });
    const { x, z } = s.player.location;
    s.last = { x, z };
    s.phase = "running";
  }
}

function runningTick(s) {
  s.ticks++;
  const { x, z } = s.player.location;
  s.distance += Math.hypot(x - s.last.x, z - s.last.z);
  s.last = { x, z };
  if (s.ticks % SAMPLE_EVERY_TICKS === 0) {
    s.samples.push({ t: s.ticks / TICKS_PER_SECOND, distance: s.distance });
    s.player.onScreenDisplay.setActionBar(hud(s));
  }
  if (s.durationTicks !== undefined && s.ticks >= s.durationTicks) {
    finish();
  }
}

// rate : valeur par seconde d'un champ des relevés, sur la dernière seconde.
function rate(samples, field) {
  const last = samples.at(-1);
  if (!last) {
    return 0;
  }
  const first = samples[samples.length - 1 - RATE_WINDOW_SAMPLES];
  const t0 = first ? first.t : 0;
  const v0 = first ? first[field] : 0;
  return last.t > t0 ? (last[field] - v0) / (last.t - t0) : 0;
}

function hud(s) {
  const limit = s.durationTicks === undefined ? "" : ` §8/ ${clock(s.durationTicks)}`;
  return [
    `§l§cBDS genbench§r  §f${clock(s.ticks)}${limit}`,
    `§7distance §f${thousands(Math.round(s.distance))} §7blocks §8| §f${rate(s.samples, "distance").toFixed(0)} §7blocks/s`,
  ].join("\n");
}

function finish() {
  const s = session;
  if (!s) {
    return;
  }
  const seconds = s.ticks / TICKS_PER_SECOND;
  const speed = seconds > 0 ? s.distance / seconds : 0;
  const summary = `§cgenbench§r §7finished: §f${seconds.toFixed(1)} s§7, §f${thousands(Math.round(s.distance))}§7 blocks travelled (§f${speed.toFixed(1)}§7 blocks/s)`;
  if (s.player.isValid) {
    s.player.sendMessage(summary);
  }
  // Une ligne par mesure dans le journal du contenu (content-log-file-enabled) pour garder les chiffres.
  console.warn(
    `[genbench] ${JSON.stringify({ player: s.player.isValid ? s.player.name : undefined, seconds, distance_blocks: s.distance, speed_blocks_per_s: speed })}`,
  );
  end();
}

function end() {
  if (session) {
    system.clearRun(session.runId);
    session = null;
  }
}

// clock : « mm:ss.d », comme gen_bench::clock de mc-rs.
function clock(ticks) {
  const tenths = Math.floor(ticks / 2);
  const minutes = Math.floor(tenths / 600);
  const secs = Math.floor((tenths % 600) / 10);
  return `${String(minutes).padStart(2, "0")}:${String(secs).padStart(2, "0")}.${tenths % 10}`;
}

// thousands : « 3,419 », comme les nombres de mc-rs.
function thousands(n) {
  return String(n).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
}
