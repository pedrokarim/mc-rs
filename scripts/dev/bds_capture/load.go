package main

import (
	"context"
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"math"
	"math/rand"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/login"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
	"golang.org/x/oauth2"
)

// load mesure la charge de mc-rs et de BDS sous des bots : temps de tick, ticks de jeu par seconde, CPU et
// mémoire du processus, temps de réponse d'une commande. Chaque scénario part d'un monde neuf, et un seul
// serveur tourne à la fois. Les bots se connectent hors ligne en RakNet (BDS n'admet en NetherNet que des
// comptes Xbox, un par connexion). Méthode et résultats : dev-docs/40-PERFORMANCE.md.
func load(args []string) {
	fs := flag.NewFlagSet("load", flag.ExitOnError)
	root := fs.String("root", findRepoRoot(), "racine du dépôt mc-rs")
	targets := fs.String("targets", "mcrs,bds", "serveurs mesurés, dans l'ordre : mcrs, bds")
	scenarios := fs.String("scenarios", "repos-1,vol-1,vol-10,vol-30,mobs-200",
		"scénarios : repos-N (N bots immobiles), vol-N (N bots spectateurs qui volent droit devant en s'éloignant du spawn), "+
			"mobs-N (un bot immobile et N mobs invoqués autour de lui)")
	duration := fs.Duration("duration", time.Minute, "durée de la mesure de chaque scénario")
	viewDistance := fs.Int("view-distance", 8, "distance de vue des deux serveurs, en chunks")
	bdsExe := fs.String("bds", "", "bedrock_server.exe d'une copie de BDS à soi (défaut : run/bds/)")
	mcrsExe := fs.String("mcrs", "", "binaire de mc-rs (défaut : target/release/mc-rs-server.exe)")
	mcrsDir := fs.String("mcrs-dir", "", "dossier d'exécution de mc-rs pour la mesure (défaut : run/load)")
	mcrsPort := fs.Int("mcrs-port", 19145, "port de mc-rs")
	bdsPort := fs.Int("bds-port", 19150, "port RakNet de BDS (server-port)")
	bdsPort6 := fs.Int("bds-port6", 19151, "server-portv6 de BDS")
	bdsUDP := fs.Int("bds-udp", 19152, "port UDP WebRTC de BDS (server-udp-ports)")
	out := fs.String("out", "", "résultats JSON (défaut : <mcrs-dir>/results/load-<date>.json)")
	fs.Parse(args)

	r := *root
	pick := func(v, def string) string {
		if v != "" {
			return v
		}
		return filepath.Join(r, def)
	}
	bds := bdsServer{exe: pick(*bdsExe, "run/bds/bedrock_server.exe"), port: *bdsPort, portV6: *bdsPort6,
		udpPort: *bdsUDP, levelName: "load", viewDistance: *viewDistance, maxPlayers: 40}
	mcrs := mcrsServer{exe: pick(*mcrsExe, "target/release/mc-rs-server.exe"), dir: pick(*mcrsDir, "run/load"),
		port: *mcrsPort, viewDistance: *viewDistance, world: "load", maxPlayers: 40}
	for _, exe := range []string{bds.exe, mcrs.exe} {
		if _, err := os.Stat(exe); err != nil {
			log.Fatalf("%v", err)
		}
	}
	var list []loadScenario
	for _, name := range strings.Split(*scenarios, ",") {
		sc, err := parseScenario(strings.TrimSpace(name))
		if err != nil {
			log.Fatal(err)
		}
		list = append(list, sc)
	}
	resultsDir := filepath.Join(mcrs.dir, "results")
	if err := os.MkdirAll(resultsDir, 0o755); err != nil {
		log.Fatal(err)
	}
	outPath := *out
	if outPath == "" {
		outPath = filepath.Join(resultsDir, "load-"+time.Now().Format("2006-01-02-1504")+".json")
	}

	var results []loadResult
	for _, target := range strings.Split(*targets, ",") {
		for _, sc := range list {
			log.Printf("== %s, %s", target, sc.name)
			res := runLoad(strings.TrimSpace(target), sc, bds, mcrs, *duration, resultsDir)
			if res.Error != "" {
				log.Printf("[%s] %s : %s", target, sc.name, res.Error)
			}
			results = append(results, res)
			data, _ := json.MarshalIndent(loadReport{Machine: machineInfo(), Duration: duration.String(),
				ViewDistance: *viewDistance, Results: results}, "", "  ")
			if err := os.WriteFile(outPath, data, 0o644); err != nil {
				log.Fatal(err)
			}
		}
	}
	fmt.Println(loadTable(results))
	log.Printf("résultats : %s", outPath)
}

