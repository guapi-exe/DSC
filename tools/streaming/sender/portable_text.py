"""Bounded static text refresh for a negotiated 24-bit original-size desktop."""
import struct

try:
    import lz4.block as block
except ImportError:  # An unpackaged Python sender can still send plain video.
    block = None

WIDTH, HEIGHT = 2048, 1536


def panel_fit(w, h, size):
    # Identical sampling and even chroma offsets for video and hidden RGB rows.
    tw, th = size
    iw = min(tw, max(2, round(tw * 3*w/(4*h)))) & ~1
    ih = min(th, max(2, round(th * 4*h/(3*w)))) & ~1
    return iw, ih, ((tw-iw)//2)&~1, ((th-ih)//2)&~1


def panel_pixels(sample):
    import av
    import numpy as np
    data, w, h = sample
    if (w, h) == (WIDTH, HEIGHT) and len(data) == w*h*3:
        # Linux already scaled and letterboxed this full-colour frame.
        return np.frombuffer(data, dtype=np.uint8).reshape(h, w, 3)
    if len(data) != w*h*4:
        return None  # Never reconstruct a supposed exact image from I420.
    iw, ih, x, y = panel_fit(w, h, (WIDTH, HEIGHT))
    pixels = np.frombuffer(data, dtype=np.uint8).reshape(h, w, 4)
    image = av.VideoFrame.from_numpy_buffer(pixels, format='bgra')
    inner = image.reformat(width=iw, height=ih, format='bgr24').to_ndarray()
    if (iw, ih) == (WIDTH, HEIGHT):
        return inner
    output = np.zeros((HEIGHT, WIDTH, 3), dtype=np.uint8)
    output[y:y+ih, x:x+iw] = inner
    return output


def bands(sample, wireless):
    """Preflight the whole image. Photos/noisy content stay on video, no partial upload."""
    if block is None:
        return None
    frame = panel_pixels(sample)
    if frame is None:
        return None
    limit = (24 if wireless else 48)*1024
    budget = limit*32
    result = []
    y = 0
    # The receiver rotates RGB on write, unlike preflipped video.
    while y < HEIGHT and len(result) < 64:
        h = min(96, HEIGHT-y)
        for attempt in range(3):
            packed = block.compress(frame[y:y+h], store_size=False)
            if len(packed)+28 <= limit:
                break
            # A small photograph can sit at either end of a mostly empty
            # strip. If the proportional estimate missed, use a size even
            # an all-literal LZ4 block can fit (3 or 7 full panel rows).
            safe = (limit-256)//(WIDTH*3)
            h = min(h, safe) if attempt else max(1, h*(limit-256)//len(packed))
        else:
            return None
        budget -= 28+len(packed)
        if budget < 16:
            return None
        result.append(struct.pack('>HHHHI', 0, y, WIDTH, h, len(packed))+packed)
        y += h
    return result if y == HEIGHT else None


def packet(seq, body=None, *, ping=False):
    if body is not None:
        # Staging starts at row zero on a hidden surface. No partial display.
        return struct.pack('>4sIIHH', b'TDS1', seq, len(body), 1, 160)+body
    return struct.pack('>4sIIHH', b'TDS1', seq, 0, 0, 2 if ping else 33)
