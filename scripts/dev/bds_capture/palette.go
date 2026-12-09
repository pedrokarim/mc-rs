package main

import (
	"encoding/json"
	"flag"
	"fmt"
	"log"
	"os"
	"time"

	"github.com/sandertv/gophertunnel/minecraft/protocol"
)

// paletteProbe relève l'identifiant réseau que BDS donne à des états de blocs : chaque état de la liste est posé par
// /setblock dans sa propre case, au-dessus du joueur, et l'UpdateBlock reçu donne son identifiant. BDS envoie
// `UseBlockNetworkIDHashes` : l'identifiant est le hash réseau de l'état (FNV-1a 32 du NBT {name, states}), que
// `scripts/dev/bds_palette.py` calcule pour chaque état d'une palette. Comparer les deux vérifie qu'une palette
// reprise d'ailleurs (CloudburstData pour 1.26.70) contient bien les états de BDS.
//
// Entrée (-in) : tableau JSON de blocs dans la syntaxe des commandes (`minecraft:wheat ["growth"=0]`). Sortie
// (-out) : une ligne JSON par bloc, `runtime_id` absent si BDS n'a rien renvoyé (nom refusé, bloc caché).
func paletteProbe(args []string) {
	fs := flag.NewFlagSet("palette", flag.ExitOnError)
	addr := fs.String("addr", "http://127.0.0.1:19160", "adresse NetherNet de BDS")
	in := fs.String("in", "", "liste JSON des blocs à poser")
	out := fs.String("out", "palette.jsonl", "fichier JSON produit (une ligne par bloc)")
	exe := fs.String("bds", "", "chemin de bedrock_server.exe (copie à part : BDS y crée son monde)")
	tokenPath := fs.String("token", defaultTokenPath(), "jeton Microsoft enregistré (hors du dépôt)")
	wait := fs.Duration("wait", 1500*time.Millisecond, "attente maximale de l'UpdateBlock d'un bloc")
	fs.Parse(args)
	if *exe == "" || *in == "" {
		log.Fatal("palette : -bds et -in sont obligatoires")
	}
	raw, err := os.ReadFile(*in)
	if err != nil {
		log.Fatal(err)
	}
	var blocks []string
	if err := json.Unmarshal(raw, &blocks); err != nil {
		log.Fatalf("%s : %v", *in, err)
	}

	s := openBlockSession(*addr, "palettebot", *out+".events.jsonl", *exe, *tokenPath)
	defer s.close()
	result, err := os.Create(*out)
	if err != nil {
		log.Fatal(err)
	}
	defer result.Close()

	// Grille de cases au-dessus du joueur, vidée d'abord : un bloc par case, jamais réutilisée.
	x0, z0, feet, _ := s.origin()
	y := feet + 24
	const side = 48
	s.commandf("/fill %d %d %d %d %d %d air", x0-side/2, y, z0-side/2, x0+side/2, y, z0+side/2)
	time.Sleep(2 * time.Second)

	missing := 0
	for i, block := range blocks {
		if i >= side*side {
			log.Fatalf("plus de %d blocs : agrandir la grille", side*side)
		}
		pos := protocol.BlockPos{x0 - side/2 + int32(i%side), y, z0 - side/2 + int32(i/side)}
		s.mu.Lock()
		before, known := s.known[pos]
		s.mu.Unlock()
		s.server.run(fmt.Sprintf("setblock %d %d %d %s", pos.X(), pos.Y(), pos.Z(), block))
		line := map[string]any{"index": i, "block": block}
		for deadline := time.Now().Add(*wait); time.Now().Before(deadline); time.Sleep(20 * time.Millisecond) {
			s.mu.Lock()
			now, ok := s.known[pos]
			s.mu.Unlock()
			if ok && (!known || now != before) {
				line["runtime_id"] = now
				break
			}
		}
		if _, ok := line["runtime_id"]; !ok {
			missing++
		}
		encoded, _ := json.Marshal(line)
		result.Write(append(encoded, '\n'))
		if i%100 == 0 {
			log.Printf("%d/%d blocs, %d sans réponse", i, len(blocks), missing)
		}
	}
	log.Printf("%d blocs, %d sans réponse", len(blocks), missing)
}
