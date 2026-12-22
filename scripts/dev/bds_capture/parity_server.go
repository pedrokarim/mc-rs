package main

import (
	"bufio"
	"cmp"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"sync"
	"time"
)

// Serveurs du banc de parité : BDS et mc-rs, chacun lancé sur un monde neuf, piloté par sa console (entrée
// standard) et arrêté à la fin de la suite.

// worldConfig : réglages communs aux deux serveurs pour une suite.
type worldConfig struct {
	Seed       string `json:"seed"`
	Generator  string `json:"generator"`
	Gamemode   string `json:"gamemode"`
	Difficulty string `json:"difficulty"`
	// Transport de BDS : nethernet (défaut) ou raknet, qui accepte un second joueur hors ligne.
	Transport string `json:"transport"`
	// Joueurs au plus (max-players de BDS, max_players de mc-rs) ; 0 garde la valeur du banc (10 chez BDS,
	// 4 chez mc-rs).
	MaxPlayers int `json:"max_players"`
	// Authentification Xbox exigée (online-mode de BDS, online_mode de mc-rs). Le joueur du banc est
	// authentifié ; le second joueur et les connexions de l'étape join sont hors ligne.
	OnlineMode bool `json:"online_mode"`
	// BDS visible sur le réseau local (enable-lan-visibility) : sans elle, il ne répond pas au ping RakNet.
	LanVisibility bool `json:"lan_visibility"`
	// Distance de simulation de BDS, en chunks (tick-distance) ; 0 garde 4. Les villages s'étendent sur plus
	// de 64 blocs : la suite villages simule 8 chunks autour du joueur.
	TickDistance int `json:"tick_distance"`
	// Commandes de triche permises (allow-cheats de BDS, allow_cheats de mc-rs) ; absent : permises, comme dans
	// les autres suites.
	AllowCheats *bool `json:"allow_cheats"`
	// Permission d'un joueur qui n'est pas dans la liste des opérateurs (default-player-permission-level de
	// BDS, default_permission_level de mc-rs) : « member » ou « operator » (défaut). En « member », le banc ne
	// nomme pas le bot opérateur sur mc-rs.
	DefaultPermission string `json:"default_permission"`
	// Règles d'apparition qui remplacent celles du jeu (fichiers `spawn_rules/*.json` entiers), par un pack de
	// comportement appliqué au monde chez BDS et par `[world] behavior_packs` chez mc-rs. La suite patrouilles
	// raccourcit ainsi le délai de 10 minutes de minecraft:pillager_patrol.
	SpawnRules []json.RawMessage `json:"spawn_rules"`
	// Functions of a behaviour pack, by name (`sweep/hello`), one command per line: `/function` and `/schedule`
	// answer nothing but errors without one. Left out of the key of the kept BDS records when empty.
	Functions map[string]string `json:"functions,omitempty"`
	// Server settings sent to the client or applied at login, each the BDS key and its mc-rs equivalent; the zero
	// value keeps the default of both servers. force-gamemode, BDS only: a reconnecting player keeps their own
	// mode with it as without it, which mc-rs does already.
	ForceGamemode bool `json:"force_gamemode"`
	// chat-restriction ([server] chat_restriction): None, Dropped or Disabled.
	ChatRestriction string `json:"chat_restriction"`
	// disable-player-interaction ([server] disable_player_interaction).
	DisablePlayerInteraction bool `json:"disable_player_interaction"`
	// disable-custom-skins ([server] disable_custom_skins).
	DisableCustomSkins bool `json:"disable_custom_skins"`
	// disable-persona, BDS only: StartGame keeps PersonaDisabled false with it, mc-rs has no key.
	DisablePersona bool `json:"disable_persona"`
	// texturepack-required ([resource_pack] must_accept).
	TexturePackRequired bool `json:"texturepack_required"`
	// compression-threshold ([server] compression_threshold); 0 keeps 1.
	CompressionThreshold int `json:"compression_threshold"`
	// compression-algorithm ([server] compression_algorithm): zlib or snappy; empty keeps zlib.
	CompressionAlgorithm string `json:"compression_algorithm"`
	// [movement] switches of mc-rs set for the suite, BDS having no equivalent: a correction still off by default is
	// measured by the suite that turns it on (`{"simulate_boats": true}` for montures).
	McrsMovement map[string]bool `json:"mcrs_movement"`
}

