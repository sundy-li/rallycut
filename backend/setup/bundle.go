package setup

import (
	"context"
	_ "embed"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"rallycut/backend/analysis"
	"rallycut/backend/runtimeenv"
)

// The release builder replaces this catalog with the digest of the runtime
// manifest expanded by the Windows installer. Source checkouts carry no pin.
//
//go:embed runtime-bundle.json
var embeddedBundle []byte

type BundleSpec struct {
	ID             string `json:"id"`
	ManifestSHA256 string `json:"manifest_sha256"`
	InstalledBytes int64  `json:"installed_bytes"`
}
type bundleFile struct {
	SHA256 string `json:"sha256"`
	Bytes  int64  `json:"bytes"`
}
type bundleManifest struct {
	ID       string                `json:"id"`
	Platform string                `json:"platform"`
	Files    map[string]bundleFile `json:"files"`
}

const windowsEngine = "engine/rallycut-engine.exe"

var windowsRequired = []string{
	windowsEngine,
	"engine/" + analysis.ORTLibraryFile,
	"engine/" + analysis.DirectMLFile,
	"engine/vcruntime140.dll",
	"engine/msvcp140.dll",
	"models/" + analysis.ONNXModelFile,
	"bin/ffmpeg.exe",
	"bin/ffprobe.exe",
}

func (p *Provisioner) bundleSpec() *BundleSpec {
	if p.options.Bundle != nil {
		return p.options.Bundle
	}
	if p.noEmbeddedBundle {
		return nil
	}
	var c struct {
		Platforms map[string]BundleSpec `json:"platforms"`
	}
	if json.Unmarshal(embeddedBundle, &c) != nil {
		return nil
	}
	if s, ok := c.Platforms[runtime.GOOS+"/"+runtime.GOARCH]; ok {
		return &s
	}
	return nil
}
func safeBundlePath(name string) bool {
	return name != "" && !strings.Contains(name, "\\") && !strings.Contains(name, ":") && !strings.HasPrefix(name, "/") && filepath.ToSlash(filepath.Clean(name)) == name && name != ".." && !strings.HasPrefix(name, "../")
}

// A release pins this manifest to its build. A local build can reuse a
// neighboring expanded runtime without an embedded pin, but must still
// validate the manifest structure and every listed file before running helpers.
func readRuntimeManifest(root string, spec *BundleSpec) (bundleManifest, string, error) {
	var m bundleManifest
	manifestPath := filepath.Join(root, "bundle-manifest.json")
	if info, err := os.Stat(manifestPath); err != nil || info.Size() > 16<<20 {
		return m, "", fmt.Errorf("预制环境缺少有效的文件清单")
	}
	digest, err := fileSHA256(manifestPath)
	if err != nil || (spec != nil && digest != spec.ManifestSHA256) {
		return m, "", fmt.Errorf("预制环境文件清单校验失败")
	}
	data, err := os.ReadFile(manifestPath)
	if err != nil {
		return m, "", err
	}
	if json.Unmarshal(data, &m) != nil || !runtimeenv.SafeName(m.ID) || m.Platform != "windows/amd64" || len(m.Files) == 0 || (spec != nil && m.ID != spec.ID) {
		return m, "", fmt.Errorf("预制环境版本或平台不符")
	}
	for _, name := range windowsRequired {
		if _, ok := m.Files[name]; !ok {
			return m, "", fmt.Errorf("环境清单缺少 %s", name)
		}
	}
	for name, file := range m.Files {
		if !safeBundlePath(name) || file.Bytes < 0 || len(file.SHA256) != 64 {
			return m, "", fmt.Errorf("环境清单包含无效文件：%s", name)
		}
	}
	return m, digest, nil
}
func verifyInstalledFiles(ctx context.Context, root string, spec *BundleSpec) error {
	if err := ctx.Err(); err != nil {
		return err
	}
	m, _, err := readRuntimeManifest(root, spec)
	if err != nil {
		return err
	}
	for name, expected := range m.Files {
		if ctx.Err() != nil {
			return ctx.Err()
		}
		path := filepath.Join(root, filepath.FromSlash(name))
		info, err := os.Lstat(path)
		if err != nil || !info.Mode().IsRegular() || info.Size() != expected.Bytes {
			return fmt.Errorf("环境文件大小不符：%s", name)
		}
		got, err := fileSHA256(path)
		if err != nil || got != expected.SHA256 {
			return fmt.Errorf("环境文件校验失败：%s", name)
		}
	}
	return nil
}
func (p *Provisioner) expandedRoot() string {
	if p.options.InstalledRoot != "" {
		return p.options.InstalledRoot
	}
	return runtimeenv.Installed()
}
func checkReady(checks []CheckItem, id string) bool {
	for _, c := range checks {
		if c.ID == id {
			return c.Ready
		}
	}
	return false
}
func runtimeChecksReady(checks []CheckItem) bool {
	return checkReady(checks, "python") && checkReady(checks, "media") && checkReady(checks, "packages")
}