// loadScenario : kind vaut repos, vol ou mobs ; count est le nombre de bots, ou de mobs pour mobs.
type loadScenario struct {
	name, kind string
	count      int
}

func parseScenario(name string) (loadScenario, error) {
	kind, n, ok := strings.Cut(name, "-")
	count, err := strconv.Atoi(n)
	if !ok || err != nil || count <= 0 || !slices.Contains([]string{"repos", "vol", "mobs"}, kind) {
		return loadScenario{}, fmt.Errorf("scénario %q : repos-N, vol-N ou mobs-N attendu", name)
	}
	return loadScenario{name: name, kind: kind, count: count}, nil
}

func (s loadScenario) bots() int {
	if s.kind == "mobs" {
		return 1
	}
	return s.count
}

type loadReport struct {
	Machine      string       `json:"machine"`
	Duration     string       `json:"duration"`
	ViewDistance int          `json:"view_distance"`
	Results      []loadResult `json:"results"`
}

type loadResult struct {
	Target   string `json:"target"`
	Scenario string `json:"scenario"`
	Error    string `json:"error,omitempty"`
	// Ticks de jeu par seconde, tirés du temps de jeu (time query gametime) au début et à la fin.
	TPS float64 `json:"tps"`
	// CPU du processus en pour cent d'un cœur : moyenne sur la mesure et pire seconde.
	CPUMean float64 `json:"cpu_mean"`
	CPUMax  float64 `json:"cpu_max"`
	// Mémoire du processus en Mio à la fin de la mesure et au plus haut (ensemble de travail, mémoire privée).
	WorkingSetMiB  float64 `json:"working_set_mib"`
	PeakWorkingMiB float64 `json:"peak_working_set_mib"`
	PrivateMiB     float64 `json:"private_mib"`
	// Temps de réponse d'une commande envoyée par le premier bot (paquet CommandRequest jusqu'au
	// CommandOutput), en ms : il passe par la boucle principale des deux serveurs.
	CommandMeanMs float64 `json:"command_mean_ms"`
	CommandP99Ms  float64 `json:"command_p99_ms"`
	CommandMaxMs  float64 `json:"command_max_ms"`
	CommandLost   int     `json:"command_lost"`
	// Chunks reçus par l'ensemble des bots pendant la mesure, positions corrigées par le serveur, et distance
	// parcourue en moyenne par bot.
	Chunks      int64   `json:"chunks"`
	Corrections int64   `json:"corrections"`
	Distance    float64 `json:"distance"`
	// Corrections reçues alors que le bot était dans un chunk qu'il n'avait pas encore reçu, et recul moyen
	// d'une correction (blocs, à l'horizontale, de la position du bot à celle imposée par le serveur).
	CorrectionsAhead int64   `json:"corrections_ahead"`
	PullbackMean     float64 `json:"pullback_mean"`
	// Part des PlayerAuthInput envoyés depuis un chunk que le bot n'avait pas encore reçu (%).
	AheadShare float64 `json:"ahead_share"`
	// Rapport de /timings (mc-rs seulement : BDS ne publie pas le temps de ses ticks).
	Timings []string `json:"timings,omitempty"`
}

// machineInfo : système et nombre de processeurs logiques (GOARCH décrirait l'outil, pas la machine).
func machineInfo() string {
	return fmt.Sprintf("%s, %d processeurs logiques", runtime.GOOS, runtime.NumCPU())
}

var trailingNumber = regexp.MustCompile(`(\d+)\D*$`)

// gameTime lit le temps de jeu par la console ; -1 si la réponse ne vient pas.
func gameTime(p *serverProc) int64 {
	line := p.console("time query gametime", 3*time.Second, "Gametime is")
	m := trailingNumber.FindStringSubmatch(line)
	if m == nil {
		return -1
	}
	v, _ := strconv.ParseInt(m[1], 10, 64)
	return v
}

