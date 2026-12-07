// Isolated startup scenarios: the application's normal startup code must initiate playback.
const { session } = require('electron');
const { BilibiliClient } = require('../electron/bilibili.cjs');
const assert = require('node:assert/strict');
async function seed(store, scenario, Client = BilibiliClient) {
  if (!['enabled', 'disabled', 'empty', 'shuffle'].includes(scenario))
    throw new Error('Unknown startup scenario');
  if (scenario === 'shuffle') {
    const bytes = await require('node:fs/promises').readFile(
      require('node:path').join(process.cwd(), 'tests/fixtures/landscape.webm'),
    );
    Client.prototype.stream = async () => ({
      videoUrl: 'https://fixture.bilivideo.com/video',
      quality: 80,
    });
    session.fromPartition('bilidesk-media').fetch = async () =>
      new Response(bytes, { headers: { 'Content-Type': 'video/webm' } });
    // Fixed entropy makes this an exact regression check instead of a flaky probabilistic assertion.
    Math.random = () => 0.8;
    await store.save({
      settings: { mode: 'shuffle', pauseOnBattery: false, pauseWhenDesktopHidden: false },
      playlist: Array.from({ length: 5 }, (_, i) => ({
        id: `BV17x411w7KC:${i + 1}`,
        bvid: 'BV17x411w7KC',
        cid: i + 1,
        page: 1,
        title: `Startup fixture ${i + 1}`,
        cover: '',
        duration: 5,
        owner: 'BiliDesk test',
      })),
    });
    return;
  }
  const client = new Client((url, options) => session.fromPartition('startup-smoke').fetch(url, options));
  const playlist = scenario === 'empty' ? [] : [await client.resolve('av170001')];
  // Omit the setting in enabled mode to exercise upgrade migration, not just a fresh explicit true.
  await store.save({
    settings: {
      pauseOnBattery: false,
      pauseWhenDesktopHidden: false,
      ...(scenario === 'disabled' ? { autoPlayOnLaunch: false } : {}),
    },
    playlist,
  });
}
async function verify({ scenario, getWindow, getPlayback, store }) {
  const saved = await store.load();
  assert.equal(saved.settings.autoPlayOnLaunch, scenario !== 'disabled');
  if (!['enabled', 'shuffle'].includes(scenario)) {
    await new Promise((resolve) => setTimeout(resolve, 1000));
    assert.equal(getPlayback().status, 'stopped');
    assert.ok(!getWindow());
    console.log('BILIDESK_STARTUP ' + JSON.stringify({ scenario, started: false, noWallpaperWindow: true }));
    return;
  }
  let frames;
  const minimumTime = scenario === 'shuffle' ? 0.5 : 2;
  for (let i = 0; i < 150; i++) {
    await new Promise((resolve) => setTimeout(resolve, 200));
    if (getPlayback().status === 'error') throw new Error(getPlayback().error);
    if (getWindow() && getPlayback().status === 'playing') {
      frames = await getWindow().webContents.executeJavaScript(
        `(()=>{const v=document.querySelector('video');return v?{time:v.currentTime,frames:v.getVideoPlaybackQuality().totalVideoFrames}:null;})()`,
      );
      if (frames?.time > minimumTime && frames.frames > 5) break;
    }
  }
  assert.ok(
    frames?.time > minimumTime && frames.frames > 5,
    'Startup did not produce advancing video without manual start',
  );
  const expectedIndex = scenario === 'shuffle' ? 4 : 0;
  assert.equal(getPlayback().currentId, saved.playlist[expectedIndex].id);
  console.log(
    'BILIDESK_STARTUP ' +
      JSON.stringify({ scenario, started: true, selectedIndex: expectedIndex, ...frames }),
  );
}
module.exports = { seed, verify };
