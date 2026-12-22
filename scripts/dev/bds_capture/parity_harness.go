package main

import (
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"time"
)

// Description des harnais : un fichier JSON par suite dans `harnesses/`. Format documenté dans
// `dev-docs/38-PARITE-BDS.md` (« Ajouter un harnais ») ; les exemples sont les suites livrées.

type suite struct {
	Suite       string      `json:"suite"`
	Description string      `json:"description"`
	World       worldConfig `json:"world"`
	// Étapes jouées après la connexion, avant les harnais : mise en place, rien n'est comparé.
	Setup     []step    `json:"setup"`
	Harnesses []harness `json:"harnesses"`
	file      string
}

type harness struct {
	Name        string `json:"name"`
	Domain      string `json:"domain"`
	Description string `json:"description"`
	// Écart connu, expliqué dans le rapport à côté du résultat (domaine d'un autre chantier, choix assumé).
	Known string `json:"known"`
	// Mise en place propre au harnais, jouée avant l'ouverture de sa fenêtre (suivie de 600 ms d'attente) :
	// entités tuées, inventaire vidé, blocs posés, objets donnés, sans que leurs paquets comptent.
	Prepare []step        `json:"prepare"`
	Steps   []step        `json:"steps"`
	Compare []compareSpec `json:"compare"`
	// Attente après la dernière étape avant de fermer la fenêtre d'observation (défaut 1 s).
	Settle string `json:"settle"`
	// Le harnais tue le joueur exprès : sa mort n'est pas un échec, et le banc le laisse mort pour le harnais
	// suivant (parity_life.go).
	ExpectDeath bool `json:"expectDeath"`
	// Le harnais coupe la connexion du bot exprès (`/kick`) : la perte n'est pas un échec, et le bot se reconnecte
	// avant le harnais suivant (parity_life.go).
	ExpectDisconnect bool `json:"expectDisconnect"`
	// Blocs posés par les harnais précédents de la suite (parity_villages.go), lus avant tout filtre `-only`.
	earlierBlocks []poiBlock
}

