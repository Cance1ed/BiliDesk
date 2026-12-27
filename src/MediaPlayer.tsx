import { useEffect, useRef, useState } from 'react';
import { Pause, Play } from 'lucide-react';
import type { Settings, Stream } from './types';
import { usePortraitTiling } from './usePortraitTiling';
import { WallpaperProgress } from './WallpaperProgress';
type Props = {
  stream: Stream;
  settings: Settings;
  paused?: boolean;
  controls?: boolean;
  progressBar?: boolean;
  onPlaying?: () => void;
  onEnded?: () => void;
  onError?: (error: Error) => void;
};
function mediaError(media: HTMLMediaElement) {
  const kind = media.tagName === 'AUDIO' ? '音频' : '视频';
  switch (media.error?.code) {
    case 2:
      return new Error(`${kind}数据加载中断，请检查网络后重试`);
    case 3:
      return new Error(`${kind}解码失败，请尝试其他清晰度或视频`);
    case 4:
      return new Error(`${kind}源不可用或格式不受支持，请重试或更换视频`);
    default:
      return new Error(`${kind}播放中断，请重试`);
  }
}
export function MediaPlayer({
  stream,
  settings,
  paused = false,
  controls = false,
  progressBar = false,
  onPlaying,
  onEnded,
  onError,
}: Props) {
  const video = useRef<HTMLVideoElement>(null),
    audio = useRef<HTMLAudioElement>(null);
  const container = useRef<HTMLDivElement>(null),
    canvas = useRef<HTMLCanvasElement>(null);
  const columns = usePortraitTiling(video, canvas, container, stream.video, settings.portraitColumns);
  const tiled = columns > 1;
  const [progress, setProgress] = useState({ time: 0, duration: 0, paused: false });
  const updateProgress = () => {
    const v = video.current;
    if (v && controls)
      setProgress({
        time: v.currentTime,
        duration: Number.isFinite(v.duration) ? v.duration : 0,
        paused: v.paused,
      });
  };
  useEffect(updateProgress, [controls, stream.video]);
  const callbacks = useRef({ onPlaying, onEnded, onError });
  callbacks.current = { onPlaying, onEnded, onError };
  const reportPlayError = (error: Error) => {
    if (error.name === 'AbortError') return;
    callbacks.current.onError?.(
      new Error(
        error.name === 'NotAllowedError'
          ? '播放器未获准开始播放，请重试'
          : error.name === 'NotSupportedError'
            ? '媒体源不可用或格式不受支持，请重试或更换视频'
            : '播放器无法开始播放，请重试',
      ),
    );
  };
  const playAudio = () => {
    const a = audio.current;
    if (a && !video.current?.paused && !video.current?.muted)
      a.play().catch((error) => {
        if (a.isConnected && settings.volume > 0) reportPlayError(error);
      });
  };
  useEffect(() => {
    const v = video.current;
    if (!v) return;
    let cancelled = false;
    if (paused) {
      v.pause();
      audio.current?.pause();
    } else
      v.play().catch((error) => {
        if (!cancelled) reportPlayError(error);
      });
    return () => {
      cancelled = true;
    };
  }, [stream.video, paused]);
  useEffect(() => {
    for (const media of [video.current, audio.current])
      if (media) {
        media.volume = settings.volume / 100;
        media.muted = settings.volume === 0;
      }
    if (settings.volume > 0) playAudio();
    else audio.current?.pause();
  }, [settings.volume, stream.video]);
  useEffect(() => {
    const v = video.current,
      a = audio.current;
    return () => {
      for (const media of [v, a]) {
        if (!media) continue;
        media.pause();
        media.removeAttribute('src');
        media.load();
      }
    };
  }, []);
  return (
    <div ref={container} className={`media-player ${tiled ? 'is-tiled' : ''}`} data-columns={columns}>
      <video
        ref={video}
        src={stream.video}
        controls={controls && !tiled}
        autoPlay={!paused}
        muted={settings.volume === 0}
        playsInline
        style={{ objectFit: settings.fit }}
        onPlaying={() => {
          updateProgress();
          playAudio();
          callbacks.current.onPlaying?.();
        }}
        onPause={() => {
          audio.current?.pause();
          updateProgress();
        }}
        onLoadedMetadata={updateProgress}
        onWaiting={() => audio.current?.pause()}
        onSeeking={() => {
          if (audio.current && video.current) audio.current.currentTime = video.current.currentTime;
        }}
        onSeeked={updateProgress}
        onTimeUpdate={() => {
          updateProgress();
          const a = audio.current,
            v = video.current;
          if (a && v && !v.muted && Math.abs(a.currentTime - v.currentTime) > 0.35)
            a.currentTime = v.currentTime;
        }}
        onVolumeChange={() => {
          const a = audio.current,
            v = video.current;
          if (a && v) {
            a.volume = v.volume;
            a.muted = v.muted;
            if (v.muted || v.volume === 0) a.pause();
            else playAudio();
          }
        }}
        onEnded={() => {
          audio.current?.pause();
          callbacks.current.onEnded?.();
        }}
        onError={(event) => callbacks.current.onError?.(mediaError(event.currentTarget))}
      />
      <canvas ref={canvas} className="portrait-tiles" aria-hidden="true" />
      {progressBar && <WallpaperProgress video={video} source={stream.video} />}
      {tiled && controls && (
        <div className="tiled-controls">
          <button
            aria-label={progress.paused ? '继续预览' : '暂停预览'}
            onClick={() => {
              const v = video.current;
              if (!v) return;
              if (v.paused) void v.play().catch(reportPlayError);
              else v.pause();
            }}
          >
            {progress.paused ? <Play size={17} /> : <Pause size={17} />}
          </button>
          <input
            aria-label="预览播放进度"
            type="range"
            min={0}
            max={progress.duration || 1}
            step={0.1}
            value={progress.time}
            onChange={(e) => {
              if (video.current) video.current.currentTime = Number(e.target.value);
              updateProgress();
            }}
          />
          <span>{columns} 联屏</span>
        </div>
      )}
      {stream.audio && (controls || settings.volume > 0) && (
        <audio
          ref={audio}
          src={stream.audio}
          preload={settings.volume > 0 ? 'auto' : 'none'}
          onLoadedMetadata={(event) => {
            if (video.current) event.currentTarget.currentTime = video.current.currentTime;
            playAudio();
          }}
          muted={settings.volume === 0}
          onError={(event) => callbacks.current.onError?.(mediaError(event.currentTarget))}
        />
      )}
    </div>
  );
}
