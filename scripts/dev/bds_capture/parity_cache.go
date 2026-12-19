package main

import (
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"os"
	"path/filepath"
	"sort"
	"sync"
	"time"
)

// Relevés de BDS gardés entre deux passes. BDS ne change pas d'une passe à l'autre, et un harnais qui n'a pas
// changé lui fait envoyer les mêmes paquets (au hasard près, que sa comparaison tolère déjà) : rejouer BDS ne
// sert qu'après un changement du harnais, de BDS ou du banc.
//
// La clé couvre la suite telle qu'elle est jouée : réglages du monde, mise en place, puis chaque harnais joué
// (dans l'ordre, après le filtre `-only`) avec sa mise en place, ses étapes, son attente finale, sa mort déclarée
// et ses comparaisons vivantes (relevées par le bot pendant le jeu). Les harnais d'une suite partagent un bot et
// un monde : l'état laissé par un harnais sert au suivant, et BDS rejoue toute la suite dès qu'un harnais change.
// Les comparaisons de paquets se recalculent sur les paquets gardés : les modifier ne fait pas rejouer BDS.
// Entrent aussi dans la clé l'exécutable de BDS (sa version), celui du banc (le jeu du bot et le format des
// observations), la palette de blocs de mc-rs (texte des blocs relevés) et les ports du banc.

// bdsCacheFormat : format des fichiers gardés ; à monter quand bdsCacheMeta change de sens.
const bdsCacheFormat = 2

// bdsCacheKeep : entrées gardées par suite (passes complètes et jeux `-only` différents).
const bdsCacheKeep = 6

// bdsCacheMeta : ce qu'il faut, avec les paquets reçus, pour comparer mc-rs à une passe de BDS sans la rejouer.
type bdsCacheMeta struct {
	Format    int                  `json:"format"`
	Suite     string               `json:"suite"`
	Harnesses []string             `json:"harnesses"`
	Saved     time.Time            `json:"saved"`
	LoginEnd  uint64               `json:"login_end"`
	Windows   map[string][2]uint64 `json:"windows"`
	Live      map[string][]any     `json:"live"`
	Steps     map[string][]string  `json:"steps"`
	Life      map[string]string    `json:"life"`
	Self      bdsCacheIdentity     `json:"self"`
	// Inputs: the bot's PlayerAuthInput ticks (format 2), the reference of the `input_tick` comparisons.
	Inputs []inputMark `json:"inputs"`
}

// bdsCacheIdentity : le joueur du banc vu par BDS, pour normaliser ses identifiants comme à la passe jouée.
type bdsCacheIdentity struct {
	Name          string   `json:"name"`
	XUID          string   `json:"xuid"`
	Identity      string   `json:"identity"`
	Runtime       uint64   `json:"runtime"`
	Unique        int64    `json:"unique"`
	Hashes        bool     `json:"hashes"`
	FormerRuntime []uint64 `json:"former_runtime"`
	FormerUnique  []int64  `json:"former_unique"`
}

type bdsCache struct {
	dir, key string
}

