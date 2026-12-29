// ScreenCaptureKit system audio only. The display selects the audio mix; there is
// no screen output or microphone output. Only a UI action can request access.
#import <Foundation/Foundation.h>
#import <dispatch/dispatch.h>
#import <CoreGraphics/CoreGraphics.h>
#import <CoreMedia/CoreMedia.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <AppKit/NSRunningApplication.h>
#import <CoreServices/CoreServices.h>
#import <ScriptingBridge/ScriptingBridge.h>
#include <math.h>
#include <stdint.h>
#include <string.h>

// Retain at most 80 ms, dropping old stereo frames if the consumer falls behind.
enum { MaxFrames = 3840 };
typedef struct {
    int16_t pcm[2 * MaxFrames];
    size_t head, count;
} AudioFIFO;

static int16_t quantize(float value) {
    if (!isfinite(value)) return 0;
    if (value >= 1.f) return INT16_MAX;
    if (value <= -1.f) return INT16_MIN;
    return (int16_t)(value * 32768.f);
}

static void enqueue(AudioFIFO *q, const float *left, const float *right,
                    size_t stride, size_t frames) {
    if (frames > MaxFrames) {
        size_t skip = (frames - MaxFrames) * stride;
        left += skip;
        right += skip;
        frames = MaxFrames;
    }
    size_t tail = (q->head + q->count) % MaxFrames;
    for (size_t i = 0; i < frames; ++i) {
        q->pcm[2 * tail] = quantize(left[i * stride]);
        q->pcm[2 * tail + 1] = quantize(right[i * stride]);
        tail = (tail + 1) % MaxFrames;
    }
    q->count += frames;
    if (q->count > MaxFrames) {
        q->head = tail;
        q->count = MaxFrames;
    }
}

static int dequeue(AudioFIFO *q, int16_t *pcm, size_t capacity) {
    size_t frames = q->count < capacity / 2 ? q->count : capacity / 2;
    size_t first = frames < MaxFrames - q->head ? frames : MaxFrames - q->head;
    memcpy(pcm, q->pcm + 2 * q->head, 2 * first * sizeof(*pcm));
    memcpy(pcm + 2 * first, q->pcm, 2 * (frames - first) * sizeof(*pcm));
    q->count -= frames;
    q->head = (q->head + frames) % MaxFrames;
    return (int)(2 * frames);
}

API_AVAILABLE(macos(13.0))
@interface DSCMusicOutput : NSObject <SCStreamOutput, SCStreamDelegate> {
    NSCondition *_lock;
    dispatch_queue_t _queue;
    SCStream *_stream;
    AudioFIFO _fifo;
    BOOL _closed;
    BOOL _blocked;
}
- (void)start;
- (void)close;
- (int)read:(int16_t *)pcm capacity:(size_t)capacity;
@end

@implementation DSCMusicOutput
- (instancetype)init {
    if ((self = [super init])) {
        _lock = [NSCondition new];
        _queue = dispatch_queue_create("dsc.music.audio", DISPATCH_QUEUE_SERIAL);
    }
    return self;
}

- (void)start {
    [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
        completionHandler:^(SCShareableContent *content, NSError *error) {
            SCDisplay *display = content.displays.firstObject;
            if (error || !display) {
                [self->_lock lock];
                self->_blocked = error != nil;
                self->_closed = YES;
                [self->_lock signal];
                [self->_lock unlock];
                return;
            }
            [self->_lock lock];
            BOOL cancelled = self->_closed;
            [self->_lock unlock];
            if (cancelled) return;

            SCContentFilter *filter = [[SCContentFilter alloc] initWithDisplay:display excludingWindows:@[]];
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.capturesAudio = YES;
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 150000
            if (@available(macOS 15.0, *)) config.captureMicrophone = NO;
#endif
            config.excludesCurrentProcessAudio = NO; // Include the local DSC player.
            config.sampleRate = 48000;
            config.channelCount = 2;
            SCStream *stream = [[SCStream alloc] initWithFilter:filter configuration:config delegate:self];
            NSError *failure = nil;
            if (![stream addStreamOutput:self type:SCStreamOutputTypeAudio sampleHandlerQueue:self->_queue error:&failure]) {
                [self close];
                return;
            }
            [stream startCaptureWithCompletionHandler:^(NSError *startError) {
                [self->_lock lock];
                if (startError) self->_blocked = self->_closed = YES;
                BOOL stopped = self->_closed;
                if (!stopped) self->_stream = stream;
                [self->_lock signal];
                [self->_lock unlock];
                // The worker can have expired while the asynchronous start was pending.
                if (stopped && !startError) [stream stopCaptureWithCompletionHandler:nil];
            }];
        }];
}

- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    [_lock lock];
    // The system's Stop Sharing action may leave the OS grant in place.
    // Do not silently resume this stream from the background polling loop.
    _blocked = YES;
    _closed = YES;
    [_lock signal];
    [_lock unlock];
}

- (void)stream:(SCStream *)stream didOutputSampleBuffer:(CMSampleBufferRef)sample
             ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeAudio || !CMSampleBufferIsValid(sample) ||
        !CMSampleBufferDataIsReady(sample)) return;
    CMItemCount frames = CMSampleBufferGetNumSamples(sample);
    CMFormatDescriptionRef format = CMSampleBufferGetFormatDescription(sample);
    if (!format || frames <= 0 || frames > 16384) return;
    const AudioStreamBasicDescription *asbd = CMAudioFormatDescriptionGetStreamBasicDescription(format);
    if (!asbd || asbd->mFormatID != kAudioFormatLinearPCM ||
        !(asbd->mFormatFlags & kAudioFormatFlagIsFloat) ||
        (asbd->mFormatFlags & kAudioFormatFlagIsBigEndian) ||
        asbd->mBitsPerChannel != 32 || asbd->mChannelsPerFrame != 2 ||
        asbd->mSampleRate != 48000) return;

    BOOL planar = (asbd->mFormatFlags & kAudioFormatFlagIsNonInterleaved) != 0;
    size_t stride = planar ? 1 : 2;
    if (asbd->mBytesPerFrame != stride * sizeof(float)) return;
    struct { AudioBufferList list; AudioBuffer extra; } buffers = {0};
    CMBlockBufferRef block = NULL;
    OSStatus status = CMSampleBufferGetAudioBufferListWithRetainedBlockBuffer(
        sample, NULL, &buffers.list, sizeof(buffers), NULL, NULL,
        kCMSampleBufferFlag_AudioBufferList_Assure16ByteAlignment, &block);
    if (status == 0 && buffers.list.mNumberBuffers == (planar ? 2 : 1)) {
        const AudioBuffer *left = buffers.list.mBuffers;
        const AudioBuffer *right = planar ? &buffers.extra : left;
        size_t bytes = frames * stride * sizeof(float);
        if (left->mData && right->mData && left->mDataByteSize >= bytes && right->mDataByteSize >= bytes &&
            left->mNumberChannels == stride && right->mNumberChannels == stride) {
            const float *l = left->mData;
            const float *r = planar ? right->mData : l + 1;
            [_lock lock];
            if (!_closed) {
                enqueue(&_fifo, l, r, stride, (size_t)frames);
                [_lock signal];
            }
            [_lock unlock];
        }
    }
    if (block) CFRelease(block);
}

- (int)read:(int16_t *)pcm capacity:(size_t)capacity {
    [_lock lock];
    if (!_closed && (!_stream || !_fifo.count)) {
        [_lock waitUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.025]];
    }
    int samples = _blocked ? -3 : _closed ? -1 : !_stream ? -2 : dequeue(&_fifo, pcm, capacity);
    [_lock unlock];
    return samples;
}

- (void)close {
    [_lock lock];
    _closed = YES;
    SCStream *stream = _stream;
    _stream = nil;
    [_lock signal];
    [_lock unlock];
    [stream stopCaptureWithCompletionHandler:nil];
}
@end

int dsc_audio_access(int prompt) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            return CGPreflightScreenCaptureAccess() || (prompt && CGRequestScreenCaptureAccess());
        }
        return -1;
    }
}

void *dsc_audio_open(void) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            // This worker can run in the tray. Only check existing consent, never ask for it.
            if (!CGPreflightScreenCaptureAccess()) return NULL;
            DSCMusicOutput *output = [DSCMusicOutput new];
            [output start];
            return (__bridge_retained void *)output;
        }
        return NULL;
    }
}

int dsc_audio_read(void *opaque, int16_t *pcm, size_t capacity) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            return [(__bridge DSCMusicOutput *)opaque read:pcm capacity:capacity];
        }
        return -1;
    }
}

void dsc_audio_close(void *opaque) {
    @autoreleasepool {
        if (@available(macOS 13.0, *)) {
            DSCMusicOutput *output = (__bridge_transfer DSCMusicOutput *)opaque;
            [output close];
        }
    }
}

// Only target an already-running process. Polling and transport controls must
// never start an app or request new Apple Events permissions from the tray.
static pid_t musicPID(int i) {
    if (i != 0 && i != 1) return 0;
    NSString *bundle = i == 0 ? @"com.apple.Music" : @"com.spotify.client";
    NSRunningApplication *app = [NSRunningApplication runningApplicationsWithBundleIdentifier:bundle].firstObject;
    return app && ![app isTerminated] && [app isFinishedLaunching] ? app.processIdentifier : 0;
}

