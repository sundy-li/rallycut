package integration

import (
	"context"
	"os"
	"os/exec"
	"path/filepath"
	"rallycut/backend/analysis"
	exporter "rallycut/backend/export"
	"rallycut/backend/media"
	"rallycut/backend/project"
	"rallycut/backend/storage"
	"testing"
)

// Synthetic media only; no copyrighted footage or downloaded models required.
func TestImportAnalyzeEditSaveExport(t *testing.T) {
	for _, name := range []string{"ffmpeg", "ffprobe"} {
		if _, err := exec.LookPath(media.Binary(name)); err != nil {
			t.Skip(name + " unavailable")
		}
	}
	dir := t.TempDir()
	source := filepath.Join(dir, "source with spaces.mp4")
	ctx := context.Background()
	cmd := exec.CommandContext(ctx, media.Binary("ffmpeg"), "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=960x540:r=30:d=10", "-f", "lavfi", "-i", "sine=frequency=880:duration=10", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", source)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("fixture: %s %v", out, err)
	}
	v, err := media.Inspect(ctx, source)
	if err != nil {
		t.Fatal(err)
	}
	if !v.HasAudio || v.FPS != 30 || v.Width != 960 {
		t.Fatalf("bad metadata %+v", v)
	}
	// Analysis itself is covered by the Rust engine regressions and the explicit
	// native E2E test; this integration case exercises import -> edit -> export.
	result := &analysis.Result{Model: analysis.Model, Rallies: []project.Rally{{ID: "visual-00001", Start: 1, End: 2, Confidence: .5, Score: 60}}}
	p := project.New(v)
	p.RawRallies = result.Rallies
	p.Model = result.Model
	p.Rallies = []project.Rally{{ID: "a", Start: .5, End: 1.5, Selected: true, Edited: true}, {ID: "b", Start: 3, End: 4, Selected: true, Edited: true}}
	p.ManualTimeline = true
	p.Rules = project.Rules{PreRoll: .1, PostRoll: .2}
	path := filepath.Join(dir, "p-rallycut.json")
	if err := storage.WriteJSON(path, p); err != nil {
		t.Fatal(err)
	}
	p, err = storage.Load(path)
	if err != nil {
		t.Fatal(err)
	}
	output := filepath.Join(dir, "highlights.mp4")
	if err := exporter.Run(ctx, p, output, func(float64, string) {}); err != nil {
		t.Fatal(err)
	}
	out, err := media.Probe(ctx, output)
	if err != nil {
		t.Fatal(err)
	}
	if !out.HasAudio || out.Duration < 2.4 || out.Duration > 2.9 || out.Codec != "h264" {
		t.Fatalf("invalid export: %+v", out)
	}
	if err := exporter.Run(ctx, p, output, func(float64, string) {}); err == nil {
		t.Fatal("existing output overwritten")
	}
	// Explicit overwrite (desktop after the native replace prompt) swaps in the
	// new export; a cancelled overwrite leaves the old file intact.
	before, _ := os.ReadFile(output)
	cancelled, cancel := context.WithCancel(ctx)
	cancel()
	if err := exporter.RunWith(cancelled, p, output, exporter.Options{Overwrite: true}, func(float64, string) {}); err == nil {
		t.Fatal("cancellation ignored")
	}
	if after, _ := os.ReadFile(output); string(after) != string(before) {
		t.Fatal("cancelled overwrite damaged the existing export")
	}
	p.Rallies[1].Selected = false
	if err := exporter.RunWith(ctx, p, output, exporter.Options{Overwrite: true}, func(float64, string) {}); err != nil {
		t.Fatal(err)
	}
	if out, err := media.Probe(ctx, output); err != nil || out.Duration > 1.6 {
		t.Fatalf("overwrite did not replace the export: %+v %v", out, err)
	}
	if err := exporter.RunWith(ctx, p, p.Video.Path, exporter.Options{Overwrite: true}, func(float64, string) {}); err == nil {
		t.Fatal("overwrote the source video")
	}
	p.Rallies[1].Selected = true
	bad := filepath.Join(dir, "cancelled.mp4")
	if err := exporter.Run(cancelled, p, bad, func(float64, string) {}); err == nil {
		t.Fatal("cancellation ignored")
	}
	if _, err := os.Stat(bad); !os.IsNotExist(err) {
		t.Fatal("cancelled task left a published output")
	}
}

func TestSilentVideoExport(t *testing.T) {
	if _, err := exec.LookPath(media.Binary("ffmpeg")); err != nil {
		t.Skip("ffmpeg unavailable")
	}
	dir := filepath.Join(t.TempDir(), "中文 空格 #100% & 视频")
	if err := os.MkdirAll(dir, 0700); err != nil {
		t.Fatal(err)
	}
	source := filepath.Join(dir, "静音 对拉 🏓.mp4")
	cmd := exec.Command(media.Binary("ffmpeg"), "-v", "error", "-f", "lavfi", "-i", "color=c=green:s=160x90:r=24:d=2", "-c:v", "libx264", source)
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("fixture: %s %v", out, err)
	}
	v, err := media.Inspect(context.Background(), source)
	if err != nil {
		t.Fatal(err)
	}
	p := project.New(v)
	p.Rallies = []project.Rally{{ID: "a", Start: .2, End: 1.5, Selected: true}}
	if err := exporter.Run(context.Background(), p, filepath.Join(dir, "out.mp4"), func(float64, string) {}); err != nil {
		t.Fatal(err)
	}
}
