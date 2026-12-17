// bds-capture observe un serveur Bedrock de référence (BDS) avec gophertunnel.
//
//	bds-capture capture [options]  : se connecte comme client, enregistre chaque paquet échangé ;
//	bds-capture decode [options]   : décode un enregistrement en JSON (une ligne par paquet) ;
//	bds-capture drops [options]    : lance BDS, fait calculer par BDS les drops de blocs (/loot ... mine) et
//	                                 relève les items apparus ;
//	bds-capture scenario [options] : lance BDS ou mc-rs, joue un scénario (commandes, clics sur des entités,
//	                                 montures) et enregistre les paquets ;
//	bds-capture blocks [options]   : joue un scénario de pose et d'interaction de blocs (porte, bouton, blé,
//	                                 sable, bloc de notes, gâteau, TNT) et enregistre les blocs changés, les
//	                                 sons et les entités reçus ;
//	bds-capture connections [options] : joue un scénario de connexions entre blocs voisins (clôtures, murs,
//	                                 vitres, escaliers, feu, chorus) et enregistre les blocs reçus ;
//	bds-capture parity [options]   : joue les harnais de harnesses/ contre BDS et mc-rs et compare les sorties ;
//	bds-capture load [options]     : mesure mc-rs et BDS sous charge (bots qui volent, mobs) ;
//	bds-capture genbench [options] : compare le chargement des chunks de mc-rs et de BDS vu d'un client
//	                                 (arrivée, vol, téléportation) ;
//	bds-capture nethernet [options] : ouvre des connexions NetherNet en boucle (transport seul) contre mc-rs ou BDS ;
//	bds-capture login [options]    : demande le jeton Microsoft (code d'appareil) s'il manque, sans se connecter ;
//	bds-capture demo [options]     : joue un script de démo (demos/) sur BDS ou mc-rs pour filmer le vrai client.
//
// Les enregistrements suivent le format de MCRS_DUMP_PACKETS=full de mc-rs (little-endian
// [u64 ms][u32 id][u32 longueur][charge utile]), ce qui permet de comparer BDS et mc-rs avec les mêmes outils.
// Voir README.md.
package main

import (
	"fmt"
	"os"
)

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage : bds-capture capture|decode|drops|scenario|blocks|connections|palette|parity|load|genbench|nethernet|login|demo [options]  (-h pour l'aide de chaque commande)")
		os.Exit(2)
	}
	switch os.Args[1] {
	case "capture":
		capture(os.Args[2:])
	case "decode":
		decode(os.Args[2:])
	case "drops":
		drops(os.Args[2:])
	case "scenario":
		scenario(os.Args[2:])
	case "blocks":
		blocks(os.Args[2:])
	case "connections":
		connections(os.Args[2:])
	case "parity":
		parity(os.Args[2:])
	case "load":
		load(os.Args[2:])
	case "genbench":
		genbench(os.Args[2:])
	case "palette":
		paletteProbe(os.Args[2:])
	case "nethernet":
		nethernetStress(os.Args[2:])
	case "login":
		loginCommand(os.Args[2:])
	case "demo":
		demo(os.Args[2:])
	default:
		fmt.Fprintf(os.Stderr, "commande inconnue : %s\n", os.Args[1])
		os.Exit(2)
	}
}
