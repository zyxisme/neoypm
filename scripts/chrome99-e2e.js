// Chromium 99 end-to-end smoke test (CDP, no Playwright dependency beyond `ws`).
//
// Usage:
//   npm i ws
//   CHROME_PATH=/tmp/chrome99/chrome-linux/chrome BASE_URL=http://127.0.0.1:3000 \
//     node scripts/chrome99-e2e.js
//
// The script drives a real Chromium 99 (snapshot 961656) through the main
// pages and playback flow, asserts on DOM state, collects JS exceptions and
// writes screenshots to OUT_DIR.

const { spawn } = require('child_process');
const http = require('http');
const fs = require('fs');
const path = require('path');

let WebSocket;
try {
  WebSocket = require('ws');
} catch (e) {
  console.error('Missing dependency: run `npm i ws` first.');
  process.exit(2);
}

const CHROME = process.env.CHROME_PATH || '/tmp/chrome99/chrome-linux/chrome';
const BASE = process.env.BASE_URL || 'http://127.0.0.1:3000';
const OUT = process.env.OUT_DIR || '/tmp/e2e-out';
const PORT = Number(process.env.CDP_PORT || 9333);
fs.mkdirSync(OUT, { recursive: true });

const failures = [];
function expect(cond, message) {
  if (cond) {
    console.log('  ok -', message);
  } else {
    console.log('  FAIL -', message);
    failures.push(message);
  }
}

function getJson(urlPath) {
  return new Promise((resolve, reject) => {
    http
      .get({ host: '127.0.0.1', port: PORT, path: urlPath }, res => {
        let data = '';
        res.on('data', c => (data += c));
        res.on('end', () => {
          try {
            resolve(JSON.parse(data));
          } catch (e) {
            reject(e);
          }
        });
      })
      .on('error', reject);
  });
}
const sleep = ms => new Promise(r => setTimeout(r, ms));

