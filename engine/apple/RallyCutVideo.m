// Build alongside src/coreml.m. This is a synchronous worker-queue API.
#import <AVFoundation/AVFoundation.h>
#import "RallyCutVideo.h"
#import "rallycut.h"
extern void *rc_load(const char *path);
extern int rc_predict(void *model,float *input,int n,float *output);
extern void rc_close(void *model);

NSData *RCAnalyzeAsset(NSURL *video, NSURL *package, BOOL (^progress)(double), NSError **error) {
    // The caller supplies a locally verified, converted package. Never use a network URL.
    if (!video.isFileURL || !package.isFileURL) return nil;
    AVURLAsset *asset = [AVURLAsset URLAssetWithURL:video options:@{AVURLAssetPreferPreciseDurationAndTimingKey:@YES}];
    AVAssetTrack *track = [asset tracksWithMediaType:AVMediaTypeVideo].firstObject;
    if (!track || !CGAffineTransformIsIdentity(track.preferredTransform)) return nil;
    double duration = CMTimeGetSeconds(asset.duration);
    if (!isfinite(duration) || duration <= 0) return nil;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:error];
    AVAssetReaderTrackOutput *frames = [AVAssetReaderTrackOutput assetReaderTrackOutputWithTrack:track outputSettings:@{(id)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32BGRA)}];
    frames.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:frames]) return nil;
    [reader addOutput:frames];
    void *model = rc_load(package.fileSystemRepresentation);
    if (!model) return nil;
    RcSession *session = rc_session_new();
    @try {
        if (![reader startReading]) return nil;
        CMTime origin = kCMTimeInvalid;
        while (true) @autoreleasepool {
            CMSampleBufferRef sample = [frames copyNextSampleBuffer];
            if (!sample) break;
            CMTime time = CMSampleBufferGetPresentationTimeStamp(sample);
            if (!CMTIME_IS_VALID(origin)) origin = time;
            double t = CMTimeGetSeconds(CMTimeSubtract(time, origin));
            CVPixelBufferRef image = CMSampleBufferGetImageBuffer(sample);
            int status = -1;
            if (image && CVPixelBufferGetPixelFormatType(image)==kCVPixelFormatType_32BGRA && CVPixelBufferLockBaseAddress(image,kCVPixelBufferLock_ReadOnly)==kCVReturnSuccess) {
                size_t stride=CVPixelBufferGetBytesPerRow(image), height=CVPixelBufferGetHeight(image);
                status=rc_session_bgra(session,t,(uint32_t)CVPixelBufferGetWidth(image),(uint32_t)height,CVPixelBufferGetBaseAddress(image),stride*height,stride,model,rc_predict);
                CVPixelBufferUnlockBaseAddress(image,kCVPixelBufferLock_ReadOnly);
            }
            CFRelease(sample);
            if (status < 0 || (progress && !progress(t/duration))) return nil;
        }
        if (reader.status != AVAssetReaderStatusCompleted) {
            if (error) *error = reader.error;
            return nil;
        }
        NSData *request = [NSJSONSerialization dataWithJSONObject:@{@"duration":@(duration)} options:0 error:error];
        size_t size = 0;
        const uint8_t *output = rc_session_result(session,0,request.bytes,request.length,&size);
        return output ? [NSData dataWithBytes:output length:size] : nil;
    } @finally {
        if (reader.status==AVAssetReaderStatusReading) [reader cancelReading];
        rc_session_free(session);
        rc_close(model);
    }
}
