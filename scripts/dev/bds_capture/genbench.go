package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"html"
	"log"
	"math"
	"os"
	"path/filepath"
	"strings"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"golang.org/x/oauth2"
)

// genbench compare le chargement des chunks de mc-rs et de BDS du point de vue d'un client. Le même bot, sur un
// monde neuf de même graine, passe trois épreuves sur chaque serveur : l'arrivée (vue chargée depuis la
// connexion), le vol au même cap et à la même vitesse, puis une téléportation loin de tout terrain généré. Il
// relève toutes les 0,1 s les chunks dont le terrain est arrivé et la part du disque de vue chargée. BDS n'expose
// aucun compteur de génération : seul ce que reçoit le client se compare ; `/genbench` (dans mc-rs) mesure en
// plus le côté serveur. Les deux serveurs passent l'un après l'autre, par NetherNet, le transport du vrai
// client : BDS 1.26.70 n'a plus de RakNet, et n'admet en NetherNet qu'un compte Xbox (jeton enregistré hors du
// dépôt, voir auth.go). mc-rs est mesuré par le même transport et le même compte.
func genbench(args []string) {
	fs := flag.NewFlagSet("genbench", flag.ExitOnError)
	root := fs.String("root", findRepoRoot(), "racine du dépôt mc-rs")
	targets := fs.String("targets", "mcrs,bds", "serveurs mesurés, dans l'ordre : mcrs, bds")
	seed := fs.String("seed", "6729646923917737240", "graine du monde, la même pour les deux serveurs")
	viewDistance := fs.Int("view-distance", 16, "distance de vue des deux serveurs, en chunks")
	spawn := fs.Duration("spawn", 30*time.Second, "durée de l'épreuve d'arrivée, depuis la connexion")
	duration := fs.Duration("duration", 30*time.Second, "durée du vol mesuré")
	sprint := fs.Bool("sprint", true, "vol en sprint (21,7 blocs/s) plutôt qu'au pas (10,85 blocs/s)")
	angle := fs.Float64("angle", 0, "cap du vol, en degrés (0 : vers +Z)")
	teleport := fs.Int("teleport", 20000, "téléportation en (n, y, n) après le vol ; 0 : pas d'épreuve de téléportation")
	teleportFor := fs.Duration("teleport-for", 40*time.Second, "durée de l'épreuve de téléportation au plus")
	bdsExe := fs.String("bds", "", "bedrock_server.exe d'une copie de BDS réservée au banc (défaut : run/bds-bench/)")
	mcrsExe := fs.String("mcrs", "", "binaire de mc-rs (défaut : target/release/mc-rs-server.exe)")
	mcrsDir := fs.String("mcrs-dir", "", "dossier d'exécution de mc-rs pour la mesure (défaut : run/load)")
	mcrsPort := fs.Int("mcrs-port", 19145, "port de mc-rs (et de sa signalisation NetherNet)")
	bdsPort := fs.Int("bds-port", 19150, "server-port de BDS (et de sa signalisation NetherNet)")
	bdsPort6 := fs.Int("bds-port6", 19151, "server-portv6 de BDS")
	bdsUDP := fs.Int("bds-udp", 19152, "port UDP WebRTC de BDS (server-udp-ports)")
	out := fs.String("out", "", "préfixe des résultats, sans extension (défaut : run/genbench/compare-<date>)")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft du compte Xbox du bot")
	fs.Parse(args)

	src, err := tokenSource(*tokenPath)
	if err != nil {
		log.Fatalf("jeton Xbox : %v", err)
	}
	r := *root
	pick := func(v, def string) string {
		if v != "" {
			return v
		}
		return filepath.Join(r, def)
	}
	cfg := genbenchConfig{
		seed:  *seed,
		src:   src,
		spawn: *spawn, flight: *duration, sprint: *sprint, angle: *angle * math.Pi / 180,
		teleport: *teleport, teleportFor: *teleportFor,
		bds: bdsServer{exe: pick(*bdsExe, "run/bds-bench/bedrock_server.exe"), port: *bdsPort, portV6: *bdsPort6,
			udpPort: *bdsUDP, levelName: "genbench", viewDistance: *viewDistance, maxPlayers: 4},
		mcrs: mcrsServer{exe: pick(*mcrsExe, "target/release/mc-rs-server.exe"), dir: pick(*mcrsDir, "run/load"),
			port: *mcrsPort, viewDistance: *viewDistance, world: "genbench", maxPlayers: 4},
	}
	prefix := *out
	if prefix == "" {
		prefix = filepath.Join(r, "run", "genbench", "compare-"+time.Now().Format("2006-01-02_15-04-05"))
	}
	cfg.dir = filepath.Dir(prefix)
	if err := os.MkdirAll(cfg.dir, 0o755); err != nil {
		log.Fatal(err)
	}

	report := genbenchReport{Format: 1, Machine: machineInfo(), Seed: *seed, ViewDistance: *viewDistance,
		Spawn: spawn.Seconds(), Duration: duration.Seconds(), Sprint: *sprint, Angle: *angle, Teleport: *teleport,
		StartedAt: time.Now().Format(time.RFC3339)}
	for _, target := range strings.Split(*targets, ",") {
		target = strings.TrimSpace(target)
		log.Printf("== %s", target)
		run := runGenbench(target, cfg)
		if run.Error != "" {
			log.Printf("[%s] %s", target, run.Error)
		} else {
			s := run.Summary
			log.Printf("[%s] arrivée : vue complète après %s ; vol : %d chunks (%.0f/s, pic %.0f/s), vue %.0f %% en moyenne, %.0f blocs à %.1f blocs/s, %d corrections ; téléportation : 50 %% après %s, 90 %% après %s, 100 %% après %s",
				target, seconds(s.SpawnFullS), s.Chunks, s.ChunksPerS, s.ChunksPerSPeak, s.ViewLoadedMeanPct,
				s.Distance, s.Speed, s.Corrections, seconds(s.Teleport50S), seconds(s.Teleport90S), seconds(s.Teleport100S))
		}
		report.Runs = append(report.Runs, run)
	}
	data, _ := json.MarshalIndent(report, "", "  ")
	if err := os.WriteFile(prefix+".json", data, 0o644); err != nil {
		log.Fatal(err)
	}
	if err := os.WriteFile(prefix+".html", []byte(report.html()), 0o644); err != nil {
		log.Fatal(err)
	}
	log.Printf("résultats : %s.json et %s.html", prefix, prefix)
}

