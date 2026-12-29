package analysis

import (
	"bufio"
	"bytes"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"rallycut/backend/childproc"
	"rallycut/backend/media"
	"rallycut/backend/project"
	"runtime"
)

const ProtocolVersion = 1

type Request struct {
	ProtocolVersion int     `json:"protocol_version"`
	Type            string  `json:"type"`
	JobID           string  `json:"job_id"`
	VideoPath       string  `json:"video_path"`
	AudioPath       string  `json:"audio_path,omitempty"`
	Duration        float64 `json:"duration"`
	Config          struct {
		Detector string `json:"detector"`
	} `json:"config"`
}

type Result struct {
	ProtocolVersion int                      `json:"protocol_version"`
	Model           string                   `json:"model"`
	Rallies         []project.Rally          `json:"rallies"`
	Tracks          []project.BallTrack      `json:"tracks"`
	Summary         *project.AnalysisSummary `json:"summary,omitempty"`
}

type Event struct {
	ProtocolVersion  int                  `json:"protocol_version"`
	JobID            string               `json:"job_id"`
	Type             string               `json:"type"`
	Progress         float64              `json:"progress"`
	Message          string               `json:"message"`
	Result           *Result              `json:"result,omitempty"`
	Performance      *project.Performance `json:"performance,omitempty"`
	Rallies          []project.Rally      `json:"rallies,omitempty"`
	Tracks           []project.BallTrack  `json:"tracks,omitempty"`
	TableBounds      []float64            `json:"table_bounds"`
	ProcessedSeconds float64              `json:"processed_seconds,omitempty"`
}

// Stream is one provisional snapshot emitted while frames are still being
// analysed: rallies found so far, tracks finished since the last snapshot and
// the calibrated table box.
type Stream struct {
	JobID            string
	Rallies          []project.Rally
	Tracks           []project.BallTrack
	TableBounds      []float64
	ProcessedSeconds float64
}

// CacheKey also covers the inference backend (BackendIdentity): a Core ML
// FP16 result must not be served for a torch MPS FP32 run or vice versa.
func CacheKey(fingerprint, backend string) string {
	model := Model + ":" + WeightsSHA256
	if Postprocess != "" {
		model += ":" + Postprocess // engine post-processing changes results for the same weights
	}
	sum := sha256.Sum256([]byte(fmt.Sprintf("%d:%s:%s:%s:rust-engine-v1", ProtocolVersion, model, fingerprint, backend)))
	return hex.EncodeToString(sum[:])
}

func tableEnv(v project.Video) string {
	if len(v.Table) != 4 {
		return ""
	}
	return fmt.Sprintf("%.6f,%.6f,%.6f,%.6f", v.Table[0], v.Table[1], v.Table[2], v.Table[3])
}

// TableIdentity keys cached results by the user-marked table the engine will use.
func TableIdentity(v project.Video) string {
	if b := tableEnv(v); b != "" {
		return ":table=" + b
	}
	return ""
}

// BackendIdentity keys cached results by the native engine binary and the
// runtime/environment overrides that alter its output.
func BackendIdentity(dataDir string) string {
	hash := sha256.New()
	for _, key := range []string{"RALLYCUT_RUNTIME", "RALLYCUT_INFERENCE_DEVICE", "RALLYCUT_BRIDGE_GAP", "RALLYCUT_TABLE_BOUNDS"} {
		fmt.Fprintf(hash, "%s=%s\n", key, os.Getenv(key))
	}
	if engine := nativeEngine(dataDir); engine != "" {
		fmt.Fprintf(hash, "rust-stream-v2:%q:%q\n", engine, os.Getenv("RALLYCUT_DECODER"))
		if data, err := os.ReadFile(engine); err == nil {
			fmt.Fprintf(hash, "binary:%x\n", sha256.Sum256(data))
		}
	}
	if ONNXSupported() {
		engine := nativeEngine(dataDir)
		hash.Write([]byte("onnxruntime-directml-fp32\n"))
		for _, path := range []string{ONNXModelPath(engine), ortLibraryPath(engine), directMLPath(engine)} {
			if engine == "" {
				fmt.Fprintf(hash, "onnx:%s:missing\n", filepath.Base(path))
				continue
			}
			data, err := os.ReadFile(path)
			if err != nil {
				fmt.Fprintf(hash, "onnx:%s:missing\n", filepath.Base(path))
				continue
			}
			fmt.Fprintf(hash, "onnx:%s:%x\n", filepath.Base(path), sha256.Sum256(data))
		}
		return hex.EncodeToString(hash.Sum(nil))[:16]
	}
	model := CoreMLPackagePath(dataDir)
	for _, name := range []string{"Manifest.json", "Data/com.apple.CoreML/model.mlmodel", "Data/com.apple.CoreML/weights/weight.bin"} {
		data, err := os.ReadFile(filepath.Join(model, name))
		if err != nil {
			fmt.Fprintf(hash, "model:%s:missing\n", name)
			continue
		}
		fmt.Fprintf(hash, "model:%s:%x\n", name, sha256.Sum256(data))
	}
	return hex.EncodeToString(hash.Sum(nil))[:16]
}

