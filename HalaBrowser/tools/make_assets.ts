// Builds the PNG icons, the Windows .ico and a contact sheet from the 1024x1024 master image.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { composite, decode, encode, resize } from './png.ts';
import type { Image } from './png.ts';

const HELP = `Usage: node HalaBrowser/tools/make_assets.ts [options]

Builds brand-*.png, hala.ico and contact-sheet.png from a 1024x1024 master image.

  --source <png>   Master image (default: opencode/brand-1024.png in the temp folder)
  --out-dir <dir>  Output folder (default: HalaBrowser/branding, replacing the files there)
  --dry-run        Lists the files. Writes nothing.
  --help           Shows this text.`;

const PNG_SIZES = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
const ICO_SIZES = [16, 24, 32, 48, 64, 128, 256];
const SHEET_SIZES = [16, 24, 32, 48, 64, 128];

function buildIco(master: Image): Buffer {
  const images = ICO_SIZES.map((size) => encode(resize(master, size, size)));
  const header = Buffer.alloc(6 + 16 * images.length);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = header.length;
  images.forEach((image, index) => {
    const at = 6 + 16 * index;
    // 256 is stored as 0.
    const size = ICO_SIZES[index]! % 256;
    header.writeUInt8(size, at);
    header.writeUInt8(size, at + 1);
    header.writeUInt16LE(32, at + 6);
    header.writeUInt32LE(image.length, at + 8);
    header.writeUInt32LE(offset, at + 12);
    offset += image.length;
  });
  return Buffer.concat([header, ...images]);
}

/** The icons at their real sizes on a light and a dark background. */
function buildSheet(master: Image): Buffer {
  const sheet: Image = { width: 760, height: 240, data: new Uint8Array(760 * 240 * 4) };
  for (let i = 0; i < sheet.data.length; i += 4) {
    const dark = i >= 760 * 120 * 4;
    sheet.data.set(dark ? [17, 19, 27, 255] : [245, 247, 251, 255], i);
  }
  let x = 24;
  for (const size of SHEET_SIZES) {
    const icon = resize(master, size, size);
    composite(sheet, icon, x, 60 - size / 2);
    composite(sheet, icon, x, 180 - size / 2);
    x += size + 28;
  }
  return encode(sheet, true);
}

function main(): void {
  const { values } = parseArgs({
    options: {
      source: { type: 'string', default: join(tmpdir(), 'opencode', 'brand-1024.png') },
      'out-dir': { type: 'string', default: resolve(import.meta.dirname, '..', 'branding') },
      'dry-run': { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
  });
  if (values.help) return console.log(HELP);

  const names = [...PNG_SIZES.map((size) => `brand-${size}.png`), 'hala.ico', 'contact-sheet.png'];
  if (values['dry-run']) {
    console.log(`Would write ${names.length} files:\n  ${names.join('\n  ')}\nDry run: nothing was written.`);
    return;
  }

  const master = decode(readFileSync(values.source));
  if (master.width !== 1024 || master.height !== 1024) {
    throw new Error(`The master image must be 1024x1024, not ${master.width}x${master.height}`);
  }
  mkdirSync(values['out-dir'], { recursive: true });
  const write = (name: string, data: Buffer) => writeFileSync(join(values['out-dir'], name), data);
  for (const size of PNG_SIZES) write(`brand-${size}.png`, encode(resize(master, size, size)));
  write('hala.ico', buildIco(master));
  write('contact-sheet.png', buildSheet(master));
  console.log(`Wrote ${names.length} files.`);
}

try {
  main();
} catch (error) {
  console.error(`make_assets: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
}
