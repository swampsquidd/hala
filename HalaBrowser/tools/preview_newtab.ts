// Renders the 1.0 New Tab page in headless Chrome, light and dark, for quick design checks.
// Chrome is only a fast renderer here. The real check happens in the Servo-based browser.

import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';

const HELP = `Usage: node HalaBrowser/tools/preview_newtab.ts [output folder] [options]

Saves newtab-light.png and newtab-dark.png. The default folder is opencode/newtab-preview in the temp folder.

  --chrome <exe>  Chrome to use (default: the standard install location)
  --dry-run       Shows what would be rendered. Starts and writes nothing.
  --help          Shows this text.`;

const SOURCE = resolve(import.meta.dirname, '..', 'src', 'newtab');
const DARK_QUERY = '@media (prefers-color-scheme: dark)';
// The page follows the Windows theme, so force each look by changing the media query.
const THEMES = { light: '@media (min-width: 99999px)', dark: '@media all' } as const;

function main(): void {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      chrome: {
        type: 'string',
        default: join(process.env['ProgramFiles'] ?? 'C:\\Program Files', 'Google\\Chrome\\Application\\chrome.exe'),
      },
      'dry-run': { type: 'boolean', default: false },
      help: { type: 'boolean', short: 'h', default: false },
    },
  });
  if (values.help) return console.log(HELP);
  if (positionals.length > 1) throw new Error('Only one output folder is allowed.');
  const out = resolve(positionals[0] ?? join(tmpdir(), 'opencode', 'newtab-preview'));
  const html = readFileSync(join(SOURCE, 'newtab.html'), 'utf8');
  const css = readFileSync(join(SOURCE, 'newtab.css'), 'utf8');
  const chromeFound = existsSync(values.chrome);

  if (values['dry-run']) {
    for (const theme of Object.keys(THEMES)) console.log(`Would render newtab-${theme}.png at 1280x790`);
    console.log(`Chrome: ${chromeFound ? 'found' : 'NOT FOUND (pass --chrome)'}`);
    return console.log('Dry run: nothing was started or written.');
  }
  if (!chromeFound) throw new Error('Chrome was not found. Pass --chrome <exe>.');

  mkdirSync(out, { recursive: true });
  const base = `${pathToFileURL(SOURCE).href}/`;
  let failed = false;
  for (const [theme, query] of Object.entries(THEMES)) {
    const page = join(out, `preview-${theme}.html`);
    const shot = join(out, `newtab-${theme}.png`);
    writeFileSync(join(out, `preview-${theme}.css`), css.replaceAll(DARK_QUERY, query));
    writeFileSync(
      page,
      html.replace('href="resource:///newtab.css"', `href="preview-${theme}.css"`).replaceAll('resource:///', base),
    );
    const run = spawnSync(
      values.chrome,
      [
        '--headless=new',
        '--disable-gpu',
        '--hide-scrollbars',
        '--no-first-run',
        '--no-default-browser-check',
        `--user-data-dir=${join(out, 'chrome-profile')}`,
        '--force-device-scale-factor=1',
        '--window-size=1280,790',
        `--screenshot=${shot}`,
        pathToFileURL(page).href,
      ],
      { timeout: 60_000, stdio: 'ignore' },
    );
    const ok = run.status === 0 && existsSync(shot);
    failed ||= !ok;
    console.log(`${theme}: exit ${run.status}, ${ok ? `saved newtab-${theme}.png` : 'FAILED'}`);
  }
  if (failed) throw new Error('At least one preview failed.');
}

try {
  main();
} catch (error) {
  console.error(`preview_newtab: ${error instanceof Error ? error.message : String(error)}`);
  process.exitCode = 1;
}
