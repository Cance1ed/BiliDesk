(async () => {
  if (window.checkingPanel || !document.querySelector('h1')) return;
  window.checkingPanel = true;
  const api = window.bilidesk;
  const original = await api.bootstrap();
  const rows = () => document.querySelectorAll('.video-row');
  if (!rows().length || rows().length >= 60) return;
  if (original.playlist.length === 946) {
    // Do not switch playlists during the automatic startup playback check.
    if (!document.body.innerText.includes('946 个视频')) return;
    document.querySelector('nav button[aria-label="播放设置"]').click();
    await new Promise((r) => setTimeout(r, 180));
    if (document.querySelector('h1')?.textContent !== '播放设置') return;
    if (original.platform === 'win32') {
      const { enhancement, flowResolutionBelow, flowBelow, vsrBelow } = original.settings;
      const flow = enhancement === 'both' || enhancement === 'opticalFlow';
      const vsr = enhancement === 'both' || enhancement === 'rtxVsr';
      const selected = (label) => document.querySelector('select[aria-label="' + label + '"]')?.value;
      if (selected('倍帧分辨率门槛') !== (flow ? String(flowResolutionBelow) : undefined)) return;
      if (selected('倍帧帧率门槛') !== (flow ? String(flowBelow) : undefined)) return;
      if (selected('超分分辨率门槛') !== (vsr ? String(vsrBelow) : undefined)) return;
    }
    document.querySelector('nav button[aria-label="我的壁纸"]').click();
    await new Promise((r) => setTimeout(r, 180));
    if (!rows().length || document.querySelector('h1')?.textContent !== '我的壁纸') return;
  } else if (original.playlist.length > 60) {
    window.scrollTo(0, document.body.scrollHeight);
    await new Promise((r) => setTimeout(r, 160));
    const last = original.playlist.at(-1).id;
    if (rows()[rows().length - 1]?.dataset.videoId !== last) return;
    window.scrollTo(0, 0);
    await api.createPlaylist('内存测试副本', true);
    const copy = await api.bootstrap();
    if (copy.cloudSync.enabled || copy.activePlaylistId === original.activePlaylistId) return;
    const ids = copy.playlist.map((v) => v.id);
    await api.move(ids[0], ids[2], 'after', copy.activePlaylistId);
    await api.removeMany([ids[1], ids[2]], copy.activePlaylistId);
    if ((await api.bootstrap()).playlist.length !== ids.length - 2) return;
    await api.activatePlaylist(original.activePlaylistId);
    await api.deletePlaylist(copy.activePlaylistId);
    if ((await api.bootstrap()).playlist.length !== original.playlist.length) return;
  }
  window.ipc.postMessage(JSON.stringify({ id: 0, op: 'panelReady', args: [] }));
})();