func runLoad(target string, sc loadScenario, bds bdsServer, mcrs mcrsServer, duration time.Duration, dir string) loadResult {
	res := loadResult{Target: target, Scenario: sc.name}
	world := worldConfig{Gamemode: "creative", Transport: "raknet"}.withDefaults()
	names := make([]string, sc.bots())
	for i := range names {
		names[i] = fmt.Sprintf("Charge%02d", i+1)
	}
	logPath := filepath.Join(dir, fmt.Sprintf("%s_%s.log", target, sc.name))
	var server *serverProc
	var err error
	var port int
	var stopCommand string
	switch target {
	case "mcrs":
		server, err = mcrs.start(world, logPath, names)
		port, stopCommand = mcrs.port, "stop"
	case "bds":
		server, err = bds.start(world, logPath)
		port, stopCommand = bds.port, "stop"
	default:
		err = fmt.Errorf("serveur inconnu %q (mcrs ou bds)", target)
	}
	if err == nil {
		err = server.waitReady(3 * time.Minute)
	}
	if server != nil {
		defer server.stop(stopCommand, 30*time.Second)
	}
	if err != nil {
		res.Error = err.Error()
		return res
	}
	stats, err := openProcStats(server.cmd.Process.Pid)
	if err != nil {
		res.Error = "mesure du processus : " + err.Error()
		return res
	}
	defer stats.close()
	if sc.kind == "mobs" {
		server.console("gamerule doMobSpawning false", 3*time.Second)
	}

	addr := fmt.Sprintf("127.0.0.1:%d", port)
	bots := make([]*loadBot, len(names))
	var wg sync.WaitGroup
	var dialErr atomic.Value
	for i, name := range names {
		wg.Add(1)
		go func() {
			defer wg.Done()
			// Sub-chunks requested as the real client does: since mc-rs sends its chunks in request mode, a bot that
			// only counted LevelChunk packets would spare the server the SubChunk answers.
			b, err := dialLoadBot("raknet", addr, name, nil, true)
			if err != nil {
				dialErr.Store(fmt.Sprintf("%s : %v", name, err))
				return
			}
			bots[i] = b
		}()
		// Connexions espacées : 30 poignées de main RakNet simultanées font échouer une partie d'entre elles.
		time.Sleep(300 * time.Millisecond)
	}
	wg.Wait()
	defer func() {
		for _, b := range bots {
			if b != nil {
				b.close()
			}
		}
	}()
	if e := dialErr.Load(); e != nil {
		res.Error = "connexion : " + e.(string)
		return res
	}
	log.Printf("[%s] %d bot(s) en jeu", target, len(bots))

	switch sc.kind {
	case "vol":
		// Spectateurs : ni collision ni gravité, ils volent à hauteur fixe (voir flyPerTick).
		server.console("gamemode spectator @a", 3*time.Second)
	case "mobs":
		setupMobs(server, bots[0], sc.count)
	}
	// Chargement initial autour du spawn, hors mesure.
	time.Sleep(15 * time.Second)

	if target == "mcrs" {
		server.console("timings reset", 3*time.Second, "Timings reset")
	}
	g0, t0 := gameTime(server), time.Now()
	cpu0, _ := stats.cpu()
	for i, b := range bots {
		b.resetCounters()
		if sc.kind == "vol" {
			b.fly(float64(i) * 2 * math.Pi / float64(len(bots)))
		}
	}
	var cmdTimes []float64
	lost := 0
	var cpuMax float64
	prevCPU, prevT := cpu0, t0
	end := t0.Add(duration)
	for time.Now().Before(end) {
		rtt, ok := bots[0].commandRTT("/time query gametime", 3*time.Second)
		if ok {
			cmdTimes = append(cmdTimes, float64(rtt.Microseconds())/1000)
		} else {
			lost++
		}
		time.Sleep(time.Until(prevT.Add(time.Second)))
		now := time.Now()
		if c, err := stats.cpu(); err == nil {
			cpuMax = max(cpuMax, 100*(c-prevCPU).Seconds()/now.Sub(prevT).Seconds())
			prevCPU = c
		}
		prevT = now
		stats.sampleMemory()
	}
	cpu1, _ := stats.cpu()
	g1, t1 := gameTime(server), time.Now()
	for _, b := range bots {
		b.stop()
	}
	if g0 >= 0 && g1 >= 0 {
		res.TPS = float64(g1-g0) / t1.Sub(t0).Seconds()
	}
	res.CPUMean = 100 * (cpu1 - cpu0).Seconds() / t1.Sub(t0).Seconds()
	res.CPUMax = cpuMax
	res.WorkingSetMiB, res.PrivateMiB = stats.memory()
	res.PeakWorkingMiB = stats.peakWorkingSet
	if len(cmdTimes) > 0 {
		slices.Sort(cmdTimes)
		var sum float64
		for _, v := range cmdTimes {
			sum += v
		}
		res.CommandMeanMs = sum / float64(len(cmdTimes))
		res.CommandP99Ms = cmdTimes[max(int(math.Ceil(float64(len(cmdTimes))*0.99))-1, 0)]
		res.CommandMaxMs = cmdTimes[len(cmdTimes)-1]
	}
	res.CommandLost = lost
	var dist, pullback float64
	var inputs, ahead int64
	for _, b := range bots {
		chunks, corrections, d := b.counters()
		res.Chunks += chunks
		res.Corrections += corrections
		dist += d
		b.mu.Lock()
		res.CorrectionsAhead += b.correctionsAhead
		pullback += b.pullback
		inputs += b.inputs
		ahead += b.aheadInputs
		b.mu.Unlock()
	}
	res.Distance = dist / float64(len(bots))
	if inputs > 0 {
		res.AheadShare = 100 * float64(ahead) / float64(inputs)
	}
	if res.Corrections > 0 {
		res.PullbackMean = pullback / float64(res.Corrections)
	}
	if target == "mcrs" {
		res.Timings = consoleBlock(server, "timings", "TPS ")
	}
	return res
}

