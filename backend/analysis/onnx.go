package analysis

import (
	"crypto/sha256"
	"encoding/hex"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"runtime"
	"strings"
)

// Windows x64 runs the same RallyBall S1617 weights as a pinned ONNX export.
// Keep in sync with models/rallyball-onnx.json and scripts/windows-onnxruntime.json.
const (
	ONNXWeightsSHA256 = "b899bffd52124ffacc4d56516c8f0f77e401984270e808e82d5275fe04e21a7b"
	ONNXBytes         = 1049912
	ONNXModelFile     = "RallyBall-S1617.onnx"
	ORTLibraryFile    = "onnxruntime.dll"
	ORTLibrarySHA256  = "95366724919f4e95ecc60010912ed538ad9804b6683fbd0aad389749102834b9"
	ORTLibraryBytes   = 16471584
	DirectMLFile      = "DirectML.dll"
	DirectMLSHA256    = "9c9e6d822561c6c41b90e6994b3e8857cf1d66dbfb1e0c4c799c7c89b4e92da1"
	DirectMLBytes     = 18527776
)

var useONNX = runtime.GOOS == "windows" && runtime.GOARCH == "amd64"

// ONNXSupported reports whether this desktop build analyses with ONNX Runtime.
func ONNXSupported() bool { return useONNX }

// ONNXModelPath is the model installed beside the versioned engine directory:
// <runtime>/engine/rallycut-engine.exe and <runtime>/models/RallyBall-S1617.onnx.
func ONNXModelPath(engine string) string {
	return filepath.Join(filepath.Dir(filepath.Dir(engine)), "models", ONNXModelFile)
}

func ortLibraryPath(engine string) string {
	return filepath.Join(filepath.Dir(engine), ORTLibraryFile)
}

func directMLPath(engine string) string {
	return filepath.Join(filepath.Dir(engine), DirectMLFile)
}

// ortDevice reads the backend chosen by the Windows engine. The marker is
// printed once when the model opens; a missing marker is not treated as GPU.
func ortDevice(stderr []byte) string {
	for _, line := range strings.Split(string(stderr), "\n") {
		switch strings.TrimSpace(line) {
		case "rallycut-ort-device=directml":
			return "directml"
		case "rallycut-ort-device=onnxruntime":
			return "onnxruntime"
		}
	}
	return ""
}

func verifyPinnedFile(path, label string, size int64, digest string) error {
	f, err := os.Open(path)
	if err != nil {
		return fmt.Errorf("缺少%s：%w", label, err)
	}
	defer f.Close()
	info, err := f.Stat()
	if err != nil || !info.Mode().IsRegular() || info.Size() != size {
		return fmt.Errorf("%s大小不符", label)
	}
	h := sha256.New()
	if _, err := io.Copy(h, io.LimitReader(f, size+1)); err != nil {
		return err
	}
	if hex.EncodeToString(h.Sum(nil)) != digest {
		return fmt.Errorf("%s校验失败", label)
	}
	return nil
}

// VerifyONNXRuntime checks the pinned model and ONNX Runtime library that
// belong to an installed Windows engine.
func VerifyONNXRuntime(engine string) error {
	if err := VerifyONNXModel(engine); err != nil {
		return err
	}
	if err := verifyPinnedFile(ortLibraryPath(engine), " ONNX Runtime 推理库", ORTLibraryBytes, ORTLibrarySHA256); err != nil {
		return err
	}
	return verifyPinnedFile(directMLPath(engine), " DirectML 推理库", DirectMLBytes, DirectMLSHA256)
}

func VerifyONNXModel(engine string) error {
	return verifyPinnedFile(ONNXModelPath(engine), "内置 RallyBall "+TrialName+" 模型", ONNXBytes, ONNXWeightsSHA256)
}

// engineEnv selects the verified model for one engine process. The ONNX
// Runtime library is always the one installed beside the engine.
func engineEnv(engine, model string) []string {
	var env []string
	for _, entry := range os.Environ() {
		key, _, _ := strings.Cut(entry, "=")
		if strings.EqualFold(key, "RC_BENCH_PACKAGE") || (useONNX && strings.EqualFold(key, "RALLYCUT_ORT_LIBRARY")) {
			continue
		}
		env = append(env, entry)
	}
	env = append(env, "RC_BENCH_PACKAGE="+model)
	if useONNX {
		env = append(env, "RALLYCUT_ORT_LIBRARY="+ortLibraryPath(engine))
	}
	return env
}

func desktopWeights() string {
	if useONNX {
		return ONNXWeightsSHA256
	}
	return WeightsSHA256
}
