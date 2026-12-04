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
	Known   string        `json:"known"`
	Steps   []step        `json:"steps"`
	Compare []compareSpec `json:"compare"`
	// Attente après la dernière étape avant de fermer la fenêtre d'observation (défaut 1 s).
	Settle string `json:"settle"`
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
	Use   *[3]int32 `json:"use"`
	Face  int32     `json:"face"`
	Ticks int       `json:"ticks"`
	// Slot de barre tenu (0 à 8).
	Hotbar *int `json:"hotbar"`
	// Respawn après la mort.
	Respawn bool `json:"respawn"`
	// Demande de pile (ItemStackRequest) jointe au PlayerAuthInput suivant, actions de scenario.go
	// (place, take, craft_recipe, craft_optional…) ; attend la réponse du serveur.
	Stack []stackAction `json:"stack"`
	// Ferme la fenêtre ouverte (ContainerClose du client).
	Close bool `json:"close"`
	// Case d'un crafteur activée ou désactivée : [x, y, z, case, 1 pour désactiver].
	CrafterSlot *[5]int32 `json:"crafter_slot"`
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
	case s.Stack != nil:
		return fmt.Sprintf("demande de pile (%d action(s))", len(s.Stack))
	case s.Close:
		return "fermeture de la fenêtre"
	case s.CrafterSlot != nil:
		return fmt.Sprintf("case du crafteur %v", *s.CrafterSlot)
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
	// Filtre : chemin → valeur attendue après normalisation (`"EntityRuntimeID": "$self"`).
	Where map[string]any `json:"where"`
	// Filtre : paquets dont le champ Position (bloc) est dans la région, pour écarter les mises à jour
	// aléatoires du monde (herbe qui s'étend, lianes) loin de l'action du harnais.
	Within *region `json:"within"`
	// sequence (défaut) : même suite ; any : même multiensemble ; first, last : un seul paquet ; count :
	// nombre de paquets ; set : valeurs distinctes.
	Order string `json:"order"`
	// Noms des paquets seulement (ordre d'envoi, contenu ignoré).
	Names bool `json:"names"`
	// Paquets d'entités de ce type seulement (`minecraft:pig`), d'après les AddActor reçus.
	ActorType string `json:"actor_type"`
	// harness (défaut) : paquets du harnais ; login : de la connexion au premier harnais.
	Window string `json:"window"`
	// Tolérance des nombres à virgule (défaut 0,001).
	Tolerance *float64 `json:"tolerance"`

	// Fréquence des paquets listés dans Packets, par seconde et par entité, à Tolerance près (relative).
	Rate bool `json:"rate"`

	// États de blocs d'une région (bornes incluses), lus dans les chunks reçus en fin de harnais.
	Blocks *region `json:"blocks"`
	// Biomes d'une région.
	Biomes *region `json:"biomes"`
	// Surface d'une région : pour chaque colonne (x, z), premier bloc non vide en descendant de To.y à From.y.
	Surface *region `json:"surface"`
	// Inventaire du joueur (fenêtres 0, 119, 120) en fin de harnais.
	Inventory bool `json:"inventory"`
	// Derniers attributs reçus pour le joueur (noms complets, `minecraft:health`) ; ["*"] = tous.
	Attributes []string `json:"attributes"`
	// Position du joueur (yeux) en fin de harnais.
	Position bool `json:"position"`
}

type region struct {
	From [3]int32 `json:"from"`
	To   [3]int32 `json:"to"`
	// Pas entre deux points lus (défaut 1) : grandes régions échantillonnées.
	Step int32 `json:"step"`
}

func (c compareSpec) label() string {
	if c.Label != "" {
		return c.Label
	}
	switch {
	case c.Rate:
		return "fréquence " + strings.Join(c.Packets, ", ")
	case c.Names:
		return fmt.Sprintf("ordre des paquets (%d types suivis)", len(c.Packets))
	case len(c.Packets) > 0:
		return strings.Join(c.Packets, ", ")
	case c.Blocks != nil:
		return fmt.Sprintf("blocs %v → %v", c.Blocks.From, c.Blocks.To)
	case c.Biomes != nil:
		return fmt.Sprintf("biomes %v → %v", c.Biomes.From, c.Biomes.To)
	case c.Surface != nil:
		return fmt.Sprintf("surface %v → %v", c.Surface.From, c.Surface.To)
	case c.Inventory:
		return "inventaire"
	case len(c.Attributes) > 0:
		return "attributs"
	case c.Position:
		return "position"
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
	return c.Blocks != nil || c.Biomes != nil || c.Surface != nil || c.Inventory || len(c.Attributes) > 0 || c.Position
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
