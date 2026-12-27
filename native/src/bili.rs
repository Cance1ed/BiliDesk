use crate::library::*;
use anyhow::{bail, ensure, Context, Result};
use reqwest::{
    blocking::Client,
    cookie::{CookieStore, Jar},
    header,
    redirect::Policy,
};
use serde_json::{json, Value as V};
use std::{collections::BTreeMap, sync::Arc, time::Duration};
use url::Url;
pub const UA:&str="Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/132.0.0.0 Safari/537.36";
const API: &str = "https://api.bilibili.com";
const PASS: &str = "https://passport.bilibili.com";
pub const REF: &str = "https://www.bilibili.com/";
pub fn client() -> reqwest::blocking::ClientBuilder {
    Client::builder()
        .user_agent(UA)
        .redirect(Policy::none())
        .timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(15))
}
fn signed(mut params: BTreeMap<&str, String>, keys: &str, t: u64) -> Result<String> {
    const MIX: [usize; 32] = [
        46, 47, 18, 2, 53, 8, 23, 32, 15, 50, 10, 31, 58, 3, 45, 35, 27, 43, 5, 49, 33, 9, 42, 19,
        29, 28, 14, 39, 12, 38, 41, 13,
    ];
    ensure!(keys.is_ascii() && keys.len() >= 60, "播放签名无效");
    let key: String = MIX.iter().map(|i| keys.as_bytes()[*i] as char).collect();
    params.insert("wts", t.to_string());
    let q = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params)
        .finish();
    Ok(format!("{q}&w_rid={:x}", md5::compute(format!("{q}{key}"))))
}
fn allowed(url: &Url, domains: &[&str]) -> bool {
    url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.host_str().is_some_and(|h| {
            domains
                .iter()
                .any(|d| h == *d || h.ends_with(&format!(".{d}")))
        })
}
fn safe(v: &V, domains: &[&str]) -> Option<String> {
    let s = v.as_str()?.replacen("http://", "https://", 1);
    allowed(&Url::parse(&s).ok()?, domains).then_some(s)
}
fn image(v: &V) -> String {
    safe(v, &["hdslb.com", "biliimg.com"]).unwrap_or_default()
}
pub fn arr(v: &V) -> &[V] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}
fn urls(v: &V) -> Vec<String> {
    let mut result = vec![];
    for x in [&v["baseUrl"], &v["base_url"], &v["url"]]
        .into_iter()
        .chain(arr(&v["backupUrl"]))
        .chain(arr(&v["backup_url"]))
    {
        if let Some(s) = safe(x, &["bilivideo.com", "bilivideo.cn", "bilivideo.net"]) {
            if !result.contains(&s) {
                result.push(s)
            }
        }
    }
    result
}
pub struct Sources {
    pub video: Vec<String>,
    pub audio: Vec<String>,
    pub quality: u64,
    pub source: V,
}
pub struct Bili {
    http: Client,
    jar: Arc<Jar>,
    qr: Option<(String, u64, u64)>,
    keys: Option<(String, u64)>,
}
pub fn parse_link(s: &str) -> Result<Url> {
    ensure!(s.len() <= 2048, "链接过长");
    let mut u = Url::parse(&if s.contains("://") {
        s.into()
    } else {
        format!("https://{s}")
    })?;
    ensure!(
        matches!(u.scheme(), "http" | "https")
            && u.username().is_empty()
            && u.password().is_none()
            && u.port().is_none(),
        "链接无效"
    );
    u.set_scheme("https")
        .map_err(|_| anyhow::anyhow!("链接无效"))?;
    Ok(u)
}
impl Bili {
    pub fn new(saved: &str) -> Result<Self> {
        let jar = Arc::new(Jar::default());
        for cookie in saved.split("; ") {
            if cookie.split_once('=').is_some_and(|(k, _)| {
                matches!(
                    k,
                    "SESSDATA" | "bili_jct" | "DedeUserID" | "DedeUserID__ckMd5" | "sid"
                )
            }) {
                jar.add_cookie_str(
                    &format!("{cookie}; Domain=.bilibili.com; Path=/; Secure"),
                    &Url::parse(API)?,
                );
            }
        }
        Ok(Self {
            http: client().cookie_provider(jar.clone()).build()?,
            jar,
            qr: None,
            keys: None,
        })
    }
    pub fn cookies(&self) -> String {
        self.jar
            .cookies(&Url::parse(API).unwrap())
            .and_then(|s| s.to_str().ok().map(str::to_owned))
            .unwrap_or_default()
    }
    fn request(&self, base: &str, path: &str, args: V, post: bool) -> Result<V> {
        let url = format!("{base}{path}");
        let r = if post {
            self.http.post(url).form(&args)
        } else {
            self.http.get(url).query(&args)
        };
        let res = r
            .header(header::REFERER, REF)
            .send()
            .map_err(|e| e.without_url())?;
        ensure!(
            res.status().is_success(),
            "Bilibili 请求失败 HTTP {}",
            res.status()
        );
        let data: V = res.json().context("Bilibili 返回内容异常")?;
        if data["code"] != 0 && !(path == "/x/web-interface/nav" && data["code"] == -101) {
            bail!(
                "Bilibili {} ({})",
                data["message"].as_str().unwrap_or("请求失败"),
                data["code"]
            )
        }
        ensure!(
            data["data"]["v_voucher"].is_null(),
            "Bilibili 需要验证，请稍后重试"
        );
        Ok(data["data"].clone())
    }
    pub fn get(&self, path: &str, args: V) -> Result<V> {
        self.request(API, path, args, false)
    }
    pub fn post(&self, path: &str, mut args: V) -> Result<V> {
        let cookies = self.cookies();
        let csrf = cookies
            .split("; ")
            .find_map(|s| s.strip_prefix("bili_jct="))
            .filter(|s| !s.is_empty())
            .context("请重新扫码登录")?;
        args["csrf"] = json!(csrf);
        self.request(API, path, args, true)
    }
    pub fn profile(&mut self) -> Result<V> {
        let d = self.get("/x/web-interface/nav", json!({}))?;
        if let (Some(i), Some(s)) = (
            d["wbi_img"]["img_url"].as_str(),
            d["wbi_img"]["sub_url"].as_str(),
        ) {
            let key = |u: &str| {
                u.rsplit('/')
                    .next()
                    .unwrap_or_default()
                    .split('.')
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            };
            self.keys = Some((key(i) + &key(s), now()));
        }
        Ok(if d["isLogin"] == true {
            json!({"mid":num(&d["mid"])?,"name":d["uname"],"avatar":image(&d["face"])})
        } else {
            V::Null
        })
    }
    pub fn qr(&mut self) -> Result<V> {
        let d = self.request(
            PASS,
            "/x/passport-login/web/qrcode/generate",
            json!({}),
            false,
        )?;
        self.qr = Some((text(&d["qrcode_key"])?.into(), now(), 0));
        Ok(d)
    }
    pub fn poll(&mut self, key: &str) -> Result<V> {
        let Some((k, t, last)) = &mut self.qr else {
            return Ok(json!(86038));
        };
        if k != key || now().saturating_sub(*t) > 180000 {
            return Ok(json!(86038));
        }
        if now().saturating_sub(*last) < 1800 {
            return Ok(json!(86101));
        }
        *last = now();
        let d = self.request(
            PASS,
            "/x/passport-login/web/qrcode/poll",
            json!({"qrcode_key":key}),
            false,
        )?;
        if d["code"] == 0 {
            self.qr = None
        }
        Ok(d["code"].clone())
    }
    pub fn resolve(&self, s: &str) -> Result<V> {
        let mut id = s.trim().to_string();
        let mut page = 1u64;
        if !valid_bv(&id) && !id.to_ascii_lowercase().starts_with("av") {
            let mut u = parse_link(&id)?;
            for _ in 0..4 {
                if u.host_str() != Some("b23.tv") {
                    break;
                }
                let r = self
                    .http
                    .get(u.clone())
                    .send()
                    .map_err(|e| e.without_url())?;
                u = parse_link(
                    u.join(
                        r.headers()
                            .get("location")
                            .context("短链接已过期")?
                            .to_str()?,
                    )?
                    .as_str(),
                )?;
            }
            ensure!(
                matches!(
                    u.host_str(),
                    Some("bilibili.com" | "www.bilibili.com" | "m.bilibili.com")
                ),
                "仅支持 Bilibili 视频链接"
            );
            id = u
                .path()
                .strip_prefix("/video/")
                .context("不是视频链接")?
                .trim_end_matches('/')
                .into();
            if let Some((_, p)) = u.query_pairs().find(|p| p.0 == "p") {
                page = p.parse()?;
            }
        }
        let args = if valid_bv(&id) {
            json!({"bvid":id})
        } else {
            let av = id.to_ascii_lowercase();
            let aid = av
                .strip_prefix("av")
                .context("无效视频编号")?
                .parse::<u64>()?;
            json!({"aid":aid})
        };
        let d = self.get("/x/web-interface/view", args)?;
        let pages = arr(&d["pages"]);
        let p = pages
            .iter()
            .find(|p| p["page"] == page)
            .context("分 P 不存在")?;
        let bv = text(&d["bvid"])?;
        ensure!(valid_bv(bv), "无效视频编号");
        let cid = num(&p["cid"])?;
        let mut title = text(&d["title"])?.to_owned();
        if pages.len() > 1 {
            title += &format!(" · P{page} {}", p["part"].as_str().unwrap_or_default())
        }
        Ok(
            json!({"id":format!("{bv}:{cid}"),"bvid":bv,"aid":num(&d["aid"])?,"cid":cid,"page":page,"title":title,"cover":image(&d["pic"]),"owner":d["owner"]["name"].as_str().unwrap_or(""),"duration":p["duration"],"url":format!("https://www.bilibili.com/video/{bv}/?p={page}")}),
        )
    }
    pub fn streams(&mut self, v: &V, quality: u32) -> Result<Sources> {
        if self
            .keys
            .as_ref()
            .is_none_or(|(_, t)| now().saturating_sub(*t) > 3600000)
        {
            self.profile()?;
        }
        let keys = &self.keys.as_ref().context("播放签名不可用")?.0;
        let q = signed(
            BTreeMap::from([
                ("bvid", text(&v["bvid"])?.into()),
                ("cid", num(&v["cid"])?.to_string()),
                ("qn", quality.to_string()),
                ("fnval", "16".into()),
                ("fnver", "0".into()),
                ("fourk", u8::from(quality == 120).to_string()),
            ]),
            keys,
            now() / 1000,
        )?;
        let d = self.get(&format!("/x/player/wbi/playurl?{q}"), json!({}))?;
        ensure!(
            d["is_preview"] != true && d["is_preview"] != 1,
            "仅提供试看"
        );
        let pick = arr(&d["dash"]["video"])
            .iter()
            .filter(|e| {
                e["codecid"] == 7 && e["id"].as_u64().is_some_and(|id| id <= quality as u64)
            })
            .max_by_key(|e| (e["id"].as_u64(), e["bandwidth"].as_u64()));
        let video = urls(pick.unwrap_or(&d["durl"][0]));
        let audio = arr(&d["dash"]["audio"])
            .iter()
            .max_by_key(|e| e["bandwidth"].as_u64())
            .map(urls)
            .unwrap_or_default();
        ensure!(
            !video.is_empty(),
            "没有可播放的媒体流，请尝试登录或更换清晰度"
        );
        Ok(Sources {
            video,
            audio,
            source: json!({
                "width":pick.map(|v|&v["width"]),
                "height":pick.map(|v|&v["height"]),
                "fps":pick.map(|v|v.get("frameRate").unwrap_or(&v["frame_rate"])),
                "duration":d["dash"]["duration"].as_f64().or_else(||d["timelength"].as_f64().map(|ms|ms/1000.0)),
            }),
            quality: pick
                .map(|e| &e["id"])
                .unwrap_or(&d["quality"])
                .as_u64()
                .unwrap_or_default(),
        })
    }
    pub fn folders(&self, mid: u64) -> Result<V> {
        let d = self.get("/x/v3/fav/folder/created/list-all", json!({"up_mid":mid}))?;
        Ok(V::Array(
            arr(&d["list"])
                .iter()
                .map(|f| json!({"id":f["id"],"title":f["title"],"count":f["media_count"]}))
                .collect(),
        ))
    }
    pub fn favorites(&self, id: u64, page: u64) -> Result<V> {
        let d = self.get(
            "/x/v3/fav/resource/list",
            json!({"media_id":id,"pn":page,"ps":20,"platform":"web","order":"mtime","type":0}),
        )?;
        let f = &d["info"];
        ensure!(!d.is_null(), "无法访问收藏夹");
        let videos:Vec<_>=arr(&d["medias"]).iter().filter(|v|v["type"]==2&&v["title"]!="已失效视频"&&v["bvid"].is_string()).map(|v|json!({"bvid":v["bvid"],"title":v["title"],"cover":image(&v["cover"]),"duration":v["duration"],"owner":v["upper"]["name"].as_str().unwrap_or("")})).collect();
        Ok(
            json!({"info":{"id":f["id"],"ownerMid":f["mid"].as_u64().or(f["upper"]["mid"].as_u64()),"ownerName":f["upper"]["name"].as_str().unwrap_or(""),"title":f["title"],"count":f["media_count"]},"videos":videos,"hasMore":d["has_more"]==true||d["has_more"]==1}),
        )
    }
    pub fn collections(&self, mid: u64, page: u64) -> Result<V> {
        let d = self.get(
            "/x/v3/fav/folder/collected/list",
            json!({"up_mid":mid,"pn":page,"ps":20,"platform":"web"}),
        )?;
        let items:Vec<_>=arr(&d["list"]).iter().filter(|v|v["type"]==21&&v["state"]==0).map(|v|json!({"id":v["id"],"ownerMid":v["mid"].as_u64().or(v["upper"]["mid"].as_u64()),"owner":v["upper"]["name"].as_str().unwrap_or(""),"title":v["title"],"cover":image(&v["cover"]),"count":v["media_count"]})).collect();
        Ok(
            json!({"collections":items,"hasMore":d["has_more"]==true||d["has_more"]==1||page*20<d["count"].as_u64().unwrap_or(0)}),
        )
    }
    pub fn season(&self, id: u64, mid: u64, page: u64) -> Result<V> {
        let d = self.get(
            "/x/polymer/web-space/seasons_archives_list",
            json!({"mid":mid,"season_id":id,"page_num":page,"page_size":30,"sort_reverse":false}),
        )?;
        let m = &d["meta"];
        ensure!(m["season_id"] == id && m["mid"] == mid, "合集归属不匹配");
        let items:Vec<_>=arr(&d["archives"]).iter().filter(|v|v["state"]==0&&v["bvid"].is_string()).map(|v|json!({"bvid":v["bvid"],"title":v["title"],"cover":image(&v["pic"]),"duration":v["duration"],"owner":""})).collect();
        Ok(
            json!({"title":m["title"].as_str().or(m["name"].as_str()),"hasMore":page*30<d["page"]["total"].as_u64().or(m["total"].as_u64()).unwrap_or(0),"videos":items}),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires public Bilibili network access"]
    fn public_folders_and_collections() -> Result<()> {
        let b = Bili::new("")?;
        let folder = b.favorites(1052622027, 1)?;
        crate::media::owned(&folder["info"], 686127, 1052622027)?;
        ensure!(!arr(&folder["videos"]).is_empty(), "expected public videos");
        let season = b.season(1227671, 37737161, 1)?;
        ensure!(!arr(&season["videos"]).is_empty(), "expected season videos");
        Ok(())
    }
    #[test]
    #[ignore = "requires public Bilibili network access"]
    fn anonymous_playback() -> Result<()> {
        let mut b = Bili::new("")?;
        ensure!(b.profile()?.is_null(), "unexpected profile");
        let v = b.resolve("av170001")?;
        let s = b.streams(&v, 80)?;
        let media = crate::media::Media::new()?;
        let stream = media.issue(s, "wallpaper");
        let res = client()
            .build()?
            .get(text(&stream["video"])?)
            .header("Range", "bytes=0-1023")
            .send()?;
        ensure!(res.status() == 206, "range status {}", res.status());
        ensure!(res.bytes()?.len() == 1024, "unexpected range length");
        Ok(())
    }
    #[test]
    fn signed_query() {
        assert_eq!(
            signed(
                BTreeMap::from([
                    ("foo", "114".into()),
                    ("bar", "514".into()),
                    ("zab", "1919810".into())
                ]),
                "7cd084941338484aae1ad9425b84077c4932caff0ff746eab6f01bf08b70ac45",
                1702204169
            )
            .unwrap(),
            "bar=514&foo=114&wts=1702204169&zab=1919810&w_rid=8f6f2b5b3d485fe1886cec6a0be8c5d4"
        );
    }
    #[test]
    fn mirrors() {
        assert_eq!(
            urls(
                &json!({"baseUrl":"http://a.bilivideo.com:8080/v","backupUrl":["https://a.bilivideo.com.evil/v","https://b.bilivideo.cn/v","https://b.bilivideo.cn/v"]})
            ),
            vec!["https://b.bilivideo.cn/v"]
        );
    }
}
