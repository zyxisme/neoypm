// Chromium 99 end-to-end smoke test (CDP, no Playwright dependency beyond `ws`).
//
// Usage:
//   npm i ws
//   CHROME_PATH=/tmp/chrome99/chrome-linux/chrome BASE_URL=http://127.0.0.1:3000 \
//     node scripts/chrome99-e2e.js
//
// The script drives a real Chromium 99 (snapshot 961656) through the main
// YesPlayMusic-style pages and playback flow, asserts on DOM state, collects
// JS exceptions and writes screenshots to OUT_DIR.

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

  // ---- Home (upstream YesPlayMusic layout) ----
  console.log('home');
  await goto('/', 5000);
  const homeInfo = await evaluate(`({
    navHeight: Math.round(document.querySelector('nav')?.getBoundingClientRect().height || 0),
    home: !!document.querySelector('.home'),
    rows: document.querySelectorAll('.home .index-row').length,
    coverCards: document.querySelectorAll('.cover-row .item').length,
    dailyCard: !!document.querySelector('.daily-recommend-card'),
    fmCard: !!document.querySelector('.fm'),
    titles: Array.from(document.querySelectorAll('.home .index-row > .title')).map(e => e.textContent)
  })`);
  expect(homeInfo.navHeight === 64, 'top navbar is 64px high');
  expect(homeInfo.home, 'home page rendered with upstream layout');
  expect(homeInfo.coverCards > 0, `cover rows loaded (${homeInfo.coverCards} cards)`);
  expect(homeInfo.dailyCard && homeInfo.fmCard, 'For You daily/FM cards rendered');
  expect(homeInfo.titles.join('|').includes('推荐歌单'), 'recommended playlist section present');
  await shot('01-home');

  // ---- Home playlist card click navigates to playlist ----
  console.log('playlist navigation');
  await evaluate(`document.querySelector('.cover-row .item .title a').click()`);
  await sleep(4500);
  const playlistPath = await evaluate(`location.pathname`);
  const playlistRows = await evaluate(`document.querySelectorAll('.track.playlist').length`);
  expect(/^\/playlist\/\d+$/.test(playlistPath), `playlist route opened (${playlistPath})`);
  expect(playlistRows > 0, `playlist tracks rendered (${playlistRows})`);

  // ---- Playlist detail + context menu ----
  await goto('/playlist/3778678', 4500);
  expect((await evaluate(`document.querySelector('.playlist-info .info .title')?.textContent`)) === '热歌榜', 'deep link renders playlist');
  await evaluate(`document.querySelector('.track.playlist').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, clientX: 320, clientY: 320 }))`);
  await sleep(400);
  const menuItems = await evaluate(`Array.from(document.querySelectorAll('.menu .item')).map(e => e.textContent)`);
  expect(menuItems.includes('播放') && menuItems.includes('添加到歌单'), 'track context menu opens with actions');
  await evaluate(`document.querySelector('.menu-backdrop')?.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }))`);
  await sleep(200);

  // ---- Search via navbar + playback + lyrics + next queue ----
  console.log('search & player');
  await goto('/', 2500);
  await evaluate(`(function(){
    const input = document.querySelector('nav .search-box input');
    input.value = '周杰伦';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
  })()`);
  await sleep(4500);
  expect((await evaluate(`location.pathname`)).startsWith('/search/'), 'navbar search updates route');
  const searchRows = await evaluate(`document.querySelectorAll('.track.tracklist').length`);
  expect(searchRows > 0, `search results rendered (${searchRows})`);
  await shot('03-search');

  await evaluate(`document.querySelector('.track.tracklist').dispatchEvent(new MouseEvent('dblclick', { bubbles: true }))`);
  await sleep(6500);
  const playInfo = await evaluate(`({
    bar: !!document.querySelector('.player'),
    title: document.querySelector('.player .track-info .name')?.textContent || '',
    playIcon: document.querySelector('.player .middle-control-buttons .play use')?.getAttribute('href') || '',
    toasts: Array.from(document.querySelectorAll('.toast')).map(t => t.textContent)
  })`);
  expect(playInfo.bar, 'bottom player bar appears after playback starts');
  expect(playInfo.title.length > 0, `player shows current track (${playInfo.title})`);
  expect(playInfo.playIcon.includes('pause'), `audio is playing (${playInfo.playIcon})`);
  expect(playInfo.toasts.length === 0, `no playback error toasts (${playInfo.toasts.join('; ')})`);
  await shot('04-playing');

  await evaluate(`document.querySelector('.player .lyrics-button')?.click()`);
  await sleep(1500);
  const lyrics = await evaluate(`({
    hidden: document.querySelector('.lyrics-page')?.classList.contains('lyrics-hidden'),
    lines: document.querySelectorAll('.lyrics-page .line').length,
    active: document.querySelectorAll('.lyrics-page .line.highlight').length,
    title: document.querySelector('.lyrics-page .controls .title')?.textContent || ''
  })`);
  expect(!lyrics.hidden, 'lyrics page slides up');
  expect(lyrics.lines > 2, `lyrics overlay shows lines (${lyrics.lines})`);
  expect(lyrics.active >= 1, 'active lyric line highlighted');
  expect(lyrics.title.length > 0, 'lyrics page shows current track info');
  await shot('05-lyrics');
  await evaluate(`document.querySelectorAll('.lyrics-page .close-button')[0]?.click()`);
  await sleep(500);

  await evaluate(`document.querySelector('.player .right-control-buttons .button-icon[title="播放列表"]')?.click()`);
  await sleep(1800);
  expect((await evaluate(`location.pathname`)) === '/next', 'player list button opens /next queue page');
  const nextRows = await evaluate(`document.querySelectorAll('.next-tracks .track').length`);
  expect(nextRows > 1, `next page lists current/upcoming tracks (${nextRows})`);
  await shot('06-queue');

  // ---- Explore ----
  console.log('explore');
  await goto('/explore', 4500);
  const exploreCards = await evaluate(`document.querySelectorAll('.explore-page .cover-row .item').length`);
  expect(exploreCards > 0, `explore playlists loaded (${exploreCards})`);
  await evaluate(`Array.from(document.querySelectorAll('.explore-page .button')).find(b => b.textContent.trim() === '排行榜')?.click()`);
  await sleep(4000);
  const topListText = await evaluate(`document.querySelector('.explore-page')?.innerText || ''`);
  expect(topListText.includes('飙升榜'), 'explore category switches to toplists');
  await shot('07-explore');

  // ---- Search type page ----
  console.log('search type');
  await goto('/search/%E5%91%A8%E6%9D%B0%E4%BC%A6/tracks', 4000);
  expect((await evaluate(`document.querySelector('.search-type-page h1')?.textContent || ''`)).includes('歌曲'), 'search type page renders');
  expect((await evaluate(`document.querySelectorAll('.search-type-page .track.playlist').length`)) > 0, 'search type tracks rendered');

  // ---- Album / Artist / New album ----
  console.log('album & artist');
  await goto('/album/18905', 4500);
  expect((await evaluate(`document.querySelector('.album-page .playlist-info .title')?.textContent`)) === '叶惠美', 'album detail rendered');
  expect((await evaluate(`document.querySelectorAll('.album-page .track.album').length`)) > 0, 'album tracks rendered');
  await shot('08-album');

  await goto('/artist/6452', 5000);
  expect((await evaluate(`document.querySelector('.artist-info .name')?.textContent`)) === '周杰伦', 'artist detail rendered');
  expect((await evaluate(`document.querySelectorAll('.artist-page .track').length`)) > 0, 'artist hot songs rendered');
  expect((await evaluate(`document.querySelectorAll('.artist-page .albums .cover-row .item').length`)) > 0, 'artist albums rendered');
  await shot('09-artist');

  await goto('/new-album', 3500);
  expect((await evaluate(`document.querySelectorAll('.newAlbum .cover-row .item').length`)) > 0, 'new album page rendered');

  // ---- Login QR ----
  console.log('login');
  await goto('/login', 2000);
  expect((await evaluate(`document.querySelectorAll('.login .card').length`)) === 2, 'login selector cards rendered');
  await goto('/login/account', 4500);
  const loginInfo = await evaluate(`({
    img: !!document.querySelector('.qr-code-container img'),
    src: document.querySelector('.qr-code-container img')?.src || '',
    status: document.querySelector('.qr-code-info')?.textContent || ''
  })`);
  expect(loginInfo.img && loginInfo.src.startsWith('data:image/png;base64'), 'QR image generated as data URL');
  expect(loginInfo.status.includes('扫码') || loginInfo.status.includes('等待'), `QR polling active (${loginInfo.status})`);
  await shot('10-login');

  // ---- Settings + appearance/theme color ----
  console.log('settings');
  await goto('/settings', 2500);
  expect((await evaluate(`document.querySelectorAll('.settings-page select').length`)) >= 6, 'settings selects rendered');
  await evaluate(`(function(){
    const selects = document.querySelectorAll('.settings-page select');
    const appearance = selects[1];
    appearance.value = 'light';
    appearance.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await sleep(500);
  expect((await evaluate(`document.body.getAttribute('data-theme')`)) === 'light', 'appearance switches to light');
  await evaluate(`(function(){
    const selects = document.querySelectorAll('.settings-page select');
    const appearance = selects[1];
    appearance.value = 'dark';
    appearance.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await sleep(400);
  expect((await evaluate(`document.body.getAttribute('data-theme')`)) === 'dark', 'appearance switches back to dark');
  await shot('11-settings-dark');
  await evaluate(`(function(){
    const selects = document.querySelectorAll('.settings-page select');
    const appearance = selects[1];
    appearance.value = 'light';
    appearance.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await sleep(300);

  // ---- Logged-out pages redirect to login (upstream route guards) ----
  console.log('library & daily');
  await goto('/library', 3000);
  expect((await evaluate(`location.pathname`)) === '/login', 'library redirects logged-out users to /login');
  await goto('/daily/songs', 3000);
  expect((await evaluate(`location.pathname`)) === '/login/account', 'daily songs redirects to /login/account');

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