static BOOL mayControl(pid_t pid, BOOL prompt) {
    if (pid <= 0) return NO;
    NSAppleEventDescriptor *target = [NSAppleEventDescriptor descriptorWithProcessIdentifier:pid];
    return target && AEDeterminePermissionToAutomateTarget(target.aeDesc, typeWildCard, typeWildCard, prompt) == noErr;
}

int dsc_player_consent(void) {
    @autoreleasepool {
        int opened = 0, allowed = 0;
        for (int i=0; i<2; ++i) {
            pid_t pid = musicPID(i);
            if (pid <= 0) continue;
            opened = 1;
            if (mayControl(pid, YES)) allowed |= 1 << i;
        }
        return opened && !allowed ? -1 : allowed;
    }
}

// Both dictionaries expose these selectors. Read numeric fields using KVC:
// duration is a floating-point number in Music and an integer in Spotify.
@protocol DSCPlayback
- (void)playpause;
- (void)nextTrack;
- (void)previousTrack;
- (void)setPlayerPosition:(double)value;
@end

static SBApplication<DSCPlayback> *musicApp(pid_t pid) {
    if (!mayControl(pid, NO)) return nil;
    SBApplication *app = [SBApplication applicationWithProcessIdentifier:pid];
    if (![app isRunning]) return nil;
    app.sendMode = kAEWaitReply | kAENeverInteract;
    app.timeout = 6; // 60ths of a second per event, on a background worker.
    return (SBApplication<DSCPlayback> *)app;
}

static id property(id obj, NSString *key) {
    @try { return [obj valueForKey:key]; }
    @catch (NSException *e) { return nil; }
}

static NSString *trackText(id track, NSString *key, NSUInteger limit) {
    id text = property(track, key);
    if (![text isKindOfClass:NSString.class]) return @"";
    if ([text length] <= limit) return text;
    return [text substringWithRange:[text rangeOfComposedCharacterSequencesForRange:NSMakeRange(0, limit)]];
}

size_t dsc_player_read(int index, uint8_t *buffer, size_t capacity) {
    @autoreleasepool {
        @try {
            pid_t pid = musicPID(index);
            SBApplication *app = musicApp(pid);
            if (!app) return 0;
            unsigned state = [property(app, @"playerState") unsignedIntValue];
            if (state != 'kPSP' && state != 'kPSp') return 0;
            id track = property(app, @"currentTrack");
            NSString *title = trackText(track, @"name", 200);
            if (!title.length) return 0;
            id raw = property(track, @"duration");
            double duration = [raw doubleValue] * (index ? 1. : 1000.);
            if (!isfinite(duration) || duration < 0 || duration > 86400000.) duration = 0;
            id pos = property(app, @"playerPosition");
            double ms = [pos doubleValue] * 1000.;
            BOOL hasPosition = pos && isfinite(ms) && ms >= 0 && ms <= 86400000.;
            NSDictionary *record = @{
                @"pid": @(pid), @"title": title, @"playing": state == 'kPSP' ? @YES : @NO,
                @"id": trackText(track,index ? @"id" : @"persistentID", 180),
                @"artist": trackText(track,@"artist",180), @"album": trackText(track,@"album",180),
                @"duration": @(llround(duration)), @"position": hasPosition ? @(llround(ms)) : NSNull.null,
                @"toggle": @([app respondsToSelector:@selector(playpause)]),
                @"previous": @([app respondsToSelector:@selector(previousTrack)]),
                @"next": @([app respondsToSelector:@selector(nextTrack)]),
                @"seek": hasPosition && duration > 0 && [app respondsToSelector:@selector(setPlayerPosition:)] ? @YES : @NO
            };
            NSData *bytes = [NSJSONSerialization dataWithJSONObject:record options:0 error:nil];
            if (!bytes.length || bytes.length > capacity) return 0;
            memcpy(buffer, bytes.bytes, bytes.length);
            return bytes.length;
        } @catch (NSException *e) { return 0; }
    }
}

int dsc_player_control(int index, int pid, int command, uint64_t ms) {
    @autoreleasepool {
        @try {
            if (musicPID(index) != pid) return 0;
            SBApplication<DSCPlayback> *app = musicApp(pid);
            if (!app) return 0;
            switch (command) {
                case 1: case 2: {
                    unsigned state = [property(app, @"playerState") unsignedIntValue];
                    if (state != 'kPSP' && state != 'kPSp') return 0;
                    if ((state == 'kPSP') == (command == 1)) return 1;
                    [app playpause];
                    break;
                }
                case 3: [app nextTrack]; break;
                case 4: [app previousTrack]; break;
                case 5: [app setValue:@(ms / 1000.) forKey:@"playerPosition"]; break;
                default: return 0;
            }
            return [app lastError] == nil;
        } @catch (NSException *e) { return 0; }
    }
}
