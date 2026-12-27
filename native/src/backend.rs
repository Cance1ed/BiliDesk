use crate::{
    bili::{arr, parse_link, Bili, Sources},
    library::*,
    media::{owned, Media},
    platform, Event, Proxy,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value as V};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

pub struct Request {
    pub window: u64,
    pub seq: u64,
    pub op: String,
    pub args: V,
}
impl Request {
    pub fn internal(op: &str, args: V) -> Self {
        Self {
            window: 0,
            seq: 0,
            op: op.into(),
            args,
        }
    }
}

struct Job {
    folder: u64,
    owner: u64,
    cloud: bool,
    page: u64,
    remote: HashSet<String>,
    queue: VecDeque<String>,
    due: u64,
}
impl Job {
    fn new(folder: u64, owner: u64, cloud: bool) -> Self {
        Self {
            folder,
            owner,
            cloud,
            page: 1,
            remote: Default::default(),
            queue: Default::default(),
            due: 0,
        }
    }
}
pub struct Backend {
    pub dir: PathBuf,
    pub lib: Library,
    pub proxy: Proxy,
    pub media: Media,
    pub bench: Option<PathBuf>,
    bili: Bili,
    profile: V,
    warning: String,
    job: Option<Job>,
    cloud_due: u64,
    sub_due: u64,
    visible: bool,
    dirty: bool,
}
fn interval(v: &V) -> Result<u64> {
    let n = num(v)?;
    ensure!(matches!(n, 15 | 60 | 360 | 1440), "无效同步间隔");
    Ok(n)
}
fn page(v: &V) -> Result<u64> {
    let n = num(v)?;
    ensure!(n <= 1000, "无效页码");
    Ok(n)
}
impl Backend {
    pub fn new(
        dir: PathBuf,
        lib: Library,
        proxy: Proxy,
        bench: Option<PathBuf>,
        isolated: bool,
    ) -> Result<Self> {
        let saved = if !isolated {
            platform::auth(&dir, None).unwrap_or_default()
        } else {
            String::new()
        };
        Ok(Self {
            dir,
            lib,
            proxy,
            media: Media::new()?,
            bench,
            bili: Bili::new(&saved)?,
            profile: V::Null,
            warning: String::new(),
            job: None,
            cloud_due: now() + 5000,
            sub_due: now() + 5000,
            visible: false,
            dirty: true,
        })
    }
    fn user(&self) -> Result<u64> {
        num(&self.profile["mid"]).context("请先登录 Bilibili")
    }
    fn verify(&mut self) -> Result<u64> {
        let mid = self.user()?;
        ensure!(
            self.bili.profile()?["mid"] == mid,
            "登录状态已变化，请重新登录"
        );
        Ok(mid)
    }
    fn snapshot(&self) -> V {
        let mut s = self.lib.snapshot();
        s["profile"] = self.profile.clone();
        s["accountWarning"] = json!(self.warning);
        s
    }
    fn changed(&mut self) -> Result<()> {
        self.lib.save(&self.dir)?;
        self.dirty = true;
        Ok(())
    }
    fn notify(&mut self) {
        if self.dirty && self.visible {
            let _ = self.proxy.send_event(Event::State(self.snapshot()));
            self.dirty = false
        }
    }
    fn subscription(&mut self, id: u64) -> Result<&mut Subscription> {
        self.lib
            .active_mut()
            .subscriptions
            .iter_mut()
            .find(|s| s.folder_id == id)
            .context("订阅不存在")
    }
    fn begin(&mut self, cloud: bool, folder: u64) -> Result<()> {
        ensure!(self.job.is_none(), "正在同步，请稍后再试");
        let owner = if cloud {
            let mid = self.verify()?;
            let c = &mut self.lib.active_mut().cloud_sync;
            ensure!(
                c.folder_id == folder && folder > 0 && mid == c.owner_mid,
                "请选择当前账号的收藏夹"
            );
            c.syncing = true;
            c.added_last = 0;
            c.last_error.clear();
            self.cloud_due = now() + 3600000;
            mid
        } else {
            let s = self.subscription(folder)?;
            ensure!(s.enabled, "订阅已暂停");
            s.syncing = true;
            s.last_attempt_at = now();
            s.added_last = 0;
            s.last_error.clear();
            s.owner_mid
        };
        self.job = Some(Job::new(folder, owner, cloud));
        self.dirty = true;
        Ok(())
    }
    fn finish(&mut self, job: Job, error: Option<String>) {
        if job.cloud {
            let c = &mut self.lib.active_mut().cloud_sync;
            c.syncing = false;
            if let Some(e) = error {
                c.last_error = e
            } else {
                c.last_sync_at = now()
            }
        } else if let Ok(s) = self.subscription(job.folder) {
            s.syncing = false;
            if let Some(e) = error {
                s.last_error = e
            } else {
                s.last_sync_at = now();
                s.video_count = job.remote.len()
            }
            if s.added_last > 0 {
                self.cloud_due = now() + 5000
            }
        }
        if let Err(e) = self.changed() {
            self.warning = e.to_string();
            self.dirty = true
        }
    }
    fn cancel(&mut self) {
        if let Some(j) = self.job.take() {
            self.finish(j, Some("同步已停止".into()))
        }
    }
    // One request per step, allowing playlist switches, logout and cancellation between writes.
    fn step(&mut self, j: &mut Job) -> Result<bool> {
        if j.page > 0 {
            let d = self.bili.favorites(j.folder, j.page)?;
            if j.page == 1 {
                owned(&d["info"], j.owner, j.folder)?;
            }
            for v in arr(&d["videos"]) {
                let b = text(&v["bvid"])?;
                if valid_bv(b) && j.remote.insert(b.into()) && !j.cloud {
                    j.queue.push_back(b.into())
                }
            }
            if d["hasMore"] == true {
                ensure!(j.page < 500, "收藏夹超出 10000 项");
                j.page += 1;
                return Ok(false);
            }
            j.page = 0;
            if j.cloud {
                let mut seen = HashSet::new();
                for v in &self.lib.active().playlist {
                    let b = text(&v["bvid"])?;
                    if !j.remote.contains(b) && seen.insert(b) {
                        j.queue.push_back(b.into())
                    }
                }
            } else {
                let known = &self.subscription(j.folder)?.known_bvids;
                let seen: HashSet<_> = known.iter().collect();
                j.queue.retain(|b| !seen.contains(b));
            }
            return Ok(false);
        }
        let Some(b) = j.queue.pop_front() else {
            return Ok(true);
        };
        if j.cloud {
            let c = &self.lib.active().cloud_sync;
            ensure!(
                self.user()? == j.owner && c.owner_mid == j.owner && c.folder_id == j.folder,
                "同步目标已更改"
            );
            let Some(v) = self.lib.active().playlist.iter().find(|v| v["bvid"] == b) else {
                return Ok(false);
            };
            let aid = match num(&v["aid"]) {
                Ok(id) => id,
                Err(_) => num(&self.bili.resolve(&b)?["aid"])?,
            };
            self.bili.post(
                "/x/v3/fav/resource/deal",
                json!({"rid":aid,"type":2,"add_media_ids":j.folder,"platform":"web"}),
            )?;
            self.lib.active_mut().cloud_sync.added_last += 1;
        } else {
            if !self
                .lib
                .active()
                .playlist
                .iter()
                .any(|v| v["bvid"] == b && v["page"] == 1)
            {
                ensure!(self.lib.active().playlist.len() < 1000, "列表已满");
                let v = self.bili.resolve(&b)?;
                if self.lib.video(&v["id"]).is_err() {
                    self.lib.active_mut().playlist.push(v);
                    self.subscription(j.folder)?.added_last += 1
                }
            }
            let known = &mut self.subscription(j.folder)?.known_bvids;
            if known.len() < 10000 {
                known.push(b)
            }
        }
        if j.queue.len().is_multiple_of(10) {
            self.changed()?
        }
        Ok(j.queue.is_empty())
    }
    fn tick(&mut self) {
        if self.bench.is_some() {
            return;
        }
        if let Some(mut j) = self.job.take() {
            if now() < j.due {
                self.job = Some(j);
                return;
            }
            match self.step(&mut j) {
                Ok(false) => {
                    j.due = now() + if j.cloud && j.page == 0 { 500 } else { 150 };
                    self.job = Some(j)
                }
                Ok(true) => self.finish(j, None),
                Err(e) => self.finish(j, Some(e.to_string())),
            }
        } else if now() >= self.sub_due {
            self.sub_due = now() + 5000;
            if let Some(s) = self.lib.active().subscriptions.iter().find(|s| {
                s.enabled
                    && now().saturating_sub(s.last_attempt_at)
                        >= s.interval_minutes.saturating_mul(60000)
            }) {
                let _ = self.begin(false, s.folder_id);
            }
        } else if now() >= self.cloud_due {
            self.cloud_due = now() + 3600000;
            let c = &self.lib.active().cloud_sync;
            if c.enabled && self.user().ok() == Some(c.owner_mid) {
                if let Err(e) = self.begin(true, c.folder_id) {
                    self.lib.active_mut().cloud_sync.last_error = e.to_string();
                    self.dirty = true
                }
            }
        }
    }
    fn streams(&mut self, v: &V, group: &'static str) -> Result<V> {
        if let Some(f) = &self.bench {
            return Ok(json!({"video":f,"audio":null,"quality":80}));
        }
        let src: Sources = self.bili.streams(v, self.lib.settings.quality)?;
        Ok(self.media.issue(src, group))
    }
    fn exec(&mut self, op: &str, a: &V) -> Result<V> {
        match op {
            "bootstrap" => {
                self.visible = true;
                self.dirty = false;
                return Ok(self.snapshot());
            }
            "closed" => {
                self.visible = false;
                self.media.clear("preview")
            }
            "releasePreview" => self.media.clear("preview"),
            "releaseWall" => self.media.clear("wallpaper"),
            "preview" => {
                let v = self.lib.video(&a[0])?.clone();
                return self.streams(&v, "preview");
            }
            "openVideo" => {
                let v = self.lib.video(&a[0])?;
                open::that(format!(
                    "https://www.bilibili.com/video/{}/?p={}",
                    text(&v["bvid"])?,
                    v["page"].as_u64().unwrap_or(1)
                ))?;
            }
            "settings" => {
                let s: Settings = serde_json::from_value(a[0].clone())?;
                s.check()?;
                if self.lib.settings == s {
                    return Ok(json!(s));
                }
                if self.lib.settings.launch_at_login != s.launch_at_login && self.bench.is_none() {
                    platform::login(s.launch_at_login)?
                }
                let old = std::mem::replace(&mut self.lib.settings, s.clone());
                if let Err(error) = self.lib.save(&self.dir) {
                    self.lib.settings = old;
                    return Err(error);
                }
                let _ = self.proxy.send_event(Event::Settings(s.clone()));
                return Ok(json!(s));
            }
            "createPlaylist" | "activatePlaylist" | "renamePlaylist" | "deletePlaylist"
            | "remove" | "removeMany" | "move" | "reorder" => {
                if matches!(op, "createPlaylist" | "activatePlaylist" | "deletePlaylist") {
                    self.cancel()
                }
                let old = self.lib.active_playlist_id.clone();
                self.lib.edit(op, a)?;
                if let Err(e) = self.changed() {
                    self.lib = Library::load(&self.dir)?;
                    self.dirty = true;
                    return Err(e);
                }
                if old != self.lib.active_playlist_id {
                    self.media.clear("preview");
                    let _ = self.proxy.send_event(Event::Stop);
                    self.sub_due = 0;
                    self.cloud_due = now() + 5000
                }
                if matches!(op, "remove" | "removeMany") {
                    let _ = self.proxy.send_event(Event::Removed(if op == "remove" {
                        json!([a[0]])
                    } else {
                        a[0].clone()
                    }));
                }
            }
            "qr" => return self.bili.qr(),
            "poll" => {
                let code = self.bili.poll(text(&a[0])?)?;
                if code == 0 {
                    self.cancel();
                    self.profile = self.bili.profile()?;
                    self.user()?;
                    self.warning.clear();
                    if let Err(e) = platform::auth(&self.dir, Some(&self.bili.cookies())) {
                        self.warning = format!("登录仅本次有效：{e}")
                    }
                    self.dirty = true;
                    self.cloud_due = now() + 5000
                }
                return Ok(json!({"code":code}));
            }
            "logout" => {
                self.cancel();
                self.profile = V::Null;
                self.warning.clear();
                self.bili = Bili::new("")?;
                self.media.clear("preview");
                let _ = self.proxy.send_event(Event::Stop);
                for p in &mut self.lib.playlists {
                    p.cloud_sync.enabled = false
                }
                self.changed()?;
                platform::auth(&self.dir, Some(""))?;
            }
            "folders" => return self.bili.folders(self.user()?),
            "favorites" => {
                self.user()?;
                return self.bili.favorites(num(&a[0])?, page(&a[1])?);
            }
            "collections" => return self.bili.collections(self.user()?, page(&a[0])?),
            "collectionVideos" => return self.bili.season(num(&a[0])?, num(&a[1])?, page(&a[2])?),
            "createFolder" => {
                self.lib.guard(&a[1])?;
                let mid = self.verify()?;
                let title = text(&a[0]["title"])?.trim();
                ensure!(
                    (1..=20).contains(&title.encode_utf16().count()),
                    "名称需为 1–20 个字符"
                );
                ensure!(
                    !arr(&self.bili.folders(mid)?)
                        .iter()
                        .any(|v| v["title"].as_str().is_some_and(|s| s.trim() == title)),
                    "同名收藏夹已存在"
                );
                let d = self
                    .bili
                    .post(
                        "/x/v3/fav/folder/add",
                        json!({"title":title,"privacy":u8::from(flag(&a[0]["private"])?) }),
                    )
                    .context("新建结果未确认，请刷新收藏夹后再试")?;
                ensure!(
                    d["mid"].as_u64().or(d["upper"]["mid"].as_u64()) == Some(mid),
                    "新建收藏夹归属不匹配"
                );
                return Ok(json!({"id":num(&d["id"])?,"title":title,"count":0}));
            }
            "configureCloudSync" => {
                self.lib.guard(&a[1])?;
                let owner = self.verify()?;
                let folder = num(&a[0]["folderId"])?;
                let enabled = flag(&a[0]["enabled"])?;
                let info = &self.bili.favorites(folder, 1)?["info"];
                owned(info, owner, folder)?;
                self.cancel();
                self.lib.active_mut().cloud_sync = Sync {
                    owner_mid: owner,
                    folder_id: folder,
                    title: text(&info["title"])?.into(),
                    enabled,
                    ..Default::default()
                };
                self.cloud_due = now() + 5000;
                self.changed()?
            }
            "disableCloudSync" => {
                self.lib.guard(&a[0])?;
                if self.job.as_ref().is_some_and(|j| j.cloud) {
                    self.cancel()
                }
                self.lib.active_mut().cloud_sync.enabled = false;
                self.changed()?
            }
            "syncCloud" => {
                self.lib.guard(&a[0])?;
                self.begin(true, self.lib.active().cloud_sync.folder_id)?;
            }
            "discoverSubscriptions" => {
                let input = text(&a[0])?.trim();
                let (owner, folder) = if let Ok(n) = input.parse::<u64>() {
                    (n, None)
                } else {
                    let u = parse_link(input)?;
                    ensure!(
                        u.host_str() == Some("space.bilibili.com"),
                        "请输入 UID 或空间链接"
                    );
                    let owner = u
                        .path()
                        .trim_matches('/')
                        .split('/')
                        .next()
                        .unwrap_or("")
                        .parse::<u64>()?;
                    let folder = u
                        .query_pairs()
                        .find(|p| p.0 == "fid")
                        .map(|p| p.1.parse::<u64>())
                        .transpose()?;
                    (owner, folder)
                };
                ensure!(owner > 0, "UID 无效");
                if let Some(f) = folder {
                    let info = &self.bili.favorites(f, 1)?["info"];
                    owned(info, owner, f)?;
                    return Ok(
                        json!({"ownerMid":owner,"ownerName":info["ownerName"],"selectedFolderId":f,"folders":[info]}),
                    );
                }
                return Ok(
                    json!({"ownerMid":owner,"ownerName":"","selectedFolderId":0,"folders":self.bili.folders(owner)?}),
                );
            }
            "subscribe" => {
                let x = &a[0];
                let f = num(&x["folderId"])?;
                let mid = num(&x["ownerMid"])?;
                ensure!(
                    self.lib.active().subscriptions.len() < 20 && self.subscription(f).is_err(),
                    "已订阅或超过订阅上限"
                );
                let info = &self.bili.favorites(f, 1)?["info"];
                owned(info, mid, f)?;
                self.lib.active_mut().subscriptions.push(Subscription {
                    id: f.to_string(),
                    folder_id: f,
                    owner_mid: mid,
                    title: text(&info["title"])?.into(),
                    owner_name: text(&info["ownerName"])?.into(),
                    enabled: true,
                    interval_minutes: interval(&x["intervalMinutes"])?,
                    ..Default::default()
                });
                self.changed()?;
                self.sub_due = 0;
                return Ok(json!(f.to_string()));
            }
            "unsubscribe" | "updateSubscription" | "syncSubscription" => {
                let f = text(&a[0])?.parse::<u64>()?;
                if op == "syncSubscription" {
                    self.begin(false, f)?
                } else {
                    if self.job.as_ref().is_some_and(|j| !j.cloud && j.folder == f) {
                        self.cancel()
                    }
                    if op == "unsubscribe" {
                        self.lib
                            .active_mut()
                            .subscriptions
                            .retain(|s| s.folder_id != f)
                    } else {
                        let s = self.subscription(f)?;
                        s.interval_minutes = interval(&a[1]["intervalMinutes"])?;
                        s.enabled = flag(&a[1]["enabled"])?
                    }
                    self.changed()?
                }
            }
            _ => bail!("不支持的操作"),
        }
        Ok(V::Null)
    }
    fn select(&mut self, a: &V) -> Result<(V, V)> {
        let list = &self.lib.active().playlist;
        let v = if a[0].is_string() {
            self.lib.video(&a[0])?
        } else {
            let old = list.iter().position(|v| v["id"] == a[1]);
            let i = next(list.len(), old, &self.lib.settings.mode).context("请先添加视频")?;
            (0..list.len())
                .map(|k| &list[(i + k) % list.len()])
                .find(|v| !arr(&a[2]).contains(&v["id"]))
                .context("所有视频均无法播放")?
        }
        .clone();
        let mut stream = match self.streams(&v, "wallpaper") {
            Ok(s) => s,
            Err(error) if a[0].is_null() && self.lib.settings.mode != "single" => {
                if arr(&a[2]).len() + 1 >= self.lib.active().playlist.len() {
                    return Err(error);
                }
                return Ok((v["id"].clone(), json!({"failure":error.to_string()})));
            }
            Err(error) => return Err(error),
        };
        #[cfg(windows)]
        if self.lib.settings.enhancement != Enhancement::Off {
            platform::complete_source(&mut stream);
        }
        Ok((v["id"].clone(), stream))
    }
    pub fn run(mut self, rx: Receiver<Request>) {
        if self.bench.is_none() && !self.bili.cookies().is_empty() {
            match self.bili.profile() {
                Ok(v) => self.profile = v,
                Err(e) => self.warning = e.to_string(),
            }
        }
        let mut batch: Option<Batch> = None;
        loop {
            // User commands wake the channel immediately. Idle workers can sleep
            // until a subscription or sync operation is actually due.
            let timeout = if batch.is_some() {
                1
            } else if let Some(job) = &self.job {
                job.due.saturating_sub(now()).min(500)
            } else if self.bench.is_some() {
                60_000
            } else {
                self.sub_due
                    .min(self.cloud_due)
                    .saturating_sub(now())
                    .min(5000)
            };
            match rx.recv_timeout(Duration::from_millis(timeout)) {
                Ok(r) if r.op == "load" => {
                    let result = self.select(&r.args).map_err(|e| e.to_string());
                    let _ = self.proxy.send_event(Event::Loaded(r.seq, result));
                }
                Ok(r) => {
                    let result = if batch.is_some()
                        && matches!(
                            r.op.as_str(),
                            "createPlaylist" | "activatePlaylist" | "deletePlaylist"
                        ) {
                        Err(anyhow::anyhow!("正在导入，请稍后切换播放列表"))
                    } else if r.op == "add" {
                        match Batch::new(&self.lib, &r.args, batch.is_some()) {
                            Ok(b) => {
                                batch = Some(Batch {
                                    window: r.window,
                                    seq: r.seq,
                                    ..b
                                });
                                continue;
                            }
                            Err(e) => Err(e),
                        }
                    } else {
                        self.exec(&r.op, &r.args)
                    };
                    self.notify();
                    if r.window != 0 {
                        let _ = self.proxy.send_event(Event::Reply(
                            r.window,
                            r.seq,
                            result.map_err(|e| e.to_string()),
                        ));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if let Some(mut b) = batch.take() {
                match b.step(&mut self) {
                    Ok(None) => batch = Some(b),
                    result => {
                        self.notify();
                        let _ = self.proxy.send_event(Event::Reply(
                            b.window,
                            b.seq,
                            result
                                .map(|v| v.unwrap_or_default())
                                .map_err(|e| e.to_string()),
                        ));
                    }
                }
            } else {
                self.tick()
            }
            self.notify();
        }
    }
}
struct Batch {
    window: u64,
    seq: u64,
    list: String,
    items: VecDeque<String>,
    added: usize,
    duplicates: usize,
    errors: Vec<V>,
}
impl Batch {
    fn new(lib: &Library, a: &V, busy: bool) -> Result<Self> {
        ensure!(!busy, "上一批仍在解析");
        lib.guard(&a[1])?;
        let input = text(&a[0])?;
        ensure!(input.len() <= 90000, "输入过长");
        let items: VecDeque<_> = input
            .split(|c: char| c.is_whitespace() || ",，;；".contains(c))
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        ensure!(
            (1..=100).contains(&items.len()) && lib.active().playlist.len() + items.len() <= 1000,
            "每次 1–100 项，每个列表最多 1000 项"
        );
        Ok(Self {
            window: 0,
            seq: 0,
            list: lib.active_playlist_id.clone(),
            items,
            added: 0,
            duplicates: 0,
            errors: vec![],
        })
    }
    fn step(&mut self, b: &mut Backend) -> Result<Option<V>> {
        ensure!(
            self.list == b.lib.active_playlist_id,
            "列表已切换，导入已停止"
        );
        if let Some(input) = self.items.pop_front() {
            match b.bili.resolve(&input) {
                Ok(v) if b.lib.video(&v["id"]).is_ok() => self.duplicates += 1,
                Ok(v) => {
                    b.lib.active_mut().playlist.push(v);
                    self.added += 1;
                }
                Err(e) => self
                    .errors
                    .push(json!({"input":input,"message":e.to_string()})),
            }
        }
        if !self.items.is_empty() {
            return Ok(None);
        }
        b.changed()?;
        b.cloud_due = now() + 5000;
        Ok(Some(
            json!({"added":self.added,"duplicates":self.duplicates,"errors":self.errors}),
        ))
    }
}