(async () => {
  const chromeArgs = [
    '--headless',
    '--no-sandbox',
    '--disable-gpu',
    '--disable-dev-shm-usage',
    `--remote-debugging-port=${PORT}`,
    '--window-size=1366,860',
    '--autoplay-policy=no-user-gesture-required',
    'about:blank',
  ];
  // Old Chromium (PartitionAlloc) can crash on machines with high ASLR entropy;
  // disabling ASLR via setarch avoids it.
  const useSetarch = process.env.NO_SETARCH !== '1';
  const chrome = useSetarch
    ? spawn('setarch', [process.arch === 'x64' ? 'x86_64' : process.arch, '-R', CHROME, ...chromeArgs])
    : spawn(CHROME, chromeArgs);
  let chromeErr = '';
  chrome.stderr.on('data', d => (chromeErr += d.toString()));

  let target;
  for (let i = 0; i < 50; i++) {
    try {
      const list = await getJson('/json');
      target = list.find(t => t.type === 'page');
      if (target) break;
    } catch (e) {}
    await sleep(300);
  }
  if (!target) {
    console.error('Could not connect to Chromium:', chromeErr.slice(-2000));
    process.exit(1);
  }

  const ws = new WebSocket(target.webSocketDebuggerUrl, {
    perMessageDeflate: false,
    maxPayload: 64 * 1024 * 1024,
  });
  await new Promise((res, rej) => {
    ws.on('open', res);
    ws.on('error', rej);
  });
  let id = 0;
  const pending = new Map();
  const events = [];
  ws.on('message', raw => {
    const msg = JSON.parse(raw.toString());
    if (msg.id && pending.has(msg.id)) {
      const { resolve, reject } = pending.get(msg.id);
      pending.delete(msg.id);
      if (msg.error) reject(new Error(JSON.stringify(msg.error)));
      else resolve(msg.result);
    } else if (msg.method) {
      events.push(msg);
      if (msg.method === 'Runtime.exceptionThrown') {
        const d = msg.params.exceptionDetails;
        console.log('[exception]', (d.exception && d.exception.description || d.text || '').slice(0, 400));
      } else if (msg.method === 'Runtime.consoleAPICalled' && msg.params.type === 'error') {
        console.log('[console.error]', msg.params.args.map(a => a.value || a.description || '').join(' ').slice(0, 300));
      }
    }
  });
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const mid = ++id;
      pending.set(mid, { resolve, reject });
      ws.send(JSON.stringify({ id: mid, method, params }));
    });
  const evaluate = async (expr, awaitPromise = true) => {
    const r = await send('Runtime.evaluate', { expression: expr, awaitPromise, returnByValue: true });
    if (r.exceptionDetails) {
      throw new Error(r.exceptionDetails.text + ' ' + (r.exceptionDetails.exception && r.exceptionDetails.exception.description));
    }
    return r.result.value;
  };
  const shot = async name => {
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    fs.writeFileSync(path.join(OUT, `${name}.png`), Buffer.from(data, 'base64'));
  };
  const goto = async (urlPath, wait = 3500) => {
    await send('Page.navigate', { url: BASE + urlPath });
    await sleep(wait);
  };

  await send('Page.enable');
  await send('Runtime.enable');
  await send('Log.enable');

  // ---- Home ----
  console.log('home');
  await goto('/', 5000);
  expect((await evaluate(`document.querySelector('.hero h1')?.textContent`)) === '发现音乐', 'hero rendered');
  const homeCards = await evaluate(`document.querySelectorAll('.playlist-card').length`);
  const homeRows = await evaluate(`document.querySelectorAll('.track-row').length`);
  expect(homeCards > 0, `recommended playlists loaded (${homeCards})`);
  expect(homeRows > 0, `new songs loaded (${homeRows})`);
  await shot('01-home');

  // ---- Home playlist card click navigates to playlist ----
  console.log('playlist navigation');
  await evaluate(`document.querySelector('.playlist-card').click()`);
  await sleep(4500);
  const playlistPath = await evaluate(`location.pathname`);
  const playlistRows = await evaluate(`document.querySelectorAll('.track-row').length`);
  expect(/^\/playlist\/\d+$/.test(playlistPath), `playlist route opened (${playlistPath})`);
  expect(playlistRows > 0, `playlist tracks rendered (${playlistRows})`);
  await shot('02-playlist');

  // ---- Direct deep link (SPA fallback) ----
  await goto('/playlist/3778678', 4500);
  expect((await evaluate(`document.querySelector('.detail-title')?.textContent`)) === '热歌榜', 'deep link renders playlist');

  // ---- Search + playback + lyrics + queue ----
  console.log('search & player');
  await goto('/search', 2000);
  await evaluate(`(function(){
    const input = document.querySelector('.search-input');
    input.value = '周杰伦';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    document.querySelector('.search-form').dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  })()`);
  await sleep(4000);
  expect((await evaluate(`location.search`)).includes('q='), 'search updates URL');
  const searchRows = await evaluate(`document.querySelectorAll('.track-row').length`);
  expect(searchRows > 0, `search results rendered (${searchRows})`);
  await shot('03-search');

  await evaluate(`document.querySelector('.track-main').click()`);
  await sleep(6000);
  const playInfo = await evaluate(`({
    title: document.querySelector('.player-title')?.textContent || '',
    button: document.querySelector('.play-btn')?.textContent || '',
    toasts: Array.from(document.querySelectorAll('.toast')).map(t => t.textContent)
  })`);
  expect(playInfo.title.length > 0, `player shows current track (${playInfo.title})`);
  expect(playInfo.button === '⏸', `audio is playing (${playInfo.button})`);
  expect(playInfo.toasts.length === 0, `no playback error toasts (${playInfo.toasts.join('; ')})`);
  await shot('04-playing');

  await evaluate(`Array.from(document.querySelectorAll('.player-controls .icon-btn')).find(b => b.textContent === '词')?.click()`);
  await sleep(1500);
  const lyrics = await evaluate(`document.querySelectorAll('.lyric-line').length`);
  expect(lyrics > 0, `lyrics overlay shows lines (${lyrics})`);
  await shot('05-lyrics');
  await evaluate(`document.querySelector('.lyrics-head .icon-btn')?.click()`);

  await evaluate(`Array.from(document.querySelectorAll('.player-right .icon-btn')).find(b => b.textContent === '☰')?.click()`);
  await sleep(800);
  const queueRows = await evaluate(`document.querySelectorAll('.queue-row').length`);
  expect(queueRows > 1, `queue drawer lists tracks (${queueRows})`);
  await shot('06-queue');
  await evaluate(`document.querySelector('.queue-head .icon-btn')?.click()`);

  // ---- Explore ----
  console.log('explore');
  await goto('/explore', 5000);
  const exploreCards = await evaluate(`document.querySelectorAll('.playlist-card').length`);
  expect(exploreCards > 0, `toplists loaded (${exploreCards})`);
  expect((await evaluate(`document.querySelectorAll('.grid.cards .card').length`)) > exploreCards, 'new albums loaded');
  await shot('07-explore');

  // ---- Album / Artist ----
  console.log('album & artist');
  await goto('/album/18905', 4000);
  expect((await evaluate(`document.querySelector('.detail-title')?.textContent`)) === '叶惠美', 'album detail rendered');
  expect((await evaluate(`document.querySelectorAll('.track-row').length`)) > 0, 'album tracks rendered');
  await shot('08-album');

  await goto('/artist/6452', 5000);
  expect((await evaluate(`document.querySelector('.detail-title')?.textContent`)) === '周杰伦', 'artist detail rendered');
  expect((await evaluate(`document.querySelectorAll('.track-row').length`)) > 0, 'artist hot songs rendered');
  expect((await evaluate(`document.querySelectorAll('.grid.cards .card').length`)) > 0, 'artist albums rendered');
  await shot('09-artist');

  // ---- Login QR ----
  console.log('login');
  await goto('/login', 4500);
  const loginInfo = await evaluate(`({
    img: !!document.querySelector('.qr-box img'),
    status: document.querySelector('.qr-status')?.textContent || ''
  })`);
  expect(loginInfo.img, 'QR image generated as data URL');
  expect(loginInfo.status.includes('扫码') || loginInfo.status.includes('等待'), `QR polling active (${loginInfo.status})`);
  await shot('10-login');

  // ---- Settings + theme ----
  console.log('settings');
  await goto('/settings', 2000);
  expect((await evaluate(`document.querySelector('.page-title')?.textContent`)) === '设置', 'settings rendered');
  await evaluate(`document.querySelector('.switch input')?.click()`);
  await sleep(500);
  expect((await evaluate(`document.documentElement.getAttribute('data-theme')`)) === 'light', 'theme toggles to light');
  await shot('11-settings-light');
  await evaluate(`document.querySelector('.switch input')?.click()`);
  await sleep(400);
  expect((await evaluate(`document.documentElement.getAttribute('data-theme')`)) === 'dark', 'theme toggles back to dark');

  // ---- Logged-out pages ----
  console.log('library & daily');
  await goto('/library', 2500);
  expect(((await evaluate(`document.querySelector('.empty-card h2')?.textContent`)) || '').includes('登录'), 'library prompts login');
  await shot('12-library');
  await goto('/daily', 2500);
  expect(((await evaluate(`document.querySelector('.empty-card h2')?.textContent`)) || '').includes('登录'), 'daily prompts login');

  // ---- PWA manifest + service worker registration ----
  const manifestOk = await evaluate(`fetch('/manifest.webmanifest').then(r => r.json()).then(j => !!j.name)`);
  expect(manifestOk, 'manifest.webmanifest served');
  const swOk = await evaluate(`navigator.serviceWorker.getRegistration().then(r => !!r)`);
  expect(swOk, 'service worker registered');

  // ---- JS exceptions ----
  const errors = events.filter(e => e.method === 'Runtime.exceptionThrown' || (e.method === 'Runtime.consoleAPICalled' && e.params.type === 'error'));
  expect(errors.length === 0, `no JS exceptions/console errors (${errors.length})`);

  fs.writeFileSync(
    path.join(OUT, 'events.json'),
    JSON.stringify(events.filter(e => e.method === 'Runtime.exceptionThrown' || e.method === 'Runtime.consoleAPICalled'), null, 2)
  );

  ws.close();
  chrome.kill('SIGKILL');
  await sleep(300);

  if (failures.length > 0) {
    console.error(`\n${failures.length} check(s) failed`);
    process.exit(1);
  }
  console.log('\nAll Chromium 99 e2e checks passed');
  process.exit(0);
})().catch(e => {
  console.error('e2e crashed:', e);
  process.exit(1);
});
