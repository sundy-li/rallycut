package analysis

import (
	"context"
	"errors"
	"fmt"
	"os"
	"path/filepath"
	"time"

	"rallycut/backend/childproc"
)

// Standalone reports the single shipped analysis path: the local Rust engine
// with the pinned RallyBall model bundled in the desktop package (Core ML on
// Apple Silicon, ONNX on Windows x64).
func Standalone() bool { return true }

// CoreMLPackagePath is the canonical local derivative path shared by desktop
// setup, the Rust engine and the skill converter.
func CoreMLPackagePath(dataDir string) string {
	return filepath.Join(dataDir, "models", Model+".mlpackage")
}

// VerifyCoreMLFiles checks the three pinned files of the local Core ML package.
// It is safe to call from setup before the engine is verified.
func VerifyCoreMLFiles(dataDir string) error {
	return VerifyCoreMLPackage(CoreMLPackagePath(dataDir))
}

func StandaloneFiles(dataDir string) (string, string, error) {
	return standaloneFiles(dataDir, nativeEngine(dataDir))
}

func standaloneFiles(dataDir, engine string) (string, string, error) {
	if ONNXSupported() {
		if !filepath.IsAbs(engine) {
			return "", "", fmt.Errorf("未找到已安装的 Rust 引擎，请重新运行 Windows 安装包")
		}
		if info, err := os.Stat(engine); err != nil || !info.Mode().IsRegular() {
			return "", "", fmt.Errorf("Rust 引擎不可用")
		}
		if err := VerifyONNXRuntime(engine); err != nil {
			return "", "", err
		}
		return engine, ONNXModelPath(engine), nil
	}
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
	return VerifyStandaloneEngine(parent, dir, nativeEngine(dir))
}

// VerifyStandaloneEngine runs one real model forward in the given engine.
func VerifyStandaloneEngine(parent context.Context, dir, engine string) error {
	engine, model, err := standaloneFiles(dir, engine)
	if err != nil {
		return err
	}
	ctx, cancel := context.WithTimeout(parent, time.Minute)
	defer cancel()
	cmd := childproc.CommandContext(ctx, engine, "--check-model")
	cmd.Env = engineEnv(engine, model)
	out, err := cmd.CombinedOutput()
	if err != nil {
		if ONNXSupported() {
			return errors.New(probeFailure(ctx, "Rust 模型运行自检", out, err))
		}
		return fmt.Errorf("Rust 模型运行自检失败: %w", err)
	}
	return nil
}
