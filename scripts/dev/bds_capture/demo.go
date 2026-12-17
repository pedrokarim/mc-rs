package main

// `bds-capture demo` plays a demo script (demos/*.json) on BDS or on mc-rs, to film the game with a real client: the
// server starts on a fresh world, the bot joins and builds the scene, the viewer (the real client) comes in, a
// countdown runs in the chat, then the bot plays the take at a human pace while /camera commands move the viewer's
// camera. The same script on both servers gives two takes of the same scene. Procedure: README.md, « Mode démo ».

import (
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"math"
	"os"
	"os/signal"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"syscall"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// demoScript is one take. Every coordinate of the steps (break, place, use, sign_text, walk, look_at, camera pos and
// facing) and the {ox} {oy} {oz} placeholders are relative to the anchor.
type demoScript struct {
	Name        string      `json:"name"`
	Description string      `json:"description"`
	World       worldConfig `json:"world"`
	// Anchor: absolute block the scene is built on; the bot is teleported on top of it. Without it, the block the
	// bot spawns on, which differs between BDS and mc-rs when their spawn points differ.
	Anchor *[3]int32 `json:"anchor"`
	// Setup: played by the bot once in game, before the viewer comes (stage, items, rules). Leading console steps
	// run before the bot connects, like in a bench suite.
	Setup []demoStep `json:"setup"`
	// Viewer: played once the viewer is in game, before the countdown (spectator mode, teleport, HUD). Skipped when
	// the bot plays alone (-alone).
	Viewer []demoStep `json:"viewer"`
	// Steps: the take itself, after the countdown.
	Steps []demoStep `json:"steps"`
}

// demoStep is a bench step (parity_harness.go) or one of the demo actions below. Note goes to the terminal, for the
// person filming, with or without another action.
type demoStep struct {
	step
	// Walk: walk to (x, z) at the walking pace, the height following the ground.
	Walk *[2]float32 `json:"walk"`
	// LookAt: turn the head toward a point over 0.4 s.
	LookAt *[3]float32 `json:"look_at"`
	Camera *cameraShot `json:"camera"`
	// Say: chat line from the server console.
	Say string `json:"say"`
	// Survey: log the ground height every 8 blocks around the anchor, up to this distance, to place camera shots.
	Survey int32  `json:"survey"`
	Note   string `json:"note"`
}

// cameraShot is one /camera command for the viewer, run by the bot.
type cameraShot struct {
	// Preset: minecraft:free by default.
	Preset string `json:"preset"`
	// Ease: transition time in seconds, with the Curve easing (in_out_sine by default).
	Ease  float64     `json:"ease"`
	Curve string      `json:"curve"`
	Pos   *[3]float64 `json:"pos"`
	// Rot: pitch then yaw, in degrees.
	Rot *[2]float64 `json:"rot"`
	// Facing: a point [x, y, z] or an entity selector ("{bot}", "@e[type=zombie,c=1]").
	Facing json.RawMessage `json:"facing"`
	// Attach and Target: entity selectors for attach_to_entity and target_entity.
	Attach string `json:"attach"`
	Target string `json:"target"`
	Clear  bool   `json:"clear"`
	// Fade: fade in, hold and fade out times in seconds, with an optional Color (0 to 255).
	Fade  *[3]float64 `json:"fade"`
	Color *[3]int     `json:"color"`
}

// demoRun is the state of a take being played.
type demoRun struct {
	bot    *botSession
	server *serverProc
	anchor [3]int32
	viewer string
	script string
}

func demo(args []string) {
	fs := flag.NewFlagSet("demo", flag.ExitOnError)
	root := fs.String("root", findRepoRoot(), "racine du dépôt mc-rs")
	target := fs.String("target", "", "serveur filmé : bds ou mcrs")
	scriptPath := fs.String("script", "", "script de démo (scripts/dev/bds_capture/demos/*.json)")
	bdsExe := fs.String("bds", "", "bedrock_server.exe d'une copie de BDS à soi (défaut : run/bds/)")
	mcrsExe := fs.String("mcrs", "", "binaire de mc-rs (défaut : target/release/mc-rs-server.exe)")
	mcrsDir := fs.String("mcrs-dir", "", "dossier d'exécution de mc-rs pour la démo (défaut : run/demo)")
	mcrsPort := fs.Int("mcrs-port", 19145, "port de mc-rs (RakNet et signalisation NetherNet)")
	bdsPort := fs.Int("bds-port", 19150, "port de signalisation de BDS (server-port)")
	bdsPort6 := fs.Int("bds-port6", 19151, "server-portv6 de BDS")
	bdsUDP := fs.Int("bds-udp", 19152, "port UDP WebRTC de BDS (server-udp-ports)")
	viewDistance := fs.Int("view-distance", 12, "distance de vue des deux serveurs, en chunks")
	viewer := fs.String("viewer", "", "nom du joueur qui filme (vide : le premier joueur qui arrive)")
	alone := fs.Bool("alone", false, "jouer sans spectateur : la caméra vise le bot, les étapes viewer sont sautées")
	wait := fs.Duration("wait", 10*time.Minute, "attente du spectateur")
	countdown := fs.Int("countdown", 5, "compte à rebours dans le chat, en secondes")
	hold := fs.Duration("hold", 5*time.Second, "temps laissé après la dernière étape, avant l'arrêt du serveur")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt)")
	fs.Parse(args)

	if *target != "bds" && *target != "mcrs" {
		log.Fatalf("-target : bds ou mcrs, pas %q", *target)
	}
	data, err := os.ReadFile(*scriptPath)
	if err != nil {
		log.Fatalf("-script : %v", err)
	}
	var script demoScript
	if err := json.Unmarshal(data, &script); err != nil {
		log.Fatalf("%s : %v", *scriptPath, err)
	}
	// The real client and the bot both sign in with an Xbox account; mc-rs asks for it in NetherNet.
	world := script.World.withDefaults()
	world.OnlineMode = true

	r := *root
	pick := func(v, def string) string {
		if v != "" {
			return v
		}
		return filepath.Join(r, def)
	}
	palette, err := loadPalette(r)
	if err != nil {
		log.Fatalf("palette : %v", err)
	}
	token, err := tokenSource(*tokenPath)
	if err != nil {
		log.Fatalf("authentification : %v", err)
	}
	name := strings.TrimSuffix(filepath.Base(*scriptPath), filepath.Ext(*scriptPath))
	out := filepath.Join(pick(*mcrsDir, "run/demo"), "takes", name)
	if err := os.MkdirAll(out, 0o755); err != nil {
		log.Fatal(err)
	}

	var server *serverProc
	var network, addr, viewerAddr string
	hashes := false
	switch *target {
	case "bds":
		bds := bdsServer{exe: pick(*bdsExe, "run/bds/bedrock_server.exe"), port: *bdsPort, portV6: *bdsPort6,
			udpPort: *bdsUDP, levelName: "demo", viewDistance: *viewDistance}
		server, err = bds.start(world, filepath.Join(out, "bds.log"))
		network, addr, hashes = "nethernet", fmt.Sprintf("http://127.0.0.1:%d", *bdsPort), true
		viewerAddr = fmt.Sprintf("127.0.0.1, port %d", *bdsPort)
	case "mcrs":
		mcrs := mcrsServer{exe: pick(*mcrsExe, "target/release/mc-rs-server.exe"), dir: pick(*mcrsDir, "run/demo"),
			port: *mcrsPort, viewDistance: *viewDistance, world: "demo"}
		server, err = mcrs.start(world, filepath.Join(out, "mcrs.log"), nil)
		network, addr = "raknet", fmt.Sprintf("127.0.0.1:%d", *mcrsPort)
		viewerAddr = fmt.Sprintf("127.0.0.1, port %d", *mcrsPort)
	}
	if err != nil {
		log.Fatalf("%s : %v", *target, err)
	}
	// From here on, every exit stops the server: log.Fatalf skips deferred calls, and a server left running
	// keeps the demo world locked for the next run.
	// shortcut: a hard kill of bds-capture (TerminateProcess) still leaves the server running; put it in a
	// Windows job object if takes are ever stopped that way.
	var stopOnce sync.Once
	stopServer := func() { stopOnce.Do(func() { server.stop("stop", 30*time.Second) }) }
	defer stopServer()
	fatalf := func(format string, args ...any) {
		log.Printf(format, args...)
		stopServer()
		os.Exit(1)
	}
	interrupt := make(chan os.Signal, 1)
	signal.Notify(interrupt, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-interrupt
		fatalf("interrompu : arrêt du serveur")
	}()
	if err := server.waitReady(3 * time.Minute); err != nil {
		fatalf("%s : %v", *target, err)
	}

	setup := script.Setup
	for len(setup) > 0 && setup[0].Console != "" {
		server.console(setup[0].Console, 3*time.Second)
		setup = setup[1:]
	}
	b, err := dialBot(*target, network, addr, token, hashes)
	if err != nil {
		fatalf("bot : %v", err)
	}
	b.mu.Lock()
	b.palette = palette
	b.mu.Unlock()
	if *target == "mcrs" {
		server.console(fmt.Sprintf("op %q", b.name), 3*time.Second)
	}
	time.Sleep(3 * time.Second)
	b.endLogin()
	if !b.waitChunks(2, time.Minute) {
		log.Printf("chunks autour du bot non reçus en 60 s")
	}

	run := &demoRun{bot: b, server: server, script: name}
	if script.Anchor != nil {
		run.anchor = *script.Anchor
		a := run.anchor
		run.play(demoStep{step: step{Command: fmt.Sprintf("/tp {bot} %d.5 %d %d.5", a[0], a[1]+1, a[2])}}, "anchor", 0)
		time.Sleep(time.Second)
		if !b.waitChunks(2, time.Minute) {
			log.Printf("chunks autour de l'ancre non reçus en 60 s")
		}
	} else {
		b.mu.Lock()
		feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
		b.mu.Unlock()
		run.anchor = [3]int32{floor32(feet.X()), floor32(feet.Y()) - 1, floor32(feet.Z())}
	}
	log.Printf("bot %s en jeu, ancre %v", b.name, run.anchor)
	run.playAll("setup", setup, len(script.Setup)-len(setup))

	if *alone {
		run.viewer = b.name
	} else {
		log.Printf("en attente du spectateur : rejoindre %s (%s), monde « demo »", viewerAddr, *target)
		if run.viewer = b.waitViewer(*viewer, *wait); run.viewer == "" {
			fatalf("aucun spectateur en %s", *wait)
		}
		log.Printf("spectateur %s en jeu", run.viewer)
		run.playAll("viewer", script.Viewer, 0)
	}
	log.Printf("compte à rebours : lancer l'enregistrement")
	for i := *countdown; i > 0; i-- {
		tick := time.Now()
		run.say(strconv.Itoa(i))
		time.Sleep(time.Second - time.Since(tick))
	}
	started, takeStart := time.Now(), b.ms()
	run.playAll("take", script.Steps, 0)
	log.Printf("prise jouée en %.1f s", time.Since(started).Seconds())
	time.Sleep(*hold)

	b.close()
	time.Sleep(500 * time.Millisecond)
	s2c, c2s := b.split()
	writeRecords(filepath.Join(out, *target+"_s2c.bin"), s2c)
	writeRecords(filepath.Join(out, *target+"_c2s.bin"), c2s)
	takeReport(decodeRecords(s2c), takeStart)
	log.Printf("paquets de la prise dans %s", out)
}

