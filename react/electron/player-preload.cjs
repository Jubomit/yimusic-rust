// Preload da janela OCULTA do player (music.youtube.com).
// Não expõe nada à página: só observa o <video>, aplica EQ/volume via Web Audio e conversa com o main por IPC.
const { ipcRenderer, webFrame } = require("electron");

const FREQS = [60, 250, 1000, 4000, 14000];
const END_MARGIN_S = 0.15; // pausa um pouco antes do fim da faixa (o YouTube emenda a próxima no mesmo <video>)
const END_FADE_S = 0.08; // rampa curta até o silêncio no fim exato da faixa (sem estalo)
const END_SAFETY_S = 0.15; // folga: approxDurationMs pode passar ~30 ms da fronteira real
const END_FALLBACK_S = 0.4; // sem duração precisa: a duração do <video> é arredondada, corta antes
const FADE_IN_S = 0.3; // fade-in no começo de cada faixa nova (sobe do silêncio até o volume em ~300 ms)
// Normalização: alvo de -14 LKFS (padrão de streaming), só atenua (reforçar exigiria limitador contra clipping).
// O YouTube mede contra -7 LKFS e só atenua acima disso, o que quase não muda nada na prática.
const NORM_TARGET_LKFS = -14;
const NORM_TAU_S = 0.08;

let settings = { eq: [0, 0, 0, 0, 0], preamp: 0, volume: 0.8, normalize: true, rate: 1, compressor: false, autoplay: true };
let preloaded = false; // janela aquecida em segundo plano: fica muda e pausada até receber "activate"
let mediaSessionInstalled = false;
let ctx = null;
let preampNode = null; // pré-amplificação em dB antes dos 5 filtros (evita saturação com reforço de bandas)
let filters = [];
let compressorNode = null; // compressor de áudio (entre o EQ e a normalização; desligado fica transparente)
let volGain = null; // só o volume (setTargetAtTime: arrastar o slider nunca cancela automação nem estala)
let endGain = null; // automação do fim (fade-in e corte no fim da faixa; o volume não mexe aqui)
let normNode = null; // normalização de volume (entre o EQ e o volume)
let analyser = null;
let video = null; // <video> da faixa pedida (o YouTube pode trocar o elemento: ver scanMedia)
const routed = new WeakSet(); // elementos ligados à cadeia Web Audio (volume/EQ/fim valem para eles)
const mainWired = new WeakSet(); // elementos que já receberam os ouvintes de attach()
const foreignWired = new WeakSet(); // elementos vigiados por watchForeign()
let endedSent = false;
let silenced = false; // faixa acabou: volume 0 e play() bloqueado até a página recarregar (autoplay do YouTube)
let hijacked = false; // a página pulou sozinha para outra faixa da fila do YouTube
let songDuration = 0; // duração da faixa pedida; o <video> cresce quando o YouTube anexa a próxima (gapless)
let firstPlayHandled = false;
let pendingFadeIn = false; // fade-in do começo da faixa pendente (aplicado no próximo agendamento de volume)
let lastTime = 0; // última posição conhecida (no loadstart o currentTime já voltou a 0)
const expectedId = new URLSearchParams(location.search).get("v") || "";
// [FEATURE:DOWNLOADS] INÍCIO — detecta reprodução offline local via protocolo yimusic-media://
const IS_LOCAL_MEDIA = location.protocol === "yimusic-media:";
// [FEATURE:DOWNLOADS] FIM

const isAd = () => !!document.querySelector("#movie_player.ad-showing");
const currentId = () => new URLSearchParams(location.search).get("v") || "";

function lockDuration() {
  // Durante anúncio o <video> tem a duração do anúncio: travar agora cortaria a faixa real
  if (songDuration || !video || currentId() !== expectedId || isAd()) return;
  if (Number.isFinite(video.duration) && video.duration > 0) {
    songDuration = video.duration;
    fetchPreciseEnd();
  }
}