// step : une action, un seul des champs principaux renseigné.
type step struct {
	// Commande de console du serveur (mise en place, sortie non comparée).
	Console string `json:"console"`
	// Commande envoyée par le joueur (CommandRequest), attend la première réponse.
	Command string `json:"command"`
	// Attente (durée Go : "500ms", "2s").
	Wait string `json:"wait"`
	// Attente des chunks autour du joueur (rayon en chunks), jusqu'à 60 s.
	WaitChunks *int32 `json:"wait_chunks"`
	// Cassage du bloc en (x, y, z) sur la face Face, en maintenant Ticks ticks (0 en créatif).
	Break *[3]int32 `json:"break"`
	// Clic de l'item tenu sur la face Face du bloc en (x, y, z), en InventoryTransaction.
	Place *[3]int32 `json:"place"`
	// Même clic joint au PlayerAuthInput (ItemInteractionData), comme le client en mode serveur autoritaire :
	// BDS n'ouvre un conteneur que par cette voie.
	Use  *[3]int32 `json:"use"`
	Face int32     `json:"face"`
	// Point cliqué dans le bloc (0 à 1 sur chaque axe) ; absent : centre de la face.
	At    *[3]float32 `json:"at"`
	Ticks int         `json:"ticks"`
	// Slot de barre tenu (0 à 8).
	Hotbar *int `json:"hotbar"`
	// Respawn après la mort.
	Respawn bool `json:"respawn"`
	// IgnoreMotion: the bot stops applying the knockback it receives (SetActorMotion) when true, and applies it
	// again when false. A player who does not follow a knockback is corrected by BDS with the trajectory it
	// simulates, which the bench reads from the corrections.
	IgnoreMotion *bool `json:"ignore_motion"`
	// Étapes de survie (parity_survival.go) : chute jusqu'au sol, repas de l'objet tenu, attaque de l'entité
	// la plus proche d'un type, reconnexion après une pause (durée Go), redémarrage du serveur sur le même monde.
	Fall   bool   `json:"fall"`
	Eat    bool   `json:"eat"`
	Attack string `json:"attack"`
	// Interact : clic droit sur l'entité la plus proche de ce type (même geste que attack).
	Interact string `json:"interact"`
	// Drive: the bot, seated, steers the nearest vehicle of a type (drive.go).
	Drive *driveStep `json:"drive"`
	// Keys: movement keys held on foot, without moving (keys.go).
	Keys *keysStep `json:"keys"`
	// Fly: flight along a path in spectator mode (parity_terrain.go).
	Fly *flyStep `json:"fly"`
	// Stay: from this step to the end of the harness, the bot no longer falls, after a teleport or a correction
	// included: it stays where the server put it (in a liquid, where its fall would follow the air).
	Stay bool `json:"stay"`
	// Tame : clics droits répétés sur l'entité la plus proche de ce type (graine au perroquet) jusqu'à
	// l'apprivoisement (ActorEvent 7), 40 clics au plus.
	Tame      string `json:"tame"`
	Reconnect string `json:"reconnect"`
	Restart   bool   `json:"restart"`
	// Étape jouée par un second joueur hors ligne (connecté à sa première étape), et message de chat.
	Player2 *step  `json:"player2"`
	Chat    string `json:"chat"`
	// Demande de pile (ItemStackRequest) jointe au PlayerAuthInput suivant, actions de scenario.go
	// (place, take, craft_recipe, craft_optional…) ; attend la réponse du serveur.
	Stack []stackAction `json:"stack"`
	// Ferme la fenêtre ouverte (ContainerClose du client) et attend la confirmation du serveur.
	Close bool `json:"close"`
	// Ouvre l'inventaire (Interact, attente du ContainerOpen).
	OpenInventory bool `json:"open_inventory"`
	// Case d'un crafteur activée ou désactivée : [x, y, z, case, 1 pour désactiver].
	CrafterSlot *[5]int32 `json:"crafter_slot"`
	// Regard [tangage, lacet] en degrés, tangage positif vers le bas.
	Look *[2]float32 `json:"look"`
	// Le joueur se baisse (true) ou se relève (false) : InputFlagStartSneaking ou InputFlagStopSneaking au
	// PlayerAuthInput suivant, puis InputFlagSneaking et InputFlagSneakDown tant qu'il reste baissé.
	Sneak *bool `json:"sneak"`
	// Clic dans le vide avec l'objet tenu (PlayerAuthInput), puis relâchement (ReleaseItem) : tir à l'arc.
	UseAir  bool `json:"use_air"`
	Release bool `json:"release"`
	// Connexion d'un joueur de plus, hors ligne (parity_join.go) : ses paquets reçus rejoignent ceux du joueur
	// du banc, et l'issue (acceptée, refusée) est relevée.
	Join *joinStep `json:"join"`
	// Texte d'une face de panneau renvoyé par le client (BlockActorData) : position, verso si Back, texte
	// (lignes séparées par \n).
	SignText *[3]int32 `json:"sign_text"`
	Back     bool      `json:"back"`
	Text     string    `json:"text"`
	// Ping RakNet hors connexion : relève les joueurs connectés et le maximum annoncés.
	Ping bool `json:"ping"`
	// MapInfo : MapInfoRequest pour la carte tenue, comme le client qui affiche une carte remplie (parity_map.go).
	MapInfo bool `json:"map_info"`
	// Page écrite dans le livre et plume tenu (BookEdit, action ReplacePage) : numéro de la page et texte.
	BookPage *bookPageStep `json:"book_page"`
	// Page tournée sur un pupitre (LecternUpdate) : position, page ouverte, nombre de pages.
	LecternPage *[5]int32 `json:"lectern_page"`
	// Send : paquet quelconque du client, sous son nom gophertunnel, champs en JSON (parity_send.go).
	Send *sendStep `json:"send"`
	// Tirages en masse d'une table de butin (parity_loot.go).
	Loot *lootStep `json:"loot"`
	// Spawns: watch of the mobs that appear (parity_spawns.go).
	Spawns *spawnStep `json:"spawns,omitempty"`
}

// bookPageStep est une page écrite dans le livre tenu.
type bookPageStep struct {
	Page int32  `json:"page"`
	Text string `json:"text"`
	// Add : page ajoutée (AddPage, ce qu'envoie le client pour une nouvelle page) au lieu d'une page réécrite
	// (ReplacePage, que BDS ignore pour une page qui n'existe pas encore).
	Add bool `json:"add"`
}