// takePackets: packets of what the viewer sees, counted during the take to compare the two servers.
var takePackets = []string{"CameraInstruction", "SetHud", "UpdateBlock", "LevelEvent", "LevelSoundEvent", "AddActor",
	"AddItemActor", "TakeItemActor", "RemoveActor", "ActorEvent", "Animate", "ContainerOpen", "ContainerClose",
	"InventoryContent", "InventorySlot", "CorrectPlayerMovePrediction"}

// takeReport logs the commands refused during the take and the count of each packet the viewer sees.
func takeReport(pks []decodedPacket, from uint64) {
	counts := map[string]int{}
	refused := 0
	for _, p := range pks {
		if p.ms < from {
			continue
		}
		counts[p.name]++
		if out, ok := p.raw.(*packet.CommandOutput); ok && out.SuccessCount == 0 {
			refused++
			for _, m := range out.OutputMessages {
				log.Printf("commande refusée : %s %v", m.Message, m.Parameters)
			}
		}
	}
	var parts []string
	for _, name := range takePackets {
		parts = append(parts, fmt.Sprintf("%s %d", name, counts[name]))
	}
	log.Printf("%d commande(s) refusée(s) pendant la prise", refused)
	log.Printf("paquets de la prise : %s", strings.Join(parts, ", "))
}

