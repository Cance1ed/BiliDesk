#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod backend;
mod bili;
#[cfg(windows)]
mod enhance;
mod library;
mod media;
mod pause;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(windows)]
mod recovery;
mod ui;
#[cfg(windows)]
mod upgrade;
use anyhow::{Context, Result};
use backend::{Backend, Request};
use library::{Enhancement, Library, Settings};
use serde_json::{json, Value as V};
use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{self, Sender},
    thread,
    time::{Duration, Instant},
};
use tao::{
    event::{Event as E, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    monitor::MonitorHandle,
};
use uuid::Uuid;
type Proxy = EventLoopProxy<Event>;
type Target = EventLoopWindowTarget<Event>;
enum Event {
    Action(String),
    Request(Request),
    Reply(u64, u64, Result<V, String>),
    State(V),
    Settings(Settings),
    Stop,
    Removed(V),
    Loaded(u64, Result<(V, V), String>),
    Report(u64, String),
    #[cfg(windows)]
    CheckExposure,
    Tick,
}
fn monitors(target: &Target) -> V {
    let primary = target.primary_monitor();
    V::Array(target.available_monitors().enumerate().map(|(i,m)|json!({"id":format!("display-{i}"),"label":m.name().unwrap_or_else(||format!("显示器 {}",i+1)),"width":m.size().width,"height":m.size().height,"primary":primary.as_ref()==Some(&m)})).collect())
}
fn monitor(target: &Target, s: &Settings) -> Result<MonitorHandle> {
    target
        .available_monitors()
        .enumerate()
        .find(|(i, _)| s.display_id == format!("display-{i}"))
        .map(|(_, m)| m)
        .or_else(|| target.primary_monitor())
        .context("未找到显示器")
}
struct App {
    proxy: Proxy,
    tx: Sender<Request>,
    base: String,
    panel: Option<ui::Panel>,
    epoch: u64,
    player: Option<platform::Player>,
    #[cfg(windows)]
    held_frame: Option<platform::Player>,
    #[cfg(windows)]
    held_since: Instant,
    #[cfg(windows)]
    test_handoffs: Option<u8>,
    #[cfg(windows)]
    watchdog: recovery::Watchdog,
    #[cfg(windows)]
    watch_exposure: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ended_while_paused: bool,
    run: u64,
    settings: Settings,
    playback: V,
    policy: pause::PausePolicy,
    suspended: bool,
    started: Instant,
    failures: Vec<V>,
    bench: bool,
    #[cfg(windows)]
    offscreen: bool,
    display: V,
    probe: Option<PathBuf>,
    steps: usize,
    at: Instant,
    panel_checked: bool,
    position: f64,
    sleeping: bool,
    restoring: bool,
    autoplay_pending: bool,
    test_covered: bool,
    gpu_fallback: bool,
    last_display_check: Instant,
}
impl App {
    fn action(&self, op: &str, args: V) {
        let _ = self.tx.send(Request::internal(op, args));
    }
    fn show(&mut self, target: &Target) -> Result<()> {
        if let Some(p) = &self.panel {
            p.win.set_minimized(false);
            p.win.set_visible(true);
            p.win.set_focus();
            return Ok(());
        }
        self.epoch += 1;
        self.panel = Some(ui::Panel::new(
            target,
            self.proxy.clone(),
            self.epoch,
            &self.base,
            self.bench,
        )?);
        Ok(())
    }
    fn close(&mut self) {
        self.panel.take();
        self.panel_checked = false;
        self.action("closed", V::Null);
        self.start_pending();
    }
    fn start_pending(&mut self) {
        if std::mem::take(&mut self.autoplay_pending) {
            self.load(V::Null, false);
        }
    }
    fn decorate(&self, v: &mut V) {
        v["platform"] = json!(if cfg!(windows) { "win32" } else { "darwin" });
        v["version"] = json!(env!("CARGO_PKG_VERSION"));
        v["displays"] = self.display.clone();
        v["playback"] = self.playback.clone();
    }
    fn emit(&self) {
        if let Some(p) = &self.panel {
            p.state(json!({"playback":self.playback}))
        }
    }
    fn stop(&mut self, err: &str) {
        #[cfg(windows)]
        self.watch_exposure
            .store(false, std::sync::atomic::Ordering::Relaxed);
        self.autoplay_pending = false;
        self.run += 1;
        self.player.take();
        #[cfg(windows)]
        self.held_frame.take();
        self.action("releaseWall", V::Null);
        self.policy = Default::default();
        self.ended_while_paused = false;
        self.sleeping = false;
        self.restoring = false;
        self.position = 0.;
        self.playback = json!({"status":if err.is_empty(){"stopped"}else{"error"},"currentId":null,"error":err,"quality":0});
        self.emit();
    }
    fn load(&mut self, id: V, advance: bool) {
        #[cfg(windows)]
        {
            self.watch_exposure
                .store(false, std::sync::atomic::Ordering::Relaxed);
            self.watchdog = Default::default();
        }
        self.ended_while_paused = false;
        self.gpu_fallback = false;
        self.autoplay_pending = false;
        self.run += 1;
        #[cfg(windows)]
        if let Some(old) = self.player.take().and_then(platform::Player::hold) {
            // Preserve the last visible frame across failed URLs and decoder retries.
            self.held_frame = Some(old);
            self.held_since = Instant::now();
        }
        #[cfg(not(windows))]
        self.player.take();
        self.policy.manual = false;
        self.started = Instant::now();
        self.sleeping = false;
        self.restoring = false;
        self.position = 0.;
        let old = if advance {
            self.playback["currentId"].clone()
        } else {
            self.failures.clear();
            V::Null
        };
        self.playback = json!({"status":"loading","currentId":id,"error":"","quality":0});
        self.emit();
        let _ = self.tx.send(Request {
            seq: self.run,
            ..Request::internal("load", json!([id, old, self.failures]))
        });
    }
    fn retry_standard(&mut self) -> bool {
        if !cfg!(windows)
            || self.settings.enhancement == Enhancement::Off
            || self.gpu_fallback
            || self.playback["currentId"].is_null()
        {
            return false;
        }
        self.reload_at_position();
        self.gpu_fallback = true;
        self.playback["enhancementInfo"] = json!("当前视频无法使用所选增强，已切回普通播放。");
        self.emit();
        true
    }
    fn failure(&mut self, message: &str) {
        let id = self.playback["currentId"].clone();
        if id.is_null() || self.settings.mode == "single" || self.failures.contains(&id) {
            self.stop(message)
        } else {
            self.failures.push(id);
            self.load(V::Null, true)
        }
    }
    fn conditions(&self) -> pause::Conditions {
        let mut active = self
            .player
            .as_ref()
            .map(|player| platform::conditions(&self.settings, player))
            .unwrap_or_default();
        active.locked |= self.suspended;
        active.covered |= self.test_covered;
        active
    }
    fn pause(&mut self) -> Result<()> {
        self.apply_pause(false, self.conditions())
    }
    fn apply_pause(&mut self, initial: bool, conditions: pause::Conditions) -> Result<()> {
        let reason = self.policy.reason(conditions);
        let want = reason.is_some();
        #[cfg(windows)]
        self.watch_exposure.store(
            want && conditions.covered && !conditions.locked && !self.policy.manual,
            std::sync::atomic::Ordering::Relaxed,
        );
        if !want && self.ended_while_paused {
            self.load(V::Null, true);
            return Ok(());
        }
        if self.sleeping {
            if !conditions.locked && !self.policy.manual {
                self.reload_at_position();
            } else if self.playback["pauseReason"] != json!(reason) {
                self.playback["pauseReason"] = json!(reason);
                self.emit();
            }
            return Ok(());
        }
        if let Some(p) = &mut self.player {
            if initial || want != (self.playback["status"] == "paused") {
                p.pause(want)?;
                self.playback["status"] = json!(if want {
                    "paused"
                } else if initial {
                    "loading"
                } else {
                    "playing"
                });
                self.playback["pauseReason"] = json!(reason);
                self.started = Instant::now();
                self.emit()
            } else if want && self.playback["pauseReason"] != json!(reason) {
                self.playback["pauseReason"] = json!(reason);
                self.emit();
            }
        }
        Ok(())
    }
    fn reload_at_position(&mut self) {
        let position = self.position;
        let manual = self.policy.manual;
        #[cfg(windows)]
        let watchdog = self.watchdog.restarted(position);
        let failures = std::mem::take(&mut self.failures);
        self.load(self.playback["currentId"].clone(), false);
        self.failures = failures;
        #[cfg(windows)]
        {
            self.watchdog = watchdog;
        }
        self.position = position;
        self.restoring = true;
        self.policy.manual = manual;
    }
    fn control(&mut self, op: &str, a: &V) -> Result<()> {
        match op {
            "start" => self.load(a[0].clone(), false),
            "next" if self.player.is_some() => self.load(V::Null, true),
            "stop" => self.stop(""),
            "pause" if self.player.is_some() => {
                if self.playback["status"] == "paused" {
                    self.policy.resume(self.conditions());
                } else {
                    self.policy.manual = true;
                }
                self.pause()?;
            }
            _ => {}
        }
        Ok(())
    }
    fn event(&mut self, e: Event, target: &Target, flow: &mut ControlFlow) -> Result<()> {
        match e {
            Event::Action(op) => match op.as_str() {
                "show" => self.show(target)?,
                "quit" => {
                    self.stop("");
                    *flow = ControlFlow::Exit
                }
                _ => self.control(&op, &V::Null)?,
            },
            Event::Request(r) if self.panel.as_ref().is_some_and(|p| p.epoch == r.window) => {
                if r.op == "panelReady" && self.bench {
                    self.panel_checked = true;
                    return Ok(());
                }
                if matches!(r.op.as_str(), "start" | "pause" | "stop" | "next") {
                    let result = self
                        .control(&r.op, &r.args)
                        .map(|_| V::Null)
                        .map_err(|e| e.to_string());
                    self.panel.as_ref().unwrap().reply(r.seq, result);
                } else if !matches!(r.op.as_str(), "closed" | "load" | "releaseWall") {
                    self.tx.send(r)?;
                }
            }
            Event::Reply(epoch, id, mut result) => {
                if let Some(p) = self.panel.as_ref().filter(|p| p.epoch == epoch) {
                    if let Ok(v) = &mut result {
                        if v.get("playlists").is_some() {
                            self.decorate(v);
                        }
                    }
                    let initialized = result.as_ref().is_ok_and(|v| v.get("playlists").is_some());
                    p.reply(id, result);
                    if initialized {
                        self.start_pending();
                    }
                }
            }
            Event::State(mut v) => {
                if let Some(p) = &self.panel {
                    self.decorate(&mut v);
                    p.state(v)
                }
            }
            Event::Stop => self.stop(""),
            Event::Removed(ids) if bili::arr(&ids).contains(&self.playback["currentId"]) => {
                self.stop("")
            }
            Event::Settings(s) => {
                let display_changed = self.settings.display_id != s.display_id;
                let reload = self.settings.quality != s.quality
                    || self.settings.enhancement != s.enhancement
                    || self.settings.vsr_below != s.vsr_below
                    || self.settings.flow_resolution_below != s.flow_resolution_below
                    || self.settings.flow_below != s.flow_below
                    || (s.enhancement != Enhancement::Off
                        && (self.settings.fit != s.fit
                            || self.settings.portrait_columns != s.portrait_columns))
                    || display_changed
                    || (self.settings.volume == 0) != (s.volume == 0);
                self.settings = s;
                #[cfg(windows)]
                if display_changed {
                    self.held_frame.take();
                    if let Some(p) = &mut self.player {
                        p.sleep();
                    }
                }
                if self.sleeping {
                    #[cfg(windows)]
                    if display_changed {
                        self.player = Some(platform::Player::dormant(
                            &monitor(target, &self.settings)?,
                            self.offscreen,
                            None,
                        )?);
                    }
                    self.pause()?;
                } else if reload && self.player.is_some() {
                    self.reload_at_position()
                } else if let Some(p) = &mut self.player {
                    p.settings(&self.settings)?;
                    self.pause()?;
                }
            }
            Event::Loaded(run, res) if run == self.run => {
                let (id, stream) = match res {
                    Ok(v) => v,
                    Err(e) if self.restoring => {
                        self.failure(&e);
                        return Ok(());
                    }
                    Err(e) => {
                        self.stop(&e);
                        return Ok(());
                    }
                };
                self.playback["currentId"] = id;
                self.playback["quality"] = stream["quality"].clone();
                if let Some(error) = stream["failure"].as_str() {
                    self.failure(error);
                    return Ok(());
                }
                let m = monitor(target, &self.settings)?;
                #[cfg(windows)]
                let player = {
                    let host =
                        platform::Player::dormant(&m, self.offscreen, self.held_frame.as_ref())?;
                    // Ordinary occlusion starts mpv paused with a real first frame.
                    // Only a locked session should have no video surface at all.
                    if (self.suspended || platform::desktop_locked()) && !self.policy.manual {
                        self.held_frame.take();
                        self.player = Some(host);
                        self.sleeping = true;
                        self.playback["status"] = json!("paused");
                        self.playback["pauseReason"] = json!("系统暂停中");
                        self.action("releaseWall", V::Null);
                        self.emit();
                        return Ok(());
                    }
                    let mut effective = self.settings.clone();
                    let source = enhance::Source::read(&stream["source"]);
                    effective.enhancement =
                        source.mode(&self.settings, (m.size().width, m.size().height));
                    if self.gpu_fallback {
                        effective.enhancement = Enhancement::Off;
                    } else if self.settings.enhancement != Enhancement::Off {
                        self.playback["enhancementInfo"] = json!(match effective.enhancement {
                            Enhancement::Off => "片源未满足增强条件，使用原始画面。",
                            Enhancement::Both => "正在检测 RTX 超分和光流倍帧…",
                            Enhancement::RtxVsr => "正在检测 RTX 超分…",
                            Enhancement::OpticalFlow => "正在检测光流倍帧…",
                        });
                        if effective.enhancement == Enhancement::Off && self.bench {
                            if let Some(file) = &self.probe {
                                fs::write(file.with_extension("gpu"), "gpu:off")?;
                            }
                        }
                    }
                    match host.start(
                        &m,
                        self.proxy.clone(),
                        run,
                        &stream,
                        &effective,
                        platform::Start {
                            bench: self.bench && self.test_handoffs.is_none(),
                            position: if self.restoring { self.position } else { 0. },
                        },
                    ) {
                        Ok(player) => player,
                        Err(_) if self.retry_standard() => return Ok(()),
                        Err(e) => return Err(e),
                    }
                };
                #[cfg(target_os = "macos")]
                let player = platform::Player::new(
                    target,
                    &m,
                    self.proxy.clone(),
                    run,
                    &stream,
                    &self.settings,
                    self.policy.manual || self.suspended,
                    &self.base,
                )?;
                self.player = Some(player);
                self.started = Instant::now();
                self.apply_pause(true, self.conditions())?;
            }
            Event::Report(run, kind) if run == self.run => match kind.as_str() {
                #[cfg(windows)]
                "buffering" | "buffered" => self.watchdog.buffering = kind == "buffering",
                t if t.starts_with("gpu:") => {
                    let info = match &t[4..] {
                        "native" => "当前视频无需放大，使用原始分辨率。".to_string(),
                        "flow-bypassed" => "持续掉帧，当前视频已恢复原始帧率。".to_string(),
                        "unavailable" => {
                            self.retry_standard();
                            return Ok(());
                        }
                        s if s.starts_with("both:") => {
                            let parts: Vec<_> = s.split(':').collect();
                            if parts.len() != 4 {
                                return Ok(());
                            }
                            format!(
                                "RTX 超分 + 光流倍帧 · {} · {} → {} fps",
                                parts[1], parts[2], parts[3]
                            )
                        }
                        s if s.starts_with("vsr:") => format!("RTX 超分已启用 · 输出 {}", &s[4..]),
                        s if s.starts_with("flow:") => {
                            format!("光流倍帧已启用 · {} fps", s[5..].replace(':', " → "))
                        }
                        _ => return Ok(()),
                    };
                    if self.bench {
                        if let Some(file) = &self.probe {
                            fs::write(file.with_extension("gpu"), t)?;
                        }
                    }
                    self.playback["enhancementInfo"] = json!(info);
                    self.emit();
                }
                t if t.starts_with("pos:") => {
                    if let Ok(time) = t[4..].parse::<f64>() {
                        self.position = time;
                        #[cfg(windows)]
                        if self.watchdog.progress(time, Instant::now()) {
                            self.failures.clear();
                        }
                    }
                }
                "playing" => {
                    #[cfg(windows)]
                    if let Some(player) = &mut self.player {
                        if self.test_handoffs.is_some() {
                            if let Some(old) = &mut self.held_frame {
                                anyhow::ensure!(
                                    old.alive() && old.above(player),
                                    "old surface lost before swap"
                                );
                            }
                        }
                        player.present()?;
                        if let (Some(count), Some(old)) =
                            (&mut self.test_handoffs, &self.held_frame)
                        {
                            anyhow::ensure!(player.above(old), "new surface not in front");
                            *count += 1;
                        }
                        self.held_frame.take();
                    }
                    if self.playback["status"] == "paused" {
                        return Ok(());
                    }
                    #[cfg(not(windows))]
                    self.failures.clear();
                    if self.playback["status"] != "playing" {
                        self.started = Instant::now();
                        self.playback["status"] = json!("playing");
                        self.emit()
                    }
                }
                "ended" => {
                    if self.playback["status"] == "paused" {
                        self.ended_while_paused = true;
                        return Ok(());
                    }
                    #[cfg(windows)]
                    if self.player.as_mut().is_some_and(|p| p.flow_failed())
                        && self.retry_standard()
                    {
                        return Ok(());
                    }
                    self.failures.clear();
                    self.load(V::Null, true);
                    #[cfg(windows)]
                    if self.test_handoffs.is_some() {
                        anyhow::ensure!(self.held_frame.is_some(), "EOF lost the outgoing frame");
                    }
                }
                "error" | "exit" if !self.retry_standard() => {
                    self.failure("视频播放失败，请重试或更换清晰度")
                }
                _ => {}
            },
            #[cfg(windows)]
            Event::CheckExposure
                if self.player.is_some() && self.playback["status"] == "paused" =>
            {
                self.pause()?;
            }
            Event::Tick => {
                #[cfg(windows)]
                if !self.bench {
                    if let Some(panel) = self.panel.as_mut() {
                        panel.update_visibility();
                    }
                }
                if self.bench && !self.panel_checked {
                    if let Some(p) = &self.panel {
                        p.check()
                    }
                }
                if self.player.as_mut().is_some_and(|p| !p.alive()) && !self.retry_standard() {
                    self.stop("桌面或播放器已退出，请重新播放")
                }
                #[cfg(windows)]
                if self.held_frame.is_some() && self.held_since.elapsed() >= Duration::from_secs(30)
                {
                    self.held_frame.take();
                }
                if self.player.is_some() {
                    let conditions = self.conditions();
                    self.apply_pause(false, conditions)?;
                    #[cfg(windows)]
                    {
                        let playing = self.playback["status"] == "playing";
                        // Natural EOF tests run without the benchmark-only loop
                        // or time-pos observer, using normal playback sampling.
                        if (!self.bench || self.test_handoffs.is_some()) && playing {
                            if let Some(p) = &mut self.player {
                                p.sample_position()?;
                            }
                        }
                        match self.watchdog.check(playing, Instant::now()) {
                            recovery::Action::Wait => {}
                            recovery::Action::Refresh => {
                                let fallback = self.gpu_fallback;
                                self.reload_at_position();
                                self.gpu_fallback = fallback;
                                self.playback["enhancementInfo"] =
                                    json!("播放进度停滞，正在重新获取视频流…");
                                self.emit();
                            }
                            recovery::Action::Fallback if self.retry_standard() => {}
                            _ => self.failure("视频流连续中断，请检查网络后重试"),
                        }
                    }
                    #[cfg(windows)]
                    if self.playback["status"] == "paused"
                        && !self.sleeping
                        && !self.policy.manual
                        && conditions.locked
                        && self.started.elapsed()
                            >= Duration::from_secs(if self.bench { 1 } else { 5 })
                    {
                        if let Some(p) = &mut self.player {
                            p.sleep();
                            self.held_frame.take();
                            self.sleeping = true;
                            self.run += 1;
                            self.action("releaseWall", V::Null)
                        }
                    }
                    if self.playback["status"] == "loading" && self.started.elapsed().as_secs() > 30
                    {
                        if !self.retry_standard() {
                            self.failure("媒体加载超时")
                        }
                    } else if self.playback["status"] == "playing"
                        && self.settings.interval > 0
                        && self.started.elapsed().as_secs() >= self.settings.interval
                    {
                        self.load(V::Null, true)
                    }
                }
                if (self.player.is_some() || self.panel.is_some())
                    && self.last_display_check.elapsed() >= Duration::from_secs(3)
                {
                    self.last_display_check = Instant::now();
                    let d = monitors(target);
                    if d != self.display {
                        self.display = d;
                        if self.player.is_some() {
                            self.reload_at_position()
                        }
                        if let Some(p) = &self.panel {
                            p.state(json!({"displays":self.display}))
                        }
                    }
                }
                if self.bench {
                    self.benchmark(target, flow)?
                }
            }
            _ => {}
        }
        Ok(())
    }
    fn benchmark(&mut self, target: &Target, flow: &mut ControlFlow) -> Result<()> {
        #[cfg(windows)]
        if let Some(count) = self.test_handoffs {
            if self.at.elapsed() > Duration::from_secs(35)
                || self.playback["status"] == "error"
                || self.gpu_fallback
            {
                fs::write(
                    self.probe.as_ref().unwrap(),
                    format!("handoff failed after {count}: {}", self.playback),
                )?;
                *flow = ControlFlow::Exit;
            } else if count >= 2 && self.playback["status"] == "playing" {
                anyhow::ensure!(
                    self.held_frame.is_none() && self.player.as_mut().is_some_and(|p| p.alive())
                );
                self.stop("");
                fs::write(self.probe.as_ref().unwrap(), "two handoffs complete")?;
                *flow = ControlFlow::Exit;
            }
            return Ok(());
        }
        if self.at.elapsed()
            < Duration::from_millis(match self.steps {
                3..=11 => 400,
                13 => 12500,
                _ => 2500,
            })
        {
            return Ok(());
        }
        if self.playback["status"] == "loading" && self.at.elapsed() < Duration::from_secs(10) {
            return Ok(());
        }
        let file = self.probe.clone().unwrap();
        #[cfg(windows)]
        if self.steps == 1 && self.test_covered {
            if self.player.as_ref().is_none_or(|p| !p.has_frame())
                && self.at.elapsed() < Duration::from_secs(8)
            {
                return Ok(());
            }
            anyhow::ensure!(
                !self.sleeping
                    && self.playback["status"] == "paused"
                    && self.player.as_ref().is_some_and(|p| p.has_frame()),
                "covered start did not retain the first frame"
            );
            fs::write(file.with_extension("retained"), "paused with frame")?;
            self.test_covered = false;
            self.event(Event::CheckExposure, target, flow)?;
            anyhow::ensure!(
                self.player.as_ref().is_some_and(|p| p.has_frame())
                    && self.playback["status"] == "playing"
            );
            self.at = Instant::now();
            return Ok(());
        }
        if self.settings.enhancement != Enhancement::Off && self.steps == 1 {
            let ok = self.panel_checked
                && self.position > 0.4
                && self.playback["status"] == "playing"
                && file.with_extension("gpu").exists()
                && !self.gpu_fallback;
            if !ok && self.at.elapsed() < Duration::from_secs(9) {
                return Ok(());
            }
            let result = if ok {
                "gpu playing".to_string()
            } else {
                format!(
                    "gpu failed: panel={}, position={}, status={}, fallback={}",
                    self.panel_checked, self.position, self.playback["status"], self.gpu_fallback
                )
            };
            fs::write(file, result)?;
            self.stop("");
            *flow = ControlFlow::Exit;
            return Ok(());
        }
        let stage = match self.steps {
            0 => "panel",
            1 => "playing",
            2 => "tray",
            3..=11 => "switch",
            12 => "switched",
            13 => "paused",
            14 => "resumed",
            15 => "locked",
            16 => "unlocked",
            17 => "stopped",
            18 => "reopened",
            _ => "done",
        };
        use std::io::Write;
        let status = if self.panel.is_some() && !self.panel_checked {
            "ui-error"
        } else {
            self.playback["status"].as_str().unwrap_or("error")
        };
        let status = if matches!(self.steps, 1 | 12 | 14 | 16) && self.position <= 0.0 {
            "frame-error"
        } else {
            status
        };
        writeln!(
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(file)?,
            "{stage} {status}"
        )?;
        match self.steps {
            0 => self.load(V::Null, false),
            1 => self.close(),
            2..=11 => self.control("next", &V::Null)?,
            12 => {
                // Manual override while covered, then automatic uncover.
                self.test_covered = true;
                self.pause()?;
                anyhow::ensure!(
                    self.playback["status"] == "paused",
                    "automatic pause failed"
                );
                self.control("pause", &V::Null)?;
                self.pause()?;
                anyhow::ensure!(
                    self.playback["status"] == "playing",
                    "manual resume was blocked"
                );
                self.test_covered = false;
                self.pause()?;
                self.test_covered = true;
                self.pause()?;
            }
            13 => {
                self.test_covered = false;
                self.pause()?;
            }
            14 => {
                self.suspended = true;
                self.pause()?;
            }
            15 => {
                self.suspended = false;
                self.pause()?;
            }
            16 => self.stop(""),
            17 => self.show(target)?,
            18 => self.close(),
            _ if self.steps > 18 => *flow = ControlFlow::Exit,
            _ => {}
        }
        self.steps += 1;
        self.at = Instant::now();
        Ok(())
    }
}
fn main() {
    if let Err(error) = run() {
        eprintln!("{error:#}");
        #[cfg(windows)]
        if !std::env::args_os().any(|s| {
            s == "--memory-test"
                || s == "--anonymous-smoke"
                || s == "--prepare-upgrade"
                || s == "--import-session"
        }) {
            platform::alert(&format!("{error:#}"));
        }
        std::process::exit(1);
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    #[cfg(windows)]
    if args.get(1).is_some_and(|s| s == "--import-session") {
        return upgrade::import_session();
    }
    #[cfg(windows)]
    if args.get(1).is_some_and(|s| s == "--prepare-upgrade") {
        return upgrade::prepare();
    }
    let live = args.get(1).is_some_and(|s| s == "--anonymous-smoke");
    let bench = live || args.get(1).is_some_and(|s| s == "--memory-test");
    #[cfg(windows)]
    let offscreen = bench && args.iter().any(|s| s == "--test-offscreen");
    let fixture = if bench && !live {
        Some(fs::canonicalize(args.get(2).context("missing fixture")?)?)
    } else {
        None
    };
    let data = dirs::data_dir().context("无法确定数据目录")?;
    let dir = if bench {
        std::env::temp_dir().join(format!("bilidesk-bench-{}", Uuid::new_v4()))
    } else {
        data.join("BiliDesk Native")
    };
    fs::create_dir_all(&dir)?;
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("instance.lock"))?;
    if fs2::FileExt::try_lock_exclusive(&lock).is_err() {
        fs::write(dir.join("show"), [])?;
        return Ok(());
    }
    let old = data.join("BiliDesk");
    let mut lib =
        if !bench && !dir.join("library.json").exists() && old.join("library.json").is_file() {
            let mut old = Library::load(&old)?;
            old.settings.display_id = "primary".into();
            old.settings.launch_at_login = false;
            for l in &mut old.playlists {
                l.cloud_sync.enabled = false
            }
            old.save(&dir)?;
            old
        } else {
            Library::load(&dir)?
        };
    if bench {
        lib.settings.enhancement = if args.iter().any(|v| v == "--test-vsr") {
            Enhancement::RtxVsr
        } else if args.iter().any(|v| v == "--test-flow") {
            Enhancement::OpticalFlow
        } else if args.iter().any(|v| v == "--test-both") {
            Enhancement::Both
        } else {
            Enhancement::Off
        };
        if args.iter().any(|v| v == "--test-limit-res") {
            lib.settings.vsr_below = 720;
        }
        if args.iter().any(|v| v == "--test-limit-fps") {
            lib.settings.flow_below = 25;
        }
        if args.iter().any(|v| v == "--test-limit-flow-res") {
            lib.settings.flow_resolution_below = 720;
        }
        lib.settings.pause_when_desktop_hidden = false;
        lib.settings.pause_on_battery = false;
        lib.settings.show_progress_bar = true;
        let count = if args.iter().any(|s| s == "--test-autoplay") {
            946
        } else {
            244
        };
        lib.active_mut().playlist = (1..=count)
            .map(|i| {
                json!({
                    "id":format!("BV17x411w7KC:{i}"), "bvid":"BV17x411w7KC", "cid":i, "page":1,
                    "title":format!("Memory fixture {i}"), "cover":"", "duration":1, "owner":"Test"
                })
            })
            .collect();
    }
    if live {
        lib.active_mut().playlist = vec![bili::Bili::new("")?.resolve("av170001")?];
    }
    let events = EventLoopBuilder::<Event>::with_user_event().build();
    let proxy = events.create_proxy();
    let autoplay = (!bench || args.iter().any(|s| s == "--test-autoplay"))
        && lib.settings.auto_play_on_launch
        && !lib.active().playlist.is_empty();
    let settings = lib.settings.clone();
    let (tx, rx) = mpsc::channel();
    let backend = Backend::new(dir.clone(), lib, proxy.clone(), fixture, bench)?;
    let base = backend.media.base.clone();
    thread::spawn(move || backend.run(rx));
    #[cfg(windows)]
    let watch_exposure = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut app = App {
        proxy: proxy.clone(),
        tx,
        base,
        panel: None,
        epoch: 0,
        player: None,
        #[cfg(windows)]
        held_frame: None,
        #[cfg(windows)]
        held_since: Instant::now(),
        #[cfg(windows)]
        test_handoffs: (offscreen && args.iter().any(|s| s == "--test-handoff")).then_some(0),
        #[cfg(windows)]
        watchdog: Default::default(),
        #[cfg(windows)]
        watch_exposure: watch_exposure.clone(),
        ended_while_paused: false,
        settings,
        playback: V::Null,
        policy: Default::default(),
        suspended: false,
        started: Instant::now(),
        failures: vec![],
        run: 0,
        bench,
        #[cfg(windows)]
        offscreen,
        display: monitors(&events),
        probe: bench.then(|| dir.join("memory.log")),
        steps: 0,
        at: Instant::now(),
        panel_checked: false,
        position: 0.,
        sleeping: false,
        restoring: false,
        autoplay_pending: false,
        test_covered: bench && !live && args.iter().any(|s| s == "--test-covered"),
        gpu_fallback: false,
        last_display_check: Instant::now(),
    };
    if bench {
        fs::write(
            std::env::temp_dir().join(format!("bilidesk-probe-{}.txt", std::process::id())),
            dir.to_string_lossy().as_bytes(),
        )?
    }
    if bench && autoplay && !live {
        // Stay on the real launch path. Step zero normally starts playback manually.
        app.steps = 1;
    }
    if live {
        app.steps = 11;
        app.at = Instant::now();
    }
    let tray = (!bench).then(|| ui::tray(proxy.clone())).transpose()?;
    app.stop("");
    if !live && !args.iter().any(|s| s == "--hidden") {
        app.show(&events)?
    }
    // Let a visible panel receive local settings before the worker resolves a
    // network stream. A tray-only launch has no panel waiting for bootstrap.
    app.autoplay_pending = autoplay || live;
    if app.panel.is_none() {
        app.start_pending();
    }
    thread::spawn(move || loop {
        #[cfg(windows)]
        let watching = watch_exposure.load(std::sync::atomic::Ordering::Relaxed);
        #[cfg(not(windows))]
        let watching = false;
        if !bench && watching {
            for _ in 0..3 {
                thread::sleep(Duration::from_millis(250));
                #[cfg(windows)]
                if proxy.send_event(Event::CheckExposure).is_err() {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(250));
        } else {
            thread::sleep(Duration::from_millis(if bench { 200 } else { 1000 }));
        }
        if dir.join("show").exists() {
            let _ = fs::remove_file(dir.join("show"));
            let _ = proxy.send_event(Event::Action("show".into()));
        }
        if proxy.send_event(Event::Tick).is_err() {
            break;
        }
    });
    events.run(move |event, target, flow| {
        let _keep = (&tray, &lock);
        *flow = ControlFlow::Wait;
        match event {
            #[cfg(windows)]
            E::WindowEvent {
                event: WindowEvent::Resized(_) | WindowEvent::Focused(true),
                window_id,
                ..
            } if !app.bench => {
                if let Some(panel) = app.panel.as_mut().filter(|p| p.win.id() == window_id) {
                    panel.update_visibility();
                }
            }
            E::WindowEvent {
                event: WindowEvent::CloseRequested,
                window_id,
                ..
            } if app.panel.as_ref().is_some_and(|p| p.win.id() == window_id) => app.close(),
            E::UserEvent(e) => {
                if let Err(e) = app.event(e, target, flow) {
                    app.stop(&e.to_string());
                    eprintln!("{e:#}")
                }
            }
            E::Suspended => {
                app.suspended = true;
                let _ = app.pause();
            }
            E::Resumed => {
                app.suspended = false;
                let _ = app.pause();
            }
            E::LoopDestroyed => {
                app.player.take();
            }
            _ => {}
        }
    })
}
