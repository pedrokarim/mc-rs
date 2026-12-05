//go:build !windows

package main

import (
	"errors"
	"time"
)

// procStats : la mesure du processus n'est écrite que pour Windows, seul système où tourne le banc (BDS y est
// lancé en bedrock_server.exe).
type procStats struct {
	peakWorkingSet float64
}

func openProcStats(int) (*procStats, error) {
	return nil, errors.New("mesure du CPU et de la mémoire écrite pour Windows seulement")
}

func (p *procStats) cpu() (time.Duration, error) { return 0, errors.ErrUnsupported }
func (p *procStats) memory() (float64, float64)  { return 0, 0 }
func (p *procStats) sampleMemory()               {}
func (p *procStats) close()                      {}
