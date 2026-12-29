package setup

import (
	"os"
	"testing"
)

// Shared setup state-machine tests use the default native flow; Windows
// installer tests opt in with useWindowsRuntime.
func TestMain(m *testing.M) {
	windowsRuntime = false
	os.Setenv("RALLYCUT_RUNTIME", "python")
	os.Exit(m.Run())
}
