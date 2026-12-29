package setup

import (
	"context"
	"fmt"
	"path/filepath"
	"strings"
)

func windowsEnginePath(root string) string {
	return filepath.Join(root, filepath.FromSlash(windowsEngine))
}

// inspectWindows verifies the tree the installer expanded beside RallyCut.exe.
// A damaged or missing tree cannot be repaired online; the user reinstalls.
func (p *Provisioner) inspectWindows(ctx context.Context) (string, []CheckItem) {
	media := CheckItem{ID: "media", Label: "视频处理工具（FFmpeg / FFprobe）"}
	model := CheckItem{ID: "model", Label: "内置 RallyBall S1617 ONNX 模型"}
	verify := CheckItem{ID: "verify", Label: "Rust 引擎与 DirectML / ONNX Runtime 本地运行自检"}
	root := p.expandedRoot()
	if root == "" {
		verify.Detail = "未找到随安装包安装的运行环境，请重新运行 RallyCut Windows 安装包"
		media.Detail, model.Detail = "随 Windows 安装包一起安装", "随 Windows 安装包一起安装"
		return "", []CheckItem{media, model, verify}
	}
	engine := windowsEnginePath(root)
	if err := verifyInstalledFiles(ctx, root, p.bundleSpec()); err != nil {
		verify.Detail = err.Error() + "；请重新运行 RallyCut Windows 安装包"
		media.Detail, model.Detail = "等待运行环境校验通过", "等待运行环境校验通过"
		return engine, []CheckItem{media, model, verify}
	}
	bin := filepath.Join(root, "bin")
	media.Ready = commandWorks(ctx, filepath.Join(bin, "ffmpeg.exe"), "-version") && commandWorks(ctx, filepath.Join(bin, "ffprobe.exe"), "-version")
	if !media.Ready {
		media.Detail = "内置的 FFmpeg / FFprobe 无法启动，请重新运行 RallyCut Windows 安装包"
	}
	if err := p.verifyModel(p.options.DataDir); err != nil {
		model.Detail = err.Error()
	} else {
		model.Ready = true
	}
	switch {
	case !media.Ready || !model.Ready:
		verify.Detail = strings.TrimSpace(media.Detail + " " + model.Detail)
	default:
		if err := p.verifyEngine(ctx, p.options.DataDir); err != nil {
			verify.Detail = err.Error()
		} else {
			verify.Ready = true
		}
	}
	return engine, []CheckItem{media, model, verify}
}

func (p *Provisioner) provisionWindows(ctx context.Context) (string, error) {
	p.update(.1, "verify", "重新检查已安装的运行环境…", "全部组件来自安装包，不联网下载")
	p.setIndeterminate(true)
	defer p.setIndeterminate(false)
	engine, checks := p.inspect(ctx)
	if err := ctx.Err(); err != nil {
		return "", err
	}
	p.mu.Lock()
	p.state.Checks = checks
	p.mu.Unlock()
	if !allReady(checks) {
		return "", fmt.Errorf("环境自检未通过：%s", checkDetail(checks, "verify"))
	}
	return engine, nil
}
