package main

import (
	"os"
	"path/filepath"
	"testing"
)

func cacheTestConfig(t *testing.T) parityConfig {
	t.Helper()
	root := t.TempDir()
	data := filepath.Join(root, "crates", "mc-rs-server", "data")
	if err := os.MkdirAll(data, 0o755); err != nil {
		t.Fatal(err)
	}
	os.WriteFile(filepath.Join(data, "canonical_block_states.nbt"), []byte("palette"), 0o644)
	exe := filepath.Join(root, "bedrock_server.exe")
	os.WriteFile(exe, []byte("bds"), 0o644)
	return parityConfig{root: root, bds: bdsServer{exe: exe, port: 19450}, mcrs: mcrsServer{dir: filepath.Join(root, "run")}}
}

func cacheTestSuite() *suite {
	return &suite{Suite: "essai", Harnesses: []harness{
		{Name: "a", Steps: []step{{Command: "/give @s stone"}}, Compare: []compareSpec{{Packets: []string{"Text"}}, {Inventory: true}}},
		{Name: "b", Steps: []step{{Command: "/clear @s"}}},
	}}
}

// Une comparaison de paquets se recalcule sur les paquets gardés : la changer garde le relevé de BDS. Une étape,
// une comparaison vivante ou l'ordre des harnais le font rejouer.
func TestBDSCacheKeyCoversWhatIsPlayed(t *testing.T) {
	cfg := cacheTestConfig(t)
	base := newBDSCache(cfg, cacheTestSuite()).key

	s := cacheTestSuite()
	s.Harnesses[0].Compare[0].Packets = []string{"Text", "CommandOutput"}
	s.Harnesses[0].Description = "autre description"
	if got := newBDSCache(cfg, s).key; got != base {
		t.Fatalf("comparaison de paquets changée : clé %s, attendu %s", got, base)
	}

	changed := map[string]func(*suite){
		"étape":                func(s *suite) { s.Harnesses[1].Steps[0].Command = "/clear @a" },
		"comparaison vivante":  func(s *suite) { s.Harnesses[0].Compare[1] = compareSpec{Position: true} },
		"ordre des harnais":    func(s *suite) { s.Harnesses[0], s.Harnesses[1] = s.Harnesses[1], s.Harnesses[0] },
		"harnais filtré":       func(s *suite) { s.Harnesses = s.Harnesses[:1] },
		"mort déclarée":        func(s *suite) { s.Harnesses[1].ExpectDeath = true },
		"mise en place":        func(s *suite) { s.Setup = []step{{Command: "/time set day"}} },
		"réglages du monde":    func(s *suite) { s.World.Seed = "42" },
		"mise en place propre": func(s *suite) { s.Harnesses[0].Prepare = []step{{Wait: "1s"}} },
	}
	for what, change := range changed {
		s := cacheTestSuite()
		change(s)
		if newBDSCache(cfg, s).key == base {
			t.Errorf("%s : la clé n'a pas changé", what)
		}
	}
}

// Une passe gardée se relit telle qu'elle a été gardée : fenêtres, observations vivantes, incidents, identité.
func TestBDSCacheRoundTrip(t *testing.T) {
	cfg := cacheTestConfig(t)
	s := cacheTestSuite()
	out := t.TempDir()
	if err := writeRecords(filepath.Join(out, "bds_s2c.bin"), []record{{ms: 10, id: 9, payload: []byte{0}}}); err != nil {
		t.Fatal(err)
	}
	stub := &botSession{selfRuntime: 9, selfUnique: -9}
	stub.surv.formerRuntime = []uint64{7}
	ref := &targetRun{target: "bds", loginEnd: 5, windows: map[string][2]uint64{"a": {6, 9}},
		live: map[string][]any{"a#1": {"fenêtre 0, slot 0 : minecraft:stone x1"}}, steps: map[string][]string{"b": {"x"}},
		life: map[string]string{"b": "bot mort sur BDS"},
		norm: &normalizer{name: "Joueur", selfRuntime: 3, selfUnique: -3, hashes: true, bot: stub}}
	cache := newBDSCache(cfg, s)
	cache.save(s, ref, out)

	got := cache.load(cfg, s, t.TempDir())
	if got == nil {
		t.Fatal("relevé gardé introuvable")
	}
	if got.loginEnd != 5 || got.windows["a"] != [2]uint64{6, 9} || got.life["b"] != "bot mort sur BDS" ||
		got.steps["b"][0] != "x" || got.live["a#1"][0] != "fenêtre 0, slot 0 : minecraft:stone x1" {
		t.Fatalf("relevé relu différent : %+v", got)
	}
	// Reconnected: the player's current numbers are the bot's, not those of the first connection.
	if got.norm.selfRuntime != 9 || got.norm.selfUnique != -9 {
		t.Fatalf("joueur relu avec ses anciens numéros : %d, %d", got.norm.selfRuntime, got.norm.selfUnique)
	}
	if got.opName() != "Joueur" || !got.norm.bot.isFormerRuntime(7) || len(got.packets) != 1 {
		t.Fatalf("identité ou paquets relus différents : %+v", got.norm)
	}
}
