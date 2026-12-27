package analysis

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"time"

	"rallycut/backend/childproc"
)

// Standalone is opt-in: this path explicitly disables image-derived geometry.
func Standalone() bool { return RallyBallTrial || os.Getenv("RALLYCUT_RUNTIME") == "rust-local" }

func StandaloneFiles(dataDir string) (string, string, error) {
	engine := nativeEngine(dataDir)
	if !CoreMLSupported() || !filepath.IsAbs(engine) {
		return "", "", fmt.Errorf("Rust 独立模式需要 Apple Silicon 和已安装的 Rust 引擎")
	}
	if info, err := os.Stat(engine); err != nil || !info.Mode().IsRegular() {
		return "", "", fmt.Errorf("Rust 引擎不可用")
	}
	if RallyBallTrial {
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
	model := os.Getenv("RALLYCUT_COREML_MODEL")
	if model == "" {
		model = filepath.Join(dataDir, "models", "derived", "BlurBall.mlpackage")
	}
	if info, err := os.Stat(model); err != nil || !info.IsDir() || !filepath.IsAbs(model) || filepath.Base(model) != "BlurBall.mlpackage" {
		return "", "", fmt.Errorf("需要本机已转换的 BlurBall.mlpackage")
	}
	var meta struct {
		Converter string `json:"converter"`
		Package   string `json:"package"`
		Weights   string `json:"weights_sha256"`
		Parity    struct {
			Max float64 `json:"max_abs_diff"`
			Min float64 `json:"min_correlation"`
		} `json:"parity"`
	}
	b, err := os.ReadFile(model + ".json")
	if err != nil || len(b) > 1<<20 || json.Unmarshal(b, &meta) != nil || meta.Converter != "coreml-fp16-b14-v1" || meta.Package != "BlurBall.mlpackage" || meta.Weights != WeightsSHA256 || meta.Parity.Max > 0.01 || meta.Parity.Min < 0.999 {
		return "", "", fmt.Errorf("本地 Core ML 模型缺少匹配的校验记录")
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