// Capped stderr avoids unbounded memory consumption from a broken worker.
type cappedBuffer struct{ bytes.Buffer }

func (b *cappedBuffer) Write(p []byte) (int, error) {
	n := len(p)
	if b.Len() < 8192 {
		limit := 8192 - b.Len()
		if len(p) > limit {
			p = p[:limit]
		}
		_, _ = b.Buffer.Write(p)
	}
	return n, nil
}

// Run analyses a video with the local Rust engine. There is one analysis
// implementation in the product; interim decoder/detector switches were removed.
func Run(ctx context.Context, v project.Video, progress func(float64, string)) (*Result, error) {
	return runObserved(ctx, v, progress, nil, nil)
}

func RunObserved(ctx context.Context, v project.Video, progress func(float64, string), performance func(*project.Performance)) (*Result, error) {
	return runObserved(ctx, v, progress, performance, nil)
}

// RunStreaming reports provisional rallies while frames are still being
// analysed, so the UI can play finished parts before the run completes.
func RunStreaming(ctx context.Context, v project.Video, progress func(float64, string), performance func(*project.Performance), partial func(Stream)) (*Result, error) {
	return runObserved(ctx, v, progress, performance, partial)
}

func runObserved(ctx context.Context, v project.Video, progress func(float64, string), performance func(*project.Performance), partial func(Stream)) (*Result, error) {
	req := Request{ProtocolVersion: ProtocolVersion, Type: "analyze", JobID: project.NewID(), VideoPath: v.Path, Duration: v.Duration}
	req.Config.Detector = Model
	if v.HasAudio {
		progress(.01, "提取本地音频，检测击球声瞬态")
		f, err := os.CreateTemp("", "rallycut-analysis-*.wav")
		if err != nil {
			return nil, err
		}
		path := f.Name()
		_ = f.Close()
		defer os.Remove(path)
		audio := childproc.CommandContext(ctx, media.Binary("ffmpeg"), "-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i", v.Path, "-map", "0:a:0", "-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le", path)
		var log cappedBuffer
		audio.Stderr = &log
		if err := audio.Run(); err != nil {
			if ctx.Err() != nil {
				return nil, ctx.Err()
			}
			return nil, fmt.Errorf("分析音轨提取失败: %w; %s", err, log.String())
		}
		req.AudioPath = path
	}
	data, _ := json.Marshal(req)
	if !nativeInput(v) {
		return nil, fmt.Errorf("Rust 引擎不支持该视频的编码、尺寸或旋转")
	}
	engine, packagePath, err := StandaloneFiles(os.Getenv("RALLYCUT_DATA_DIR"))
	if err != nil {
		return nil, err
	}
	cmd := childproc.CommandContext(ctx, engine, v.Path, fmt.Sprint(v.Duration), "desktop", "16", fmt.Sprint(bgrWorkers(runtime.NumCPU())))
	env := append(engineEnv(engine, packagePath), "RALLYCUT_JOB_ID="+req.JobID, "RALLYCUT_AUDIO_WAV="+req.AudioPath,
		"RALLYCUT_DESKTOP_MODEL="+Model, "RALLYCUT_DESKTOP_WEIGHTS="+desktopWeights())
	// Drop candidates at spots that keep firing (lamps, reflections); see engine/core/src/hotspots.rs.
	// and keep candidates near the Rust-calibrated main table (engine/core/src/play_zone.rs).
	env = append(env, "RALLYCUT_HOTSPOTS=1", "RALLYCUT_TABLE=1") // see Postprocess
	if b := tableEnv(v); b != "" {
		env = append(env, "RALLYCUT_TABLE_BOUNDS="+b) // last value wins over an inherited one
	}
	configureWorker(cmd)
	cmd.Env = env
	cmd.Stdin = bytes.NewReader(append(data, '\n'))
	var stderr cappedBuffer
	cmd.Stderr = &stderr
	stdout, err := cmd.StdoutPipe()
	if err != nil {
		return nil, err
	}
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("分析进程启动失败: %w", err)
	}
	report := progress
	if ONNXSupported() {
		report = func(p float64, message string) {
			if message == "Rust / Core ML" {
				message = "Rust / ONNX Runtime"
			}
			progress(p, message)
		}
	}
	result, parseErr := parseObserved(stdout, req.JobID, v.Duration, report, performance, partial)
	if parseErr == nil && result.Model != Model {
		parseErr = fmt.Errorf("返回的检测器与请求不一致")
	}
	if parseErr == nil && ONNXSupported() {
		// The engine's desktop summary describes Core ML; this run used the
		// pinned FP32 ONNX export. DirectML is preferred, CPU is the fallback.
		device := ortDevice(stderr.Bytes())
		if device == "" {
			parseErr = fmt.Errorf("Windows 推理后端未报告")
		} else {
			result.Summary.Device, result.Summary.Precision, result.Summary.BatchSize = device, "fp32", 1
		}
	}
	if parseErr != nil && cmd.Process != nil {
		_ = cmd.Cancel()
	}
	waitErr := cmd.Wait()
	if ctx.Err() != nil {
		return nil, ctx.Err()
	}
	if parseErr != nil {
		if ONNXSupported() && (waitErr != nil || stderr.Len() > 0) {
			return nil, errors.New(probeFailure(ctx, parseErr.Error(), stderr.Bytes(), waitErr))
		}
		return nil, parseErr
	}
	if waitErr != nil {
		return nil, fmt.Errorf("算法进程退出: %w; %s", waitErr, stderr.String())
	}
	return result, nil
}

