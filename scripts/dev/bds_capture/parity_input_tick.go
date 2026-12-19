package main

import (
	"fmt"
	"sort"
)

// Ticks of the player's input. The Mojang schema types some packet fields as a `PlayerInputTick`
// (UpdatePlayerGameType, MovePlayer, CorrectPlayerMovePrediction, SetActorData, SetActorMotion, UpdateAttributes,
// MobEffect, MovementEffect): the server puts there the tick of the PlayerAuthInput the packet relates to. The bot
// counts its inputs from 0 on each server, so the raw values only match by chance; a comparison that lists the field
// in `input_tick` compares instead its distance to the last input the bot had sent when the packet arrived.

// inputMark: a PlayerAuthInput sent by the bot, with its tick and the time it left (ms since the connection).
type inputMark struct {
	Ms   uint64 `json:"ms"`
	Tick uint64 `json:"tick"`
}

// inputTickTolerance: ticks of distance treated as the same input. BDS 1.26.70.3 puts the last input it processed,
// one behind the last one the bot sent (the five `commandes/gamemode-*` harnesses); a second tick covers a loaded
// machine, where the input in flight can be two.
const inputTickTolerance = 2

// lastInputTick: tick of the last input the bot had sent at ms, false before the first one.
func (b *botSession) lastInputTick(ms uint64) (uint64, bool) {
	if b == nil {
		return 0, false
	}
	b.mu.Lock()
	defer b.mu.Unlock()
	i := sort.Search(len(b.inputs), func(i int) bool { return b.inputs[i].Ms > ms })
	if i == 0 {
		return 0, false
	}
	return b.inputs[i-1].Tick, true
}

// inputTickValue: value compared in place of a PlayerInputTick field. 0 stays 0 (packet unrelated to an input, the
// entities of the world); a tick within inputTickTolerance of the bot's last input becomes "$input_tick", any other
// keeps its distance ("$input_tick+230"), so that a server counter shows up as a difference.
func inputTickValue(v any, last uint64, known bool) any {
	tick, ok := v.(uint64)
	if !ok {
		if i, isInt := v.(int64); isInt && i >= 0 {
			tick, ok = uint64(i), true
		}
	}
	if !ok || tick == 0 || !known {
		return v
	}
	d := int64(tick) - int64(last)
	if d >= -inputTickTolerance && d <= inputTickTolerance {
		return "$input_tick"
	}
	return fmt.Sprintf("$input_tick%+d", d)
}

// applyInputTicks replaces in e the fields listed by paths with their inputTickValue.
func applyInputTicks(e any, paths []string, ms uint64, n *normalizer) {
	if len(paths) == 0 {
		return
	}
	last, known := n.bot.lastInputTick(ms)
	for _, path := range paths {
		setPath(e, pathParts(path), func(v any) any { return inputTickValue(v, last, known) })
	}
}

// setPath replaces the value at the path with f(value), in each element of a list it goes through (as maskPath).
func setPath(v any, parts []string, f func(any) any) {
	if l, ok := v.([]any); ok {
		for _, e := range l {
			setPath(e, parts, f)
		}
		return
	}
	m, ok := v.(map[string]any)
	if !ok || len(parts) == 0 {
		return
	}
	e, ok := m[parts[0]]
	if !ok {
		return
	}
	if len(parts) > 1 {
		setPath(e, parts[1:], f)
		return
	}
	m[parts[0]] = f(e)
}
