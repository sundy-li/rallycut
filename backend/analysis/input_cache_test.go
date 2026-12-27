package analysis

import (
	"os"
	"path/filepath"
	"testing"
)

func TestCacheKeyIsStableAndSourceSpecific(t *testing.T) {
	if CacheKey("a", "x") != CacheKey("a", "x") || CacheKey("a", "x") == CacheKey("b", "x") || CacheKey("a", "x") == CacheKey("a", "y") {
		t.Fatal("cache key must be stable and per-source")
	}
}

func TestBackendIdentityTracksNativeEngineAndEnvironment(t *testing.T) {
	dir := t.TempDir()
	engine := filepath.Join(dir, "engine")
	t.Setenv("RALLYCUT_NATIVE_ENGINE", engine)
	t.Setenv("RALLYCUT_TABLE_BOUNDS", "")
	before := BackendIdentity(dir)
	if err := os.WriteFile(engine, []byte("one"), 0600); err != nil {
		t.Fatal(err)
	}
	first := BackendIdentity(dir)
	if err := os.WriteFile(engine, []byte("two"), 0600); err != nil {
		t.Fatal(err)
	}
	with := BackendIdentity(dir)
	if before == first || first == with {
		t.Fatal("engine binary changes must isolate cache entries")
	}
	t.Setenv("RALLYCUT_TABLE_BOUNDS", "0.1,0.2,0.3,0.4")
	if BackendIdentity(dir) == with {
		t.Fatal("table bounds must change the cache identity")
	}
}
