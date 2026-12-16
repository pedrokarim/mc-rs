package main

import (
	"fmt"
	"math"
	"reflect"
	"sort"
)

// Objets lâchés dans une région (`"drops"` d'une comparaison) : chaque AddItemActor dont le point de départ est
// dans la région, avec l'objet (identifiant, données, nombre, état de bloc), son moment par rapport à la dernière
// particule de destruction de sa case (LevelEvent 2001), le point de départ dans la case et l'élan. Le point et
// l'élan sont tirés au hasard chez BDS : seule leur forme se compare. Le moment aussi : BDS envoie les objets à la
// fin du tick où il traite le cassage, 15 à 63 ms après la particule selon l'instant de l'action dans son tick ;
// un écart en ticks arrondis changerait d'un lancement à l'autre.
//
// Relevé sur BDS 1.26.70.3 (suites `casse-*`, 152 objets lâchés par un bloc cassé) : départ en
// (x + 0,15 + 0,7 r ; y + 0,275 + 0,7 r ; z + 0,15 + 0,7 r), élan (±0,1 ; 0,2 ; ±0,1). Un objet rendu par la tuile
// (cadre, feu de camp) part du centre, 0,125 au-dessus : (x + 0,5 ; y + 0,625 ; z + 0,5).

type dropItem struct {
	ms   uint64
	cell [3]int32
	item any
	pos  [3]float64
	vel  [3]float64
}

func dropObservation(c compareSpec, pks []decodedPacket, from, to uint64, n *normalizer) []any {
	r := c.Drops
	inside := func(p [3]int32) bool {
		for i := range p {
			if p[i] < r.From[i] || p[i] > r.To[i] {
				return false
			}
		}
		return true
	}
	sameTick := mostlyNextTick(pks, n)
	destroyed := map[[3]int32]uint64{}
	var items []dropItem
	for _, p := range pks {
		if p.ms < from || p.ms > to || p.raw == nil {
			continue
		}
		switch p.name {
		case "LevelEvent":
			t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
			if kind, _ := lookup(t, pathParts("EventType")); fmt.Sprint(kind) != "2001" {
				continue
			}
			v, _ := lookup(t, pathParts("Position"))
			pos, ok := vec3(v)
			if !ok {
				continue
			}
			destroyed[cellOf(pos)] = p.ms
		case "AddItemActor":
			t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
			v, _ := lookup(t, pathParts("Position"))
			pos, ok := vec3(v)
			if !ok {
				continue
			}
			cell := cellOf(pos)
			if !inside(cell) {
				continue
			}
			w, _ := lookup(t, pathParts("Velocity"))
			vel, _ := vec3(w)
			stack, _ := lookup(t, pathParts("Item.Stack"))
			if m, ok := stack.(map[string]any); ok {
				kept := map[string]any{}
				for _, k := range []string{"ItemType", "Count", "BlockRuntimeID", "NBTData"} {
					kept[k] = m[k]
				}
				stack = kept
			}
			items = append(items, dropItem{ms: p.ms, cell: cell, item: stack, pos: pos, vel: vel})
		}
	}
	type row struct {
		key   string
		value any
	}
	rows := make([]row, 0, len(items))
	seen := map[string]bool{}
	for _, it := range items {
		moment := "sans particule de destruction dans la case"
		if at, ok := destroyed[it.cell]; ok && at <= it.ms {
			switch d := it.ms - at; {
			case d <= 5 && !sameTick:
				moment = "avec la particule de destruction"
			case d <= 5:
				// Objet arrivé avec la particule dans une capture où ils arrivent au tick suivant : voir mostlyNextTick.
				moment = "au tick suivant"
			case d <= 100:
				// Fin du tick de BDS : 15 à 63 ms en temps normal, jusqu'à 100 ms quand le tick prend du retard.
				moment = "au tick suivant"
			default:
				moment = "plus tard"
			}
		}
		value := map[string]any{
			"Case":   []any{int64(it.cell[0]), int64(it.cell[1]), int64(it.cell[2])},
			"Objet":  it.item,
			"Moment": moment,
			"Départ": dropStart(it.pos, it.cell),
			"Élan":   dropMotion(it.vel),
		}
		key := fmt.Sprint(it.cell, " ", value["Objet"], " ", value["Départ"])
		if r.NamesOnly {
			// Objets tirés au hasard (lapis, blackstone doré) : seules les cases, les ticks et les formes du départ
			// et de l'élan se comparent, une fois chacun.
			delete(value, "Objet")
			key = fmt.Sprint(value)
			if seen[key] {
				continue
			}
			seen[key] = true
		}
		rows = append(rows, row{key, value})
	}
	// Plusieurs objets d'un même bloc partent ensemble : l'ordre d'envoi entre eux ne compte pas.
	sort.SliceStable(rows, func(i, j int) bool { return rows[i].key < rows[j].key })
	out := make([]any, 0, len(rows))
	for _, r := range rows {
		out = append(out, r.value)
	}
	return out
}

