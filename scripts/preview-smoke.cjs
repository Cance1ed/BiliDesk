const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');

// Exercise the actual Electron UI, IPC, media protocol and decoder with isolated smoke data.
module.exports = async function checkPreview({ mainWindow, library, bili, mediaSession, emit, getPlayback }) {
  if (process.env.BILIDESK_QA_DIR) mainWindow.showInactive();
  const execute = (code) => mainWindow.webContents.executeJavaScript(code);
  const wait = async (predicate, label) => {
    for (let i = 0; i < 100; i++) {
      const result = await predicate();
      if (result) return result;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    console.log(
      'PREVIEW_DIAGNOSTIC',
      await execute(`({errors:window.previewErrors,notice:document.querySelector('.toast')?.textContent})`),
    );
    throw new Error('Playback smoke timed out: ' + label);
  };
  const screenshot = async (name) => {
    if (!process.env.BILIDESK_QA_DIR) return;
    await fs.mkdir(process.env.BILIDESK_QA_DIR, { recursive: true });
    await fs.writeFile(
      path.join(process.env.BILIDESK_QA_DIR, name + '.png'),
      (await mainWindow.webContents.capturePage()).toPNG(),
    );
  };
  const bytes = await fs.readFile(path.join(process.cwd(), 'tests/fixtures/landscape.webm'));
  library.playlist = Array.from({ length: 5 }, (_, i) => ({
    id: `BV17x411w7KC:${i + 1}`,
    bvid: 'BV17x411w7KC',
    cid: i + 1,
    page: 1,
    title: `播放回归测试 ${i + 1}`,
    cover: './alpine.png',
    duration: 5,
    owner: 'BiliDesk test',
  }));
  Object.assign(library.settings, {
    volume: 0,
    quality: 120,
    mode: 'shuffle',
    pauseOnBattery: false,
    pauseWhenDesktopHidden: false,
  });
  const primary = 'https://primary.bilivideo.com/video';
  const backup = 'https://backup.bilivideo.com/video';
  const fetched = [];
  let broken = false;
  const live = !!process.env.BILIDESK_PREVIEW_VIDEO;
  if (live) {
    library.playlist = [await bili.resolve(process.env.BILIDESK_PREVIEW_VIDEO)];
    const fetch = mediaSession.fetch.bind(mediaSession);
    mediaSession.fetch = async (url, options) => {
      const response = await fetch(url, options);
      fetched.push({ host: new URL(url).host, status: response.status });
      return response;
    };
  } else {
    bili.stream = async () => ({ videoUrl: primary, videoUrls: [primary, backup], quality: 80 });
    mediaSession.fetch = async (url) => {
      fetched.push(url);
      if (url === primary) return new Response(null, { status: 403 });
      return new Response(broken ? 'invalid media bytes' : bytes, {
        headers: { 'Content-Type': 'video/webm' },
      });
    };
  }
  const consoleErrors = [];
  mainWindow.webContents.on('console-message', (event) => {
    if (event.level === 'error') consoleErrors.push(event.message);
  });
  await execute(`window.previewErrors=[];const originalPlay=HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play=function(){return originalPlay.call(this).catch(e=>{
      window.previewErrors.push({name:e.name,message:e.message,kind:this.tagName});throw e;
    });};document.addEventListener('error',e=>{if(e.target instanceof HTMLMediaElement)
      window.previewErrors.push({code:e.target.error?.code,message:e.target.error?.message});},true);`);
  emit();
  await wait(() => execute(`!!document.querySelector('.preview-play')`), 'preview button');
  const identity = await execute(
    `({title:document.title,url:location.href,heading:document.querySelector('h1')?.textContent,overlay:!!document.querySelector('vite-error-overlay')})`,
  );
  assert.match(identity.title, /BiliDesk/);
  assert.equal(identity.heading, '我的壁纸');
  assert.equal(identity.overlay, false);
  await execute(`document.querySelector('.preview-play').click()`);
  const frames = await wait(
    () =>
      execute(`(()=>{const v=document.querySelector('.preview-frame video');return v&&v.currentTime>${live ? 2 : 0.5}&&v.getVideoPlaybackQuality().totalVideoFrames>5?{
    time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames,audioReady:document.querySelector('audio')?.readyState}:null;})()`),
    'decoded preview',
  );
  assert.deepEqual(await execute('window.previewErrors'), []);
  assert.deepEqual(consoleErrors, []);
  await screenshot(live ? 'preview-live' : 'preview-fallback');
  console.log('BILIDESK_PREVIEW', JSON.stringify({ live, identity, ...frames, fetched }));
  if (live) return;
  assert.ok(fetched.includes(primary) && fetched.includes(backup), 'Backup was not requested');

  await execute(
    `Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='关闭预览').click()`,
  );
  broken = true;
  await wait(() => execute(`!!document.querySelector('.preview-play')`), 'close preview');
  await execute(`document.querySelector('.preview-play').click()`);
  const errorText = await wait(
    () => execute(`document.querySelector('.toast-error')?.textContent`),
    'media error notice',
  );
  assert.match(errorText, /源不可用|解码失败/);
  assert.doesNotMatch(errorText, /重新登录|检查网络/);
  assert.ok(
    await execute(`!!document.querySelector('.preview-play')`),
    'Failed preview should return to cover',
  );
  await screenshot('preview-error');
  broken = false;
  await execute(`document.querySelector('.preview-play').click()`);
  await wait(
    () => execute(`document.querySelector('.preview-frame video')?.currentTime>.2`),
    'retry preview',
  );
  await execute(
    `Array.from(document.querySelectorAll('button')).find(b=>b.textContent==='关闭预览').click()`,
  );

  const originalRandom = Math.random;
  try {
    Math.random = () => 0.8;
    await wait(
      () => execute(`!document.querySelector('.wallpaper-actions .primary')?.disabled`),
      'start button',
    );
    await execute(`document.querySelector('.wallpaper-actions .primary').click()`);
    await wait(() => getPlayback().status === 'playing', 'random start');
    assert.equal(getPlayback().currentId, library.playlist[4].id, 'Main start button forced the first video');
    await execute(`window.bilidesk.stop()`);
    await wait(
      () => execute(`!document.querySelector('.wallpaper-actions .primary')?.disabled`),
      'restart button',
    );
    Math.random = () => 0.3;
    await execute(`document.querySelector('.wallpaper-actions .primary').click()`);
    await wait(() => getPlayback().status === 'playing', 'random restart');
    assert.equal(getPlayback().currentId, library.playlist[1].id);
    await execute(`window.bilidesk.next()`);
    await wait(() => getPlayback().status === 'playing', 'random next');
    assert.equal(getPlayback().currentId, library.playlist[3].id);
    await execute(`document.querySelector('.row-actions button[title="点播并设为壁纸"]').click()`);
    await wait(
      () => getPlayback().status === 'playing' && getPlayback().currentId === library.playlist[0].id,
      'explicit selection',
    );

    Math.random = () => 0.8;
    const stream = bili.stream;
    const attempts = [];
    bili.stream = async (video, quality) => {
      attempts.push(video.id);
      if (video.id === library.playlist[4].id) throw new Error('Unavailable fixture');
      return stream(video, quality);
    };
    await execute(`window.bilidesk.next()`);
    await wait(() => getPlayback().status === 'playing', 'skip unavailable video');
    assert.deepEqual(attempts, [library.playlist[4].id, library.playlist[3].id]);
    await execute(`window.bilidesk.stop()`);
  } finally {
    Math.random = originalRandom;
  }
  console.log(
    'BILIDESK_PLAYBACK_REGRESSION',
    JSON.stringify({
      fallback: true,
      specificError: errorText,
      retry: true,
      randomStart: true,
      randomRestart: true,
      randomNext: true,
      explicitSelection: true,
      randomFailureSkip: true,
    }),
  );
};
