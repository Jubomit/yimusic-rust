(() => {
  if (window.top !== window || location.hostname !== "music.youtube.com") return;
  const TOKEN = "__YIMUSIC_TOKEN__";
  const ipc = window.__TAURI_INTERNALS__;
  if (!ipc || typeof ipc.invoke !== "function") return;
  const invoke = ipc.invoke.bind(ipc);
  const encoder = new TextEncoder();
  const sendRaw = (cmd, value, max) => {
    const data = encoder.encode(JSON.stringify(value));
    return data.length <= max ? invoke(cmd, data).catch(() => {}) : Promise.resolve();
  };

  const origAdd = EventTarget.prototype.addEventListener;
  EventTarget.prototype.addEventListener = function (type, ...rest) {
    if (type === "beforeunload" && this === window) return;
    return origAdd.call(this, type, ...rest);
  };
  Object.defineProperty(window, "onbeforeunload", { get: () => null, set: () => {}, configurable: false });

  const FREQS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
  const EQ_Q = 1.41;
  const END_MARGIN_S = 0.15;
  const END_FADE_S = 0.08;
  const END_SAFETY_S = 0.15;
  const END_FALLBACK_S = 0.4;
  const FADE_IN_S = 0.3;
  const NORM_TARGET_LKFS = -14;
  const NORM_TAU_S = 0.08;

  let settings = { eq: FREQS.map(() => 0), preamp: 0, volume: 0.8, normalize: true, rate: 1, compressor: false, autoplay: true, visualizer: false, at: 0 };
  let preloaded = false;
  let ctx = null;
  let preampNode = null;
  let filters = [];
  let compressorNode = null;
  let volGain = null;
  let endGain = null;
  let normNode = null;
  let analyser = null;
  let video = null;
  const routed = new WeakSet();
  const mainWired = new WeakSet();
  const foreignWired = new WeakSet();
  let endedSent = false;
  let silenced = false;
  let hijacked = false;
  let songDuration = 0;
  let firstPlayHandled = false;
  let pendingFadeIn = false;
  let lastTime = 0;
  const expectedId = new URLSearchParams(location.search).get("v") || "";

  const SKIP = ".ytp-ad-skip-button-modern, .ytp-ad-skip-button, .ytp-skip-ad-button";
  function skipButton() {
    if (!isAd()) return null;
    const visible = [...document.querySelectorAll(SKIP)].find((b) => b.offsetParent !== null && b.offsetWidth > 0 && !b.disabled);
    return visible ?? null;
  }
  function skipPoint() {
    const button = skipButton();
    if (!button) return null;
    button.scrollIntoView({ block: "nearest" });
    const r = button.getBoundingClientRect();
    const x = r.left + r.width / 2;
    const y = r.top + r.height / 2;
    const hit = document.elementFromPoint(x, y);
    return hit && button.contains(hit) ? { x, y } : null;
  }
  let lowered = false;
  function lowerVideo() {
    if (lowered || !isSong()) return;
    try {
      document.querySelector("#movie_player").setPlaybackQualityRange("tiny", "tiny");
      lowered = true;
    } catch {}
  }

  const isAd = () => !!document.querySelector("#movie_player.ad-showing");
  const currentId = () => new URLSearchParams(location.search).get("v") || "";

  let pendingAt = 0;
  let pendingTries = 0;
  let pendingSince = 0;
  function isSong() {
    if (!video || isAd() || currentId() !== expectedId) return false;
    if (songDuration) return Math.abs(video.duration - songDuration) < 2.5;
    try {
      const mp = document.querySelector("#movie_player");
      const length = Number(mp.getPlayerResponse()?.videoDetails?.lengthSeconds);
      return length > 0 && Math.abs(video.duration - length) < 2.5;
    } catch {
      return false;
    }
  }
  function applyPendingAt() {
    if (!pendingAt || !isSong() || video.currentTime <= 0) return;
    const at = Math.min(pendingAt, video.duration - 0.5);
    if (Math.abs(video.currentTime - at) < 3 || pendingTries >= 8) {
      pendingAt = 0;
      pendingTries = 0;
      return;
    }
    if (Date.now() - pendingSince < 700) return;
    pendingSince = Date.now();
    pendingTries += 1;
    const mp = document.querySelector("#movie_player");
    if (typeof mp?.seekTo === "function") mp.seekTo(at, true);
    else video.currentTime = at;
  }

  function lockDuration() {
    if (songDuration || !isSong()) return;
    if (Number.isFinite(video.duration) && video.duration > 0) {
      songDuration = video.duration;
      fetchPreciseEnd();
    }
  }

  let preciseEnd = 0;
  let preciseTries = 0;
  let trackLkfs = null;
  function readPlayerResponse() {
    try {
      const mp = document.querySelector("#movie_player");
      if (!mp || typeof mp.getPlayerResponse !== "function" || mp.getVideoData?.().video_id !== expectedId) return null;
      const pr = mp.getPlayerResponse();
      const f = (pr?.streamingData?.adaptiveFormats || [])
        .filter((x) => String(x.mimeType).startsWith("audio/"))
        .map((x) => Number(x.approxDurationMs))
        .filter((n) => n > 0);
      const a = pr?.playerConfig?.audioConfig || {};
      const lkfs = [a.trackAbsoluteLoudnessLkfs, a.perceptualLoudnessDb, Number.isFinite(a.loudnessDb) ? a.loudnessDb - 7 : NaN]
        .map(Number)
        .find((n) => Number.isFinite(n));
      return { ms: f.length ? Math.min(...f) : 0, lkfs: lkfs ?? null };
    } catch {
      return null;
    }
  }
  function fetchPreciseEnd() {
    if ((preciseEnd && trackLkfs !== null) || preciseTries >= 10 || !/^[\w-]{6,20}$/.test(expectedId)) return;
    if (songDuration) preciseTries += 1;
    const info = readPlayerResponse();
    if (info && trackLkfs === null && Number.isFinite(info.lkfs) && info.lkfs > -70 && info.lkfs < 10) {
      trackLkfs = info.lkfs;
      applyNormalize();
    }
    const s = Number(info?.ms) / 1000;
    if (!preciseEnd && s > 2 && songDuration && Math.abs(s - songDuration) < 2) {
      preciseEnd = s;
      scheduleEndMute(true);
    }
  }

  function cutTime() {
    if (!songDuration) return 0;
    return preciseEnd ? Math.min(songDuration, preciseEnd) - END_SAFETY_S : songDuration - END_FALLBACK_S;
  }

  function emit(extra = {}) {
    if (!video || hijacked || preloaded) return;
    lockDuration();
    const atEnd = silenced && endedSent && songDuration > 0;
    sendRaw("player_state", {
      videoId: expectedId,
      playing: !video.paused && !video.ended,
      currentTime: atEnd ? songDuration : Number.isFinite(video.currentTime) ? Math.min(video.currentTime, songDuration || Infinity) : 0,
      duration: songDuration || (Number.isFinite(video.duration) ? video.duration : 0),
      buffering: !video.paused && video.readyState < 3,
      ad: isAd(),
      skippable: !!skipButton(),
      ended: false,
      ...extra
    }, 4096);
  }

  const graphOk = () => !!(ctx && volGain && endGain && video && routed.has(video));

  function applyNormalize() {
    if (!ctx || !normNode) return;
    const gain = settings.normalize && trackLkfs !== null ? Math.min(1, 10 ** ((NORM_TARGET_LKFS - trackLkfs) / 20)) : 1;
    normNode.gain.setTargetAtTime(gain, ctx.currentTime, NORM_TAU_S);
  }

  function applyCompressor() {
    if (!ctx || !compressorNode) return;
    const t = ctx.currentTime;
    compressorNode.threshold.setTargetAtTime(settings.compressor ? -24 : 0, t, 0.05);
    compressorNode.ratio.setTargetAtTime(settings.compressor ? 4 : 1, t, 0.05);
  }
  const mediaElements = () => document.querySelectorAll("video, audio");

  function applyVolume() {
    const vol = silenced || preloaded ? 0 : Math.max(0, Math.min(1, settings.volume));
    if (ctx && volGain) volGain.gain.setTargetAtTime(vol, ctx.currentTime, 0.03);
    for (const el of mediaElements()) {
      if (!routed.has(el) && Math.abs(el.volume - vol) > 0.001) el.volume = vol;
    }
  }

  function finite(value, previous, min, max) {
    const n = typeof value === "number" ? value : Number(value);
    if (!Number.isFinite(n)) return previous;
    return Math.min(max, Math.max(min, n));
  }

  function sanitizeSettings(prev, next) {
    const out = { ...prev, ...next };
    out.volume = finite(out.volume, prev.volume, 0, 1);
    out.preamp = finite(out.preamp, prev.preamp, -12, 12);
    out.rate = finite(out.rate, prev.rate, 0.5, 2);
    out.at = finite(out.at, 0, 0, 86400);
    const eq = Array.isArray(out.eq) ? out.eq : prev.eq;
    out.eq = FREQS.map((_, i) => finite(eq[i], prev.eq[i] ?? 0, -12, 12));
    return out;
  }

  function keepRate(el) {
    if (!el || !Number.isFinite(settings.rate) || settings.rate <= 0) return;
    const rate = isAd() ? 1 : settings.rate;
    if (el.playbackRate !== rate) el.playbackRate = rate;
  }

  function applySettings() {
    applyVolume();
    if (graphOk()) scheduleEndMute(true);
    keepRate(video);
    if (ctx && preampNode) {
      const db = finite(settings.preamp, 0, -12, 12);
      preampNode.gain.setTargetAtTime(10 ** (db / 20), ctx.currentTime, 0.04);
    }
    filters.forEach((f, i) => {
      f.gain.value = finite(settings.eq[i], f.gain.value, -12, 12);
    });
    applyNormalize();
    applyCompressor();
  }

  let scheduledEnd = 0;
  let fadeEnd = 0;
  function scheduleEndMute(force = false) {
    if (!graphOk()) return;
    const g = endGain.gain;
    const now = ctx.currentTime;
    lockDuration();
    const active = !silenced && video && !video.paused && video.readyState >= 3 && !isAd() && songDuration > 2 && currentId() === expectedId;
    const left = active ? (cutTime() - video.currentTime) / (video.playbackRate || 1) : 0;
    const end = active ? now + Math.max(0, left) : 0;
    if (!force && active && scheduledEnd && Math.abs(end - scheduledEnd) < 0.05) return;
    if (typeof g.cancelAndHoldAtTime === "function") g.cancelAndHoldAtTime(now);
    else g.cancelScheduledValues(now);
    const settle = () => {
      if (pendingFadeIn) {
        g.setValueAtTime(0, now);
        if (!video || video.paused || video.readyState < 3) return;
        pendingFadeIn = false;
        fadeEnd = now + FADE_IN_S;
      }
      if (fadeEnd > now) {
        g.linearRampToValueAtTime(1, fadeEnd);
        return;
      }
      g.setValueAtTime(1, now);
    };
    if (!active) {
      scheduledEnd = 0;
      const pastEnd = songDuration > 2 && video && !isAd() && video.currentTime >= cutTime();
      if (silenced || hijacked || currentId() !== expectedId || pastEnd) {
        g.linearRampToValueAtTime(0, now + 0.02);
        return;
      }
      settle();
      return;
    }
    scheduledEnd = end;
    if (left <= END_FADE_S) {
      g.setValueAtTime(left <= 0 ? 0 : 1, now);
      if (left > 0) g.linearRampToValueAtTime(0, end);
      return;
    }
    settle();
    g.setValueAtTime(1, end - END_FADE_S);
    g.linearRampToValueAtTime(0, end);
  }

  function route(el) {
    if (routed.has(el)) return true;
    try {
      ensureGraph();
      const source = ctx.createMediaElementSource(el);
      source.connect(preampNode);
      routed.add(el);
      el.volume = 1;
      ctx.resume().catch(() => {});
      return true;
    } catch (err) {
      console.warn("[YiMusic player] Web Audio indisponível:", err?.message);
      return false;
    }
  }

  function ensureGraph() {
    if (ctx) return;
    ctx = new AudioContext();
    analyser = ctx.createAnalyser();
    analyser.fftSize = 64;
    preampNode = ctx.createGain();
    volGain = ctx.createGain();
    endGain = ctx.createGain();
    normNode = ctx.createGain();
    compressorNode = ctx.createDynamicsCompressor();
    compressorNode.knee.value = 30;
    compressorNode.attack.value = 0.003;
    compressorNode.release.value = 0.25;
    filters = FREQS.map((freq) => {
      const f = ctx.createBiquadFilter();
      f.type = "peaking";
      f.Q.value = EQ_Q;
      f.frequency.value = freq;
      return f;
    });
    preampNode.connect(filters[0]);
    let last = filters[0];
    filters.slice(1).forEach((f) => {
      last.connect(f);
      last = f;
    });
    last.connect(compressorNode);
    compressorNode.connect(normNode);
    normNode.connect(volGain);
    volGain.connect(endGain);
    endGain.connect(analyser);
    analyser.connect(ctx.destination);
  }

  function attach(el) {
    video = el;
    route(el);
    applySettings();
    if (mainWired.has(el)) {
      emit();
      return;
    }
    mainWired.add(el);
    const on = (type, fn) =>
      el.addEventListener(type, () => {
        if (el === video) fn();
      });

    el.addEventListener("volumechange", () => {
      if (routed.has(el)) {
        if (el.volume !== 1) el.volume = 1;
      } else {
        const want = silenced || preloaded ? 0 : Math.max(0, Math.min(1, settings.volume));
        if (Math.abs(el.volume - want) > 0.001) el.volume = want;
      }
      if (el.muted) el.muted = false;
    });
    on("play", () => {
      if (trackLkfs === null) fetchPreciseEnd();
      if (preloaded) {
        lockDuration();
        if (!isAd()) {
          el.pause();
          if (el.currentTime > 0) el.currentTime = 0;
        }
        return;
      }
      if (silenced) {
        el.pause();
        return;
      }
      if (!firstPlayHandled && !isAd()) {
        firstPlayHandled = true;
        pendingFadeIn = true;
        if (!settings.autoplay) el.pause();
      }
      emit();
      scheduleEndMute(true);
    });
    for (const type of ["playing", "pause", "waiting", "durationchange", "loadedmetadata", "seeked", "ratechange"]) {
      on(type, () => {
        emit();
        scheduleEndMute(type !== "durationchange" && type !== "waiting");
      });
    }
    on("timeupdate", () => {
      applyPendingAt();
      lowerVideo();
      if (Number.isFinite(el.currentTime) && el.currentTime > 0) lastTime = el.currentTime;
      keepRate(el);
      if ((songDuration && !preciseEnd) || trackLkfs === null) fetchPreciseEnd();
      emit();
      scheduleEndMute();
    });
    on("seeking", () => {
      if ((songDuration || el.duration) - el.currentTime > 1) endedSent = false;
    });
    on("ended", () => finishTrack());
    on("loadstart", () => {
      if (!songDuration || isAd()) return;
      if (!endedSent && songDuration - lastTime > 5) return;
      finishTrack();
      if (!endedSent) return;
      hijacked = true;
      el.pause();
    });
    on("error", () => {
      emit({ playing: false, error: `Erro de mídia (${el.error?.code ?? "?"})` });
    });
    emit();
  }

  function watchForeign(el) {
    if (el === video || foreignWired.has(el)) return;
    foreignWired.add(el);
    route(el);
    applySettings();
    el.addEventListener("play", () => {
      if (el === video || isAd()) return;
      if (silenced || hijacked || currentId() !== expectedId || (video && video.isConnected && !video.paused)) {
        el.pause();
        return;
      }
      attach(el);
    });
  }

  function scanMedia() {
    const all = mediaElements();
    for (const el of all) watchForeign(el);
    if (!video || video.isConnected) return;
    const next = [...all].find((el) => el.tagName === "VIDEO");
    if (next) attach(next);
  }

  function finishTrack() {
    if (endedSent || isAd() || !video) return;
    endedSent = true;
    silenced = true;
    applySettings();
    video.pause();
    const wasHijacked = hijacked;
    hijacked = false;
    emit({ playing: false, ended: true, currentTime: songDuration });
    hijacked = wasHijacked;
    stopHeartbeat();
  }

  function failUnavailable() {
    if (endedSent || !video) return;
    endedSent = true;
    silenced = true;
    applySettings();
    video.pause();
    emit({ playing: false, ended: false, unavailable: true, error: "Faixa indisponível no YouTube Music." });
    stopHeartbeat();
  }

  const STALL_MS = 20000;
  let wantPlay = false;
  let progressAt = Date.now();
  let progressTime = -1;
  function watchProgress() {
    const at = Date.now();
    if (!wantPlay || preloaded || endedSent || hijacked || video.currentTime !== progressTime) {
      progressTime = video.currentTime;
      progressAt = at;
      return;
    }
    if (at - progressAt < STALL_MS) return;
    progressAt = at;
    emit({ playing: false, stalled: true, error: "A música parou de carregar." });
  }

  let endTick = 0;
  setInterval(() => {
    if (video) watchProgress();
    if (!video || preloaded) return;
    if (video.paused && endTick++ % 5) return;
    scanMedia();
    if (currentId() !== expectedId) {
      if (!hijacked && !isAd() && (!songDuration || lastTime < 1)) {
        failUnavailable();
        hijacked = true;
      } else if (!hijacked) {
        finishTrack();
        hijacked = endedSent;
      }
      if (!isAd()) video.pause();
      return;
    }
    if (endedSent || isAd() || video.paused) return;
    lockDuration();
    if (songDuration > 2 && cutTime() - video.currentTime < END_MARGIN_S) finishTrack();
  }, 250);

  let heartbeat = null;
  function startHeartbeat() {
    if (heartbeat) return;
    heartbeat = setInterval(() => {
      if (video && video.paused) emit();
    }, 1000);
  }
  function stopHeartbeat() {
    clearInterval(heartbeat);
    heartbeat = null;
  }

  setInterval(() => {
    if (!settings.visualizer || !analyser || !video || video.paused || preloaded) return;
    const data = new Uint8Array(analyser.frequencyBinCount);
    analyser.getByteFrequencyData(data);
    if (data.length <= 256) invoke("player_spectrum", data).catch(() => {});
  }, 33);

  function onCommand(cmd) {
    if (!cmd || typeof cmd.type !== "string") return;
    startHeartbeat();
    switch (cmd.type) {
      case "play":
        if (silenced) break;
        wantPlay = true;
        if (!video || !firstPlayHandled) settings.autoplay = true;
        if (ctx && ctx.state === "suspended") ctx.resume().catch(() => {});
        video?.play().catch(() => {});
        break;
      case "pause":
        wantPlay = false;
        if (!video || !firstPlayHandled) settings.autoplay = false;
        for (const el of mediaElements()) el.pause();
        break;
      case "seek":
        if (Number.isFinite(cmd.value) && !isSong()) {
          pendingAt = Math.max(0, cmd.value);
          pendingTries = 0;
          break;
        }
        if (video && Number.isFinite(cmd.value)) {
          pendingAt = 0;
          video.currentTime = Math.max(0, Math.min(cmd.value, (songDuration || Infinity) - 0.5));
          endedSent = false;
          if (silenced && !hijacked && currentId() === expectedId) {
            silenced = false;
            applySettings();
          }
        }
        break;
      case "volume":
        settings.volume = finite(cmd.value, settings.volume, 0, 1);
        applyVolume();
        break;
      case "eq":
        if (Array.isArray(cmd.value)) {
          settings.eq = cmd.value.slice(0, FREQS.length).map((v, i) => finite(v, settings.eq[i] ?? 0, -12, 12));
        }
        applySettings();
        break;
      case "preamp":
        settings.preamp = finite(cmd.value, settings.preamp, -12, 12);
        applySettings();
        break;
      case "normalize":
        settings.normalize = cmd.value === true;
        applyNormalize();
        break;
      case "rate":
        settings.rate = finite(cmd.value, settings.rate, 0.5, 2);
        applySettings();
        break;
      case "compressor":
        settings.compressor = cmd.value === true;
        applyCompressor();
        break;
      case "visualizer":
        settings.visualizer = cmd.value === true;
        break;
      case "activate": {
        const next = cmd.value && typeof cmd.value === "object" ? cmd.value : {};
        settings = sanitizeSettings(settings, next);
        preloaded = false;
        silenced = false;
        endedSent = false;
        pendingFadeIn = true;
        applySettings();
        if (video) {
          firstPlayHandled = true;
          pendingAt = settings.at;
          if (!pendingAt && isSong() && video.currentTime > 0.35) video.currentTime = 0;
          wantPlay = settings.autoplay;
          if (settings.autoplay) {
            if (ctx && ctx.state === "suspended") ctx.resume().catch(() => {});
            video.play().catch(() => {});
          } else {
            video.pause();
          }
          emit();
          scheduleEndMute(true);
        }
        break;
      }
      default:
    }
  }
  Object.defineProperty(window, `__yimusic_${TOKEN}`, { value: onCommand, writable: false, configurable: false, enumerable: false });

  Object.defineProperty(window, `__yimusic_skip_${TOKEN}`, { value: skipPoint, writable: false, configurable: false, enumerable: false });

  function signedIn() {
    try {
      const value = window.ytcfg?.get?.("LOGGED_IN");
      return typeof value === "boolean" ? value : null;
    } catch {
      return null;
    }
  }

  async function boot() {
    try {
      const initial = await invoke("player_ready", { signedIn: signedIn() });
      if (initial) {
        settings = sanitizeSettings(settings, initial);
        preloaded = initial.preloaded === true;
        pendingAt ||= settings.at;
        wantPlay ||= settings.autoplay && !preloaded;
      }
    } catch {
    }
    const started = Date.now();
    const timer = setInterval(() => {
      const el = document.querySelector("video");
      if (el) {
        clearInterval(timer);
        attach(el);
      } else if (Date.now() - started > 30000) {
        clearInterval(timer);
        sendRaw("player_state", {
          videoId: currentId(), playing: false, currentTime: 0, duration: 0, buffering: false, ad: false, ended: false, stalled: true, error: "Player do YouTube Music não carregou."
        }, 4096);
      }
    }, 250);
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", boot, { once: true });
  else boot();
})();
