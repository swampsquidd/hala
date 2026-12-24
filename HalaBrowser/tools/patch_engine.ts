// Puts Hala Browser branding on the official Servo program.
// Only resources (icons, version information) and one embedded 64x64 window icon change. No engine code is modified.

import { readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { Data, NtExecutable, NtExecutableResource, Resource } from 'resedit';

import { chunk, decode, encodeIndexed, resize } from './png.ts';

const HELP = `Usage: node HalaBrowser/tools/patch_engine.ts --engine <exe> --original-icon <png> --out <exe> [--dry-run]

Writes a branded copy of Servo's servoshell.exe. build_dist.ts does this as part of a full build.

  --engine <exe>         Program to patch. It is only read.
  --original-icon <png>  The servo_64.png that came with it (resources/servo_64.png)
  --out <exe>            Where to write the patched copy
  --dry-run              Patches in memory and checks the result. Writes nothing.
  --help                 Shows this text.`;

const LANGUAGE = 0x0409;
const CODEPAGE = 1200;
const RT_ICON = 3;
const RT_GROUP_ICON = 14;
const BRANDING = resolve(import.meta.dirname, '..', 'branding');

export const ENGINE_VERSION_STRINGS: Readonly<Record<string, string>> = {
  CompanyName: 'Hala Browser',
  FileDescription: 'Hala Browser',
  FileVersion: '0.9.0.0',
  InternalName: 'HalaEngine',
  LegalCopyright: '\u00a9 The Servo Project Developers. Servo is licensed under MPL-2.0.',
  OriginalFilename: 'HalaEngine.exe',
  ProductName: 'Hala Browser',
  ProductVersion: '1.0.0 (Servo 0.9.0)',
  Comments: 'Powered by the Servo browser engine (servo.org). Unofficial build.',
};

/**
 * A 64x64 PNG of exactly `length` bytes. The engine embeds its window icon at compile time,
 * so the replacement must have the same size. A text chunk fills the gap.
 */
export function makeWindowIcon(master: Uint8Array, length: number): Buffer {
  const icon = resize(decode(master), 64, 64);
  // An empty filler chunk with the keyword "Comment" needs 20 bytes.
  const png = [16, 12, 8, 4].map((colors) => encodeIndexed(icon, colors))
    .find((candidate) => candidate.length === length || candidate.length + 20 <= length);
  if (!png) throw new Error(`The window icon does not fit into ${length} bytes`);
  const gap = length - png.length;
  const filler = gap ? [chunk('tEXt', Buffer.from('Comment\0'.padEnd(gap - 12), 'latin1'))] : [];
  const padded = Buffer.concat([png.subarray(0, -12), ...filler, png.subarray(-12)]);
  const check = decode(padded);
  if (padded.length !== length || check.width !== 64 || check.height !== 64) {
    throw new Error('The padded window icon is not valid');
  }
  return padded;
}

/** Replaces the embedded icon and returns its position. */
export function patchEmbeddedIcon(program: Buffer, original: Uint8Array, replacement: Uint8Array): number {
  if (original.length !== replacement.length) throw new Error('The replacement icon must have the same length');
  const at = program.indexOf(original);
  if (at < 0) throw new Error('The original window icon was not found in the program');
  if (program.indexOf(original, at + 1) >= 0) throw new Error('The original window icon occurs more than once');
  program.set(replacement, at);
  return at;
}

/** Replaces the icon group and the version information. Returns the new file. */
export function patchResources(program: Uint8Array, ico: Uint8Array, strings: Readonly<Record<string, string>>): Buffer {
  const exe = NtExecutable.from(program);
  const resources = NtExecutableResource.from(exe);
  const icons = Data.IconFile.from(ico).icons.map((icon) => icon.data);
  for (const type of [RT_GROUP_ICON, RT_ICON]) {
    resources.entries = resources.entries.filter((entry) => entry.type !== type);
  }
  Resource.IconGroupEntry.replaceIconsForResource(resources.entries, 1, LANGUAGE, icons);
  for (const old of Resource.VersionInfo.fromEntries(resources.entries)) {
    resources.removeResourceEntry(16, 1, old.lang);
  }
  const version = Resource.VersionInfo.create(
    LANGUAGE,
    {
      fileVersionMS: 0x0000_0009,
      productVersionMS: 0x0001_0000,
      fileFlagsMask: 0x3f,
      fileOS: 0x40004,
      fileType: 1,
    },
    [{ lang: LANGUAGE, codepage: CODEPAGE, values: { ...strings } }],
  );
  version.replaceAvailableLanguages([{ lang: LANGUAGE, codepage: CODEPAGE }]);
  version.outputToResourceEntries(resources.entries);
  resources.outputResource(exe);
  return Buffer.from(exe.generate());
}

export interface ProgramInfo {
  strings: Record<string, string>;
  iconImages: number;
  iconGroups: (string | number)[];
}

export function readProgramInfo(program: Uint8Array): ProgramInfo {
  const { entries } = NtExecutableResource.from(NtExecutable.from(program));
  const version = Resource.VersionInfo.fromEntries(entries)[0];
  const language = version?.getAllLanguagesForStringValues()[0];
  return {
    strings: version && language ? { ...version.getStringValues(language) } : {},
    iconImages: entries.filter((entry) => entry.type === RT_ICON).length,
    iconGroups: entries.filter((entry) => entry.type === RT_GROUP_ICON).map((entry) => entry.id),
  };
}

export interface PatchResult {
  program: Buffer;
  iconOffset: number;
  info: ProgramInfo;
}

/** Applies all branding and checks that it can be read back. */
export function patchEngine(program: Uint8Array, originalIcon: Uint8Array): PatchResult {
  const copy = Buffer.from(program);
  const icon = makeWindowIcon(readFileSync(resolve(BRANDING, 'brand-1024.png')), originalIcon.length);
  const iconOffset = patchEmbeddedIcon(copy, originalIcon, icon);
  const patched = patchResources(copy, readFileSync(resolve(BRANDING, 'hala.ico')), ENGINE_VERSION_STRINGS);
  const info = readProgramInfo(patched);
  const wrong = Object.entries(ENGINE_VERSION_STRINGS).filter(([key, value]) => info.strings[key] !== value);
  if (wrong.length || Object.keys(info.strings).length !== Object.keys(ENGINE_VERSION_STRINGS).length) {
    throw new Error(`The version information could not be read back: ${JSON.stringify(info.strings)}`);
  }
  return { program: patched, iconOffset, info };
}

function main(): void {
  const { values } = parseArgs({
    options: {
      engine: { type: 'string' },
      'original-icon': { type: 'string' },
      out: { type: 'string' },
      'dry-run': { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
  });
  if (values.help) return console.log(HELP);
  const { engine, 'original-icon': icon, out, 'dry-run': dryRun } = values;
  if (!engine || !icon || (!out && !dryRun)) throw new Error('--engine, --original-icon and --out are required. See --help.');
  if (out && resolve(out).toLowerCase() === resolve(engine).toLowerCase()) throw new Error('--out must not be the source file');

  const result = patchEngine(readFileSync(engine), readFileSync(icon));
  console.log(`Window icon replaced at 0x${result.iconOffset.toString(16)}`);
  console.log(`Icon images: ${result.info.iconImages}; version information verified`);
  if (dryRun || !out) return console.log('Dry run: nothing was written.');
  writeFileSync(out, result.program);
  console.log(`Wrote ${result.program.length} bytes.`);
}

if (import.meta.main ?? process.argv[1] === import.meta.filename) {
  try {
    main();
  } catch (error) {
    console.error(`patch_engine: ${error instanceof Error ? error.message : String(error)}`);
    process.exitCode = 1;
  }
}
