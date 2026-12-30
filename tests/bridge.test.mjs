// Runs the page script in an ordinary browser, on a stand-in for Spotify's page.
//
//   node --test tests/bridge.test.mjs        (BROWSER=... picks another browser than Edge)
import { test, before, after } from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { attach, until } from './cdp.mjs';

const BROWSER = process.env.BROWSER ?? 'C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe';
const HOME = 'https://open.spotify.com/';
const SEP = '\x1f';
const read = name => fs.readFileSync(new URL(name, import.meta.url), 'utf8');
let browser;
let folder;
let port;

// What the engine normally provides to pages: a line to the app.
const fakeApp = () => {
  const listeners = [];
  window.said = [];
  window.chrome ??= {};
  window.chrome.webview = {
    postMessage: text => window.said.push(text),
    addEventListener: (_, listener) => listeners.push(listener),
  };
  window.wish = text => listeners.forEach(listener => listener({ data: text }));
};

async function open(url = HOME) {
  const { webSocketDebuggerUrl } = await (await fetch(`http://127.0.0.1:${port}/json/new?about:blank`, { method: 'PUT' })).json();
  const page = await attach(webSocketDebuggerUrl);
  await page.serve('', read('stand-in.html'));
  await page.call('Page.enable');
  for (const source of [`(${fakeApp})()`, read('../src/bridge.js')]) await page.call('Page.addScriptToEvaluateOnNewDocument', { source });
  await page.call('Page.navigate', { url });
  await until('the stand-in page', () => page.run('window.ready && window.ready.then(() => true)'));

  const said = () => page.run('window.said');
  const last = async kind => (await said()).filter(text => text.startsWith(kind)).at(-1)?.split(SEP) ?? [];
  const hear = (kind, check) => until(`${kind}: ${check}`, async () => check(await last(kind)));
  const wish = (...parts) => page.run(`window.wish(${JSON.stringify(parts.join(SEP))})`);
  return { page, said, last, hear, wish };
}

before(async () => {
  folder = fs.mkdtempSync(path.join(os.tmpdir(), 'fjaer-test-'));
  const flags = ['--headless', '--remote-debugging-port=0', `--user-data-dir=${folder}`, '--autoplay-policy=no-user-gesture-required', '--disable-features=HttpsUpgrades,HttpsFirstBalancedModeAutoEnable', '--no-first-run'];
  if (process.getuid?.() === 0) flags.push('--no-sandbox'); // Chromium insists, for root on Linux
  browser = spawn(BROWSER, flags, { stdio: 'ignore' });
  browser.once('exit', () => { browser.gone = true; });
  port = await until('the browser', () => fs.readFileSync(path.join(folder, 'DevToolsActivePort'), 'utf8').split('\n')[0], 30);
});
after(async () => {
  const version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json();
  await (await attach(version.webSocketDebuggerUrl)).call('Browser.close').catch(() => {});
  await until('the browser to quit', () => browser.gone);
  await until('the browser to let go of its files', () => { fs.rmSync(folder, { recursive: true, force: true }); return true; });
});

test('reports the song and which buttons work', async () => {
  const { hear, last } = await open();
  await hear('track', m => m[4] === 'Slow Tide');
  assert.deepEqual(await last('track'), ['track', '0', '0', '1', 'Slow Tide', 'The Paper Boats']);
});

test('play, pause, next and previous press the page\'s own buttons', async () => {
  const { page, hear, wish } = await open();
  await wish('toggle');
  await hear('track', m => m[1] === '1');
  await wish('next');
  await hear('track', m => m[4]?.startsWith('Lanterns') && m[2] === '1');
  await wish('toggle');
  await hear('track', m => m[1] === '0');
  await wish('previous');
  await hear('track', m => m[4] === 'Slow Tide');
  await wish('previous'); // not offered on the first song, so nothing may happen
  await wish('nonsense');
  assert.deepEqual(await page.run('window.pressed'), ['play', 'next', 'pause', 'previous']);
});

test('notices when the page itself pauses, and ignores muted previews', async () => {
  const { page, hear, last } = await open();
  await page.run('standIn.audio.play()');
  await hear('track', m => m[1] === '1');
  // Pointing at a cover plays a silent preview next to the song.
  await page.run('standIn.preview.play().then(() => standIn.preview.pause())');
  await new Promise(go => setTimeout(go, 1000));
  assert.equal((await last('track'))[1], '1');
  await page.run('standIn.audio.pause()', { click: true });
  assert.equal((await last('track'))[1], '0', 'a pause by hand shows at once');
});

