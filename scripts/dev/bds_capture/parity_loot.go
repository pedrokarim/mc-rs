package main

// Tables de butin tirées en masse (`"loot"` d'une étape et d'une comparaison, suite `butin`).
//
// L'étape envoie `/loot spawn X Y Z loot "<table>"` une fois par tirage, chaque tirage dans sa case d'une grille
// au-dessus du joueur (pas de lootSpacing blocs) : les objets d'un tirage se reconnaissent à leur point
// d'apparition. L'étape envoie les demandes sans attendre chaque réponse, lootInFlight au plus en attente.
//
// La comparaison résume chaque tirage par des marques (objet tiré, enchantement, clés NBT, point de départ) et
// des mesures (nombre d'objets d'une pile, niveau d'un enchantement, usure, piles par tirage), puis compare les
// deux serveurs marque par marque : le nombre de tirages qui portent la marque par un test binomial exact, la
// moyenne d'une mesure par un test de Welch. Un écart n'est signalé qu'en dessous d'une probabilité de
// lootAlpha sous l'hypothèse d'un même tirage des deux côtés : avec quelques milliers de marques sur toute la
// suite, moins d'une fausse alerte attendue.

import (
	"fmt"
	"math"
	"reflect"
	"slices"
	"sort"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/sandertv/gophertunnel/minecraft/nbt"
	"github.com/sandertv/gophertunnel/minecraft/protocol"
	"github.com/sandertv/gophertunnel/minecraft/protocol/packet"
)

const (
	lootSpacing = 2
	lootSide    = 24
	// Demandes de commande envoyées sans réponse, au plus.
	lootInFlight = 20
	lootAlpha    = 1e-4
	// Seuil du test de Welch (|t|), proche d'une probabilité de 1e-5 en loi normale.
	lootWelch = 4.4
)

// lootStep : tirages d'une table, cases de la grille à partir d'Origin (coin), pas de lootSpacing.
type lootStep struct {
	Table  string   `json:"table"`
	Draws  int      `json:"draws"`
	Origin [3]int32 `json:"origin"`
}

// lootSpec : grille d'une étape `loot` à relire, ou, avec Trades, les écrans d'échange ouverts pendant le harnais
// (un tirage par UpdateTrade : toutes les offres d'un villageois, voir tradeObservation).
type lootSpec struct {
	Draws  int      `json:"draws"`
	Origin [3]int32 `json:"origin"`
	Trades bool     `json:"trades"`
}

// lootCell : coin de la case du tirage i ; la commande vise (coin + 0,25) sur les trois axes, pour distinguer un
// départ arrondi au bloc d'un départ décalé d'un demi-bloc.
func lootCell(origin [3]int32, i int) (int32, int32) {
	return origin[0] + int32(i%lootSide)*lootSpacing, origin[2] + int32(i/lootSide)*lootSpacing
}

func (b *botSession) lootDraws(st lootStep, id uuid.UUID) string {
	if st.Draws > lootSide*lootSide {
		return fmt.Sprintf("loot : %d tirages, la grille en porte %d", st.Draws, lootSide*lootSide)
	}
	for len(b.responses) > 0 {
		<-b.responses
	}
	// Envoi réglé sur les réponses : BDS ne traite qu'une partie des demandes reçues pendant un tick, et des
	// tirages traités après la fin du harnais tomberaient dans la fenêtre du suivant.
	answered := 0
	wait := func(until int, timeout time.Duration) bool {
		deadline := time.After(timeout)
		for answered < until {
			select {
			case isOutput := <-b.responses:
				if isOutput {
					answered++
				}
			case <-deadline:
				return false
			}
		}
		return true
	}
	for i := range st.Draws {
		if !wait(i-lootInFlight, 10*time.Second) {
			return fmt.Sprintf("loot : %d réponses sur %d tirages envoyés", answered, i)
		}
		x, z := lootCell(st.Origin, i)
		b.conn.WritePacket(&packet.CommandRequest{
			CommandLine:   fmt.Sprintf("loot spawn %.2f %.2f %.2f loot \"%s\"", float64(x)+0.25, float64(st.Origin[1])+0.25, float64(z)+0.25, st.Table),
			CommandOrigin: protocol.CommandOrigin{Origin: protocol.CommandOriginPlayer, UUID: id},
			Version:       "latest",
		})
	}
	if !wait(st.Draws, 20*time.Second) {
		return fmt.Sprintf("loot : %d réponses sur %d tirages", answered, st.Draws)
	}
	return ""
}

