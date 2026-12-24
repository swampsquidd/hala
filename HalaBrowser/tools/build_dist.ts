// Builds the Hala Browser 1.0 folder and portable zip from the official Servo Windows build.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { basename, join, relative, resolve } from 'node:path';
import { parseArgs } from 'node:util';
import { crc32, deflateRawSync } from 'node:zlib';

import { patchEngine, readProgramInfo } from './patch_engine.ts';

const ROOT = resolve(import.meta.dirname, '..');
const REPO = resolve(ROOT, '..');
const APP = 'HalaBrowser';
const VERSION = '1.0.0';
const ENGINE_VERSION = '0.9.0';
const DOCS = ['README.txt', 'THIRD-PARTY-NOTICES.txt', 'LICENSE-MPL-2.0.txt', 'LICENSE-LGPL-2.1.txt'];
const REQUIRED = [
  'servoshell.exe',
  'resources/servo_64.png',
  'resources/resource_protocol/newtab.html',
  'resources/resource_protocol/newtab.css',
];
const DEFAULT_BUNDLE = join(tmpdir(), 'opencode', 'servo-nightly', 'extracted', 'servo');

const HELP = `Usage: node HalaBrowser/tools/build_dist.ts [options]

Builds the ${APP} ${VERSION} folder and portable zip. Needs Rust for the launcher.

  --bundle <dir>   Extracted official Servo Windows build
                   (default: opencode/servo-nightly/extracted/servo in the temp folder)
  --out-dir <dir>  Output folder (default: HalaBrowser/dist)
  --force          Replaces an earlier build in the output folder
  --no-zip         Skips the zip
  --dry-run        Checks the Servo build and lists the steps. Writes nothing.
  --help           Shows this text.`;

const sha256 = (path: string) => createHash('sha256').update(readFileSync(path)).digest('hex');
const step = (text: string) => console.log(`\n==> ${text}`);

function listFiles(folder: string): string[] {
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => join(entry.parentPath, entry.name))
    .sort();
}

/** Builds HalaBrowser.exe without this computer's folder names in it, the same way as `hala package`. */
function buildLauncher(target: string): void {
  const folder = join(REPO, 'target', 'package');
  const flags = [`--remap-path-prefix=${homedir()}=~`, `--remap-path-prefix=${REPO}=hala`];
  const build = spawnSync('cargo', ['build', '--release', '--locked', '-p', 'hala-browser', '--target-dir', folder], {
    cwd: REPO,
    env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags.join('\x1f') },
    stdio: 'inherit',
  });
  if (build.error) throw new Error(`Could not start cargo (${build.error.message}). Install Rust from https://rustup.rs`);
  if (build.status !== 0) throw new Error('cargo build failed');
  const program = readFileSync(join(folder, 'release', `${APP}.exe`));
  if (program.toString('latin1').toLowerCase().includes(homedir().toLowerCase())) {
    throw new Error(`${APP}.exe contains your user folder path`);
  }
  writeFileSync(target, program);
}

function writeZip(files: { path: string; name: string }[], output: string): void {
  const parts: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const { path, name } of files) {
    const data = readFileSync(path);
    const packed = deflateRawSync(data, { level: 9 });
    const time = statSync(path).mtime;
    const fields = Buffer.alloc(26);
    fields.writeUInt16LE(20, 0);
    fields.writeUInt16LE(0x0800, 2); // UTF-8 names
    fields.writeUInt16LE(8, 4);
    fields.writeUInt16LE((time.getHours() << 11) | (time.getMinutes() << 5) | (time.getSeconds() >> 1), 6);
    fields.writeUInt16LE(((time.getFullYear() - 1980) << 9) | ((time.getMonth() + 1) << 5) | time.getDate(), 8);
    fields.writeUInt32LE(crc32(data), 10);
    fields.writeUInt32LE(packed.length, 14);
    fields.writeUInt32LE(data.length, 18);
    fields.writeUInt16LE(Buffer.byteLength(name), 22);
    const local = Buffer.concat([Buffer.from('PK\x03\x04', 'latin1'), fields, Buffer.from(name)]);
    const tail = Buffer.alloc(14);
    tail.writeUInt32LE(offset, 10);
    directory.push(Buffer.from('PK\x01\x02\x14\x00', 'latin1'), fields, tail, Buffer.from(name));
    parts.push(local, packed);
    offset += local.length + packed.length;
  }
  const central = Buffer.concat(directory);
  if (offset + central.length > 0xffff_ffff || files.length > 0xffff) throw new Error('Too much data for a plain zip');
  const end = Buffer.alloc(22);
  end.write('PK\x05\x06', 'latin1');
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(central.length, 12);
  end.writeUInt32LE(offset, 16);
  writeFileSync(output, Buffer.concat([...parts, central, end]));
}

