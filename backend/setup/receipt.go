package setup

import (
	"context"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"runtime"
	"strings"

	"rallycut/backend/analysis"
	"rallycut/backend/storage"
)

const readyReceiptSchema = 2

func receiptPathKey(path string) string {
	path = filepath.Clean(path)
	if runtime.GOOS == "windows" {
		path = strings.ToLower(path)
	}
	return path
}

type fileStamp struct {
	Bytes    int64  `json:"bytes"`
	Modified int64  `json:"modified_ns"`
	Mode     uint32 `json:"mode"`
}
type readyReceipt struct {
	Schema   int                  `json:"schema"`
	Identity string               `json:"identity"`
	Files    map[string]fileStamp `json:"files"`
}

func (p *Provisioner) receiptPath() string {
	return filepath.Join(p.options.DataDir, "runtime-ready.json")
}
func (p *Provisioner) invalidateReceipt() {
	if err := os.Remove(p.receiptPath()); err != nil && !os.IsNotExist(err) {
		p.options.Log.Warn("cannot invalidate runtime readiness receipt", "error", err)
	}
}

// Receipt checks are all in-process file operations: no FFmpeg, network or
// model forward. This is a startup cache, not a defense against an attacker
// who can change both the user's receipt and installation files.
func (p *Provisioner) readinessSnapshot(engine string) (readyReceipt, error) {
	// A pinned bundle spec is the release contract, but local/dev builds embed an
	// empty catalog and run next to an already installed runtime. They still get
	// the startup cache: the receipt is keyed by engine, runtime manifest, model
	// and the stamps of loader-critical files.
	spec := p.bundleSpec()
	root := p.expandedRoot()
	if root == "" {
		return readyReceipt{}, fmt.Errorf("no installed runtime")
	}
	expected := windowsEnginePath(root)
	if receiptPathKey(engine) != receiptPathKey(expected) {
		return readyReceipt{}, fmt.Errorf("runtime engine changed")
	}
	manifest, digest, err := readRuntimeManifest(root, spec)
	if err != nil {
		return readyReceipt{}, err
	}
	// The model is about 1 MB; hash it in-process rather than trust mtime alone.
	if err := analysis.VerifyONNXModel(expected); err != nil {
		return readyReceipt{}, err
	}
	identityData, _ := json.Marshal(struct {
		OS, Arch, Root, Engine, Model, ORT, RuntimeManifest string
		Spec                                                *BundleSpec
		Overrides                                           map[string]string
	}{runtime.GOOS, runtime.GOARCH, receiptPathKey(root), receiptPathKey(expected), analysis.ONNXWeightsSHA256, analysis.ORTLibrarySHA256 + ":" + analysis.DirectMLSHA256, digest, spec, map[string]string{
		"ffmpeg": os.Getenv("RALLYCUT_FFMPEG"), "ffprobe": os.Getenv("RALLYCUT_FFPROBE"), "engine": os.Getenv("RALLYCUT_NATIVE_ENGINE"),
	}})
	result := readyReceipt{Schema: readyReceiptSchema, Identity: string(identityData), Files: map[string]fileStamp{}}
	add := func(path string) error {
		info, err := os.Stat(path)
		if err != nil {
			return err
		}
		if !info.Mode().IsRegular() {
			return fmt.Errorf("runtime file is not regular: %s", path)
		}
		result.Files[receiptPathKey(path)] = fileStamp{Bytes: info.Size(), Modified: info.ModTime().UnixNano(), Mode: uint32(info.Mode())}
		return nil
	}
	for relative, file := range manifest.Files {
		// Only loader-critical metadata on repeated launches; a manual recheck
		// still hashes the complete manifest and runs a model forward.
		switch strings.ToLower(filepath.Ext(relative)) {
		case ".exe", ".dll", ".onnx":
		default:
			continue
		}
		path := filepath.Join(root, filepath.FromSlash(relative))
		if err := add(path); err != nil {
			return readyReceipt{}, err
		}
		if result.Files[receiptPathKey(path)].Bytes != file.Bytes {
			return readyReceipt{}, fmt.Errorf("runtime file size changed: %s", relative)
		}
	}
	if err := add(filepath.Join(root, "bundle-manifest.json")); err != nil {
		return readyReceipt{}, err
	}
	return result, nil
}
func (p *Provisioner) saveReadiness(engine string) {
	if p.expandedRoot() == "" {
		return
	}
	snapshot, err := p.snapshot(engine)
	if err == nil {
		err = storage.WriteJSON(p.receiptPath(), snapshot)
	}
	if err != nil {
		p.options.Log.Warn("could not save startup readiness cache; next launch will recheck", "error", err)
	}
}
func (p *Provisioner) cachedReadiness() (string, bool) {
	root := p.expandedRoot()
	if root == "" {
		return "", false
	}
	var previous readyReceipt
	if err := storage.ReadJSON(p.receiptPath(), &previous); err != nil || previous.Schema != readyReceiptSchema {
		return "", false
	}
	engine := windowsEnginePath(root)
	current, err := p.snapshot(engine)
	if err != nil || previous.Identity != current.Identity || len(previous.Files) != len(current.Files) {
		return "", false
	}
	for path, stamp := range current.Files {
		if old, ok := previous.Files[path]; !ok || old != stamp {
			return "", false
		}
	}
	return engine, true
}

// Boot synchronously resolves an existing success receipt before publishing any
// checking state. Detect is reserved for first use, invalidation or explicit
// rechecks, and never performs automatic installation.
func (p *Provisioner) Boot(ctx context.Context) {
	p.mu.Lock()
	if p.running || ctx.Err() != nil {
		p.mu.Unlock()
		return
	}
	python, ok := p.cachedReadiness()
	if ok {
		p.state = State{State: "ready", Step: "ready", Progress: 1, Message: "运行环境已就绪", Platform: platformName(), Python: python, Checks: []CheckItem{{ID: "media", Ready: true}, {ID: "model", Ready: true}, {ID: "verify", Ready: true}}}
		state := p.snapshotLocked()
		p.mu.Unlock()
		p.emit(state)
		return
	}
	p.mu.Unlock()
	p.Detect(ctx)
}
