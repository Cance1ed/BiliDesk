//! Capability URLs expire on replacement. Never forward Bilibili login cookies to a CDN.
use crate::bili::{client, Sources, REF};
use anyhow::{Context, Result};
use serde_json::{json, Value as V};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};
use tiny_http::{Header, Method, Request, Response, Server};
use uuid::Uuid;
type Routes = HashMap<String, (&'static str, Vec<String>)>;
#[derive(Clone)]
pub struct Media {
    pub base: String,
    entries: Arc<Mutex<Routes>>,
}
impl Media {
    pub fn new() -> Result<Self> {
        let server = Arc::new(Server::http("127.0.0.1:0").map_err(|e| anyhow::anyhow!("{e}"))?);
        let this = Self {
            base: format!("http://{}", server.server_addr()),
            entries: Default::default(),
        };
        let http = client()
            .connect_timeout(Duration::from_secs(4))
            // Bound each blocking upstream read, including abandoned streams.
            .timeout(Duration::from_secs(8))
            .build()?;
        for _ in 0..4 {
            let server = server.clone();
            let media = this.clone();
            let http = http.clone();
            thread::spawn(move || {
                for req in server.incoming_requests() {
                    media.serve(req, &http)
                }
            });
        }
        Ok(this)
    }
    pub fn clear(&self, group: &str) {
        self.entries.lock().unwrap().retain(|_, (g, _)| *g != group)
    }
    pub fn issue(&self, s: Sources, group: &'static str) -> V {
        self.clear(group);
        let token = |urls: Vec<String>| {
            if urls.is_empty() {
                return V::Null;
            }
            let path = format!("/{}", Uuid::new_v4());
            self.entries
                .lock()
                .unwrap()
                .insert(path.clone(), (group, urls));
            json!(format!("{}{path}", self.base))
        };
        json!({"video":token(s.video),"audio":token(s.audio),"quality":s.quality,"source":s.source})
    }
    fn serve(&self, req: Request, http: &reqwest::blocking::Client) {
        let path = req.url().to_owned();
        let entry = self.entries.lock().unwrap().get(&path).cloned();
        let Some((_, urls)) = entry else {
            let _ = req.respond(Response::empty(410));
            return;
        };
        if !matches!(req.method(), Method::Get | Method::Head) {
            let _ = req.respond(Response::empty(405));
            return;
        }
        let range = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Range"))
            .map(|h| h.value.as_str().to_owned());
        for (index, url) in urls.iter().enumerate() {
            let mut r = if req.method() == &Method::Head {
                http.head(url)
            } else {
                http.get(url)
            }
            .header("Referer", REF);
            if let Some(ref range) = range {
                r = r.header("Range", range)
            }
            let Ok(up) = r.send() else { continue };
            if !matches!(up.status().as_u16(), 200 | 206 | 416) {
                continue;
            }
            let headers = ["content-type", "content-range", "accept-ranges"]
                .iter()
                .filter_map(|k| {
                    Header::from_bytes(k.as_bytes(), up.headers().get(*k)?.as_bytes()).ok()
                })
                .collect();
            let len = up
                .headers()
                .get("content-length")
                .and_then(|n| n.to_str().ok()?.parse().ok());
            let status = up.status().as_u16();
            let span = response_span(&up);
            let reader = ActiveReader {
                up,
                media: self.clone(),
                path,
                http: http.clone(),
                urls,
                index,
                span,
                attempts: 0,
            };
            let _ = req.respond(Response::new(status.into(), headers, reader, len, None));
            return;
        }
        let _ = req.respond(Response::empty(502));
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Span {
    next: u64,
    end: u64,
    total: u64,
}

fn response_span(r: &reqwest::blocking::Response) -> Option<Span> {
    let h = r.headers();
    if h.contains_key("content-encoding") {
        return None;
    }
    let len = h
        .get("content-length")?
        .to_str()
        .ok()?
        .parse::<u64>()
        .ok()?;
    if r.status().as_u16() == 200 {
        return Some(Span {
            next: 0,
            end: len.checked_sub(1)?,
            total: len,
        });
    }
    if r.status().as_u16() != 206 {
        return None;
    }
    let range = h
        .get("content-range")?
        .to_str()
        .ok()?
        .strip_prefix("bytes ")?;
    let (bounds, total) = range.split_once('/')?;
    let (start, end) = bounds.split_once('-')?;
    let span = Span {
        next: start.parse().ok()?,
        end: end.parse().ok()?,
        total: total.parse().ok()?,
    };
    (span.end < span.total && span.next <= span.end && span.end - span.next + 1 == len)
        .then_some(span)
}

struct ActiveReader {
    up: reqwest::blocking::Response,
    media: Media,
    path: String,
    http: reqwest::blocking::Client,
    urls: Vec<String>,
    index: usize,
    span: Option<Span>,
    attempts: u8,
}
impl ActiveReader {
    fn valid(&self) -> bool {
        self.media.entries.lock().unwrap().contains_key(&self.path)
    }
    fn resume(&mut self, span: Span) -> bool {
        // A truncated Content-Length body can leave a keepalive client waiting
        // forever. Resume only when the server confirms the exact missing span.
        while self.attempts < 2 && self.valid() {
            self.attempts += 1;
            self.index = (self.index + 1) % self.urls.len();
            let Ok(up) = self
                .http
                .get(&self.urls[self.index])
                .header("Referer", REF)
                .header("Range", format!("bytes={}-{}", span.next, span.end))
                .send()
            else {
                continue;
            };
            if up.status().as_u16() == 206 && response_span(&up) == Some(span) {
                self.up = up;
                return true;
            }
        }
        false
    }
}
impl std::io::Read for ActiveReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while !buf.is_empty() && self.valid() {
            let Some(span) = self.span else {
                return self.up.read(buf);
            };
            if span.next > span.end {
                return Ok(0);
            }
            match self.up.read(buf) {
                Ok(n) if n > 0 => {
                    self.span = Some(Span {
                        next: span.next + n as u64,
                        ..span
                    });
                    return Ok(n);
                }
                _ if self.resume(span) => continue,
                _ => return Err(std::io::ErrorKind::UnexpectedEof.into()),
            }
        }
        Ok(0)
    }
}
pub fn owned(info: &V, owner: u64, folder: u64) -> Result<()> {
    (owner > 0 && folder > 0 && info["ownerMid"] == owner && info["id"] == folder)
        .then_some(())
        .context("收藏夹归属校验失败")
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};

    #[test]
    fn reconnects_mid_range_without_repeating_or_splicing_wrong_bytes() {
        let origin = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", origin.local_addr().unwrap());
        let worker = thread::spawn(move || {
            for (i, (start, data)) in [(10, "abc"), (12, "BAD!!"), (13, "defgh")]
                .into_iter()
                .enumerate()
            {
                let (mut socket, _) = origin.accept().unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let request = BufReader::new(&socket)
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|s| !s.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n")
                    .to_lowercase();
                let expected = if i == 0 { 10 } else { 13 };
                assert!(request.contains(&format!("range: bytes={expected}-17")));
                assert!(!request.contains("cookie:"));
                if i == 1 {
                    assert!(request.starts_with("get /backup "));
                }
                write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-17/100\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{data}",18-start).unwrap();
            }
        });
        let media = Media::new().unwrap();
        let stream = media.issue(
            Sources {
                video: vec![format!("{base}/primary"), format!("{base}/backup")],
                audio: vec![],
                quality: 80,
                source: V::Null,
            },
            "wallpaper",
        );
        let body = client()
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap()
            .get(stream["video"].as_str().unwrap())
            .header("Range", "bytes=10-17")
            .send()
            .unwrap()
            .bytes()
            .unwrap();
        assert_eq!(&body[..], b"abcdefgh");
        worker.join().unwrap();
    }
    #[test]
    fn tokens_expire_without_clearing_preview() {
        let m = Media {
            base: String::new(),
            entries: Default::default(),
        };
        let src = || Sources {
            video: vec!["fixture".into()],
            audio: vec![],
            quality: 80,
            source: V::Null,
        };
        let p = m.issue(src(), "preview");
        let w = m.issue(src(), "wallpaper");
        for _ in 0..100 {
            m.issue(src(), "wallpaper");
        }
        let entries = m.entries.lock().unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.contains_key(p["video"].as_str().unwrap()));
        assert!(!entries.contains_key(w["video"].as_str().unwrap()));
    }
    #[test]
    fn strict_ownership() {
        let f = json!({"ownerMid":42,"id":123});
        assert!(owned(&f, 42, 123).is_ok());
        assert!(owned(&f, 12, 123).is_err());
        assert!(owned(&f, 42, 124).is_err());
    }
}
