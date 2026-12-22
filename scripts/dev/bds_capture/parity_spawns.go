package main

// Natural spawning, compared as sets of draws (`"spawns"` in a step and in a comparison, suites `apparition-*`).
//
// The step watches the mobs that appear for a number of seconds. With Cull, the console kills them every second, so
// that the population caps stay open and each group is one draw of the spawner. The members of a group are not
// independent draws: the unit of every test is the group.
//
// Two groups of AddActor are set aside: the small cubes that a killed slime, magma cube or sulfur cube leaves, and the
// mob that replaces another one at the same place (stray turned into a skeleton), counted as a mark of its group.
//
// The comparison tests the rate of the groups, the share of each species, then size, young, distance, height and
// ground within a species. A difference is reported below the probability Alpha of the harness, chosen for the number
// of tests of all the suites. Light is not compared: neither server sends it to the client.

import (
	"fmt"
	"log"
	"math"
	"slices"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

const (
	// Members of one group: same place, same tick (the packets of a tick can straddle two milliseconds readings).
	// The height counts: BDS and mc-rs often fill the surface and a cave of a same column in the same tick.
	spawnGroupRadius = 1.5
	// swimSpread: greatest height between two swimmers of a herd.
	swimSpread = 4.0
	// Values of a measure (size, distance...) under which its means are not compared.
	spawnMinValues = 10
	spawnGroupMs   = 150
	// Small cubes appear up to four blocks from the body, when it is removed, one second after the death.
	splitRadius = 5.0
	splitMs     = 3000
	// Replacement of a mob by another one at the same place.
	convertMs = 200
	// Farther than any distance_filter (48): mobs of a chunk that comes into view.
	spawnMaxDistance = 50.0
	// Bit of the BABY flag in the first metadata flags (key 0).
	babyFlag = 11
)

// spawnStep: Seconds of watch, with a kill of every mob each second when Cull is set.
type spawnStep struct {
	Seconds int  `json:"seconds"`
	Cull    bool `json:"cull"`
	// SinceLogin keeps what has appeared since the connection, for the first seconds of a game.
	SinceLogin bool `json:"since_login,omitempty"`
}

// spawnSpec: threshold of each test and number of groups under which a server is said not measured.
type spawnSpec struct {
	Alpha     float64 `json:"alpha"`
	MinGroups int     `json:"min_groups"`
}

type spawnedMob struct {
	ms       uint64
	id       uint64
	typ      string
	pos      mgl32.Vec3
	baby     bool
	distance float64
	ground   string
	// into: species that replaced this mob.
	into string
}

type goneMob struct {
	ms   uint64
	typ  string
	pos  mgl32.Vec3
	born int // index in born, -1 for a mob seen before the watch
	dead bool
}

// spawnWatch follows the mobs from the packets, under its own lock.
type spawnWatch struct {
	mu      sync.Mutex
	alive   map[uint64]goneMob
	unique  map[int64]uint64
	born    []spawnedMob
	gone    []goneMob
	seconds float64
}

func isCube(typ string) bool {
	return typ == "minecraft:slime" || typ == "minecraft:magma_cube" || typ == "minecraft:sulfur_cube"
}

// notAMob: actors sent by AddActor that the spawner does not create.
func notAMob(typ string) bool {
	return slices.Contains([]string{"minecraft:player", "minecraft:xp_orb", "minecraft:arrow", "minecraft:item",
		"minecraft:lightning_bolt", "minecraft:falling_block", "minecraft:fireball", "minecraft:small_fireball",
		"minecraft:egg", "minecraft:splash_potion"}, typ)
}

// trackSpawns follows the watch; called by handle for every packet.
func (b *botSession) trackSpawns(pk packet.Packet) {
	switch p := pk.(type) {
	case *packet.AddActor:
		if notAMob(p.EntityType) {
			return
		}
		b.mu.Lock()
		eyes := b.pos
		pal := b.palette
		b.mu.Unlock()
		flags, _ := p.EntityMetadata[0].(int64)
		m := spawnedMob{ms: b.ms(), id: p.EntityRuntimeID, typ: p.EntityType, pos: p.Position, baby: flags&(1<<babyFlag) != 0,
			distance: float64(p.Position.Sub(eyes.Sub(mgl32.Vec3{0, 1.62, 0})).Len()), ground: "inconnu"}
		floor := func(v float32) int32 { return int32(math.Floor(float64(v))) }
		if id, ok := b.cur().block(floor(m.pos.X()), floor(m.pos.Y()-0.01), floor(m.pos.Z())); ok && pal != nil {
			m.ground, _, _ = strings.Cut(pal.blockState(id, b.hashes), "[")
		}
		b.spawns.add(m, p.EntityUniqueID)
	case *packet.ActorEvent:
		if p.EventType == packet.ActorEventDeath {
			b.spawns.died(p.EntityRuntimeID, b.ms())
		}
	case *packet.MoveActorAbsolute:
		b.spawns.moved(p.EntityRuntimeID, p.Position)
	case *packet.RemoveActor:
		b.spawns.removed(p.EntityUniqueID, b.ms())
	}
}

func (w *spawnWatch) add(m spawnedMob, unique int64) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.alive == nil {
		w.alive, w.unique = map[uint64]goneMob{}, map[int64]uint64{}
	}
	entry := goneMob{typ: m.typ, pos: m.pos, born: -1}
	kept := m.distance <= spawnMaxDistance
	for i := len(w.gone) - 1; i >= 0 && kept; i-- {
		g := w.gone[i]
		if m.ms-g.ms > splitMs {
			break
		}
		if isCube(m.typ) && g.typ == m.typ && g.dead && horizontal(g.pos, m.pos) <= splitRadius {
			kept = false
		}
		if g.typ != m.typ && !g.dead && m.ms-g.ms <= convertMs && horizontal(g.pos, m.pos) <= spawnGroupRadius {
			kept = false
			if g.born >= 0 && g.born < len(w.born) {
				w.born[g.born].into = m.typ
			}
		}
	}
	if kept {
		entry.born = len(w.born)
		w.born = append(w.born, m)
	}
	w.alive[m.id] = entry
	w.unique[unique] = m.id
}

