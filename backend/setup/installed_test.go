package setup

import (
	"context"
	"os"
	"path/filepath"
	"runtime"
	"testing"
	"time"

	"rallycut/backend/analysis"
	"rallycut/backend/runtimeenv"
)

// Uses the actual NSIS-expanded directory on the Windows runner, not the ZIP
// and not a developer Python. This is a runtime test, not a native GUI test.
func TestInstalledRuntimeFirstUse(t *testing.T) {
	root := os.Getenv("RALLYCUT_INSTALLED_ROOT")
	if root == "" {
		t.Skip("requires an installed Windows preview")
	}
	dir := t.TempDir()
	t.Setenv("RALLYCUT_DATA_DIR", dir)
	events := make(chan State, 32)
	p := New(Options{DataDir: dir, InstalledRoot: root, Emit: func(s State) {
		select {
		case events <- s:
		default:
		}
	}})
	spec := p.bundleSpec()
	if spec == nil {
		t.Fatal("missing embedded release pin")
	}
	if runtimeenv.BundledID() != spec.ID {
		t.Fatal("application installer identity does not match environment pin")
	}
	exe := filepath.Join(filepath.Dir(filepath.Dir(root)), "RallyCut.exe")
	if runtimeenv.InstalledAt(exe, spec.ID) != root {
		t.Fatal("application cannot locate this installed payload")
	}
	t.Setenv("PATH", "")
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
	defer cancel()
	p.Detect(ctx)
	var before State
	for {
		select {
		case state := <-events:
			if state.State != "checking" {
				before = state
			}
		case <-ctx.Done():
			t.Fatal(ctx.Err())
		}
		if before.State != "" {
			break
		}
	}
	p.Wait()
	if before.RuntimeMode != "native" || before.State == "ready" {
		t.Fatalf("Windows first-use incorrectly reported analysis ready: %+v", before)
	}
	if checkReady(before.Checks, "model") {
		t.Fatalf("Windows claimed a Core ML model is ready: %+v", before)
	}
	if analysis.CoreMLSupported() {
		t.Fatal("Windows runner unexpectedly reported Apple Silicon Core ML")
	}
	if _, err := os.Stat(p.runtimeDir()); !os.IsNotExist(err) {
		t.Fatal("local detection wrote a second environment")
	}
	if runtime.GOOS == "windows" {
		if _, err := os.Stat(filepath.Join(root, "python", "python.exe")); err != nil {
			t.Fatal("installer did not expand the private runtime payload")
		}
	}
	t.Log("PASS: installed payload is found; first-use stays on native checks and does not claim Windows analysis is ready")
}