func (s step) String() string {
	switch {
	case s.Console != "":
		return "console " + s.Console
	case s.Command != "":
		return s.Command
	case s.Wait != "":
		return "attente " + s.Wait
	case s.WaitChunks != nil:
		return fmt.Sprintf("attente des chunks (rayon %d)", *s.WaitChunks)
	case s.Spawns != nil:
		return fmt.Sprintf("apparitions pendant %d s (mobs retirés : %t)", s.Spawns.Seconds, s.Spawns.Cull)
	case s.Break != nil:
		return fmt.Sprintf("cassage %v", *s.Break)
	case s.Place != nil:
		return fmt.Sprintf("pose %v", *s.Place)
	case s.Use != nil:
		return fmt.Sprintf("clic %v", *s.Use)
	case s.Hotbar != nil:
		return fmt.Sprintf("slot %d", *s.Hotbar)
	case s.Respawn:
		return "réapparition"
	case s.IgnoreMotion != nil:
		return fmt.Sprintf("recul ignoré %t", *s.IgnoreMotion)
	case s.Fall:
		return "chute"
	case s.Eat:
		return "repas"
	case s.Attack != "":
		return "attaque " + s.Attack
	case s.Interact != "":
		return "clic sur " + s.Interact
	case s.Drive != nil:
		return "conduite de " + s.Drive.Vehicle
	case s.Fly != nil:
		return fmt.Sprintf("vol (%d points, %g blocs/s)", len(s.Fly.Path), s.Fly.Speed)
	case s.Tame != "":
		return "apprivoisement de " + s.Tame
	case s.Reconnect != "":
		return "reconnexion après " + s.Reconnect
	case s.Restart:
		return "redémarrage du serveur"
	case s.Player2 != nil:
		return "second joueur : " + s.Player2.String()
	case s.Chat != "":
		return "chat : " + s.Chat
	case s.Stack != nil:
		return fmt.Sprintf("demande de pile (%d action(s))", len(s.Stack))
	case s.Close:
		return "fermeture de la fenêtre"
	case s.Look != nil:
		return fmt.Sprintf("regard %v", *s.Look)
	case s.Sneak != nil:
		return fmt.Sprintf("accroupi %v", *s.Sneak)
	case s.UseAir:
		return "clic dans le vide"
	case s.Release:
		return "relâchement de l'objet"
	case s.Join != nil:
		return "connexion de " + s.Join.Name
	case s.Loot != nil:
		return fmt.Sprintf("butin %s (%d tirages)", s.Loot.Table, s.Loot.Draws)
	case s.Ping:
		return "ping"
	case s.MapInfo:
		return "demande de l'image de la carte"
	case s.Send != nil:
		return "paquet " + s.Send.Packet
	case s.OpenInventory:
		return "ouverture de l'inventaire"
	case s.CrafterSlot != nil:
		return fmt.Sprintf("case du crafteur %v", *s.CrafterSlot)
	case s.SignText != nil:
		return fmt.Sprintf("texte du panneau %v", *s.SignText)
	case s.BookPage != nil:
		return fmt.Sprintf("page %d du livre", s.BookPage.Page)
	case s.LecternPage != nil:
		return fmt.Sprintf("page du pupitre %v", *s.LecternPage)
	}
	return "étape vide"
}

