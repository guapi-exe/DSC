// Optional, manually selected temporary display, owned by one DSC-capture
// process. Only Foundation and public SDK headers are used at link time.
#import "virtual_display.h"
#import <Foundation/Foundation.h>
#import <CoreGraphics/CoreGraphics.h>
#import <objc/runtime.h>
#import <dispatch/dispatch.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <string.h>

// Quartz calls the hook before and after a layout change. Do no blocking
// work or WindowServer calls inside it. This helper owns just one capture.
static atomic_bool changed;
static bool watching;

static void invalidateLayout(CGDirectDisplayID display, CGDisplayChangeSummaryFlags flags, void *unused) {
    (void)display; (void)flags; (void)unused;
    atomic_store(&changed, true);
}

bool DSCWatchDisplayLayout(void) {
    if (watching) return false;
    atomic_store(&changed, false);
    watching = CGDisplayRegisterReconfigurationCallback(invalidateLayout, NULL) == kCGErrorSuccess;
    return watching;
}

bool DSCDisplayLayoutChanged(void) {
    return atomic_load(&changed);
}

void DSCStopWatchingDisplayLayout(void) {
    if (watching) CGDisplayRemoveReconfigurationCallback(invalidateLayout, NULL);
    watching = false;
}

// Protocols type the messages to runtime objects. No private class symbol is
// referenced by the executable. Keep this boundary narrow and fail closed if
// a future OS drops any required selector or changes its ABI.
@protocol DSCDescriptor <NSObject>
- (void)setName:(NSString *)name;
- (void)setQueue:(id)queue;
- (void)setSizeInMillimeters:(CGSize)size;
- (void)setMaxPixelsWide:(uint32_t)width;
- (void)setMaxPixelsHigh:(uint32_t)height;
- (void)setSerialNum:(uint32_t)serial;
- (void)setSerialNumber:(uint32_t)serial;
- (void)setProductID:(uint32_t)product;
- (void)setVendorID:(uint32_t)vendor;
@end

@protocol DSCMode <NSObject>
- (instancetype)initWithWidth:(uint32_t)width height:(uint32_t)height refreshRate:(double)rate;
@end

@protocol DSCSettings <NSObject>
- (void)setModes:(NSArray *)modes;
- (void)setHiDPI:(uint32_t)value;
@end

@protocol DSCSurface <NSObject>
- (instancetype)initWithDescriptor:(id)descriptor;
- (BOOL)applySettings:(id)settings;
- (CGDirectDisplayID)displayID;
@end

static id<DSCSurface> surface;

static bool supports(Class cls, SEL selector, const char *returns, const char *arguments) {
    Method method = cls ? class_getInstanceMethod(cls, selector) : NULL;
    if (!method || method_getNumberOfArguments(method) != strlen(arguments) + 2) return false;
    char type[64] = {0};
    method_getReturnType(method, type, sizeof(type));
    if (!type[0] || !strchr(returns, type[0])) return false;
    for (unsigned i = 0; arguments[i]; ++i) {
        method_getArgumentType(method, i + 2, type, sizeof(type));
        if (type[0] != arguments[i]) return false;
        if (type[0] == '{' && strcmp(type, @encode(CGSize)) != 0) return false;
    }
    return true;
}

bool DSCCanCreateVirtualDisplay(void) {
    @autoreleasepool {
        Class descriptor = NSClassFromString(@"CGVirtualDisplayDescriptor");
        Class mode = NSClassFromString(@"CGVirtualDisplayMode");
        Class settings = NSClassFromString(@"CGVirtualDisplaySettings");
        Class display = NSClassFromString(@"CGVirtualDisplay");
        return supports(descriptor, @selector(init), "@", "")
            && supports(descriptor, @selector(setName:), "v", "@")
            && supports(descriptor, @selector(setQueue:), "v", "@")
            && supports(descriptor, @selector(setSizeInMillimeters:), "v", "{")
            && supports(descriptor, @selector(setMaxPixelsWide:), "v", "I")
            && supports(descriptor, @selector(setMaxPixelsHigh:), "v", "I")
            && supports(descriptor, @selector(setSerialNum:), "v", "I")
            && supports(descriptor, @selector(setProductID:), "v", "I")
            && supports(descriptor, @selector(setVendorID:), "v", "I")
            && supports(mode, @selector(initWithWidth:height:refreshRate:), "@", "IId")
            && supports(settings, @selector(init), "@", "")
            && supports(settings, @selector(setModes:), "v", "@")
            && supports(settings, @selector(setHiDPI:), "v", "I")
            && supports(display, @selector(initWithDescriptor:), "@", "@")
            && supports(display, @selector(applySettings:), "Bc", "@")
            && supports(display, @selector(displayID), "I", "");
    }
}

void DSCStopVirtualDisplay(void) {
    @autoreleasepool {
        @synchronized (@"DSC.VirtualDisplay.Lease") {
            // Releasing the final reference tells WindowServer to disconnect.
            // Process exit also closes the session if the OS retains it longer.
            surface = nil;
        }
    }
}

uint32_t DSCStartVirtualDisplay(uint32_t width, uint32_t height) {
    if (width < 1024 || width > 2048 || height * 4ULL != width * 3ULL) return 0;
    @autoreleasepool {
        @synchronized (@"DSC.VirtualDisplay.Lease") {
            if (surface || !DSCCanCreateVirtualDisplay()) return 0;
            @try {
                Class descClass = NSClassFromString(@"CGVirtualDisplayDescriptor");
                Class modeClass = NSClassFromString(@"CGVirtualDisplayMode");
                Class settingsClass = NSClassFromString(@"CGVirtualDisplaySettings");
                Class displayClass = NSClassFromString(@"CGVirtualDisplay");
                id<DSCDescriptor> descriptor = [[descClass alloc] init];
                id<DSCSettings> settings = [[settingsClass alloc] init];
                id<DSCMode> mode = [(id<DSCMode>)[modeClass alloc] initWithWidth:width
                                                                         height:height
                                                                    refreshRate:60.0];
                if (!descriptor || !settings || !mode) return 0;
                [descriptor setName:@"DSC Temporary Display"];
                [descriptor setQueue:dispatch_queue_create("desk.dsc.display", DISPATCH_QUEUE_SERIAL)];
                [descriptor setMaxPixelsWide:width];
                [descriptor setMaxPixelsHigh:height];
                [descriptor setSizeInMillimeters:CGSizeMake(width * 25.4 / 144, height * 25.4 / 144)];
                [descriptor setVendorID:0x1263];
                [descriptor setProductID:0x4453];
                // Different sessions should not inherit an old mirror setting.
                uint32_t serial = arc4random_uniform(0x7ffffffeU) + 1;
                [descriptor setSerialNum:serial];
                if (supports(descClass, @selector(setSerialNumber:), "v", "I")) {
                    [descriptor setSerialNumber:serial];
                }
                [settings setHiDPI:0];
                [settings setModes:@[mode]];
                id<DSCSurface> candidate = [(id<DSCSurface>)[displayClass alloc] initWithDescriptor:descriptor];
                if (!candidate || ![candidate applySettings:settings]) return 0;
                CGDirectDisplayID number = [candidate displayID];
                if (!number || number == CGMainDisplayID() || atexit(DSCStopVirtualDisplay) != 0) return 0;
                surface = candidate;
                return number;
            } @catch (NSException *exception) {
                (void)exception;
                return 0;
            }
        }
    }
}
