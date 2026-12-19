package main

import (
	"encoding/json"
	"fmt"
	"math"
	"reflect"
	"slices"
	"sort"
	"strconv"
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
	// bot : identifiants du joueur des sessions précédentes (reconnexion, parity_survival.go).
	bot *botSession
}

func newNormalizer(b *botSession, pal *blockPalette) *normalizer {
	return &normalizer{selfRuntime: b.selfRuntime, selfUnique: b.selfUnique, name: b.name, xuid: b.xuid,
		identity: b.identity, hashes: b.hashes, palette: pal, bot: b}
}

// Clés dont la valeur est un identifiant d'entité.
func isEntityKey(k string) bool {
	switch k {
	case "PlayerUniqueID", "TargetActorID", "OwnerID", "RiderID", "TargetRuntimeID", "SourceActorID",
		"ActorUniqueID", "ActorRuntimeID", "InteractedEntityID":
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
	case key == "SyncedUpdateEntityUniqueID":
		// Sans entité liée (SyncedUpdateType 0), la valeur est une constante du serveur, gardée telle quelle.
		if x, ok := v.(uint64); ok && (x == 0 || x == ^uint64(0)) {
			return v
		}
		return "$entity"
	case isEntityKey(key):
		// The bot's unique ID ($self) and runtime ID ($self_runtime) stay apart, each recognised only in a field of
		// its kind: a server that names the player by its runtime ID in a unique ID field (UpdatePlayerGameType of
		// /gamemode, ignored by the real client) no longer looks like BDS.
		runtime := strings.Contains(key, "Runtime")
		var id int64
		switch x := v.(type) {
		case int64:
			id = x
		case uint64:
			id = int64(x)
		default:
			return v
		}
		if id == 0 {
			return int64(0)
		}
		if runtime && (uint64(id) == n.selfRuntime || n.bot.isFormerRuntime(uint64(id))) {
			return "$self_runtime"
		}
		if !runtime && (id == n.selfUnique || n.bot.isFormerUnique(id)) {
			return "$self"
		}
		return "$entity"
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

// zeroStateStack : côté mc-rs (palette en index), l'état 0 est un vrai bloc (la terre cuite cyan). Une pile de cet
// objet porte BlockRuntimeID 0, que value prend pour « pas de bloc » ; rend alors le nom de l'état, vide sinon.
func (n *normalizer) zeroStateStack(x map[string]any) string {
	if n.hashes || n.palette == nil || n.bot == nil || x["BlockRuntimeID"] != int64(0) {
		return ""
	}
	itemType, ok := x["ItemType"].(map[string]any)
	if !ok {
		return ""
	}
	id, ok := itemType["NetworkID"].(int64)
	if !ok {
		return ""
	}
	state := n.palette.blockState(0, false)
	if name := n.bot.itemNames[int32(id)]; name == "" || name != strings.SplitN(state, "[", 2)[0] {
		return ""
	}
	return state
}

func (n *normalizer) tree(key string, v any) any {
	switch x := v.(type) {
	case map[string]any:
		out := make(map[string]any, len(x))
		zeroState := n.zeroStateStack(x)
		for k, e := range x {
			if k == "BlockRuntimeID" && zeroState != "" {
				out[k] = zeroState
				continue
			}
			if k == "LockedForEditingBy" {
				out[k] = n.nbtEntityID(e)
				continue
			}
			// Coffre-fort (BDS 1.26.70.3) : joueurs reliés par identifiant d'exécution, et objet montré tiré au
			// hasard dans la table du butin, comparé présent ou absent.
			if k == "connected_players" {
				out[k] = n.nbtRuntimeIDs(e)
				continue
			}
			if k == "display_item" {
				out[k] = displayedItem(e)
				continue
			}
			// Camera attached to an entity (CameraInstruction): the entity's unique ID, inside an optional.
			if m, ok := e.(map[string]any); ok && k == "AttachToEntity" {
				attached := make(map[string]any, len(m))
				for mk, mv := range m {
					if mk == "val" {
						attached[mk] = n.value("ActorUniqueID", mv)
					} else {
						attached[mk] = n.tree(mk, mv)
					}
				}
				out[k] = attached
				continue
			}
			// Sons de bloc (pose, casse, coup, clic) : ExtraData porte l'état du bloc, en index de palette chez mc-rs et
			// en empreinte chez BDS.
			if k == "ExtraData" && blockSound(x["SoundType"]) && e != int64(-1) {
				out[k] = n.value("NewBlockRuntimeID", e)
				continue
			}
			// Particules de destruction (2001) et de fissure (3603 + face) : EventData porte l'état du bloc.
			if k == "EventData" && blockLevelEvent(x["EventType"]) {
				out[k] = n.value("NewBlockRuntimeID", e)
				continue
			}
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

// blockLevelEvent : LevelEvent dont EventData est un état de bloc.
func blockLevelEvent(t any) bool {
	f, ok := number(t)
	return ok && (f == 2001 || f == 2021 || (f >= 3603 && f <= 3608))
}

// blockSound : son de LevelSoundEvent dont ExtraData est un état de bloc (-1 : sans bloc). Étagère (BDS 1.26.70.3) :
// objet posé ou repris, échange simple ou avec la barre, alimentation, avec l'état d'avant le changement.
// Générateur d'épreuve : objet éjecté, avec l'état du générateur.
// Opening and closing a chest, ender chest, shulker box or barrel: the state of the block (suite postes).
func blockSound(t any) bool {
	switch t {
	case "place", "break", "hit", "item.use.on", "place_item", "single_swap", "multi_swap", "activate", "deactivate",
		"trial_spawner.eject_item", "chest.open", "chest.closed", "enderchest.open", "enderchest.closed",
		"shulkerbox.open", "shulkerbox.closed", "block.barrel.open", "block.barrel.close":
		return true
	}
	return false
}

// nbtEntityID normalise un identifiant d'entité rangé dans une NBT (tag long, `LockedForEditingBy` d'un panneau) ;
// -1, « personne », reste tel quel.
func (n *normalizer) nbtEntityID(v any) any {
	m, ok := v.(map[string]any)
	if !ok {
		return n.value("ActorUniqueID", v)
	}
	out := make(map[string]any, len(m))
	for k, e := range m {
		if x, ok := e.(int64); ok && x != -1 {
			out[k] = n.value("ActorUniqueID", x)
		} else {
			out[k] = e
		}
	}
	return out
}

// nbtRuntimeIDs normalise une liste NBT d'identifiants d'exécution (`{"list": [{"long": id}]}`).
func (n *normalizer) nbtRuntimeIDs(v any) any {
	m, ok := v.(map[string]any)
	if !ok {
		return v
	}
	list, ok := m["list"].([]any)
	if !ok {
		return v
	}
	ids := make([]any, len(list))
	for i, e := range list {
		if t, ok := e.(map[string]any); ok {
			if x, ok := t["long"].(int64); ok {
				ids[i] = map[string]any{"long": n.value("ActorRuntimeID", uint64(x))}
				continue
			}
		}
		ids[i] = e
	}
	return map[string]any{"list": ids}
}

// displayedItem : « $item » pour un objet montré, « $empty » pour l'objet vide (nom vide).
func displayedItem(v any) any {
	m, ok := v.(map[string]any)
	if !ok {
		return v
	}
	c, _ := m["compound"].(map[string]any)
	name, _ := c["Name"].(map[string]any)
	if s, _ := name["string"].(string); s != "" {
		return "$item"
	}
	return "$empty"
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

// maskPath efface les bits `bits` de l'entier au bout du chemin.
func maskPath(v any, parts []string, bits int64) {
	// Liste traversée : le masque vaut pour chaque élément (`Overloads.Parameters.Type`).
	if l, ok := v.([]any); ok {
		for _, e := range l {
			maskPath(e, parts, bits)
		}
		return
	}
	m, ok := v.(map[string]any)
	if !ok || len(parts) == 0 {
		return
	}
	e, ok := m[parts[0]]
	if !ok {
		return
	}
	if len(parts) > 1 {
		maskPath(e, parts[1:], bits)
		return
	}
	switch x := e.(type) {
	case int64:
		m[parts[0]] = x &^ bits
	case float64:
		m[parts[0]] = float64(int64(x) &^ bits)
	}
}

// keepPaths ne garde que les chemins donnés (les listes sont traversées).
func keepPaths(v any, paths [][]string) any {
	m, ok := v.(map[string]any)
	if !ok {
		if l, ok := v.([]any); ok {
			// Dans une liste, le segment `*` (ou l'indice) désigne l'élément et est consommé ici ; un autre
			// segment traverse la liste et s'applique à chaque élément.
			out := make([]any, len(l))
			for i, e := range l {
				var sub [][]string
				whole := false
				for _, p := range paths {
					_, numeric := strconv.Atoi(p[0])
					switch {
					case p[0] != "*" && p[0] != strconv.Itoa(i):
						if numeric != nil {
							sub = append(sub, p)
						}
					case len(p) == 1:
						whole = true
					default:
						sub = append(sub, p[1:])
					}
				}
				switch {
				case whole:
					out[i] = e
				case len(sub) > 0:
					out[i] = keepPaths(e, sub)
				default:
					out[i] = map[string]any{}
				}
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

// lookup lit un chemin simple (sans `*`) ; un nombre indexe une liste (`Content.1.Stack.Count`).
func lookup(v any, parts []string) (any, bool) {
	for _, p := range parts {
		switch x := v.(type) {
		case map[string]any:
			var ok bool
			if v, ok = x[p]; !ok {
				return nil, false
			}
		case []any:
			i, err := strconv.Atoi(p)
			if err != nil || i < 0 || i >= len(x) {
				return nil, false
			}
			v = x[i]
		default:
			return nil, false
		}
	}
	return v, true
}

func canonical(v any) string {
	b, _ := json.Marshal(v)
	return string(b)
}

// lessValue ordonne deux valeurs normalisées en comparant les nombres par leur valeur, pour que les listes
// `any` et `set` comparées à tolérance s'apparient : triés en texte, `-0` passe avant `-0.5` et `0.006` après,
// d'où trois flèches d'arbalète mal appariées quand le tir de BDS dévie de quelques millièmes.
func lessValue(a, b any) bool {
	switch x := a.(type) {
	case float64:
		if y, ok := b.(float64); ok {
			return x < y
		}
	case []any:
		if y, ok := b.([]any); ok {
			for i := 0; i < len(x) && i < len(y); i++ {
				if lessValue(x[i], y[i]) {
					return true
				}
				if lessValue(y[i], x[i]) {
					return false
				}
			}
			return len(x) < len(y)
		}
	case map[string]any:
		if y, ok := b.(map[string]any); ok {
			keys := make([]string, 0, len(x)+len(y))
			for k := range x {
				keys = append(keys, k)
			}
			for k := range y {
				if _, dup := x[k]; !dup {
					keys = append(keys, k)
				}
			}
			sort.Strings(keys)
			for _, k := range keys {
				xv, xok := x[k]
				yv, yok := y[k]
				if xok != yok {
					return !xok
				}
				if lessValue(xv, yv) {
					return true
				}
				if lessValue(yv, xv) {
					return false
				}
			}
			return false
		}
	}
	return canonical(a) < canonical(b)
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
		switch a := p.raw.(type) {
		case *packet.AddActor:
			if a.EntityType == actorType {
				ids[a.EntityRuntimeID] = true
			}
		case *packet.AddItemActor:
			// Les objets au sol arrivent par AddItemActor, sans type : `minecraft:item` les désigne.
			if actorType == "minecraft:item" {
				ids[a.EntityRuntimeID] = true
			}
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

// nearAny: a time within `gap` milliseconds of one of the anchors.
func nearAny(ms uint64, anchors []uint64, gap uint64) bool {
	for _, a := range anchors {
		if ms+gap >= a && ms <= a+gap {
			return true
		}
	}
	return false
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
	var anchors []uint64
	if len(c.Near) > 0 {
		near := map[string]bool{}
		for _, name := range c.Near {
			near[name] = true
		}
		for _, p := range pks {
			if p.ms >= from && p.ms <= to && near[p.name] {
				anchors = append(anchors, p.ms)
			}
		}
	}
	var items []any
	for _, p := range pks {
		if p.ms < from || p.ms > to || !wanted[p.name] || p.raw == nil {
			continue
		}
		if len(c.Near) > 0 && !nearAny(p.ms, anchors, 100) {
			continue
		}
		raw := typedTree(reflect.ValueOf(p.raw))
		if actors != nil {
			if id, ok := entityOf(raw); !ok || !actors[id] {
				continue
			}
		}
		t := n.tree("", raw)
		if hostLoadNotice(p.name, t) {
			continue
		}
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
		if c.Names {
			items = append(items, p.name)
			continue
		}
		elems := []any{t}
		if c.Each != "" {
			l, _ := lookup(t, pathParts(c.Each))
			elems, _ = l.([]any)
		}
		for _, e := range elems {
			for _, ig := range c.Ignore {
				dropPath(e, pathParts(ig))
			}
			if c.Present && !allPresent(e, keep) {
				continue
			}
			for path, bits := range c.Mask {
				maskPath(e, pathParts(path), bits)
			}
			applyInputTicks(e, c.InputTick, p.ms, n)
			if len(keep) > 0 {
				e = keepPaths(e, keep)
			}
			for path, bits := range c.Bits {
				maskBits(e, pathParts(path), bits)
			}
			if len(c.Packets) > 1 {
				e = map[string]any{p.name: e}
			}
			items = append(items, e)
		}
	}
	if c.Collapse {
		var runs []any
		for i, it := range items {
			if i == 0 || canonical(it) != canonical(items[i-1]) {
				runs = append(runs, it)
			}
		}
		items = runs
	}
	switch c.Order {
	case "any":
		sort.SliceStable(items, func(i, j int) bool { return lessValue(items[i], items[j]) })
	case "set", "superset":
		seen := map[string]bool{}
		var uniq []any
		for _, it := range items {
			if k := canonical(it); !seen[k] {
				seen[k] = true
				uniq = append(uniq, it)
			}
		}
		sort.SliceStable(uniq, func(i, j int) bool { return lessValue(uniq[i], uniq[j]) })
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
		// Avec une tolérance, le nombre se compare à cette tolérance près (cadence tirée au hasard des deux côtés).
		if c.Tolerance != nil {
			return []any{float64(len(items))}
		}
		return []any{fmt.Sprintf("%d paquet(s)", len(items))}
	case "sum":
		total := 0.0
		for _, it := range items {
			total += sumNumbers(it)
		}
		return []any{total}
	}
	return items
}

// hostLoadNotice reconnaît l'avertissement que BDS envoie quand ses ticks prennent du retard
// (`multiplayer.serverPerformanceWarning`). Il dépend de la charge de la machine pendant la passe (deux serveurs joués
// ensemble, autres bancs), pas du jeu : il n'entre dans aucune comparaison.
func hostLoadNotice(name string, t any) bool {
	if name != "Text" {
		return false
	}
	msg, _ := lookup(t, []string{"Message"})
	return msg == "multiplayer.serverPerformanceWarning"
}

// sumNumbers : somme des nombres d'une valeur (champs gardés par Fields), pour l'ordre `sum`.
func sumNumbers(v any) float64 {
	switch x := v.(type) {
	case map[string]any:
		t := 0.0
		for _, e := range x {
			t += sumNumbers(e)
		}
		return t
	case []any:
		t := 0.0
		for _, e := range x {
			t += sumNumbers(e)
		}
		return t
	}
	if f, ok := number(v); ok {
		return f
	}
	return 0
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

// diffSet compare deux ensembles de valeurs distinctes : chaque valeur d'un seul côté est signalée.
func diffSet(a, b []any) []string {
	inB := map[string]bool{}
	for _, v := range b {
		inB[canonical(v)] = true
	}
	inA := map[string]bool{}
	var out []string
	for _, v := range a {
		k := canonical(v)
		inA[k] = true
		if !inB[k] {
			out = append(out, "seulement chez BDS : "+short(v))
		}
	}
	for _, v := range b {
		if !inA[canonical(v)] {
			out = append(out, "seulement chez mc-rs : "+short(v))
		}
	}
	if len(a) != len(b) && len(out) > 0 {
		out = append([]string{fmt.Sprintf("%d valeur(s) chez BDS, %d chez mc-rs", len(a), len(b))}, out...)
	}
	return out
}

// diffSequence compare deux suites de noms par plus longue sous-suite commune : chaque nom manquant ou en
// trop est signalé avec le nom qui le précède dans la suite de BDS.
// diffSuperset : valeurs de BDS absentes de mc-rs (écarts). Les valeurs propres à mc-rs, voulues (commandes
// ajoutées par mc-rs), sont rendues à part par `additions`, comme notes du rapport.
func diffSuperset(a, b []any) []string {
	inB := map[string]bool{}
	for _, v := range b {
		inB[canonical(v)] = true
	}
	var out []string
	for _, v := range a {
		if !inB[canonical(v)] {
			out = append(out, "seulement chez BDS : "+short(v))
		}
	}
	return out
}

// additions : valeurs de mc-rs absentes de BDS, pour l'ordre `superset`.
func additions(a, b []any) []string {
	inA := map[string]bool{}
	for _, v := range a {
		inA[canonical(v)] = true
	}
	var out []string
	for _, v := range b {
		if !inA[canonical(v)] {
			out = append(out, short(v))
		}
	}
	return out
}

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

// allPresent : tous les chemins gardés existent dans la valeur.
func allPresent(t any, keep [][]string) bool {
	for _, k := range keep {
		if _, ok := lookup(t, k); !ok {
			return false
		}
	}
	return true
}

// maskBits remplace l'entier au chemin par la liste des bits demandés qui y sont levés.
func maskBits(t any, path []string, bits []int) {
	if len(path) == 0 {
		return
	}
	parent := t
	if len(path) > 1 {
		var ok bool
		if parent, ok = lookup(t, path[:len(path)-1]); !ok {
			return
		}
	}
	m, ok := parent.(map[string]any)
	if !ok {
		return
	}
	key := path[len(path)-1]
	v, ok := m[key]
	if !ok {
		return
	}
	var n uint64
	switch x := v.(type) {
	case int64:
		n = uint64(x)
	case uint64:
		n = x
	case float64:
		n = uint64(int64(x))
	case int:
		n = uint64(x)
	case int32:
		n = uint64(x)
	default:
		return
	}
	set := []any{}
	for _, b := range bits {
		if n&(1<<uint(b)) != 0 {
			set = append(set, int64(b))
		}
	}
	m[key] = set
}