// mcrsMovementSection: the [movement] section of mc-rs for McrsMovement, empty without it.
func (w worldConfig) mcrsMovementSection() string {
	if len(w.McrsMovement) == 0 {
		return ""
	}
	keys := make([]string, 0, len(w.McrsMovement))
	for k := range w.McrsMovement {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	var b strings.Builder
	b.WriteString("\n[movement]\n")
	for _, k := range keys {
		fmt.Fprintf(&b, "%s = %t\n", k, w.McrsMovement[k])
	}
	return b.String()
}

// mcrsServerSettings: [server] keys of mc-rs for the settings a suite changes (worldConfig), one per line.
func (w worldConfig) mcrsServerSettings() string {
	var b strings.Builder
	if w.TickDistance > 0 {
		fmt.Fprintf(&b, "tick_distance = %d\n", w.TickDistance)
	}
	if w.ChatRestriction != "" {
		fmt.Fprintf(&b, "chat_restriction = %q\n", strings.ToLower(w.ChatRestriction))
	}
	if w.DisablePlayerInteraction {
		b.WriteString("disable_player_interaction = true\n")
	}
	if w.DisableCustomSkins {
		b.WriteString("disable_custom_skins = true\n")
	}
	if w.CompressionThreshold > 0 {
		fmt.Fprintf(&b, "compression_threshold = %d\n", w.CompressionThreshold)
	}
	if w.CompressionAlgorithm != "" {
		fmt.Fprintf(&b, "compression_algorithm = %q\n", w.CompressionAlgorithm)
	}
	return b.String()
}

// Pack de comportement des règles d'apparition d'une suite (worldConfig.SpawnRules).
const (
	rulesPackDir     = "development_behavior_packs/mcrs_parity_rules"
	rulesPackUUID    = "0b7d2f64-91c3-4a5e-8f1d-6e2a9c4b7d35"
	rulesModuleUUID  = "c84e1a97-2f5b-4d63-a0e8-3b9f6d2c1e74"
	rulesPackVersion = "[1, 0, 0]"
)

// writeRulesPack writes the pack of the spawn rules and functions of a suite to `dir` (none: removes it) and
// returns true if it exists.
func writeRulesPack(dir string, rules []json.RawMessage, functions map[string]string) (bool, error) {
	if err := os.RemoveAll(dir); err != nil {
		return false, err
	}
	if len(rules) == 0 && len(functions) == 0 {
		return false, nil
	}
	for name, lines := range functions {
		path := filepath.Join(dir, "functions", filepath.FromSlash(name)+".mcfunction")
		if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
			return false, err
		}
		if err := os.WriteFile(path, []byte(lines+"\n"), 0o644); err != nil {
			return false, err
		}
	}
	if err := os.MkdirAll(filepath.Join(dir, "spawn_rules"), 0o755); err != nil {
		return false, err
	}
	manifest := fmt.Sprintf(`{
  "format_version": 2,
  "header": {
    "name": "mc-rs parity rules",
    "description": "Règles d'apparition d'une suite de bds-capture parity",
    "uuid": "%s",
    "version": %s,
    "min_engine_version": [1, 26, 50]
  },
  "modules": [{"type": "data", "uuid": "%s", "version": %s}]
}
`, rulesPackUUID, rulesPackVersion, rulesModuleUUID, rulesPackVersion)
	if err := os.WriteFile(filepath.Join(dir, "manifest.json"), []byte(manifest), 0o644); err != nil {
		return false, err
	}
	for i, rule := range rules {
		var parsed struct {
			Rules struct {
				Description struct {
					Identifier string `json:"identifier"`
				} `json:"description"`
			} `json:"minecraft:spawn_rules"`
		}
		if err := json.Unmarshal(rule, &parsed); err != nil || parsed.Rules.Description.Identifier == "" {
			return false, fmt.Errorf("règle d'apparition %d sans identifiant : %v", i, err)
		}
		name := strings.TrimPrefix(parsed.Rules.Description.Identifier, "minecraft:") + ".json"
		if err := os.WriteFile(filepath.Join(dir, "spawn_rules", name), rule, 0o644); err != nil {
			return false, err
		}
	}
	return true, nil
}