type genbenchConfig struct {
	seed          string
	src           oauth2.TokenSource
	spawn, flight time.Duration
	sprint        bool
	angle         float64 // radians, 0 vers +Z
	teleport      int
	teleportFor   time.Duration
	bds           bdsServer
	mcrs          mcrsServer
	dir           string
}

type genbenchReport struct {
	Format       int     `json:"format"`
	StartedAt    string  `json:"started_at"`
	Machine      string  `json:"machine"`
	Seed         string  `json:"seed"`
	ViewDistance int     `json:"view_distance"`
	Spawn        float64 `json:"spawn_s"`
	Duration     float64 `json:"duration_s"`
	Sprint       bool    `json:"sprint"`
	Angle        float64 `json:"angle_deg"`
	// Téléportation en (n, y, n) après le vol ; 0 : pas d'épreuve.
	Teleport int           `json:"teleport"`
	Runs     []genbenchRun `json:"runs"`
}

type genbenchRun struct {
	Target string `json:"target"`
	Error  string `json:"error,omitempty"`
	// Rayon de vue accordé au bot par le serveur (ChunkRadiusUpdated).
	ChunkRadius int             `json:"chunk_radius"`
	Summary     genbenchSummary `json:"summary"`
	// Relevés de chaque épreuve, comptés depuis son début (la connexion pour l'arrivée).
	Spawn    []genbenchSample `json:"spawn"`
	Samples  []genbenchSample `json:"samples"`
	Teleport []genbenchSample `json:"teleport,omitempty"`
}

// genbenchSample : un relevé. Mêmes noms de champs que les relevés de `/genbench` (gen_bench/report.rs) pour
// ce que le client voit ; `sent` y compte les chunks envoyés, ici ceux dont le terrain est arrivé.
type genbenchSample struct {
	T         float64 `json:"t"`
	Sent      int64   `json:"sent"`
	InView    int     `json:"in_view"`
	ViewTotal int     `json:"view_total"`
	Distance  float64 `json:"distance"`
	X         float64 `json:"x"`
	Z         float64 `json:"z"`
}

