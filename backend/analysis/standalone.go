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

// Standalone reports the shipped analysis path: the local Rust engine with the
// pinned RallyBall Core ML model. Python remains available only for explicit
// legacy comparisons (RALLYCUT_RUNTIME=python).
func Standalone() bool { return os.Getenv("RALLYCUT_RUNTIME") != "python" }

func StandaloneFiles(dataDir string) (string, string, error) {
	engine := nativeEngine(dataDir)
	if !CoreMLSupported() || !filepath.IsAbs(engine) {
		return "", "", fmt.Errorf("Rust 独立模式需要 Apple Silicon 和已安装的 Rust 引擎")
	}
	if info, err := os.Stat(engine); err != nil || !info.Mode().IsRegular() {
		return "", "", fmt.Errorf("Rust 引擎不可用")
	}
	model := filepath.Join(dataDir, "models", Model+".mlpackage")
	if !filepath.IsAbs(model) {
		return "", "", fmt.Errorf("需要绝对模型路径")
	}
	for name, digest := range map[string]string{
		"Manifest.json":                            ManifestSHA256,
		"Data/com.apple.CoreML/model.mlmodel":      SpecSHA256,
		"Data/com.apple.CoreML/weights/weight.bin": WeightsSHA256,
	} {
		path := filepath.Join(model, name)
		data, err := os.ReadFile(path)
		if err != nil || fmt.Sprintf("%x", sha256.Sum256(data)) != digest {
			return "", "", fmt.Errorf("RallyBall %s 文件缺失或校验失败: %s", TrialName, path)
		}
	}
	return engine, model, nil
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
