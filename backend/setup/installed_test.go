package setup

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"

	"rallycut/backend/analysis"
	"rallycut/backend/runtimeenv"
)

// Uses the actual NSIS-expanded directory on the Windows runner. This is a
// runtime test, not a native GUI test.
func TestInstalledRuntimeFirstUse(t *testing.T) {
	root := os.Getenv("RALLYCUT_INSTALLED_ROOT")
	if root == "" {
		t.Skip("requires an installed Windows preview")
	}
	if !analysis.ONNXSupported() {
		t.Fatal("Windows runner is not using ONNX Runtime")
	}
	dir := filepath.Join(t.TempDir(), "用户 数据")
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	t.Setenv("RALLYCUT_DATA_DIR", dir)
	p := New(Options{DataDir: dir, InstalledRoot: root})
	p.useWindowsRuntime()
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
	if _, err := os.Stat(filepath.Join(root, "python")); !os.IsNotExist(err) {
		t.Fatal("installer still ships Python")
	}
	ctx, cancel := context.WithTimeout(context.Background(), 5*time.Minute)
	defer cancel()
	p.Boot(ctx)
	p.Wait()
	if s := p.Status(); s.State != "ready" || s.RuntimeMode != "native" || !allReady(s.Checks) {
		t.Fatalf("installed Windows runtime is not ready: %+v", s)
	}
	if _, err := os.Stat(p.receiptPath()); err != nil {
		t.Fatal("readiness receipt was not saved")
	}
	if _, err := os.Stat(p.runtimeDir()); !os.IsNotExist(err) {
		t.Fatal("local detection wrote a second environment")
	}
	again := New(Options{DataDir: dir, InstalledRoot: root})
	again.useWindowsRuntime()
	again.inspect = func(context.Context) (string, []CheckItem) {
		t.Error("second launch repeated the full check")
		return "", nil
	}
	again.Boot(ctx)
	if s := again.Status(); s.State != "ready" {
		t.Fatalf("second launch missed the readiness cache: %+v", s)
	}
	again.Wait()
}
