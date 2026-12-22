package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"math"
	"os"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"golang.org/x/oauth2"
)

// bds-capture parity : banc de tests différentiels entre BDS et mc-rs. Chaque suite (fichier de
// `harnesses/`) est jouée par le même bot contre un BDS et un mc-rs lancés sur un monde neuf avec les mêmes
// réglages, puis chaque harnais compare ce que les deux serveurs ont envoyé. Voir dev-docs/38-PARITE-BDS.md.

type parityConfig struct {
	root string
	bds  bdsServer
	mcrs mcrsServer
	// Transport du bot vers mc-rs et adresse correspondante.
	mcrsNetwork string
	mcrsAddr    string
	outDir      string
	// token: the Microsoft token, loaded at the first dial of a suite that needs the Xbox account (botAccount).
	token *lazyToken
	// xbox: the bot logs in with the Xbox account in every suite (-xbox), not only in those with online_mode.
	xbox      bool
	palette   *blockPalette
	bdsHashes bool
	// refreshBDS : BDS rejoue les suites même quand leur relevé est gardé (parity_cache.go).
	refreshBDS bool
}

// targetRun : ce qu'un serveur a envoyé pendant la suite, et les observations vivantes de chaque harnais.
type targetRun struct {
	target   string
	err      string
	loginEnd uint64
	windows  map[string][2]uint64
	live     map[string][]any
	packets  []decodedPacket
	norm     *normalizer
	steps    map[string][]string // incidents d'étapes par harnais
	life     map[string]string   // bot mort ou déconnecté pendant le harnais (parity_life.go)
}

type harnessResult struct {
	Suite, Name, Domain, Description, Known string
	Pass                                    bool
	Diffs                                   []string
	// Ajouts voulus de mc-rs (ordre `superset`) : listés dans le rapport, sans faire échouer le harnais.
	Notes []string `json:",omitempty"`
	Error string
}

