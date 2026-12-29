#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
// One ordered session per video. No geometry by default. Set geometry before
// its first scored frame and on every change, including clears and cuts.
// JSON: {"shot":0,"start":0,"method":"unavailable","bounds":[],"net":[]}
typedef struct Handle RcSession;
RcSession *rc_session_new(void);
/* Optional two-window FIFO. Register before frames. Predict receives NULL output
 * and copies input before returning. Collect writes the oldest 3x288x512 floats.
 * Model lives past session free and joins any outstanding work on close. */
int32_t rc_session_collector(RcSession *, void *, int32_t (*collect)(void *, float *));
void rc_session_free(RcSession *session);
// Only after audio worker has joined. Both handles remain owned by the caller.
int32_t rc_session_take_audio(RcSession *video, RcSession *audio);
int32_t rc_session_geometry(RcSession *session, const uint8_t *json, size_t bytes);
// Optional user-marked table before the first frame. count=4 for normalized
// [left,top,right,bottom], or count=0 to clear. Keeps filtering independent of
// automatic per-shot calibration and of process-wide environment variables.
int32_t rc_session_table_bounds(RcSession *session, const double *bounds, size_t count);
// Original PTS in seconds and 0..8 normalized x,y,confidence triples.
int32_t rc_session_push(RcSession *session, double pts, const double *points, size_t count);
// Alternative to geometry/push: packed BGRA rows (including padding), fixed
// dimensions divisible by 128 and 72. Session detects cuts, no table assumed.
// Synchronous FP32 callback: [1,9,288,512] -> [1,3,288,512], 0 on success.
// Do not retain buffers or re-enter. Return: 0 normal, 1 cut, -1 error (abort).
typedef int32_t (*RcPredict)(void *, float *, int32_t, float *);
#ifdef RC_WITH_ORT
// Host-verified absolute paths, UTF-8. CPU provider, one window per call.
// Pinned RallyBall ONNX: 0 OK, -1 invalid file, -2 forward failed. NULL library skips forward.
int32_t rc_ort_verify(const char *runtime_library, const char *model);
void *rc_ort_open(const char *runtime_library, const char *model);
// 0: CPU, 1: experimental Android NNAPI (API 29+, no CPU fallback).
void *rc_ort_open_backend(const char *runtime_library, const char *model, uint32_t backend);
int32_t rc_ort_predict(void *, float *, int32_t, float *);
void rc_ort_close(void *);
#endif
int32_t rc_session_bgra(RcSession *, double pts, uint32_t width, uint32_t height,
                        const uint8_t *, size_t bytes, size_t stride, void *, RcPredict);
// Borrowed Y,U,V planes in order. Crop origin in luma pixels. color: 0 BT.601, 1 BT.709, 2 BT.2020; +4 for full range.
typedef struct { const uint8_t *data; size_t length, row_stride, pixel_stride; } RcPlane;
typedef struct { RcPlane planes[3]; uint32_t left, top, color; } RcYuv;
int32_t rc_session_yuv420(RcSession *, double pts, uint32_t width, uint32_t height,
                          const RcYuv *, void *, RcPredict);
// Optional timestamped PCM16LE, interleaved. Pass video_origin (seconds) at finish.
int32_t rc_session_pcm(RcSession *, double pts, uint32_t rate, uint32_t channels,
                       const uint8_t *data, size_t length);
// 0: finalize once: {"duration":30,"cuts":[],"impacts":[],"gap":0}
// 1: plan: {"duration":30,"rallies":[...],"pre_roll":1,"post_roll":1}
// 2: provisional visual preview, request {}, recent tracks and rallies, no session drain.
// Borrowed UTF-8 JSON; copy before next result or free. NULL on error.
const uint8_t *rc_session_result(RcSession *session, uint32_t operation,
                                 const uint8_t *json, size_t bytes, size_t *out_bytes);
// One caller per context. Recreate on size changes. No buffers retained.
typedef struct FrameContext RcFrame;
RcFrame *rc_frame_new(uint32_t width, uint32_t height);
void rc_frame_free(RcFrame *ctx);
// BGR24 with full padded rows. Output: 3x288x512 uint8 RGB CHW. 0 or -1.
int32_t rc_prepare_bgr(RcFrame *ctx, const uint8_t *src, size_t bytes, size_t stride,
                       uint8_t *out, size_t capacity);
// One 288x512 probability map. Supply 24 doubles. Returns 0..8 normalized
// (x, y, confidence) triples, or -1. Lengths in elements, not bytes.
int32_t rc_decode_heatmap(RcFrame *ctx, const float *map, size_t count,
                          double *out, size_t capacity);
#ifdef __cplusplus
}
#endif