type genbenchSummary struct {
	// Arrivée : secondes depuis la connexion jusqu'à la vue complète (absent : jamais pendant l'épreuve).
	SpawnFullS      *float64 `json:"spawn_full_s,omitempty"`
	SpawnLoadedPct  float64  `json:"spawn_loaded_pct"`
	Chunks          int64    `json:"chunks"`
	ChunksPerS      float64  `json:"chunks_per_s"`
	ChunksPerSPeak  float64  `json:"chunks_per_s_peak"`
	ViewLoadedFinal float64  `json:"view_loaded_final_pct"`
	// Moyenne et minimum de la vue chargée pendant le vol.
	ViewLoadedMeanPct float64 `json:"view_loaded_mean_pct"`
	ViewLoadedMinPct  float64 `json:"view_loaded_min_pct"`
	Distance          float64 `json:"distance_blocks"`
	Speed             float64 `json:"speed_blocks_per_s"`
	Corrections       int64   `json:"corrections"`
	// Téléportation : secondes jusqu'à 50, 90 et 100 % de la vue chargée.
	Teleport50S        *float64 `json:"teleport_50_s,omitempty"`
	Teleport90S        *float64 `json:"teleport_90_s,omitempty"`
	Teleport100S       *float64 `json:"teleport_100_s,omitempty"`
	TeleportChunksPerS float64  `json:"teleport_chunks_per_s"`
}

const genbenchSampleEvery = 100 * time.Millisecond

// genbenchRateWindow : relevés d'une seconde, pour les débits.
const genbenchRateWindow = int(time.Second / genbenchSampleEvery)

func runGenbench(target string, cfg genbenchConfig) genbenchRun {
	run := genbenchRun{Target: target}
	world := worldConfig{Seed: cfg.seed, Gamemode: "creative"}.withDefaults()
	logPath := filepath.Join(cfg.dir, fmt.Sprintf("compare-%s.log", target))
	var server *serverProc
	var err error
	var port int
	switch target {
	case "mcrs":
		// Le passage en spectateur se fait depuis la console : le bot n'a pas besoin d'être opérateur.
		server, err = cfg.mcrs.start(world, logPath, nil)
		port = cfg.mcrs.port
	case "bds":
		server, err = cfg.bds.start(world, logPath)
		port = cfg.bds.port
	default:
		err = fmt.Errorf("serveur inconnu %q (mcrs ou bds)", target)
	}
	if err == nil {
		err = server.waitReady(3 * time.Minute)
	}
	if server != nil {
		defer server.stop("stop", 30*time.Second)
	}
	if err != nil {
		run.Error = err.Error()
		return run
	}
	connected := time.Now()
	bot, err := dialLoadBot("nethernet", fmt.Sprintf("http://127.0.0.1:%d", port), "", cfg.src, true)
	if err != nil {
		run.Error = "connexion : " + err.Error()
		return run
	}
	defer bot.close()
	run.ChunkRadius = bot.conn.ChunkRadius()

	// Arrivée : relevés depuis la connexion, pendant que le serveur passe le bot en spectateur (ni collision ni
	// gravité : il vole ensuite à hauteur fixe).
	go spectator(server)
	run.Spawn = bot.record(connected, cfg.spawn, run.ChunkRadius, nil)

	// Vol.
	bot.mu.Lock()
	bot.sprint = cfg.sprint
	bot.mu.Unlock()
	bot.resetCounters()
	bot.fly(cfg.angle)
	run.Samples = bot.record(time.Now(), cfg.flight, run.ChunkRadius, nil)
	bot.mu.Lock()
	corrections := bot.corrections
	bot.flying = false
	y := bot.pos.Y()
	bot.mu.Unlock()

	// Téléportation loin de tout terrain généré ; fin dès que la vue est complète.
	if cfg.teleport != 0 {
		bot.resetCounters()
		start := time.Now()
		server.console(fmt.Sprintf("tp @a %d %.1f %d", cfg.teleport, y, cfg.teleport), 3*time.Second)
		target := mgl32.Vec3{float32(cfg.teleport), y, float32(cfg.teleport)}
		run.Teleport = bot.record(start, cfg.teleportFor, run.ChunkRadius, func(s genbenchSample) bool {
			return s.InView == s.ViewTotal && math.Hypot(s.X-float64(target.X()), s.Z-float64(target.Z())) < 16
		})
	}
	run.Summary = summarizeGenbench(run, corrections)
	return run
}