// A duração do <video> é o lengthSeconds arredondado (ex.: 165), mas o áudio real acaba antes
// (ex.: 164,956 s) e o YouTube emenda a próxima faixa exatamente ali. A duração precisa
// (approxDurationMs do áudio) só existe no player da página: lida no mundo principal.
let preciseEnd = 0;
let preciseTries = 0;
let preciseBusy = false;
let trackLkfs = null; // loudness da faixa (LKFS) vinda do mesmo player response
async function fetchPreciseEnd() {
  // [FEATURE:DOWNLOADS] INÍCIO — em mídia offline o LKFS vem do atributo salvo no HTML local e não há gapless do YouTube
  if (IS_LOCAL_MEDIA) {
    // data-lkfs vazio = sem loudness salva: Number("") seria 0 LKFS e atenuaria a faixa em 14 dB
    const lkfsAttr = video?.dataset?.lkfs;
    const rawLkfs = lkfsAttr ? Number(lkfsAttr) : NaN;
    if (trackLkfs === null && Number.isFinite(rawLkfs) && rawLkfs > -70 && rawLkfs < 10) {
      trackLkfs = rawLkfs;
      applyNormalize();
    } else if (trackLkfs === null) {
      trackLkfs = NORM_TARGET_LKFS;
    }
    if (!preciseEnd && songDuration > 0) preciseEnd = songDuration;
    return;
  }
  // [FEATURE:DOWNLOADS] FIM
  if ((preciseEnd && trackLkfs !== null) || preciseBusy || preciseTries >= 10 || !/^[\w-]{6,20}$/.test(expectedId)) return;
  preciseBusy = true;
  // Tentativas só contam com a duração travada: a leitura da loudness começa antes (no play) e não pode
  // gastar as tentativas da duração precisa enquanto o player da página ainda nem respondeu
  if (songDuration) preciseTries += 1;
  try {
    const info = await webFrame.executeJavaScript(`(() => {
      try {
        const mp = document.querySelector("#movie_player");
        if (!mp || typeof mp.getPlayerResponse !== "function" || mp.getVideoData?.().video_id !== "${expectedId}") return null;
        const pr = mp.getPlayerResponse();
        const f = (pr?.streamingData?.adaptiveFormats || [])
          .filter((x) => String(x.mimeType).startsWith("audio/"))
          .map((x) => Number(x.approxDurationMs))
          .filter((n) => n > 0);
        const a = pr?.playerConfig?.audioConfig || {};
        const lkfs = [a.trackAbsoluteLoudnessLkfs, a.perceptualLoudnessDb, Number.isFinite(a.loudnessDb) ? a.loudnessDb - 7 : NaN]
          .map(Number).find((n) => Number.isFinite(n));
        return { ms: f.length ? Math.min(...f) : 0, lkfs: lkfs ?? null };
      } catch { return null; }
    })()`);
    if (info && trackLkfs === null && Number.isFinite(info.lkfs) && info.lkfs > -70 && info.lkfs < 10) {
      trackLkfs = info.lkfs;
      applyNormalize();
    }
    const s = Number(info?.ms) / 1000;
    // Só aceita valor coerente com a duração do <video> (evita dado de outra faixa)
    if (!preciseEnd && s > 2 && songDuration && Math.abs(s - songDuration) < 2) {
      preciseEnd = s;
      scheduleEndMute(true);
    }
  } catch {
    // tenta de novo no próximo timeupdate
  } finally {
    preciseBusy = false;
  }
}

// Instante (tempo do <video>) em que a faixa pedida deve estar em silêncio
function cutTime() {
  if (!songDuration) return 0;
  // [FEATURE:DOWNLOADS] INÍCIO — arquivo local toca até o último milissegundo real
  if (IS_LOCAL_MEDIA) return songDuration;
  // [FEATURE:DOWNLOADS] FIM
  return preciseEnd ? Math.min(songDuration, preciseEnd) - END_SAFETY_S : songDuration - END_FALLBACK_S;
}

