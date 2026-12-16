#import <UIKit/UIKit.h>

NS_ASSUME_NONNULL_BEGIN
@interface GolfRuntime : NSObject
+ (BOOL)available;
+ (BOOL)owns:(UIWindow *)window;
+ (nullable UIView *)startInWindow:(UIWindow *)host;
+ (void)pause:(BOOL)paused;
+ (void)display:(NSString *)frame;
@end
NS_ASSUME_NONNULL_END
