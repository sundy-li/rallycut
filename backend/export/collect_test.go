package export

import (
	"context"
	"path/filepath"
	"testing"

	"rallycut/backend/project"
)

func TestCollectSkipsSourcesWithoutSelectedRallies(t *testing.T) {
	p := project.New(project.Video{Path: "/videos/empty.mp4", Name: "empty.mp4", Fingerprint: "fp-empty", Duration: 20})
	p.Rules = project.Rules{PreRoll: .5, PostRoll: .8}
	second := p.AddSource(project.Video{Path: "/videos/game.mp4", Name: "game.mp4", Fingerprint: "fp-game", Duration: 30, HasAudio: true})
	p.Sources[1].Rallies = []project.Rally{{ID: "r1", Start: 5, End: 8, Selected: true}}
	p.ActivateSource(second)

	jobs, normalize, audio, fingerprints, err := collect(p)
	if err != nil {
		t.Fatal(err)
	}
	if len(jobs) != 1 || jobs[0].Path != "/videos/game.mp4" || jobs[0].Span.Start != 4.5 || jobs[0].Span.End != 8.8 {
		t.Fatalf("unexpected jobs: %+v", jobs)
	}
	if normalize || !audio {
		t.Fatalf("normalize=%v audio=%v, want false/true", normalize, audio)
	}
	if len(fingerprints) != 1 || fingerprints["/videos/game.mp4"] != "fp-game" {
		t.Fatalf("fingerprints for empty source must be skipped: %v", fingerprints)
	}
}

func TestRunWithRejectsAllEmptySources(t *testing.T) {
	p := project.New(project.Video{Path: "/videos/empty.mp4", Name: "empty.mp4", Duration: 20})
	output := filepath.Join(t.TempDir(), "out.mp4")
	if err := RunWith(context.Background(), p, output, Options{}, func(float64, string) {}); err == nil || err.Error() != "没有选中的回合" {
		t.Fatalf("err = %v", err)
	}
}
