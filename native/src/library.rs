use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value as V};
use std::{fs, path::Path};
use uuid::Uuid;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Enhancement {
    #[default]
    Off,
    RtxVsr,
    OpticalFlow,
    Both,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub mode: String,
    pub display_id: String,
    pub volume: u8,
    pub fit: String,
    pub portrait_columns: i8,
    pub interval: u64,
    pub quality: u32,
    pub pause_on_battery: bool,
    pub launch_at_login: bool,
    pub auto_play_on_launch: bool,
    pub pause_when_desktop_hidden: bool,
    pub show_progress_bar: bool,
    pub enhancement: Enhancement,
    pub vsr_below: u32,
    pub flow_resolution_below: u32,
    pub flow_below: u32,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: "sequence".into(),
            display_id: "primary".into(),
            volume: 0,
            fit: "cover".into(),
            portrait_columns: 0,
            interval: 0,
            quality: 80,
            pause_on_battery: true,
            launch_at_login: false,
            auto_play_on_launch: true,
            pause_when_desktop_hidden: true,
            show_progress_bar: false,
            enhancement: Enhancement::Off,
            vsr_below: 1440,
            flow_resolution_below: 2160,
            flow_below: 40,
        }
    }
}
impl Settings {
    pub fn check(&self) -> Result<()> {
        ensure!(
            matches!(self.mode.as_str(), "sequence" | "single" | "shuffle")
                && matches!(self.fit.as_str(), "cover" | "contain")
                && self.display_id.len() <= 80
                && matches!(self.portrait_columns, -1 | 0 | 2..=8)
                && self.volume <= 100
                && matches!(self.vsr_below, 720 | 1080 | 1440 | 2160)
                && matches!(self.flow_resolution_below, 720 | 1080 | 1440 | 2160 | 4320)
                && matches!(self.flow_below, 25 | 30 | 40 | 50 | 60 | 90)
                && matches!(self.quality, 32 | 64 | 80 | 120)
                && matches!(self.interval, 0 | 60 | 300 | 900 | 1800),
            "无效播放设置"
        );
        Ok(())
    }
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Sync {
    pub owner_mid: u64,
    pub folder_id: u64,
    pub title: String,
    pub enabled: bool,
    pub last_sync_at: u64,
    pub last_error: String,
    pub added_last: usize,
    #[serde(skip_deserializing)]
    pub syncing: bool,
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Subscription {
    pub id: String,
    pub folder_id: u64,
    pub owner_mid: u64,
    pub owner_name: String,
    pub title: String,
    pub interval_minutes: u64,
    pub enabled: bool,
    pub last_sync_at: u64,
    pub last_attempt_at: u64,
    pub last_error: String,
    pub video_count: usize,
    pub added_last: usize,
    pub known_bvids: Vec<String>,
    #[serde(skip_deserializing)]
    pub syncing: bool,
}
#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct List {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub playlist: Vec<V>,
    #[serde(default)]
    pub subscriptions: Vec<Subscription>,
    #[serde(default)]
    pub cloud_sync: Sync,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Library {
    pub version: u8,
    pub active_playlist_id: String,
    pub playlists: Vec<List>,
    #[serde(default)]
    pub settings: Settings,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            version: 2,
            active_playlist_id: "default".into(),
            settings: Settings::default(),
            playlists: vec![List {
                id: "default".into(),
                name: "默认播放列表".into(),
                ..Default::default()
            }],
        }
    }
}
pub fn valid_bv(s: &str) -> bool {
    s.len() == 12 && s.starts_with("BV") && s.bytes().all(|b| b.is_ascii_alphanumeric())
}
pub fn text(v: &V) -> Result<&str> {
    v.as_str().context("无效参数")
}
pub fn num(v: &V) -> Result<u64> {
    v.as_u64()
        .filter(|i| *i > 0 && *i <= 9007199254740991)
        .context("无效编号")
}
pub fn flag(v: &V) -> Result<bool> {
    v.as_bool().context("无效选项")
}
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn next(n: usize, index: Option<usize>, mode: &str) -> Option<usize> {
    if n == 0 {
        return None;
    }
    let pick = |size| Uuid::new_v4().as_u128() as usize % size;
    Some(match index.filter(|i| *i < n) {
        None if mode == "shuffle" => pick(n),
        None => 0,
        Some(i) if mode == "single" || n == 1 => i,
        Some(i) if mode == "shuffle" => (i + 1 + pick(n - 1)) % n,
        Some(i) => (i + 1) % n,
    })
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)?;
    Ok(())
}
impl Library {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("library.json");
        let mut lib: Self = if !path.try_exists()? {
            Self::default()
        } else {
            let raw = fs::read(&path)?;
            ensure!(raw.len() <= 64 * 1024 * 1024, "播放列表文件异常");
            let mut data: V =
                serde_json::from_slice(&raw).context("无法读取播放列表，保留原文件")?;
            if data.get("version").is_none()
                && data.get("playlists").is_none()
                && data["playlist"].is_array()
            {
                let mut list = json!({"id":"default","name":"默认播放列表"});
                for key in ["playlist", "subscriptions", "cloudSync"] {
                    if !data[key].is_null() {
                        list[key] = data[key].take();
                    }
                }
                data["version"] = json!(2);
                data["activePlaylistId"] = json!("default");
                data["playlists"] = json!([list]);
            }
            serde_json::from_value(data).context("无法读取播放列表，保留原文件")?
        };
        ensure!(
            lib.version == 2
                && (1..=20).contains(&lib.playlists.len())
                && lib.playlists.iter().any(|p| p.id == lib.active_playlist_id),
            "未知的播放列表格式"
        );
        lib.settings.check()?;
        for list in &mut lib.playlists {
            ensure!(
                list.playlist.len() <= 1000 && list.subscriptions.len() <= 20,
                "列表超出容量"
            );
            for v in &list.playlist {
                let b = text(&v["bvid"])?;
                let c = num(&v["cid"])?;
                ensure!(
                    valid_bv(b) && v["id"] == format!("{b}:{c}") && v["title"].is_string(),
                    "视频数据异常"
                );
            }
        }
        Ok(lib)
    }
    pub fn save(&self, dir: &Path) -> Result<()> {
        atomic(&dir.join("library.json"), &serde_json::to_vec(self)?)
    }
    fn index(&self) -> usize {
        self.playlists
            .iter()
            .position(|p| p.id == self.active_playlist_id)
            .unwrap()
    }
    pub fn active(&self) -> &List {
        &self.playlists[self.index()]
    }
    pub fn active_mut(&mut self) -> &mut List {
        let i = self.index();
        &mut self.playlists[i]
    }
    pub fn guard(&self, id: &V) -> Result<()> {
        ensure!(id == &self.active_playlist_id, "播放列表已切换，请重试");
        Ok(())
    }
    pub fn video(&self, id: &V) -> Result<&V> {
        self.active()
            .playlist
            .iter()
            .find(|v| v["id"] == *id)
            .context("视频不在播放列表中")
    }
    pub fn snapshot(&self) -> V {
        let p = self.active();
        let summaries: Vec<_> = self
            .playlists
            .iter()
            .map(|p| json!({"name":p.name,"id":p.id,"count":p.playlist.len()}))
            .collect();
        let subs:Vec<_>=p.subscriptions.iter().map(|s|json!({"id":s.id,"ownerMid":s.owner_mid,"folderId":s.folder_id,"title":s.title,"ownerName":s.owner_name,"enabled":s.enabled,"intervalMinutes":s.interval_minutes,"lastSyncAt":s.last_sync_at,"lastAttemptAt":s.last_attempt_at,"lastError":s.last_error,"syncing":s.syncing,"videoCount":s.video_count,"addedLast":s.added_last})).collect();
        json!({"settings":self.settings,"activePlaylistId":p.id,"playlist":p.playlist,"playlists":summaries,"subscriptions":subs,"cloudSync":p.cloud_sync})
    }
    pub fn edit(&mut self, op: &str, a: &V) -> Result<()> {
        let id = text(&a[0]).unwrap_or_default();
        match op {
            "createPlaylist" | "renamePlaylist" => {
                let create = op == "createPlaylist";
                let name = text(&a[if create { 0 } else { 1 }])?.trim();
                ensure!(
                    (1..=60).contains(&name.encode_utf16().count())
                        && !self.playlists.iter().any(|p| (create || p.id != id)
                            && p.name.to_lowercase() == name.to_lowercase()),
                    "播放列表名称无效或已存在"
                );
                if create {
                    ensure!(self.playlists.len() < 20, "最多 20 个播放列表");
                    let p = List {
                        id: Uuid::new_v4().to_string(),
                        name: name.into(),
                        playlist: if a[1] == true {
                            self.active().playlist.clone()
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    };
                    self.active_playlist_id = p.id.clone();
                    self.playlists.push(p);
                } else {
                    self.playlists
                        .iter_mut()
                        .find(|p| p.id == id)
                        .context("列表不存在")?
                        .name = name.into();
                }
            }
            "activatePlaylist" | "deletePlaylist" => {
                ensure!(self.playlists.iter().any(|p| p.id == id), "列表不存在");
                if op == "activatePlaylist" {
                    self.active_playlist_id = id.into()
                } else {
                    ensure!(self.playlists.len() > 1, "至少保留一个列表");
                    self.playlists.retain(|p| p.id != id);
                    if self.active_playlist_id == id {
                        self.active_playlist_id = self.playlists[0].id.clone()
                    }
                }
            }
            "remove" | "removeMany" => {
                self.guard(&a[1])?;
                let single = json!([id]);
                let ids = if op == "remove" { &single } else { &a[0] }
                    .as_array()
                    .context("请选择视频")?;
                ensure!(
                    !ids.is_empty()
                        && ids.len() <= 1000
                        && ids.iter().all(|v| self.video(v).is_ok()),
                    "所选视频已变化"
                );
                self.active_mut()
                    .playlist
                    .retain(|v| !ids.contains(&v["id"]));
            }
            "move" | "reorder" => {
                self.guard(&a[if op == "move" { 3 } else { 2 }])?;
                let list = &mut self.active_mut().playlist;
                let from = list
                    .iter()
                    .position(|v| v["id"] == id)
                    .context("视频不存在")?;
                if op == "move" {
                    let to = list
                        .iter()
                        .position(|v| v["id"] == a[1])
                        .context("目标不存在")?;
                    ensure!(
                        matches!(a[2].as_str(), Some("before" | "after")),
                        "无效位置"
                    );
                    if from != to {
                        let item = list.remove(from);
                        list.insert(
                            to - usize::from(from < to) + usize::from(a[2] == "after"),
                            item,
                        )
                    }
                } else {
                    let d = a[1].as_i64().context("无效方向")?;
                    ensure!(matches!(d, -1 | 1), "无效方向");
                    let to = (from as i64 + d) as usize;
                    if to < list.len() {
                        list.swap(from, to)
                    }
                }
            }
            _ => bail!("未知操作"),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn enhancement_is_opt_in_and_round_trips() {
        let mut settings: Settings = serde_json::from_value(json!({"volume": 12})).unwrap();
        assert_eq!(settings.enhancement, Enhancement::Off);
        for mode in [
            Enhancement::RtxVsr,
            Enhancement::OpticalFlow,
            Enhancement::Both,
        ] {
            settings.enhancement = mode;
            let copy: Settings =
                serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
            assert_eq!(copy, settings);
        }
        assert!(serde_json::from_value::<Settings>(json!({"enhancement":"unknown"})).is_err());
    }
    #[test]
    fn legacy_settings_keep_independent_enhancement_limits() {
        let mut settings: Settings = serde_json::from_value(json!({
            "enhancement": "both", "vsrBelow": 720, "flowBelow": 50
        }))
        .unwrap();
        assert_eq!(settings.flow_resolution_below, 2160);
        for limit in [720, 1080, 1440, 2160, 4320] {
            settings.flow_resolution_below = limit;
            settings.check().unwrap();
            let saved = json!(settings);
            assert_eq!(saved["flowResolutionBelow"], limit);
            assert_eq!(saved["vsrBelow"], 720);
            assert_eq!(saved["flowBelow"], 50);
            assert_eq!(serde_json::from_value::<Settings>(saved).unwrap(), settings);
        }
        settings.flow_resolution_below = 0;
        assert!(settings.check().is_err());
    }
    #[test]
    fn copies_are_local_and_edits_guarded() {
        let mut l = Library::default();
        l.active_mut().cloud_sync.enabled = true;
        l.active_mut().playlist = vec![json!({"id":"a"}), json!({"id":"b"}), json!({"id":"c"})];
        l.edit("createPlaylist", &json!(["副本", true])).unwrap();
        assert!(!l.active().cloud_sync.enabled);
        let id = l.active_playlist_id.clone();
        assert!(l.edit("removeMany", &json!([["a"], "default"])).is_err());
        l.edit("move", &json!(["a", "c", "after", id])).unwrap();
        assert_eq!(l.active().playlist[2]["id"], "a");
        l.edit("removeMany", &json!([["a", "c"], id])).unwrap();
        assert_eq!(l.active().playlist.len(), 1);
        assert_eq!(l.playlists[0].playlist.len(), 3);
    }
    #[test]
    fn modes() {
        assert_eq!(next(0, None, "shuffle"), None);
        assert_eq!(next(4, Some(3), "sequence"), Some(0));
        assert_eq!(next(4, Some(1), "single"), Some(1));
        for _ in 0..100 {
            assert_ne!(next(2, Some(1), "shuffle"), Some(1));
        }
    }
    #[test]
    fn persistence_and_corrupt_input() -> Result<()> {
        let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&dir)?;
        let mut l = Library::default();
        l.active_mut()
            .playlist
            .push(json!({"bvid":"BV17x411w7KC","cid":1,"id":"BV17x411w7KC:1","title":"测试"}));
        l.save(&dir)?;
        l.settings.show_progress_bar = true;
        l.save(&dir)?;
        let saved = Library::load(&dir)?;
        assert!(saved.settings.show_progress_bar);
        assert_eq!(saved.active().playlist.len(), 1);
        let path = dir.join("library.json");
        fs::write(&path, b"{")?;
        assert!(Library::load(&dir).is_err());
        assert_eq!(fs::read(&path)?, b"{");
        fs::remove_file(path)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