// spectator passe le bot en spectateur. mc-rs répond « No targets matched selector » tant que le joueur n'est
// pas encore en jeu : la commande est reprise jusqu'à ce qu'elle trouve le bot.
func spectator(server *serverProc) {
	for range 20 {
		if out := server.console("gamemode spectator @a", 3*time.Second); !strings.Contains(out, "No targets") {
			return
		}
		time.Sleep(500 * time.Millisecond)
	}
}

// record relève l'état du bot toutes les 0,1 s depuis start, pendant length au plus ; done arrête les relevés
// plus tôt.
func (b *loadBot) record(start time.Time, length time.Duration, radius int, done func(genbenchSample) bool) []genbenchSample {
	b.mu.Lock()
	completed0 := b.completed
	b.mu.Unlock()
	var samples []genbenchSample
	ticker := time.NewTicker(genbenchSampleEvery)
	defer ticker.Stop()
	for range ticker.C {
		elapsed := time.Since(start)
		b.mu.Lock()
		d := b.pos.Sub(b.measureFrom)
		inView, total := b.viewCoverage(radius)
		s := genbenchSample{
			T:         math.Round(elapsed.Seconds()*1000) / 1000,
			Sent:      b.completed - completed0,
			InView:    inView,
			ViewTotal: total,
			Distance:  math.Hypot(float64(d[0]), float64(d[2])),
			X:         float64(b.pos.X()),
			Z:         float64(b.pos.Z()),
		}
		b.mu.Unlock()
		samples = append(samples, s)
		if elapsed >= length || (done != nil && done(s)) {
			return samples
		}
	}
	return samples
}

// viewCoverage : colonnes complètes dans le disque de vue autour du chunk du bot, et taille du disque (même
// forme que `Connection::order_chunks` de mc-rs). Appelé sous b.mu.
func (b *loadBot) viewCoverage(radius int) (int, int) {
	cx := int32(math.Floor(float64(b.pos.X()))) >> 4
	cz := int32(math.Floor(float64(b.pos.Z()))) >> 4
	r := int32(radius)
	inView, total := 0, 0
	for dx := -r; dx <= r; dx++ {
		for dz := -r; dz <= r; dz++ {
			if dx*dx+dz*dz > r*r {
				continue
			}
			total++
			if b.complete[protocol.ChunkPos{cx + dx, cz + dz}] {
				inView++
			}
		}
	}
	return inView, total
}

func loadedPct(s genbenchSample) float64 {
	return float64(s.InView) * 100 / float64(max(s.ViewTotal, 1))
}

// genbenchRates : chunks par seconde sur une seconde glissante, à chaque relevé.
func genbenchRates(samples []genbenchSample) []float64 {
	rates := make([]float64, len(samples))
	for i, s := range samples {
		t0, v0 := 0.0, int64(0)
		if j := i - genbenchRateWindow; j >= 0 {
			t0, v0 = samples[j].T, samples[j].Sent
		}
		if dt := s.T - t0; dt > 0 {
			rates[i] = float64(s.Sent-v0) / dt
		}
	}
	return rates
}

// firstReaching : temps du premier relevé où la vue chargée atteint pct, ou nil.
func firstReaching(samples []genbenchSample, pct float64) *float64 {
	for _, s := range samples {
		if loadedPct(s) >= pct-1e-9 {
			t := s.T
			return &t
		}
	}
	return nil
}

