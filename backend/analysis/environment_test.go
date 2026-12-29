package analysis

import (
	"os"
	"path/filepath"
	"testing"
)

func TestCoreMLPackagePathIsAbsoluteOutsideRepositoryCwd(t *testing.T) {
	// Finder / installed engines do not necessarily run in the repository CWD.
	t.Chdir(t.TempDir())
	dataDir := t.TempDir()
	got := CoreMLPackagePath(dataDir)
	want := filepath.Join(dataDir, "models", Model+".mlpackage")
	if got != want || !filepath.IsAbs(got) {
		t.Fatalf("package path %q, want absolute %q", got, want)
	}
}

func TestStandaloneModelFilesWithLocalPackage(t *testing.T) {
	if os.Getenv("RALLYCUT_RUN_MODEL_TESTS") != "1" {
		t.Skip("explicit opt-in for verified local Core ML package")
	}
	dataDir := os.Getenv("RALLYCUT_DATA_DIR")
	if dataDir == "" {
		t.Skip("set RALLYCUT_DATA_DIR to a data directory with models/rallyball-s1617.mlpackage")
	}
	t.Chdir(t.TempDir())
	if err := VerifyCoreMLFiles(dataDir); err != nil {
		t.Fatal(err)
	}
}
