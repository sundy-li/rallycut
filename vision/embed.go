package vision

import (
	"crypto/sha256"
	"embed"
	"encoding/hex"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
)

// The desktop ships a Rust analysis engine; no Python worker is embedded or
// installed. Only the pinned dependency manifests and the once-only local
// Core ML conversion tool remain.
//
//go:embed requirements.txt requirements-model.txt requirements-windows.txt requirements-coreml.txt
var Requirements embed.FS

// coreml_model.py and its model-loading dependencies are embedded so a fresh
// install can convert the verified weights without relying on repository files
// or a separately packaged Python runtime.
//
//go:embed coreml_model.py pretrained.py rallyball_net.py backends.py
var converterFiles embed.FS

var converterSources = []string{"coreml_model.py", "pretrained.py", "rallyball_net.py", "backends.py"}

// ExtractConverter writes the embedded converter scripts into dir and returns
// the path of coreml_model.py. Files are replaced atomically so a retry never
// runs a half-written script.
func ExtractConverter(dir string) (string, error) {
	if err := os.MkdirAll(dir, 0700); err != nil {
		return "", err
	}
	for _, name := range converterSources {
		data, err := converterFiles.ReadFile(name)
		if err != nil {
			return "", fmt.Errorf("embedded converter missing %s: %w", name, err)
		}
		dest := filepath.Join(dir, name)
		temp, err := os.CreateTemp(dir, "."+name+"-*")
		if err != nil {
			return "", err
		}
		tempName := temp.Name()
		if _, err := temp.Write(data); err != nil {
			temp.Close()
			os.Remove(tempName)
			return "", err
		}
		if err := temp.Close(); err != nil {
			os.Remove(tempName)
			return "", err
		}
		if err := os.Chmod(tempName, 0600); err != nil {
			os.Remove(tempName)
			return "", err
		}
		if err := os.Rename(tempName, dest); err != nil {
			os.Remove(tempName)
			return "", err
		}
	}
	return filepath.Join(dir, "coreml_model.py"), nil
}

// Digest identifies the pinned dependency manifests used by the Windows
// readiness cache. Analysis results are keyed by the Rust engine binary instead
// (analysis.BackendIdentity).
func Digest() string {
	hash := sha256.New()
	_ = fs.WalkDir(Requirements, ".", func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if entry.IsDir() {
			return nil
		}
		data, err := Requirements.ReadFile(path)
		if err != nil {
			return err
		}
		hash.Write([]byte(path))
		hash.Write(data)
		return nil
	})
	return hex.EncodeToString(hash.Sum(nil))
}
