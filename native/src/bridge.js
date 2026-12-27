(() => {
  let sequence = 0,
    snapshot;
  const requests = new Map(),
    listeners = new Set();
  const send = (op, ...args) =>
    new Promise((resolve, reject) => {
      const id = ++sequence;
      requests.set(id, { resolve, reject });
      window.ipc.postMessage(JSON.stringify({ id, op, args }));
    });
  window.__bdReply = (id, value, error) => {
    const pending = requests.get(id);
    if (!pending) return;
    requests.delete(id);
    if (error) pending.reject(new Error(error));
    else pending.resolve(value);
  };
  window.__bdState = (value) => {
    // Rust adds the current playback and displays to the bootstrap reply.
    // Until then a patch is not a complete Snapshot and must not reach React.
    if (!snapshot) return;
    snapshot = { ...snapshot, ...value };
    for (const fn of listeners) fn(snapshot);
  };
  const api = {
    platform: navigator.platform.startsWith('Mac') ? 'darwin' : 'win32',
    bootstrap: async () => {
      snapshot = await send('bootstrap');
      return snapshot;
    },
    settings: async (value) => {
      const settings = await send('settings', value);
      window.__bdState({ settings });
      return snapshot;
    },
    onState: (fn) => {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
  };
  for (const name of [
    'createPlaylist',
    'activatePlaylist',
    'renamePlaylist',
    'deletePlaylist',
    'createFolder',
    'add',
    'remove',
    'removeMany',
    'move',
    'reorder',
    'qr',
    'poll',
    'logout',
    'folders',
    'collections',
    'collectionVideos',
    'configureCloudSync',
    'disableCloudSync',
    'syncCloud',
    'discoverSubscriptions',
    'subscribe',
    'updateSubscription',
    'unsubscribe',
    'syncSubscription',
    'favorites',
    'preview',
    'releasePreview',
    'start',
    'stop',
    'pause',
    'next',
    'openVideo',
  ])
    api[name] = (...args) => send(name, ...args);
  window.bilidesk = Object.freeze(api);
})();
