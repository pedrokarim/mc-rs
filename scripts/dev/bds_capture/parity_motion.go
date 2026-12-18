package main

import (
	"fmt"
	"log"
	"math"
	"sort"
	"strings"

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
	//   - "first_link" : secondes entre le début de la fenêtre et le premier SetActorLink d'une entité du type ;
	//   - "first_target" : secondes moyennes entre l'AddActor de chaque entité du type et sa première cible
	//     (métadonnée 6, TARGET_EID, non nulle) ; une entité sans cible compte jusqu'à son RemoveActor, sinon
	//     jusqu'à la fin de la fenêtre ;
	//   - "launch_pitch" : angle moyen, en degrés au-dessus de l'horizontale, de la vitesse de départ des
	//     entités du type (AddActor) : tir d'un projectile ;
	//   - "rise" : hauteur moyenne des entités du type au-dessus de leur point d'apparition pendant la fenêtre,
	//     pondérée par le temps ; la trajectoire (hauteur, puis écart sur x et z) part au journal ;
	//   - "peak" : plus grande hauteur moyenne atteinte au-dessus du point d'apparition par les entités du type
	//     apparues dans la fenêtre ;
	//   - "dashes" : ruées par minute et par entité, une ruée étant une suite de déplacements à plus de 0,5 bloc
	//     par tick à l'horizontale ; chacune part au journal (début, durée, distance, cap, hauteur, vitesses) ;
	//   - "large_dashes" : ruées de 10 blocs ou plus par minute et par entité, les autres restant au journal ;
	//   - "nodes" : nœuds de chemin passés en vol par entité apparue dans la fenêtre, avant le premier SetActorLink du type : un nœud est
	//     un freinage, déplacement à moins de 0,6 fois le précédent quand celui-ci dépassait 0,06 bloc par tick
	//     (le perroquet freine à chaque nœud de `navigation.fly`) ; leurs positions partent au journal ;
	//   - "jumps" : sauts de plus de 4 blocs d'une position à la suivante, par entité apparue dans la fenêtre
	//     (téléportation de `follow_owner`) ;
	//   - "speed" : vitesse horizontale moyenne en marche, en blocs par seconde : distance parcourue sur les
	//     déplacements de plus de 0,01 bloc, divisée par leur durée (3 ticks au plus chacun, pour qu'un arrêt ne
	//     compte pas comme une marche lente).
	Stat   string  `json:"stat"`
	Radius float64 `json:"radius"`
	// Step : pas de la trajectoire écrite au journal par "rise", en millisecondes (1000 par défaut).
	Step uint64 `json:"step"`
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

// dash : une ruée, sa distance à l'horizontale et sa description.
type dash struct {
	distance float64
	text     string
}

// largeDash : distance horizontale à partir de laquelle une ruée compte pour "large_dashes".
const largeDash = 10.0

// dashes : ruées d'une trajectoire après `from` (déplacements à plus de 0,5 bloc par tick à l'horizontale), sous la
// forme « début en secondes depuis l'apparition / durée en ticks / distance / cap en degrés (0 vers +z, 90 vers -x) ».
func dashes(seq []motionPoint, from uint64) []dash {
	const fast = 0.5
	var out []dash
	for i := 1; i < len(seq); i++ {
		if seq[i].ms < from {
			continue
		}
		speed := func(k int) float64 {
			ticks := math.Max(float64(seq[k].ms-seq[k-1].ms)/50, 1)
			return horizontal(seq[k].pos, seq[k-1].pos) / ticks
		}
		if speed(i) <= fast {
			continue
		}
		j := i
		for j+1 < len(seq) && speed(j+1) > fast {
			j++
		}
		a, b := seq[i-1], seq[j]
		dx, dz := float64(b.pos[0]-a.pos[0]), float64(b.pos[2]-a.pos[2])
		yaw := math.Atan2(-dx, dz) * 180 / math.Pi
		// Vitesse horizontale de chaque déplacement, de deux avant la ruée à deux après, et hauteur au départ.
		var profile []string
		for k := max(i-2, 1); k <= min(j+2, len(seq)-1); k++ {
			profile = append(profile, fmt.Sprintf("%.2f", speed(k)))
		}
		out = append(out, dash{math.Hypot(dx, dz), fmt.Sprintf("%.2fs/%.0ft/%.1fb/%.0f°/y%.1f/[%s]",
			float64(a.ms-seq[0].ms)/1000, float64(b.ms-a.ms)/50, math.Hypot(dx, dz), yaw, a.pos[1],
			strings.Join(profile, " "))})
		i = j
	}
	return out
}

// pathNodes : moyenne par entité des freinages en vol entre `from` et `to` (statistique "nodes").
func pathNodes(actorType string, pks []decodedPacket, from, to uint64) (float64, string) {
	tracks := motionTracks(actorType, pks, to)
	total := 0
	var log []string
	entities := 0
	for _, seq := range tracks {
		if seq[0].ms < from {
			continue
		}
		entities++
		speed := func(k int) (float64, bool) {
			ticks := math.Max(float64(seq[k].ms-seq[k-1].ms)/50, 1)
			h := horizontal(seq[k].pos, seq[k-1].pos)
			// Saut (téléportation, montée sur l'épaule) : pas un déplacement en vol.
			jump := h > 1 || math.Abs(float64(seq[k].pos[1]-seq[k-1].pos[1])) > 0.5
			return h / ticks, !jump
		}
		for k := 2; k < len(seq); k++ {
			if seq[k].ms < from {
				continue
			}
			before, ok1 := speed(k - 1)
			after, ok2 := speed(k)
			if ok1 && ok2 && before > 0.06 && after < 0.6*before {
				total++
				q := seq[k-1].pos
				log = append(log, fmt.Sprintf("%.1fs(%.1f %.1f %.1f)", float64(seq[k-1].ms-from)/1000, q[0], q[1], q[2]))
			}
		}
	}
	v := float64(total) / float64(max(entities, 1))
	return v, fmt.Sprintf("%.1f nœud par entité (%d entités : %v)", v, entities, log)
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
	switch m.Stat {
	case "first_target":
		return firstTarget(m.ActorType, pks, from, to)
	case "first_hurt":
		return firstHurt(m.ActorType, pks, from, to)
	case "launch_pitch":
		return launchPitch(m.ActorType, pks, from, to)
	}
	if m.Stat == "nodes" {
		end := to
		for _, p := range pks {
			if l, ok := p.raw.(*packet.SetActorLink); ok && p.ms >= from && p.ms <= to && linksType(pks, l, m.ActorType) {
				end = p.ms
				break
			}
		}
		return pathNodes(m.ActorType, pks, from, end)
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
	case "rise":
		step := m.Step
		if step == 0 {
			step = 1000
		}
		var sum, span float64
		var trace []string
		n := 0
		for _, id := range ids {
			seq := tracks[id]
			// Seules les entités apparues dans la fenêtre comptent, jusqu'à leur dernier paquet de mouvement.
			if seq[0].ms < from {
				continue
			}
			n++
			origin := seq[0].pos
			next := seq[0].ms
			last := seq[len(seq)-1].ms
			for i, q := range seq {
				end := last
				if i+1 < len(seq) {
					end = seq[i+1].ms
				}
				for next < end && next <= to {
					if next >= q.ms {
						trace = append(trace, fmt.Sprintf("%.2fs:%.2f/%.2f,%.2f", float64(next-seq[0].ms)/1000, q.pos[1]-origin[1], q.pos[0]-origin[0], q.pos[2]-origin[2]))
					}
					next += step
				}
				start := max(q.ms, from)
				if end <= start {
					continue
				}
				d := float64(end - start)
				span += d
				sum += d * float64(q.pos[1]-origin[1])
			}
		}
		v := sum / math.Max(span, 1)
		return v, fmt.Sprintf("%.2f blocs au-dessus de l'apparition en moyenne (%d entités ; hauteur/écart horizontal : %v)", v, n, trace)
	case "peak":
		var sum float64
		var peaks []string
		for _, id := range ids {
			seq := tracks[id]
			if seq[0].ms < from {
				continue
			}
			top := float32(0)
			for _, q := range seq {
				top = max(top, q.pos[1]-seq[0].pos[1])
			}
			sum += float64(top)
			peaks = append(peaks, fmt.Sprintf("%.2f", top))
		}
		if len(peaks) == 0 {
			return 0, "aucune entité"
		}
		v := sum / float64(len(peaks))
		return v, fmt.Sprintf("%.2f blocs au plus haut en moyenne (%v)", v, peaks)
	case "jumps":
		total, entities := 0, 0
		var log []string
		for _, id := range ids {
			seq := tracks[id]
			if seq[0].ms < from {
				continue
			}
			entities++
			for k := 1; k < len(seq); k++ {
				if horizontal(seq[k].pos, seq[k-1].pos) > 4 {
					total++
					q := seq[k].pos
					log = append(log, fmt.Sprintf("%.1fs(%.1f %.1f %.1f)", float64(seq[k].ms-from)/1000, q[0], q[1], q[2]))
				}
			}
		}
		v := float64(total) / float64(max(entities, 1))
		return v, fmt.Sprintf("%.1f saut par entité (%d entités : %v)", v, entities, log)
	case "dashes", "large_dashes":
		total, large := 0, 0
		var log []string
		for _, id := range ids {
			for _, d := range dashes(tracks[id], from) {
				total++
				if d.distance >= largeDash {
					large++
				}
				log = append(log, d.text)
			}
		}
		perEntity := minutes * float64(max(len(ids), 1))
		v := float64(total) / perEntity
		summary := fmt.Sprintf("%.2f ruée par minute et par entité (%d ruées, %d entités : %v)", v, total, len(ids), log)
		if m.Stat == "large_dashes" {
			v = float64(large) / perEntity
			summary = fmt.Sprintf("%.2f grande ruée (%.0f blocs ou plus) par minute et par entité (%d) ; toutes : %s",
				v, largeDash, large, summary)
		}
		return v, summary
	case "speed":
		var dist, span float64
		var each []string
		for _, id := range ids {
			var d, t float64
			seq := tracks[id]
			for i := 1; i < len(seq); i++ {
				if seq[i].ms < from {
					continue
				}
				step := horizontal(seq[i].pos, seq[i-1].pos)
				if step <= 0.01 {
					continue
				}
				d += step
				t += math.Min(float64(seq[i].ms-seq[i-1].ms), 150) / 1000
			}
			if t > 0 {
				each = append(each, fmt.Sprintf("%.2f", d/t))
			}
			dist += d
			span += t
		}
		v := dist / math.Max(span, 1e-9)
		return v, fmt.Sprintf("%.2f blocs/s en marche (%.1f blocs en %.1f s, %d entités : %v)", v, dist, span, len(ids), each)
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

// firstTarget : délai moyen avant la première cible des entités du type apparues dans la fenêtre.
func firstTarget(actorType string, pks []decodedPacket, from, to uint64) (float64, string) {
	born := map[uint64]uint64{}
	got := map[uint64]uint64{}
	removed := map[uint64]uint64{}
	runtimeOf := map[int64]uint64{}
	var order []uint64
	targets := func(id uint64, meta map[uint32]any, ms uint64) {
		if _, ok := got[id]; ok {
			return
		}
		if v, ok := meta[6].(int64); ok && v != 0 {
			got[id] = ms
		}
	}
	for _, p := range pks {
		if p.ms < from || p.ms > to {
			continue
		}
		switch a := p.raw.(type) {
		case *packet.AddActor:
			if a.EntityType == actorType {
				born[a.EntityRuntimeID] = p.ms
				runtimeOf[a.EntityUniqueID] = a.EntityRuntimeID
				order = append(order, a.EntityRuntimeID)
				targets(a.EntityRuntimeID, a.EntityMetadata, p.ms)
			}
		case *packet.SetActorData:
			if _, ok := born[a.EntityRuntimeID]; ok {
				targets(a.EntityRuntimeID, a.EntityMetadata, p.ms)
			}
		case *packet.RemoveActor:
			if id, ok := runtimeOf[a.EntityUniqueID]; ok {
				if _, seen := removed[id]; !seen {
					removed[id] = p.ms
				}
			}
		}
	}
	if len(order) == 0 {
		return 0, "aucune entité"
	}
	var sum float64
	delays := make([]string, 0, len(order))
	for _, id := range order {
		end, ok := got[id]
		if !ok {
			end = to
			if gone, out := removed[id]; out {
				end = gone
			}
		}
		s := float64(end-born[id]) / 1000
		sum += s
		if ok {
			delays = append(delays, fmt.Sprintf("%.2f", s))
		} else {
			delays = append(delays, fmt.Sprintf(">%.2f", s))
		}
	}
	v := sum / float64(len(order))
	return v, fmt.Sprintf("cible prise en %.2f s en moyenne (%d entités : %v)", v, len(order), delays)
}

// firstHurt : délai moyen entre l'apparition de chaque entité du type et le premier coup qu'elle reçoit (ActorEvent 2),
// borné par sa disparition ou par la fin de la fenêtre si elle n'est pas touchée. Mesure une poursuite sur plusieurs
// essais sans dépendre d'un seul tirage.
func firstHurt(actorType string, pks []decodedPacket, from, to uint64) (float64, string) {
	born := map[uint64]uint64{}
	hurt := map[uint64]uint64{}
	removed := map[uint64]uint64{}
	runtimeOf := map[int64]uint64{}
	var order []uint64
	for _, p := range pks {
		if p.ms < from || p.ms > to {
			continue
		}
		switch a := p.raw.(type) {
		case *packet.AddActor:
			if a.EntityType == actorType {
				born[a.EntityRuntimeID] = p.ms
				runtimeOf[a.EntityUniqueID] = a.EntityRuntimeID
				order = append(order, a.EntityRuntimeID)
			}
		case *packet.ActorEvent:
			if _, ok := born[a.EntityRuntimeID]; ok && a.EventType == packet.ActorEventHurt {
				if _, seen := hurt[a.EntityRuntimeID]; !seen {
					hurt[a.EntityRuntimeID] = p.ms
				}
			}
		case *packet.RemoveActor:
			if id, ok := runtimeOf[a.EntityUniqueID]; ok {
				if _, seen := removed[id]; !seen {
					removed[id] = p.ms
				}
			}
		}
	}
	if len(order) == 0 {
		return 0, "aucune entité"
	}
	var sum float64
	delays := make([]string, 0, len(order))
	for _, id := range order {
		end, ok := hurt[id]
		if !ok {
			end = to
			if gone, out := removed[id]; out {
				end = gone
			}
		}
		s := float64(end-born[id]) / 1000
		sum += s
		if ok {
			delays = append(delays, fmt.Sprintf("%.2f", s))
		} else {
			delays = append(delays, fmt.Sprintf(">%.2f", s))
		}
	}
	v := sum / float64(len(order))
	return v, fmt.Sprintf("premier coup reçu en %.2f s en moyenne (%d entités : %v)", v, len(order), delays)
}

// launchPitch : angle moyen de la vitesse de départ des entités du type apparues dans la fenêtre.
func launchPitch(actorType string, pks []decodedPacket, from, to uint64) (float64, string) {
	var sum float64
	var angles []string
	for _, p := range pks {
		if p.ms < from || p.ms > to {
			continue
		}
		a, ok := p.raw.(*packet.AddActor)
		if !ok || a.EntityType != actorType {
			continue
		}
		v := a.Velocity
		deg := math.Atan2(float64(v[1]), math.Hypot(float64(v[0]), float64(v[2]))) * 180 / math.Pi
		sum += deg
		angles = append(angles, fmt.Sprintf("%.1f", deg))
	}
	if len(angles) == 0 {
		return 0, "aucun tir"
	}
	v := sum / float64(len(angles))
	return v, fmt.Sprintf("%.1f° en moyenne (%d tirs : %v)", v, len(angles), angles)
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