func (w *spawnWatch) moved(id uint64, pos mgl32.Vec3) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if g, ok := w.alive[id]; ok {
		g.pos = pos
		w.alive[id] = g
	}
}

func (w *spawnWatch) died(id, ms uint64) {
	w.mu.Lock()
	defer w.mu.Unlock()
	if g, ok := w.alive[id]; ok {
		g.dead, g.ms = true, ms
		w.alive[id] = g
		w.gone = append(w.gone, g)
	}
}

func (w *spawnWatch) removed(unique int64, ms uint64) {
	w.mu.Lock()
	defer w.mu.Unlock()
	id, ok := w.unique[unique]
	if !ok {
		return
	}
	g := w.alive[id]
	g.ms = ms
	w.gone = append(w.gone, g)
	delete(w.alive, id)
	delete(w.unique, unique)
}

// restart forgets what the watch has seen; the mobs already there are not draws.
func (w *spawnWatch) restart() {
	w.mu.Lock()
	defer w.mu.Unlock()
	w.born, w.gone, w.seconds = nil, nil, 0
	for id, g := range w.alive {
		g.born = -1
		w.alive[id] = g
	}
}

func (b *botSession) watchSpawns(server *serverProc, st spawnStep) string {
	const kill = "kill @e[type=!player]"
	start := time.Now()
	from := b.start
	if !st.SinceLogin {
		b.spawns.restart()
		from = start
	}
	for i := range st.Seconds {
		if st.Cull && server.console(kill, 3*time.Second) == "" {
			return fmt.Sprintf("console %q : aucune sortie en 3 s", kill)
		}
		time.Sleep(time.Until(start.Add(time.Duration(i+1) * time.Second)))
	}
	b.spawns.mu.Lock()
	b.spawns.seconds = time.Since(from).Seconds()
	b.spawns.mu.Unlock()
	return ""
}