// cheats : commandes de triche permises dans la suite.
func (w worldConfig) cheats() bool { return w.AllowCheats == nil || *w.AllowCheats }

func (w worldConfig) withDefaults() worldConfig {
	if w.Seed == "" {
		w.Seed = "4817747595384169343"
	}
	if w.Generator == "" {
		w.Generator = "noise"
	}
	if w.Gamemode == "" {
		w.Gamemode = "survival"
	}
	if w.Difficulty == "" {
		w.Difficulty = "normal"
	}
	if w.DefaultPermission == "" {
		w.DefaultPermission = "operator"
	}
	return w
}

// serverProc : processus d'un serveur et sa console.
type serverProc struct {
	name string
	cmd  *exec.Cmd
	// Paramètres du lancement, repris par relaunch (redémarrage sur le même monde, parity_survival.go).
	exe, dir, logPath, readyLine string
	env                          []string
	stdin                        io.WriteCloser
	ready                        chan struct{}
	done                         chan struct{}

	mu    sync.Mutex
	lines []string
	wake  chan struct{}
}

var ansiRe = regexp.MustCompile(`\x1b\[[0-9;]*m`)

// startProc lance exe dans dir et recopie sa sortie dans logPath ; ready se ferme à la première ligne qui
// contient readyLine.
func startProc(name, exe, dir, logPath, readyLine string, env []string) (*serverProc, error) {
	p := &serverProc{name: name, exe: exe, dir: dir, logPath: logPath, readyLine: readyLine, env: env,
		wake: make(chan struct{}, 1)}
	if err := p.launch(os.O_CREATE | os.O_WRONLY | os.O_TRUNC); err != nil {
		return nil, err
	}
	return p, nil
}

// launch démarre le processus ; logFlags dit si le journal repart de zéro ou se prolonge (relaunch).
func (p *serverProc) launch(logFlags int) error {
	cmd := exec.Command(p.exe)
	cmd.Dir = p.dir
	cmd.Env = append(os.Environ(), p.env...)
	stdin, err := cmd.StdinPipe()
	if err != nil {
		return err
	}
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return err
	}
	cmd.Stderr = cmd.Stdout
	logFile, err := os.OpenFile(p.logPath, logFlags, 0o644)
	if err != nil {
		return err
	}
	if err := cmd.Start(); err != nil {
		logFile.Close()
		return err
	}
	ready, done := make(chan struct{}), make(chan struct{})
	p.mu.Lock()
	p.cmd, p.stdin, p.ready, p.done = cmd, stdin, ready, done
	p.mu.Unlock()
	go func() {
		defer logFile.Close()
		once := sync.Once{}
		scanner := bufio.NewScanner(stdout)
		scanner.Buffer(make([]byte, 1<<16), 1<<20)
		for scanner.Scan() {
			line := ansiRe.ReplaceAllString(scanner.Text(), "")
			fmt.Fprintln(logFile, line)
			if strings.Contains(line, p.readyLine) {
				once.Do(func() { close(ready) })
			}
			p.mu.Lock()
			p.lines = append(p.lines, line)
			p.mu.Unlock()
			select {
			case p.wake <- struct{}{}:
			default:
			}
		}
	}()
	go func() {
		cmd.Wait()
		close(done)
	}()
	return nil
}

