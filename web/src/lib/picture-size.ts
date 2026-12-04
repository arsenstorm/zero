// A picture's size in pixels, read from the head of its data: URL (a JPEG's frame, a PNG's header), so its <img> has
// its room before it's decoded. Anything else (another type, a blob: URL), no size: it takes its room as it comes.
// ponytail: a JPEG's EXIF rotation isn't read; Zero's own JPEGs come upright.
export function pictureSize(
  url: string
): { width: number; height: number } | undefined {
  const comma = url.indexOf(",");
  if (!(url.startsWith("data:") && url.slice(0, comma).endsWith(";base64"))) {
    return;
  }
  const bytes = Uint8Array.from(atob(url.slice(comma + 1)), (c) =>
    c.charCodeAt(0)
  );
  const view = new DataView(bytes.buffer);
  if (bytes.length >= 24 && view.getUint32(0) === 0x89_50_4e_47) {
    return { width: view.getUint32(16), height: view.getUint32(20) };
  }
  if (view.byteLength < 4 || view.getUint16(0) !== 0xff_d8) {
    return;
  }
  // The JPEG's segments, one after another, up to its frame (SOF0 to SOF15, which aren't DHT, JPG or DAC).
  let at = 2;
  while (at + 9 <= bytes.length && bytes[at] === 0xff) {
    const marker = bytes[at + 1];
    if (
      marker >= 0xc0 &&
      marker <= 0xcf &&
      marker !== 0xc4 &&
      marker !== 0xc8 &&
      marker !== 0xcc
    ) {
      return { width: view.getUint16(at + 7), height: view.getUint16(at + 5) };
    }
    at += 2 + view.getUint16(at + 2);
  }
}
