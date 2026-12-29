package setup

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"testing"
	"time"

	"rallycut/backend/analysis"
	"rallycut/backend/storage"
)

func cachedFixture(t *testing.T, events chan State) (*Provisioner, string, *readyReceipt) {
	t.Helper()
	root := t.TempDir()
	p := New(Options{DataDir: t.TempDir(), InstalledRoot: root, Bundle: &BundleSpec{ID: "unit-runtime"}, Emit: func(s State) { events <- s }})
	python := windowsEnginePath(root)
	snapshot := &readyReceipt{Schema: readyReceiptSchema, Identity: "unit-runtime-and-worker", Files: map[string]fileStamp{"python": {Bytes: 123, Modified: 1}}}
	p.snapshot = func(path string) (readyReceipt, error) {
		if path != python {
			t.Fatalf("wrong interpreter: %s", path)
		}
		return *snapshot, nil
	}
	return p, python, snapshot
}
func TestSecondBootNeverStartsHelpersOrEntersCheckingState(t *testing.T) {
	events := make(chan State, 16)
	p, python, _ := cachedFixture(t, events)
	p.saveReadiness(python)
	p.inspect = func(context.Context) (string, []CheckItem) {
		t.Fatal("cached boot launched full probes")
		return "", nil
	}
	p.run = func(context.Context) (string, error) { t.Fatal("cached boot launched installer"); return "", nil }
	p.Boot(context.Background())
	if p.Status().State != "ready" {
		t.Fatalf("cache not accepted: %+v", p.Status())
	}
	select {
	case s := <-events:
		if s.State != "ready" || s.Python != python {
			t.Fatalf("setup UI would flash: %+v", s)
		}
	default:
		t.Fatal("ready not published")
	}
	if len(events) != 0 {
		t.Fatal("cached boot emitted extra setup events")
	}
}
func TestChangedReceiptFallsBackToFullDetection(t *testing.T) {
	for _, change := range []string{"identity", "size", "mtime", "missing", "corrupt", "snapshot-error"} {
		t.Run(change, func(t *testing.T) {
			events := make(chan State, 16)
			p, python, snapshot := cachedFixture(t, events)
			p.saveReadiness(python)
			switch change {
			case "identity":
				snapshot.Identity = "different-model-or-runtime"
			case "size":
				snapshot.Files = map[string]fileStamp{"python": {Bytes: 124, Modified: 1}}
			case "mtime":
				snapshot.Files = map[string]fileStamp{"python": {Bytes: 123, Modified: 2}}
			case "missing":
				os.Remove(p.receiptPath())
			case "corrupt":
				os.WriteFile(p.receiptPath(), []byte("broken json"), 0600)
			case "snapshot-error":
				p.snapshot = func(string) (readyReceipt, error) { return readyReceipt{}, errors.New("runtime file missing") }
			}
			called := false
			p.inspect = func(context.Context) (string, []CheckItem) {
				called = true
				return "", []CheckItem{{ID: "python", Ready: false}}
			}
			p.Boot(context.Background())
			s := waitEvent(t, events, "required")
			p.Wait()
			if !called || s.State == "ready" {
				t.Fatal("changed environment incorrectly skipped validation")
			}
			if _, err := os.Stat(p.receiptPath()); !os.IsNotExist(err) {
				t.Fatal("stale receipt was not invalidated")
			}
		})
	}
}
func TestExplicitRecheckIgnoresSuccessfulCache(t *testing.T) {
	events := make(chan State, 16)
	p, python, _ := cachedFixture(t, events)
	p.saveReadiness(python)
	p.inspect = func(context.Context) (string, []CheckItem) {
		return "", []CheckItem{{ID: "python", Ready: true}, {ID: "media", Ready: true}, {ID: "packages", Ready: true}, {ID: "model", Ready: true}, {ID: "verify", Ready: false, Detail: "forward failed"}}
	}
	p.Detect(context.Background())
	waitEvent(t, events, "failed")
	p.Wait()
	if _, err := os.Stat(p.receiptPath()); !os.IsNotExist(err) {
		t.Fatal("failed recheck left cached success")
	}
}
func TestSuccessOnlyWritesReceiptAfterVerifiedRun(t *testing.T) {
	events := make(chan State, 16)
	p, python, _ := cachedFixture(t, events)
	p.inspect = func(context.Context) (string, []CheckItem) {
		return "", []CheckItem{{ID: "python", Ready: true}, {ID: "media", Ready: true}, {ID: "packages", Ready: true}, {ID: "model", Ready: true}, {ID: "verify", Ready: false, Detail: "forward failed"}}
	}
	p.run = func(context.Context) (string, error) { return "", errors.New("forward failed") }
	p.Start(context.Background())
	waitEvent(t, events, "failed")
	p.Wait()
	if _, err := os.Stat(p.receiptPath()); !os.IsNotExist(err) {
		t.Fatal("cached a failed setup")
	}
	p.run = func(context.Context) (string, error) { return python, nil }
	p.inspect = func(context.Context) (string, []CheckItem) {
		return python, []CheckItem{{ID: "media", Ready: true}, {ID: "verify", Ready: true}}
	}
	p.Start(context.Background())
	waitEvent(t, events, "ready")
	p.Wait()
	var receipt readyReceipt
	if err := storage.ReadJSON(p.receiptPath(), &receipt); err != nil {
		t.Fatal(err)
	}
	if receipt.Identity == "" {
		t.Fatal("missing successful runtime identity")
	}
}
func TestLightweightSnapshotTracksPinnedExecutableChanges(t *testing.T) {
	root, spec, manifest := bundleFixture(t)
	p := New(Options{DataDir: t.TempDir(), InstalledRoot: root, Bundle: &spec})
	engine := windowsEnginePath(root)
	if _, err := p.readinessSnapshot(engine); err == nil {
		t.Fatal("accepted an unverified model")
	}
	model, err := os.ReadFile(filepath.Join("..", "..", "models", "derived", analysis.ONNXModelFile))
	if err != nil {
		t.Skip("pinned ONNX model is not available on this machine")
	}
	name := "models/" + analysis.ONNXModelFile
	if err := os.WriteFile(analysis.ONNXModelPath(engine), model, 0600); err != nil {
		t.Fatal(err)
	}
	manifest.Files[name] = bundleFile{SHA256: hashBytes(model), Bytes: int64(len(model))}
	spec = writeManifest(t, root, manifest)
	first, err := p.readinessSnapshot(engine)
	if err != nil {
		t.Fatal(err)
	}
	library := filepath.Join(root, "engine", analysis.ORTLibraryFile)
	stamp := time.Unix(1_000_000, 0)
	if err := os.Chtimes(library, stamp, stamp); err != nil {
		t.Fatal(err)
	}
	second, err := p.readinessSnapshot(engine)
	if err != nil {
		t.Fatal(err)
	}
	key := receiptPathKey(library)
	if first.Files[key] == second.Files[key] {
		t.Fatal("changed ONNX Runtime library kept the same receipt")
	}
	spec.ManifestSHA256 = hashBytes(nil)
	if _, err := p.readinessSnapshot(engine); err == nil {
		t.Fatal("accepted a runtime outside the embedded pin")
	}
}

// Local/dev builds embed an empty bundle catalog. They still run next to the
// installed runtime and must not re-run the media/model probes on every launch.
func TestLocalBuildWithoutBundleCatalogStillCachesReadiness(t *testing.T) {
	events := make(chan State, 16)
	root := t.TempDir()
	p := New(Options{DataDir: t.TempDir(), InstalledRoot: root, Emit: func(s State) { events <- s }})
	python := windowsEnginePath(root)
	snapshot := readyReceipt{Schema: readyReceiptSchema, Identity: "local-runtime", Files: map[string]fileStamp{"python": {Bytes: 1, Modified: 1}}}
	p.snapshot = func(path string) (readyReceipt, error) {
		if path != python {
			t.Fatalf("wrong interpreter: %s", path)
		}
		return snapshot, nil
	}
	p.saveReadiness(python)
	p.inspect = func(context.Context) (string, []CheckItem) {
		t.Fatal("cached boot launched full probes")
		return "", nil
	}
	p.Boot(context.Background())
	state := p.Status()
	if state.State != "ready" || state.RuntimeMode != "native" || state.Python != python {
		t.Fatalf("local build did not reuse readiness: %+v", state)
	}
}