func parity(args []string) {
	fs := flag.NewFlagSet("parity", flag.ExitOnError)
	root := fs.String("root", findRepoRoot(), "racine du dépôt mc-rs")
	harnessDir := fs.String("harnesses", "", "dossier des suites (défaut : scripts/dev/bds_capture/harnesses)")
	only := fs.String("only", "", "suites ou harnais à jouer, séparés par des virgules (suite ou suite/harnais)")
	bdsExe := fs.String("bds", "", "bedrock_server.exe d'une copie de BDS à soi (défaut : run/bds/)")
	mcrsExe := fs.String("mcrs", "", "binaire de mc-rs (défaut : target/release/mc-rs-server.exe)")
	mcrsDir := fs.String("mcrs-dir", "", "dossier d'exécution de mc-rs pour le banc (défaut : run/parity)")
	mcrsPort := fs.Int("mcrs-port", 19145, "port de mc-rs")
	mcrsNetwork := fs.String("mcrs-network", "raknet", "transport vers mc-rs : raknet ou nethernet (signalisation HTTP sur le même port)")
	bdsPort := fs.Int("bds-port", 19150, "port de signalisation de BDS (server-port)")
	bdsPort6 := fs.Int("bds-port6", 19151, "server-portv6 de BDS")
	bdsUDP := fs.Int("bds-udp", 19152, "port UDP WebRTC de BDS (server-udp-ports)")
	report := fs.String("report", "", "rapport Markdown (défaut : dev-docs/38-PARITE-BDS.md si toutes les suites sont jouées)")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt)")
	xbox := fs.Bool("xbox", false, "joueur du banc connecté avec le compte Xbox dans toutes les suites (défaut : seulement celles en online_mode)")
	refreshBDS := fs.Bool("refresh-bds", false, "rejouer BDS même pour les suites dont le relevé est gardé (avec -only : celles-là seulement)")
	fs.Parse(args)

	r := *root
	pick := func(v, def string) string {
		if v != "" {
			return v
		}
		return filepath.Join(r, def)
	}
	cfg := parityConfig{
		root: r,
		bds: bdsServer{exe: pick(*bdsExe, "run/bds/bedrock_server.exe"), port: *bdsPort, portV6: *bdsPort6,
			udpPort: *bdsUDP, levelName: "parity", viewDistance: 6},
		mcrs: mcrsServer{exe: pick(*mcrsExe, "target/release/mc-rs-server.exe"), dir: pick(*mcrsDir, "run/parity"),
			port: *mcrsPort, viewDistance: 6, world: "parity"},
		bdsHashes:  true,
		refreshBDS: *refreshBDS,
	}
	cfg.outDir = filepath.Join(cfg.mcrs.dir, "results")
	var onlyList []string
	if *only != "" {
		onlyList = strings.Split(*only, ",")
	}
	switch *mcrsNetwork {
	case "raknet":
		cfg.mcrsAddr = fmt.Sprintf("127.0.0.1:%d", cfg.mcrs.port)
	case "nethernet":
		cfg.mcrsAddr = fmt.Sprintf("http://127.0.0.1:%d", cfg.mcrs.port)
	default:
		log.Fatalf("-mcrs-network : raknet ou nethernet, pas %q", *mcrsNetwork)
	}
	cfg.mcrsNetwork = *mcrsNetwork
	suites, err := loadSuites(pick(*harnessDir, "scripts/dev/bds_capture/harnesses"), onlyList)
	if err != nil {
		log.Fatal(err)
	}
	if len(suites) == 0 {
		log.Fatal("aucune suite à jouer")
	}
	if cfg.palette, err = loadPalette(r); err != nil {
		log.Fatalf("palette : %v", err)
	}
	cfg.xbox = *xbox
	cfg.token = &lazyToken{path: *tokenPath}
	for _, exe := range []string{cfg.bds.exe, cfg.mcrs.exe} {
		if _, err := os.Stat(exe); err != nil {
			log.Fatalf("%v", err)
		}
	}

	var results []harnessResult
	for _, s := range suites {
		log.Printf("== suite %s (%d harnais)", s.Suite, len(s.Harnesses))
		got := runSuite(cfg, s)
		if xblRefused() {
			// Les verdicts de la suite ne disent rien du serveur : ceux de la passe précédente restent en place.
			log.Fatalf("suite %s : %v ; banc arrêté, sans verdicts ni rapport", s.Suite, xblRefusalError())
		}
		results = append(results, got...)
		// Verdicts complets (écarts non tronqués), lus par les scripts qui attribuent un écart à son bloc
		// (`block_mass_suite.py report`).
		verdicts, _ := json.MarshalIndent(got, "", "  ")
		os.WriteFile(filepath.Join(cfg.outDir, s.Suite, "verdicts.json"), verdicts, 0o644)
	}
	passed := 0
	for _, res := range results {
		if res.Pass {
			passed++
		}
		status := "réussi"
		if !res.Pass {
			status = "ÉCHEC"
		}
		log.Printf("%-7s %s/%s", status, res.Suite, res.Name)
		if len(res.Notes) > 0 {
			log.Printf("        %d ajout(s) de mc-rs", len(res.Notes))
		}
		for i, d := range res.Diffs {
			if i == 5 {
				log.Printf("        … %d écart(s) de plus", len(res.Diffs)-5)
				break
			}
			log.Printf("        %s", d)
		}
	}
	log.Printf("%d harnais, %d réussis, %d échoués", len(results), passed, len(results)-passed)

	reportPath := *report
	if reportPath == "" && len(onlyList) == 0 {
		reportPath = filepath.Join(r, "dev-docs", "38-PARITE-BDS.md")
	}
	if reportPath == "" {
		reportPath = filepath.Join(cfg.outDir, "rapport.md")
	}
	if err := os.WriteFile(reportPath, []byte(markdownReport(reportPath, suites, results)), 0o644); err != nil {
		log.Fatal(err)
	}
	log.Printf("rapport : %s", reportPath)
}

// findRepoRoot remonte depuis le dossier courant jusqu'au Cargo.toml du dépôt (dossier crates/ à côté).
func findRepoRoot() string {
	dir, _ := os.Getwd()
	for d := dir; ; {
		if _, err := os.Stat(filepath.Join(d, "crates", "mc-rs-server")); err == nil {
			return d
		}
		parent := filepath.Dir(d)
		if parent == d {
			return dir
		}
		d = parent
	}
}