function emit(extra = {}) {
  if (!video || hijacked || preloaded) return;
  lockDuration();
  // Depois do fim o <video> parou um pouco antes da fronteira: o app precisa ver a faixa como terminada
  const atEnd = silenced && endedSent && songDuration > 0;
  ipcRenderer.send("player:state", {
    videoId: expectedId,
    playing: !video.paused && !video.ended,
    currentTime: atEnd ? songDuration : Number.isFinite(video.currentTime) ? Math.min(video.currentTime, songDuration || Infinity) : 0,
    duration: songDuration || (Number.isFinite(video.duration) ? video.duration : 0),
    buffering: !video.paused && video.readyState < 3,
    ad: isAd(),
    ended: false,
    ...extra
  });
}

const graphOk = () => !!(ctx && volGain && endGain && video && routed.has(video));

// Ganho da normalização: só reduz faixas mais altas que o alvo; sem dado (ou desligada) fica em 1
function applyNormalize() {
  if (!ctx || !normNode) return;
  const gain = settings.normalize && trackLkfs !== null ? Math.min(1, 10 ** ((NORM_TARGET_LKFS - trackLkfs) / 20)) : 1;
  normNode.gain.setTargetAtTime(gain, ctx.currentTime, NORM_TAU_S);
}

// Compressor (depois do EQ, antes da normalização): ligado usa -24 dB / 4:1 (o makeup do
// DynamicsCompressorNode é o próprio comportamento do nó); desligado, razão 1:1 não comprime nada
function applyCompressor() {
  if (!ctx || !compressorNode) return;
  const t = ctx.currentTime;
  compressorNode.threshold.setTargetAtTime(settings.compressor ? -24 : 0, t, 0.05);
  compressorNode.ratio.setTargetAtTime(settings.compressor ? 4 : 1, t, 0.05);
}
const mediaElements = () => document.querySelectorAll("video, audio");

// Volume nos nós dedicados (volGain + elementos fora da cadeia). setTargetAtTime aproxima
// sem cancelar nada: arrastar o slider não reagenda a automação do fim nem estala.
function applyVolume() {
  const vol = silenced || preloaded ? 0 : Math.max(0, Math.min(1, settings.volume));
  if (ctx && volGain) volGain.gain.setTargetAtTime(vol, ctx.currentTime, 0.03);
  // Web Audio indisponível para algum elemento: volume direto nele (sem EQ)
  for (const el of mediaElements()) {
    if (!routed.has(el) && Math.abs(el.volume - vol) > 0.001) el.volume = vol;
  }
}

function applySettings() {
  applyVolume();
  if (graphOk()) scheduleEndMute(true);
  // Velocidade de reprodução (0.5×–2×) no <video> controlado; persiste entre faixas (reaplicada a cada página)
  if (video && Number.isFinite(settings.rate) && settings.rate > 0 && video.playbackRate !== settings.rate) {
    video.playbackRate = settings.rate;
  }
  if (ctx && preampNode) {
    const db = Math.max(-12, Math.min(12, Number(settings.preamp) || 0));
    preampNode.gain.setTargetAtTime(10 ** (db / 20), ctx.currentTime, 0.04);
  }
  filters.forEach((f, i) => {
    f.gain.value = Number(settings.eq[i]) || 0;
  });
  applyNormalize();
  applyCompressor();
}

