#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN
// Linked only by the private Lead field build. Pixel scratch is mutable for
// range conversion. The output holds capacity_rows rows of five doubles.
int32_t dimple_play_track(const uint8_t *weights, size_t weights_len,
                          uint8_t *pixels, size_t pixels_len,
                          const double *times, size_t count, size_t departure,
                          int32_t video_range, double x, double y, double diameter,
                          double *out, size_t capacity_rows);

@interface GolfRuntime : NSObject
+ (BOOL)available;
+ (BOOL)owns:(UIWindow *)window;
+ (nullable UIView *)startInWindow:(UIWindow *)host;
+ (void)pause:(BOOL)paused;
+ (void)display:(NSString *)frame;
@end
NS_ASSUME_NONNULL_END
