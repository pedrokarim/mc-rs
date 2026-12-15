package main

import "testing"

func TestHarnessBlocksBedHalves(t *testing.T) {
	h := harness{Steps: []step{
		{Command: `/setblock 403 -60 96 bed ["direction"=3]`},
		{Command: `/setblock 3 -60 3 bell`},
		{Command: `/fill 0 -60 0 1 -59 1 glass`},
	}}
	got := harnessBlocks(h)
	if len(got) != 2 {
		t.Fatalf("%d blocs, 2 attendus", len(got))
	}
	if got[0].label != "(403, 96)" || len(got[0].cells) != 2 || got[0].cells[1] != [2]int{404, 96} {
		t.Errorf("lit : %+v", got[0])
	}
	if got[1].label != "(3, 3)" || len(got[1].cells) != 1 {
		t.Errorf("cloche : %+v", got[1])
	}
}