// consoleBlock envoie une commande et rend les lignes de sortie qui suivent la première ligne contenant
// first, jusqu'à 500 ms sans nouvelle ligne.
func consoleBlock(p *serverProc, command, first string) []string {
	p.mu.Lock()
	start := len(p.lines)
	p.mu.Unlock()
	if p.console(command, 3*time.Second, first) == "" {
		return nil
	}
	time.Sleep(500 * time.Millisecond)
	p.mu.Lock()
	defer p.mu.Unlock()
	var out []string
	found := false
	for _, line := range p.lines[start:] {
		if strings.Contains(line, first) {
			found = true
		}
		if found {
			if _, rest, ok := strings.Cut(line, "[CONSOLE] "); ok {
				out = append(out, rest)
			}
		}
	}
	return out
}

// setupMobs place le bot au-dessus d'une plateforme de pierre fermée de verre, à l'origine du monde, et
// invoque count mobs dessus (zombies, squelettes, vaches et moutons à parts égales). La nuit est fixée : les
// morts-vivants ne brûlent pas.
func setupMobs(p *serverProc, bot *loadBot, count int) {
	const half, floor = 16, 120
	cmds := []string{
		"time set 18000",
		"gamerule doDaylightCycle false",
		fmt.Sprintf("tp %s 0 %d 0", bot.name, floor+8),
	}
	for _, c := range cmds {
		p.console(c, 3*time.Second)
	}
	time.Sleep(3 * time.Second)
	cmds = []string{
		fmt.Sprintf("fill %d %d %d %d %d %d air", -half, floor, -half, half, floor+6, half),
		fmt.Sprintf("fill %d %d %d %d %d %d stone", -half, floor-1, -half, half, floor-1, half),
		fmt.Sprintf("fill %d %d %d %d %d %d glass", -half, floor, -half, half, floor+2, -half),
		fmt.Sprintf("fill %d %d %d %d %d %d glass", -half, floor, half, half, floor+2, half),
		fmt.Sprintf("fill %d %d %d %d %d %d glass", -half, floor, -half, -half, floor+2, half),
		fmt.Sprintf("fill %d %d %d %d %d %d glass", half, floor, -half, half, floor+2, half),
	}
	for _, c := range cmds {
		p.console(c, 3*time.Second)
	}
	kinds := []string{"zombie", "skeleton", "cow", "sheep"}
	rng := rand.New(rand.NewSource(1))
	for i := range count {
		x := rng.Intn(2*half-3) - half + 2
		z := rng.Intn(2*half-3) - half + 2
		fmt.Fprintf(p.stdin, "summon %s %d %d %d\n", kinds[i%len(kinds)], x, floor, z)
		if i%20 == 19 {
			time.Sleep(200 * time.Millisecond)
		}
	}
}