func runSuite(cfg parityConfig, s *suite) []harnessResult {
	fail := func(msg string) []harnessResult {
		var out []harnessResult
		for _, h := range s.Harnesses {
			out = append(out, harnessResult{Suite: s.Suite, Name: h.Name, Domain: h.Domain, Description: h.Description,
				Known: h.Known, Error: msg, Diffs: []string{msg}})
		}
		return out
	}
	out := filepath.Join(cfg.outDir, s.Suite)
	if err := os.MkdirAll(out, 0o755); err != nil {
		return fail(err.Error())
	}

	// Relevé de BDS gardé : BDS ne démarre pas (parity_cache.go).
	cache := newBDSCache(cfg, s)
	var cached *targetRun
	if !cfg.refreshBDS {
		cached = cache.load(cfg, s, out)
	}
	var bds, mcrs *serverProc
	var bdsErr, mcrsErr error
	var wg sync.WaitGroup
	wg.Add(1)
	if cached == nil {
		wg.Add(1)
		go func() {
			defer wg.Done()
			if bds, bdsErr = cfg.bds.start(s.World, filepath.Join(out, "bds.log")); bdsErr == nil {
				bdsErr = bds.waitReady(3 * time.Minute)
			}
		}()
	}
	go func() {
		defer wg.Done()
		if mcrs, mcrsErr = cfg.mcrs.start(s.World, filepath.Join(out, "mcrs.log"), nil); mcrsErr == nil {
			mcrsErr = mcrs.waitReady(3 * time.Minute)
		}
	}()
	wg.Wait()
	defer func() {
		if bds != nil {
			bds.stop("stop", 30*time.Second)
		}
		if mcrs != nil {
			mcrs.stop("stop", 3*time.Second)
		}
	}()
	if bdsErr != nil {
		return fail("BDS : " + bdsErr.Error())
	}
	if mcrsErr != nil {
		return fail("mc-rs : " + mcrsErr.Error())
	}

	bdsNetwork, bdsAddr := "nethernet", fmt.Sprintf("http://127.0.0.1:%d", cfg.bds.port)
	mcrsNetwork, mcrsAddr := cfg.mcrsNetwork, cfg.mcrsAddr
	if s.World.Transport == "raknet" {
		// Joueurs hors ligne (second joueur, étape join) : mc-rs exige en NetherNet l'identité signée d'un
		// compte, ils le joignent en RakNet. BDS 1.26.70.3 ne sert plus RakNet ; hors ligne (online-mode
		// à faux), il les accepte en NetherNet.
		mcrsNetwork, mcrsAddr = "raknet", fmt.Sprintf("127.0.0.1:%d", cfg.mcrs.port)
	}
	lanAddrs["bds"] = fmt.Sprintf("127.0.0.1:%d", lanDiscoveryPort)
	lanAddrs["mcrs"] = fmt.Sprintf("127.0.0.1:%d", mcrsLanPort(cfg.mcrs.port))
	ref, mine := playPair(cfg, s, cache, cached, bds, mcrs, bdsNetwork, bdsAddr, mcrsNetwork, mcrsAddr, out)

	var results []harnessResult
	for _, h := range s.Harnesses {
		res := harnessResult{Suite: s.Suite, Name: h.Name, Domain: h.Domain, Description: h.Description, Known: h.Known}
		switch {
		case ref.err != "":
			res.Error = "BDS : " + ref.err
		case mine.err != "":
			res.Error = "mc-rs : " + mine.err
		}
		if res.Error != "" {
			res.Diffs = []string{res.Error}
			results = append(results, res)
			continue
		}
		res.Diffs = lifeDiffs(h.Name, ref, mine)
		// Un incident d'étape vu des deux côtés (une commande qui reste sans réponse chez BDS comme chez mc-rs)
		// est un même comportement : seuls ceux d'un seul serveur sont des écarts.
		seen := map[string]int{}
		for _, inc := range mine.steps[h.Name] {
			seen[inc]++
		}
		for _, inc := range ref.steps[h.Name] {
			if seen[inc] > 0 {
				seen[inc]--
				continue
			}
			res.Diffs = append(res.Diffs, "BDS : "+inc)
		}
		shared := map[string]int{}
		for _, inc := range ref.steps[h.Name] {
			shared[inc]++
		}
		for _, inc := range mine.steps[h.Name] {
			if shared[inc] > 0 {
				shared[inc]--
				continue
			}
			res.Diffs = append(res.Diffs, "mc-rs : "+inc)
		}
		for i, c := range h.Compare {
			res.Diffs = append(res.Diffs, compareOne(c, h, i, ref, mine)...)
			res.Notes = append(res.Notes, compareAdditions(c, h, ref, mine)...)
		}
		res.Pass = len(res.Diffs) == 0
		results = append(results, res)
	}
	return results
}

