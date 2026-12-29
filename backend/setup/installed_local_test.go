package setup

import (
	"context"
	"errors"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func TestWindowsRuntimeNeverDownloads(t *testing.T) {
	root, spec, _ := bundleFixture(t)
	if err := os.Remove(filepath.Join(root, "engine", "msvcp140.dll")); err != nil {
		t.Fatal(err)
	}
	events := make(chan State, 32)
	p := New(Options{DataDir: t.TempDir(), InstalledRoot: root, Bundle: &spec, Emit: func(s State) { events <- s }})
	p.useWindowsRuntime()
	p.Detect(context.Background())
	s := waitEvent(t, events, "failed")
	p.Wait()
	if s.Network || s.State == "ready" || s.Error == "" {
		t.Fatalf("broken Windows runtime was not reported offline: %+v", s)
	}
	p.Start(context.Background())
	s = waitEvent(t, events, "failed")
	p.Wait()
	if s.Network || !strings.Contains(s.Error, "环境自检未通过") {
		t.Fatalf("retry lost the Windows failure: %+v", s)
	}
	if _, err := os.Stat(p.runtimeDir()); !os.IsNotExist(err) {
		t.Fatal("Windows setup created a second runtime")
	}
	ctx, cancel := context.WithCancel(context.Background())
	cancel()
	if _, err := p.provision(ctx); !errors.Is(err, context.Canceled) {
		t.Fatalf("cancellation ignored: %v", err)
	}
}

func TestWindowsRuntimeMissingIsExplained(t *testing.T) {
	p := New(Options{DataDir: t.TempDir()})
	p.useWindowsRuntime()
	_, checks := p.inspect(context.Background())
	if allReady(checks) || !strings.Contains(checkDetail(checks, "verify"), "安装包") {
		t.Fatalf("missing runtime was not explained: %+v", checks)
	}
}

func TestUnpinnedLocalRuntimeStillVerifiesEveryFile(t *testing.T) {
	root, _, _ := bundleFixture(t)
	if err := verifyInstalledFiles(context.Background(), root, nil); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(root, "bin", "ffmpeg.exe"), []byte("broken"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := verifyInstalledFiles(context.Background(), root, nil); err == nil {
		t.Fatal("local builds silently trust corrupted executables")
	}
}
