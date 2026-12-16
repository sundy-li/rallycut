#import <Foundation/Foundation.h>
// Run on a background queue, without table geometry. Return NO to cancel.
// Supports unrotated local video; model is an already verified local .mlpackage.
FOUNDATION_EXPORT NSData * _Nullable RCAnalyzeAsset(NSURL * _Nonnull video,
    NSURL * _Nonnull package, BOOL (^ _Nullable progress)(double),
    NSError * _Nullable * _Nullable error) API_AVAILABLE(ios(18.0),macos(15.0));