// speciesName: a zombie villager is a zombie of the same rule (`permute_type`), drawn member by member.
func speciesName(typ string) string {
	if typ == "minecraft:zombie_villager_v2" || typ == "minecraft:zombie_villager" {
		typ = "minecraft:zombie"
	}
	return strings.TrimPrefix(typ, "minecraft:")
}

// swims: species whose members each draw their own height in the water of one column.
func swims(typ string) bool {
	return slices.Contains([]string{"minecraft:cod", "minecraft:salmon", "minecraft:tropicalfish", "minecraft:pufferfish",
		"minecraft:dolphin", "minecraft:squid", "minecraft:glow_squid", "minecraft:nautilus"}, typ)
}

// sameHerd: two mobs of one moment that appeared at the same point. Swimmers are up to three blocks apart in height: two
// herds of a species in one column and one moment, closer than swimSpread, count as one.
func sameHerd(a, b spawnedMob) bool {
	if swims(a.typ) && a.typ == b.typ {
		return horizontal(a.pos, b.pos) <= spawnGroupRadius && math.Abs(float64(a.pos.Y()-b.pos.Y())) <= swimSpread
	}
	return a.pos.Sub(b.pos).Len() <= spawnGroupRadius
}

// observation: the seconds watched, then one entry per group. Plain JSON values, kept as they are with the BDS records.
func (w *spawnWatch) observation() []any {
	w.mu.Lock()
	defer w.mu.Unlock()
	out := []any{map[string]any{"seconds": w.seconds}}
	taken := make([]bool, len(w.born))
	for i, first := range w.born {
		if taken[i] {
			continue
		}
		species, into := map[string]bool{}, map[string]bool{}
		size, babies := 0, 0
		for j := i; j < len(w.born) && w.born[j].ms-first.ms <= spawnGroupMs; j++ {
			m := w.born[j]
			if taken[j] || !sameHerd(first, m) {
				continue
			}
			taken[j] = true
			species[speciesName(m.typ)] = true
			size++
			if m.baby {
				babies++
			}
			if m.into != "" {
				into[speciesName(m.into)] = true
			}
		}
		out = append(out, map[string]any{"species": joined(species), "size": float64(size),
			"babies": float64(babies) / float64(size), "distance": first.distance, "y": float64(first.pos.Y()),
			"ground": first.ground, "into": joined(into), "offset": blockOffset(first.pos)})
	}
	return out
}

// blockOffset: place of the mob within its block, to the hundredth (`0.49 0.49`).
func blockOffset(pos mgl32.Vec3) string {
	frac := func(v float32) float64 { return float64(v) - math.Floor(float64(v)) }
	return fmt.Sprintf("%.2f %.2f", frac(pos.X()), frac(pos.Z()))
}

func joined(set map[string]bool) string {
	names := make([]string, 0, len(set))
	for name := range set {
		names = append(names, name)
	}
	sort.Strings(names)
	return strings.Join(names, "+")
}

// spawnDraws: the seconds watched and one draw per group, in the form of the loot comparison.
func spawnDraws(observation []any) (float64, []lootDraw) {
	seconds := 0.0
	var draws []lootDraw
	for _, item := range observation {
		m, ok := item.(map[string]any)
		if !ok {
			continue
		}
		if s, ok := m["seconds"].(float64); ok {
			seconds = s
			continue
		}
		species, _ := m["species"].(string)
		d := lootDraw{marks: map[string]bool{"espèce " + species: true}, measures: map[string][]float64{}}
		ground, _ := m["ground"].(string)
		d.marks[fmt.Sprintf("%s sur %s", species, ground)] = true
		if offset, _ := m["offset"].(string); offset != "" {
			d.marks["place dans le bloc "+offset] = true
		}
		if into, _ := m["into"].(string); into != "" {
			d.marks[fmt.Sprintf("%s changé en %s", species, into)] = true
		}
		for key, label := range map[string]string{"size": "taille du groupe", "babies": "part de petits", "distance": "distance", "y": "hauteur"} {
			if v, ok := m[key].(float64); ok {
				d.measures[label+" "+species] = []float64{v}
			}
		}
		draws = append(draws, d)
	}
	return seconds, draws
}

