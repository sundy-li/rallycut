package setup

import (
	"os"
	"testing"
)

// The provisioning tests exercise the legacy Python/model setup flow. The
// shipped desktop build uses the native Rust + RallyBall path instead.
func TestMain(m *testing.M) {
	os.Setenv("RALLYCUT_RUNTIME", "python")
	os.Exit(m.Run())
}
