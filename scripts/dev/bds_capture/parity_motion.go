package main

import (
	"fmt"
	"log"
	"math"
	"sort"

	"github.com/go-gl/mathgl/mgl32"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// motionSpec : statistique tirée des trajectoires des entités d'un type pendant la fenêtre, pour les mobs qui
// tirent leurs gestes au hasard (vols du perroquet, errance du vex) : les paquets ne se comparent pas un à un,
// leur moyenne si. La valeur de BDS et celle de mc-rs sont égales à `tolerance` près (relative, 0,3 par défaut).
type motionSpec struct {
	ActorType string `json:"actor_type"`
	// Stat :
	//   - "flights" : décollages par minute et par entité (pieds plus de 0,2 bloc au-dessus de leur altitude de
	//     repos, fin du vol quand la position ne bouge plus pendant une seconde,
	//     silence entre deux paquets compris) ;
	//   - "far" : part du temps passé à plus de `radius` blocs (horizontalement) du point d'apparition ;
	//   - "spread" : distance horizontale moyenne au point d'apparition en fin de fenêtre ;
	//   - "first_link" : secondes entre le début de la fenêtre et le premier SetActorLink d'une entité du type.
	Stat   string  `json:"stat"`
	Radius float64 `json:"radius"`
}

type motionPoint struct {
	ms  uint64
	pos mgl32.Vec3
}

// motionTracks : positions successives de chaque entité du type jusqu'à `to`, la première étant celle de son
// AddActor ; les positions antérieures à `from` ne servent qu'à connaître l'état au début de la fenêtre.
func motionTracks(actorType string, pks []decodedPacket, to uint64) map[uint64][]motionPoint {
	out := map[uint64][]motionPoint{}
	for _, p := range pks {
		if p.ms > to {
			break
		}
		switch a := p.raw.(type) {
		case *packet.AddActor:
			if a.EntityType == actorType {
				out[a.EntityRuntimeID] = []motionPoint{{p.ms, a.Position}}
			}
		case *packet.MoveActorAbsolute:
			if seq, ok := out[a.EntityRuntimeID]; ok {
				out[a.EntityRuntimeID] = append(seq, motionPoint{p.ms, a.Position})
			}
		case *packet.MoveActorDelta:
			if seq, ok := out[a.EntityRuntimeID]; ok {
				q := seq[len(seq)-1].pos
				if v, ok := a.PositionX.Value(); ok {
					q[0] = v
				}
				if v, ok := a.PositionY.Value(); ok {
					q[1] = v
				}
				if v, ok := a.PositionZ.Value(); ok {
					q[2] = v
				}
				out[a.EntityRuntimeID] = append(seq, motionPoint{p.ms, q})
			}
		}
	}
	return out
}

// takeoffs : instants de décollage d'une trajectoire (même découpage que scripts/dev/flyers_report.py).
func takeoffs(seq []motionPoint) []uint64 {
	const lift, still = 0.2, 1000
	var out []uint64
	rest := seq[0].pos[1]
	for i := 0; i < len(seq); i++ {
		q := seq[i].pos
		if q[1]-rest > lift {
			out = append(out, seq[max(i-1, 0)].ms)
			j := i
			for j < len(seq)-1 {
				k := j
				for k < len(seq)-1 && seq[k+1].pos.Sub(seq[j].pos).Len() < 0.02 {
					k++
				}
				// Sans paquet, l'entité n'a pas bougé : le silence jusqu'au paquet suivant compte comme immobilité.
				// mc-rs n'envoie rien pour un perroquet posé, BDS envoie ses rotations (look_at_player).
				end := seq[k].ms
				if k < len(seq)-1 {
					end = seq[k+1].ms
				}
				if end-seq[j].ms >= still || k == len(seq)-1 {
					break
				}
				j = k + 1
			}
			rest = seq[j].pos[1]
			i = j
			continue
		}
		if q[1] < rest-0.02 {
			rest = q[1]
		}
	}
	return out
}

func horizontal(a, b mgl32.Vec3) float64 {
	return math.Hypot(float64(a[0]-b[0]), float64(a[2]-b[2]))
}

// motionObservation : la statistique et un résumé lisible.
func motionObservation(m motionSpec, pks []decodedPacket, from, to uint64) (float64, string) {
	if m.Stat == "first_link" {
		for _, p := range pks {
			if p.ms < from || p.ms > to {
				continue
			}
			if l, ok := p.raw.(*packet.SetActorLink); ok && linksType(pks, l, m.ActorType) {
				s := float64(p.ms-from) / 1000
				return s, fmt.Sprintf("premier lien à %.2f s", s)
			}
		}
		s := float64(to-from) / 1000
		return s, fmt.Sprintf("aucun lien en %.0f s", s)
	}
	tracks := motionTracks(m.ActorType, pks, to)
	ids := make([]uint64, 0, len(tracks))
	for id := range tracks {
		ids = append(ids, id)
	}
	sort.Slice(ids, func(i, j int) bool { return ids[i] < ids[j] })
	minutes := float64(to-from) / 60000
	switch m.Stat {
	case "flights":
		total := 0
		for _, id := range ids {
			for _, t := range takeoffs(tracks[id]) {
				if t >= from {
					total++
				}
			}
		}
		v := float64(total) / minutes / float64(max(len(ids), 1))
		return v, fmt.Sprintf("%.3f vol par minute et par entité (%d vols, %d entités, %.1f min)", v, total, len(ids), minutes)
	case "far":
		var far, span float64
		for _, id := range ids {
			seq := tracks[id]
			origin := seq[0].pos
			for i, q := range seq {
				end := to
				if i+1 < len(seq) {
					end = seq[i+1].ms
				}
				start := max(q.ms, from)
				if end <= start {
					continue
				}
				d := float64(end - start)
				span += d
				if horizontal(q.pos, origin) > m.Radius {
					far += d
				}
			}
		}
		v := far / math.Max(span, 1)
		return v, fmt.Sprintf("%.0f %% du temps à plus de %.0f blocs du point d'apparition (%d entités)", 100*v, m.Radius, len(ids))
	case "spread":
		var sum float64
		for _, id := range ids {
			seq := tracks[id]
			sum += horizontal(seq[len(seq)-1].pos, seq[0].pos)
		}
		v := sum / float64(max(len(ids), 1))
		return v, fmt.Sprintf("%.1f blocs en moyenne du point d'apparition (%d entités)", v, len(ids))
	}
	return 0, "statistique inconnue : " + m.Stat
}

// linksType : le lien porte-t-il une entité du type, d'après les identifiants uniques des AddActor ?
func linksType(pks []decodedPacket, l *packet.SetActorLink, actorType string) bool {
	for _, p := range pks {
		if a, ok := p.raw.(*packet.AddActor); ok && a.EntityType == actorType &&
			(a.EntityUniqueID == l.EntityLink.RiderEntityUniqueID || a.EntityUniqueID == l.EntityLink.RiddenEntityUniqueID) {
			return true
		}
	}
	return false
}

// diffMotion : écart relatif au-delà de la tolérance (0,3 par défaut).
func diffMotion(c compareSpec, ref, mine []decodedPacket, rf, rt, mf, mt uint64) []string {
	tol := 0.3
	if c.Tolerance != nil {
		tol = *c.Tolerance
	}
	a, as := motionObservation(*c.Motion, ref, rf, rt)
	b, bs := motionObservation(*c.Motion, mine, mf, mt)
	// Valeurs gardées au journal même quand elles s'accordent : ce sont elles que les relevés citent.
	log.Printf("        mouvement %s (%s) : BDS %s ; mc-rs %s", c.Motion.ActorType, c.Motion.Stat, as, bs)
	hi := math.Max(math.Abs(a), math.Abs(b))
	if hi == 0 || math.Abs(a-b)/hi <= tol {
		return nil
	}
	return []string{fmt.Sprintf("BDS %s ; mc-rs %s", as, bs)}
}