// compareSpec : une observation comparée entre les deux serveurs. Un seul type d'observation par entrée.
type compareSpec struct {
	// Libellé dans le rapport (défaut : déduit de l'observation).
	Label string `json:"label"`

	// Paquets reçus pendant la fenêtre, par nom gophertunnel (`CommandOutput`, `SetTime`…).
	Packets []string `json:"packets"`
	// Champs gardés (chemins pointés, `*` pour tout élément) ; vide = tous.
	Fields []string `json:"fields"`
	// Champs retirés avant comparaison.
	Ignore []string `json:"ignore"`
	// PlayerInputTick fields (`Tick`), compared by their distance to the bot's last input when the packet arrived
	// instead of their raw value (parity_input_tick.go).
	InputTick []string `json:"input_tick"`
	// Champ entier → numéros de bits gardés : la valeur devient la liste de ces bits levés (drapeaux d'entité
	// `EntityMetadata.0` réduits à ceux que le harnais mesure).
	Bits map[string][]int `json:"bits"`
	// Écarte les paquets où un champ de Fields manque (métadonnées envoyées par morceaux).
	Present bool `json:"present"`
	// Bits effacés d'un champ entier avant comparaison, des deux côtés : chemin → masque
	// (`"EntityMetadata.0": 65536` pour un drapeau qu'un écart connu sépare de BDS).
	Mask map[string]int64 `json:"mask"`
	// Filtre : chemin → valeur attendue après normalisation (`"EntityRuntimeID": "$self_runtime"`, `"$self"` pour
	// un identifiant unique).
	Where map[string]any `json:"where"`
	// Filtre : paquets dont le champ Position (bloc) est dans la région, pour écarter les mises à jour
	// aléatoires du monde (herbe qui s'étend, lianes) loin de l'action du harnais.
	Within *region `json:"within"`
	// Filter: packets received within 100 ms (two game ticks) of a packet of one of these types, to keep what a
	// command sends and leave out what the server sends on its own schedule (SyncWorldClocks every 256 ticks).
	Near []string `json:"near"`
	// Consecutive equal values count once: a state the server sends again unchanged on its own schedule.
	Collapse bool `json:"collapse"`
	// sequence (défaut) : même suite ; any : même multiensemble ; first, last : un seul paquet ; count :
	// nombre de paquets (à Tolerance près si elle est donnée) ; set : valeurs distinctes ; superset : valeurs
	// distinctes, chacune de BDS présente chez mc-rs, celles de mc-rs en plus notées comme ajouts ; sum : somme des nombres des champs gardés (objets lâchés au
	// hasard : `"fields": ["Item.Stack.Count"]`), à Tolerance près.
	Order string `json:"order"`
	// Chemin d'une liste du paquet dont chaque élément devient une valeur comparée (`Commands`), avec Fields
	// et Ignore appliqués à l'élément.
	Each string `json:"each"`
	// Noms des paquets seulement (ordre d'envoi, contenu ignoré).
	Names bool `json:"names"`
	// Paquets d'entités de ce type seulement (`minecraft:pig`), d'après les AddActor reçus ;
	// `minecraft:item` désigne les objets au sol (AddItemActor).
	ActorType string `json:"actor_type"`
	// harness (défaut) : paquets du harnais ; login : de la connexion au premier harnais.
	Window string `json:"window"`
	// Tolérance des nombres à virgule (défaut 0,001).
	Tolerance *float64 `json:"tolerance"`

	// Fréquence des paquets listés dans Packets, par seconde et par entité, à Tolerance près (relative).
	Rate bool `json:"rate"`

	// Changements de blocs d'une région pendant le harnais, avec leur tick depuis le premier (parity_changes.go).
	// Tolerance s'applique aux ticks (1 pour admettre un tick d'écart de réception).
	Changes *region `json:"changes"`
	// Objets lâchés dans une région : objet, tick depuis le premier changement de sa case, forme du départ et de
	// l'élan (`parity_drops.go`).
	Drops *region `json:"drops"`

	// États de blocs d'une région (bornes incluses), lus dans les chunks reçus en fin de harnais.
	Blocks *region `json:"blocks"`
	// Recensement d'une région : nombre de blocs de chaque état, à Tolerance près (absolue). Compare des
	// règles soumises au hasard (pousse sous ticks aléatoires, feu) sans exiger les mêmes positions.
	Census *region `json:"census"`
	// Biomes d'une région.
	Biomes *region `json:"biomes"`
	// Surface d'une région : pour chaque colonne (x, z), premier bloc non vide en descendant de To.y à From.y.
	Surface *region `json:"surface"`
	// Inventaire du joueur (fenêtres 0, 119, 120) en fin de harnais.
	Inventory bool `json:"inventory"`
	// Terrain: every column in the view the server announced holds all its sub-chunks, and no sub-chunk was
	// refused since the connection (parity_terrain.go). Fails on either server.
	Terrain bool `json:"terrain"`
	// Derniers attributs reçus pour le joueur (noms complets, `minecraft:health`) ; ["*"] = tous.
	Attributes []string `json:"attributes"`
	// Position du joueur (yeux) en fin de harnais.
	Position bool `json:"position"`
	// Prises de points d'intérêt et colères des villageois pendant le harnais, sans leur ordre (parity_villages.go).
	Claims bool `json:"claims"`
	// Arrêts des villageois autour de la cloche pendant le harnais, résumés (parity_mingle.go).
	Mingle bool `json:"mingle"`
	// Motion : statistique des trajectoires d'un type d'entité (parity_motion.go).
	Motion *motionSpec `json:"motion"`
	// Tirages d'une étape `loot` : objets, enchantements et nombres comparés en fréquence (parity_loot.go).
	Loot *lootSpec `json:"loot"`
	// Groups seen by the last `spawns` step, compared as draws (parity_spawns.go).
	Spawns *spawnSpec `json:"spawns,omitempty"`
}

