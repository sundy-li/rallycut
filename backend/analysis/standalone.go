package analysis

import (
	"context"
	"crypto/sha256"
	"fmt"
	"os"
	"path/filepath"
	"time"

	"rallycut/backend/childproc"
)

// Standalone reports the single shipped analysis path: the local Rust engine
// with the pinned RallyBall Core ML model. The Python worker is no longer an
// analysis option; setup still uses Python once to convert the local model.
func Standalone() bool { return true }

// CoreMLPackagePath is the canonical local derivative path shared by desktop
// setup, the Rust engine and the skill converter.
func CoreMLPackagePath(dataDir string) string {
	return filepath.Join(dataDir, "models", Model+".mlpackage")
}

// VerifyCoreMLFiles checks the three pinned files of the local Core ML package.
// It is safe to call from setup before the engine is verified.
func VerifyCoreMLFiles(dataDir string) error {
	model := CoreMLPackagePath(dataDir)
	if !filepath.IsAbs(model) {
		return fmt.Errorf("需要绝对模型路径")
	}
	for name, digest := range map[string]string{
		"Manifest.json":                            ManifestSHA256,
		"Data/com.apple.CoreML/model.mlmodel":      SpecSHA256,
		"Data/com.apple.CoreML/weights/weight.bin": WeightsSHA256,
	} {
		path := filepath.Join(model, name)
		data, err := os.ReadFile(path)
		if err != nil || fmt.Sprintf("%x", sha256.Sum256(data)) != digest {
			return fmt.Errorf("RallyBall %s 文件缺失或校验失败: %s", TrialName, path)
		}
	}
	return nil
}

func StandaloneFiles(dataDir string) (string, string, error) {
	engine := nativeEngine(dataDir)
	if !CoreMLSupported() || !filepath.IsAbs(engine) {
		return "", "", fmt.Errorf("Rust 独立模式需要 Apple Silicon 和已安装的 Rust 引擎")
	}
	if info, err := os.Stat(engine); err != nil || !info.Mode().IsRegular() {
		return "", "", fmt.Errorf("Rust 引擎不可用")
	}
	if err := VerifyCoreMLFiles(dataDir); err != nil {
		return "", "", err
	}
	return engine, CoreMLPackagePath(dataDir), nil
}
func VerifyStandalone(parent context.Context, dir string) error {
	engine, model, err := StandaloneFiles(dir)
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(parent, time.Minute)
	defer cancel()
	cmd := childproc.CommandContext(ctx, engine, "--check-model")
	cmd.Env = append(os.Environ(), "RC_BENCH_PACKAGE="+model)
	if err := cmd.Run(); err != nil {
		return fmt.Errorf("Rust 模型运行自检失败: %w", err)
	}
	return nil
}