func (p *serverProc) waitReady(timeout time.Duration) error {
	select {
	case <-p.ready:
		return nil
	case <-p.done:
		return fmt.Errorf("%s s'est arrêté avant d'être prêt", p.name)
	case <-time.After(timeout):
		return fmt.Errorf("%s n'est pas prêt après %s", p.name, timeout)
	}
}

// console envoie une commande et attend une ligne de sortie qui contient l'un des motifs (ou, sans motif,
// une ligne quelconque), au plus timeout. Renvoie la ligne trouvée.
func (p *serverProc) console(command string, timeout time.Duration, patterns ...string) string {
	p.mu.Lock()
	start := len(p.lines)
	p.mu.Unlock()
	fmt.Fprintln(p.stdin, command)
	deadline := time.After(timeout)
	for {
		p.mu.Lock()
		for _, line := range p.lines[start:] {
			// mc-rs recopie chaque commande de la console dans son journal et y écrit son activité de fond
			// (veille, chunks enregistrés, paquets reçus) : rien de cela n'est une réponse (BDS n'en écrit aucune
			// avec sendCommandFeedback à faux).
			if isBackgroundLine(line) {
				continue
			}
			if len(patterns) == 0 {
				p.mu.Unlock()
				return line
			}
			for _, pat := range patterns {
				if strings.Contains(line, pat) {
					p.mu.Unlock()
					return line
				}
			}
		}
		start = len(p.lines)
		p.mu.Unlock()
		select {
		case <-p.wake:
		case <-deadline:
			return ""
		case <-p.done:
			return ""
		}
	}
}

// stop envoie la commande d'arrêt et tue le processus s'il tourne encore après grace (le monde de la suite
// est jeté : rien à enregistrer).
func (p *serverProc) stop(command string, grace time.Duration) {
	fmt.Fprintln(p.stdin, command)
	select {
	case <-p.done:
	case <-time.After(grace):
		p.cmd.Process.Kill()
		<-p.done
	}
}

// bdsServer prépare la copie de BDS : server.properties réécrit d'après la suite, monde de la suite supprimé
// pour repartir d'un monde neuf.
type bdsServer struct {
	exe                   string
	port, portV6, udpPort int
	levelName             string
	viewDistance          int
	// Joueurs admis (0 : 10, valeur du banc de parité) ; le banc de charge (load.go) en connecte davantage.
	maxPlayers int
}