// playAll plays a list of steps; an incident is logged and the take goes on.
func (d *demoRun) playAll(part string, steps []demoStep, first int) {
	for i, st := range steps {
		if inc := d.play(st, part, first+i); inc != "" {
			log.Printf("%s %d : %s", part, first+i, inc)
		}
	}
}

// play plays one step and returns an incident to report (empty when all went well).
func (d *demoRun) play(st demoStep, part string, index int) string {
	if st.Note != "" {
		log.Printf(">> %s", st.Note)
	}
	b := d.bot
	switch {
	case st.Walk != nil:
		o := d.origin()
		return b.walkTo(o[0]+st.Walk[0], o[2]+st.Walk[1])
	case st.LookAt != nil:
		o := d.origin()
		b.turnTo(mgl32.Vec3{o[0] + st.LookAt[0], o[1] + st.LookAt[1], o[2] + st.LookAt[2]}, 400*time.Millisecond)
	case st.Camera != nil:
		line, err := st.Camera.command(d.origin())
		if err != nil {
			return err.Error()
		}
		d.send(line, part, index)
	case st.Command != "":
		d.send(st.Command, part, index)
	case st.Say != "":
		d.say(d.expand(st.Say))
	case st.Survey > 0:
		d.survey(st.Survey)
	default:
		inc := playStep(b, d.server, d.absolute(st.step), d.id(part, index))
		if inc == "étape vide" && st.Note != "" {
			// A note alone.
			return ""
		}
		return inc
	}
	return ""
}

