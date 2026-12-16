#import <CoreML/CoreML.h>
#import <Foundation/Foundation.h>

API_AVAILABLE(macos(15.0))
void *rc_load(const char *path) {
    @autoreleasepool {
        NSError *error = nil;
        NSURL *src = [NSURL fileURLWithPath:[NSString stringWithUTF8String:path]];
        NSURL *compiled = [MLModel compileModelAtURL:src error:&error];
        if (!compiled) { NSLog(@"compile: %@", error); return NULL; }
        MLModelConfiguration *config = [MLModelConfiguration new];
        config.computeUnits = MLComputeUnitsAll;
        MLModel *model = [MLModel modelWithContentsOfURL:compiled configuration:config error:&error];
        if (!model) {
            NSLog(@"load: %@", error);
            [[NSFileManager defaultManager] removeItemAtURL:compiled error:nil];
            return NULL;
        }
        return (__bridge_retained void *)@[model, compiled];
    }
}

void rc_close(void *handle) {
    @autoreleasepool {
        NSArray *objects = (__bridge_transfer NSArray *)handle;
        NSURL *compiled = objects[1];
        objects = nil;
        [[NSFileManager defaultManager] removeItemAtURL:compiled error:nil];
    }
}

// Synchronous only: the caller owns input storage through the autorelease pool.
API_AVAILABLE(macos(15.0))
int rc_predict(void *handle, float *input, int n, float *output) {
    @autoreleasepool {
        MLModel *model = ((__bridge NSArray *)handle)[0];
        NSError *error = nil;
        const NSInteger plane = 288 * 512;
        MLMultiArray *array = [[MLMultiArray alloc] initWithDataPointer:input
            shape:@[@(n), @9, @288, @512] dataType:MLMultiArrayDataTypeFloat32
            strides:@[@(9*plane), @(plane), @512, @1] deallocator:nil error:&error];
        if (!array) { NSLog(@"input: %@", error); return 2; }
        MLDictionaryFeatureProvider *features = [[MLDictionaryFeatureProvider alloc]
            initWithDictionary:@{@"frames": array} error:&error];
        if (!features) { NSLog(@"features: %@", error); return 3; }
        id<MLFeatureProvider> result = [model predictionFromFeatures:features error:&error];
        MLMultiArray *heat = [result featureValueForName:@"heatmap"].multiArrayValue;
        BOOL half = heat.dataType == MLMultiArrayDataTypeFloat16;
        if ((!half && heat.dataType != MLMultiArrayDataTypeFloat32) ||
            ![heat.shape isEqual:@[@(n), @3, @288, @512]] ||
            ![heat.strides isEqual:@[@(3*plane), @(plane), @512, @1]]) {
            NSLog(@"unexpected heatmap: %ld %@ %@ %@", (long)heat.dataType, heat.shape, heat.strides, error);
            return 4;
        }
        NSInteger count = n * 3 * plane;
        NSInteger length = count * (half ? sizeof(_Float16) : sizeof(float));
        __block int status = 5;
        [heat getBytesWithHandler:^(const void *bytes, NSInteger size) {
            if (size >= length) {
                if (half) {
                    const _Float16 *values = bytes;
                    for (NSInteger i = 0; i < count; ++i) output[i] = values[i];
                } else {
                    memcpy(output, bytes, length);
                }
                status = 0;
            }
        }];
        return status;
    }
}