type region struct {
	From [3]int32 `json:"from"`
	To   [3]int32 `json:"to"`
	// Pas entre deux points lus (défaut 1) : grandes régions échantillonnées.
	Step int32 `json:"step"`
	// Recensement ou relevé des blocs par nom, états ignorés (âge que le serveur ne transmet pas toujours ou tire au
	// hasard).
	NamesOnly bool `json:"names_only"`
}

func (c compareSpec) label() string {
	if c.Label != "" {
		return c.Label
	}
	switch {
	case c.Spawns != nil:
		return "apparitions"
	case c.Rate:
		return "fréquence " + strings.Join(c.Packets, ", ")
	case c.Names:
		return fmt.Sprintf("ordre des paquets (%d types suivis)", len(c.Packets))
	case len(c.Packets) > 0:
		return strings.Join(c.Packets, ", ")
	case c.Changes != nil:
		return fmt.Sprintf("changements %v → %v", c.Changes.From, c.Changes.To)
	case c.Drops != nil:
		return fmt.Sprintf("objets lâchés %v → %v", c.Drops.From, c.Drops.To)
	case c.Blocks != nil:
		return fmt.Sprintf("blocs %v → %v", c.Blocks.From, c.Blocks.To)
	case c.Census != nil:
		return fmt.Sprintf("recensement %v → %v", c.Census.From, c.Census.To)
	case c.Biomes != nil:
		return fmt.Sprintf("biomes %v → %v", c.Biomes.From, c.Biomes.To)
	case c.Surface != nil:
		return fmt.Sprintf("surface %v → %v", c.Surface.From, c.Surface.To)
	case c.Inventory:
		return "inventaire"
	case c.Terrain:
		return "terrain de la vue"
	case len(c.Attributes) > 0:
		return "attributs"
	case c.Position:
		return "position"
	case c.Claims:
		return "prises des villageois"
	case c.Mingle:
		return "rassemblement des villageois"
	case c.Motion != nil:
		return "mouvement " + c.Motion.ActorType + " (" + c.Motion.Stat + ")"
	case c.Loot != nil:
		return fmt.Sprintf("butin (%d tirages)", c.Loot.Draws)
	}
	return "?"
}

func (c compareSpec) tolerance() float64 {
	if c.Tolerance != nil {
		return *c.Tolerance
	}
	return 0.001
}

func (c compareSpec) live() bool {
	return c.Spawns != nil || c.Blocks != nil || c.Census != nil || c.Biomes != nil || c.Surface != nil || c.Inventory || c.Terrain ||
		len(c.Attributes) > 0 || c.Position
}

func (h harness) settle() time.Duration {
	if h.Settle == "" {
		return time.Second
	}
	d, err := time.ParseDuration(h.Settle)
	if err != nil {
		return time.Second
	}
	return d
}

// loadSuites lit les fichiers `*.json` du dossier, triés par nom ; only filtre par nom de suite ou de
// harnais (`suite` ou `suite/harnais`).
func loadSuites(dir string, only []string) ([]*suite, error) {
	files, err := filepath.Glob(filepath.Join(dir, "*.json"))
	if err != nil {
		return nil, err
	}
	sort.Strings(files)
	var out []*suite
	for _, f := range files {
		data, err := os.ReadFile(f)
		if err != nil {
			return nil, err
		}
		var s suite
		dec := json.NewDecoder(strings.NewReader(string(data)))
		dec.DisallowUnknownFields()
		if err := dec.Decode(&s); err != nil {
			return nil, fmt.Errorf("%s : %w", f, err)
		}
		s.file = filepath.Base(f)
		s.World = s.World.withDefaults()
		var earlier []poiBlock
		for i := range s.Harnesses {
			s.Harnesses[i].earlierBlocks = earlier
			earlier = append(earlier[:len(earlier):len(earlier)], harnessBlocks(s.Harnesses[i])...)
		}
		if len(only) > 0 {
			var kept []harness
			for _, h := range s.Harnesses {
				for _, o := range only {
					if o == s.Suite || o == s.Suite+"/"+h.Name {
						kept = append(kept, h)
						break
					}
				}
			}
			if len(kept) == 0 {
				continue
			}
			s.Harnesses = kept
		}
		names := map[string]bool{}
		for _, h := range s.Harnesses {
			if names[h.Name] {
				return nil, fmt.Errorf("%s : harnais %q en double", f, h.Name)
			}
			names[h.Name] = true
		}
		out = append(out, &s)
	}
	return out, nil
}
