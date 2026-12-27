//! Installer-only operations. No UI, network, playback, or account writes to Bilibili.
use crate::{
    library::{now, Library},
    platform,
};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

fn paths() -> Result<(PathBuf, PathBuf)> {
    let root = dirs::data_dir().context("无法确定数据目录")?;
    let dir = root.join("BiliDesk Native");
    fs::create_dir_all(&dir)?;
    Ok((root.join("BiliDesk"), dir))
}

fn prepare_library(old: &Path, dir: &Path) -> Result<Library> {
    if dir.join("library.json").try_exists()? {
        return Library::load(dir);
    }
    let mut lib = Library::load(old)?;
    lib.settings.display_id = "primary".into();
    for list in &mut lib.playlists {
        list.cloud_sync.enabled = false;
    }
    lib.save(dir)?;
    Ok(lib)
}

pub fn prepare() -> Result<()> {
    let (old, dir) = paths()?;
    let library = prepare_library(&old, &dir)?;
    // Tell Setup which startup preference belongs to the active library.
    if library.settings.launch_at_login {
        std::process::exit(10);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    expiration_date: Option<f64>,
}

fn session(input: &[u8]) -> Result<String> {
    let cookies: Vec<Cookie> =
        serde_json::from_slice(input).map_err(|_| anyhow::anyhow!("旧版登录信息不可用"))?;
    let mut values = std::collections::BTreeMap::new();
    for c in cookies {
        if !matches!(
            c.domain.as_str(),
            "bilibili.com" | ".bilibili.com" | "api.bilibili.com" | ".api.bilibili.com"
        ) || !matches!(
            c.name.as_str(),
            "SESSDATA" | "bili_jct" | "DedeUserID" | "DedeUserID__ckMd5" | "sid"
        ) || c.expiration_date.is_some_and(|t| t <= now() as f64 / 1000.)
            || c.value.is_empty()
            || c.value.contains([';', '\r', '\n'])
        {
            continue;
        }
        values.insert(c.name, c.value);
    }
    ensure!(values.contains_key("SESSDATA"), "登录已过期");
    Ok(values
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; "))
}

pub fn import_session() -> Result<()> {
    let (_, dir) = paths()?;
    // Never resurrect an earlier account on an existing profile, including after logout.
    if dir.join("account.enc").try_exists()? || dir.join("library.json").try_exists()? {
        return Ok(());
    }
    let mut bytes = Vec::new();
    std::io::stdin().take(1024 * 1024).read_to_end(&mut bytes)?;
    let value = session(&bytes)?;
    platform::auth(&dir, Some(&value))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn migrates_legacy_once_and_never_replaces_native_edits() -> Result<()> {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let old = root.join("old");
        let new = root.join("new");
        fs::create_dir_all(&old)?;
        fs::create_dir_all(&new)?;
        let source = json!({"playlist":[{"id":"BV17x411w7KC:1","cid":1,"bvid":"BV17x411w7KC","title":"示例"}],"settings":{"launchAtLogin":true,"volume":12},"cloudSync":{"enabled":true}});
        fs::write(old.join("library.json"), source.to_string())?;
        let mut first = prepare_library(&old, &new)?;
        assert_eq!(first.active().playlist.len(), 1);
        assert!(first.settings.launch_at_login);
        assert!(!first.active().cloud_sync.enabled);
        first.active_mut().name = "新的名称".into();
        first.save(&new)?;
        assert_eq!(prepare_library(&old, &new)?.active().name, "新的名称");
        assert_eq!(
            fs::read_to_string(old.join("library.json"))?,
            source.to_string()
        );
        for dir in [old, new] {
            fs::remove_file(dir.join("library.json"))?;
            fs::remove_dir(dir)?;
        }
        fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn imports_only_current_first_party_session_values() {
        let input = json!([
            {"domain":".bilibili.com","name":"SESSDATA","value":"synthetic"},
            {"domain":".bilibili.com","name":"sid","value":"expired","expirationDate":1},
            {"domain":"invalid.example","name":"bili_jct","value":"wrong"},
            {"domain":".bilibili.com","name":"tracking","value":"ignored"}
        ]);
        assert_eq!(
            session(input.to_string().as_bytes()).unwrap(),
            "SESSDATA=synthetic"
        );
        assert!(session(b"[]").is_err());
    }
}
