package main

import (
	"fmt"
	"math"
	"slices"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Rassemblement des villageois autour de la cloche (`"mingle"` d'une comparaison). Relevé sur BDS 1.26.70.3 : un
// villageois du village marche vers la cloche et s'arrête à 6,7 à 6,8 blocs de son centre, puis un villageois qui
// attend marche vers un autre et s'arrête à 1,7 à 1,9 bloc de lui. Les passages et les promenades sont tirés au
// hasard, et avant d'entrer au village les villageois errent : l'observation donne donc un résumé des
// arrêts. Un arrêt est la fin d'une marche d'au moins un demi-bloc, quand le villageois ne bouge plus pendant 1 s.
// Il compte pour une paire si un autre villageois est à moins de 2,2 blocs, sinon pour un arrêt seul. Résumé :
// au moins deux arrêts seuls à 6,5 à 7 blocs de la cloche, écart médian dans les paires, et distance médiane à la
// cloche du plus éloigné des deux villageois de chaque paire (celui qui attendait, à 6,7 à 6,8 blocs chez BDS).

const (
	mingleStillMs   = 1000
	mingleMinWalk   = 0.5
	minglePairReach = 2.2
	// Arrêt seul compté comme arrivée à la cloche.
	mingleBellMin = 6.5
	mingleBellMax = 7.0
)

// mingleSample : position d'un villageois reçue à l'instant ms.
type mingleSample struct {
	ms  uint64
	id  uint64
	pos [3]float32
}

// harnessBell : colonne de la première cloche posée par un `/setblock` du harnais.
func harnessBell(h harness) ([2]int, bool) {
	for _, s := range h.Steps {
		f := strings.Fields(s.Command)
		if len(f) < 5 || f[0] != "/setblock" || strings.TrimPrefix(f[4], "minecraft:") != "bell" {
			continue
		}
		var x, z int
		if _, err := fmt.Sscanf(f[1]+" "+f[3], "%d %d", &x, &z); err == nil {
			return [2]int{x, z}, true
		}
	}
	return [2]int{}, false
}

func mingleObservation(h harness, pks []decodedPacket, from, to uint64) []any {
	bell, ok := harnessBell(h)
	if !ok {
		return []any{"pas de cloche posée par le harnais"}
	}
	var samples []mingleSample
	villagers := map[uint64][3]float32{}
	for _, p := range pks {
		if p.ms > to {
			break
		}
		switch pk := p.raw.(type) {
		case *packet.AddActor:
			if strings.Contains(pk.EntityType, "villager") {
				villagers[pk.EntityRuntimeID] = pk.Position
			} else {
				continue
			}
		case *packet.MoveActorAbsolute:
			if _, known := villagers[pk.EntityRuntimeID]; !known {
				continue
			}
			villagers[pk.EntityRuntimeID] = pk.Position
		case *packet.MoveActorDelta:
			v, known := villagers[pk.EntityRuntimeID]
			if !known {
				continue
			}
			for i, c := range []protocol.Optional[float32]{pk.PositionX, pk.PositionY, pk.PositionZ} {
				if f, set := c.Value(); set {
					v[i] = f
				}
			}
			villagers[pk.EntityRuntimeID] = v
		default:
			continue
		}
		if p.ms >= from {
			var rid uint64
			switch pk := p.raw.(type) {
			case *packet.AddActor:
				rid = pk.EntityRuntimeID
			case *packet.MoveActorAbsolute:
				rid = pk.EntityRuntimeID
			case *packet.MoveActorDelta:
				rid = pk.EntityRuntimeID
			}
			samples = append(samples, mingleSample{ms: p.ms, id: rid, pos: villagers[rid]})
		}
	}
	return mingleSummary(bell, samples, to)
}

// mingleSummary résume les arrêts des villageois (voir plus haut).
func mingleSummary(bell [2]int, samples []mingleSample, end uint64) []any {
	centre := [2]float64{float64(bell[0]) + 0.5, float64(bell[1]) + 0.5}
	toBell := func(p [3]float32) float64 {
		return math.Hypot(float64(p[0])-centre[0], float64(p[2])-centre[1])
	}
	gap := func(a, b [3]float32) float64 {
		return math.Hypot(float64(a[0]-b[0]), float64(a[2]-b[2]))
	}
	type walker struct {
		pos, start [3]float32
		moving     bool
		lastMove   uint64
	}
	state := map[uint64]*walker{}
	var pairs, pairBell []float64
	arrivals := 0
	stop := func(id uint64, w *walker) {
		w.moving = false
		if gap(w.start, w.pos) < mingleMinWalk {
			return
		}
		best := math.Inf(1)
		var partner [3]float32
		for other, o := range state {
			if other != id {
				if d := gap(w.pos, o.pos); d < best {
					best, partner = d, o.pos
				}
			}
		}
		if best <= minglePairReach {
			pairs = append(pairs, best)
			pairBell = append(pairBell, math.Max(toBell(w.pos), toBell(partner)))
			return
		}
		if d := toBell(w.pos); d >= mingleBellMin && d <= mingleBellMax {
			arrivals++
		}
	}
	settle := func(now uint64) {
		ids := make([]uint64, 0, len(state))
		for id := range state {
			ids = append(ids, id)
		}
		slices.Sort(ids)
		for _, id := range ids {
			if w := state[id]; w.moving && now-w.lastMove > mingleStillMs {
				stop(id, w)
			}
		}
	}
	for _, s := range samples {
		settle(s.ms)
		w := state[s.id]
		if w == nil {
			state[s.id] = &walker{pos: s.pos, start: s.pos, lastMove: s.ms}
			continue
		}
		if gap(w.pos, s.pos) > 0.001 {
			if !w.moving {
				w.moving, w.start = true, w.pos
			}
			w.lastMove = s.ms
		}
		w.pos = s.pos
	}
	settle(end + mingleStillMs + 1)
	median := func(v []float64) any {
		if len(v) == 0 {
			return "aucun"
		}
		sort.Float64s(v)
		m := v[len(v)/2]
		if len(v)%2 == 0 {
			m = (v[len(v)/2-1] + v[len(v)/2]) / 2
		}
		return math.Round(m*100) / 100
	}
	return []any{map[string]any{
		"au moins deux arrêts seuls à 6,5 à 7 blocs de la cloche": arrivals >= 2,
		"écart médian dans les paires":                            median(pairs),
		"paires, distance médiane à la cloche du plus éloigné":    median(pairBell),
	}}
}
