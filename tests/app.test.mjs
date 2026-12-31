// Runs the real exe with Microsoft's real engine, and moves the real mouse.
//
//   node --test tests/app.test.mjs        (on Windows, from a terminal that runs as administrator)
//
// The songs, names and covers come from tests/stand-in.html, so no account is needed. To reach the
// page, the test switches on the engine's debugging port with a policy that names fjaer.exe, and
// removes it afterwards. The app itself has no switch for that.
import { test, before, afterEach, after } from 'node:test';
import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { crc32, deflateSync } from 'node:zlib';
import { createInterface } from 'node:readline';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as wait } from 'node:timers/promises';
import { connect, pages, until } from './cdp.mjs';

const WINDOWS = process.platform === 'win32'; // anywhere else, this uses Wine
const PORT = 9370;
const HOME = 'https://open.spotify.com/';
const POLICY = ['HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments', '/v', 'fjaer.exe'];
const BUILD = process.env.FJAER_BUILD ?? 'target/release';
const EXE = path.resolve(BUILD, 'fjaer.exe');
const PICTURES = path.resolve('target/pictures');
const LOCAL = WINDOWS
  ? process.env.LOCALAPPDATA
  : path.join(process.env.WINEPREFIX, 'drive_c/users', os.userInfo().username, 'AppData/Local');
const DATA = path.join(LOCAL, 'Fjaer');
const standIn = fs.readFileSync(new URL('stand-in.html', import.meta.url), 'utf8');

const native = (file, args) => (WINDOWS ? [file, args] : ['wine', [file, ...args]]);
const settings = () => fs.readFileSync(path.join(DATA, 'settings.txt'), 'utf8');

// --- hand and eyes ------------------------------------------------------------------------------

let hand;
const answers = [];
const ask = (...words) => new Promise((done, fail) => {
  answers.push(answer => (answer.startsWith('error') ? fail(new Error(`${words.join(' ')}: ${answer}`)) : done(answer)));
  hand.stdin.write(`${words.join(' ')}\n`);
});

async function windows() {
  const list = (await ask('windows')).split('\x1e').filter(Boolean).map(line => {
    const [kind, title, shown, small, above, front, ...place] = line.split('\x1f');
    const [x, y, w, h] = place.map(Number);
    return { kind, title, shown: !!shown, small: !!small, above: !!above, front: !!front, x, y, w, h };
  });
  const find = kind => list.find(window => window.kind === kind);
  return { list, main: find('Fjaer'), mini: find('FjaerMini'), box: list.find(w => w.kind === '#32770' && w.shown), menu: list.find(w => w.kind === '#32768' && w.shown), tip: list.find(w => w.kind === 'tooltips_class32' && w.shown) };
}

const SPOTS = { cover: [36, 36], names: [160, 36], previous: [268, 36], toggle: [304, 36], next: [340, 36], close: [361, 10] };
async function onMini(action, spot, ...more) {
  const { mini } = await windows();
  const scale = mini.w / 372;
  await ask(action, ...SPOTS[spot].map((v, i) => Math.round((i ? mini.y : mini.x) + v * scale)), ...more);
}

/** Whether all of a window is on the screen, and none of it behind the taskbar. */
async function onScreen({ x, y, w, h }) {
  const [left, top, right, bottom] = (await ask('screen')).split(' ').map(Number);
  return x >= left && y >= top && x + w <= right && y + h <= bottom;
}

/** Clicks a part of the mini player and waits for what that should do. */
async function press(spot, what, done) {
  for (let tries = WINDOWS ? 1 : 3; ; tries--) { // Wine loses a click now and then
    await onMini('click', spot);
    try {
      return await until(what, done, tries > 1 ? 2 : 10);
    } catch (error) {
      if (tries === 1) throw error;
    }
  }
}

