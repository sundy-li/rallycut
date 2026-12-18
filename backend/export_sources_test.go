package backend

import (
	"testing"

	"rallycut/backend/project"
)

func TestCheckExportSourcesSkipsEmptyVideo(t *testing.T) {
	p := project.New(project.Video{Path: "/videos/empty.mp4", Name: "empty.mp4", Duration: 20})
	second := p.AddSource(project.Video{Path: "/videos/game.mp4", Name: "game.mp4", Duration: 30})
	p.Sources[1].Rallies = []project.Rally{{ID: "r1", Start: 5, End: 8, Selected: true}}
	p.ActivateSource(second)
	if err := checkExportSources(p); err != nil {
		t.Fatalf("empty source blocked export: %v", err)
	}
	p.Sources[1].Rallies[0].Selected = false
	if err := checkExportSources(p); err == nil || err.Error() != "请至少选择一个回合" {
		t.Fatalf("all empty sources: %v", err)
	}
}
