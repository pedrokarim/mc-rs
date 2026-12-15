package main

import (
	"fmt"
	"math"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Prises des villageois (`"claims"` d'une comparaison). BDS annonce chaque prise d'un point d'intérêt (lit,
// cloche, poste) par une rafale de dix LevelEvent 2009 de donnée 41 : cinq particules autour du villageois, puis
// cinq autour du bloc pris ; une perte qui fâche le villageois, par cinq particules de donnée 40 autour de lui.
// La rafale devient « prise : villageois (x, z) → bloc (x, z) » ou « colère : villageois (x, z) ». La colonne du
// bloc est celle du bloc posé par un `/setblock` du harnais le plus proche de la moyenne de ses particules (les deux
// moitiés d'un lit comptent pour son pied) : BDS centre les particules d'un lit près de la jonction de ses moitiés,
// jusqu'à z + 1,04 pour un lit tourné vers l'est, hors de ses colonnes. Celle du villageois est la colonne du villageois le plus proche
// de ses particules, d'après les AddActor et MoveActor reçus : les particules sont tirées au hasard jusqu'à un
// demi-bloc autour de lui, et leur moyenne sortait parfois de la cage d'un bloc où il se tient. La
// liste est triée : l'ordre et l'heure des prises dépendent des passages tirés au hasard des villageois, la
// comparaison porte sur qui prend quoi, et combien de fois.

const (
	levelEventParticles = 2009
	villagerAngry       = 40
	villagerHappy       = 41
	// Écart maximal entre deux particules d'une même rafale.
	burstGapMs = 60
)

// poiBlock : bloc posé par le harnais, en colonnes (pied et tête pour un lit) et sous son nom de colonne.
type poiBlock struct {
	label string
	cells [][2]int
}

// harnessBlocks relève les `/setblock x y z <bloc> [état]` du harnais, à coordonnées absolues.
func harnessBlocks(h harness) []poiBlock {
	var out []poiBlock
	for _, s := range h.Steps {
		f := strings.Fields(s.Command)
		if len(f) < 5 || f[0] != "/setblock" {
			continue
		}
		var x, z int
		if _, err := fmt.Sscanf(f[1]+" "+f[3], "%d %d", &x, &z); err != nil {
			continue
		}
		b := poiBlock{label: fmt.Sprintf("(%d, %d)", x, z), cells: [][2]int{{x, z}}}
		if strings.TrimPrefix(f[4], "minecraft:") == "bed" {
			// Tête du lit dans la direction de son état `direction` (0 sud, 1 ouest, 2 nord, 3 est), 0 par défaut.
			dir := 0
			if i := strings.Index(s.Command, `"direction"=`); i >= 0 {
				fmt.Sscanf(s.Command[i+len(`"direction"=`):], "%d", &dir)
			}
			d := [4][2]int{{0, 1}, {-1, 0}, {0, -1}, {1, 0}}[dir&3]
			b.cells = append(b.cells, [2]int{x + d[0], z + d[1]})
		}
		out = append(out, b)
	}
	return out
}

func claimObservation(h harness, pks []decodedPacket, from, to uint64) []any {
	blocks := harnessBlocks(h)
	type burst struct {
		ms     uint64
		data   int32
		points [][3]float32
		// Villageois connus au début de la rafale.
		villagers [][3]float32
	}
	var bursts []*burst
	type villager struct {
		unique int64
		pos    [3]float32
	}
	villagers := map[uint64]*villager{}
	for _, p := range pks {
		if p.ms > to {
			break
		}
		switch pk := p.raw.(type) {
		case *packet.AddActor:
			if strings.Contains(pk.EntityType, "villager") {
				villagers[pk.EntityRuntimeID] = &villager{unique: pk.EntityUniqueID, pos: pk.Position}
			}
		case *packet.MoveActorAbsolute:
			if v := villagers[pk.EntityRuntimeID]; v != nil {
				v.pos = pk.Position
			}
		case *packet.MoveActorDelta:
			if v := villagers[pk.EntityRuntimeID]; v != nil {
				for i, c := range []protocol.Optional[float32]{pk.PositionX, pk.PositionY, pk.PositionZ} {
					if f, ok := c.Value(); ok {
						v.pos[i] = f
					}
				}
			}
		case *packet.RemoveActor:
			for id, v := range villagers {
				if v.unique == pk.EntityUniqueID {
					delete(villagers, id)
				}
			}
		}
		if p.ms < from {
			continue
		}
		ev, ok := p.raw.(*packet.LevelEvent)
		if !ok || ev.EventType != levelEventParticles || (ev.EventData != villagerAngry && ev.EventData != villagerHappy) {
			continue
		}
		pos := [3]float32{ev.Position[0], ev.Position[1], ev.Position[2]}
		if n := len(bursts); n > 0 {
			last := bursts[n-1]
			if last.data == ev.EventData && p.ms-last.ms < burstGapMs && len(last.points) < 10 {
				last.points = append(last.points, pos)
				last.ms = p.ms
				continue
			}
		}
		known := make([][3]float32, 0, len(villagers))
		for _, v := range villagers {
			known = append(known, v.pos)
		}
		bursts = append(bursts, &burst{ms: p.ms, data: ev.EventData, points: [][3]float32{pos}, villagers: known})
	}
	mean := func(points [][3]float32) (float64, float64) {
		var x, z float64
		for _, p := range points {
			x += float64(p[0])
			z += float64(p[2])
		}
		n := float64(len(points))
		return x / n, z / n
	}
	columnOf := func(x, z float64) string {
		return fmt.Sprintf("(%d, %d)", int(math.Floor(x)), int(math.Floor(z)))
	}
	// Bloc posé le plus proche des particules (distance au centre de sa colonne la plus proche), à moins de deux
	// blocs : un bloc du harnais, à défaut un bloc posé par un harnais précédent de la suite (lit posé avant un
	// redémarrage, pris après), à défaut la colonne de leur moyenne.
	blockColumn := func(points [][3]float32) string {
		x, z := mean(points)
		for _, set := range [][]poiBlock{blocks, h.earlierBlocks} {
			best, label := 4.0, ""
			for _, b := range set {
				for _, c := range b.cells {
					dx, dz := float64(c[0])+0.5-x, float64(c[1])+0.5-z
					if d := dx*dx + dz*dz; d < best {
						best, label = d, b.label
					}
				}
			}
			if label != "" {
				return label
			}
		}
		return columnOf(x, z)
	}
	// Colonne du villageois le plus proche des particules, à moins de deux blocs ; à défaut, celle de leur moyenne.
	villagerColumn := func(b *burst, points [][3]float32) string {
		x, z := mean(points)
		best, bx, bz := 4.0, x, z
		for _, v := range b.villagers {
			dx, dz := float64(v[0])-x, float64(v[2])-z
			if d := dx*dx + dz*dz; d < best {
				best, bx, bz = d, float64(v[0]), float64(v[2])
			}
		}
		return columnOf(bx, bz)
	}
	var lines []string
	for _, b := range bursts {
		head := b.points[:min(5, len(b.points))]
		switch {
		case b.data == villagerAngry:
			lines = append(lines, "colère : villageois "+villagerColumn(b, head))
		case len(b.points) > 5:
			lines = append(lines, "prise : villageois "+villagerColumn(b, head)+" → bloc "+blockColumn(b.points[5:]))
		default:
			lines = append(lines, "prise : villageois "+villagerColumn(b, head)+" → bloc inconnu")
		}
	}
	sort.Strings(lines)
	out := make([]any, len(lines))
	for i, l := range lines {
		out[i] = l
	}
	return out
}