func Validate(r *Result, duration float64) error {
	if r == nil || r.ProtocolVersion != ProtocolVersion || r.Model != Model {
		return fmt.Errorf("算法结果版本无效")
	}
	if err := project.ValidateRallyEvents(r.Summary, duration); err != nil {
		return err
	}
	if r.Summary != nil {
		if err := project.ValidateTableSegments(r.Summary.TableSegments, duration); err != nil {
			return err
		}
		if r.Summary.CameraCuts < 0 {
			return fmt.Errorf("无效镜头切换计数")
		}
	}
	if err := project.ValidateRallies(r.Rallies, duration); err != nil {
		return err
	}
	if err := project.ValidateTracks(r.Tracks, duration); err != nil {
		return err
	}
	if r.Summary == nil || r.Summary.Method != r.Model || r.Summary.DecodedFrames < 1 || r.Summary.TrackCount != len(r.Tracks) || !project.Finite(r.Summary.ElapsedSeconds) || r.Summary.ElapsedSeconds < 0 {
		return fmt.Errorf("算法分析摘要无效")
	}
	if r.Summary.CalibrationJumpBudget < 0 || r.Summary.CalibrationJumpBudget > 384 || r.Summary.CalibrationJumpSamples < 0 || r.Summary.CalibrationJumpSamples > r.Summary.CalibrationJumpBudget || r.Summary.CalibrationJumpWindows < 0 || r.Summary.CalibrationJumpWindows > 128 {
		return fmt.Errorf("无效球桌跳搜计数")
	}
	if !project.Finite(r.Summary.CalibrationSearchExtentSeconds) || r.Summary.CalibrationSearchExtentSeconds < 0 || r.Summary.CalibrationSearchExtentSeconds > duration+.25 {
		return fmt.Errorf("无效球桌跳搜范围")
	}
	for _, value := range []float64{r.Summary.ProcessingFPS, r.Summary.AnalysisFPS} {
		if !project.Finite(value) || value < 0 {
			return fmt.Errorf("无效分析 FPS")
		}
	}
	// PyAV names its explicit VideoToolbox decoder directly. The Rust engine
	// reports rust-ffmpeg in both modes and sets HardwareDecode on hardware frames.
	if r.Summary.HardwareDecode && r.Summary.Decoder != "videotoolbox" && r.Summary.Decoder != "rust-ffmpeg" {
		return fmt.Errorf("硬件解码来源不匹配")
	}
	if r.Model == Model && r.Summary.WeightsSHA256 != WeightsSHA256 && r.Summary.WeightsSHA256 != SourceWeightsSHA256 && r.Summary.WeightsSHA256 != ONNXWeightsSHA256 {
		return fmt.Errorf("预训练权重来源不匹配")
	}
	if len(r.Rallies) > 0 && len(r.Tracks) == 0 {
		return fmt.Errorf("回合结果缺少轨迹证据")
	}
	if r.Summary.TableMode != "" && r.Summary.TableMode != "optional" && r.Summary.TableMode != "off" && r.Summary.TableMode != "precalibrate" {
		return fmt.Errorf("未知球桌辅助模式")
	}
	return project.ValidateTableBounds(r.Summary.TableBounds)
}