func (b bdsServer) start(w worldConfig, logPath string) (*serverProc, error) {
	dir := filepath.Dir(b.exe)
	props := filepath.Join(dir, "server.properties")
	data, err := os.ReadFile(props)
	if err != nil {
		return nil, err
	}
	values := map[string]string{
		"server-port":                          fmt.Sprint(b.port),
		"server-portv6":                        fmt.Sprint(b.portV6),
		"server-udp-ports":                     fmt.Sprint(b.udpPort),
		"level-name":                           b.levelName,
		"level-seed":                           w.Seed,
		"gamemode":                             w.Gamemode,
		"difficulty":                           w.Difficulty,
		"allow-cheats":                         fmt.Sprint(w.cheats()),
		"online-mode":                          fmt.Sprint(w.OnlineMode),
		"allow-list":                           "false",
		"default-player-permission-level":      w.DefaultPermission,
		"view-distance":                        fmt.Sprint(b.viewDistance),
		"max-players":                          fmt.Sprint(max(b.maxPlayers, 10)),
		"tick-distance":                        "4",
		"client-side-chunk-generation-enabled": "false",
		"enable-lan-visibility":                fmt.Sprint(w.LanVisibility),
		"player-idle-timeout":                  "0",
		"content-log-console-output-enabled":   "false",
		"transport":                            "nethernet",
	}
	if w.Transport == "raknet" {
		values["transport"] = "raknet"
	}
	if w.MaxPlayers > 0 {
		values["max-players"] = fmt.Sprint(w.MaxPlayers)
	}
	if w.TickDistance > 0 {
		values["tick-distance"] = fmt.Sprint(w.TickDistance)
	}
	values["force-gamemode"] = fmt.Sprint(w.ForceGamemode)
	values["chat-restriction"] = cmp.Or(w.ChatRestriction, "None")
	values["disable-player-interaction"] = fmt.Sprint(w.DisablePlayerInteraction)
	values["disable-custom-skins"] = fmt.Sprint(w.DisableCustomSkins)
	values["disable-persona"] = fmt.Sprint(w.DisablePersona)
	values["texturepack-required"] = fmt.Sprint(w.TexturePackRequired)
	values["compression-threshold"] = fmt.Sprint(cmp.Or(w.CompressionThreshold, 1))
	values["compression-algorithm"] = cmp.Or(w.CompressionAlgorithm, "zlib")
	if w.Generator == "flat" {
		values["level-type"] = "FLAT"
	} else {
		values["level-type"] = "DEFAULT"
	}
	var out []string
	seen := map[string]bool{}
	for _, line := range strings.Split(strings.ReplaceAll(string(data), "\r\n", "\n"), "\n") {
		key, _, ok := strings.Cut(line, "=")
		if v, known := values[strings.TrimSpace(key)]; ok && known && !strings.HasPrefix(line, "#") {
			line = key + "=" + v
			seen[strings.TrimSpace(key)] = true
		}
		out = append(out, line)
	}
	for k, v := range values {
		if !seen[k] {
			out = append(out, k+"="+v)
		}
	}
	if err := os.WriteFile(props, []byte(strings.Join(out, "\n")), 0o644); err != nil {
		return nil, err
	}
	if err := os.RemoveAll(filepath.Join(dir, "worlds", b.levelName)); err != nil {
		return nil, err
	}
	rulesPack, err := writeRulesPack(filepath.Join(dir, filepath.FromSlash(rulesPackDir)), w.SpawnRules, w.Functions)
	if err != nil {
		return nil, err
	}
	if rulesPack {
		world := filepath.Join(dir, "worlds", b.levelName)
		if err := os.MkdirAll(world, 0o755); err != nil {
			return nil, err
		}
		applied := fmt.Sprintf(`[{"pack_id": "%s", "version": %s}]`+"\n", rulesPackUUID, rulesPackVersion)
		if err := os.WriteFile(filepath.Join(world, "world_behavior_packs.json"), []byte(applied), 0o644); err != nil {
			return nil, err
		}
	}
	// Opérateurs et liste d'autorisation repartent de zéro : `op` et `allowlist` à la console les écrivent dans ces
	// fichiers, que BDS relit au démarrage suivant (le 16 décembre 2026, le bot nommé opérateur par la suite
	// `administration` restait opérateur dans `membre-par-defaut`).
	for _, name := range []string{"permissions.json", "allowlist.json"} {
		if err := os.WriteFile(filepath.Join(dir, name), []byte("[]\n"), 0o644); err != nil {
			return nil, err
		}
	}
	return startProc("BDS", b.exe, dir, logPath, "Server started.", nil)
}

// mcrsServer : dossier d'exécution propre au banc (`run/parity/` par défaut), réécrit à chaque suite.
type mcrsServer struct {
	exe          string
	dir          string
	port         int
	viewDistance int
	world        string
	// Joueurs admis (0 : 4, valeur du banc de parité) ; le banc de charge (load.go) en connecte davantage.
	maxPlayers int
	// Filtre RUST_LOG (vide : info), par exemple pour suivre les bibliothèques WebRTC (nethernet_stress.go).
	rustLog string
}

