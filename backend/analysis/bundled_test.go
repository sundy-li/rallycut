package analysis

import (
	"os"
	"path/filepath"
	"testing"
)

func TestInstallBundledCoreMLCopiesVerifiedPackage(t *testing.T) {
	src := os.Getenv("RALLYCUT_COREML_PACKAGE")
	if src == "" {
		home, err := os.UserHomeDir()
		if err != nil {
			t.Fatal(err)
		}
		src = filepath.Join(home, "Library/Application Support/RallyCut-RallyBall-S1617/models", Model+".mlpackage")
	}
	if err := VerifyCoreMLPackage(src); err != nil {
		t.Skip("verified local Core ML package is required")
	}
	t.Setenv("RALLYCUT_BUNDLED_COREML", src)
	dataDir := t.TempDir()
	if err := InstallBundledCoreML(dataDir); err != nil {
		t.Fatal(err)
	}
	if err := VerifyCoreMLFiles(dataDir); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(CoreMLPackagePath(dataDir), "Manifest.json"), []byte("tampered"), 0600); err != nil {
		t.Fatal(err)
	}
	if err := InstallBundledCoreML(dataDir); err != nil {
		t.Fatal(err)
	}
	if err := VerifyCoreMLFiles(dataDir); err != nil {
		t.Fatal(err)
	}
}

func TestInstallBundledCoreMLRejectsMissingBundle(t *testing.T) {
	t.Setenv("RALLYCUT_BUNDLED_COREML", filepath.Join(t.TempDir(), "missing.mlpackage"))
	if err := InstallBundledCoreML(t.TempDir()); err == nil {
		t.Fatal("expected missing bundled model to fail")
	}
}
