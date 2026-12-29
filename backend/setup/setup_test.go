package setup

import (
	"context"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"testing"
)

func TestDefaultWeightsMatchesManifest(t *testing.T) {
	spec, err := defaultWeights()
	if err != nil {
		t.Fatal(err)
	}
	if spec.ID != "rallyball-s1617" || spec.URL == "" || len(spec.SHA256) != 64 || spec.Bytes <= 0 {
		t.Fatalf("unexpected spec: %+v", spec)
	}
}

func TestDownloadVerifiesContent(t *testing.T) {
	payload := []byte("model-bytes")
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", strconv.Itoa(len(payload)))
		_, _ = w.Write(payload)
	}))
	defer server.Close()

	dest := filepath.Join(t.TempDir(), "rallyball-s1617.pth")
	var last int64
	if err := download(context.Background(), server.URL, dest, int64(len(payload)), func(written, _ int64) {
		last = written
	}); err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile(dest)
	if err != nil {
		t.Fatal(err)
	}
	if string(got) != string(payload) || last != int64(len(payload)) {
		t.Fatalf("downloaded %q after %d bytes", got, last)
	}
}

func TestDownloadRejectsHTTPError(t *testing.T) {
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		http.Error(w, "nope", http.StatusNotFound)
	}))
	defer server.Close()
	if err := download(context.Background(), server.URL, filepath.Join(t.TempDir(), "w.pth"), 10, nil); err == nil {
		t.Fatal("expected an error for HTTP 404")
	}
}
