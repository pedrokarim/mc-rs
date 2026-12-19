package main

import (
	"fmt"
	"math"
	"sort"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Terrain the bot holds, as the real client would: a column counts once its LevelChunk has come and every
// sub-chunk the bot asked for has been answered with a success. A column forgotten by the client but still thought
// sent by the server is never sent again and stays a hole (Karim's flight of 19/12).
//
// What the client forgets is measured on BDS, which works with it: BDS sends every column of the square of
// half-side R chunks around the center of NetworkChunkPublisherUpdate (R = radius / 16), corners outside the circle
// included, and sends a column again as soon as it has left that square (flights of the chunks-vol suite, 19/12).
// The client thus keeps at least that square, and the bot forgets a column once it is outside it. The client needs
// every column of the circle of R - 1 chunks; the last ring is not judged, its columns may still be on the way.
// terrainColumn : what the bot holds of one column.
type terrainColumn struct {
	announced bool
	// Sub-chunks asked for and not answered yet, by height (sub-chunk index).
	pending map[int]bool
	// Sub-chunks answered with a failure, and the result.
	failed map[int]byte
	// The column left the circle at least once since it was announced.
	forgotten bool
}

// terrainState : the terrain of one dimension, with the last circle announced by the server.
type terrainState struct {
	columns   map[[2]int32]*terrainColumn
	published bool
	// Chunk of the center and radius in chunks of the last NetworkChunkPublisherUpdate.
	center [2]int32
	radius int32
}

func (t *terrainState) column(cx, cz int32) *terrainColumn {
	if t.columns == nil {
		t.columns = map[[2]int32]*terrainColumn{}
	}
	c := t.columns[[2]int32{cx, cz}]
	if c == nil {
		c = &terrainColumn{pending: map[int]bool{}, failed: map[int]byte{}}
		t.columns[[2]int32{cx, cz}] = c
	}
	return c
}

// announce : LevelChunk of the column; in request mode (count 0) the bot then asks for heights lo to hi - 1.
func (t *terrainState) announce(cx, cz int32, requested bool, lo, hi int) {
	c := t.column(cx, cz)
	c.announced, c.forgotten = true, false
	c.pending, c.failed = map[int]bool{}, map[int]byte{}
	if requested {
		for y := lo; y < hi; y++ {
			c.pending[y] = true
		}
	}
}

// answer : one entry of SubChunk.
func (t *terrainState) answer(cx, cy, cz int32, result byte) {
	c := t.column(cx, cz)
	delete(c.pending, int(cy))
	if result == 1 || result == 6 {
		delete(c.failed, int(cy))
		return
	}
	c.failed[int(cy)] = result
}

// publish : NetworkChunkPublisherUpdate. Columns outside the square of the new circle are forgotten.
func (t *terrainState) publish(x, z int32, radius int32) {
	t.published, t.center, t.radius = true, [2]int32{x >> 4, z >> 4}, radius>>4
	for pos, c := range t.columns {
		dx, dz := pos[0]-t.center[0], pos[1]-t.center[1]
		if max(abs32(dx), abs32(dz)) > t.radius {
			c.announced, c.forgotten = false, true
			c.pending, c.failed = map[int]bool{}, map[int]byte{}
		}
	}
}

func abs32(v int32) int32 {
	if v < 0 {
		return -v
	}
	return v
}

// holes : columns the client needs and lacks. A failure answered for a column that left the view since (the bot
// asked before a teleport) is no hole: BDS answers so too.
func (t *terrainState) holes() []string {
	if !t.published {
		return []string{"aucune NetworkChunkPublisherUpdate reçue"}
	}
	var out []string
	r := t.radius - 1
	for cx := t.center[0] - r; cx <= t.center[0]+r; cx++ {
		for cz := t.center[1] - r; cz <= t.center[1]+r; cz++ {
			pos := [2]int32{cx, cz}
			if dx, dz := cx-t.center[0], cz-t.center[1]; dx*dx+dz*dz > r*r {
				continue
			}
			c := t.columns[pos]
			switch {
			case c == nil:
				out = append(out, fmt.Sprintf("colonne (%d, %d) jamais reçue", cx, cz))
			case !c.announced && c.forgotten:
				out = append(out, fmt.Sprintf("colonne (%d, %d) oubliée hors du carré, jamais renvoyée", cx, cz))
			case !c.announced:
				out = append(out, fmt.Sprintf("colonne (%d, %d) jamais reçue", cx, cz))
			case len(c.pending) > 0:
				out = append(out, fmt.Sprintf("colonne (%d, %d) : %d sous-chunks sans réponse", cx, cz, len(c.pending)))
			case len(c.failed) > 0:
				out = append(out, fmt.Sprintf("colonne (%d, %d) : %d sous-chunks refusés", cx, cz, len(c.failed)))
			}
		}
	}
	sort.Strings(out)
	return out
}

// trackTerrain follows the circle the server announces.
func (b *botSession) trackTerrain(pk packet.Packet) {
	if p, ok := pk.(*packet.NetworkChunkPublisherUpdate); ok {
		w := b.cur()
		w.mu.Lock()
		w.terrain.publish(p.Position[0], p.Position[2], int32(p.Radius))
		w.mu.Unlock()
	}
}

// terrainObservation : the holes of the dimension the bot is in, at the end of the harness.
func terrainObservation(b *botSession) []any {
	w := b.cur()
	w.mu.Lock()
	lines := w.terrain.holes()
	w.mu.Unlock()
	out := make([]any, len(lines))
	for i, l := range lines {
		out[i] = l
	}
	return out
}

// terrainDiffs : a hole fails the harness on either server, BDS included (a hole there means the client model of
// this file is wrong).
func terrainDiffs(ref, mine []any) []string {
	var out []string
	for _, l := range ref {
		out = append(out, fmt.Sprintf("BDS : %v", l))
	}
	for _, l := range mine {
		out = append(out, fmt.Sprintf("mc-rs : %v", l))
	}
	return out
}

// flyStep : the bot flies through points (x, z) at its current height, in a straight line from one to the next,
// at Speed blocks per second, as the client in spectator mode: forward key, and sprint above the flying speed
// (flyPerTick). The harness puts the bot in spectator mode and sets `stay`.
type flyStep struct {
	Path  [][2]float32 `json:"path"`
	Speed float32      `json:"speed"`
}

// flyState : the flight under way, moved a tick at a time by sendInput.
type flyState struct {
	path    [][2]float32
	perTick float32
	inputs  int
	done    chan struct{}
}

func (b *botSession) fly(s flyStep) string {
	if s.Speed <= 0 || len(s.Path) == 0 {
		return "vol sans chemin ou sans vitesse"
	}
	f := &flyState{path: s.Path, perTick: s.Speed / 20, done: make(chan struct{})}
	b.mu.Lock()
	b.flying = f
	length, from := 0.0, mgl32.Vec2{b.pos[0], b.pos[2]}
	b.mu.Unlock()
	for _, p := range s.Path {
		length += float64(mgl32.Vec2{p[0], p[1]}.Sub(from).Len())
		from = mgl32.Vec2{p[0], p[1]}
	}
	select {
	case <-f.done:
		return ""
	case <-time.After(time.Duration(length/float64(s.Speed)*float64(time.Second)) + 10*time.Second):
		b.mu.Lock()
		b.flying = nil
		b.mu.Unlock()
		return "vol interrompu : le bot n'a pas atteint la fin du chemin"
	}
}

// flyInput moves the bot one tick along its flight, under mu.
func (b *botSession) flyInput(pk *packet.PlayerAuthInput, flags *protocol.InputFlags) {
	f := b.flying
	if f == nil {
		return
	}
	target := mgl32.Vec3{f.path[0][0], b.pos[1], f.path[0][1]}
	delta := target.Sub(b.pos)
	if delta.Len() <= f.perTick {
		f.path = f.path[1:]
	} else {
		delta = delta.Normalize().Mul(f.perTick)
	}
	if delta[0] != 0 || delta[2] != 0 {
		b.yaw = float32(math.Atan2(-float64(delta[0]), float64(delta[2])) * 180 / math.Pi)
		pk.Yaw, pk.HeadYaw, pk.InteractYaw = b.yaw, b.yaw, b.yaw
	}
	b.pos = b.pos.Add(delta)
	pk.Position, pk.Delta = b.pos, delta
	pk.MoveVector, pk.RawMoveVector, pk.AnalogueMoveVector = mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}, mgl32.Vec2{0, 1}
	flags.Set(packet.InputFlagUp)
	if f.perTick > flyPerTick*1.01 {
		flags.Set(packet.InputFlagSprintDown)
		flags.Set(packet.InputFlagSprinting)
		if f.inputs == 0 {
			flags.Set(packet.InputFlagStartSprinting)
		}
	}
	f.inputs++
	if len(f.path) == 0 {
		b.flying = nil
		close(f.done)
	}
}

// waitChunks attend que les chunks dans le rayon donné autour du joueur aient tous leurs sous-chunks.
func (b *botSession) waitChunks(radius int32, timeout time.Duration) bool {
	deadline := time.Now().Add(timeout)
	for time.Now().Before(deadline) {
		b.mu.Lock()
		cx, cz := int32(math.Floor(float64(b.pos[0])))>>4, int32(math.Floor(float64(b.pos[2])))>>4
		b.mu.Unlock()
		ok := true
		for x := cx - radius; x <= cx+radius && ok; x++ {
			for z := cz - radius; z <= cz+radius && ok; z++ {
				ok = b.cur().hasColumn(x, z)
			}
		}
		if ok {
			return true
		}
		time.Sleep(100 * time.Millisecond)
	}
	return false
}
