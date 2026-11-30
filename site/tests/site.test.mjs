// Builds the site against a fixed set of releases and checks what a visitor
// gets: the newest stable installer behind the download button, grouped
// multi-platform downloads, and every published version (including older
// macOS-only releases) on the download page.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { before, test } from 'node:test';
import { runInNewContext } from 'node:vm';

const site = new URL('..', import.meta.url).pathname;
let out;

before(() => {
  out = mkdtempSync(join(tmpdir(), 'parallax-site-'));
  execFileSync('pnpm', ['exec', 'astro', 'build', '--outDir', out], {
    cwd: site,
    env: {
      ...process.env,
      PARALLAX_RELEASES_FIXTURE: join(site, 'tests/fixtures/releases.json'),
      PARALLAX_REQUIRE_RELEASES: '1',
    },
    stdio: 'pipe',
  });
});

const page = (path) => readFileSync(join(out, path), 'utf8');
const downloads = (html) =>
  [
    ...html.matchAll(
      /<a[^>]*data-download[^>]*href="([^"]+)"|<a[^>]*href="([^"]+)"[^>]*data-download/g,
    ),
  ].map((m) => m[1] ?? m[2]);

test('the download button offers the newest stable release without guessing a platform', () => {
  const home = page('index.html');
  assert.deepEqual(downloads(home), ['/download/#downloads']);
  assert.match(home, /Parallax_0\.2\.0_universal\.dmg/);
  assert.match(home, /Version 0\.2\.0 · 48\.2 MB/);
  assert.match(home, /Also for Windows and Linux/);
  assert.match(home, /Parallax_0\.2\.0_x64-setup\.exe/);
  assert.match(home, /Parallax_0\.2\.0_amd64\.AppImage/);
  assert.deepEqual(downloads(page('download/index.html')), ['/download/#downloads']);
});

test('the download button matches the platform and falls back to the download list', async () => {
  const script = [...page('index.html').matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g)]
    .map((match) => match[1])
    .find((code) => code.includes('getHighEntropyValues'));
  assert.ok(script, 'the built page includes the download chooser');
  const picker = '/download/#downloads';
  const macOnly = { mac: { url: 'Parallax.dmg' } };
  const win = { ...macOnly, windowsArm64: { url: 'Parallax_arm64.exe' } };
  const linux = { ...macOnly, linuxX64: { url: 'Parallax_amd64.AppImage' } };
  for (const [navigator, assets, expected] of [
    [{ userAgent: 'Macintosh; Intel Mac OS X' }, macOnly, macOnly.mac.url],
    [{ userAgent: 'Windows NT 10.0; Win64; x64' }, macOnly, picker],
    [{ userAgent: 'Linux aarch64' }, linux, picker],
    [{ userAgent: 'Linux x86_64' }, linux, linux.linuxX64.url],
    [
      {
        userAgent: 'Windows NT 10.0; Win64; x64',
        userAgentData: {
          getHighEntropyValues: async () => ({ architecture: 'arm', bitness: '64' }),
        },
      },
      win,
      win.windowsArm64.url,
    ],
  ]) {
    let href = picker;
    const link = {
      setAttribute: (_, url) => {
        href = url;
      },
    };
    const root = {
      getAttribute: (name) => (name === 'data-downloads' ? JSON.stringify(assets) : picker),
      querySelector: (selector) => (selector === '[data-download]' ? link : null),
    };
    runInNewContext(script, { navigator, document: { querySelectorAll: () => [root] } });
    await new Promise(setImmediate);
    assert.equal(href, expected);
  }
});

