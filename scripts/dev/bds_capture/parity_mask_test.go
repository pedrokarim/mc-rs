package main

import "testing"

// L'option `mask` efface les bits demandés de l'entier visé, et laisse les autres champs.
func TestMaskPathClearsBits(t *testing.T) {
	v := map[string]any{"EntityMetadata": map[string]any{"0": int64(1<<16 | 1<<48), "92": int64(1 << 16)}}
	maskPath(v, pathParts("EntityMetadata.0"), 1<<16)
	meta := v["EntityMetadata"].(map[string]any)
	if meta["0"] != int64(1<<48) {
		t.Fatalf("drapeaux masqués : %v", meta["0"])
	}
	if meta["92"] != int64(1<<16) {
		t.Fatalf("clé voisine touchée : %v", meta["92"])
	}
	maskPath(v, pathParts("EntityMetadata.7"), 1)
	if _, ok := meta["7"]; ok {
		t.Fatal("clé absente créée")
	}
}

// Le masque traverse les listes : type des paramètres de chaque surcharge d'une commande.
func TestMaskPathCrossesLists(t *testing.T) {
	param := func(typ float64) map[string]any { return map[string]any{"Name": "x", "Type": typ} }
	v := map[string]any{"Overloads": []any{
		map[string]any{"Parameters": []any{param(0x200000 | 12), param(0x100000 | 1)}},
	}}
	maskPath(v, pathParts("Overloads.Parameters.Type"), 0xFFFF)
	params := v["Overloads"].([]any)[0].(map[string]any)["Parameters"].([]any)
	if params[0].(map[string]any)["Type"] != float64(0x200000) || params[1].(map[string]any)["Type"] != float64(0x100000) {
		t.Fatalf("types masqués : %v", params)
	}
}

// `superset` : une valeur de BDS absente de mc-rs est un écart ; une valeur de mc-rs en plus est un ajout.
func TestSupersetSeparatesMissingFromAdded(t *testing.T) {
	bds := []any{map[string]any{"Name": "give"}, map[string]any{"Name": "tp"}}
	mcrs := []any{map[string]any{"Name": "give"}, map[string]any{"Name": "mf"}}
	if d := diffSuperset(bds, mcrs); len(d) != 1 || d[0] != `seulement chez BDS : {"Name":"tp"}` {
		t.Fatalf("écarts : %v", d)
	}
	if a := additions(bds, mcrs); len(a) != 1 || a[0] != `{"Name":"mf"}` {
		t.Fatalf("ajouts : %v", a)
	}
	if d := diffSuperset(bds, append(mcrs, map[string]any{"Name": "tp"})); len(d) != 0 {
		t.Fatalf("écarts sans manque : %v", d)
	}
}
