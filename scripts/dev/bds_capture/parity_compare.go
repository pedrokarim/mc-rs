package main

import (
	"encoding/json"
	"fmt"
	"math"
	"reflect"
	"slices"
	"sort"
	"strings"

	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

// Normalisation et comparaison des observations. Une observation est une liste d'arbres JSON (paquets
// décodés par gophertunnel et passés par typedTree, ou lignes de texte des observations « vivantes »).

// normalizer : ce qui varie d'un serveur à l'autre sans être un écart (identifiants d'entité, identité du
// joueur, runtime IDs de blocs en hash ou en indice).
type normalizer struct {
	selfRuntime uint64
	selfUnique  int64
	name, xuid  string
	identity    string
	hashes      bool
	palette     *blockPalette
}

func newNormalizer(b *botSession, pal *blockPalette) *normalizer {
	return &normalizer{selfRuntime: b.selfRuntime, selfUnique: b.selfUnique, name: b.name, xuid: b.xuid,
		identity: b.identity, hashes: b.hashes, palette: pal}
}

// Clés dont la valeur est un identifiant d'entité.
func isEntityKey(k string) bool {
	switch k {
	case "PlayerUniqueID", "TargetActorID", "OwnerID", "RiderID", "TargetRuntimeID", "SourceActorID",
		"ActorUniqueID", "ActorRuntimeID":
		return true
	}
	return strings.HasSuffix(k, "EntityRuntimeID") || strings.HasSuffix(k, "EntityUniqueID")
}

// Clés dont la valeur est un runtime ID de bloc.
func isBlockKey(k string) bool {
	return k == "NewBlockRuntimeID" || k == "BlockRuntimeID"
}

func (n *normalizer) value(key string, v any) any {
	switch {
	case isEntityKey(key):
		switch x := v.(type) {
		case int64:
			if x == 0 {
				return int64(0)
			}
			if x == n.selfUnique || uint64(x) == n.selfRuntime {
				return "$self"
			}
			return "$entity"
		case uint64:
			if x == 0 {
				return int64(0)
			}
			if x == n.selfRuntime || int64(x) == n.selfUnique {
				return "$self"
			}
			return "$entity"
		}
	case isBlockKey(key) && n.palette != nil:
		switch x := v.(type) {
		case int64:
			if x == 0 && key == "BlockRuntimeID" {
				return int64(0)
			}
			return n.palette.blockState(uint32(x), n.hashes)
		case uint64:
			return n.palette.blockState(uint32(x), n.hashes)
		}
	case key == "StackNetworkID":
		if x, ok := v.(int64); ok && x != 0 {
			return "$stack"
		}
	case key == "PlayFabID":
		// Identifiant du compte chez BDS, claim du client chez mc-rs : propre à chaque session, et donnée
		// du compte qui n'a rien à faire dans un rapport versionné.
		if x, ok := v.(string); ok && x != "" {
			return "$playfab"
		}
	}
	if s, ok := v.(string); ok {
		return n.text(s)
	}
	return v
}

func (n *normalizer) text(s string) string {
	if n.name != "" {
		s = strings.ReplaceAll(s, n.name, "$player")
	}
	if n.xuid != "" {
		s = strings.ReplaceAll(s, n.xuid, "$xuid")
	}
	if n.identity != "" {
		s = strings.ReplaceAll(s, n.identity, "$uuid")
	}
	return s
}

func (n *normalizer) tree(key string, v any) any {
	switch x := v.(type) {
	case map[string]any:
		out := make(map[string]any, len(x))
		for k, e := range x {
			out[k] = n.tree(k, e)
		}
		return out
	case []any:
		out := make([]any, len(x))
		for i, e := range x {
			out[i] = n.tree(key, e)
		}
		return out
	}
	return n.value(key, v)
}

// pathParts : « a.b.*.c » → ["a", "b", "*", "c"].
func pathParts(p string) []string { return strings.Split(p, ".") }

// dropPath retire le chemin de l'arbre.
func dropPath(v any, parts []string) {
	if len(parts) == 0 {
		return
	}
	switch x := v.(type) {
	case map[string]any:
		for k, e := range x {
			if parts[0] == "*" || parts[0] == k {
				if len(parts) == 1 {
					delete(x, k)
				} else {
					dropPath(e, parts[1:])
				}
			}
		}
	case []any:
		for _, e := range x {
			if parts[0] == "*" {
				if len(parts) > 1 {
					dropPath(e, parts[1:])
				}
			} else {
				dropPath(e, parts)
			}
		}
	}
}

// keepPaths ne garde que les chemins donnés (les listes sont traversées).
func keepPaths(v any, paths [][]string) any {
	m, ok := v.(map[string]any)
	if !ok {
		if l, ok := v.([]any); ok {
			out := make([]any, len(l))
			for i, e := range l {
				out[i] = keepPaths(e, paths)
			}
			return out
		}
		return v
	}
	out := map[string]any{}
	for k, e := range m {
		var sub [][]string
		whole := false
		for _, p := range paths {
			if p[0] == k || p[0] == "*" {
				if len(p) == 1 {
					whole = true
				} else {
					sub = append(sub, p[1:])
				}
			}
		}
		switch {
		case whole:
			out[k] = e
		case len(sub) > 0:
			out[k] = keepPaths(e, sub)
		}
	}
	return out
}

// lookup lit un chemin simple (sans `*`).
func lookup(v any, parts []string) (any, bool) {
	for _, p := range parts {
		m, ok := v.(map[string]any)
		if !ok {
			return nil, false
		}
		if v, ok = m[p]; !ok {
			return nil, false
		}
	}
	return v, true
}

func canonical(v any) string {
	b, _ := json.Marshal(v)
	return string(b)
}

// decodedPacket : paquet d'un enregistrement, décodé et normalisé.
type decodedPacket struct {
	ms   uint64
	name string
	tree any
	raw  packet.Packet
}

// decodeRecords décode les paquets serveur → client avec gophertunnel (même décodeur que `decode`).
func decodeRecords(records []record) []decodedPacket {
	pool := packet.NewServerPool()
	shield := findShieldID(records, pool)
	out := make([]decodedPacket, 0, len(records))
	for i, r := range records {
		line := decodeOne(i, r, pool, shield)
		if line.Packet == nil {
			out = append(out, decodedPacket{ms: r.ms, name: line.Name + " (erreur : " + line.Error + ")"})
			continue
		}
		pk, _ := line.Packet.(packet.Packet)
		out = append(out, decodedPacket{ms: r.ms, name: line.Name, raw: pk})
	}
	return out
}

// actorsOfType : runtime IDs des entités du type donné, d'après tous les AddActor de la session.
func actorsOfType(pks []decodedPacket, actorType string) map[uint64]bool {
	ids := map[uint64]bool{}
	for _, p := range pks {
		if a, ok := p.raw.(*packet.AddActor); ok && a.EntityType == actorType {
			ids[a.EntityRuntimeID] = true
		}
	}
	return ids
}

// entityOf : runtime ID d'entité porté par le paquet (champ EntityRuntimeID), s'il y en a un.
func entityOf(t any) (uint64, bool) {
	id, ok := lookup(t, []string{"EntityRuntimeID"})
	if !ok {
		return 0, false
	}
	v, ok := id.(uint64)
	return v, ok
}

// packetObservation : paquets de la fenêtre, filtrés, normalisés et réduits selon la spécification.
func packetObservation(c compareSpec, pks []decodedPacket, from, to uint64, n *normalizer) []any {
	var actors map[uint64]bool
	if c.ActorType != "" {
		actors = actorsOfType(pks, c.ActorType)
	}
	wanted := map[string]bool{}
	for _, p := range c.Packets {
		wanted[p] = true
	}
	var keep [][]string
	for _, f := range c.Fields {
		keep = append(keep, pathParts(f))
	}
	var items []any
	seen := map[string]int{}
	for _, p := range pks {
		if p.ms < from || p.ms > to || !wanted[p.name] || p.raw == nil {
			continue
		}
		raw := typedTree(reflect.ValueOf(p.raw))
		if actors != nil {
			if id, ok := entityOf(raw); !ok || !actors[id] {
				continue
			}
		}
		t := n.tree("", raw)
		match := true
		for path, want := range c.Where {
			got, ok := lookup(t, pathParts(path))
			if !ok || canonical(got) != canonical(want) {
				match = false
				break
			}
		}
		if !match || (c.Within != nil && !c.Within.contains(t)) {
			continue
		}
		if max, ok := c.Limit[p.name]; ok {
			if seen[p.name] >= max {
				continue
			}
			seen[p.name]++
		}
		if c.Names {
			items = append(items, p.name)
			continue
		}
		for _, ig := range c.Ignore {
			dropPath(t, pathParts(ig))
		}
		if len(keep) > 0 {
			t = keepPaths(t, keep)
		}
		if len(c.Packets) > 1 {
			t = map[string]any{p.name: t}
		}
		items = append(items, t)
	}
	switch c.Order {
	case "any":
		sort.SliceStable(items, func(i, j int) bool { return canonical(items[i]) < canonical(items[j]) })
	case "set":
		seen := map[string]bool{}
		var uniq []any
		for _, it := range items {
			if k := canonical(it); !seen[k] {
				seen[k] = true
				uniq = append(uniq, it)
			}
		}
		sort.SliceStable(uniq, func(i, j int) bool { return canonical(uniq[i]) < canonical(uniq[j]) })
		items = uniq
	case "first":
		if len(items) > 1 {
			items = items[:1]
		}
	case "last":
		if len(items) > 1 {
			items = items[len(items)-1:]
		}
	case "count":
		return []any{fmt.Sprintf("%d paquet(s)", len(items))}
	}
	return items
}

// rateObservation : pour chaque type de paquet, nombre par seconde et par entité distincte.
type rateValue struct {
	Name     string
	Count    int
	Entities int
	PerSec   float64
}

func rateObservation(c compareSpec, pks []decodedPacket, from, to uint64, n *normalizer) []rateValue {
	seconds := float64(to-from) / 1000
	var actors map[uint64]bool
	if c.ActorType != "" {
		actors = actorsOfType(pks, c.ActorType)
	}
	counts := map[string]int{}
	// Entités qui ont envoyé au moins un des paquets comptés : un mob resté immobile toute la fenêtre (ou
	// apparu loin du joueur) ne dilue pas la fréquence.
	movers := map[uint64]bool{}
	for _, p := range pks {
		if p.ms < from || p.ms > to || p.raw == nil || !slices.Contains(c.Packets, p.name) {
			continue
		}
		t := typedTree(reflect.ValueOf(p.raw))
		id, hasID := entityOf(t)
		if actors != nil && (!hasID || !actors[id]) {
			continue
		}
		nt := n.tree("", t)
		match := true
		for path, want := range c.Where {
			got, ok := lookup(nt, pathParts(path))
			if !ok || canonical(got) != canonical(want) {
				match = false
				break
			}
		}
		if !match {
			continue
		}
		counts[p.name]++
		if hasID {
			movers[id] = true
		}
	}
	var out []rateValue
	for _, name := range c.Packets {
		r := rateValue{Name: name, Count: counts[name], Entities: max(1, len(movers))}
		if seconds > 0 {
			r.PerSec = float64(r.Count) / seconds / float64(r.Entities)
		}
		out = append(out, r)
	}
	return out
}

func (r rateValue) String() string {
	return fmt.Sprintf("%s : %.2f/s par entité (%d paquets, %d entité(s))", r.Name, r.PerSec, r.Count, r.Entities)
}

// diffRates : écart relatif de fréquence au-delà de la tolérance.
func diffRates(ref, got []rateValue, tol float64) []string {
	var out []string
	for i := range ref {
		a, b := ref[i], got[i]
		if a.Count == 0 && b.Count == 0 {
			continue
		}
		hi := math.Max(a.PerSec, b.PerSec)
		if hi == 0 || math.Abs(a.PerSec-b.PerSec)/hi > tol {
			out = append(out, fmt.Sprintf("%s : BDS %.2f/s par entité (%d paquets, %d entités), mc-rs %.2f/s (%d paquets, %d entités)",
				a.Name, a.PerSec, a.Count, a.Entities, b.PerSec, b.Count, b.Entities))
		}
	}
	return out
}

// diffTrees compare deux observations ; les lignes disent « chemin : BDS = …, mc-rs = … ».
func diffTrees(a, b any, path string, out *[]string, tol float64) {
	switch x := a.(type) {
	case map[string]any:
		y, ok := b.(map[string]any)
		if !ok {
			*out = append(*out, fmt.Sprintf("%s : BDS = %s, mc-rs = %s", path, short(a), short(b)))
			return
		}
		keys := map[string]bool{}
		for k := range x {
			keys[k] = true
		}
		for k := range y {
			keys[k] = true
		}
		sorted := make([]string, 0, len(keys))
		for k := range keys {
			sorted = append(sorted, k)
		}
		sort.Strings(sorted)
		for _, k := range sorted {
			p := k
			if path != "" {
				p = path + "." + k
			}
			va, oka := x[k]
			vb, okb := y[k]
			switch {
			case !oka:
				*out = append(*out, fmt.Sprintf("%s : absent chez BDS, mc-rs = %s", p, short(vb)))
			case !okb:
				*out = append(*out, fmt.Sprintf("%s : absent chez mc-rs, BDS = %s", p, short(va)))
			default:
				diffTrees(va, vb, p, out, tol)
			}
		}
	case []any:
		y, ok := b.([]any)
		if !ok {
			*out = append(*out, fmt.Sprintf("%s : BDS = %s, mc-rs = %s", path, short(a), short(b)))
			return
		}
		if len(x) != len(y) {
			*out = append(*out, fmt.Sprintf("%s : %d élément(s) chez BDS, %d chez mc-rs", orRoot(path), len(x), len(y)))
		}
		for i := 0; i < min(len(x), len(y)); i++ {
			diffTrees(x[i], y[i], fmt.Sprintf("%s[%d]", path, i), out, tol)
		}
		if len(x) > len(y) {
			for i := len(y); i < len(x) && i < len(y)+3; i++ {
				*out = append(*out, fmt.Sprintf("%s[%d] : seulement chez BDS : %s", path, i, short(x[i])))
			}
		} else {
			for i := len(x); i < len(y) && i < len(x)+3; i++ {
				*out = append(*out, fmt.Sprintf("%s[%d] : seulement chez mc-rs : %s", path, i, short(y[i])))
			}
		}
	default:
		fa, oka := number(a)
		fb, okb := number(b)
		if oka && okb {
			if math.Abs(fa-fb) > tol {
				*out = append(*out, fmt.Sprintf("%s : BDS = %s, mc-rs = %s", orRoot(path), short(a), short(b)))
			}
			return
		}
		if canonical(a) != canonical(b) {
			*out = append(*out, fmt.Sprintf("%s : BDS = %s, mc-rs = %s", orRoot(path), short(a), short(b)))
		}
	}
}

func orRoot(p string) string {
	if p == "" {
		return "(liste)"
	}
	return p
}

func number(v any) (float64, bool) {
	switch x := v.(type) {
	case float64:
		return x, true
	case float32:
		return float64(x), true
	case int64:
		return float64(x), true
	case uint64:
		return float64(x), true
	case int:
		return float64(x), true
	}
	return 0, false
}

func short(v any) string {
	s := canonical(v)
	if r := []rune(s); len(r) > 200 {
		return string(r[:200]) + fmt.Sprintf("… (%d car.)", len(r))
	}
	return s
}

// diffSequence compare deux suites de noms par plus longue sous-suite commune : chaque nom manquant ou en
// trop est signalé avec le nom qui le précède dans la suite de BDS.
func diffSequence(a, b []any) []string {
	n, m := len(a), len(b)
	lcs := make([][]int, n+1)
	for i := range lcs {
		lcs[i] = make([]int, m+1)
	}
	for i := n - 1; i >= 0; i-- {
		for j := m - 1; j >= 0; j-- {
			if canonical(a[i]) == canonical(b[j]) {
				lcs[i][j] = lcs[i+1][j+1] + 1
			} else {
				lcs[i][j] = max(lcs[i+1][j], lcs[i][j+1])
			}
		}
	}
	var out []string
	prev := "(début)"
	i, j := 0, 0
	for i < n || j < m {
		switch {
		case i < n && j < m && canonical(a[i]) == canonical(b[j]):
			prev = fmt.Sprint(a[i])
			i++
			j++
		case j < m && (i == n || lcs[i][j+1] >= lcs[i+1][j]):
			out = append(out, fmt.Sprintf("en trop chez mc-rs : %v (après %s)", b[j], prev))
			j++
		default:
			out = append(out, fmt.Sprintf("absent de mc-rs : %v (après %s)", a[i], prev))
			prev = fmt.Sprint(a[i])
			i++
		}
	}
	return out
}

// contains : le champ Position du paquet (bloc, ou position en flottants) est dans la région.
func (r *region) contains(t any) bool {
	v, ok := lookup(t, pathParts("Position"))
	if !ok {
		return false
	}
	list, ok := v.([]any)
	if !ok || len(list) != 3 {
		return false
	}
	for i, c := range list {
		f, ok := number(c)
		if !ok {
			return false
		}
		b := int32(math.Floor(f))
		if b < r.From[i] || b > r.To[i] {
			return false
		}
	}
	return true
}
