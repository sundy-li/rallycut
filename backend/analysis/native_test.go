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

func TestNativeInput(t *testing.T) {
	v := project.Video{Path: "球赛.MP4", Width: 1920, Height: 1080, Codec: "hevc"}
	if !nativeInput(v) {
		t.Fatal("expected native stream")
	}
	for _, change := range []func(*project.Video){
		func(p *project.Video) { p.Width = 720 }, func(p *project.Video) { p.Rotation = 90 },
		func(p *project.Video) { p.Codec = "av1" }, func(p *project.Video) { p.Path = "clip.webm" },
	} {
		p := v
		change(&p)
		if nativeInput(p) {
			t.Fatal("unsupported input passed", p)
		}
	}
}

func TestNativeEmbeddedWorker(t *testing.T) {
	if os.Getenv("RALLYCUT_NATIVE_E2E") != "1" {
		t.Skip("explicit native E2E only")
	}
	root, err := filepath.Abs("../..")
	if err != nil {
		t.Fatal(err)
	}
	t.Setenv("RALLYCUT_COREML_MODEL", filepath.Join(root, "models/derived/BlurBall.mlpackage"))
	var worker string
	if !Standalone() {
		var err error
		worker, err = vision.Install(t.TempDir())
		if err != nil {
			t.Fatal(err)
		}
	}
	ctx, cancel := context.WithTimeout(context.Background(), time.Minute)
	defer cancel()
	v := project.Video{Path: filepath.Join(root, "site/public/media/rallycut-demo.mp4"), Duration: 29.439, HasAudio: true, Width: 1280, Height: 720, Codec: "h264"}
	python := filepath.Join(root, ".venv/bin/python")
	if Standalone() {
		python = filepath.Join(t.TempDir(), "no-python")
		if err := VerifyStandalone(ctx, os.Getenv("RALLYCUT_DATA_DIR")); err != nil {
			t.Fatal(err)
		}
	}
	var updates int
	result, err := RunStreaming(ctx, python, worker, v, func(float64, string) {}, nil, func(s Stream) { updates++ })
	if err != nil {
		t.Fatal(err)
	}
	if result.Model != Model || result.Summary.Method != Model || result.Summary.WeightsSHA256 != WeightsSHA256 {
		t.Fatal("unexpected native model identity")
	}
	t.Logf("%s: %d frames, %d tracks, %d rallies", result.Model, result.Summary.DecodedFrames, len(result.Tracks), len(result.Rallies))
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