// newBDSCache : emplacement et clé des relevés de BDS de la suite s, telle qu'elle va être jouée.
func newBDSCache(cfg parityConfig, s *suite) bdsCache {
	type playedHarness struct {
		Name        string              `json:"name"`
		Prepare     []step              `json:"prepare"`
		Steps       []step              `json:"steps"`
		Settle      string              `json:"settle"`
		ExpectDeath bool                `json:"expect_death"`
		ExpectDisc  bool                `json:"expect_disconnect,omitempty"`
		Live        map[int]compareSpec `json:"live"`
	}
	played := make([]playedHarness, 0, len(s.Harnesses))
	for _, h := range s.Harnesses {
		live := map[int]compareSpec{}
		for i, c := range h.Compare {
			if c.live() {
				live[i] = c
			}
		}
		played = append(played, playedHarness{Name: h.Name, Prepare: h.Prepare, Steps: h.Steps, Settle: h.Settle,
			ExpectDeath: h.ExpectDeath, ExpectDisc: h.ExpectDisconnect, Live: live})
	}
	bdsExe, captureExe, paletteFile := cacheFingerprints(cfg)
	data, err := json.Marshal(struct {
		Format       int             `json:"format"`
		BDS          string          `json:"bds"`
		Capture      string          `json:"capture"`
		Palette      string          `json:"palette"`
		Ports        [3]int          `json:"ports"`
		ViewDistance int             `json:"view_distance"`
		Hashes       bool            `json:"hashes"`
		Suite        string          `json:"suite"`
		World        worldConfig     `json:"world"`
		Setup        []step          `json:"setup"`
		Harnesses    []playedHarness `json:"harnesses"`
		// Offline: records of the bot without an Xbox account (no XUID, no PlayFabID); left out when online, so
		// the keys of the records made with the account stay the same.
		Offline bool `json:"offline,omitempty"`
	}{bdsCacheFormat, bdsExe, captureExe, paletteFile, [3]int{cfg.bds.port, cfg.bds.portV6, cfg.bds.udpPort},
		cfg.bds.viewDistance, cfg.bdsHashes, s.Suite, s.World, s.Setup, played, !cfg.botOnline(s)})
	if err != nil {
		log.Fatalf("clé des relevés de BDS : %v", err)
	}
	sum := sha256.Sum256(data)
	return bdsCache{dir: filepath.Join(cfg.mcrs.dir, "bds-cache", s.Suite), key: hex.EncodeToString(sum[:12])}
}

var (
	fingerprintOnce                      sync.Once
	bdsExeSum, captureExeSum, paletteSum string
)

// cacheFingerprints : empreintes de l'exécutable de BDS, de celui du banc et de la palette, calculées une fois.
func cacheFingerprints(cfg parityConfig) (string, string, string) {
	fingerprintOnce.Do(func() {
		bdsExeSum = fileSum(cfg.bds.exe)
		if self, err := os.Executable(); err == nil {
			captureExeSum = fileSum(self)
		}
		paletteSum = fileSum(filepath.Join(cfg.root, "crates", "mc-rs-server", "data", "canonical_block_states.nbt"))
	})
	return bdsExeSum, captureExeSum, paletteSum
}

func fileSum(path string) string {
	f, err := os.Open(path)
	if err != nil {
		log.Fatalf("empreinte de %s : %v", path, err)
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		log.Fatalf("empreinte de %s : %v", path, err)
	}
	return hex.EncodeToString(h.Sum(nil))
}

func (c bdsCache) metaPath() string    { return filepath.Join(c.dir, c.key+".json") }
func (c bdsCache) recordsPath() string { return filepath.Join(c.dir, c.key+".bin") }

// load rend la passe de BDS gardée sous la clé, et réécrit dans out les fichiers d'une passe jouée (paquets de
// chaque fenêtre) ; nil si elle n'existe pas ou ne se relit pas.
func (c bdsCache) load(cfg parityConfig, s *suite, out string) *targetRun {
	data, err := os.ReadFile(c.metaPath())
	if err != nil {
		return nil
	}
	var meta bdsCacheMeta
	if err := json.Unmarshal(data, &meta); err != nil || meta.Format != bdsCacheFormat {
		log.Printf("[bds] relevé gardé %s illisible, BDS rejoue la suite", c.key)
		return nil
	}
	records, err := readRecords(c.recordsPath())
	if err != nil {
		log.Printf("[bds] paquets gardés %s illisibles (%v), BDS rejoue la suite", c.key, err)
		return nil
	}
	stub := &botSession{target: "bds", selfRuntime: meta.Self.Runtime, selfUnique: meta.Self.Unique, hashes: meta.Self.Hashes,
		itemNames: recordItemNames(records), inputs: meta.Inputs}
	stub.surv.formerRuntime, stub.surv.formerUnique = meta.Self.FormerRuntime, meta.Self.FormerUnique
	run := &targetRun{target: "bds", loginEnd: meta.LoginEnd, windows: meta.Windows, live: meta.Live,
		steps: meta.Steps, life: meta.Life, packets: decodeRecords(records),
		norm: &normalizer{selfRuntime: meta.Self.Runtime, selfUnique: meta.Self.Unique, name: meta.Self.Name,
			xuid: meta.Self.XUID, identity: meta.Self.Identity, hashes: meta.Self.Hashes, palette: cfg.palette, bot: stub}}
	if run.windows == nil {
		run.windows = map[string][2]uint64{}
	}
	if run.live == nil {
		run.live = map[string][]any{}
	}
	if run.steps == nil {
		run.steps = map[string][]string{}
	}
	if run.life == nil {
		run.life = map[string]string{}
	}
	writeRecords(filepath.Join(out, "bds_s2c.bin"), records)
	dumpTarget(out, s, run)
	log.Printf("[bds] relevé gardé du %s (clé %s) : BDS ne rejoue pas la suite", meta.Saved.Format("02/01 15:04"), c.key)
	return run
}

