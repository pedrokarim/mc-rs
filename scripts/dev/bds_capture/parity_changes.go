package main

import (
	"fmt"
	"math"
	"reflect"
	"sort"
)

// Changements de blocs d'une région (`"changes"` d'une comparaison) : chaque UpdateBlock et chaque entrée
// d'UpdateSubChunkBlocks de la couche 0, dans l'ordre de réception, avec le tick de jeu écoulé depuis le premier
// changement de la région (50 ms, arrondi). BDS envoie une partie de ses mises à jour programmées (liquides,
// redstone) en UpdateSubChunkBlocks, mc-rs en UpdateBlock : la comparaison ne voit que les blocs et leurs ticks.
// Les changements sont rangés par position, puis par tick : deux changements de positions différentes à un tick
// d'écart près (parité de l'évaluation du circuit de BDS) restent comparables à `tolerance` près, et l'ordre
// d'envoi d'un tick entre positions, qui n'est pas fixé, ne compte pas. Les états d'une même position au même tick
// gardent leur ordre de réception : ils se suivent (échafaudage : `bottom`, puis stabilité 7, puis air), et un
// changement que l'un des serveurs envoie un tick plus tôt reste à sa place (`echafaudage/chute-appui`).
// Un renvoi réseau seul (drapeaux 2) de l'état déjà envoyé à la même position ne change pas le bloc et ne compte
// pas : BDS renvoie ainsi le coffre-fort dont la tuile a changé, à un tick qui suit l'horloge de son monde.

type blockChange struct {
	ms    uint64
	pos   [3]int32
	block string
	flags float64
}

func changeObservation(c compareSpec, pks []decodedPacket, from, to uint64, n *normalizer) []any {
	var changes []blockChange
	add := func(ms uint64, pos any, block any, flags any) {
		list, ok := pos.([]any)
		if !ok || len(list) != 3 {
			return
		}
		var p [3]int32
		for i, v := range list {
			f, ok := number(v)
			if !ok {
				return
			}
			p[i] = int32(math.Floor(f))
			if p[i] < c.Changes.From[i] || p[i] > c.Changes.To[i] {
				return
			}
		}
		f, _ := number(flags)
		changes = append(changes, blockChange{ms: ms, pos: p, block: fmt.Sprint(block), flags: f})
	}
	for _, p := range pks {
		if p.ms < from || p.ms > to || p.raw == nil {
			continue
		}
		switch p.name {
		case "UpdateBlock":
			t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
			if layer, ok := lookup(t, pathParts("Layer")); ok {
				if f, _ := number(layer); f != 0 {
					continue
				}
			}
			pos, _ := lookup(t, pathParts("Position"))
			block, _ := lookup(t, pathParts("NewBlockRuntimeID"))
			flags, _ := lookup(t, pathParts("Flags"))
			add(p.ms, pos, block, flags)
		case "UpdateSubChunkBlocks":
			t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
			blocks, _ := lookup(t, pathParts("Blocks"))
			list, _ := blocks.([]any)
			for _, e := range list {
				pos, _ := lookup(e, pathParts("BlockPos"))
				block, _ := lookup(e, pathParts("BlockRuntimeID"))
				flags, _ := lookup(e, pathParts("Flags"))
				add(p.ms, pos, block, flags)
			}
		}
	}
	return orderChanges(dropRefreshes(changes))
}

// dropRefreshes retire les renvois réseau seul (drapeaux 2) de l'état déjà envoyé à la même position.
func dropRefreshes(changes []blockChange) []blockChange {
	last := map[[3]int32]string{}
	out := changes[:0:0]
	for _, ch := range changes {
		if prev, ok := last[ch.pos]; ok && ch.flags == 2 && prev == ch.block {
			continue
		}
		last[ch.pos] = ch.block
		out = append(out, ch)
	}
	return out
}

// orderChanges : tick de chaque changement depuis le premier, puis rangement par position et par tick, l'ordre de
// réception départageant le reste.
func orderChanges(changes []blockChange) []any {
	if len(changes) == 0 {
		return nil
	}
	first := changes[0].ms
	type item struct {
		pos   string
		tick  int
		value any
	}
	items := make([]item, 0, len(changes))
	for _, ch := range changes {
		tick := int(math.Round(float64(ch.ms-first) / 50))
		items = append(items, item{fmt.Sprint(ch.pos), tick, map[string]any{
			"Tick": tick, "Position": []any{int64(ch.pos[0]), int64(ch.pos[1]), int64(ch.pos[2])}, "Block": ch.block,
		}})
	}
	sort.SliceStable(items, func(i, j int) bool {
		if items[i].pos != items[j].pos {
			return items[i].pos < items[j].pos
		}
		return items[i].tick < items[j].tick
	})
	out := make([]any, 0, len(items))
	for _, it := range items {
		out = append(out, it.value)
	}
	return out
}