// send sends a command as the player without waiting for its answer: with sendCommandFeedback off, a command that
// succeeds may get none, and the script's pauses set the pace. Refused commands are counted at the end of the take.
func (d *demoRun) send(line, part string, index int) {
	d.bot.conn.WritePacket(&packet.CommandRequest{
		CommandLine:   strings.TrimPrefix(d.expand(line), "/"),
		CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: d.id(part, index)},
		Version:       "latest",
	})
	time.Sleep(100 * time.Millisecond)
}

// say writes a chat line from the console. BDS writes nothing back to its console for it: the wait is short.
func (d *demoRun) say(text string) {
	d.server.console("say "+text, 200*time.Millisecond)
}

// survey logs, every 8 blocks around the anchor, the height of the highest block that is not air (water included)
// relative to the anchor, from 48 blocks above it down to 32 below; "?" for a chunk not received.
func (d *demoRun) survey(radius int32) {
	w := d.bot.cur()
	for dz := -radius; dz <= radius; dz += 8 {
		row := fmt.Sprintf("z %+4d :", dz)
		for dx := -radius; dx <= radius; dx += 8 {
			cell := "    ?"
			for y := d.anchor[1] + 48; y >= d.anchor[1]-32; y-- {
				id, ok := w.block(d.anchor[0]+dx, y, d.anchor[2]+dz)
				if !ok {
					break
				}
				if state := d.bot.palette.blockState(id, d.bot.hashes); state != "minecraft:air" {
					cell = fmt.Sprintf(" %+4d", y-d.anchor[1])
					if isLiquid(state) {
						cell = fmt.Sprintf("~%+4d", y-d.anchor[1])
					}
					break
				}
			}
			row += cell
		}
		log.Printf("%s", row)
	}
}