func summarizeGenbench(run genbenchRun, corrections int64) genbenchSummary {
	var s genbenchSummary
	if n := len(run.Spawn); n > 0 {
		s.SpawnFullS = firstReaching(run.Spawn, 100)
		s.SpawnLoadedPct = loadedPct(run.Spawn[n-1])
	}
	if n := len(run.Samples); n > 0 {
		last := run.Samples[n-1]
		seconds := math.Max(last.T, 1e-9)
		s.Chunks = last.Sent
		s.ChunksPerS = float64(last.Sent) / seconds
		s.ViewLoadedFinal = loadedPct(last)
		s.ViewLoadedMinPct = 100
		s.Distance = last.Distance
		s.Speed = last.Distance / seconds
		s.Corrections = corrections
		for _, r := range genbenchRates(run.Samples) {
			s.ChunksPerSPeak = math.Max(s.ChunksPerSPeak, r)
		}
		var sum float64
		for _, x := range run.Samples {
			p := loadedPct(x)
			sum += p
			s.ViewLoadedMinPct = math.Min(s.ViewLoadedMinPct, p)
		}
		s.ViewLoadedMeanPct = sum / float64(n)
	}
	if n := len(run.Teleport); n > 0 {
		// Les premiers relevés précèdent l'arrivée du bot à destination : seuls comptent ceux d'après.
		var there []genbenchSample
		for _, x := range run.Teleport {
			if x.Distance > 1000 {
				there = append(there, x)
			}
		}
		s.Teleport50S = firstReaching(there, 50)
		s.Teleport90S = firstReaching(there, 90)
		s.Teleport100S = firstReaching(there, 100)
		last := run.Teleport[n-1]
		s.TeleportChunksPerS = float64(last.Sent) / math.Max(last.T, 1e-9)
	}
	return s
}

// seconds : durée en secondes pour le journal, « jamais » si absente.
func seconds(v *float64) string {
	if v == nil {
		return "jamais"
	}
	return fmt.Sprintf("%.1f s", *v)
}

// secondsEN : la même chose pour le rapport, en anglais.
func secondsEN(v *float64) string {
	if v == nil {
		return "not reached"
	}
	return fmt.Sprintf("%.1f s", *v)
}

// genbenchColors : couleur de chaque serveur dans les graphiques.
var genbenchColors = map[string]string{"mcrs": "#1f4fd1", "bds": "#c2410c"}

var genbenchNames = map[string]string{"mcrs": "mc-rs", "bds": "BDS"}

