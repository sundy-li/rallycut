//go:build !darwin

package analysis

import "os/exec"

func configureWorker(cmd *exec.Cmd) {}
