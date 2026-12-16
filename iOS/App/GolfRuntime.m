#import "GolfRuntime.h"
#import <mach-o/ldsyms.h>
#import <crt_externs.h>

// Load only the signed framework inside this app. Simulators use their own
// framework. Catalyst has no Unity dependency. Signatures follow UnityFramework.h in the export.
@protocol GolfController
@property(nonatomic, readonly) UIWindow *window;
@property(nonatomic, readonly) UIView *rootView;
@end

@protocol GolfEngine
+ (id<GolfEngine>)getInstance;
- (id<GolfController>)appController;
- (void)setExecuteHeader:(const void *)header;
- (void)runEmbeddedWithArgc:(int)argc argv:(char **)argv appLaunchOpts:(NSDictionary *)options;
- (void)pause:(bool)pause;
- (void)sendMessageToGOWithName:(const char *)object functionName:(const char *)name message:(const char *)message;
@end

@implementation GolfRuntime
static id<GolfEngine> engine;

+ (NSBundle *)framework {
    NSURL *url = [NSBundle.mainBundle.privateFrameworksURL URLByAppendingPathComponent:@"UnityFramework.framework"];
    return url ? [NSBundle bundleWithURL:url] : nil;
}

+ (BOOL)available {
    return [self framework] != nil &&
        [NSFileManager.defaultManager fileExistsAtPath:
            [NSBundle.mainBundle.bundlePath stringByAppendingPathComponent:@"Data/globalgamemanagers"]];
}

+ (BOOL)owns:(UIWindow *)window {
    if (!engine) return NO;
    // The controller may be installed before Unity publishes its window.
    UIViewController *root = window.rootViewController;
    return engine.appController.window == window ||
        (root && [NSBundle bundleForClass:root.class] == [self framework]);
}

+ (UIView *)startInWindow:(UIWindow *)host {
    if (!engine) {
        NSBundle *bundle = [self framework];
        if (![self available] || ![bundle load]) return nil;
        Class<GolfEngine> factory = (Class<GolfEngine>)bundle.principalClass;
        if (![bundle.principalClass respondsToSelector:@selector(getInstance)]) return nil;
        engine = [factory getInstance];
        [engine setExecuteHeader:&_mh_execute_header];
        [engine runEmbeddedWithArgc:*_NSGetArgc() argv:*_NSGetArgv() appLaunchOpts:nil];
        // UIKit checks even hidden windows when the scene rotates. The player's
        // controller is landscape-only. Keep its view for GolfSurface, but
        // disconnect its startup window before restoring the portrait host.
        UIWindow *playerWindow = engine.appController.window;
        if (playerWindow != host) {
            playerWindow.hidden = YES;
            playerWindow.windowScene = nil;
        }
        [host makeKeyAndVisible];
    }
    return engine.appController.rootView;
}

+ (void)pause:(BOOL)paused {
    [engine pause:paused];
}

+ (void)display:(NSString *)frame {
    [engine sendMessageToGOWithName:"Cypress Cove" functionName:"DisplayShot" message:frame.UTF8String];
}
@end
