// Preload da janela OCULTA do player (music.youtube.com).
// Não expõe nada à página: só observa o <video>, aplica EQ/volume via Web Audio e conversa com o main por IPC.
const { ipcRenderer } = require("electron");

const FREQS = [60, 250, 1000, 4000, 14000];
const END_MARGIN_S = 0.15; // pausa um pouco antes do fim da faixa (o YouTube emenda a próxima no mesmo <video>)

let settings = { eq: [0, 0, 0, 0, 0], volume: 0.8, autoplay: true };
let ctx = null;
let filters = [];
let gainNode = null;
let analyser = null;
let video = null;
let graphOk = false; // cadeia Web Audio montada com sucesso
let endedSent = false;
let hijacked = false; // a página pulou sozinha para outra faixa da fila do YouTube
let songDuration = 0; // duração da faixa pedida; o <video> cresce quando o YouTube anexa a próxima (gapless)
let firstPlayHandled = false;
const expectedId = new URLSearchParams(location.search).get("v") || "";

const isAd = () => !!document.querySelector("#movie_player.ad-showing");
const currentId = () => new URLSearchParams(location.search).get("v") || "";

function lockDuration() {
  // Durante anúncio o <video> tem a duração do anúncio: travar agora cortaria a faixa real
  if (songDuration || !video || currentId() !== expectedId || isAd()) return;
  if (Number.isFinite(video.duration) && video.duration > 0) songDuration = video.duration;
}

function emit(extra = {}) {
  if (!video || hijacked) return;
  lockDuration();
  ipcRenderer.send("player:state", {
    videoId: expectedId,
    playing: !video.paused && !video.ended,
    currentTime: Number.isFinite(video.currentTime) ? Math.min(video.currentTime, songDuration || Infinity) : 0,
    duration: songDuration || (Number.isFinite(video.duration) ? video.duration : 0),
    buffering: !video.paused && video.readyState < 3,
    ad: isAd(),
    ended: false,
    ...extra
  });
}

function applySettings() {
  const vol = Math.max(0, Math.min(1, settings.volume));
  if (graphOk && gainNode) gainNode.gain.value = vol;
  else if (video) video.volume = vol; // Web Audio indisponível: volume direto no <video> (sem EQ)
  filters.forEach((f, i) => {
    f.gain.value = Number(settings.eq[i]) || 0;
  });
}

// source -> 5 biquads -> gain (volume) -> analyser -> saída
function buildGraph(el) {
  if (!ctx) {
    ctx = new AudioContext();
    analyser = ctx.createAnalyser();
    analyser.fftSize = 64;
    gainNode = ctx.createGain();
    filters = FREQS.map((freq, idx) => {
      const f = ctx.createBiquadFilter();
      f.type = idx === 0 ? "lowshelf" : idx === FREQS.length - 1 ? "highshelf" : "peaking";
      if (f.type === "peaking") f.Q.value = 1.0;
      f.frequency.value = freq;
      return f;
    });
    let last = filters[0];
    filters.slice(1).forEach((f) => {
      last.connect(f);
      last = f;
    });
    last.connect(gainNode);
    gainNode.connect(analyser);
    analyser.connect(ctx.destination);
  }
  const source = ctx.createMediaElementSource(el);
  source.connect(filters[0]);
  graphOk = true;
  el.volume = 1; // o volume real é o GainNode; evita brigar com o slider do YouTube
  applySettings();
  ctx.resume().catch(() => {});
}

function attach(el) {
  video = el;
  try {
    buildGraph(el);
  } catch (err) {
    console.warn("[YiMusic player] Web Audio indisponível:", err?.message);
    applySettings();
  }

  el.addEventListener("volumechange", () => {
    if (graphOk) {
      if (el.volume !== 1) el.volume = 1;
    } else {
      const want = Math.max(0, Math.min(1, settings.volume));
      if (Math.abs(el.volume - want) > 0.001) el.volume = want;
    }
    if (el.muted) el.muted = false;
  });
  el.addEventListener("play", () => {
    if (!firstPlayHandled) {
      firstPlayHandled = true;
      if (!settings.autoplay) el.pause();
    }
    emit();
  });
  for (const type of ["playing", "pause", "waiting", "durationchange", "loadedmetadata", "seeked"]) {
    el.addEventListener(type, () => emit());
  }
  el.addEventListener("timeupdate", () => emit());
  el.addEventListener("seeking", () => {
    if ((songDuration || el.duration) - el.currentTime > 1) endedSent = false;
  });
  el.addEventListener("ended", () => finishTrack());
  el.addEventListener("error", () => {
    emit({ playing: false, error: `Erro de mídia (${el.error?.code ?? "?"})` });
  });
  emit();
}

// Avisa o app que a faixa acabou e silencia o <video> para a fila do YouTube não tocar por cima
function finishTrack() {
  if (endedSent || isAd() || !video) return;
  endedSent = true;
  video.pause();
  const wasHijacked = hijacked;
  hijacked = false; // libera o envio deste último estado
  emit({ playing: false, ended: true, currentTime: songDuration });
  hijacked = wasHijacked;
}

// Fim da faixa: a duração fixa (ou a troca de vídeo pela própria página) marca a fronteira
setInterval(() => {
  if (!video) return;
  if (currentId() !== expectedId) {
    if (!hijacked) {
      finishTrack();
      // Com anúncio ativo finishTrack adia o aviso: só para de emitir depois de avisar de fato
      hijacked = endedSent;
    }
    if (!isAd()) video.pause();
    return;
  }
  if (endedSent || isAd() || video.paused) return;
  lockDuration();
  if (songDuration > 2 && songDuration - video.currentTime < END_MARGIN_S) finishTrack();
}, 50);

// Espectro para o visualizador (~30 fps, só enquanto toca)
setInterval(() => {
  if (!analyser || !video || video.paused) return;
  const data = new Uint8Array(analyser.frequencyBinCount);
  analyser.getByteFrequencyData(data);
  ipcRenderer.send("player:spectrum", data);
}, 33);

ipcRenderer.on("player:cmd", (_event, cmd) => {
  if (!cmd || typeof cmd.type !== "string") return;
  switch (cmd.type) {
    case "play":
      if (ctx && ctx.state === "suspended") ctx.resume().catch(() => {});
      video?.play().catch(() => {});
      break;
    case "pause":
      video?.pause();
      break;
    case "seek":
      if (video && Number.isFinite(cmd.value)) {
        video.currentTime = Math.max(0, Math.min(cmd.value, (songDuration || Infinity) - 0.5));
        endedSent = false;
      }
      break;
    case "volume":
      settings.volume = Number(cmd.value) || 0;
      applySettings();
      break;
    case "eq":
      if (Array.isArray(cmd.value)) settings.eq = cmd.value.slice(0, 5).map(Number);
      applySettings();
      break;
    default:
  }
});

// Espera o <video> aparecer (a página monta o player depois do carregamento)
async function boot() {
  try {
    const initial = await ipcRenderer.invoke("player:ready");
    if (initial) settings = { ...settings, ...initial };
  } catch {
    // segue com os padrões
  }
  const started = Date.now();
  const timer = setInterval(() => {
    const el = document.querySelector("video");
    if (el) {
      clearInterval(timer);
      attach(el);
    } else if (Date.now() - started > 30000) {
      clearInterval(timer);
      ipcRenderer.send("player:state", { videoId: currentId(), playing: false, currentTime: 0, duration: 0, buffering: false, ad: false, ended: false, error: "Player do YouTube Music não carregou." });
    }
  }, 250);
}
boot();
