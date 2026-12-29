package analysis

import (
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"rallycut/backend/project"
)

func readPin(t *testing.T, path string, into any) {
	t.Helper()
	data, err := os.ReadFile(filepath.Join("..", "..", path))
	if err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(data, into); err != nil {
		t.Fatal(err)
	}
}

type pin struct {
	Bytes  int64  `json:"bytes"`
	SHA256 string `json:"sha256"`
}

func TestONNXPinsMatchManifests(t *testing.T) {
	var model pin
	readPin(t, "models/rallyball-onnx.json", &model)
	if model != (pin{ONNXBytes, ONNXWeightsSHA256}) {
		t.Fatalf("ONNX model pin drifted: %+v", model)
	}
	var runtimePin struct {
		Files map[string]pin `json:"files"`
	}
	readPin(t, "scripts/windows-onnxruntime.json", &runtimePin)
	if got := runtimePin.Files[ORTLibraryFile]; got != (pin{ORTLibraryBytes, ORTLibrarySHA256}) {
		t.Fatalf("ONNX Runtime pin drifted: %+v", got)
	}
	if got := runtimePin.Files[DirectMLFile]; got != (pin{DirectMLBytes, DirectMLSHA256}) {
		t.Fatalf("DirectML pin drifted: %+v", got)
	}
}

func TestORTDeviceMarker(t *testing.T) {
	if ortDevice([]byte("noise\nrallycut-ort-device=directml\n")) != "directml" {
		t.Fatal("DirectML marker")
	}
	if ortDevice([]byte("rallycut-ort-device=onnxruntime")) != "onnxruntime" {
		t.Fatal("CPU marker")
	}
	if ortDevice([]byte("rallycut-ort-device=cuda")) != "" {
		t.Fatal("accepted an unknown backend")
	}
}

func TestONNXRuntimeSelection(t *testing.T) {
	previous := useONNX
	useONNX = true
	t.Cleanup(func() { useONNX = previous })
	root := t.TempDir()
	engine := filepath.Join(root, "engine", "rallycut-engine.exe")
	model, library := ONNXModelPath(engine), ortLibraryPath(engine)
	if model != filepath.Join(root, "models", ONNXModelFile) {
		t.Fatal(model)
	}
	directml := directMLPath(engine)
	for _, path := range []string{engine, model, library, directml} {
		if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, []byte("x"), 0600); err != nil {
			t.Fatal(err)
		}
	}
	t.Setenv("RALLYCUT_NATIVE_ENGINE", engine)
	if _, _, err := StandaloneFiles(root); err == nil {
		t.Fatal("accepted an unverified ONNX model")
	}
	data, err := os.ReadFile(filepath.Join("..", "..", "models", "derived", ONNXModelFile))
	if err == nil {
		if err := os.WriteFile(model, data, 0600); err != nil {
			t.Fatal(err)
		}
		if _, _, err := StandaloneFiles(root); err == nil || !strings.Contains(err.Error(), "ONNX Runtime") {
			t.Fatalf("accepted an unverified ONNX Runtime library: %v", err)
		}
	}
	before := BackendIdentity(root)
	if err := os.WriteFile(library, []byte("y"), 0600); err != nil {
		t.Fatal(err)
	}
	if BackendIdentity(root) == before {
		t.Fatal("ONNX Runtime library is missing from the cache identity")
	}
	t.Setenv("RALLYCUT_ORT_LIBRARY", "elsewhere")
	env := strings.Join(engineEnv(engine, model), "\n")
	if strings.Contains(env, "elsewhere") || !strings.Contains(env, "RALLYCUT_ORT_LIBRARY="+library) {
		t.Fatal("engine did not receive the installed ONNX Runtime library")
	}
	result := &Result{ProtocolVersion: 1, Model: Model, Summary: &project.AnalysisSummary{Method: Model, DecodedFrames: 1, WeightsSHA256: desktopWeights()}}
	if err := Validate(result, 1); err != nil {
		t.Fatal(err)
	}
}
