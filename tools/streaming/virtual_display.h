#pragma once
#include <stdbool.h>
#include <stdint.h>

// This C boundary is all the Swift capture process sees. The optional classes
// are discovered at runtime; linking the capture binary does not require them.
bool DSCCanCreateVirtualDisplay(void);
uint32_t DSCStartVirtualDisplay(uint32_t width, uint32_t height);
void DSCStopVirtualDisplay(void);

// Invalidate the capture at the start of a display reconfiguration, before
// WindowServer can reuse a numeric display ID or move a different display.
bool DSCWatchDisplayLayout(void);
bool DSCDisplayLayoutChanged(void);
void DSCStopWatchingDisplayLayout(void);
