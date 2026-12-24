// PNG reading and writing plus Lanczos scaling, using only Node's zlib.
// The scaling and blending follow Pillow's integer arithmetic, so the artwork stays pixel-identical.

import { crc32, deflateSync, inflateSync } from 'node:zlib';

/** Pixels as RGBA, 8 bits per channel. */
export interface Image {
  width: number;
  height: number;
  data: Uint8Array;
}

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

export function chunk(type: string, data: Uint8Array): Buffer {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const [pa, pb, pc] = [Math.abs(p - a), Math.abs(p - b), Math.abs(p - c)];
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

function predict(filter: number, a: number, b: number, c: number): number {
  switch (filter) {
    case 0:
      return 0;
    case 1:
      return a;
    case 2:
      return b;
    case 3:
      return (a + b) >> 1;
    case 4:
      return paeth(a, b, c);
    default:
      throw new Error(`Unknown PNG filter ${filter}`);
  }
}

/** Reads non-interlaced PNGs with 8-bit RGB or RGBA, or a palette. */
export function decode(png: Uint8Array): Image {
  const file = Buffer.from(png);
  if (!file.subarray(0, 8).equals(SIGNATURE)) throw new Error('Not a PNG file');
  const parts: Buffer[] = [];
  let header: Buffer | undefined;
  let palette: Buffer = Buffer.alloc(0);
  let alpha: Buffer = Buffer.alloc(0);
  let ended = false;
  for (let at = 8; !ended; ) {
    if (at + 12 > file.length) throw new Error('The PNG file is cut off');
    const length = file.readUInt32BE(at);
    const end = at + 8 + length;
    if (end + 4 > file.length) throw new Error('The PNG file is cut off');
    if (crc32(file.subarray(at + 4, end)) !== file.readUInt32BE(end)) throw new Error('A PNG checksum is wrong');
    const type = file.toString('latin1', at + 4, at + 8);
    const data = file.subarray(at + 8, end);
    if (type === 'IHDR') header = data;
    else if (type === 'PLTE') palette = data;
    else if (type === 'tRNS') alpha = data;
    else if (type === 'IDAT') parts.push(data);
    else if (type === 'IEND') ended = true;
    at = end + 4;
  }
  if (!header) throw new Error('The PNG file has no header');
  const width = header.readUInt32BE(0);
  const height = header.readUInt32BE(4);
  const depth = header.readUInt8(8);
  const colorType = header.readUInt8(9);
  const channels = new Map([[2, 3], [3, 1], [6, 4]]).get(colorType);
  if (!channels || (colorType !== 3 && depth !== 8) || depth > 8 || header.readUInt8(12) !== 0) {
    throw new Error('Unsupported PNG type: use 8-bit RGB or RGBA without interlacing');
  }

  const stride = Math.ceil((width * channels * depth) / 8);
  const step = Math.max(1, (channels * depth) >> 3);
  const raw = inflateSync(Buffer.concat(parts));
  if (raw.length !== (stride + 1) * height) throw new Error('The PNG pixel data has the wrong size');
  const lines = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw.readUInt8(y * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const at = y * stride + x;
      const a = x >= step ? lines[at - step]! : 0;
      const b = y > 0 ? lines[at - stride]! : 0;
      const c = x >= step && y > 0 ? lines[at - stride - step]! : 0;
      lines[at] = raw[y * (stride + 1) + 1 + x]! + predict(filter, a, b, c);
    }
  }

  const data = new Uint8Array(width * height * 4);
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const to = (y * width + x) * 4;
      if (colorType === 3) {
        const bit = x * depth;
        const index = (lines[y * stride + (bit >> 3)]! >> (8 - depth - (bit & 7))) & ((1 << depth) - 1);
        data.set(palette.subarray(index * 3, index * 3 + 3), to);
        data[to + 3] = alpha[index] ?? 255;
      } else {
        const from = y * stride + x * channels;
        data.set(lines.subarray(from, from + channels), to);
        if (channels === 3) data[to + 3] = 255;
      }
    }
  }
  return { width, height, data };
}

function assemble(width: number, height: number, depth: number, colorType: number, extra: Buffer[], raw: Uint8Array) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.writeUInt8(depth, 8);
  header.writeUInt8(colorType, 9);
  const pixels = deflateSync(raw, { level: 9, memLevel: 9 });
  const end = chunk('IEND', new Uint8Array());
  return Buffer.concat([SIGNATURE, chunk('IHDR', header), ...extra, chunk('IDAT', pixels), end]);
}