func Parse(reader io.Reader, jobID string, duration float64, progress func(float64, string)) (*Result, error) {
	return parseObserved(reader, jobID, duration, progress, nil, nil)
}

func parseObserved(reader io.Reader, jobID string, duration float64, progress func(float64, string), performance func(*project.Performance), partial func(Stream)) (*Result, error) {
	scan := bufio.NewScanner(reader)
	scan.Buffer(make([]byte, 4096), 32<<20)
	var result *Result
	for scan.Scan() {
		var e Event
		if err := json.Unmarshal(scan.Bytes(), &e); err != nil {
			return nil, fmt.Errorf("算法协议 JSON 无效: %w", err)
		}
		if e.ProtocolVersion != ProtocolVersion || e.JobID != jobID {
			return nil, fmt.Errorf("算法协议版本或 job_id 不匹配")
		}
		if result != nil {
			return nil, fmt.Errorf("result 必须是最后一个事件")
		}
		switch e.Type {
		case "progress":
			if !project.Finite(e.Progress) || e.Progress < 0 || e.Progress > 1 {
				return nil, fmt.Errorf("算法进度无效")
			}
			if err := e.Performance.Validate(); err != nil {
				return nil, err
			}
			if performance != nil && e.Performance != nil {
				performance(e.Performance)
			}
			progress(e.Progress, e.Message)
		case "candidates":
			if partial == nil {
				continue
			}
			if len(e.Rallies) == 0 && len(e.Tracks) == 0 && e.TableBounds == nil {
				continue
			}
			if err := project.ValidateTableBounds(e.TableBounds); err != nil {
				return nil, err
			}
			if err := project.ValidateTracks(e.Tracks, duration); err != nil {
				return nil, err
			}
			// A provisional segment clipped at the analysis frontier is not
			// fatal: forward the overlay data but drop the incoherent rallies.
			if len(e.Rallies) > 0 && project.ValidateRallies(e.Rallies, duration) != nil {
				e.Rallies = nil
			}
			partial(Stream{JobID: e.JobID, Rallies: e.Rallies, Tracks: e.Tracks,
				TableBounds: e.TableBounds, ProcessedSeconds: e.ProcessedSeconds})
		case "result":
			if e.Result == nil || e.Result.ProtocolVersion != ProtocolVersion || e.Result.Model != Model {
				return nil, fmt.Errorf("算法结果版本无效")
			}
			if err := Validate(e.Result, duration); err != nil {
				return nil, err
			}
			result = e.Result
		case "error":
			return nil, fmt.Errorf("算法错误: %s", e.Message)
		default:
			return nil, fmt.Errorf("未知算法事件 %q", e.Type)
		}
	}
	if err := scan.Err(); err != nil {
		return nil, err
	}
	if result == nil {
		return nil, fmt.Errorf("算法进程未输出 result")
	}
	return result, nil
}

// bgrWorkers sizes the engine's full-resolution BGR conversion pool. With VideoToolbox decoding,
// 4K is conversion-bound: 8 workers took 0014 from 171 s to 132 s on an 18-core M5 Max, output
// unchanged. Smaller Macs keep the previous 4.
func bgrWorkers(cpus int) int {
	return max(4, min(8, cpus/2))
}
