package project

import "testing"

func TestVideoTableValidation(t *testing.T) {
	p := &Project{SchemaVersion: SchemaVersion, ID: "p", Video: Video{Path: "/v.mp4", Duration: 10}}
	p.Rules = DefaultRules()
	p.ExportSettings = ExportSettings{}.Normalized()
	p.SyncActive()
	if err := p.Validate(); err != nil {
		t.Fatalf("baseline: %v", err)
	}
	p.Video.Table = []float64{0.25, 0.65, 0.7, 0.95}
	if err := p.Validate(); err != nil {
		t.Fatalf("valid table rejected: %v", err)
	}
	for _, bad := range [][]float64{{0.7, 0.65, 0.25, 0.95}, {0.1, 0.2, 0.3}, {0, 0, 1, 1.5}} {
		p.Video.Table = bad
		if p.Validate() == nil {
			t.Errorf("accepted invalid table %v", bad)
		}
	}
}
