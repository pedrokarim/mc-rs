package main

import (
	"fmt"
	"os"
	"strings"
)

// Rapport Markdown : le tableau d'état est écrit entre deux marqueurs du document, le reste du document
// (méthode, ajout d'un harnais) est écrit à la main et conservé.
const (
	reportBegin = "<!-- parity:début (écrit par bds-capture parity, ne pas modifier à la main) -->"
	reportEnd   = "<!-- parity:fin -->"
)

func markdownReport(path string, suites []*suite, results []harnessResult) string {
	var b strings.Builder
	passed := 0
	for _, r := range results {
		if r.Pass {
			passed++
		}
	}
	fmt.Fprintf(&b, "%s\n\n", reportBegin)
	fmt.Fprintf(&b, "**%d harnais, %d réussis, %d échoués.**\n\n", len(results), passed, len(results)-passed)
	for _, s := range suites {
		fmt.Fprintf(&b, "### Suite `%s`\n\n", s.Suite)
		if s.Description != "" {
			fmt.Fprintf(&b, "%s Fichier : `harnesses/%s`.\n\n", s.Description, s.file)
		}
		fmt.Fprintf(&b, "| Harnais | Domaine | Résultat | Écart |\n|---|---|---|---|\n")
		for _, r := range results {
			if r.Suite != s.Suite {
				continue
			}
			status := "réussi"
			summary := ""
			if !r.Pass {
				status = "**échoué**"
				summary = summarize(r.Diffs)
			}
			if r.Known != "" && !r.Pass {
				summary = r.Known + " " + summary
			}
			fmt.Fprintf(&b, "| `%s` | %s | %s | %s |\n", r.Name, r.Domain, status, cell(summary))
		}
		b.WriteString("\n")
	}
	var failures []harnessResult
	for _, r := range results {
		if !r.Pass {
			failures = append(failures, r)
		}
	}
	var noted []harnessResult
	for _, r := range results {
		if len(r.Notes) > 0 {
			noted = append(noted, r)
		}
	}
	if len(noted) > 0 {
		b.WriteString("### Ajouts de mc-rs\n\n")
		b.WriteString("Valeurs que mc-rs envoie en plus de BDS, voulues : elles ne font pas échouer le harnais.\n\n")
		for _, r := range noted {
			fmt.Fprintf(&b, "#### `%s/%s`\n\n```text\n", r.Suite, r.Name)
			for _, n := range r.Notes {
				b.WriteString(n + "\n")
			}
			b.WriteString("```\n\n")
		}
	}
	if len(failures) > 0 {
		b.WriteString("### Détail des écarts\n\n")
		for _, r := range failures {
			fmt.Fprintf(&b, "#### `%s/%s`\n\n", r.Suite, r.Name)
			if r.Description != "" {
				fmt.Fprintf(&b, "%s\n\n", r.Description)
			}
			if r.Known != "" {
				fmt.Fprintf(&b, "Écart connu : %s\n\n", r.Known)
			}
			b.WriteString("```text\n")
			for i, d := range r.Diffs {
				if i == 25 {
					fmt.Fprintf(&b, "… %d écart(s) de plus\n", len(r.Diffs)-25)
					break
				}
				b.WriteString(d + "\n")
			}
			b.WriteString("```\n\n")
		}
	}
	b.WriteString(reportEnd)

	table := b.String()
	old, err := os.ReadFile(path)
	if err == nil {
		text := string(old)
		i := strings.Index(text, reportBegin)
		j := strings.Index(text, reportEnd)
		if i >= 0 && j > i {
			return text[:i] + table + text[j+len(reportEnd):]
		}
		return strings.TrimRight(text, "\n") + "\n\n" + table + "\n"
	}
	return "# Parité avec BDS\n\n" + table + "\n"
}

// summarize : premier écart et nombre total, pour la colonne du tableau.
func summarize(diffs []string) string {
	if len(diffs) == 0 {
		return ""
	}
	s := diffs[0]
	if r := []rune(s); len(r) > 220 {
		s = string(r[:220]) + "…"
	}
	if len(diffs) > 1 {
		s += fmt.Sprintf(" (%d écarts)", len(diffs))
	}
	return s
}

func cell(s string) string {
	s = strings.ReplaceAll(s, "|", "\\|")
	return strings.ReplaceAll(s, "\n", " ")
}