function main(): void {
  const { values } = parseArgs({
    options: {
      bundle: { type: 'string', default: DEFAULT_BUNDLE },
      'out-dir': { type: 'string', default: join(ROOT, 'dist') },
      force: { type: 'boolean', default: false },
      'no-zip': { type: 'boolean', default: false },
      'dry-run': { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
  });
  if (values.help) return console.log(HELP);

  const bundle = resolve(values.bundle);
  const dist = resolve(values['out-dir']);
  const out = join(dist, APP);
  const zip = join(dist, `${APP}-${VERSION}-win64.zip`);
  const withZip = !values['no-zip'];
  const missing = REQUIRED.filter((file) => !existsSync(join(bundle, file)));
  if (missing.length) throw new Error(`The Servo build is incomplete or missing. Not found: ${missing.join(', ')}`);
  const exists = existsSync(out) || (withZip && existsSync(zip));

  if (values['dry-run']) {
    const files = listFiles(bundle);
    console.log(`Servo build: ${files.length} files, complete`);
    console.log(`Would write: ${APP}/ (engine, launcher, documents), build-info.json${withZip ? `, ${basename(zip)}` : ''}`);
    if (exists) console.log('NOTICE: an earlier build exists in the output folder. A real run needs --force.');
    return console.log('Dry run: nothing was written.');
  }
  if (exists && !values.force) throw new Error('An earlier build exists in the output folder. Use --force to replace it.');

  rmSync(out, { recursive: true, force: true });
  const engine = join(out, 'engine');
  const exe = join(engine, 'HalaEngine.exe');

  step('1/7 Copying the official Servo runtime into engine/');
  mkdirSync(out, { recursive: true });
  cpSync(bundle, engine, { recursive: true });
  rmSync(join(engine, 'servoshell.exe'));

  step('2/7 Patching engine icon, window icon and version resource');
  const patched = patchEngine(readFileSync(join(bundle, 'servoshell.exe')), readFileSync(join(bundle, REQUIRED[1]!)));
  writeFileSync(exe, patched.program);
  console.log(`    embedded window icon replaced at 0x${patched.iconOffset.toString(16)}`);
  console.log(`    application icons installed: ${patched.info.iconImages} sizes; version info verified`);

  step('3/7 Installing Hala branding resources and the New Tab page');
  const resources = join(engine, 'resources');
  const pages = join(resources, 'resource_protocol');
  for (const [from, to] of [
    ['hala.ico', 'servo.ico'],
    ['brand-64.png', 'servo_64.png'],
    ['brand-1024.png', 'servo_1024.png'],
    ['brand-mark.svg', 'servo.svg'],
  ] as const) {
    cpSync(join(ROOT, 'branding', from), join(resources, to));
  }
  // The Hala New Tab page does not use Servo's artwork.
  for (const name of ['servo-color-negative-no-container.svg', 'servo-color-positive-no-container.svg']) {
    rmSync(join(pages, name), { force: true });
  }
  const newtab = listFiles(join(ROOT, 'src', 'newtab'));
  for (const file of newtab) {
    cpSync(file, join(pages, basename(file)));
    console.log(`    newtab resource: ${basename(file)} ${statSync(file).size} bytes`);
  }

  step(`4/7 Building the launcher (${APP}.exe)`);
  const launcher = join(out, `${APP}.exe`);
  buildLauncher(launcher);
  console.log(`    ${APP}.exe: ${statSync(launcher).size} bytes`);

  step('5/7 Copying documentation');
  for (const doc of DOCS) {
    // A byte order mark and CRLF make Notepad show every character correctly.
    const text = readFileSync(join(ROOT, 'src', doc), 'utf8').replace(/^\ufeff/, '').replace(/\r?\n/g, '\r\n');
    writeFileSync(join(out, doc), `\ufeff${text}`);
    console.log(`    ${doc}`);
  }

  step('6/7 Verifying engine and launcher metadata');
  const check = spawnSync(exe, ['--version'], { cwd: engine, encoding: 'utf8', timeout: 60_000 });
  const versionLine = `${check.stdout ?? ''}${check.stderr ?? ''}`.trim().split(/\r?\n/)[0] ?? '';
  console.log(`    HalaEngine.exe --version -> '${versionLine}' exit ${check.status}`);
  if (check.status !== 0 || !versionLine.includes(`Servo ${ENGINE_VERSION}`)) throw new Error('The engine check failed');
  const info = readProgramInfo(readFileSync(launcher));
  for (const key of ['ProductName', 'FileDescription']) {
    if (info.strings[key] !== 'Hala Browser') throw new Error(`The launcher has no correct ${key}`);
  }
  if (!info.iconGroups.length) throw new Error('The launcher has no icon');
  const files = listFiles(out);
  const bytes = files.reduce((sum, file) => sum + statSync(file).size, 0);
  console.log(`    distribution: ${files.length} files, ${(bytes / 1048576).toFixed(1)} MiB`);

  step(`7/7 Writing build manifest${withZip ? ' and portable zip' : ''}`);
  if (withZip) {
    writeZip(files.map((path) => ({ path, name: `${APP}/${relative(out, path).replaceAll('\\', '/')}` })), zip);
    console.log(`    ${basename(zip)}: ${(statSync(zip).size / 1048576).toFixed(1)} MiB`);
  }
  const manifest = {
    app: 'Hala Browser',
    app_version: VERSION,
    engine: `Servo ${ENGINE_VERSION}`,
    engine_version_line: versionLine,
    built_utc: new Date().toISOString().replace(/\.\d+Z$/, 'Z'),
    // Names only: full paths would publish the user name.
    engine_source_bundle: basename(bundle),
    launcher_exe: `${APP}/${APP}.exe`,
    launcher_sha256: sha256(launcher),
    engine_exe_sha256: sha256(exe),
    distribution_files: files.length,
    distribution_bytes: bytes,
    zip: withZip ? { path: basename(zip), sha256: sha256(zip), bytes: statSync(zip).size } : null,
    newtab_resources: newtab.map((file) => basename(file)),
    engine_version_strings: patched.info.strings,
  };
  writeFileSync(join(dist, 'build-info.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  console.log('\nBuild complete.');
}

try {
  main();
} catch (error) {
  console.error(`build_dist: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
}