/** Takes a picture of a part of the screen and keeps it as a PNG. */
async function look(name, { x, y, w, h }) {
  const file = path.join(PICTURES, `${name}.raw`);
  await ask('look', x, y, w, h, WINDOWS ? file : `Z:${file.replaceAll('/', '\\')}`);
  const raw = fs.readFileSync(file);
  fs.rmSync(file);
  const rows = Buffer.alloc(h * (1 + w * 3));
  const color = (px, py) => { const at = (py * w + px) * 4; return [raw[at + 2], raw[at + 1], raw[at]]; };
  for (let row = 0; row < h; row++) for (let col = 0; col < w; col++) rows.set(color(col, row), row * (1 + w * 3) + 1 + col * 3);
  const chunk = (type, data) => {
    const body = Buffer.concat([Buffer.from(type), data]);
    const [length, sum] = [data.length, crc32(body)].map(n => { const b = Buffer.alloc(4); b.writeUInt32BE(n); return b; });
    return Buffer.concat([length, body, sum]);
  };
  const header = Buffer.from([...[w, h].flatMap(n => [n >> 24, n >> 16 & 255, n >> 8 & 255, n & 255]), 8, 2, 0, 0, 0]);
  const parts = [chunk('IHDR', header), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))];
  fs.writeFileSync(path.join(PICTURES, `${name}.png`), Buffer.concat([Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'), ...parts]));
  return color;
}

// --- the app ------------------------------------------------------------------------------------

let app;
let page;

function launch([file, args] = native(EXE, [])) {
  const started = spawn(file, args, { stdio: 'ignore' });
  started.once('exit', () => { started.gone = true; });
  return started;
}

/** Waits for Spotify's real page. */
async function loadSpotify() {
  page = await connect(PORT, HOME, 60);
  await until('Spotify\'s page', () => page.run('document.title.includes("Spotify") && document.querySelectorAll("button").length > 20'), 60);
}

/** Starts the app and swaps Spotify's page for the stand-in. */
async function start() {
  app = launch();
  await loadStandIn();
}

async function loadStandIn() {
  page = await connect(PORT, HOME, 60);
  await until('the first page', () => page.run('document.readyState !== "loading"'), 30);
  await page.serve(HOME, standIn);
  await page.call('Page.navigate', { url: HOME });
  await until('the stand-in page', () => page.run('window.ready && window.ready.then(() => document.title === "Stand-in player")'));
  await until('the first song', async () => (await windows()).main.title === 'Slow Tide · The Paper Boats – Fjær');
}

/** Plays a public test recording that is protected the way Spotify protects its music (Widevine). */
async function protectedSong() {
  const files = 'https://storage.googleapis.com/shaka-demo-assets/angel-one-widevine/a-eng-0128k-aac-2c.mp4';
  const licences = 'https://cwip-shaka-proxy.appspot.com/no_auth';
  const label = 'AAAAPnBzc2gAAAAA7e+LqXnWSs6jyCfc1R0h7QAAAB4iFnNoYWthX2NlYzJmNjRhYTc4OTBhMTFI49yVmwY=';
  const type = 'audio/mp4; codecs="mp4a.40.2"';
  const next = (target, event) => new Promise(done => target.addEventListener(event, done, { once: true }));

  const audioCapabilities = [{ contentType: type, robustness: 'SW_SECURE_CRYPTO' }];
  const access = await navigator.requestMediaKeySystemAccess('com.widevine.alpha', [{ initDataTypes: ['cenc'], audioCapabilities }]);
  const keys = await access.createMediaKeys();
  const session = keys.createSession();
  session.onmessage = async ({ message }) => {
    const answer = await fetch(licences, { method: 'POST', body: message });
    await session.update(await answer.arrayBuffer());
  };
  await session.generateRequest('cenc', Uint8Array.from(atob(label), c => c.charCodeAt()));

  window.song = new Audio();
  await song.setMediaKeys(keys);
  const source = new MediaSource();
  song.src = URL.createObjectURL(source);
  await next(source, 'sourceopen');
  const buffer = source.addSourceBuffer(type);
  buffer.appendBuffer(await (await fetch(files)).arrayBuffer());
  await next(buffer, 'updateend');
  source.endOfStream();
  await song.play();
}

/** Full screen and the Enter key both need a window that has the keyboard. The page gets it a moment after the window. */
const inFront = () => until('Fjær in front, with the keyboard in the page', async () => (await ask('front')) === 'true' && await page.run('document.hasFocus()'));
const playing = () => page.run('!standIn.audio.paused');
const playOnPage = async () => {
  await page.run('standIn.audio.play()', { click: true });
  await until('the song to play', playing);
};
const minimize = async () => {
  await ask('system', 'minimize');
  return until('the mini player', async () => { const { mini, main } = await windows(); return mini.shown && main.small && mini; });
};

/** Memory and processor use of Fjær and its engine, the way Task Manager counts them. */
async function weigh(seconds = 10) {
  const count = () => {
    const fields = 'IDProcess,CreatingProcessID,WorkingSetPrivate,PercentProcessorTime';
    const query = `Get-CimInstance Win32_PerfRawData_PerfProc_Process | Select-Object ${fields} | ConvertTo-Json -Compress`;
    const all = JSON.parse(execFileSync('powershell', ['-NoProfile', '-Command', query], { maxBuffer: 1e8 }));
    const family = [app.pid];
    for (const id of family) family.push(...all.filter(p => p.CreatingProcessID === id).map(p => p.IDProcess));
    const ours = all.filter(p => family.includes(p.IDProcess));
    const sum = field => ours.reduce((total, p) => total + Number(p[field]), 0);
    return { own: ours.find(p => p.IDProcess === app.pid).WorkingSetPrivate, all: sum('WorkingSetPrivate'), time: sum('PercentProcessorTime'), at: Date.now() };
  };
  const before = count();
  await wait(seconds * 1000);
  const now = count();
  const megabytes = bytes => Math.round(Number(bytes) / 2 ** 20);
  return { own: megabytes(now.own), all: megabytes(now.all), core: Math.round((now.time - before.time) / 1e4 / (now.at - before.at) * 100) };
}

before(async () => {
  assert.ok(!fs.existsSync(DATA), `${DATA} exists. The test would use your own sign-in, so it stops here.`);
  fs.mkdirSync(PICTURES, { recursive: true });
  const flags = `--remote-debugging-port=${PORT} ${process.env.FJAER_ENGINE_FLAGS ?? ''}`.trim();
  execFileSync(...native('reg', ['add', ...POLICY, '/t', 'REG_SZ', '/d', flags, '/f']), { stdio: 'ignore' });
  const [file, args] = native(path.resolve(BUILD, 'examples/hand.exe'), []);
  hand = spawn(file, args, { stdio: ['pipe', 'pipe', 'ignore'] });
  createInterface({ input: hand.stdout }).on('line', line => answers.shift()?.(line));
});

after(async () => {
  hand.stdin.end();
  execFileSync(...native('reg', ['delete', ...POLICY, '/f']), { stdio: 'ignore' });
  await until('the engine to let go of its files', () => { fs.rmSync(DATA, { recursive: true, force: true }); return true; }, 20);
});

afterEach(async context => {
  if (!context.passed) {
    const [, , , , x, y, right, bottom] = (await ask('screen')).split(' ').map(Number);
    await look(`failed ${context.name.replace(/\W+/g, ' ')}`, { x, y, w: right - x, h: bottom - y });
  }
  if (app && !app.gone) {
    await ask('move', 1, 1);
    await page?.run('window.standIn?.audio.pause()').catch(() => {});
    // While a song plays, closing only hides the window, and it takes a moment until a pause counts.
    await until('the app to quit', async () => app.gone || void await ask('system', 'close').catch(() => {})).catch(() => app.kill());
  }
  page?.close();
  fs.rmSync(path.join(DATA, 'settings.txt'), { force: true });
});

test('opens Spotify\'s own web player and overhears its media session', async () => {
  app = launch();
  await loadSpotify();
  const { main, mini } = await windows();
  assert.equal(main.title, 'Fjær');
  assert.ok(main.shown && !mini.shown);
  assert.ok(await onScreen(main));
  if (WINDOWS) assert.equal(await ask('tray', 'exists'), 'true'); // Wine cannot tell
  assert.equal(await page.run('MediaSession.prototype.setActionHandler.toString().includes("native code")'), false);
  await look('spotify', main);
});

test('plays protected music while it is minimised or closed, and stays light', { skip: !WINDOWS && 'Wine cannot do this' }, async () => {
  app = launch();
  await loadSpotify();
  const settled = () => wait(12_000);
  await settled();
  const open = await weigh();

  await page.call('Page.setBypassCSP', { enabled: true });
  await page.run(protectedSong, { click: true });
  await ask('system', 'minimize');
  await settled();
  const start = [await page.run('song.currentTime'), Date.now()];
  const playing = await weigh();
  await ask('system', 'close');
  await until('the window to go', async () => !(await windows()).main.shown);
  await wait(3000);
  const heard = (await page.run('song.currentTime')) - start[0];
  assert.ok(Math.abs(heard - (Date.now() - start[1]) / 1000) < 1, `it plays on without a break, but played ${heard} s`);
  assert.equal(await page.run('document.visibilityState'), 'hidden');

  await page.run('song.pause()');
  await settled();
  const paused = await weigh();

  const rows = Object.entries({ 'Window open, nothing playing': open, 'Minimised, playing': playing, 'Closed to the tray, paused': paused });
  const table = ['| Signed out | Fjær itself | with Microsoft\'s engine and Spotify\'s page | processor |', '| --- | --- | --- | --- |',
    ...rows.map(([name, { own, all, core }]) => `| ${name} | ${own} MB | ${all} MB | ${core} % of one core |`)].join('\n');
  console.log(table);
  if (process.env.GITHUB_STEP_SUMMARY) fs.appendFileSync(process.env.GITHUB_STEP_SUMMARY, `${table}\n\n`);
  assert.ok(rows.every(([, { own }]) => own < 30), 'Fjær itself stays small');
  assert.ok(paused.core < 5, 'and does next to nothing while it waits');
});

test('the mini player starts the first song without a click on the page', async () => {
  await start();
  assert.ok((await minimize()).above);
  await wait(2000); // long enough for the engine to notice that nobody can see the page
  await press('toggle', 'the song to play', playing);
  assert.deepEqual(await page.run('window.pressed'), ['play']);
  await press('toggle', 'the song to pause', async () => !(await playing()));
  assert.deepEqual(await page.run('window.pressed'), ['play', 'pause']);
});

test('the mini player shows the song, its cover and which buttons work', async () => {
  await start();
  await playOnPage();
  const mini = await minimize();
  assert.ok(await onScreen(mini));
  assert.equal(mini.title, 'Slow Tide · The Paper Boats');
  const pale = color => color[0] > 200 && color[2] < 215 && color[0] - color[2] > 20; // the sky of the first cover
  await until('the cover', async () => pale((await look('mini', mini))(20, 14)));

  await onMini('click', 'previous'); // there is none yet
  await press('next', 'the second song', async () => (await windows()).mini.title.startsWith('Lanterns over'));
  await until('its cover', async () => !pale((await look('mini, long title', mini))(20, 14)));
  await press('next', 'the third song', async () => (await windows()).mini.title === '夜の羽 · Mizu & Sten');
  await press('previous', 'the second song again', async () => (await windows()).mini.title.startsWith('Lanterns over'));
  assert.deepEqual(await page.run('window.pressed'), ['next', 'next', 'previous']);
  assert.ok(await playing(), 'and the music never stopped');

  await onMini('move', 'names');
  await until('the full names in a tooltip', async () => (await windows()).tip);
  await look('mini, tooltip', { ...mini, x: mini.x - 40, y: mini.y - 40, w: mini.w + 40, h: mini.h + 40 });
});

test('the media keys on the keyboard work while it is minimised', { skip: !WINDOWS && 'Wine has none' }, async () => {
  const [NEXT, PLAY_PAUSE] = [176, 179];
  await start();
  await playOnPage();
  await minimize();
  await wait(2000); // Windows takes a moment to notice the player
  await ask('key', PLAY_PAUSE);
  await until('the song to pause', async () => !(await playing()));
  await wait(1000); // until Windows has heard of the pause, the same key means "pause" again
  await ask('key', PLAY_PAUSE);
  await until('the song to play', playing);
  await ask('key', NEXT);
  await until('the second song', async () => (await windows()).mini.title.startsWith('Lanterns over'));
  assert.deepEqual(await page.run('window.pressed'), ['pause', 'play', 'next']);
});

test('the mini player stays where you drag it, and its cross turns it off', async () => {
  await start();
  const first = await minimize();
  await onMini('drag', 'names', -500, -300);
  const there = async () => { const { mini } = await windows(); return mini.x === first.x - 500 && mini.y === first.y - 300; };
  await until('the move', there);
  await onMini('double', 'names');
  await until('the main window', async () => { const { main, mini } = await windows(); return !main.small && !mini.shown; });
  await minimize();
  assert.ok(await there());

  await press('close', 'it to go away', async () => !(await windows()).mini.shown);
  await ask('tray', 'click');
  await until('the main window', async () => !(await windows()).main.small);
  await ask('system', 'minimize');
  await until('the main window to go', async () => (await windows()).main.small);
  assert.ok(!(await windows()).mini.shown, 'it stays off');

  await ask('tray', 'menu');
  await until('the menu', async () => (await windows()).menu);
  await wait(500); // it fades in
  await look('menu', (await windows()).menu);
  await ask('key', 'M'.charCodeAt());
  await until('the mini player to come back', async () => (await windows()).mini.shown);
  await press('cover', 'the main window', async () => !(await windows()).main.small);
});

test('closing keeps a playing song playing, and quits otherwise', async () => {
  await start();
  await playOnPage();
  await ask('system', 'close');
  await until('the mini player instead', async () => { const { main, mini } = await windows(); return !main.shown && mini.shown; });
  assert.ok(await playing());
  assert.match(settings(), /hinted = yes/);

  const second = launch(); // starting it again brings the first one back
  await until('the second one to leave', () => second.gone);
  await until('the first one to come forward', async () => { const { main, mini } = await windows(); return main.shown && !mini.shown; });
  assert.ok(await playing());

  await ask('system', 'close');
  await until('the window to go', async () => !(await windows()).main.shown);
  await ask('tray', 'enter'); // the same as a click, for people who use the keyboard
  await until('the window to come back', async () => (await windows()).main.shown);

  await page.run('standIn.audio.pause()', { click: true });
  await wait(1000); // the pause has to reach the app before the click on the cross does
  await ask('system', 'close');
  await until('it to quit', () => app.gone);
});

test('Spotify\'s own miniplayer button brings up ours, also in full screen', async () => {
  await start();
  await playOnPage();
  const before = (await windows()).main;
  await inFront();
  await page.run('document.documentElement.requestFullscreen()', { click: true });
  await until('the full screen', async () => (await windows()).main.w > before.w);
  await page.run('void documentPictureInPicture.requestWindow({ width: 300, height: 300 }).catch(() => {})', { click: true });
  const instead = async () => { const { main, mini } = await windows(); return mini.shown && main.small; };
  await until('the mini player', instead);
  assert.ok(await playing());

  await page.run('document.exitFullscreen()');
  await wait(1000);
  assert.ok(await instead(), 'the window stays away when the page leaves full screen by itself');
  await press('cover', 'the window as it was', async () => { const { main } = await windows(); return !main.small && main.w === before.w && main.h === before.h; });
});

test('an ad cannot use that button', async () => {
  await start();
  const ad = 'Object.assign(document.createElement("iframe"), { srcdoc: "An ad", sandbox: "allow-same-origin allow-scripts allow-popups" })';
  await page.run(`new Promise(done => { window.ad = ${ad}; ad.onload = done; document.body.append(ad); }).then(() => {})`);
  await page.run('void ad.contentWindow.open("")', { click: true });
  await wait(1000);
  assert.ok(!(await windows()).main.small);
  assert.equal((await pages(PORT)).length, 1);
});

test('remembers its window', async () => {
  await start();
  const { main } = await windows();
  await ask('system', 'maximize');
  await until('a big window', async () => (await windows()).main.w > main.w);
  await ask('system', 'close');
  await until('it to quit', () => app.gone);
  assert.match(settings(), /maximized = yes/);

  await start();
  assert.ok((await windows()).main.w > main.w);
  await ask('system', 'restore');
  const back = await until('the old size', async () => { const now = await windows(); return now.main.w === main.w && now.main; });
  assert.deepEqual([back.x, back.y, back.h], [main.x, main.y, main.h]);

  // Once maximised and minimised, but normal at the end.
  for (const what of ['maximize', 'minimize', 'restore', 'restore', 'close']) await ask('system', what);
  await until('it to quit', () => app.gone);
  assert.match(settings(), /maximized = no/);

  if (!WINDOWS) return; // Wine does not know this one
  app = launch(['cmd', ['/c', 'start', '/wait', '/min', '', EXE]]); // like a shortcut that says "Run: Minimized"
  page = await connect(PORT, HOME, 60);
  assert.ok((await windows()).main.small);
});

test('without a click, no other page opens and nothing is downloaded', async () => {
  const file = path.join(LOCAL, '../../Downloads/fjaer-test.txt');
  fs.rmSync(file, { force: true });
  await start();
  for (const address of ['https://example.com/', 'ms-settings:', 'about:blank']) await page.run(`void (location.href = "${address}")`);
  for (const address of ['https://example.com/', 'https://accounts.spotify.com/', 'about:blank']) await page.run(`void open("${address}")`);
  await page.run('Object.assign(document.createElement("a"), { href: "data:,x", download: "fjaer-test.txt" }).click()');
  await wait(1000);
  assert.ok(!fs.existsSync(file), 'no file arrives');
  assert.equal(await page.run('location.href'), HOME);
  assert.equal(await page.run('document.title'), 'Stand-in player');
  assert.equal((await pages(PORT)).length, 1);
  const { main } = await windows();
  assert.equal(main.title, 'Slow Tide · The Paper Boats – Fjær');
  assert.ok(!main.small);
});

test('signing in stays in the main window, and the title bar names the site', async () => {
  await start();
  await page.serve('https://accounts.spotify.com/', '<title>Stand-in sign-in</title>');
  await page.run('void open("https://accounts.spotify.com/en/login")', { click: true });
  await until('the sign-in page', async () => (await windows()).main.title === 'accounts.spotify.com – Fjær');
  assert.equal((await pages(PORT)).length, 1);
});

test('fills the screen when the page asks for it', async () => {
  await start();
  const before = (await windows()).main;
  const [, , , , x, y, right, bottom] = (await ask('screen')).split(' ').map(Number);
  await inFront();
  await page.run('document.documentElement.requestFullscreen()', { click: true });
  const full = async () => { const { main } = await windows(); return main.x === x && main.y === y && main.w === right - x && main.h === bottom - y; };
  await until('the full screen', full);
  await page.run('document.exitFullscreen()');
  const now = await until('the old size', async () => { const { main } = await windows(); return main.w === before.w && main; });
  assert.deepEqual([now.x, now.y, now.h], [before.x, before.y, before.h]);

  // Windows does not move a window that already counts as maximised, so that way back is a different one.
  await ask('system', 'maximize');
  const big = await until('a big window', async () => { const { main } = await windows(); return main.w > before.w && main; });
  await page.run('document.documentElement.requestFullscreen()', { click: true });
  await until('the full screen again', full);
  await page.run('document.exitFullscreen()');
  await until('the maximised window', async () => { const { main } = await windows(); return ['x', 'y', 'w', 'h'].every(side => main[side] === big[side]); });
});

test('comes back when the page or the engine crashes, but not forever', async () => {
  await start();
  await inFront(); // now, because the message at the end locks this window
  const crash = async what => { await page.call(`${what}.crash`).catch(() => {}); page.close(); };
  await crash('Page');
  await loadStandIn();
  await crash('Browser');
  await loadStandIn();
  assert.ok(!app.gone);

  await crash('Browser'); // the third time within a minute
  await until('a message', async () => (await windows()).box);
  await until('the message in front', async () => (await ask('front')) === 'true');
  await wait(500); // it fades in
  await look('gave up', (await windows()).box);
  await ask('key', 13);
  await until('the message to close', async () => !(await windows()).box);
  await ask('system', 'close');
  await until('it to quit', () => app.gone);
});