test('a preview that is silent because its volume is 0 is not the song either', async () => {
  const { page, hear, last } = await open();
  await page.run('standIn.audio.play()');
  await hear('track', m => m[1] === '1');
  await page.run('standIn.quiet.play().then(() => standIn.quiet.pause())');
  await new Promise(go => setTimeout(go, 1000));
  assert.equal(await page.run('standIn.audio.paused'), false);
  assert.equal((await last('track'))[1], '1');
});

test('follows the music to another element, also while the page is muted', async () => {
  const { page, hear, last } = await open();
  await page.run('standIn.audio.volume = 0, standIn.audio.play()');
  await hear('track', m => m[1] === '1');
  await page.run('standIn.audio.pause(), standIn.quiet.play()'); // from a song to a music video, for example
  await new Promise(go => setTimeout(go, 700));
  assert.equal((await last('track'))[1], '1', 'it is the other element now');
  await page.run('standIn.quiet.pause()', { click: true });
  await hear('track', m => m[1] === '0');
});

test('the short stop between two songs is not a pause, but your own press shows at once', async () => {
  const { page, said, hear, wish } = await open();
  await page.run('standIn.audio.play()');
  await hear('track', m => m[1] === '1');
  const before = (await said()).length;
  await page.run('standIn.audio.pause(), new Promise(go => setTimeout(go, 150)).then(() => standIn.go(1)).then(() => standIn.audio.play())');
  await hear('track', m => m[4]?.startsWith('Lanterns'));
  const since = (await said()).slice(before).filter(text => text.startsWith('track'));
  assert.ok(since.every(text => text.split(SEP)[1] === '1'), since.join(' / '));
  const pressed = Date.now();
  await wish('toggle');
  await hear('track', m => m[1] === '0');
  assert.ok(Date.now() - pressed < 300);
});

test('sends the cover as pixels in the size the app asked for', async () => {
  const { hear, last, wish } = await open();
  await wish('art', 96);
  await hear('art', m => m[1] === '96' && m[2].length > 0);
  const [, size, pixels] = await last('art');
  const bytes = Buffer.from(pixels, 'base64');
  assert.equal(bytes.length, size * size * 4);
  assert.equal(bytes[3], 255);
  await wish('art', 5000);
  assert.equal((await last('art'))[1], '96');
});

test('a cover that cannot be read is reported as no cover', async () => {
  const { page, hear } = await open();
  await page.run(() => {
    navigator.mediaSession.metadata = new MediaMetadata({ title: 'Bare', artwork: [{ src: 'blob:nothing', sizes: '64x64' }] });
  });
  await hear('art', m => m[2] === '');
});

test('cleans up names and survives an emptied session', async () => {
  const { page, hear } = await open();
  await page.run(() => { navigator.mediaSession.metadata = new MediaMetadata({ title: `a\x1fb\nc${'x'.repeat(900)}` }); });
  await hear('track', m => m.length === 6 && m[4].startsWith('a b c') && m[4].length === 200);
  await page.run(() => { navigator.mediaSession.metadata = null; });
  await hear('track', m => m[4] === '');
});

test('names the show when a podcast has no artist', async () => {
  const { page, hear } = await open();
  await page.run(() => { navigator.mediaSession.metadata = new MediaMetadata({ title: 'Episode 12', album: 'Quiet Harbours' }); });
  await hear('track', m => m[4] === 'Episode 12' && m[5] === 'Quiet Harbours');
});

test('leaves the page\'s own media session working', async () => {
  const { page } = await open();
  const seen = await page.run(() => {
    let thrown = '';
    try { navigator.mediaSession.setActionHandler('no-such-button', () => {}); } catch (e) { thrown = e.name; }
    return { title: navigator.mediaSession.metadata.title, thrown };
  });
  assert.deepEqual(seen, { title: 'Slow Tide', thrown: 'TypeError' });
});

test('stays out of every other page', async () => {
  for (const url of ['https://accounts.spotify.com/', 'https://open.spotify.com.evil.example/', 'http://open.spotify.com/']) {
    const { said } = await open(url);
    assert.deepEqual(await said(), [], url);
  }
});