// compareAdditions : valeurs que mc-rs envoie en plus de BDS, pour une comparaison d'ordre `superset`.
func compareAdditions(c compareSpec, h harness, ref, mine *targetRun) []string {
	if c.Order != "superset" || c.live() {
		return nil
	}
	window := func(t *targetRun) (uint64, uint64) {
		if c.Window == "login" {
			return 0, t.loginEnd
		}
		w := t.windows[h.Name]
		return w[0], w[1]
	}
	rf, rt := window(ref)
	mf, mt := window(mine)
	a := packetObservation(c, ref.packets, rf, rt, ref.norm)
	b := packetObservation(c, mine.packets, mf, mt, mine.norm)
	lines := additions(a, b)
	for i, l := range lines {
		lines[i] = c.label() + " : " + l
	}
	return lines
}

// opName : nom du joueur vu par BDS, à rendre opérateur sur mc-rs (même compte Xbox).
func (t *targetRun) opName() string {
	if t.norm == nil {
		return ""
	}
	return t.norm.name
}

func compareOne(c compareSpec, h harness, index int, ref, mine *targetRun) []string {
	label := c.label()
	prefix := func(lines []string) []string {
		out := make([]string, len(lines))
		for i, l := range lines {
			out[i] = label + " : " + l
		}
		return out
	}
	if c.live() {
		key := fmt.Sprintf("%s#%d", h.Name, index)
		a, b := ref.live[key], mine.live[key]
		if c.Census != nil {
			a, b = fillCensus(a, b), fillCensus(b, a)
		}
		if c.Spawns != nil {
			return prefix(diffSpawns(*c.Spawns, a, b))
		}
		if c.Terrain {
			return prefix(terrainDiffs(a, b))
		}
		var diffs []string
		diffTrees(toAny(a), toAny(b), "", &diffs, c.tolerance())
		return prefix(diffs)
	}
	window := func(t *targetRun) (uint64, uint64) {
		if c.Window == "login" {
			return 0, t.loginEnd
		}
		w := t.windows[h.Name]
		return w[0], w[1]
	}
	rf, rt := window(ref)
	mf, mt := window(mine)
	if c.Rate {
		tol := 0.25
		if c.Tolerance != nil {
			tol = *c.Tolerance
		}
		return prefix(diffRates(rateObservation(c, ref.packets, rf, rt, ref.norm), rateObservation(c, mine.packets, mf, mt, mine.norm), tol))
	}
	if c.Motion != nil {
		return prefix(diffMotion(c, ref.packets, mine.packets, rf, rt, mf, mt))
	}
	if c.Claims {
		var diffs []string
		diffTrees(toAny(claimObservation(h, ref.packets, rf, rt)), toAny(claimObservation(h, mine.packets, mf, mt)), "", &diffs, c.tolerance())
		return prefix(diffs)
	}
	if c.Mingle {
		var diffs []string
		diffTrees(toAny(mingleObservation(h, ref.packets, rf, rt)), toAny(mingleObservation(h, mine.packets, mf, mt)), "", &diffs, c.tolerance())
		return prefix(diffs)
	}
	if c.Loot != nil {
		return prefix(diffLoot(lootObservation(c, ref.packets, rf, rt, ref.norm), lootObservation(c, mine.packets, mf, mt, mine.norm)))
	}
	if c.Drops != nil {
		var diffs []string
		diffTrees(toAny(dropObservation(c, ref.packets, rf, rt, ref.norm)), toAny(dropObservation(c, mine.packets, mf, mt, mine.norm)), "", &diffs, c.tolerance())
		return prefix(diffs)
	}
	if c.Changes != nil {
		var diffs []string
		diffTrees(toAny(changeObservation(c, ref.packets, rf, rt, ref.norm)), toAny(changeObservation(c, mine.packets, mf, mt, mine.norm)), "", &diffs, c.tolerance())
		return prefix(diffs)
	}
	a := packetObservation(c, ref.packets, rf, rt, ref.norm)
	b := packetObservation(c, mine.packets, mf, mt, mine.norm)
	if c.Names {
		return prefix(diffSequence(a, b))
	}
	if c.Order == "set" {
		return prefix(diffSet(a, b))
	}
	if c.Order == "superset" {
		return prefix(diffSuperset(a, b))
	}
	var diffs []string
	diffTrees(toAny(a), toAny(b), "", &diffs, c.tolerance())
	return prefix(diffs)
}