/** Writes RGBA, or RGB when `opaque` is set. Each line gets the filter with the smallest differences. */
export function encode(image: Image, opaque = false): Buffer {
  const channels = opaque ? 3 : 4;
  const stride = image.width * channels;
  const lines = new Uint8Array(stride * image.height);
  for (let i = 0; i < image.width * image.height; i++) {
    lines.set(image.data.subarray(i * 4, i * 4 + channels), i * channels);
  }
  const raw = new Uint8Array((stride + 1) * image.height);
  for (let y = 0; y < image.height; y++) {
    let best = Infinity;
    for (let filter = 0; filter <= 4; filter++) {
      const line = new Uint8Array(stride + 1);
      line[0] = filter;
      let sum = 0;
      for (let x = 0; x < stride; x++) {
        const at = y * stride + x;
        const a = x >= channels ? lines[at - channels]! : 0;
        const b = y > 0 ? lines[at - stride]! : 0;
        const c = x >= channels && y > 0 ? lines[at - stride - channels]! : 0;
        const value = (lines[at]! - predict(filter, a, b, c)) & 255;
        line[x + 1] = value;
        sum += value < 128 ? value : 256 - value;
      }
      if (sum < best) {
        best = sum;
        raw.set(line, y * (stride + 1));
      }
    }
  }
  return assemble(image.width, image.height, 8, opaque ? 2 : 6, [], raw);
}

type Color = readonly [number, number, number, number];

/** Median cut: splits the colour box with the widest range until there are `count` boxes. */
function choosePalette(image: Image, count: number): Color[] {
  const pixels: Color[] = [];
  for (let i = 0; i < image.data.length; i += 4) {
    const [r, g, b, a] = image.data.subarray(i, i + 4) as unknown as Color;
    // Invisible pixels must not use up colours.
    pixels.push(a === 0 ? [0, 0, 0, 0] : [r, g, b, a]);
  }
  const widest = (box: Color[]) => {
    const ranges = ([0, 1, 2, 3] as const).map((channel) => {
      let low = 255;
      let high = 0;
      for (const pixel of box) {
        low = Math.min(low, pixel[channel]);
        high = Math.max(high, pixel[channel]);
      }
      return { channel, range: high - low };
    });
    return ranges.reduce((a, b) => (b.range > a.range ? b : a));
  };
  const boxes = [pixels];
  while (boxes.length < count) {
    const ranked = boxes.map((box, index) => ({ index, ...widest(box), size: box.length }));
    const next = ranked.reduce((a, b) => (b.range * Math.sqrt(b.size) > a.range * Math.sqrt(a.size) ? b : a));
    if (next.range === 0) break;
    const box = boxes[next.index]!.sort((a, b) => a[next.channel] - b[next.channel]);
    // Cut at the median, but never between equal values.
    let cut = box.length >> 1;
    const value = box[cut]![next.channel];
    while (cut > 0 && box[cut - 1]![next.channel] === value) cut--;
    if (cut === 0) while (box[cut]![next.channel] === value) cut++;
    boxes.splice(next.index, 1, box.slice(0, cut), box.slice(cut));
  }
  return boxes.map((box) => {
    const mean = ([0, 1, 2, 3] as const).map((c) => Math.round(box.reduce((sum, p) => sum + p[c], 0) / box.length));
    return mean as unknown as Color;
  });
}

/** Writes a palette PNG with at most `colors` (up to 16) colours. */
export function encodeIndexed(image: Image, colors: number): Buffer {
  // Transparent entries first keeps the tRNS chunk short.
  const palette = choosePalette(image, Math.min(colors, 16)).sort((a, b) => a[3] - b[3]);
  const stride = Math.ceil(image.width / 2);
  const raw = new Uint8Array((stride + 1) * image.height);
  for (let i = 0; i < image.width * image.height; i++) {
    const pixel = image.data.subarray(i * 4, i * 4 + 4);
    let best = 0;
    let bestDistance = Infinity;
    palette.forEach((color, index) => {
      let distance = (pixel[3]! - color[3]) ** 2;
      for (const c of [0, 1, 2] as const) distance += ((pixel[c]! * pixel[3]! - color[c] * color[3]) / 255) ** 2;
      if (distance < bestDistance) [best, bestDistance] = [index, distance];
    });
    const x = i % image.width;
    const at = Math.floor(i / image.width) * (stride + 1) + 1 + (x >> 1);
    raw[at] = raw[at]! | (x % 2 === 0 ? best << 4 : best);
  }
  const visible = palette.findIndex((color) => color[3] === 255);
  const alpha = palette.slice(0, visible < 0 ? palette.length : visible).map((color) => color[3]);
  const extra = [chunk('PLTE', Uint8Array.from(palette.flatMap((color) => color.slice(0, 3))))];
  if (alpha.length) extra.push(chunk('tRNS', Uint8Array.from(alpha)));
  return assemble(image.width, image.height, 4, 3, extra, raw);
}

