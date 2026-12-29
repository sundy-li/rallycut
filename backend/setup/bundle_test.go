package setup

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func hashBytes(b []byte) string { h := sha256.Sum256(b); return hex.EncodeToString(h[:]) }
func TestResumableDownloadAndServerIgnoringRange(t *testing.T) {
	for _, ignore := range []bool{false, true} {
		t.Run(fmt.Sprint(ignore), func(t *testing.T) {
			data := []byte("0123456789")
			dest := filepath.Join(t.TempDir(), "file")
			os.WriteFile(dest+".part", data[:4], 0600)
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.Header.Get("Range") != "bytes=4-" {
					t.Errorf("wrong range: %s", r.Header.Get("Range"))
				}
				if !ignore {
					w.Header().Set("Content-Range", "bytes 4-9/10")
					w.WriteHeader(206)
					w.Write(data[4:])
				} else {
					w.Write(data)
				}
			}))
			defer server.Close()
			if err := downloadResumable(context.Background(), server.Client(), server.URL, dest, int64(len(data)), hashBytes(data), nil); err != nil {
				t.Fatal(err)
			}
			got, _ := os.ReadFile(dest)
			if string(got) != string(data) {
				t.Fatal("appended a full response to a partial file")
			}
		})
	}
}
func TestResumeRejectsWrongRangeAndHash(t *testing.T) {
	for _, badRange := range []bool{true, false} {
		t.Run(fmt.Sprint(badRange), func(t *testing.T) {
			data := []byte("0123456789")
			dest := filepath.Join(t.TempDir(), "file")
			os.WriteFile(dest+".part", data[:4], 0600)
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if badRange {
					w.Header().Set("Content-Range", "bytes 0-9/10")
					w.WriteHeader(206)
				}
				w.Write(data)
			}))
			defer server.Close()
			digest := hashBytes(data)
			if !badRange {
				digest = strings.Repeat("a", 64)
			}
			if err := downloadResumable(context.Background(), server.Client(), server.URL, dest, 10, digest, nil); err == nil {
				t.Fatal("accepted unsafe bytes")
			}
			if _, err := os.Stat(dest); !os.IsNotExist(err) {
				t.Fatal("published unverified bytes")
			}
		})
	}
}
func writeManifest(t *testing.T, root string, m bundleManifest) BundleSpec {
	t.Helper()
	data, _ := json.Marshal(m)
	if err := os.WriteFile(filepath.Join(root, "bundle-manifest.json"), data, 0600); err != nil {
		t.Fatal(err)
	}
	var installed int64
	for _, f := range m.Files {
		installed += f.Bytes
	}
	return BundleSpec{ID: m.ID, ManifestSHA256: hashBytes(data), InstalledBytes: installed}
}

func bundleFixture(t *testing.T) (string, BundleSpec, bundleManifest) {
	t.Helper()
	root := t.TempDir()
	m := bundleManifest{ID: "test-v1", Platform: "windows/amd64", Files: map[string]bundleFile{}}
	for _, name := range windowsRequired {
		b := []byte(name)
		path := filepath.Join(root, filepath.FromSlash(name))
		if err := os.MkdirAll(filepath.Dir(path), 0700); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(path, b, 0600); err != nil {
			t.Fatal(err)
		}
		m.Files[name] = bundleFile{SHA256: hashBytes(b), Bytes: int64(len(b))}
	}
	return root, writeManifest(t, root, m), m
}

func TestRuntimeManifestRejectsTraversalAndGaps(t *testing.T) {
	root, _, m := bundleFixture(t)
	m.Files["../outside"] = bundleFile{SHA256: hashBytes(nil)}
	spec := writeManifest(t, root, m)
	if err := verifyInstalledFiles(context.Background(), root, &spec); err == nil {
		t.Fatal("accepted traversal")
	}
	delete(m.Files, "../outside")
	delete(m.Files, "engine/onnxruntime.dll")
	spec = writeManifest(t, root, m)
	if err := verifyInstalledFiles(context.Background(), root, &spec); err == nil {
		t.Fatal("accepted a runtime without ONNX Runtime")
	}
}

func TestRuntimeManifestMustMatchEmbeddedPin(t *testing.T) {
	root, spec, m := bundleFixture(t)
	m.ID = "other"
	writeManifest(t, root, m)
	if err := verifyInstalledFiles(context.Background(), root, &spec); err == nil {
		t.Fatal("accepted a replaced runtime manifest")
	}
}