// fillCensus ajoute au recensement `obs` les états vus seulement dans `other`, à zéro : un état rare présent
// d'un seul côté reste dans la tolérance.
func fillCensus(obs, other []any) []any {
	if len(obs) != 1 || len(other) != 1 {
		return obs
	}
	counts, ok := obs[0].(map[string]any)
	others, ok2 := other[0].(map[string]any)
	if !ok || !ok2 {
		return obs
	}
	filled := map[string]any{}
	for k := range others {
		filled[k] = int64(0)
	}
	for k, v := range counts {
		filled[k] = v
	}
	return []any{filled}
}

func toAny(items []any) any {
	if items == nil {
		return []any{}
	}
	return items
}

// playTarget joue la suite contre un serveur.
func playTarget(cfg parityConfig, s *suite, target string, server *serverProc, network, addr string, hashes bool, out, opName string) *targetRun {
	run := &targetRun{target: target, windows: map[string][2]uint64{}, live: map[string][]any{}, steps: map[string][]string{},
		life: map[string]string{}}
	serverName := map[string]string{"bds": "BDS", "mcrs": "mc-rs"}[target]
	// Le bot est opérateur chez BDS par la permission par défaut ; mc-rs le nomme opérateur par la console, sauf
	// dans une suite où la permission par défaut est celle d'un membre.
	if opName != "" && s.World.DefaultPermission == "operator" {
		server.console(fmt.Sprintf("op %q", opName), 3*time.Second)
	}
	// Les commandes de console en tête de la mise en place partent avant la connexion : une règle comme
	// randomTickSpeed 0 vaut alors dès les premiers chunks chargés autour du joueur (sans quoi l'herbe
	// gagne la terre à nu pendant la connexion, différemment d'un lancement à l'autre).
	setup := s.Setup
	for len(setup) > 0 && setup[0].Console != "" {
		if server.console(setup[0].Console, 3*time.Second) == "" {
			log.Printf("[%s] mise en place : console %q : aucune sortie en 3 s", target, setup[0].Console)
		}
		setup = setup[1:]
	}
	var b *botSession
	var err error
	if cfg.botOnline(s) {
		var src oauth2.TokenSource
		if src, err = cfg.token.get(); err == nil {
			b, err = dialBot(target, network, addr, src, hashes)
		}
	} else {
		b, err = dialBot(target, network, addr, nil, hashes, offlineBotName)
	}
	if err != nil {
		run.err = err.Error()
		return run
	}
	run.norm = newNormalizer(b, cfg.palette)
	b.mu.Lock()
	b.palette = cfg.palette
	b.mu.Unlock()
	log.Printf("[%s] en jeu", target)
	time.Sleep(3 * time.Second)
	b.endLogin()
	run.loginEnd = b.ms()

	for i, st := range setup {
		i += len(s.Setup) - len(setup)
		if inc := playStep(b, server, st, uuid.NewSHA1(uuid.NameSpaceOID, []byte(fmt.Sprintf("%s/setup/%d", s.Suite, i)))); inc != "" {
			log.Printf("[%s] mise en place : %s", target, inc)
		}
	}
	time.Sleep(time.Second)
	lost := ""
	for _, h := range s.Harnesses {
		if lost != "" {
			// Bot perdu et reconnexion impossible : les harnais suivants ne sont pas joués.
			run.life[h.Name] = lost
			continue
		}
		mark := b.markLife()
		b.mu.Lock()
		b.stay = false
		b.mu.Unlock()
		for i, st := range h.Prepare {
			id := uuid.NewSHA1(uuid.NameSpaceOID, []byte(fmt.Sprintf("%s/%s/prepare/%d", s.Suite, h.Name, i)))
			if inc := playStep(b, server, st, id); inc != "" {
				run.steps[h.Name] = append(run.steps[h.Name], "préparation : "+inc)
			}
		}
		if len(h.Prepare) > 0 {
			time.Sleep(600 * time.Millisecond)
		}
		start := b.ms()
		for i, st := range h.Steps {
			id := uuid.NewSHA1(uuid.NameSpaceOID, []byte(fmt.Sprintf("%s/%s/%d", s.Suite, h.Name, i)))
			if inc := playStep(b, server, st, id); inc != "" {
				run.steps[h.Name] = append(run.steps[h.Name], inc)
			}
		}
		time.Sleep(h.settle())
		run.windows[h.Name] = [2]uint64{start, b.ms()}
		for i, c := range h.Compare {
			if c.live() {
				run.live[fmt.Sprintf("%s#%d", h.Name, i)] = liveObservation(b, c, cfg.palette)
			}
		}
		if inc := b.lifeIncident(mark, h, serverName); inc != "" {
			run.life[h.Name] = inc
			log.Printf("[%s] %s : %s", target, h.Name, inc)
		}
		if inc := b.recoverBot(leavesDead(h)); inc != "" {
			// L'erreur reste dans le journal : elle porte les adresses de la machine.
			lost = "bot perdu sur " + serverName + " avant ce harnais, reconnexion impossible"
			log.Printf("[%s] %s : %s", target, lost, inc)
		}
		log.Printf("[%s] %s joué", target, h.Name)
	}
	b.close()
	time.Sleep(500 * time.Millisecond)
	s2c, c2s := b.split()
	writeRecords(filepath.Join(out, target+"_s2c.bin"), s2c)
	writeRecords(filepath.Join(out, target+"_c2s.bin"), c2s)
	run.packets = decodeRecords(s2c)
	dumpTarget(out, s, run)
	return run
}

