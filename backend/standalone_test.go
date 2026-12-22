package backend

import "testing"

func TestStandaloneDependencies(t *testing.T) {
	t.Setenv("RALLYCUT_RUNTIME", "rust-local")
	app := NewApp()
	for _, state := range []State{app.GetState(), app.RefreshDependencies()} {
		for _, key := range []string{"python3", "opencv_numpy", "blurball_weights_torch"} {
			if _, ok := state.Dependencies[key]; ok {
				t.Errorf("unexpected dependency %s in native mode", key)
			}
		}
		for _, key := range []string{"ffmpeg", "ffprobe"} {
			if _, ok := state.Dependencies[key]; !ok {
				t.Errorf("missing dependency %s", key)
			}
		}
	}
}