// diffSpawns: differences between the draws of the two servers, improbable under a same rule.
func diffSpawns(spec spawnSpec, ref, mine []any) []string {
	t1, a := spawnDraws(ref)
	t2, b := spawnDraws(mine)
	logSpawnShares(t1, a, t2, b)
	if len(a) < spec.MinGroups || len(b) < spec.MinGroups {
		return []string{fmt.Sprintf("trop peu de groupes pour conclure : BDS %d, mc-rs %d, il en faut %d", len(a), len(b), spec.MinGroups)}
	}
	var out []string
	if t1 > 0 && t2 > 0 {
		if p := binomialTwoSided(len(a), len(a)+len(b), t1/(t1+t2)); p < spec.Alpha {
			out = append(out, fmt.Sprintf("débit : BDS %.2f groupes/s, mc-rs %.2f (p = %.1e)", float64(len(a))/t1, float64(len(b))/t2, p))
		}
	}
	return append(out, diffDraws(a, b, spec.Alpha, spawnMinValues, studentQuantile(spec.Alpha))...)
}

// studentQuantile: two-sided threshold of Student's law for a number of degrees of freedom, from the normal quantile
// (Cornish-Fisher expansion, within 3% from ten degrees of freedom at alpha = 2e-5).
func studentQuantile(alpha float64) func(df float64) float64 {
	z := math.Sqrt2 * math.Erfinv(1-alpha)
	z3, z5, z7 := math.Pow(z, 3), math.Pow(z, 5), math.Pow(z, 7)
	return func(df float64) float64 {
		return z + (z3+z)/(4*df) + (5*z5+16*z3+3*z)/(96*df*df) + (3*z7+19*z5+17*z3-15*z)/(384*df*df*df)
	}
}

// logSpawnShares writes the share of each species with its 95% interval: what the harness can and cannot tell.
func logSpawnShares(t1 float64, a []lootDraw, t2 float64, b []lootDraw) {
	counts := map[string][2]int{}
	for side, draws := range [][]lootDraw{a, b} {
		for _, d := range draws {
			for mark := range d.marks {
				if name, ok := strings.CutPrefix(mark, "espèce "); ok {
					c := counts[name]
					c[side]++
					counts[name] = c
				}
			}
		}
	}
	names := make([]string, 0, len(counts))
	for name := range counts {
		names = append(names, name)
	}
	sort.Slice(names, func(i, j int) bool {
		if counts[names[i]][0] != counts[names[j]][0] {
			return counts[names[i]][0] > counts[names[j]][0]
		}
		return names[i] < names[j]
	})
	log.Printf("[apparition] BDS %d groupes en %.0f s, mc-rs %d en %.0f s", len(a), t1, len(b), t2)
	for _, name := range names {
		c := counts[name]
		lo1, hi1 := wilson(c[0], len(a))
		lo2, hi2 := wilson(c[1], len(b))
		log.Printf("[apparition]   %s : BDS %d (%.1f à %.1f %%), mc-rs %d (%.1f à %.1f %%)", name, c[0], 100*lo1, 100*hi1, c[1], 100*lo2, 100*hi2)
	}
}

// wilson: 95% interval of a share of k out of n.
func wilson(k, n int) (float64, float64) {
	if n == 0 {
		return 0, 1
	}
	const z = 1.96
	p, m := float64(k)/float64(n), float64(n)
	center := (p + z*z/(2*m)) / (1 + z*z/m)
	half := z / (1 + z*z/m) * math.Sqrt(p*(1-p)/m+z*z/(4*m*m))
	return math.Max(0, center-half), math.Min(1, center+half)
}