func dumpWindow(path string, pks []decodedPacket, from, to uint64, n *normalizer) {
	f, err := os.Create(path)
	if err != nil {
		return
	}
	defer f.Close()
	enc := json.NewEncoder(f)
	for _, p := range pks {
		if p.ms < from || p.ms > to {
			continue
		}
		line := map[string]any{"ms": p.ms, "name": p.name}
		// The bot's last input at that moment, to read the PlayerInputTick fields against it.
		if tick, ok := n.bot.lastInputTick(p.ms); ok {
			line["input_tick"] = tick
		}
		switch p.name {
		case "LevelChunk", "SubChunk", "CraftingData", "CreativeContent", "ItemRegistry", "BiomeDefinitionList",
			"AvailableCommands", "VoxelShapes", "JigsawStructureData", "AvailableActorIdentifiers", "TrimData":
		default:
			if p.raw != nil {
				line["packet"] = n.tree("", typedTree(reflect.ValueOf(p.raw)))
			}
		}
		enc.Encode(line)
	}
}

// playStep joue une étape ; renvoie un incident à signaler (vide si tout va bien).
func playStep(b *botSession, server *serverProc, st step, id uuid.UUID) string {
	switch {
	case st.Console != "":
		line := b.withBotName(st.Console)
		if server.console(line, 3*time.Second) == "" {
			return fmt.Sprintf("console %q : aucune sortie en 3 s", line)
		}
	case st.Command != "":
		return b.command(b.withBotName(strings.TrimPrefix(st.Command, "/")), id)
	case st.Wait != "":
		d, err := time.ParseDuration(st.Wait)
		if err != nil {
			return "attente invalide : " + st.Wait
		}
		time.Sleep(d)
	case st.WaitChunks != nil:
		if !b.waitChunks(*st.WaitChunks, time.Minute) {
			return fmt.Sprintf("chunks du rayon %d non reçus en 60 s", *st.WaitChunks)
		}
	case st.Break != nil:
		p := *st.Break
		b.breakBlock(protocol.BlockPos{p[0], p[1], p[2]}, st.Face, st.Ticks)
	case st.Place != nil:
		p := *st.Place
		b.placeBlock(protocol.BlockPos{p[0], p[1], p[2]}, st.Face)
	case st.Use != nil:
		p := *st.Use
		b.useBlock(protocol.BlockPos{p[0], p[1], p[2]}, st.Face, st.At)
	case st.Hotbar != nil:
		b.selectHotbar(*st.Hotbar)
	case st.Respawn:
		b.requestRespawn()
	case st.IgnoreMotion != nil:
		b.mu.Lock()
		b.surv.ignoreMotion = *st.IgnoreMotion
		b.mu.Unlock()
	case st.Fall:
		return b.fall()
	case st.Eat:
		return b.eat()
	case st.Attack != "":
		return b.attackEntity(st.Attack)
	case st.Interact != "":
		return b.interactEntity(st.Interact)
	case st.Drive != nil:
		return b.drive(*st.Drive)
	case st.Stay:
		b.mu.Lock()
		b.stay, b.surv.falling, b.surv.vy = true, false, 0
		b.mu.Unlock()
	case st.Keys != nil:
		return b.keys(*st.Keys)
	case st.Fly != nil:
		return b.fly(*st.Fly)
	case st.Tame != "":
		return b.tameEntity(st.Tame)
	case st.Reconnect != "":
		d, err := time.ParseDuration(st.Reconnect)
		if err != nil {
			return "pause de reconnexion invalide : " + st.Reconnect
		}
		return b.redial(d)
	case st.Restart:
		return restartServer(b, server)
	case st.Player2 != nil:
		second, inc := b.secondPlayer()
		if inc != "" {
			return inc
		}
		return playStep(second, server, *st.Player2, id)
	case st.Chat != "":
		b.chat(st.Chat)
	case st.Join != nil:
		return b.joinAttempt(*st.Join)
	case st.Ping:
		return b.ping()
	case st.MapInfo:
		return b.mapInfoRequest()
	case st.Send != nil:
		return b.sendPacket(*st.Send)
	case st.Spawns != nil:
		return b.watchSpawns(server, *st.Spawns)
	case st.Loot != nil:
		return b.lootDraws(*st.Loot, id)
	case st.Stack != nil:
		if !b.stackRequest(st.Stack) {
			return "demande de pile sans réponse en 3 s"
		}
	case st.Close:
		b.closeWindow()
	case st.Look != nil:
		b.look(st.Look[0], st.Look[1])
	case st.Sneak != nil:
		return b.sneak(*st.Sneak)
	case st.UseAir:
		return b.useItemInAir()
	case st.Release:
		b.releaseItem()
	case st.OpenInventory:
		return b.openInventory()
	case st.CrafterSlot != nil:
		b.toggleCrafterSlot(*st.CrafterSlot)
	case st.SignText != nil:
		p := *st.SignText
		b.editSign(protocol.BlockPos{p[0], p[1], p[2]}, st.Back, st.Text)
	case st.BookPage != nil:
		b.writeBookPage(st.BookPage.Page, st.BookPage.Text, st.BookPage.Add)
	case st.LecternPage != nil:
		p := *st.LecternPage
		b.turnLecternPage(protocol.BlockPos{p[0], p[1], p[2]}, p[3], p[4])
	default:
		return "étape vide"
	}
	return ""
}

