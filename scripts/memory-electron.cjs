// Run against the unmodified 0.6.5 package via its isolated startup-smoke hook.
const { app, BrowserWindow, session } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
exports.seed = async (store, scenario, Client) => {
  const bytes = fs.readFileSync(path.resolve(process.env.BILIDESK_FIXTURE));
  Client.prototype.stream = async () => ({ videoUrl: 'https://fixture.bilivideo.com/video', quality: 80 });
  session.fromPartition('bilidesk-media').fetch = async () =>
    new Response(bytes, { headers: { 'Content-Type': 'video/webm' } });
  await store.save({
    settings: {
      autoPlayOnLaunch: false,
      pauseOnBattery: false,
      pauseWhenDesktopHidden: false,
      showProgressBar: true,
    },
    playlist: Array.from({ length: 244 }, (_, i) => ({
      id: 'BV17x411w7KC:' + (i + 1),
      bvid: 'BV17x411w7KC',
      cid: i + 1,
      page: 1,
      title: 'Memory fixture ' + i,
      cover: '',
      duration: 1,
      owner: 'Test',
    })),
  });
};
exports.verify = async ({ getWindow, getPlayback }) => {
  const w = BrowserWindow.getAllWindows()[0];
  const invoke = (name) => w.webContents.executeJavaScript('window.bilidesk.' + name + '()');
  const stage = async (name) => {
    await delay(1500);
    console.log(
      'MEM ' +
        JSON.stringify({
          name,
          status: getPlayback().status,
          count: app.getAppMetrics().length,
          workingMiB: Math.round(app.getAppMetrics().reduce((n, x) => n + x.memory.workingSetSize, 0) / 1024),
        }),
    );
  };
  await stage('panel');
  const loop = async () => {
    for (let i = 0; i < 80; i++) {
      if (
        getWindow() &&
        (await getWindow().webContents.executeJavaScript(
          '(()=>{const v=document.querySelector("video"); if(v) v.loop=true; return v?.currentTime>.05})()',
        ))
      )
        return;
      await delay(50);
    }
    throw Error('no decoded frames');
  };
  await invoke('start');
  await loop();
  await stage('playing');
  for (let i = 0; i < 10; i++) {
    await invoke('next');
    await delay(100);
    await loop();
  }
  await stage('switched');
  await invoke('pause');
  await stage('paused');
  await invoke('stop');
  await stage('stopped');
};
