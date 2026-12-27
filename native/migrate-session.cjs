// Only run by Setup for an Electron-only installation. Use Electron's own
// safeStorage and a private stdin pipe. Never place a session in argv or a file.
const { app, safeStorage } = require('electron');
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');
const root = app.getPath('appData');
const profile = path.join(root, 'BiliDesk');
const current = path.join(root, 'BiliDesk Native');
app.setPath('userData', profile);
app.disableHardwareAcceleration();
app.whenReady().then(async () => {
  if (['library.json', 'account.enc'].some(name => fs.existsSync(path.join(current, name)))) return;
  const file = path.join(profile, 'account.enc');
  if (!fs.existsSync(file)) return;
  const { result } = await safeStorage.decryptStringAsync(fs.readFileSync(file));
  const child = spawnSync(path.resolve(__dirname, '../../../BiliDesk.exe'), ['--import-session'], {
    input: result, windowsHide: true, timeout: 15000, stdio: ['pipe','ignore','ignore'],
  });
  if (child.status !== 0) throw new Error('Session import unavailable');
}).then(() => app.exit(0), () => app.exit(1));