// liveObservation lit l'état du bot en fin de harnais.
func liveObservation(b *botSession, c compareSpec, pal *blockPalette) []any {
	var out []any
	each := func(r *region, f func(x, y, z int32)) {
		step := r.Step
		if step <= 0 {
			step = 1
		}
		lo := [3]int32{min(r.From[0], r.To[0]), min(r.From[1], r.To[1]), min(r.From[2], r.To[2])}
		hi := [3]int32{max(r.From[0], r.To[0]), max(r.From[1], r.To[1]), max(r.From[2], r.To[2])}
		for x := lo[0]; x <= hi[0]; x += step {
			for z := lo[2]; z <= hi[2]; z += step {
				for y := lo[1]; y <= hi[1]; y += step {
					f(x, y, z)
				}
			}
		}
	}
	switch {
	case c.Spawns != nil:
		return b.spawns.observation()
	case c.Blocks != nil:
		each(c.Blocks, func(x, y, z int32) {
			state := "inconnu (sous-chunk non reçu)"
			if id, ok := b.cur().block(x, y, z); ok {
				state = pal.blockState(id, b.hashes)
				if c.Blocks.NamesOnly {
					state, _, _ = strings.Cut(state, "[")
				}
			}
			out = append(out, fmt.Sprintf("%d %d %d %s", x, y, z, state))
		})
	case c.Census != nil:
		counts := map[string]any{}
		each(c.Census, func(x, y, z int32) {
			state := "inconnu (sous-chunk non reçu)"
			if id, ok := b.cur().block(x, y, z); ok {
				state = pal.blockState(id, b.hashes)
				if c.Census.NamesOnly {
					state, _, _ = strings.Cut(state, "[")
				}
			}
			n, _ := counts[state].(int64)
			counts[state] = n + 1
		})
		out = append(out, counts)
	case c.Biomes != nil:
		each(c.Biomes, func(x, y, z int32) {
			biome := "inconnu"
			if id, ok := b.cur().biome(x, y, z); ok {
				biome = fmt.Sprint(id)
			}
			out = append(out, fmt.Sprintf("%d %d %d %s", x, y, z, biome))
		})
	case c.Surface != nil:
		r := *c.Surface
		step := max(r.Step, 1)
		top, bottom := max(r.From[1], r.To[1]), min(r.From[1], r.To[1])
		for x := min(r.From[0], r.To[0]); x <= max(r.From[0], r.To[0]); x += step {
			for z := min(r.From[2], r.To[2]); z <= max(r.From[2], r.To[2]); z += step {
				line := fmt.Sprintf("%d %d : rien entre %d et %d", x, z, bottom, top)
				for y := top; y >= bottom; y-- {
					id, ok := b.cur().block(x, y, z)
					if !ok {
						line = fmt.Sprintf("%d %d : sous-chunk de y = %d non reçu", x, z, y)
						break
					}
					if state := pal.blockState(id, b.hashes); state != "minecraft:air" {
						line = fmt.Sprintf("%d %d : y = %d %s", x, z, y, state)
						break
					}
				}
				out = append(out, line)
			}
		}
	case c.Terrain:
		out = terrainObservation(b)
	case c.Inventory:
		b.mu.Lock()
		keys := make([][2]uint32, 0, len(b.inv))
		for k := range b.inv {
			keys = append(keys, k)
		}
		inv := b.inv
		b.mu.Unlock()
		sort.Slice(keys, func(i, j int) bool {
			if keys[i][0] != keys[j][0] {
				return keys[i][0] < keys[j][0]
			}
			return keys[i][1] < keys[j][1]
		})
		for _, k := range keys {
			if k[0] != 0 && k[0] != 119 && k[0] != 120 {
				continue
			}
			if it := inv[k]; it.Stack.NetworkID != 0 {
				out = append(out, fmt.Sprintf("fenêtre %d, slot %d : %s", k[0], k[1], b.itemText(it, pal)))
				// Content of a bundle, as the server last sent it for its bundle_id.
				if dyn, ok := it.Stack.NBTData["bundle_id"].(int32); ok {
					b.mu.Lock()
					for slot := uint32(0); slot < 64; slot++ {
						if in := b.bundleInv[[2]uint32{uint32(dyn), slot}]; in.Stack.NetworkID != 0 {
							out = append(out, fmt.Sprintf("fenêtre %d, slot %d, case %d du sac : %s", k[0], k[1], slot, b.itemText(in, pal)))
						}
					}
					b.mu.Unlock()
				}
			}
		}
	case len(c.Attributes) > 0:
		b.mu.Lock()
		names := make([]string, 0, len(b.attrs))
		for n := range b.attrs {
			if c.Attributes[0] == "*" || contains(c.Attributes, n) {
				names = append(names, n)
			}
		}
		sort.Strings(names)
		for _, n := range names {
			a := b.attrs[n]
			out = append(out, map[string]any{"Name": n, "Value": float64(a.Value), "Min": float64(a.Min),
				"Max": float64(a.Max), "Default": float64(a.Default)})
		}
		for _, n := range c.Attributes {
			if n != "*" && !contains(names, n) {
				out = append(out, map[string]any{"Name": n, "absent": true})
			}
		}
		b.mu.Unlock()
	case c.Position:
		b.mu.Lock()
		p := b.pos
		b.mu.Unlock()
		out = append(out, map[string]any{"x": round(p[0]), "y": round(p[1]), "z": round(p[2])})
	}
	return out
}

func round(v float32) float64 { return math.Round(float64(v)*1000) / 1000 }

func contains(list []string, s string) bool {
	for _, e := range list {
		if e == s {
			return true
		}
	}
	return false
}