func (d *demoRun) id(part string, index int) uuid.UUID {
	return uuid.NewSHA1(uuid.NameSpaceOID, []byte(fmt.Sprintf("demo/%s/%s/%d", d.script, part, index)))
}

// origin: the anchor as a point, its corner of lowest coordinates.
func (d *demoRun) origin() [3]float32 {
	return [3]float32{float32(d.anchor[0]), float32(d.anchor[1]), float32(d.anchor[2])}
}

// anchorPlaceholder: {ox}, {oy}, {oz}, a coordinate of the anchor, with an optional whole offset ({ox+8}, {oy-1}).
var anchorPlaceholder = regexp.MustCompile(`\{o([xyz])([+-][0-9]+)?\}`)

// expand fills the placeholders of a command: {viewer}, {bot} and the anchor's coordinates.
func (d *demoRun) expand(line string) string {
	line = strings.NewReplacer("{viewer}", d.viewer, "{bot}", d.bot.name).Replace(line)
	return anchorPlaceholder.ReplaceAllStringFunc(line, func(m string) string {
		parts := anchorPlaceholder.FindStringSubmatch(m)
		v := int(d.anchor[strings.Index("xyz", parts[1])])
		if parts[2] != "" {
			offset, _ := strconv.Atoi(parts[2])
			v += offset
		}
		return strconv.Itoa(v)
	})
}

// absolute turns the coordinates of a bench step, relative to the anchor, into world coordinates.
func (d *demoRun) absolute(st step) step {
	shift := func(p *[3]int32) *[3]int32 {
		if p == nil {
			return nil
		}
		return &[3]int32{p[0] + d.anchor[0], p[1] + d.anchor[1], p[2] + d.anchor[2]}
	}
	st.Break, st.Place, st.Use, st.SignText = shift(st.Break), shift(st.Place), shift(st.Use), shift(st.SignText)
	if st.LecternPage != nil {
		p := *st.LecternPage
		p[0], p[1], p[2] = p[0]+d.anchor[0], p[1]+d.anchor[1], p[2]+d.anchor[2]
		st.LecternPage = &p
	}
	st.Command, st.Console = d.expand(st.Command), d.expand(st.Console)
	return st
}

// command builds the /camera command of a shot, its positions moved by the origin.
func (c cameraShot) command(o [3]float32) (string, error) {
	var parts []string
	switch {
	case c.Clear:
		parts = append(parts, "clear")
	case c.Fade != nil:
		parts = append(parts, "fade", "time", coord(c.Fade[0]), coord(c.Fade[1]), coord(c.Fade[2]))
		if c.Color != nil {
			parts = append(parts, "color", strconv.Itoa(c.Color[0]), strconv.Itoa(c.Color[1]), strconv.Itoa(c.Color[2]))
		}
	case c.Attach != "":
		parts = append(parts, "attach_to_entity", c.Attach)
	case c.Target != "":
		parts = append(parts, "target_entity", c.Target)
	default:
		parts = append(parts, "set", cmpString(c.Preset, "minecraft:free"))
		if c.Ease > 0 {
			parts = append(parts, "ease", coord(c.Ease), cmpString(c.Curve, "in_out_sine"))
		}
		if c.Pos != nil {
			parts = append(parts, "pos", coord(c.Pos[0]+float64(o[0])), coord(c.Pos[1]+float64(o[1])), coord(c.Pos[2]+float64(o[2])))
		}
		if c.Rot != nil {
			parts = append(parts, "rot", coord(c.Rot[0]), coord(c.Rot[1]))
		}
		if len(c.Facing) > 0 {
			var point [3]float64
			var selector string
			switch {
			case json.Unmarshal(c.Facing, &point) == nil:
				parts = append(parts, "facing", coord(point[0]+float64(o[0])), coord(point[1]+float64(o[1])), coord(point[2]+float64(o[2])))
			case json.Unmarshal(c.Facing, &selector) == nil:
				parts = append(parts, "facing", selector)
			default:
				return "", fmt.Errorf("caméra : facing %s n'est ni un point ni un sélecteur", c.Facing)
			}
		}
	}
	return "/camera {viewer} " + strings.Join(parts, " "), nil
}

