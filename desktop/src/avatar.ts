// The screen supplies four RGB565 strips. Browser previews never fetch a URL.
const avatars = new Map<string, string>();
export function avatarUri(parts?: string[]): string | undefined {
  if (typeof document === 'undefined' || parts?.length !== 4 || parts.some(s => !/^[\da-f]{4096}$/i.test(s))) return;
  const hex = parts.join('');
  const previous = avatars.get(hex);
  if (previous) return previous;
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 64;
  const context = canvas.getContext('2d');
  if (!context) return;
  const image = context.createImageData(64, 64);
  for (let i = 0; i < hex.length; i += 4) {
    const rgb = parseInt(hex.slice(i, i + 4), 16);
    image.data[i] = (rgb >> 11) * 255 / 31;
    image.data[i + 1] = ((rgb >> 5) & 63) * 255 / 63;
    image.data[i + 2] = (rgb & 31) * 255 / 31;
    image.data[i + 3] = 255;
  }
  context.putImageData(image, 0, 0);
  const src = canvas.toDataURL();
  if (avatars.size >= 4) avatars.delete(avatars.keys().next().value!);
  avatars.set(hex, src);
  return src;
}