func (r genbenchReport) html() string {
	var tiles, rows strings.Builder
	var spawnSeries, loadSeries, rateSeries, tpSeries []chartSeries
	for _, run := range r.Runs {
		name := genbenchNames[run.Target]
		if name == "" {
			name = run.Target
		}
		color := genbenchColors[run.Target]
		if color == "" {
			color = "#6b7280"
		}
		if run.Error != "" {
			fmt.Fprintf(&rows, "<tr><th scope=\"row\">%s</th><td colspan=\"7\">%s</td></tr>", html.EscapeString(name), html.EscapeString(run.Error))
			continue
		}
		s := run.Summary
		fmt.Fprintf(&tiles, "<div class=\"figure\"><p class=\"label\" style=\"color:%s\">%s</p><p class=\"value\">%s</p><p class=\"detail\">to load the whole view after a teleport, %.0f%% of the view loaded on average in flight</p></div>",
			color, html.EscapeString(name), secondsEN(s.Teleport100S), s.ViewLoadedMeanPct)
		fmt.Fprintf(&rows, "<tr><th scope=\"row\">%s</th><td>%s</td><td>%.0f</td><td>%.0f</td><td>%.0f%% / %.0f%%</td><td>%.1f</td><td>%d</td><td>%s / %s / %s</td></tr>",
			html.EscapeString(name), secondsEN(s.SpawnFullS), s.ChunksPerS, s.ChunksPerSPeak, s.ViewLoadedMeanPct,
			s.ViewLoadedMinPct, s.Speed, s.Corrections, secondsEN(s.Teleport50S), secondsEN(s.Teleport90S), secondsEN(s.Teleport100S))
		rates := genbenchRates(run.Samples)
		var ratePts, loadPts, spawnPts, tpPts [][2]float64
		for i, x := range run.Samples {
			ratePts = append(ratePts, [2]float64{x.T, rates[i]})
			loadPts = append(loadPts, [2]float64{x.T, loadedPct(x)})
		}
		for _, x := range run.Spawn {
			spawnPts = append(spawnPts, [2]float64{x.T, loadedPct(x)})
		}
		for _, x := range run.Teleport {
			tpPts = append(tpPts, [2]float64{x.T, loadedPct(x)})
		}
		spawnSeries = append(spawnSeries, chartSeries{name, color, spawnPts})
		loadSeries = append(loadSeries, chartSeries{name, color, loadPts})
		rateSeries = append(rateSeries, chartSeries{name, color, ratePts})
		tpSeries = append(tpSeries, chartSeries{name, color, tpPts})
	}
	mode := "walking flight (10.85 blocks/s)"
	if r.Sprint {
		mode = "sprint flight (21.7 blocks/s)"
	}
	context := fmt.Sprintf("%s · seed %s · view distance %d · %s for %.0f s · heading %.0f° · %s",
		r.StartedAt, r.Seed, r.ViewDistance, mode, r.Duration, r.Angle, r.Machine)
	charts := svgChart("Teleport: view loaded (%)", "seconds after the teleport", tpSeries, 100) +
		svgChart("Flight: view loaded (%)", "seconds of flight", loadSeries, 100) +
		svgChart("Flight: chunks a second", "seconds of flight", rateSeries, 0) +
		svgChart("Join: view loaded (%)", "seconds after connecting", spawnSeries, 100)
	if r.Teleport == 0 {
		charts = svgChart("Flight: view loaded (%)", "seconds of flight", loadSeries, 100) +
			svgChart("Flight: chunks a second", "seconds of flight", rateSeries, 0) +
			svgChart("Join: view loaded (%)", "seconds after connecting", spawnSeries, 100)
	}
	return fmt.Sprintf(`<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>mc-rs vs BDS chunk loading</title>
<style>
  :root { color-scheme: light; --ink: #111827; --muted: #6b7280; --line: #e5e7eb; }
  * { box-sizing: border-box; }
  body { margin: 0; font: 15px/1.5 system-ui, -apple-system, "Segoe UI", sans-serif; color: var(--ink); background: #fafaf9; }
  main { max-width: 1040px; margin: 0 auto; padding: 32px 20px 48px; }
  h1 { margin: 0; font-size: 28px; letter-spacing: -0.01em; }
  .context { margin: 6px 0 12px; color: var(--muted); overflow-wrap: anywhere; }
  .method { margin: 0 0 24px; max-width: 72ch; }
  .figures { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(220px, 100%%), 1fr)); gap: 12px; margin-bottom: 24px; }
  .figure { min-width: 0; padding: 14px 16px; background: #fff; border: 1px solid var(--line); border-radius: 8px; }
  .figure p { margin: 0; overflow-wrap: anywhere; }
  .label { font-weight: 650; }
  .value { font-size: 30px; font-weight: 650; font-variant-numeric: tabular-nums; }
  .detail { color: var(--muted); font-size: 13px; }
  .table { overflow-x: auto; overflow-y: hidden; margin-bottom: 24px; background: #fff; border: 1px solid var(--line); border-radius: 8px; }
  table { width: 100%%; border-collapse: collapse; font-variant-numeric: tabular-nums; }
  th, td { padding: 10px 14px; text-align: right; border-bottom: 1px solid var(--line); white-space: nowrap; }
  th:first-child, td:first-child { text-align: left; }
  thead th { color: var(--muted); font-weight: 500; font-size: 13px; }
  tbody tr:last-child th, tbody tr:last-child td { border-bottom: 0; }
  section { margin-bottom: 24px; padding: 16px; background: #fff; border: 1px solid var(--line); border-radius: 8px; }
  h2 { margin: 0 0 8px; font-size: 16px; }
  .legend { display: flex; flex-wrap: wrap; gap: 16px; margin: 0 0 8px; color: var(--muted); font-size: 13px; }
  .legend span::before { content: ""; display: inline-block; width: 14px; height: 3px; margin-right: 6px; vertical-align: middle; background: var(--c); }
  svg { display: block; width: 100%%; height: auto; max-width: 100%%; }
  svg text { font: 14px system-ui, sans-serif; fill: var(--muted); }
</style>
</head>
<body>
<main>
<h1>Chunk loading: mc-rs vs BDS</h1>
<p class="context">%s</p>
<p class="method">The same bot, connected over NetherNet like the real client, plays the same three tests on each server, one server after the other, each on a fresh world with the same seed: joining, flying a straight line, then a teleport to (%d, %d), far from any generated terrain. A chunk counts once its terrain has arrived: the full LevelChunk from mc-rs, the sub-chunk response from BDS (which the bot requests like the real client). Client-side chunk generation is off on BDS.</p>
<div class="figures">%s</div>
<div class="table"><table>
<thead><tr><th scope="col">Server</th><th scope="col">Join: whole view after</th><th scope="col">Flight chunks/s</th><th scope="col">Peak/s</th><th scope="col">View loaded mean / min</th><th scope="col">Blocks/s</th><th scope="col">Corrections</th><th scope="col">Teleport: 50%% / 90%% / 100%% after</th></tr></thead>
<tbody>%s</tbody>
</table></div>
%s
</main>
</body>
</html>
`, html.EscapeString(context), r.Teleport, r.Teleport, tiles.String(), rows.String(), charts)
}