// coord writes a number with a decimal point: an integer x or z would aim at the middle of the block (the rule of
// the commands' floating point positions), the script gives exact positions.
func coord(v float64) string {
	s := strconv.FormatFloat(v, 'f', -1, 64)
	if !strings.Contains(s, ".") {
		s += ".0"
	}
	return s
}

func cmpString(v, def string) string {
	if v == "" {
		return def
	}
	return v
}

func floor32(v float32) int32 { return int32(math.Floor(float64(v))) }

// waitViewer waits for a player other than the bot (the one named, if given) to be in game near it.
func (b *botSession) waitViewer(name string, timeout time.Duration) string {
	for deadline := time.Now().Add(timeout); time.Now().Before(deadline); time.Sleep(500 * time.Millisecond) {
		b.mu.Lock()
		for _, e := range b.surv.entities {
			if e != nil && e.typ == "minecraft:player" && e.name != "" && e.name != b.name && (name == "" || e.name == name) {
				b.mu.Unlock()
				return e.name
			}
		}
		b.mu.Unlock()
	}
	return ""
}

// turnTo turns the head toward a point over the given time, a tick at a time.
func (b *botSession) turnTo(point mgl32.Vec3, over time.Duration) {
	ticks := max(int(over/(50*time.Millisecond)), 1)
	b.mu.Lock()
	d := point.Sub(b.pos)
	yaw := float32(math.Atan2(float64(-d.X()), float64(d.Z())) * 180 / math.Pi)
	pitch := float32(-math.Atan2(float64(d.Y()), math.Hypot(float64(d.X()), float64(d.Z()))) * 180 / math.Pi)
	startYaw, startPitch := b.yaw, b.pitch
	b.mu.Unlock()
	turn := wrapDegrees(yaw - startYaw)
	for i := 1; i <= ticks; i++ {
		f := float32(i) / float32(ticks)
		b.mu.Lock()
		b.yaw, b.pitch = startYaw+turn*f, startPitch+(pitch-startPitch)*f
		b.mu.Unlock()
		time.Sleep(50 * time.Millisecond)
	}
}

// wrapDegrees brings an angle into [-180, 180).
func wrapDegrees(a float32) float32 {
	for a >= 180 {
		a -= 360
	}
	for a < -180 {
		a += 360
	}
	return a
}

// walkState is a walk toward (x, z), moved by sendInput at each PlayerAuthInput.
type walkState struct {
	x, z float32
	// Horizontal motion in blocks per tick, and the release of the forward key near the target.
	vx, vz   float32
	stopping bool
	done     chan string
}

// Walking on the ground, as the game moves a player: the forward key adds 0.1 block per tick (speed attribute 0.1)
// in the direction of the yaw, then the motion is slowed by the ground friction (0.6 × 0.91). The pace reaches
// 0.22 block per tick, 4.3 blocks per second; BDS computes the same and corrects a client that moves otherwise.
const (
	walkAcceleration = 0.1
	walkFriction     = 0.546
)

// walkTo walks the bot to (x, z) at the walking pace, the head turning toward the target at most 20° per tick like a
// player steering with the mouse, the key released early enough to stop on the target. It stops in front of a wall,
// a step of more than one block, a hole deeper than four blocks or a chunk not received.
func (b *botSession) walkTo(x, z float32) string {
	w := &walkState{x: x, z: z, done: make(chan string, 1)}
	b.mu.Lock()
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	dist := math.Hypot(float64(x-feet.X()), float64(z-feet.Z()))
	b.walk = w
	b.mu.Unlock()
	select {
	case inc := <-w.done:
		return inc
	case <-time.After(time.Duration(dist/4.0*float64(time.Second)) + 5*time.Second):
		b.mu.Lock()
		b.walk = nil
		b.mu.Unlock()
		return fmt.Sprintf("marche : (%.1f, %.1f) non atteint", x, z)
	}
}