// lootDraw : marques et mesures d'un tirage.
type lootDraw struct {
	marks    map[string]bool
	measures map[string][]float64
}

func lootObservation(c compareSpec, pks []decodedPacket, from, to uint64, n *normalizer) []lootDraw {
	spec := c.Loot
	if spec.Trades {
		return tradeObservation(pks, from, to)
	}
	draws := make([]lootDraw, spec.Draws)
	for i := range draws {
		draws[i] = lootDraw{marks: map[string]bool{}, measures: map[string][]float64{}}
	}
	for _, p := range pks {
		if p.ms < from || p.ms > to || p.raw == nil || p.name != "AddItemActor" {
			continue
		}
		t := n.tree("", typedTree(reflect.ValueOf(p.raw)))
		v, _ := lookup(t, pathParts("Position"))
		pos, ok := vec3(v)
		if !ok {
			continue
		}
		// Case du tirage : le point d'apparition peut s'écarter d'un demi-bloc du point visé.
		gx := int(math.Floor((pos[0] - float64(spec.Origin[0]) + 0.5) / lootSpacing))
		gz := int(math.Floor((pos[2] - float64(spec.Origin[2]) + 0.5) / lootSpacing))
		i := gz*lootSide + gx
		if gx < 0 || gx >= lootSide || gz < 0 || i >= spec.Draws || math.Abs(pos[1]-float64(spec.Origin[1])) > 2 {
			continue
		}
		x, z := lootCell(spec.Origin, i)
		d := draws[i]
		d.marks[fmt.Sprintf("départ (%+.3f ; %+.3f ; %+.3f)", pos[0]-float64(x)-0.25, pos[1]-float64(spec.Origin[1])-0.25, pos[2]-float64(z)-0.25)] = true
		w, _ := lookup(t, pathParts("Velocity"))
		vel, _ := vec3(w)
		d.marks["élan "+dropMotion(vel)] = true
		key := lootItemKey(t, n)
		d.marks["objet "+key] = true
		d.measures["piles"] = append(d.measures["piles"], 1)
		count, _ := lookup(t, pathParts("Item.Stack.Count"))
		if f, ok := number(count); ok {
			d.measures["nombre "+key] = append(d.measures["nombre "+key], f)
		}
		nbt, _ := lookup(t, pathParts("Item.Stack.NBTData"))
		tags := lootCompound(nbt)
		var keys []string
		for k := range tags {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		if len(keys) > 0 {
			d.marks[fmt.Sprintf("NBT %s : %s", key, strings.Join(keys, ", "))] = true
		}
		if f, ok := nbtNumber(tags["Damage"]); ok {
			d.measures["usure "+key] = append(d.measures["usure "+key], f)
		}
		if list, ok := tags["ench"].([]any); ok {
			for _, e := range list {
				ench := lootCompound(e)
				id, _ := nbtNumber(ench["id"])
				lvl, _ := nbtNumber(ench["lvl"])
				which := fmt.Sprintf("%s %d", key, int(id))
				d.marks["enchantement "+which] = true
				d.measures["niveau "+which] = append(d.measures["niveau "+which], lvl)
			}
		}
	}
	// Piles par tirage : une mesure par tirage, zéro compris.
	for i := range draws {
		stacks := float64(len(draws[i].measures["piles"]))
		draws[i].measures["piles"] = []float64{stacks}
	}
	return draws
}

// lootItemKey : nom de l'objet, avec sa valeur de données quand elle n'est pas nulle.
func lootItemKey(t any, n *normalizer) string {
	id, _ := lookup(t, pathParts("Item.Stack.ItemType.NetworkID"))
	meta, _ := lookup(t, pathParts("Item.Stack.ItemType.MetadataValue"))
	f, _ := number(id)
	name := fmt.Sprint(int(f))
	if n != nil && n.bot != nil {
		if s, ok := n.bot.itemNames[int32(f)]; ok {
			name = s
		}
	}
	if m, ok := number(meta); ok && m != 0 {
		name += fmt.Sprintf(":%d", int(m))
	}
	return name
}

// lootCompound : contenu d'un NBT normalisé (`{"compound": {…}}` ou la table elle-même).
func lootCompound(v any) map[string]any {
	m, ok := v.(map[string]any)
	if !ok {
		return nil
	}
	if inner, ok := m["compound"].(map[string]any); ok && len(m) == 1 {
		return inner
	}
	return m
}

// diffLoot : marques et mesures dont l'écart entre les deux serveurs est improbable sous un même tirage.
func diffLoot(ref, got []lootDraw) []string {
	return diffDraws(ref, got, lootAlpha, 3, func(float64) float64 { return lootWelch })
}

// diffDraws: the comparison of diffLoot under the threshold alpha (marks) and threshold (measures, from
// the degrees of freedom), for the measures that have minValues values on each side.
func diffDraws(ref, got []lootDraw, alpha float64, minValues int, threshold func(df float64) float64) []string {
	type tally struct {
		draws  [2]int
		values [2][]float64
	}
	all := map[string]*tally{}
	get := func(k string) *tally {
		if all[k] == nil {
			all[k] = &tally{}
		}
		return all[k]
	}
	for side, draws := range [][]lootDraw{ref, got} {
		for _, d := range draws {
			for m := range d.marks {
				get(m).draws[side]++
			}
			for m, vs := range d.measures {
				t := get("~" + m)
				t.values[side] = append(t.values[side], vs...)
			}
		}
	}
	keys := make([]string, 0, len(all))
	for k := range all {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	n1, n2 := len(ref), len(got)
	var out []string
	for _, k := range keys {
		t := all[k]
		if !strings.HasPrefix(k, "~") {
			if p := binomialTwoSided(t.draws[0], t.draws[0]+t.draws[1], float64(n1)/float64(n1+n2)); p < alpha {
				out = append(out, fmt.Sprintf("%s : BDS %d tirages sur %d, mc-rs %d sur %d (p = %.1e)", k, t.draws[0], n1, t.draws[1], n2, p))
			}
			continue
		}
		a, b := t.values[0], t.values[1]
		if len(a) == 0 || len(b) == 0 {
			// Objet tiré d'un seul côté : la marque `objet` le dit déjà.
			continue
		}
		ma, va := meanVar(a)
		mb, vb := meanVar(b)
		// Moins de trois valeurs d'un côté ne disent ni la moyenne ni si la mesure est constante : le niveau d'un
		// enchantement tiré une ou deux fois différait par hasard (bibliothécaire, forgeron d'armes, 16 décembre).
		// L'apparition naturelle, aux tests bien plus nombreux, en demande davantage (minValues).
		differs := false
		switch {
		case len(a) < minValues || len(b) < minValues:
		case va == 0 && vb == 0:
			differs = ma != mb
		default:
			ea, eb := va/float64(len(a)), vb/float64(len(b))
			df := (ea + eb) * (ea + eb) / (ea*ea/float64(len(a)-1) + eb*eb/float64(len(b)-1))
			differs = math.Abs(ma-mb)/math.Sqrt(ea+eb) > threshold(df)
		}
		if differs {
			out = append(out, fmt.Sprintf("%s : moyenne BDS %.3g (%d valeurs, de %g à %g), mc-rs %.3g (%d valeurs, de %g à %g)",
				k[1:], ma, len(a), minOf(a), maxOf(a), mb, len(b), minOf(b), maxOf(b)))
		}
	}
	return out
}

func meanVar(v []float64) (float64, float64) {
	s := 0.0
	for _, x := range v {
		s += x
	}
	m := s / float64(len(v))
	if len(v) < 2 {
		return m, 0
	}
	q := 0.0
	for _, x := range v {
		q += (x - m) * (x - m)
	}
	return m, q / float64(len(v)-1)
}

func minOf(v []float64) float64 {
	m := v[0]
	for _, x := range v {
		m = math.Min(m, x)
	}
	return m
}

func maxOf(v []float64) float64 {
	m := v[0]
	for _, x := range v {
		m = math.Max(m, x)
	}
	return m
}

// binomialTwoSided : probabilité, sous une loi binomiale (n, p), d'une issue au plus aussi probable que k.
func binomialTwoSided(k, n int, p float64) float64 {
	if n == 0 {
		return 1
	}
	logPmf := func(i int) float64 {
		a, _ := math.Lgamma(float64(n + 1))
		b, _ := math.Lgamma(float64(i + 1))
		c, _ := math.Lgamma(float64(n - i + 1))
		return a - b - c + float64(i)*math.Log(p) + float64(n-i)*math.Log1p(-p)
	}
	observed := logPmf(k)
	total := 0.0
	for i := 0; i <= n; i++ {
		if l := logPmf(i); l <= observed+1e-9 {
			total += math.Exp(l)
		}
	}
	return math.Min(1, total)
}

// tradeObservation : un tirage par écran d'échange (UpdateTrade), avec ses offres. Marques : chaque offre
// (niveau, objets demandés et vendu), ses enchantements, ses conditions (utilisations, expérience, multiplicateur) ;
// mesures : prix (premier objet demandé), nombre vendu, niveau d'enchantement, prix d'un livre enchanté selon le
// niveau de son enchantement.
func tradeObservation(pks []decodedPacket, from, to uint64) []lootDraw {
	var draws []lootDraw
	for _, p := range pks {
		pk, ok := p.raw.(*packet.UpdateTrade)
		if p.ms < from || p.ms > to || !ok {
			continue
		}
		var offers map[string]any
		if err := nbt.UnmarshalEncoding(pk.SerialisedOffers, &offers, nbt.NetworkLittleEndian); err != nil {
			continue
		}
		d := lootDraw{marks: map[string]bool{}, measures: map[string][]float64{}}
		if req, ok := offers["TierExpRequirements"]; ok {
			d.marks[fmt.Sprintf("paliers d'expérience %v", req)] = true
		}
		recipes, _ := offers["Recipes"].([]any)
		d.measures["offres"] = []float64{float64(len(recipes))}
		for _, r := range recipes {
			m, _ := r.(map[string]any)
			tier, _ := nbtNumber(m["tier"])
			a, b, sell := tradeItem(m["buyA"]), tradeItem(m["buyB"]), tradeItem(m["sell"])
			offer := fmt.Sprintf("niveau %d : %s", int(tier), a.name)
			if b.name != "" {
				offer += fmt.Sprintf(" + %s ×%d", b.name, b.count)
			}
			offer += " → " + sell.name
			d.marks["offre "+offer] = true
			d.marks[fmt.Sprintf("conditions %s : %d utilisations, expérience %v, multiplicateurs %v/%v, récompense %v",
				offer, intOf(m["maxUses"]), m["traderExp"], m["priceMultiplierA"], m["priceMultiplierB"], m["rewardExp"])] = true
			d.measures["prix "+offer] = append(d.measures["prix "+offer], float64(a.count))
			d.measures["nombre "+offer] = append(d.measures["nombre "+offer], float64(sell.count))
			for _, e := range sell.ench {
				d.marks[fmt.Sprintf("enchantement %s %d", offer, e[0])] = true
				d.measures[fmt.Sprintf("niveau %s %d", offer, e[0])] = append(d.measures[fmt.Sprintf("niveau %s %d", offer, e[0])], float64(e[1]))
				if sell.name == "minecraft:enchanted_book" && len(sell.ench) == 1 {
					key := fmt.Sprintf("prix du livre au niveau %d", e[1])
					d.measures[key] = append(d.measures[key], float64(a.count))
				}
			}
		}
		draws = append(draws, d)
	}
	return draws
}

type tradeStack struct {
	name  string
	count int
	ench  [][2]int
}

func intOf(v any) int {
	f, _ := nbtNumber(v)
	return int(f)
}

// nbtNumber : nombre d'une valeur NBT décodée (entiers de toutes tailles) ou d'un arbre normalisé.
func nbtNumber(v any) (float64, bool) {
	switch x := v.(type) {
	case int8:
		return float64(x), true
	case uint8:
		return float64(x), true
	case int16:
		return float64(x), true
	case int32:
		return float64(x), true
	}
	return number(v)
}

// tradeItem lit un objet d'offre (`Name`, `Count`, `tag.ench`).
func tradeItem(v any) tradeStack {
	m, ok := v.(map[string]any)
	if !ok {
		return tradeStack{}
	}
	name, _ := m["Name"].(string)
	out := tradeStack{name: name, count: intOf(m["Count"])}
	if tag, ok := m["tag"].(map[string]any); ok {
		list, _ := tag["ench"].([]any)
		for _, e := range list {
			em, _ := e.(map[string]any)
			out.ench = append(out.ench, [2]int{intOf(em["id"]), intOf(em["lvl"])})
		}
		slices.SortFunc(out.ench, func(x, y [2]int) int { return x[0] - y[0] })
	}
	return out
}