// loadBot : joueur hors ligne réduit au strict nécessaire pour charger le serveur, sans enregistrement des
// paquets (parity_bot.go garde tout, ce qui ne tient pas trente bots pendant des minutes).
type loadBot struct {
	name string
	conn *minecraft.Conn
	self uint64

	mu          sync.Mutex
	pos         mgl32.Vec3
	yaw         float32
	flying      bool
	teleportAck bool
	tick        uint64
	// Position au début de la mesure : la distance parcourue se lit sur la position tenue par le serveur
	// (corrections comprises).
	measureFrom mgl32.Vec3
	chunks      int64
	corrections int64
	// Chunks reçus (jamais retirés : un serveur qui décharge un chunk loin derrière le bot ne change pas
	// le classement des corrections, qui ont lieu devant lui).
	received         map[protocol.ChunkPos]bool
	correctionsAhead int64
	pullback         float64
	// PlayerAuthInput envoyés pendant la mesure, dont depuis un chunk pas encore reçu.
	inputs, aheadInputs int64

	// requestSubChunks: the bot requests the sub-chunks of a LevelChunk in request mode (BDS, and mc-rs since its
	// [world] sub_chunk_requests setting), as the real client does, and counts the chunk as complete only when they
	// arrive. Both benches set it; without it, the bot counts LevelChunk packets and requests nothing.
	requestSubChunks bool
	// Chunks dont le terrain est arrivé : LevelChunk complet (mc-rs), ou réponse SubChunk (BDS).
	complete  map[protocol.ChunkPos]bool
	completed int64
	// sprint : vol en sprint (touche sprint tenue), deux fois plus vite ; BDS simule le déplacement d'après les
	// touches, une position plus lointaine sans sprint serait corrigée.
	sprint bool

	outputs chan struct{}
	closed  chan struct{}
	once    sync.Once
}

// Vitesse d'un spectateur qui vole droit devant, par tick de 50 ms : relevée sur BDS (651 blocs en 60 s, avec
// la touche avancer). BDS simule lui-même le déplacement d'après les touches et corrige la position du bot ;
// mc-rs reprend la position envoyée. Les bots vont donc à cette vitesse sur les deux serveurs, et chargent
// autant de chunks. Un bot qui marcherait au sol devrait simuler la physique, ce que l'outil ne fait pas.
const flyPerTick = 10.85 / 20

// dialLoadBot connecte un bot. Sans src, il est hors ligne sous le nom donné ; avec src, il se connecte avec
// le compte Xbox du jeton. BDS 1.26.70.3 reçoit un bot hors ligne en NetherNet quand online-mode est à faux, mc-rs
// exige le compte en NetherNet.
func dialLoadBot(network, addr, name string, src oauth2.TokenSource, requestSubChunks bool) (*loadBot, error) {
	dialer := minecraft.Dialer{IdentityData: login.IdentityData{DisplayName: name}}
	timeout := 30 * time.Second
	if src != nil {
		dialer = minecraft.Dialer{TokenSource: src}
		timeout = time.Minute
	}
	var conn *minecraft.Conn
	var err error
	for attempt := 1; attempt <= 3; attempt++ {
		if conn, err = dialXBL(dialer, network, addr, timeout); err == nil || xblRefused() {
			break
		}
	}
	if err != nil {
		return nil, err
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	if err := conn.DoSpawnContext(ctx); err != nil {
		conn.Close()
		return nil, fmt.Errorf("spawn : %w", err)
	}
	conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeStart})
	conn.WritePacket(&packet.ServerBoundLoadingScreen{Type: packet.LoadingScreenTypeEnd})
	gd := conn.GameData()
	b := &loadBot{name: name, conn: conn, self: gd.EntityRuntimeID, pos: gd.PlayerPosition, yaw: gd.Yaw,
		received: map[protocol.ChunkPos]bool{}, outputs: make(chan struct{}, 8), closed: make(chan struct{}),
		requestSubChunks: requestSubChunks, complete: map[protocol.ChunkPos]bool{}}
	go b.readLoop()
	go b.tickLoop()
	return b, nil
}