// save garde la passe de BDS que vient d'écrire playTarget dans out. Une passe en erreur n'est pas gardée.
func (c bdsCache) save(s *suite, ref *targetRun, out string) {
	if ref.err != "" || ref.norm == nil {
		return
	}
	if err := os.MkdirAll(c.dir, 0o755); err != nil {
		log.Printf("[bds] relevé non gardé : %v", err)
		return
	}
	self := bdsCacheIdentity{Name: ref.norm.name, XUID: ref.norm.xuid, Identity: ref.norm.identity,
		Runtime: ref.norm.selfRuntime, Unique: ref.norm.selfUnique, Hashes: ref.norm.hashes}
	var inputs []inputMark
	if b := ref.norm.bot; b != nil {
		b.mu.Lock()
		inputs = append(inputs, b.inputs...)
		self.FormerRuntime = append([]uint64(nil), b.surv.formerRuntime...)
		self.FormerUnique = append([]int64(nil), b.surv.formerUnique...)
		// After a reconnection the player has new numbers, kept by the bot: the normalizer still holds those of the
		// first connection, already among the former ones.
		if len(b.surv.formerRuntime) > 0 {
			self.Runtime, self.Unique = b.selfRuntime, b.selfUnique
		}
		b.mu.Unlock()
	}
	names := make([]string, len(s.Harnesses))
	for i, h := range s.Harnesses {
		names[i] = h.Name
	}
	meta := bdsCacheMeta{Format: bdsCacheFormat, Suite: s.Suite, Harnesses: names, Saved: time.Now(),
		LoginEnd: ref.loginEnd, Windows: ref.windows, Live: ref.live, Steps: ref.steps, Life: ref.life, Self: self,
		Inputs: inputs}
	data, err := json.Marshal(meta)
	if err != nil {
		log.Printf("[bds] relevé non gardé : %v", err)
		return
	}
	if err := copyFile(filepath.Join(out, "bds_s2c.bin"), c.recordsPath()); err != nil {
		log.Printf("[bds] relevé non gardé : %v", err)
		return
	}
	// Le fichier de méta en dernier : une entrée sans lui n'existe pas pour load.
	if err := os.WriteFile(c.metaPath(), data, 0o644); err != nil {
		log.Printf("[bds] relevé non gardé : %v", err)
		return
	}
	c.prune()
}

// prune ne garde que les bdsCacheKeep entrées les plus récentes de la suite.
func (c bdsCache) prune() {
	metas, _ := filepath.Glob(filepath.Join(c.dir, "*.json"))
	if len(metas) <= bdsCacheKeep {
		return
	}
	type entry struct {
		meta string
		mod  time.Time
	}
	entries := make([]entry, 0, len(metas))
	for _, m := range metas {
		if st, err := os.Stat(m); err == nil {
			entries = append(entries, entry{m, st.ModTime()})
		}
	}
	sort.Slice(entries, func(i, j int) bool { return entries[i].mod.After(entries[j].mod) })
	for _, e := range entries[min(bdsCacheKeep, len(entries)):] {
		os.Remove(e.meta)
		os.Remove(e.meta[:len(e.meta)-len(".json")] + ".bin")
	}
}