// dropStart : forme du point de départ dans la case.
func dropStart(pos [3]float64, cell [3]int32) string {
	var f [3]float64
	for i := range pos {
		f[i] = pos[i] - float64(cell[i])
	}
	near := func(a, b float64) bool { return math.Abs(a-b) < 1e-4 }
	if near(f[0], 0.5) && near(f[1], 0.625) && near(f[2], 0.5) {
		return "centre"
	}
	in := func(v, lo float64) bool { return v >= lo-1e-4 && v <= lo+0.7+1e-4 }
	if in(f[0], 0.15) && in(f[1], 0.275) && in(f[2], 0.15) {
		return "tiré au hasard dans la case"
	}
	return fmt.Sprintf("hors de la plage de BDS (%.3f ; %.3f ; %.3f)", f[0], f[1], f[2])
}

// dropMotion : forme de l'élan.
func dropMotion(v [3]float64) string {
	if math.Abs(v[1]-0.2) < 1e-4 && math.Abs(v[0]) <= 0.1+1e-4 && math.Abs(v[2]) <= 0.1+1e-4 {
		return "(±0,1 ; 0,2 ; ±0,1)"
	}
	return fmt.Sprintf("autre (%.3f ; %.3f ; %.3f)", v[0], v[1], v[2])
}

// mostlyNextTick dit si, sur toute la capture d'un serveur, les objets lâchés arrivent presque tous au tick qui suit la
// particule de destruction de leur case : au moins 4 objets, dont trois quarts au moins entre 6 et 100 ms après elle.
// BDS 1.26.70.3 envoie de temps en temps les objets dans le même lot que la particule (26 objets sur 746 dans la
// passe `blocs-masse` du 2026-12-15, mc-rs 1 sur 743), selon l'instant où le cassage tombe dans son tick : ces
// objets-là se rangent alors au tick suivant. Un serveur qui lâche tout avec la particule reste signalé.
func mostlyNextTick(pks []decodedPacket, n *normalizer) bool {
	destroyed := map[[3]int32]uint64{}
	with, next := 0, 0
	for _, p := range pks {
		if p.raw == nil || (p.name != "LevelEvent" && p.name != "AddItemActor") {
			continue
		}
		t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
		if p.name == "LevelEvent" {
			if kind, _ := lookup(t, pathParts("EventType")); fmt.Sprint(kind) != "2001" {
				continue
			}
		}
		v, _ := lookup(t, pathParts("Position"))
		pos, ok := vec3(v)
		if !ok {
			continue
		}
		cell := cellOf(pos)
		if p.name == "LevelEvent" {
			destroyed[cell] = p.ms
			continue
		}
		if at, ok := destroyed[cell]; ok && at <= p.ms {
			switch d := p.ms - at; {
			case d <= 5:
				with++
			case d <= 100:
				next++
			}
		}
	}
	return with+next >= 4 && next >= 3*with
}

// vec3 lit un vecteur de trois nombres dans l'arbre d'un paquet.
func vec3(v any) ([3]float64, bool) {
	var out [3]float64
	list, ok := v.([]any)
	if !ok || len(list) != 3 {
		return out, false
	}
	for i, e := range list {
		f, ok := number(e)
		if !ok {
			return out, false
		}
		out[i] = f
	}
	return out, true
}

// cellOf donne la case d'un point.
func cellOf(pos [3]float64) [3]int32 {
	return [3]int32{int32(math.Floor(pos[0])), int32(math.Floor(pos[1])), int32(math.Floor(pos[2]))}
}