test('the download page lists current desktop and CLI files across all platforms', () => {
  const html = page('download/index.html');
  const expectedAssets = [
    'https://example.test/Parallax_0.2.0_universal.dmg',
    'https://example.test/Parallax_0.2.0_x64-setup.exe',
    'https://example.test/Parallax_0.2.0_arm64-setup.exe',
    'https://example.test/Parallax_0.2.0_amd64.AppImage',
    'https://example.test/Parallax_0.2.0_amd64.deb',
    'https://example.test/Parallax_0.2.0_aarch64.AppImage',
    'https://example.test/Parallax_0.2.0_arm64.deb',
    'https://example.test/cli-0.2.0-mac-arm.tar.gz',
    'https://example.test/cli-0.2.0-mac-x64.tar.gz',
    'https://example.test/cli-0.2.0-linux-x64.tar.gz',
    'https://example.test/cli-0.2.0-linux-arm.tar.gz',
    'https://example.test/cli-0.2.0-win-x64.zip',
    'https://example.test/cli-0.2.0-win-arm.zip',
  ];
  for (const url of expectedAssets) {
    assert.ok(html.includes(url), `expected download link for ${url}`);
  }
  assert.ok(!html.includes('.sig'), 'signature files are not listed as downloads');
  assert.ok(!html.includes('.sha256'), 'checksum files are not listed as downloads');
  assert.ok(!html.includes('latest.json'), 'update manifest is not listed as a download');
});

test('the download page lists every published version, newest first, including legacy Mac-only releases', () => {
  const html = page('download/index.html');
  const order = ['v0.3.0-beta.1', 'v0.2.0', 'v0.1.1', 'v0.1.0'].map((tag) =>
    html.indexOf(`id="${tag}"`),
  );
  assert.ok(
    order.every((i) => i > 0),
    'every release has an entry',
  );
  assert.deepEqual(
    [...order].sort((a, b) => a - b),
    order,
  );
  assert.ok(!html.includes('id="v0.3.0"'), 'drafts stay hidden');
  assert.match(html, /cli-arm\.tar\.gz/);
  assert.match(html, /<strong>Check for Updates…<\/strong>/);

  const legacySlice = html.slice(html.indexOf('id="v0.1.1"'), html.indexOf('id="v0.1.0"'));
  assert.ok(legacySlice.includes('Parallax_0.1.1_universal.dmg'));
  assert.ok(legacySlice.includes('cli-arm.tar.gz'));
  assert.ok(!legacySlice.includes('Windows'));
  assert.ok(!legacySlice.includes('Linux'));
});

test('the homepage covers macOS, Windows, and Linux and includes cargo binstall', () => {
  const html = page('index.html');
  assert.match(html, /macOS, Windows, and Linux/);
  assert.match(html, /Read on your computer/);
  assert.match(html, /Small covers can be upscaled on macOS\./);
  assert.match(
    html,
    /cargo binstall --git https:\/\/github\.com\/JacksonFergusonDev\/parallax parallax-cli/,
  );
});

test('the favicon is the app icon', () => {
  assert.equal(
    readFileSync(join(site, 'public/favicon.svg'), 'utf8'),
    readFileSync(join(site, '../app/public/parallax.svg'), 'utf8'),
  );
});

test('the app snapshot is static and complete', () => {
  const html = page('app-snapshot/index.html');
  assert.ok(!/<script/i.test(html), 'no scripts run in the hero');
  const files = [...html.matchAll(/(?:src="|url\(["']?)((?:covers|fonts)\/[^"')]+)/g)].map(
    (m) => m[1],
  );
  assert.ok(
    files.some((f) => f.startsWith('covers/')),
    'covers are files',
  );
  assert.ok(
    files.some((f) => f.startsWith('fonts/')),
    'fonts are files',
  );
  for (const file of files) {
    assert.ok(existsSync(join(out, 'app-snapshot', file)), `${file} is published`);
  }
  assert.match(page('index.html'), /data-src="\/app-snapshot\/index\.html"/);
});

test('the download page explains first open for macOS, Windows, and Linux', () => {
  const html = page('download/index.html');
  assert.match(html, /id="first-open"/);
  assert.match(html, /Privacy &amp; Security/);
  assert.match(html, /Choose <strong[^>]*>Done<\/strong>/);
  assert.match(html, /SmartScreen/);
  assert.match(html, /Run anyway/);
  assert.match(html, /chmod \+x/);
  assert.match(html, /udev rule/);
  assert.ok(html.indexOf('id="first-open"') < html.indexOf('id="versions"'));
});