// walkTick moves the walk in progress by one tick; it returns whether the forward key is held and the movement of
// the tick. Called by sendInput with mu held.
func (b *botSession) walkTick() (bool, mgl32.Vec3) {
	w := b.walk
	if w == nil {
		return false, mgl32.Vec3{}
	}
	feet := b.pos.Sub(mgl32.Vec3{0, 1.62, 0})
	dx, dz := w.x-feet.X(), w.z-feet.Z()
	dist := float32(math.Hypot(float64(dx), float64(dz)))
	speed := float32(math.Hypot(float64(w.vx), float64(w.vz)))
	// Distance still covered once the key is released: v × f + v × f² + … = v × f / (1 − f).
	if !w.stopping && dist <= speed*walkFriction/(1-walkFriction)+0.05 {
		w.stopping = true
	}
	moving := !w.stopping
	if moving {
		way := float32(math.Atan2(float64(-dx), float64(dz)) * 180 / math.Pi)
		b.yaw += max(min(wrapDegrees(way-b.yaw), 20), -20)
		b.pitch += max(min(10-b.pitch, 5), -5)
		yaw := float64(b.yaw) * math.Pi / 180
		w.vx += float32(-math.Sin(yaw)) * walkAcceleration
		w.vz += float32(math.Cos(yaw)) * walkAcceleration
	}
	nx, nz := feet.X()+w.vx, feet.Z()+w.vz
	ground, ok := b.groundAt(nx, nz, feet.Y())
	if !ok {
		b.walk = nil
		w.done <- fmt.Sprintf("marche : chemin barré en (%.1f, %.1f, %.1f)", nx, feet.Y(), nz)
		return false, mgl32.Vec3{}
	}
	delta := mgl32.Vec3{w.vx, ground - feet.Y(), w.vz}
	b.pos = mgl32.Vec3{nx, ground + 1.62, nz}
	w.vx, w.vz = w.vx*walkFriction, w.vz*walkFriction
	if w.stopping && math.Hypot(float64(w.vx), float64(w.vz)) < 0.003 {
		b.walk = nil
		w.done <- ""
	}
	return moving, delta
}

// groundAt gives the height of the feet at (x, z) for a player whose feet are at feetY: same level, one block up or
// down to four blocks down, with room for the body. Called with mu held.
func (b *botSession) groundAt(x, z, feetY float32) (float32, bool) {
	bx, bz := floor32(x), floor32(z)
	fy := int32(math.Floor(float64(feetY) + 0.01))
	for y := fy; y >= fy-4; y-- {
		solid, known := b.solidBlock(bx, y, bz)
		if !known {
			return 0, false
		}
		if !solid {
			continue
		}
		body, _ := b.solidBlock(bx, y+1, bz)
		head, _ := b.solidBlock(bx, y+2, bz)
		if body || head {
			return 0, false
		}
		return float32(y + 1), true
	}
	return 0, false
}

// solidBlock: block the player stands on or bumps into; known is false when its chunk has not been received.
func (b *botSession) solidBlock(x, y, z int32) (solid, known bool) {
	id, ok := b.cur().block(x, y, z)
	if !ok || b.palette == nil {
		return false, false
	}
	state := b.palette.blockState(id, b.hashes)
	name, _, _ := strings.Cut(state, "[")
	if name == "minecraft:air" || isLiquid(state) {
		return false, true
	}
	// shortcut: plants and thin blocks without collision listed by hand, the bot has no collision boxes; to replace
	// by the boxes of the palette if a take walks through other ones.
	for _, part := range []string{"grass", "fern", "flower", "poppy", "dandelion", "tulip", "orchid", "allium", "bluet",
		"daisy", "sapling", "bush", "vine", "torch", "snow_layer", "carpet", "rail", "button", "lever", "redstone_wire",
		"sign", "banner", "pressure_plate", "lily", "sugar_cane", "kelp", "seagrass", "leaf_litter", "wildflowers"} {
		if strings.Contains(name, part) && name != "minecraft:grass_block" && name != "minecraft:grass_path" {
			return false, true
		}
	}
	return true, true
}