func (b *loadBot) readLoop() {
	for {
		pk, err := b.conn.ReadPacket()
		if err != nil {
			b.stop()
			return
		}
		switch p := pk.(type) {
		case *packet.LevelChunk:
			b.mu.Lock()
			b.chunks++
			b.received[p.Position] = true
			_, limited := p.SubChunkLimit.Value()
			requestMode := p.SubChunkCount == 0 || limited
			if !requestMode {
				b.markComplete(p.Position)
			}
			b.mu.Unlock()
			if requestMode && b.requestSubChunks && p.Dimension == 0 {
				// Mode requête (BDS) : le vrai client demande ensuite les 24 sous-chunks de la colonne.
				offsets := make([]protocol.SubChunkOffset, 0, 24)
				for y := overworldMinSub; y < overworldMinSub+24; y++ {
					offsets = append(offsets, protocol.SubChunkOffset{0, int8(y), 0})
				}
				b.conn.WritePacket(&packet.SubChunkRequest{
					Dimension: 0,
					Position:  protocol.SubChunkPos{p.Position[0], 0, p.Position[1]},
					Offsets:   offsets,
				})
			}
		case *packet.SubChunk:
			b.mu.Lock()
			for _, e := range p.SubChunkEntries {
				b.markComplete(protocol.ChunkPos{p.Position[0] + int32(e.Offset[0]), p.Position[2] + int32(e.Offset[2])})
			}
			b.mu.Unlock()
		case *packet.MovePlayer:
			if p.EntityRuntimeID == b.self {
				b.mu.Lock()
				b.correct(p.Position)
				b.teleportAck = true
				b.mu.Unlock()
			}
		case *packet.CorrectPlayerMovePrediction:
			b.mu.Lock()
			b.correct(p.Position)
			b.mu.Unlock()
		case *packet.Respawn:
			// Like the client, the bot takes the point found (state 1): a player arriving on the column announced
			// at y = 32769 would otherwise keep sending inputs from there, which mc-rs ignores until the client
			// reaches the point (connection/spawn.rs). Without this, no bot of mc-rs ever moved nor received a chunk.
			if p.State == packet.RespawnStateReadyToSpawn && (p.EntityRuntimeID == b.self || p.EntityRuntimeID == 0) {
				b.mu.Lock()
				b.pos = p.Position
				b.mu.Unlock()
			}
		case *packet.CommandOutput:
			select {
			case b.outputs <- struct{}{}:
			default:
			}
		}
	}
}

// markComplete note l'arrivée du terrain d'une colonne (appelé sous b.mu).
func (b *loadBot) markComplete(pos protocol.ChunkPos) {
	if !b.complete[pos] {
		b.complete[pos] = true
		b.completed++
	}
}

// inReceivedChunk dit si le bot est dans un chunk qu'il a reçu (appelé sous b.mu).
func (b *loadBot) inReceivedChunk() bool {
	return b.received[protocol.ChunkPos{int32(math.Floor(float64(b.pos.X()))) >> 4, int32(math.Floor(float64(b.pos.Z()))) >> 4}]
}

// correct compte une correction de position et la classe (appelé sous b.mu).
func (b *loadBot) correct(to mgl32.Vec3) {
	if !b.inReceivedChunk() {
		b.correctionsAhead++
	}
	b.pullback += math.Hypot(float64(b.pos.X()-to.X()), float64(b.pos.Z()-to.Z()))
	b.pos = to
	b.corrections++
}

