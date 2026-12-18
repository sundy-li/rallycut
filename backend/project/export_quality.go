package project

import "math"

// TargetBitRate maps a 0..100 compression/quality balance to an average video
// bitrate. The ranges mirror frontend/src/exportQuality.ts. Unknown dimensions
// return 0 so legacy callers keep the follow-source behavior.
func TargetBitRate(codec string, width, height int, fps, balance float64) int64 {
	if width <= 0 || height <= 0 {
		return 0
	}
	if fps <= 0 {
		fps = 30
	}
	low, high := 0.035, 0.14 // H.264 bits per pixel per frame
	if codec == "hevc" {
		low, high = 0.022, 0.09
	}
	if math.IsNaN(balance) {
		balance = 50
	}
	balance = math.Min(100, math.Max(0, balance))
	bpp := low * math.Pow(high/low, balance/100)
	const reference = 1920 * 1080 * 30
	pixelRate := float64(width) * float64(height) * fps
	// Sublinear scaling keeps 4K/60fps defaults practical instead of 8x 1080p.
	bits := float64(reference) * bpp * math.Pow(pixelRate/float64(reference), 0.75)
	bits = math.Min(200_000_000, math.Max(500_000, bits))
	return int64(math.Round(bits/100_000) * 100_000)
}

// DefaultExportSettings provides a balanced compressed default for new
// projects while preserving universal H.264 playback compatibility.
func DefaultExportSettings(v Video) ExportSettings {
	return ExportSettings{
		Codec:   "h264",
		Encoder: "auto",
		BitRate: TargetBitRate("h264", v.Width, v.Height, v.FPS, 50),
	}
}