func (m mcrsServer) start(w worldConfig, logPath string, ops []string) (*serverProc, error) {
	if err := os.MkdirAll(m.dir, 0o755); err != nil {
		return nil, err
	}
	if err := os.MkdirAll(filepath.Join(m.dir, "empty_packs"), 0o755); err != nil {
		return nil, err
	}
	behaviorPacks := "[]"
	rulesPack, err := writeRulesPack(filepath.Join(m.dir, "parity_rules_pack"), w.SpawnRules, nil)
	if err != nil {
		return nil, err
	}
	// mc-rs reads functions from `behavior_packs/` of its run folder (commands/state.rs).
	if _, err := writeRulesPack(filepath.Join(m.dir, "behavior_packs", "parity_functions"), nil, w.Functions); err != nil {
		return nil, err
	}
	if rulesPack {
		behaviorPacks = `["parity_rules_pack"]`
	}
	maxPlayers := max(m.maxPlayers, 4)
	if w.MaxPlayers > 0 {
		maxPlayers = w.MaxPlayers
	}
	config := fmt.Sprintf(`# Écrit par bds-capture parity à chaque suite : ne pas modifier à la main.
[server]
motd = "mc-rs parity"
sub_motd = "parity"
port = %d
max_players = %d
online_mode = %t
view_distance = %d
tick_rate = 10
default_permission_level = %q
%s
[world]
name = %q
generator = %q
seed = %s
behavior_packs = %s

[gameplay]
gamemode = %q
difficulty = %q
allow_cheats = %t
pvp = true
do_daylight_cycle = true
do_weather_cycle = true
spawn_protection = 0
%s
[logging]
directory = "logs"
rotation = "never"
max_files = 0
level = "info"
stdout = true
file = false
ansi = false

[webui]
enabled = false

[resource_pack]
directory = "empty_packs"
must_accept = %t

[menu_forge]
enabled = false

[nethernet]
lan_visibility = %t
lan_discovery_port = %d
`, m.port, maxPlayers, w.OnlineMode, m.viewDistance, w.DefaultPermission, w.mcrsServerSettings(), m.world,
		w.Generator, w.Seed, behaviorPacks, w.Gamemode, w.Difficulty, w.cheats(), w.mcrsMovementSection(),
		w.TexturePackRequired,
		w.LanVisibility, mcrsLanPort(m.port))
	if err := os.WriteFile(filepath.Join(m.dir, "server.toml"), []byte(config), 0o644); err != nil {
		return nil, err
	}
	if ops == nil {
		ops = []string{} // `null` n'est pas lu par mc-rs, qui reprendrait alors l'état par défaut
	}
	state, _ := json.MarshalIndent(map[string]any{"ops": ops}, "", "  ")
	if err := os.WriteFile(filepath.Join(m.dir, "server-state.json"), state, 0o644); err != nil {
		return nil, err
	}
	if err := os.RemoveAll(filepath.Join(m.dir, "worlds", m.world)); err != nil {
		return nil, err
	}
	return startProc("mc-rs", m.exe, m.dir, logPath, "Server listening on", []string{"RUST_BACKTRACE=full", "RUST_LOG=" + cmp.Or(m.rustLog, "info")})
}

// mcrsLogLine : ligne du journal de mc-rs (tracing) : heure, niveau, cible du message.
var mcrsLogLine = regexp.MustCompile(`^\d\d:\d\d:\d\d\.\d+\s+(?:TRACE|DEBUG|INFO|WARN|ERROR)\s+(\S+): `)

// isBackgroundLine : ligne du journal de mc-rs qui ne répond pas à une commande de la console. Les réponses
// viennent des modules de commandes ; la ligne « [CMD] Console: » n'est que l'écho de la commande.
func isBackgroundLine(line string) bool {
	m := mcrsLogLine.FindStringSubmatch(line)
	if m == nil {
		return false
	}
	return !strings.HasPrefix(m[1], "mc_rs_server::commands") || strings.Contains(line, "[CMD] ")
}
