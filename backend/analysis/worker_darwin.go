package analysis

import (
	"os"
	"os/exec"
	"syscall"
)

// The opt-in worker owns a native inference child. Cancel only this new group.
func configureWorker(cmd *exec.Cmd) {
	if os.Getenv("RALLYCUT_NATIVE_ENGINE") == "" {
		return
	}
	cmd.SysProcAttr = &syscall.SysProcAttr{Setpgid: true}
	cmd.Cancel = func() error {
		err := syscall.Kill(-cmd.Process.Pid, syscall.SIGKILL)
		if err == syscall.ESRCH {
			return os.ErrProcessDone
		}
		return err
	}
}
