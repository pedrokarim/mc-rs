package main

import (
	"context"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"flag"
	"fmt"
	"log"
	"log/slog"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/df-mc/go-nethernet"
	"github.com/df-mc/go-nethernet/endpoint"
)

// nethernetStress ouvre des connexions NetherNet en boucle contre mc-rs ou BDS, au niveau du transport seul
// (signalisation HTTP, ICE, DTLS, SCTP, ouverture des deux canaux), sans connexion au jeu. Chaque connexion est
// gardée un instant puis fermée. Le serveur est lancé par l'outil, comme pour `load`, sauf avec -addr.
//
// L'identité de l'offre est auto-signée, comme celle du client hors ligne : BDS (online-mode=false) et mc-rs
// l'acceptent au niveau du transport.
func nethernetStress(args []string) {
	fs := flag.NewFlagSet("nethernet", flag.ExitOnError)
	root := fs.String("root", findRepoRoot(), "racine du dépôt mc-rs")
	target := fs.String("target", "mcrs", "serveur lancé : mcrs ou bds")
	addr := fs.String("addr", "", "URL de signalisation d'un serveur déjà lancé (http://hôte:port) ; aucun serveur lancé")
	count := fs.Int("n", 100, "nombre de connexions")
	parallel := fs.Int("parallel", 1, "connexions ouvertes en même temps")
	hold := fs.Duration("hold", 500*time.Millisecond, "durée pendant laquelle chaque connexion reste ouverte")
	timeout := fs.Duration("timeout", 30*time.Second, "délai d'une connexion")
	bdsExe := fs.String("bds", "", "bedrock_server.exe d'une copie de BDS à soi (défaut : run/bds/)")
	mcrsExe := fs.String("mcrs", "", "binaire de mc-rs (défaut : target/release/mc-rs-server.exe)")
	mcrsDir := fs.String("mcrs-dir", "", "dossier d'exécution de mc-rs (défaut : run/nethernet)")
	mcrsPort := fs.Int("mcrs-port", 19145, "port de mc-rs")
	bdsPort := fs.Int("bds-port", 19150, "port de BDS (server-port, signalisation HTTP)")
	bdsPort6 := fs.Int("bds-port6", 19151, "server-portv6 de BDS")
	bdsUDP := fs.Int("bds-udp", 19152, "port UDP WebRTC de BDS (server-udp-ports)")
	mcrsLog := fs.String("mcrs-log", "", "filtre RUST_LOG de mc-rs (défaut : info), par exemple info,dtls=trace,webrtc_ice=debug")
	debugLog := fs.String("log", "", "journal de débogage de go-nethernet (défaut : <dossier>/nethernet-<cible>.log)")
	fs.Parse(args)

	r := *root
	pick := func(v, def string) string {
		if v != "" {
			return v
		}
		return filepath.Join(r, def)
	}
	dir := pick(*mcrsDir, "run/nethernet")
	if err := os.MkdirAll(dir, 0o755); err != nil {
		log.Fatal(err)
	}
	url := *addr
	if url == "" {
		var proc *serverProc
		var err error
		w := worldConfig{Generator: "flat", Gamemode: "creative"}.withDefaults()
		switch *target {
		case "mcrs":
			m := mcrsServer{exe: pick(*mcrsExe, "target/release/mc-rs-server.exe"), dir: dir, port: *mcrsPort,
				viewDistance: 4, world: "nethernet", maxPlayers: 200, rustLog: *mcrsLog}
			proc, err = m.start(w, filepath.Join(dir, "mcrs.log"), nil)
			url = fmt.Sprintf("http://127.0.0.1:%d", *mcrsPort)
		case "bds":
			b := bdsServer{exe: pick(*bdsExe, "run/bds/bedrock_server.exe"), port: *bdsPort, portV6: *bdsPort6,
				udpPort: *bdsUDP, levelName: "nethernet", viewDistance: 4, maxPlayers: 200}
			proc, err = b.start(w, filepath.Join(dir, "bds.log"))
			url = fmt.Sprintf("http://127.0.0.1:%d", *bdsPort)
		default:
			log.Fatalf("-target : mcrs ou bds, pas %q", *target)
		}
		if err != nil {
			log.Fatal(err)
		}
		if err := proc.waitReady(2 * time.Minute); err != nil {
			log.Fatal(err)
		}
		defer func() {
			if *target == "mcrs" {
				proc.stop("stop", 20*time.Second)
			} else {
				proc.stop("stop", 30*time.Second)
			}
		}()
		time.Sleep(2 * time.Second)
	}

	logPath := *debugLog
	if logPath == "" {
		logPath = filepath.Join(dir, "nethernet-"+*target+".log")
	}
	logFile, err := os.Create(logPath)
	if err != nil {
		log.Fatal(err)
	}
	defer logFile.Close()
	logger := slog.New(slog.NewTextHandler(logFile, &slog.HandlerOptions{Level: slog.LevelDebug}))

	type outcome struct {
		index         int
		dial, closing time.Duration
		err           error
	}
	jobs := make(chan int)
	results := make(chan outcome)
	var wg sync.WaitGroup
	for w := 0; w < *parallel; w++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			for i := range jobs {
				dial, closing, err := dialNetherNetOnce(url, logger.With("essai", i), *timeout, *hold)
				results <- outcome{index: i, dial: dial, closing: closing, err: err}
			}
		}()
	}
	go func() {
		for i := 0; i < *count; i++ {
			jobs <- i
		}
		close(jobs)
		wg.Wait()
		close(results)
	}()

	var durations, closings []time.Duration
	failures := map[string]int{}
	for res := range results {
		if res.err != nil {
			msg := res.err.Error()
			failures[msg]++
			log.Printf("connexion %d échouée après %v : %s", res.index, res.dial.Round(time.Millisecond), msg)
			continue
		}
		durations = append(durations, res.dial)
		closings = append(closings, res.closing)
	}
	quantiles := func(list []time.Duration) string {
		if len(list) == 0 {
			return "-"
		}
		sort.Slice(list, func(i, j int) bool { return list[i] < list[j] })
		at := func(q float64) time.Duration {
			return list[min(len(list)-1, int(q*float64(len(list))))].Round(time.Millisecond)
		}
		return fmt.Sprintf("p50 %v, p99 %v, max %v", at(0.5), at(0.99), at(1))
	}
	log.Printf("%s : %d connexions sur %d réussies (%d en parallèle) ; ouverture %s ; fermeture %s",
		*target, len(durations), *count, *parallel, quantiles(durations), quantiles(closings))
	var lines []string
	for msg, n := range failures {
		lines = append(lines, fmt.Sprintf("  %d × %s", n, msg))
	}
	sort.Strings(lines)
	if len(lines) > 0 {
		log.Printf("échecs :\n%s", strings.Join(lines, "\n"))
	}
	log.Printf("journal de go-nethernet : %s", logPath)
}

// dialNetherNetOnce ouvre une connexion NetherNet (identité auto-signée, comme le client hors ligne), la garde
// hold, puis la ferme ; rend la durée de l'ouverture (offre, réponse, ICE, DTLS, SCTP, canaux) et celle de la
// fermeture.
func dialNetherNetOnce(url string, logger *slog.Logger, timeout, hold time.Duration) (dial, closing time.Duration, err error) {
	key, err := ecdsa.GenerateKey(elliptic.P384(), rand.Reader)
	if err != nil {
		return 0, 0, err
	}
	identity, err := nethernet.SelfSignedIdentity(key, "https://authorization.franchise.minecraft-services.net/")
	if err != nil {
		return 0, 0, err
	}
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	signaling := endpoint.ClientConfig{Logger: logger}.New()
	start := time.Now()
	conn, err := nethernet.Dialer{Identity: identity, Log: logger}.DialContext(ctx, url, signaling)
	dial = time.Since(start)
	if err != nil {
		return dial, 0, err
	}
	time.Sleep(hold)
	start = time.Now()
	err = conn.Close()
	return dial, time.Since(start), err
}
