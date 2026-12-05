package main

import "testing"

func TestIsBackgroundLine(t *testing.T) {
	cases := map[string]bool{
		"23:59:13.960  INFO mc_rs_server::commands: [CMD] Console: gamerule sendCommandFeedback false":              true,
		"23:59:15.703  INFO mc_rs_raknet::session: recv 127.0.0.1:60535 ok":                                         true,
		"23:59:17.848  INFO watchdog: alive: heartbeat=284484":                                                      true,
		"23:58:38.195  INFO mc_rs_server::commands::execution: Game rule doDaylightCycle has been updated to false": false,
		"[2026-12-05 22:10:05:123 INFO] Game rule doDaylightCycle has been updated to false":                        false,
	}
	for line, want := range cases {
		if got := isBackgroundLine(line); got != want {
			t.Errorf("isBackgroundLine(%q) = %v, attendu %v", line, got, want)
		}
	}
}
