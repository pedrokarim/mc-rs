package main

import "testing"

// V0 s'arrête seul à 6,75 blocs de la cloche, V1 à 9 blocs (un seul arrêt seul compté à la cloche), puis V1
// marche jusqu'à 1,8 bloc de V0 ; une promenade à 30 blocs ne compte pas.
func TestMingleSummary(t *testing.T) {
	var s []mingleSample
	walk := func(id uint64, t0 uint64, from, to [3]float32) {
		for i := 0; i <= 20; i++ {
			f := float32(i) / 20
			p := [3]float32{from[0] + (to[0]-from[0])*f, -60, from[2] + (to[2]-from[2])*f}
			s = append(s, mingleSample{ms: t0 + uint64(i)*50, id: id, pos: p})
		}
	}
	walk(1, 0, [3]float32{12.5, -60, 0.5}, [3]float32{7.25, -60, 0.5})
	walk(2, 0, [3]float32{-12.5, -60, 0.5}, [3]float32{-8.5, -60, 0.5})
	walk(2, 3000, [3]float32{-8.5, -60, 0.5}, [3]float32{5.45, -60, 0.5})
	walk(3, 0, [3]float32{20.5, -60, 20.5}, [3]float32{25.5, -60, 25.5})
	got := mingleSummary([2]int{0, 0}, s, 8000)[0].(map[string]any)
	if got["au moins deux arrêts seuls à 6,5 à 7 blocs de la cloche"] != false {
		t.Errorf("arrêts seuls : %v", got)
	}
	if got["écart médian dans les paires"] != 1.8 {
		t.Errorf("paires : %v", got)
	}
	if got["paires, distance médiane à la cloche du plus éloigné"] != 6.75 {
		t.Errorf("distance des paires : %v", got)
	}
}
