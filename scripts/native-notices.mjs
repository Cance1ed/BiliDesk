import { execFileSync } from 'node:child_process';
import { readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

// Only use the locked Windows dependency graph. Never include local source paths.
const args = [
  'metadata',
  '--manifest-path',
  'native/Cargo.toml',
  '--locked',
  '--offline',
  '--filter-platform',
  'x86_64-pc-windows-msvc',
  '--format-version',
  '1',
];
const { packages } = JSON.parse(execFileSync('cargo', args, { maxBuffer: 16 * 1024 * 1024 }));
const notices = [
  `BiliDesk for Windows · Third-party software

BiliDesk is distributed under Apache-2.0. Separate bundled executables
remain under their upstream licenses. The binaries are unmodified.

mpv af4a2cd749 · GPL-2.0-or-later (see upstream Copyright below)
https://github.com/mpv-player/mpv/tree/af4a2cd74959d5f734f3d772dae7362c661cf740
FFmpeg efe92f047 · LGPL-3.0-or-later
https://github.com/FFmpeg/FFmpeg/tree/efe92f047577106c636ad4eb62b2814ac41f32f2
Build scripts, configuration and binary distribution
https://github.com/zhongfly/mpv-winbuild/tree/1379aa1e4041613cf63c2b98a0bb4faddce84128
https://github.com/zhongfly/mpv-winbuild/releases/tag/2026-12-25-af4a2cd749
`,
];
const license = (name) => readFile(join('native/licenses', name), 'utf8');
for (const name of ['mpv-Copyright', 'mpv-LICENSE.GPL', 'COPYING.GPLv3', 'COPYING.LGPLv3']) {
  notices.push(await license(name));
}
const texts = new Map();
for (const pkg of packages.filter((p) => p.source)) {
  const dir = dirname(pkg.manifest_path);
  const files = (await readdir(dir, { withFileTypes: true }))
    .filter((f) => f.isFile() && /^(licen[sc]e|copying|notice|copyright)/i.test(f.name))
    .map((f) => f.name)
    .sort();
  const entries = await Promise.all(files.map((name) => readFile(join(dir, name), 'utf8')));
  if (!entries.length && pkg.name.startsWith('include_dir')) entries.push(await license('include_dir-MIT'));
  if (!entries.length && pkg.name.startsWith('webview2-com')) entries.push(await license('webview2-com-MIT'));
  if (!entries.length) throw new Error('Missing notice for ' + pkg.name);
  for (const entry of entries) {
    const text = entry.replaceAll('\r\n', '\n').trim();
    if (!texts.has(text)) texts.set(text, []);
    texts
      .get(text)
      .push(
        `${pkg.name} ${pkg.version} (${pkg.license}) https://crates.io/crates/${pkg.name}/${pkg.version}`,
      );
  }
}
for (const [text, names] of texts) notices.push(names.join('\n') + '\n\n' + text);
notices.push(await readFile('THIRD_PARTY_NOTICES.txt', 'utf8'));
await writeFile(
  'release/BiliDesk-win-x64/THIRD_PARTY_NOTICES.txt',
  notices.join('\n\n' + '='.repeat(72) + '\n\n'),
);
