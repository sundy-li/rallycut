package setup

import (
	"context"
	"path/filepath"

	"rallycut/backend/analysis"
)

const coreMLMissingDetail = "需要在本机生成 Apple 神经引擎加速模型（不联网，约 1 分钟）"

// coreMLApplies: only Apple silicon converts a local Core ML package.
func (p *Provisioner) coreMLApplies(root string) bool {
	return analysis.CoreMLSupported() && root == "" && p.bundleSpec() == nil && p.options.Worker != ""
}

// ensureCoreML converts the pinned weights to the verified local Core ML
// package. A fresh Rust install cannot fall back to torch MPS, so conversion
// failure is returned and recorded; the user can retry setup.
func (p *Provisioner) ensureCoreML(ctx context.Context, python, root string) error {
	if !p.coreMLApplies(root) {
		return nil
	}
	if analysis.CoreMLPackageStatus(p.options.DataDir) == "ready" {
		return nil
	}
	script, err := p.extractConverter(filepath.Join(p.runtimeDir(), "converter"))
	if err != nil {
		return err
	}
	p.update(0.9, "model", "生成本机加速模型（Core ML）…", "只在本机转换已校验的权重，不联网；约 1 分钟")
	p.setIndeterminate(true)
	defer p.setIndeterminate(false)
	if err := analysis.ConvertCoreML(ctx, python, script, p.options.DataDir); err != nil {
		return err
	}
	p.options.Log.Info("core ml package ready")
	return nil
}

func checkDetail(checks []CheckItem, id string) string {
	for _, c := range checks {
		if c.ID == id {
			return c.Detail
		}
	}
	return ""
}
