package project

import "testing"

func TestTargetBitRateMatchesBalancePresets(t *testing.T) {
	cases := []struct {
		codec   string
		w, h    int
		fps     float64
		balance float64
		want    int64
	}{
		{"h264", 1920, 1080, 30, 0, 2_200_000},
		{"h264", 1920, 1080, 30, 50, 4_400_000},
		{"h264", 1920, 1080, 30, 100, 8_700_000},
		{"hevc", 1920, 1080, 30, 50, 2_800_000},
		{"hevc", 1280, 720, 30, 50, 1_500_000},
		{"h264", 3840, 2160, 60, 50, 20_700_000},
		{"hevc", 3840, 2160, 60, 50, 13_200_000},
		{"h264", 0, 0, 30, 50, 0},
	}
	for _, tc := range cases {
		if got := TargetBitRate(tc.codec, tc.w, tc.h, tc.fps, tc.balance); got != tc.want {
			t.Errorf("%s %dx%d balance %v: got %d want %d", tc.codec, tc.w, tc.h, tc.balance, got, tc.want)
		}
	}
}

func TestDefaultExportSettingsCompressesKnownVideo(t *testing.T) {
	p := New(Video{Path: "source.mp4", Width: 1920, Height: 1080, FPS: 30})
	if p.ExportSettings.Codec != "h264" || p.ExportSettings.BitRate != 4_400_000 || p.ExportSettings.Encoder != "auto" {
		t.Fatalf("unexpected defaults: %+v", p.ExportSettings)
	}
	legacy := New(Video{Path: "source.mp4"})
	if legacy.ExportSettings.BitRate != 0 {
		t.Fatalf("unknown video size must keep follow-source: %+v", legacy.ExportSettings)
	}
}