// tickLoop envoie un PlayerAuthInput toutes les 50 ms, comme le vrai client ; un bot qui vole avance de
// flyPerTick à chaque envoi, à hauteur constante, dans la direction de son regard.
func (b *loadBot) tickLoop() {
	t := time.NewTicker(50 * time.Millisecond)
	defer t.Stop()
	for {
		select {
		case <-b.closed:
			return
		case <-t.C:
		}
		b.mu.Lock()
		flags := protocol.NewInputFlags(packet.InputFlagCount)
		pk := &packet.PlayerAuthInput{Pitch: 0, Yaw: b.yaw, HeadYaw: b.yaw, InteractYaw: b.yaw,
			InputMode: packet.InputModeMouse, PlayMode: packet.PlayModeNormal, InteractionModel: 1, Tick: b.tick}
		yaw := float64(b.yaw) * math.Pi / 180
		dir := mgl32.Vec3{float32(-math.Sin(yaw)), 0, float32(math.Cos(yaw))}
		pk.CameraOrientation = dir
		if b.flying {
			step := float32(flyPerTick)
			if b.sprint {
				step *= 2
				flags.Set(packet.InputFlagSprintDown)
				flags.Set(packet.InputFlagSprinting)
				if b.inputs == 0 {
					flags.Set(packet.InputFlagStartSprinting)
				}
			}
			delta := dir.Mul(step)
			b.pos = b.pos.Add(delta)
			pk.Delta = delta
			pk.MoveVector, pk.RawMoveVector, pk.AnalogueMoveVector = mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}
			flags.Set(packet.InputFlagUp)
		}
		if b.teleportAck {
			flags.Set(packet.InputFlagHandledTeleport)
			b.teleportAck = false
		}
		pk.Position = b.pos
		pk.InputData = flags
		b.tick++
		b.inputs++
		if !b.inReceivedChunk() {
			b.aheadInputs++
		}
		b.mu.Unlock()
		if b.conn.WritePacket(pk) != nil {
			b.stop()
			return
		}
	}
}

// fly fait voler le bot droit devant, dans la direction angle (radians, 0 vers +Z).
func (b *loadBot) fly(angle float64) {
	b.mu.Lock()
	b.yaw = float32(angle * 180 / math.Pi)
	b.flying = true
	b.mu.Unlock()
}

func (b *loadBot) resetCounters() {
	b.mu.Lock()
	b.chunks, b.corrections, b.measureFrom = 0, 0, b.pos
	b.correctionsAhead, b.pullback, b.inputs, b.aheadInputs = 0, 0, 0, 0
	b.mu.Unlock()
}

func (b *loadBot) counters() (int64, int64, float64) {
	b.mu.Lock()
	defer b.mu.Unlock()
	d := b.pos.Sub(b.measureFrom)
	return b.chunks, b.corrections, math.Hypot(float64(d[0]), float64(d[2]))
}

// commandRTT envoie une commande et mesure le temps jusqu'au CommandOutput ; faux au-delà de timeout.
func (b *loadBot) commandRTT(line string, timeout time.Duration) (time.Duration, bool) {
	for len(b.outputs) > 0 {
		<-b.outputs
	}
	start := time.Now()
	b.conn.WritePacket(&packet.CommandRequest{CommandLine: line, Version: "latest",
		CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: uuid.New()}})
	select {
	case <-b.outputs:
		return time.Since(start), true
	case <-time.After(timeout):
		return 0, false
	}
}

func (b *loadBot) stop() {
	b.once.Do(func() { close(b.closed) })
}

func (b *loadBot) close() {
	b.stop()
	b.conn.Close()
}

// loadTable : tableau Markdown des résultats, une ligne par serveur et par scénario.
func loadTable(results []loadResult) string {
	var sb strings.Builder
	sb.WriteString("| Scénario | Serveur | TPS | CPU moyen / pire s (% d'un cœur) | Mémoire fin / pic (Mio) | Commande moy. / p99 / max (ms) | Chunks reçus | Corrections (hors chunks reçus, recul moyen en blocs) | Hors chunks reçus (% des envois) | Distance par bot (blocs) |\n")
	sb.WriteString("|---|---|---|---|---|---|---|---|---|---|\n")
	for _, r := range results {
		if r.Error != "" {
			fmt.Fprintf(&sb, "| %s | %s | erreur : %s |  |  |  |  |  |  |  |\n", r.Scenario, r.Target, r.Error)
			continue
		}
		lost := ""
		if r.CommandLost > 0 {
			lost = fmt.Sprintf(", %d sans réponse", r.CommandLost)
		}
		fmt.Fprintf(&sb, "| %s | %s | %.2f | %.0f / %.0f | %.0f / %.0f | %.1f / %.1f / %.1f%s | %d | %d (%d, %.1f) | %.1f | %.0f |\n",
			r.Scenario, r.Target, r.TPS, r.CPUMean, r.CPUMax, r.WorkingSetMiB, r.PeakWorkingMiB,
			r.CommandMeanMs, r.CommandP99Ms, r.CommandMaxMs, lost, r.Chunks, r.Corrections, r.CorrectionsAhead,
			r.PullbackMean, r.AheadShare, r.Distance)
	}
	return sb.String()
}
