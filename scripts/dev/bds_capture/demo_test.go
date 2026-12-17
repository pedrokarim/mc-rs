package main

import "testing"

func TestDemoExpand(t *testing.T) {
	d := &demoRun{bot: &botSession{name: "Bot"}, viewer: "Viewer", anchor: [3]int32{10, 68, -4}}
	got := d.expand("/fill {ox-8} {oy} {oz+3} {ox} {oy+12} {oz} air; /camera {viewer} set minecraft:free facing {bot}")
	want := "/fill 2 68 -1 10 80 -4 air; /camera Viewer set minecraft:free facing Bot"
	if got != want {
		t.Fatalf("expand : %q, attendu %q", got, want)
	}
}

func TestCameraShotCommand(t *testing.T) {
	cases := []struct {
		shot cameraShot
		want string
	}{
		{cameraShot{Ease: 4, Pos: &[3]float64{1, 30, -2.5}, Facing: []byte(`[0, 0, 0]`)},
			"/camera {viewer} set minecraft:free ease 4.0 in_out_sine pos 11.0 98.0 -6.5 facing 10.0 68.0 -4.0"},
		{cameraShot{Pos: &[3]float64{0, 3, 0}, Facing: []byte(`"{bot}"`)},
			"/camera {viewer} set minecraft:free pos 10.0 71.0 -4.0 facing {bot}"},
		{cameraShot{Fade: &[3]float64{0.5, 1, 0.5}, Color: &[3]int{0, 0, 0}}, "/camera {viewer} fade time 0.5 1.0 0.5 color 0 0 0"},
		{cameraShot{Target: "{bot}"}, "/camera {viewer} target_entity {bot}"},
		{cameraShot{Clear: true}, "/camera {viewer} clear"},
	}
	for _, c := range cases {
		got, err := c.shot.command([3]float32{10, 68, -4})
		if err != nil || got != c.want {
			t.Errorf("command : %q (%v), attendu %q", got, err, c.want)
		}
	}
}
