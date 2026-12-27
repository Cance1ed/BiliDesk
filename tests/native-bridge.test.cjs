const test = require('node:test');
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const { join } = require('node:path');
const { runInNewContext } = require('node:vm');

test('native panel never publishes a partial snapshot during autoplay or tray reopen', async () => {
  const script = readFileSync(join(__dirname, '../native/src/bridge.js'), 'utf8');
  const sent = [];
  const window = { ipc: { postMessage: (s) => sent.push(JSON.parse(s)) } };
  runInNewContext(script, { window, navigator: { platform: 'Win32' } });
  const updates = [];
  const api = window.bilidesk;
  const ready = api.bootstrap();
  api.onState((state) => updates.push(state));
  window.__bdState({ playback: { status: 'loading' } });
  window.__bdState({ displays: [] });
  assert.equal(updates.length, 0, 'React received a snapshot without settings or playlist');
  const first = {
    settings: { volume: 8 },
    playlist: [{ id: 'one' }],
    playback: { status: 'playing' },
    displays: [{ id: 'primary' }],
  };
  window.__bdReply(sent[0].id, first, null);
  assert.equal((await ready).playback.status, 'playing');
  window.__bdState({ playback: { status: 'paused' } });
  assert.equal(updates.length, 1);
  assert.equal(updates[0].settings.volume, 8);
  assert.equal(updates[0].playlist[0].id, 'one');
  assert.equal(updates[0].playback.status, 'paused');
  assert.equal(updates[0].displays[0].id, 'primary');
  const changed = api.settings({ volume: 20 });
  window.__bdState({ playback: { status: 'playing' } });
  window.__bdReply(sent[1].id, { volume: 20 }, null);
  const result = await changed;
  assert.equal(result.settings.volume, 20);
  assert.equal(result.playback.status, 'playing');
  assert.equal(result.playlist, first.playlist, 'settings must not replace the playlist');
});
