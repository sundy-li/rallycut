#pragma once
#include <stddef.h>
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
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
