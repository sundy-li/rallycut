package analysis

import (
	"crypto/sha256"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
)

var coreMLPackageFiles = []string{
	"Manifest.json",
	"Data/com.apple.CoreML/model.mlmodel",
	"Data/com.apple.CoreML/weights/weight.bin",
}

func coreMLPackageDigests() map[string]string {
	return map[string]string{
		"Manifest.json":                            ManifestSHA256,
		"Data/com.apple.CoreML/model.mlmodel":      SpecSHA256,
		"Data/com.apple.CoreML/weights/weight.bin": WeightsSHA256,
	}
}

// VerifyCoreMLPackage checks the three pinned files of a Core ML package
// directory. The desktop app, bundled copy and data-dir copy share this check.
func VerifyCoreMLPackage(model string) error {
	if !filepath.IsAbs(model) {
		return fmt.Errorf("需要绝对模型路径")
	}
	for name, digest := range coreMLPackageDigests() {
		path := filepath.Join(model, name)
		data, err := os.ReadFile(path)
		if err != nil || fmt.Sprintf("%x", sha256.Sum256(data)) != digest {
			return fmt.Errorf("RallyBall %s 文件缺失或校验失败: %s", TrialName, path)
		}
	}
	return nil
}

// BundledCoreMLPath is the Core ML package shipped inside the desktop app.
// Tests and packaging may override it with RALLYCUT_BUNDLED_COREML.
func BundledCoreMLPath() string {
	if override, ok := os.LookupEnv("RALLYCUT_BUNDLED_COREML"); ok {
		return override
	}
	exe, err := os.Executable()
	if err != nil {
		return ""
	}
	dir := filepath.Dir(exe)
	if runtime.GOOS == "darwin" && filepath.Base(dir) == "MacOS" && filepath.Base(filepath.Dir(dir)) == "Contents" {
		return filepath.Join(filepath.Dir(dir), "Resources", "models", Model+".mlpackage")
	}
	return filepath.Join(dir, "models", Model+".mlpackage")
}

// InstallBundledCoreML copies the verified app-bundled Core ML package into
// the data directory. It does not download or convert a model.
func InstallBundledCoreML(dataDir string) error {
	if err := VerifyCoreMLFiles(dataDir); err == nil {
		return nil
	}
	src := BundledCoreMLPath()
	if src == "" {
		return fmt.Errorf("安装包未内置 RallyBall %s 模型", TrialName)
	}
	if err := VerifyCoreMLPackage(src); err != nil {
		return fmt.Errorf("安装包内置模型不可用：%w", err)
	}
	dest := CoreMLPackagePath(dataDir)
	tmp := dest + ".tmp"
	if err := os.RemoveAll(tmp); err != nil {
		return err
	}
	if err := copyCoreMLPackage(src, tmp); err != nil {
		_ = os.RemoveAll(tmp)
		return err
	}
	if err := VerifyCoreMLPackage(tmp); err != nil {
		_ = os.RemoveAll(tmp)
		return err
	}
	if err := os.RemoveAll(dest); err != nil {
		_ = os.RemoveAll(tmp)
		return err
	}
	if err := os.MkdirAll(filepath.Dir(dest), 0700); err != nil {
		_ = os.RemoveAll(tmp)
		return err
	}
	if err := os.Rename(tmp, dest); err != nil {
		_ = os.RemoveAll(tmp)
		return err
	}
	return VerifyCoreMLFiles(dataDir)
}

func copyCoreMLPackage(src, dest string) error {
	for _, name := range coreMLPackageFiles {
		from := filepath.Join(src, name)
		to := filepath.Join(dest, name)
		if err := os.MkdirAll(filepath.Dir(to), 0700); err != nil {
			return err
		}
		if err := copyFile(from, to); err != nil {
			return err
		}
	}
	return nil
}

func copyFile(src, dest string) error {
	in, err := os.Open(src)
	if err != nil {
		return err
	}
	defer in.Close()
	out, err := os.OpenFile(dest, os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0600)
	if err != nil {
		return err
	}
	_, copyErr := io.Copy(out, in)
	closeErr := out.Close()
	if copyErr != nil {
		return copyErr
	}
	return closeErr
}