func copyFile(from, to string) error {
	src, err := os.Open(from)
	if err != nil {
		return err
	}
	defer src.Close()
	dst, err := os.Create(to)
	if err != nil {
		return err
	}
	if _, err := io.Copy(dst, src); err != nil {
		dst.Close()
		return err
	}
	return dst.Close()
}

// accountPath : nom du joueur du banc (compte Xbox), gardé pour rendre mc-rs opérateur sans attendre BDS.
func accountPath(cfg parityConfig) string {
	return filepath.Join(cfg.mcrs.dir, "bds-cache", "account.json")
}

func knownAccount(cfg parityConfig) string {
	data, err := os.ReadFile(accountPath(cfg))
	if err != nil {
		return ""
	}
	var acc struct {
		Name string `json:"name"`
	}
	json.Unmarshal(data, &acc)
	return acc.Name
}

func saveAccount(cfg parityConfig, name string) {
	if name == "" || name == knownAccount(cfg) {
		return
	}
	os.MkdirAll(filepath.Dir(accountPath(cfg)), 0o755)
	data, _ := json.Marshal(map[string]string{"name": name})
	os.WriteFile(accountPath(cfg), data, 0o644)
}

// playPair joue la suite sur les deux serveurs. Une passe de BDS gardée (cached) ne laisse jouer que mc-rs ;
// sinon BDS et mc-rs jouent en même temps, chacun avec son bot. mc-rs rend opérateur le joueur que BDS a vu :
// sans nom gardé (toute première passe), BDS joue d'abord.
func playPair(cfg parityConfig, s *suite, cache bdsCache, cached *targetRun, bds, mcrs *serverProc,
	bdsNetwork, bdsAddr, mcrsNetwork, mcrsAddr, out string) (ref, mine *targetRun) {
	online := cfg.botOnline(s)
	if cached != nil {
		if online {
			saveAccount(cfg, cached.opName())
		}
		return cached, playTarget(cfg, s, "mcrs", mcrs, mcrsNetwork, mcrsAddr, false, out, cached.opName())
	}
	// Hors ligne, le nom du joueur est connu d'avance ; avec le compte, c'est celui que BDS a vu la dernière fois.
	name := offlineBotName
	if online {
		name = knownAccount(cfg)
	}
	if name == "" {
		ref = playTarget(cfg, s, "bds", bds, bdsNetwork, bdsAddr, cfg.bdsHashes, out, "")
		mine = playTarget(cfg, s, "mcrs", mcrs, mcrsNetwork, mcrsAddr, false, out, ref.opName())
	} else {
		var wg sync.WaitGroup
		wg.Add(2)
		go func() {
			defer wg.Done()
			ref = playTarget(cfg, s, "bds", bds, bdsNetwork, bdsAddr, cfg.bdsHashes, out, "")
		}()
		go func() {
			defer wg.Done()
			mine = playTarget(cfg, s, "mcrs", mcrs, mcrsNetwork, mcrsAddr, false, out, name)
		}()
		wg.Wait()
		if got := ref.opName(); got != "" && got != name {
			mine.err = fmt.Sprintf("joueur du banc changé (%s, gardé : %s) : relancer la suite", got, name)
		}
	}
	if online {
		saveAccount(cfg, ref.opName())
	}
	cache.save(s, ref, out)
	return ref, mine
}

// dumpTarget écrit les fenêtres et les paquets de chaque fenêtre d'une passe, normalisés (hors chunks), pour
// écrire ou déboguer un harnais.
func dumpTarget(out string, s *suite, run *targetRun) {
	windows, _ := json.MarshalIndent(map[string]any{"login_end": run.loginEnd, "windows": run.windows}, "", "  ")
	os.WriteFile(filepath.Join(out, run.target+"_windows.json"), windows, 0o644)
	dumpWindow(filepath.Join(out, run.target+"_login.jsonl"), run.packets, 0, run.loginEnd, run.norm)
	for _, h := range s.Harnesses {
		w := run.windows[h.Name]
		dumpWindow(filepath.Join(out, run.target+"_"+h.Name+".jsonl"), run.packets, w[0], w[1], run.norm)
	}
}
