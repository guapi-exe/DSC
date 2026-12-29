// One nonblocking PulseAudio/PipeWire client per live music lease. Only select a
// monitor reported by the default playback sink, never the default input.
#include <pulse/pulseaudio.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum { Retry = -1, Connecting = -2, Denied = -3 };
typedef struct {
    pa_mainloop *loop;
    pa_context *context;
    pa_stream *stream;
    uint32_t monitor;
    int subscribed, pending, changed, error;
} Playback;

static int failure(Playback *p) {
    int code = pa_context_errno(p->context);
    return code == PA_ERR_ACCESS || code == PA_ERR_AUTHKEY ? Denied : Retry;
}

static void sink_info(pa_context *context, const pa_sink_info *sink, int end, void *user) {
    Playback *p = user;
    if (end) {
        p->pending = 0;
        if (end < 0 || !p->stream) p->error = failure(p);
        return;
    }
    if (!sink || sink->monitor_source == PA_INVALID_INDEX ||
        !sink->monitor_source_name || !sink->monitor_source_name[0]) {
        p->error = Retry;
        return;
    }
    if (p->stream) {
        // Reopen on the new default. Never mix buffered samples from two sinks.
        if (p->monitor != sink->monitor_source) p->error = Retry;
        return;
    }
    pa_sample_spec format = { PA_SAMPLE_S16NE, 48000, 2 };
    pa_channel_map channels;
    pa_channel_map_init_stereo(&channels);
    p->monitor = sink->monitor_source;
    p->stream = pa_stream_new(context, "DSC Music", &format, &channels);
    // 20 ms fragments, 80 ms maximum. Let idle sinks suspend as usual.
    pa_buffer_attr buffer = { 15360, UINT32_MAX, UINT32_MAX, UINT32_MAX, 3840 };
    if (!p->stream || pa_stream_connect_record(p->stream, sink->monitor_source_name, &buffer,
            PA_STREAM_DONT_MOVE | PA_STREAM_ADJUST_LATENCY | PA_STREAM_DONT_INHIBIT_AUTO_SUSPEND) < 0)
        p->error = failure(p);
}

static void server_changed(pa_context *context, pa_subscription_event_type_t type,
                           uint32_t index, void *user) {
    (void)context;
    (void)index;
    if ((type & PA_SUBSCRIPTION_EVENT_FACILITY_MASK) == PA_SUBSCRIPTION_EVENT_SERVER)
        ((Playback *)user)->changed = 1;
}

void dsc_audio_close(void *opaque) {
    Playback *p = opaque;
    if (p->stream) {
        pa_stream_disconnect(p->stream);
        pa_stream_unref(p->stream);
    }
    if (p->context) {
        pa_context_disconnect(p->context);
        pa_context_unref(p->context);
    }
    if (p->loop) pa_mainloop_free(p->loop);
    free(p);
}

void *dsc_audio_open(void) {
    Playback *p = calloc(1, sizeof(*p));
    if (!p) return NULL;
    p->loop = pa_mainloop_new();
    if (p->loop) p->context = pa_context_new(pa_mainloop_get_api(p->loop), "DSC");
    if (!p->context) {
        dsc_audio_close(p);
        return NULL;
    }
    if (pa_context_connect(p->context, NULL, PA_CONTEXT_NOAUTOSPAWN, NULL) < 0)
        p->error = failure(p);
    return p;
}

// Returns a count of signed stereo samples, zero while idle, or a state above.
int dsc_audio_read(void *opaque, int16_t *pcm, size_t capacity) {
    Playback *p = opaque;
    if (p->error) return p->error;
    // prepare() takes microseconds. Never block expiry of a silent capture lease.
    int queued = !p->pending && p->stream && pa_stream_get_state(p->stream) == PA_STREAM_READY &&
                 pa_stream_readable_size(p->stream) > 0;
    if (pa_mainloop_prepare(p->loop, queued ? 0 : 25000) < 0 ||
        pa_mainloop_poll(p->loop) < 0 || pa_mainloop_dispatch(p->loop) < 0) return Retry;
    if (p->error) return p->error;
    pa_context_state_t state = pa_context_get_state(p->context);
    if (!PA_CONTEXT_IS_GOOD(state)) return failure(p);
    if (state != PA_CONTEXT_READY) return Connecting;
    if (!p->subscribed) {
        pa_context_set_subscribe_callback(p->context, server_changed, p);
        pa_operation *op = pa_context_subscribe(p->context, PA_SUBSCRIPTION_MASK_SERVER, NULL, NULL);
        if (!op) return failure(p);
        pa_operation_unref(op);
        p->subscribed = p->changed = 1;
    }
    if (p->changed && !p->pending) {
        pa_operation *op = pa_context_get_sink_info_by_name(p->context, "@DEFAULT_SINK@", sink_info, p);
        if (!op) return failure(p);
        pa_operation_unref(op);
        p->pending = 1;
        p->changed = 0;
    }
    if (!p->stream) return Connecting;
    pa_stream_state_t stream = pa_stream_get_state(p->stream);
    if (!PA_STREAM_IS_GOOD(stream)) return failure(p);
    if (stream != PA_STREAM_READY) return Connecting;
    // Do not deliver the old monitor's queued samples while checking a route change.
    if (p->pending) return 0;
    // Even with DONT_MOVE, fail closed if the server routed us to another source.
    if (pa_stream_get_device_index(p->stream) != p->monitor) return Retry;
    const void *data = NULL;
    size_t bytes = 0;
    if (pa_stream_peek(p->stream, &data, &bytes) < 0) return failure(p);
    if (!bytes) return 0;
    if (bytes % 4) return Retry;
    size_t count = bytes / sizeof(*pcm);
    if (count > capacity) count = capacity & ~(size_t)1;
    size_t n = count * sizeof(*pcm);
    if (data) memcpy(pcm, (const unsigned char *)data + (bytes - n), n);
    else memset(pcm, 0, n); // A hole in the stream, not an empty queue.
    if (pa_stream_drop(p->stream) < 0) return failure(p);
    return (int)count;
}
