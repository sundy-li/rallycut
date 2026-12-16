package analysis

import (
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"rallycut/backend/project"
	"rallycut/backend/runtimeenv"
)

// Discover only an installed payload, never a working-directory or PATH executable.
func nativeEngine(dataDir string) string {
	if override, ok := os.LookupEnv("RALLYCUT_NATIVE_ENGINE"); ok {
		return override
	}
	exe, err := os.Executable()
	if err != nil {
		return ""
	}
	var path string
	switch runtime.GOOS {
	case "darwin":
		dir := filepath.Dir(exe)
		if filepath.Base(dir) != "MacOS" || filepath.Base(filepath.Dir(dir)) != "Contents" {
			return ""
		}
		path = filepath.Join(filepath.Dir(dir), "Helpers", "rallycut-engine")
	case "windows":
		root := runtimeenv.Root(dataDir)
		if root == "" {
			return ""
		}
		path = filepath.Join(root, "engine", "rallycut-engine.exe")
	default:
		return ""
	}
	if info, err := os.Stat(path); err == nil && info.Mode().IsRegular() {
		return path
	}
	return ""
}

// The packaged FFmpeg only includes tested codecs. Decide before starting a
// task; never retry a failed/partial inference using another engine.
func nativeInput(v project.Video) bool {
	if v.Rotation != 0 || v.Width <= 0 || v.Height <= 0 || v.Width > 8192 || v.Height > 8192 || v.Width%128 != 0 || v.Height%72 != 0 {
		return false
	}
	if v.Codec != "h264" && v.Codec != "hevc" {
		return false
	}
	switch strings.ToLower(filepath.Ext(v.Path)) {
	case ".mp4", ".m4v", ".mov", ".mkv", ".avi", ".ts", ".m2ts":
		return true
	}
	return false
}

func workerEnvironment(v project.Video, model string) ([]string, bool) {
	env := PythonEnv()
	if _, explicit := os.LookupEnv("RALLYCUT_NATIVE_ENGINE"); explicit {
		return env, os.Getenv("RALLYCUT_NATIVE_ENGINE") != ""
	}
	if model == Model && nativeInput(v) && os.Getenv("RALLYCUT_DECODER") == "" {
		if path := nativeEngine(os.Getenv("RALLYCUT_DATA_DIR")); path != "" {
			return append(env, "RALLYCUT_NATIVE_ENGINE="+path), true
		}
	}
	return env, false
}