type chartSeries struct {
	label, color string
	points       [][2]float64
}

// svgChart : courbes en SVG, temps en secondes ; yMax fixe le haut de l'axe (0 : maximum des données arrondi).
func svgChart(title, xLabel string, series []chartSeries, yMax float64) string {
	const w, h, left, right, top, bottom = 960.0, 280.0, 52.0, 16.0, 12.0, 50.0
	tMax, dataMax := 1.0, 0.0
	for _, s := range series {
		for _, p := range s.points {
			tMax = math.Max(tMax, p[0])
			dataMax = math.Max(dataMax, p[1])
		}
	}
	yTop := yMax
	if yTop <= 0 {
		yTop = niceCeiling(dataMax)
	}
	x := func(t float64) float64 { return left + t/tMax*(w-left-right) }
	y := func(v float64) float64 { return top + (1-math.Min(v, yTop)/yTop)*(h-top-bottom) }
	var b strings.Builder
	fmt.Fprintf(&b, "<section><h2>%s</h2><p class=\"legend\">", html.EscapeString(title))
	for _, s := range series {
		fmt.Fprintf(&b, "<span style=\"--c: %s\">%s</span>", s.color, html.EscapeString(s.label))
	}
	fmt.Fprintf(&b, "</p><svg viewBox=\"0 0 %.0f %.0f\" role=\"img\" aria-label=\"%s\">", w, h, html.EscapeString(title))
	step := niceCeiling(yTop / 5)
	for v := 0.0; v <= yTop+1e-9; v += step {
		fmt.Fprintf(&b, "<line x1=\"%.0f\" x2=\"%.0f\" y1=\"%.1f\" y2=\"%.1f\" stroke=\"#e5e7eb\"/><text x=\"%.0f\" y=\"%.1f\" text-anchor=\"end\">%.0f</text>",
			left, w-right, y(v), y(v), left-8, y(v)+4, v)
	}
	tStep := math.Max(niceCeiling(tMax/8), 1)
	for t := 0.0; t <= tMax+1e-9; t += tStep {
		fmt.Fprintf(&b, "<text x=\"%.1f\" y=\"%.0f\" text-anchor=\"middle\">%.0f</text>", x(t), h-bottom+20, t)
	}
	fmt.Fprintf(&b, "<text x=\"%.0f\" y=\"%.0f\" text-anchor=\"middle\">%s</text>", (left+w-right)/2, h-6, html.EscapeString(xLabel))
	for _, s := range series {
		pts := make([]string, len(s.points))
		for i, p := range s.points {
			pts[i] = fmt.Sprintf("%.1f,%.1f", x(p[0]), y(p[1]))
		}
		fmt.Fprintf(&b, "<polyline fill=\"none\" stroke=\"%s\" stroke-width=\"2\" stroke-linejoin=\"round\" points=\"%s\"/>", s.color, strings.Join(pts, " "))
	}
	b.WriteString("</svg></section>")
	return b.String()
}

// niceCeiling : plus petit 1, 2 ou 5 × 10ⁿ supérieur ou égal à v (au moins 1).
func niceCeiling(v float64) float64 {
	if v <= 1 {
		return 1
	}
	m := math.Pow(10, math.Floor(math.Log10(v)))
	for _, k := range []float64{1, 2, 5, 10} {
		if k*m >= v {
			return k * m
		}
	}
	return 10 * m
}