// --- scaling and blending

const PRECISION = 2 ** 22;

function lanczos(x: number): number {
  if (x === 0) return 1;
  if (x < -3 || x >= 3) return 0;
  const sinc = (v: number) => Math.sin(v * Math.PI) / (v * Math.PI);
  return sinc(x) * sinc(x / 3);
}

function weights(from: number, to: number): { start: number; factors: number[] }[] {
  const scale = from / to;
  const stretch = Math.max(scale, 1);
  return Array.from({ length: to }, (_, index) => {
    const center = (index + 0.5) * scale;
    const start = Math.max(0, Math.trunc(center - 3 * stretch + 0.5));
    const end = Math.min(from, Math.trunc(center + 3 * stretch + 0.5));
    const values = Array.from({ length: end - start }, (_, i) => lanczos((i + start - center + 0.5) / stretch));
    const total = values.reduce((sum, value) => sum + value, 0);
    return { start, factors: values.map((v) => Math.trunc((v / total) * PRECISION + (v < 0 ? -0.5 : 0.5))) };
  });
}

/** Scales one axis. `stride` is the distance between neighbours on that axis, in pixels. */
function scaleAxis(source: Uint8Array, lines: number, lineStep: number, stride: number, from: number, to: number) {
  const out = new Uint8Array(lines * to * 4);
  const plan = weights(from, to);
  const outStep = stride === 1 ? to : 1;
  const outStride = stride === 1 ? 1 : lines;
  for (let line = 0; line < lines; line++) {
    plan.forEach(({ start, factors }, index) => {
      for (let c = 0; c < 4; c++) {
        let sum = PRECISION / 2;
        factors.forEach((factor, i) => (sum += source[(line * lineStep + (start + i) * stride) * 4 + c]! * factor));
        out[(line * outStep + index * outStride) * 4 + c] = Math.min(255, Math.max(0, Math.floor(sum / PRECISION)));
      }
    });
  }
  return out;
}

const div255 = (value: number) => ((value >> 8) + value) >> 8;

export function resize(image: Image, width: number, height: number): Image {
  if (width === image.width && height === image.height) return { ...image, data: image.data.slice() };
  // Scale premultiplied colours, so transparent pixels do not bleed into the edges.
  const data = image.data.slice();
  for (let i = 0; i < data.length; i += 4) {
    for (let c = 0; c < 3; c++) data[i + c] = div255(data[i + c]! * data[i + 3]! + 128);
  }
  const rows = scaleAxis(data, image.height, image.width, 1, image.width, width);
  const out = scaleAxis(rows, width, 1, width, image.height, height);
  for (let i = 0; i < out.length; i += 4) {
    const alpha = out[i + 3]!;
    if (alpha === 0 || alpha === 255) continue;
    for (let c = 0; c < 3; c++) out[i + c] = Math.min(255, Math.trunc((255 * out[i + c]!) / alpha));
  }
  return { width, height, data: out };
}

/** Draws `top` over `base` at the given position. */
export function composite(base: Image, top: Image, left: number, topEdge: number): void {
  for (let y = 0; y < top.height; y++) {
    for (let x = 0; x < top.width; x++) {
      const from = (y * top.width + x) * 4;
      const to = ((y + topEdge) * base.width + x + left) * 4;
      const alpha = top.data[from + 3]!;
      if (alpha === 0) continue;
      const total = alpha * 255 + base.data[to + 3]! * (255 - alpha);
      const share = Math.trunc((alpha * 255 * 255 * 128) / total);
      for (let c = 0; c < 3; c++) {
        const mixed = top.data[from + c]! * share + base.data[to + c]! * (255 * 128 - share);
        base.data[to + c] = div255(mixed + (0x80 << 7)) >> 7;
      }
      base.data[to + 3] = div255(total + 0x80);
    }
  }
}
