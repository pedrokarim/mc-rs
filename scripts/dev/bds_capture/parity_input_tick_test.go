package main

import "testing"

func TestInputTickValue(t *testing.T) {
	b := &botSession{inputs: []inputMark{{Ms: 100, Tick: 318}, {Ms: 150, Tick: 319}, {Ms: 200, Tick: 320}}}
	n := &normalizer{bot: b}
	cases := []struct {
		ms   uint64
		tick any
		want any
	}{
		// BDS 1.26.70.3, gamemode-creative: the last input processed, one behind the last one sent.
		{210, uint64(319), "$input_tick"},
		{210, uint64(317), "$input_tick-3"},
		// The server's own counter (mc-rs before the fix) is far from any input of the bot.
		{210, uint64(552), "$input_tick+232"},
		// 0: packet unrelated to an input, kept as it is.
		{210, uint64(0), uint64(0)},
		// Before the first input nothing is known: the raw value stays.
		{50, uint64(5), uint64(5)},
	}
	for _, c := range cases {
		e := map[string]any{"Tick": c.tick}
		applyInputTicks(e, []string{"Tick"}, c.ms, n)
		if e["Tick"] != c.want {
			t.Errorf("Tick %v at %d ms: %v, want %v", c.tick, c.ms, e["Tick"], c.want)
		}
	}
}
