package analysis

import (
	"context"
	"os"
	"path/filepath"
	"rallycut/backend/project"
	"rallycut/vision"
	"testing"
	"time"
)

func TestNativeIdentity(t *testing.T) {
	dir := t.TempDir()
	t.Setenv("RALLYCUT_NATIVE_ENGINE", "")
	original := BackendIdentity(dir)
	bin := filepath.Join(dir, "engine")
	t.Setenv("RALLYCUT_NATIVE_ENGINE", bin)
	if err := os.WriteFile(bin, []byte("one"), 0600); err != nil {
		t.Fatal(err)
	}
	first := BackendIdentity(dir)
	if err := os.WriteFile(bin, []byte("two"), 0600); err != nil {
		t.Fatal(err)
	}
	if first == original || first == BackendIdentity(dir) {
		t.Fatal("native executable must isolate cache entries")
	}
}

func TestNativeEmbeddedWorker(t *testing.T) {
	if os.Getenv("RALLYCUT_NATIVE_ENGINE") == "" || os.Getenv("RALLYCUT_NATIVE_E2E") != "1" {
		t.Skip("explicit native E2E only")
	}
	root, err := filepath.Abs("../..")
	if err != nil {
		t.Fatal(err)
	}
	t.Setenv("RALLYCUT_COREML_MODEL", filepath.Join(root, "models/derived/BlurBall.mlpackage"))
	worker, err := vision.Install(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	v := project.Video{Path: filepath.Join(root, "site/public/media/rallycut-demo.mp4"), Duration: 29.439, HasAudio: true}
	python := filepath.Join(root, ".venv/bin/python")
	var updates int
	result, err := RunStreaming(ctx, python, worker, v, func(float64, string) {}, nil, func(s Stream) { updates++ })
	if err != nil {
		t.Fatal(err)
	}
	if updates < 2 || result.Summary.Decoder != "rust-ffmpeg" || result.Summary.CameraCuts != 2 || len(result.Tracks) == 0 {
		t.Fatal("missing live preview, tracks or cuts")
	}
	child, stop := context.WithCancel(ctx)
	defer stop()
	_, err = RunStreaming(child, python, worker, v, func(float64, string) {}, nil, func(s Stream) { stop() })
	if err != context.Canceled {
		t.Fatalf("native cancellation: %v", err)
	}
}