// Silêncio no fim da faixa agendado na thread de áudio (endGain; o volume vive no volGain e nunca
// cancela esta automação). Perto do fim a página do YouTube trava a thread principal por ~0,5 s
// preparando a próxima faixa: os timers do preload não rodam e o áudio seguia para a faixa
// emendada. A automação do GainNode corta no instante certo mesmo assim.
let scheduledEnd = 0; // ctx.currentTime em que o ganho chega a 0 (0 = nada agendado)
let fadeEnd = 0; // ctx.currentTime em que o fade-in do começo da faixa termina (0 = sem fade pendente)
function scheduleEndMute(force = false) {
  if (!graphOk()) return;
  const g = endGain.gain;
  const now = ctx.currentTime;
  lockDuration();
  // [FEATURE:DOWNLOADS] INÍCIO — mídia local não precisa de rampa de corte contra próxima faixa do YouTube
  const active = !IS_LOCAL_MEDIA && !silenced && video && !video.paused && video.readyState >= 3 && !isAd() && songDuration > 2 && currentId() === expectedId;
  // [FEATURE:DOWNLOADS] FIM
  const left = active ? (cutTime() - video.currentTime) / (video.playbackRate || 1) : 0;
  const end = active ? now + Math.max(0, left) : 0;
  // timeupdate a cada ~250 ms: só reagenda se o fim previsto mudou (evita estalo no meio da rampa)
  if (!force && active && scheduledEnd && Math.abs(end - scheduledEnd) < 0.05) return;
  // Mantém o valor do instante atual (cancelScheduledValues voltaria ao último evento)
  if (typeof g.cancelAndHoldAtTime === "function") g.cancelAndHoldAtTime(now);
  else g.cancelScheduledValues(now);
  // Fade-in do começo da faixa: parte do silêncio e sobe até 1 em ~300 ms (o volume fica no volGain)
  const settle = () => {
    if (pendingFadeIn) {
      pendingFadeIn = false;
      fadeEnd = now + FADE_IN_S;
    }
    if (fadeEnd > now) {
      // Chamadas repetidas (play/activate) continuam o fade de onde está
      g.linearRampToValueAtTime(1, fadeEnd);
      return;
    }
    g.setValueAtTime(1, now);
  };
  if (!active) {
    scheduledEnd = 0;
    // Passou do corte (YouTube emendou a próxima, trocou o v=, bufferizou na fronteira ou a faixa já acabou):
    // segura o silêncio. Voltar a 1 aqui deixava vazar a faixa seguinte até o laço de 250 ms pausar.
    const pastEnd = !IS_LOCAL_MEDIA && songDuration > 2 && video && !isAd() && video.currentTime >= cutTime();
    if (!IS_LOCAL_MEDIA && (silenced || hijacked || currentId() !== expectedId || pastEnd)) {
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

// source(s) -> 5 biquads -> normalização -> volume -> fim (fade/corte) -> analyser -> saída. Todo <video>/<audio> da página entra
// na mesma cadeia: um elemento fora dela tocaria sem volume, EQ ou corte de fim.
function route(el) {
  if (routed.has(el)) return true;
  try {
    ensureGraph();
    const source = ctx.createMediaElementSource(el);
    source.connect(preampNode);
    routed.add(el);
    el.volume = 1; // o volume real é o GainNode; evita brigar com o slider do YouTube
    ctx.resume().catch(() => {});
    return true;
  } catch (err) {
    console.warn("[YiMusic player] Web Audio indisponível:", err?.message);
    return false;
  }
}

function ensureGraph() {
  if (!ctx) {
    ctx = new AudioContext();
    analyser = ctx.createAnalyser();
    analyser.fftSize = 64;
    preampNode = ctx.createGain();
    volGain = ctx.createGain();
    endGain = ctx.createGain();
    normNode = ctx.createGain();
    compressorNode = ctx.createDynamicsCompressor();
    // Curva do compressor quando ligado (limiar/razão mudam no applyCompressor); ataque/release curtos
    compressorNode.knee.value = 30;
    compressorNode.attack.value = 0.003;
    compressorNode.release.value = 0.25;
    filters = FREQS.map((freq, idx) => {
      const f = ctx.createBiquadFilter();
      f.type = idx === 0 ? "lowshelf" : idx === FREQS.length - 1 ? "highshelf" : "peaking";
      if (f.type === "peaking") f.Q.value = 1.0;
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
}

// Torna `el` o <video> da faixa pedida. Os ouvintes ficam no elemento para sempre, mas só agem
// enquanto ele for o atual (o YouTube às vezes troca o elemento no meio da faixa).
function attach(el) {
  video = el;
  route(el);
  applySettings();
  if (mainWired.has(el)) {
    emit();
    return;
  }
  mainWired.add(el);
  const on = (type, fn) => el.addEventListener(type, () => {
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
    if (trackLkfs === null) fetchPreciseEnd(); // normalização antes de a faixa ganhar volume
    // Janela aquecida: aproveita que o player montou para travar duração/LKFS e pausa no 0
    if (preloaded) {
      lockDuration();
      if (!isAd()) {
        el.pause();
        if (el.currentTime > 0) el.currentTime = 0;
      }
      return;
    }
    // Depois do fim, o autoplay do YouTube tenta tocar a próxima faixa dele: corta na hora
    if (silenced) {
      el.pause();
      return;
    }
    // O 1º play da faixa decide o autoplay (o de um anúncio não conta: a pausa cairia nele)
    if (!firstPlayHandled && !isAd()) {
      firstPlayHandled = true;
      // Faixa nova começando: fade-in de ~300 ms do silêncio até o volume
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
    if (Number.isFinite(el.currentTime) && el.currentTime > 0) lastTime = el.currentTime;
    // O YouTube pode zerar a velocidade sozinho (troca de qualidade/anúncio): mantém a escolhida
    if (Number.isFinite(settings.rate) && settings.rate > 0 && el.playbackRate !== settings.rate) el.playbackRate = settings.rate;
    if ((songDuration && !preciseEnd) || trackLkfs === null) fetchPreciseEnd();
    emit();
    scheduleEndMute();
  });
  on("seeking", () => {
    if ((songDuration || el.duration) - el.currentTime > 1) endedSent = false;
  });
  on("ended", () => finishTrack());
  // Novo src com a faixa já iniciada = o YouTube emendou outra faixa (às vezes antes de trocar o v= da URL)
  // (só perto do fim: no meio da faixa um novo src é recarga/qualidade do próprio YouTube)
  on("loadstart", () => {
    if (!songDuration || isAd()) return;
    if (!endedSent && songDuration - lastTime > 5) return;
    finishTrack();
    if (!endedSent) return;
    hijacked = true; // o <video> agora é de outra faixa: para de emitir estado
    el.pause();
  });
  on("error", () => {
    emit({ playing: false, error: `Erro de mídia (${el.error?.code ?? "?"})` });
  });
  emit();
}

// Outro <video>/<audio> na página (o YouTube recria o elemento após erro/anúncio ou prepara a próxima faixa).
// Entra na cadeia Web Audio (volume/EQ/corte valem para ele) e não pode tocar escondido do app.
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
    // Mesma faixa num elemento novo e o antigo parado: o novo passa a ser o controlado
    attach(el);
  });
}

function scanMedia() {
  const all = mediaElements();
  for (const el of all) watchForeign(el);
  if (!video || video.isConnected) return;
  // O elemento controlado saiu da página: adota o <video> atual
  const next = [...all].find((el) => el.tagName === "VIDEO");
  if (next) attach(next);
}

// Avisa o app que a faixa acabou e silencia o <video> para a fila do YouTube não tocar por cima
function finishTrack() {
  if (endedSent || isAd() || !video) return;
  endedSent = true;
  silenced = true;
  applySettings();
  video.pause();
  const wasHijacked = hijacked;
  hijacked = false; // libera o envio deste último estado
  emit({ playing: false, ended: true, currentTime: songDuration });
  hijacked = wasHijacked;
  heartbeat = null; // faixa encerrada: o keep-alive dorme até o próximo comando
}

// Faixa indisponível: o YouTube troca a URL (sem v=) antes de a faixa tocar. Não é fim de faixa
// (repeat-one recarregava sem parar): avisa erro e silencia
function failUnavailable() {
  if (endedSent || !video) return;
  endedSent = true;
  silenced = true;
  applySettings();
  video.pause();
  emit({ playing: false, ended: false, unavailable: true, error: "Faixa indisponível no YouTube Music." });
  heartbeat = null; // faixa encerrada: o keep-alive dorme até o próximo comando
}

// Fim da faixa: a duração fixa (ou a troca de vídeo pela própria página) marca a fronteira
let endTick = 0;
setInterval(() => {
  if (!video || preloaded) return;
  // Pausado nada corre para o fim: confere só a cada 250 ms (a varredura da página custa CPU parada)
  if (video.paused && endTick++ % 5) return;
  scanMedia();
  if (currentId() !== expectedId) {
    if (!hijacked && !isAd() && (!songDuration || lastTime < 1)) {
      failUnavailable();
      hijacked = true;
    } else if (!hijacked) {
      finishTrack();
      // Com anúncio ativo finishTrack adia o aviso: só para de emitir depois de avisar de fato
      hijacked = endedSent;
    }
    if (!isAd()) video.pause();
    return;
  }
  if (endedSent || isAd() || video.paused) return;
  lockDuration();
  // [FEATURE:DOWNLOADS] INÍCIO — mídia local termina pelo evento nativo "ended" do <video>
  if (!IS_LOCAL_MEDIA && songDuration > 2 && cutTime() - video.currentTime < END_MARGIN_S) finishTrack();
  // [FEATURE:DOWNLOADS] FIM
}, 250);

// Parado o <video> não emite timeupdate: reenvia o estado para o app conferir o botão Play/Pause
// Sem faixa em jogo (nada carregada ou já encerrada) o timer dorme; o próximo comando o reacorda
let heartbeat = null;
function startHeartbeat() {
  if (heartbeat) return;
  heartbeat = setInterval(() => {
    if (video && video.paused) emit();
  }, 1000);
}

// Espectro para o visualizador (~30 fps, só enquanto toca)
setInterval(() => {
  if (!analyser || !video || video.paused || preloaded) return;
  const data = new Uint8Array(analyser.frequencyBinCount);
  analyser.getByteFrequencyData(data);
  ipcRenderer.send("player:spectrum", data);
}, 33);

ipcRenderer.on("player:cmd", (_event, cmd) => {
  if (!cmd || typeof cmd.type !== "string") return;
  startHeartbeat(); // qualquer comando reacorda o keep-alive (o fim da faixa o desliga)
  switch (cmd.type) {
    case "play":
      if (silenced) break; // faixa acabou: o app recarrega a página para recomeçar
      // <video> ainda não apareceu: vale como intenção para o 1º play
      if (!video || !firstPlayHandled) settings.autoplay = true;
      if (ctx && ctx.state === "suspended") ctx.resume().catch(() => {});
      video?.play().catch(() => {});
      break;
    case "pause":
      if (!video || !firstPlayHandled) settings.autoplay = false;
      // Todos os elementos: um <video> recriado pelo YouTube não pode seguir tocando
      for (const el of mediaElements()) el.pause();
      break;
    case "seek":
      if (video && Number.isFinite(cmd.value)) {
        video.currentTime = Math.max(0, Math.min(cmd.value, (songDuration || Infinity) - 0.5));
        endedSent = false;
        // Seek dentro da mesma faixa (não emendada pelo YouTube) volta a ter som
        if (silenced && !hijacked && currentId() === expectedId) {
          silenced = false;
          applySettings();
        }
      }
      break;
    case "volume":
      settings.volume = Number(cmd.value) || 0;
      applyVolume(); // só o volGain: arrastar o slider não cancela/reagenda o corte do fim
      break;
    case "eq":
      if (Array.isArray(cmd.value)) settings.eq = cmd.value.slice(0, 5).map(Number);
      applySettings();
      break;
    case "preamp":
      settings.preamp = Number(cmd.value) || 0;
      applySettings();
      break;
    case "normalize":
      settings.normalize = cmd.value === true;
      applyNormalize();
      break;
    case "rate":
      settings.rate = Math.min(2, Math.max(0.5, Number(cmd.value) || 1));
      applySettings();
      break;
    case "compressor":
      settings.compressor = cmd.value === true;
      applyCompressor();
      break;
    case "activate": {
      const next = cmd.value && typeof cmd.value === "object" ? cmd.value : {};
      settings = { ...settings, ...next };
      preloaded = false;
      silenced = false;
      endedSent = false;
      pendingFadeIn = true; // faixa nova promovida da janela aquecida: fade-in também
      installMediaSession();
      applySettings();
      if (video) {
        firstPlayHandled = true;
        if (!isAd() && video.currentTime > 0.35) video.currentTime = 0;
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
});

// Teclas de mídia e painel de mídia do Windows (SMTC) falam com esta página oculta. As ações passam pelo
// app (fila, botão Play e fim de faixa coerentes): o YouTube não consegue trocar estes handlers.
const MEDIA_TOKEN = Math.random().toString(36).slice(2);
const MEDIA_ACTIONS = new Set(["play", "pause", "next", "previous"]);
function installMediaSession() {
  if (mediaSessionInstalled) return;
  mediaSessionInstalled = true;
  webFrame
    .executeJavaScript(`(() => {
      const ms = navigator.mediaSession;
      if (!ms || typeof MediaSession === "undefined") return;
      const orig = MediaSession.prototype.setActionHandler;
      const ours = { play: "play", pause: "pause", stop: "pause", nexttrack: "next", previoustrack: "previous" };
      const send = (action) => window.postMessage({ __yimusicMedia: "${MEDIA_TOKEN}", action }, location.origin);
      MediaSession.prototype.setActionHandler = function (type, handler) {
        if (Object.prototype.hasOwnProperty.call(ours, type)) return;
        return orig.call(this, type, handler);
      };
      for (const [type, action] of Object.entries(ours)) {
        try { orig.call(ms, type, () => send(action)); } catch {}
      }
    })()`)
    .catch(() => {});
}
window.addEventListener("message", (e) => {
  if (e.source !== window || e.data?.__yimusicMedia !== MEDIA_TOKEN || !MEDIA_ACTIONS.has(e.data.action)) return;
  ipcRenderer.send("player:media-action", e.data.action);
});

// Espera o <video> aparecer (a página monta o player depois do carregamento)
async function boot() {
  try {
    const initial = await ipcRenderer.invoke("player:ready");
    if (initial) {
      settings = { ...settings, ...initial };
      preloaded = initial.preloaded === true;
    }
  } catch {
    // segue com os padrões
  }
  if (!preloaded) installMediaSession();
  const started = Date.now();
  const timer = setInterval(() => {
    const el = document.querySelector("video");
    if (el) {
      clearInterval(timer);
      attach(el);
      // [FEATURE:DOWNLOADS] INÍCIO — HTML local não tem script do YouTube para dar play inicial sozinho
      if (IS_LOCAL_MEDIA && settings.autoplay && !preloaded) {
        if (ctx && ctx.state === "suspended") ctx.resume().catch(() => {});
        el.play().catch(() => {});
      }
      // [FEATURE:DOWNLOADS] FIM
    } else if (Date.now() - started > 30000) {
      clearInterval(timer);
      ipcRenderer.send("player:state", { videoId: currentId(), playing: false, currentTime: 0, duration: 0, buffering: false, ad: false, ended: false, error: "Player do YouTube Music não carregou." });
    }
  }, 250);
}
boot();
