import React, { createContext, useContext, useState, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { useEvent } from "../hooks/useEvent";
import { player, isPlayerAvailable } from "../services/player";
import { ytm } from "../services/ytm";
import { isAccountValid } from "../utils/account";
import { formatTime } from "../utils/time";
import { shuffleQueueFrom } from "../utils/shuffle";
import { useToast } from "./ToastContext";
import { useSecurity } from "./SecurityContext";
import {
  EMPTY_TRACK,
  PREFS_KEY,
  ACCOUNT_KEY,
  SESSION_KEY,
  SEARCH_HISTORY_KEY,
  HISTORY_KEY,
  loadPrefs,
  loadSession,
  saveSession,
  loadHistory,
  saveHistory,
  resumePositionFrom,
  writeJson,
  removeKeys
} from "./player/storage";
import { playbackTime, spectrum, rowState } from "./player/live";
import { useAccount } from "./player/useAccount";
import { useLikes } from "./player/useLikes";
import { usePrivatePlaylists, useSavedPlaylists } from "./player/useUserPrefs";
import { useEqualizer } from "./player/useEqualizer";
import { useCoverTheme, useLyrics } from "./player/useTrackExtras";
import { useDesktopPrefs } from "./player/useDesktopPrefs";
import { resetLyricsOffsets } from "./player/lyricsOffset";
// [FEATURE:DOWNLOADS] INÍCIO
import { useDownloads } from "./player/useDownloads";
// [FEATURE:DOWNLOADS] FIM

// Valor do contexto com identidade estável: funções viram proxies fixos que chamam a versão mais recente
// e o objeto só muda quando algum campo que não é função muda (comparação rasa). Sem isso todo render
// do provider recriava o objeto (e as funções), e nenhum consumidor memoizado conseguia pular render.
function useStableValue(value) {
  const latest = useRef(value);
  latest.current = value; // antes dos filhos renderizarem: isLiked() etc. leem o estado deste render
  const proxies = useRef({});
  const prev = useRef(null);
  const next = {};
  for (const [k, v] of Object.entries(value)) {
    if (typeof v === "function") {
      proxies.current[k] ??= (...args) => latest.current[k](...args);
      next[k] = proxies.current[k];
    } else {
      next[k] = v;
    }
  }
  const p = prev.current;
  if (p && Object.keys(next).length === Object.keys(p).length && Object.keys(next).every((k) => Object.is(next[k], p[k]))) {
    return p;
  }
  prev.current = next;
  return next;
}

// Estado global do player. Posição e espectro (alta frequência) não passam por aqui:
// ver usePlaybackTime/useSpectrum em ./player/live.js.
const AudioPlayerContext = createContext(null);
// Ações de identidade estável para listas (TrackRow/TrackCard): não re-renderizam a cada mudança do player
const TrackActionsContext = createContext(null);

export const AudioPlayerProvider = ({ children }) => {
  const [initialPrefs] = useState(loadPrefs);
  const [initialSession] = useState(loadSession);
  const { showToast } = useToast();

  // Estado da faixa atual e fila (restaurados da última sessão, sempre pausados)
  const [queue, setQueue] = useState(initialSession?.queue ?? []);
  const [currentTrackIndex, setCurrentTrackIndex] = useState(initialSession?.index ?? 0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [duration, setDuration] = useState(initialSession?.queue[initialSession.index].duration || 0);
  const [volume, setVolume] = useState(initialPrefs.volume);
  const [isMuted, setIsMuted] = useState(initialPrefs.muted);
  const [repeatMode, setRepeatMode] = useState(initialPrefs.repeat); // 'off' | 'all' | 'one'
  const [isShuffle, setIsShuffle] = useState(initialPrefs.shuffle);
  // Fila acabou com repeat desligado: continua com faixas parecidas (rádio)
  const [autoRadio, setAutoRadio] = useState(initialPrefs.autoRadio);
  const [normalizeVolume, setNormalizeVolume] = useState(initialPrefs.normalize);
  // Velocidade de reprodução (0.5×–2×) e compressor de áudio (depois do EQ, antes da normalização)
  const [playbackRate, setPlaybackRate] = useState(initialPrefs.rate);
  const [compressorEnabled, setCompressorEnabled] = useState(initialPrefs.compressor);
  // Histórico de reprodução ligado/desligado (#59; o toggle visual entra em outra fase)
  const [historyEnabled, setHistoryEnabled] = useState(initialPrefs.historyEnabled);
  // #14 (Fase 4): tamanho da fonte das letras (12–48 px), no modal e no "Tocando agora"
  const [lyricsFontSize, setLyricsFontSize] = useState(initialPrefs.lyricsFontSize);
  // Timer de desligar: { endsAt } (pausa no horário) ou { endOfTrack: true } (pausa quando a faixa acabar)
  const [sleepTimer, setSleepTimerState] = useState(null);
  // Faixa restaurada que o player oculto ainda não carregou: carrega só no primeiro Play
  const restoredRef = useRef(initialSession ? { id: initialSession.queue[initialSession.index].id, time: initialSession.time } : null);
  // Posição a retomar assim que a faixa restaurada começar a tocar
  const pendingSeekRef = useRef(null);

  // Posição atual: ref para a lógica daqui, playbackTime para a UI (usePlaybackTime)
  const timeRef = useRef(initialSession?.time ?? 0);
  const setCurrentTime = (t) => {
    timeRef.current = t;
    playbackTime.set(t);
  };
  useLayoutEffect(() => {
    playbackTime.set(timeRef.current);
  }, []);

  // Modos de exibição da UI
  const [showLyrics, setShowLyrics] = useState(false);
  const [showVisualizer, setShowVisualizer] = useState(false);
  const [showEqualizer, setShowEqualizer] = useState(false);
  const [showQueue, setShowQueue] = useState(false);
  const [showNowPlaying, setShowNowPlaying] = useState(false);
  const [isMiniPlayer, setIsMiniPlayer] = useState(false);

  const [history, setHistory] = useState(loadHistory);

  // Conta saiu: nada da reprodução anterior pode sobrar para a próxima
  const resetPlayback = () => {
    setIsPlaying(false);
    if (isPlayerAvailable()) player.pause();
    setQueue([]);
    setCurrentTrackIndex(0);
    setCurrentTime(0);
    setDuration(0);
    restoredRef.current = null;
    pendingSeekRef.current = null;
    playedRef.current.clear();
    // Overlays e mini player não voltam abertos para a próxima conta
    setShowLyrics(false);
    setShowVisualizer(false);
    setShowEqualizer(false);
    setShowQueue(false);
    setShowNowPlaying(false);
    setIsMiniPlayer(false);
  };

  // Qualquer saída da conta (logout, pânico, sessão revogada, perfil fantasma) apaga também os dados locais
  // do usuário: curtidas, playlists privadas, histórico... não vazam para a próxima conta
  const account = useAccount({
    onDisconnect: () => {
      resetPlayback();
      clearLocalUserData();
    },
    showToast
  });
  const { userAccount, setShowAccountModal } = account;
  const accountOk = isAccountValid(userAccount);

  // App travou (PIN, auto-lock, Win+L): nada com título, letra ou conta fica aberto por trás da tela de PIN
  const { locked } = useSecurity();
  useEffect(() => {
    if (!locked) return;
    setShowLyrics(false);
    setShowVisualizer(false);
    setShowEqualizer(false);
    setShowQueue(false);
    setShowNowPlaying(false);
    setIsMiniPlayer(false);
    setShowAccountModal(false);
  }, [locked, setShowAccountModal]);

  const likes = useLikes({
    findTrack: (id) => queue.find((t) => t.id === id) || history.find((t) => t.id === id),
    showToast,
    enabled: accountOk && !locked
  });
  const privatePlaylists = usePrivatePlaylists();
  const savedCommunity = useSavedPlaylists();
  const equalizer = useEqualizer(initialPrefs);
  const desktop = useDesktopPrefs();
  // [FEATURE:DOWNLOADS] INÍCIO
  const downloadsState = useDownloads({ enabled: accountOk && !locked, showToast });
  // [FEATURE:DOWNLOADS] FIM

  // Logout/pânico: esquece também os dados locais do usuário (curtidas e histórico) para não vazar para a próxima conta
  const clearLocalUserData = () => {
    likes.resetLikes();
    setHistory([]);
    privatePlaylists.resetPrivatePlaylists();
    resetLyricsOffsets();
    setSleepTimerState(null);
    removeKeys(ACCOUNT_KEY, SESSION_KEY, SEARCH_HISTORY_KEY, HISTORY_KEY);
  };

  // Handlers de identidade estável (useEvent): mesma assinatura e semântica, sem recriar o valor do provider
  const clearHistory = useEvent(() => {
    const prev = history;
    setHistory([]);
    removeKeys(HISTORY_KEY);
    return prev;
  });

  const restoreHistory = useEvent((items) => {
    if (Array.isArray(items) && items.length) setHistory(items);
  });

  const removeFromHistory = useEvent((trackId) => {
    setHistory((prev) => prev.filter((t) => t.id !== trackId));
  });

  // Estados do player oculto
  const [isAd, setIsAd] = useState(false);
  const [isBuffering, setIsBuffering] = useState(false);

  // Faixa atual com as cores da capa (quando já extraídas) e suas letras
  // [FEATURE:DOWNLOADS] INÍCIO — usa capa e cores locais quando a faixa atual já está baixada (funciona offline)
  const rawQueueTrack = queue[currentTrackIndex] || EMPTY_TRACK;
  const resolvedQueueTrack = useMemo(() => {
    if (!rawQueueTrack.id || !downloadsState.downloadedSet.has(rawQueueTrack.id)) return rawQueueTrack;
    const local = downloadsState.downloadedTracks.find((t) => t.id === rawQueueTrack.id);
    if (!local) return rawQueueTrack;
    return {
      ...rawQueueTrack,
      cover: local.cover || rawQueueTrack.cover,
      color: local.color || rawQueueTrack.color,
      secondaryColor: local.secondaryColor || rawQueueTrack.secondaryColor
    };
  }, [rawQueueTrack, downloadsState.downloadedSet, downloadsState.downloadedTracks]);
  const currentTrack = useCoverTheme(resolvedQueueTrack);
  // [FEATURE:DOWNLOADS] FIM
  const lyrics = useLyrics(currentTrack);

  // Valores atuais para os callbacks de eventos do player (evita closures velhas)
  const currentTrackRef = useRef(currentTrack);
  const isPlayingRef = useRef(false);
  const handleEndedRef = useRef(() => {});
  const skipUnavailableRef = useRef(() => {});
  const unavailableSkipsRef = useRef(0); // faixas indisponíveis puladas em sequência (fila toda indisponível não gira sem fim)
  const lastCmdRef = useRef(0); // instante do último comando de reprodução enviado ao player
  const playingSinceRef = useRef(0); // desde quando o player oculto informa "tocando" sem parar
  // O player oculto falhou (erro de mídia ou processo encerrado): o próximo Play recarrega a faixa
  const needsReloadRef = useRef(false);
  const mediaErrorIdRef = useRef(""); // faixa cujo erro de mídia já foi tratado (o preload repete o estado)
  const pageReadyRef = useRef(true); // a página carregada no player oculto já é a da faixa atual
  const endedRef = useRef(false); // a página atual avisou fim de faixa (silenciada até recarregar)
  const queueRef = useRef(queue);
  const playedRef = useRef(new Set()); // ids já sorteados no shuffle (repeat desligado termina quando acabam)
  // Onde a faixa que estava tocando parou: gravado no histórico dela quando a faixa troca
  // (para o "Continuar de onde parou" da Biblioteca)
  const lastPlayedRef = useRef(null);
  // Próxima faixa determinística para pré-aquecimento nos últimos ~22 s da faixa atual
  const nextPreloadId = useMemo(() => {
    if (!accountOk || locked || isShuffle || repeatMode === "one" || queue.length <= 1 || !currentTrack.id) return "";
    const nextIdx = currentTrackIndex + 1 < queue.length ? currentTrackIndex + 1 : repeatMode === "all" ? 0 : -1;
    const candidate = nextIdx >= 0 ? queue[nextIdx] : null;
    return candidate?.id && candidate.id !== currentTrack.id ? candidate.id : "";
  }, [accountOk, locked, isShuffle, repeatMode, queue, currentTrackIndex, currentTrack.id]);
  const nextPreloadIdRef = useRef("");
  const preloadedIdRef = useRef("");
  useLayoutEffect(() => {
    // A faixa que estava tocando saiu (troca de faixa): guarda onde parou antes de atualizar a ref
    if (currentTrackRef.current.id && currentTrackRef.current.id !== currentTrack.id) {
      lastPlayedRef.current = { id: currentTrackRef.current.id, time: timeRef.current };
    }
    currentTrackRef.current = currentTrack;
    isPlayingRef.current = isPlaying;
    queueRef.current = queue;
    nextPreloadIdRef.current = nextPreloadId;
  });
  // Se a próxima faixa mudou (reordenação, shuffle, bloqueio), descarta a janela pré-aquecida antiga
  useEffect(() => {
    if (!isPlayerAvailable()) return;
    if (preloadedIdRef.current && preloadedIdRef.current !== nextPreloadId) {
      // A faixa pré-aquecida virou a atual (avanço da fila): o load() vai promovê-la; descartar aqui matava a janela aquecida
      const promoted = preloadedIdRef.current === currentTrackRef.current.id;
      preloadedIdRef.current = "";
      if (!promoted) player.preload("");
    }
  }, [nextPreloadId]);

  // Carrega a faixa no player oculto. Falha de uma faixa que já foi trocada (troca rápida) é ignorada.
  // pageReadyRef: false entre o pedido de carga e a página nova responder; a página antiga (mesmo videoId)
  // ainda emite estado nesse intervalo e não pode consumir o seek pendente.
  const loadInPlayer = (id, title, autoplay) => {
    pageReadyRef.current = false;
    endedRef.current = false;
    player
      .load(id, autoplay)
      .then(() => {
        if (currentTrackRef.current.id === id) pageReadyRef.current = true;
      })
      .catch((err) => {
        if (currentTrackRef.current.id !== id) return;
        console.error(`Falha ao reproduzir "${title}" (${id}): ${err?.message}`);
        // O player oculto segue na faixa anterior (app bloqueado, limite de taxa, sem rede...): o próximo Play recarrega
        pageReadyRef.current = true;
        pendingSeekRef.current = null;
        needsReloadRef.current = true;
        player.pause();
        setIsPlaying(false);
        showToast("Não foi possível carregar a faixa. Toque em Play para tentar de novo.", "error");
      });
  };
  // Faixa chegou ao fim (o player oculto silencia a página até recarregar). endedRef: o fim sem duração
  // precisa pausa ~0,55 s antes e o estado reenviado parado traz esse tempo, abaixo da margem de 0,5 s.
  const trackFinished = () => endedRef.current || (duration > 0 && timeRef.current >= duration - 0.5);

  // Eventos do motor de reprodução (janela oculta do YouTube Music)
  useEffect(() => {
    if (!isPlayerAvailable()) return undefined;
    return player.onState((s) => {
      const track = currentTrackRef.current;
      // Evento de uma faixa antiga que ainda estava terminando de ser descarregada
      if (s.videoId && s.videoId !== track.id) return;
      setIsAd(s.ad);
      setIsBuffering(s.buffering);
      if (s.error) {
        needsReloadRef.current = true;
        playingSinceRef.current = 0;
        if (mediaErrorIdRef.current === track.id) return;
        mediaErrorIdRef.current = track.id;
        if (s.unavailable) {
          setIsPlaying(false);
          skipUnavailableRef.current();
          return;
        }
        console.error(`Falha ao reproduzir "${track.title}" (${track.id}): ${s.error}`);
        // Algumas faixas dão erro de mídia perto do fim: vale como fim (antes a música parava sem aviso
        // e cada Play recarregava no mesmo ponto e falhava de novo)
        const at = Math.max(timeRef.current, s.currentTime);
        if (s.duration > 0 && at >= s.duration - 15) {
          handleEndedRef.current();
          return;
        }
        setIsPlaying(false);
        showToast("Erro ao tocar esta faixa. Toque em Play para tentar de novo.", "error");
        return;
      }
      if (s.playing) mediaErrorIdRef.current = "";
      if (s.playing) unavailableSkipsRef.current = 0;
      if (s.playing) needsReloadRef.current = false; // o YouTube se recuperou sozinho
      if (s.ad) return; // durante o anúncio, tempo e fim não pertencem à faixa
      // Recarga com posição pendente: eventos da página antiga (mesmo videoId) não valem
      if (pendingSeekRef.current && !pageReadyRef.current) return;
      // Faixa restaurada da última sessão: volta para onde parou assim que o vídeo estiver pronto
      if (pendingSeekRef.current && s.duration > 0) {
        const t = pendingSeekRef.current;
        pendingSeekRef.current = null;
        if (t < s.duration - 1) {
          player.seek(t);
          setCurrentTime(t);
          return;
        }
      }
      if (s.duration > 0) setDuration(s.duration);
      setCurrentTime(s.currentTime);
      // Pré-carrega a próxima faixa da fila nos últimos 22 s (troca quase instantânea ao acabar)
      if (
        s.playing &&
        s.duration > 6 &&
        s.duration - s.currentTime <= 22 &&
        s.duration - s.currentTime > 1.2 &&
        nextPreloadIdRef.current &&
        preloadedIdRef.current !== nextPreloadIdRef.current
      ) {
        preloadedIdRef.current = nextPreloadIdRef.current;
        player.preload(nextPreloadIdRef.current);
      }
      // O botão segue o player real nos dois sentidos (o YouTube pausa/retoma sozinho, teclas de mídia do
      // Windows falam direto com a página oculta, erro passageiro de mídia...). Ignora o vai-e-vem logo
      // depois de um comando nosso e o início da faixa (carregando). O preload reenvia o estado a cada 1 s,
      // então a checagem roda de novo depois da janela de 2 s mesmo com o vídeo parado.
      const settled = !restoredRef.current && Date.now() - lastCmdRef.current > 2000;
      if (!s.playing) playingSinceRef.current = 0;
      else if (!playingSinceRef.current) playingSinceRef.current = Date.now();
      if (
        s.playing &&
        !isPlayingRef.current &&
        settled &&
        s.currentTime > 0.5 &&
        Date.now() - playingSinceRef.current > 700
      ) {
        setIsPlaying(true);
      }
      if (
        s.playing === false &&
        !s.ended &&
        !s.buffering &&
        s.currentTime > 0.5 &&
        isPlayingRef.current &&
        settled
      ) {
        setIsPlaying(false);
      }
      if (s.ended) {
        endedRef.current = true;
        handleEndedRef.current();
      }
    });
    // setCurrentTime só usa refs e o store: a versão do 1º render serve
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Espectro para os visualizadores
  // Decay pausado: em vez de um interval eterno depois do 1º play, o intervalo se desliga sozinho
  // quando o espectro chega a zero e é reiniciado pelo próximo evento que traz dados (spectrum
  // do player oculto — play/timeupdate). Comportamento visual do decay (×0,85 a cada 50 ms) mantido.
  const spectrumDecayRef = useRef(null);
  const stopSpectrumDecay = () => {
    if (spectrumDecayRef.current) {
      clearInterval(spectrumDecayRef.current);
      spectrumDecayRef.current = null;
    }
  };
  const startSpectrumDecay = () => {
    if (spectrumDecayRef.current) return;
    spectrumDecayRef.current = setInterval(() => {
      const prev = spectrum.get();
      let hasVal = false;
      const copy = new Uint8Array(prev.length);
      for (let i = 0; i < prev.length; i++) {
        copy[i] = Math.floor(prev[i] * 0.85);
        if (copy[i] > 0) hasVal = true;
      }
      if (hasVal) spectrum.set(copy);
      else stopSpectrumDecay(); // decaiu a zero: nada mais a apagar até chegarem dados novos
    }, 50);
  };

  useEffect(() => {
    if (!isPlayerAvailable()) return undefined;
    return player.onSpectrum((data) => {
      spectrum.set(new Uint8Array(data));
      // Dados com o estado ainda "pausado" (início do play antes do setIsPlaying acomodar): decay volta a rodar
      if (!isPlayingRef.current) startSpectrumDecay();
    });
  }, []);

  // Pausado: o espectro decai gradativamente até zero (e o intervalo se desliga ao chegar lá)
  useEffect(() => {
    if (isPlaying) return undefined;
    startSpectrumDecay();
    return stopSpectrumDecay;
  }, [isPlaying]);

  // Volume vive na cadeia Web Audio da janela oculta (o EQ, em useEqualizer).
  // Curva perceptual (v²): o slider linear soa igual em todo o percurso ao ouvido
  useEffect(() => {
    if (isPlayerAvailable()) player.setVolume(isMuted ? 0 : volume * volume);
  }, [volume, isMuted]);
  // Normalização de volume (loudness da faixa) também na janela oculta
  useEffect(() => {
    if (isPlayerAvailable()) player.setNormalize(normalizeVolume);
  }, [normalizeVolume]);
  // Velocidade de reprodução na janela oculta (persiste entre faixas: o player oculto reaplica a cada página)
  useEffect(() => {
    if (isPlayerAvailable()) player.setRate(playbackRate);
  }, [playbackRate]);
  // Compressor de áudio na janela oculta
  useEffect(() => {
    if (isPlayerAvailable()) player.setCompressor(compressorEnabled);
  }, [compressorEnabled]);

  // Renderer recarregado (Ctrl+R/HMR) com a janela oculta ainda tocando: a UI nasce pausada, então pausa o áudio também
  useEffect(() => {
    if (isPlayerAvailable()) player.pause();
  }, []);

  // Sincroniza o Mini-Player flutuante nativo (janela compacta alwaysOnTop no Electron)
  // [FEATURE:DOWNLOADS] INÍCIO — Auto-cache opcional: baixa em segundo plano após 20 s ouvindo a mesma faixa
  useEffect(() => {
    if (
      !downloadsState.autoDownload ||
      !accountOk ||
      locked ||
      !isPlaying ||
      isAd ||
      !currentTrack.id ||
      downloadsState.downloadedSet.has(currentTrack.id) ||
      downloadsState.queuedSet.has(currentTrack.id)
    ) {
      return undefined;
    }
    const id = currentTrack.id;
    const timer = setTimeout(() => {
      if (currentTrackRef.current.id === id && isPlayingRef.current) {
        downloadsState.downloadTrack(currentTrackRef.current, { silent: true });
      }
    }, 20_000);
    return () => clearTimeout(timer);
  }, [
    downloadsState.autoDownload,
    downloadsState.downloadedSet,
    downloadsState.queuedSet,
    downloadsState.downloadTrack,
    accountOk,
    locked,
    isPlaying,
    isAd,
    currentTrack.id
  ]);
  // [FEATURE:DOWNLOADS] FIM
  useEffect(() => {
    window.electronAPI?.setMiniMode?.(Boolean(isMiniPlayer && accountOk && !locked));
  }, [isMiniPlayer, accountOk, locked]);

  // #78: notificação nativa na troca de faixa. O renderer empurra título/artista/capa (o main só conhece
  // o videoId); o main mostra a notificação só com a janela principal fora de foco, a pref ligada e o app desbloqueado.
  const notifiedTrackIdRef = useRef("");
  useEffect(() => {
    const t = currentTrackRef.current;
    if (!t.id || t.id === notifiedTrackIdRef.current) return;
    // Faixa restaurada da sessão ainda não tocou de verdade: sem notificação
    if (restoredRef.current?.id === t.id) return;
    notifiedTrackIdRef.current = t.id;
    window.electronAPI?.desktop?.notifyTrack?.({ title: t.title, artist: t.artist, cover: t.cover });
    // Só a troca de faixa avisa; capa/artista vêm da ref (sempre atuais) e não disparam de novo
  }, [currentTrack.id]);

  // Persiste o histórico de reprodução enquanto logado
  useEffect(() => {
    if (accountOk) saveHistory(history);
  }, [history, accountOk]);

  // Salva preferências do player
  const { eqPreset, eqGains, eqPreamp, customEqPresets } = equalizer;
  useEffect(() => {
    writeJson(PREFS_KEY, {
      volume,
      muted: isMuted,
      repeat: repeatMode,
      shuffle: isShuffle,
      autoRadio,
      normalize: normalizeVolume,
      rate: playbackRate,
      compressor: compressorEnabled,
      historyEnabled,
      lyricsFontSize,
      eqPreset,
      eqGains,
      eqPreamp,
      customEqPresets
    });
  }, [volume, isMuted, repeatMode, isShuffle, autoRadio, normalizeVolume, playbackRate, compressorEnabled, historyEnabled, lyricsFontSize, eqPreset, eqGains, eqPreamp, customEqPresets]);

  // Carrega a faixa quando ela muda (com trava de autenticação estrita).
  // Depende do booleano, não do objeto da conta: sincronizar a biblioteca recria o objeto e reiniciaria a faixa.
  useEffect(() => {
    if (!isPlayerAvailable()) return;
    const track = currentTrackRef.current;
    lastCmdRef.current = Date.now();

    if (!accountOk || !track.id) {
      player.pause();
      setIsPlaying(false);
      return;
    }

    // Faixa restaurada da sessão anterior: só carrega no primeiro Play (resumeRestored)
    if (restoredRef.current) {
      if (restoredRef.current.id === track.id) return;
      restoredRef.current = null;
    }
    pendingSeekRef.current = null;
    needsReloadRef.current = false;

    setCurrentTime(0);
    setDuration(track.duration || 0);

    // Adiciona ao histórico de reprodução (com carimbo de horário); com o histórico pausado (#59),
    // nada é registrado (nem a posição de onde a anterior parou)
    const left = lastPlayedRef.current;
    lastPlayedRef.current = null;
    if (historyEnabled) {
      // "Continuar de onde parou": a última audição desta faixa parou no meio — oferece a retomada.
      // A posição vale uma vez: a entrada nova nasce sem ela (zera ao recomeçar ou ao aceitar)
      const prior = history.find((item) => item.id === track.id);
      const resumeAt = prior ? resumePositionFrom(prior) : 0;
      setHistory((prev) => {
        const withPosition =
          left && left.time > 1
            ? prev.map((item) => (item.id === left.id ? { ...item, position: Math.floor(left.time) } : item))
            : prev;
        return [{ ...track, playedAt: Date.now() }, ...withPosition.filter((item) => item.id !== track.id)].slice(0, 100);
      });
      if (resumeAt > 0) {
        showToast(`Continuar "${track.title}" de onde parou (${formatTime(resumeAt)})?`, "info", {
          label: "Continuar",
          onClick: () => seekTo(resumeAt)
        });
      }
    }

    // Se era a faixa pré-aquecida, ela está prestes a ser promovida por load()
    if (preloadedIdRef.current === track.id) preloadedIdRef.current = "";
    loadInPlayer(track.id, track.title, isPlayingRef.current);
    // A faixa vem da ref (atualizada antes); só a troca de id ou de conta recarrega
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentTrack.id, accountOk]);

  // Salva a sessão (fila, faixa e posição) para retomar na próxima abertura; só com conta válida.
  // Declarado depois do efeito de carga: na troca de faixa ele zera a posição antes do 1º save (antes salvava a faixa nova com o tempo da anterior)
  const sessionRef = useRef({ queue: [], index: 0, valid: false });
  useLayoutEffect(() => {
    sessionRef.current = { queue, index: currentTrackIndex, valid: accountOk };
  });
  useEffect(() => {
    const save = () => {
      const s = sessionRef.current;
      if (!s.valid || !s.queue.length) return;
      // Faixa restaurada e ainda não tocada: mantém o tempo salvo
      const time = restoredRef.current ? restoredRef.current.time : timeRef.current;
      saveSession({ queue: s.queue, index: s.index, time });
    };
    save();
    const timer = setInterval(save, 5000);
    window.addEventListener("beforeunload", save);
    return () => {
      clearInterval(timer);
      window.removeEventListener("beforeunload", save);
    };
  }, [queue, currentTrackIndex, accountOk]);

  // Primeiro Play depois de restaurar a sessão: carrega a faixa e volta para onde parou
  const resumeRestored = () => {
    const r = restoredRef.current;
    lastCmdRef.current = Date.now();
    restoredRef.current = null;
    needsReloadRef.current = false;
    pendingSeekRef.current = r.time > 1 ? r.time : null;
    setCurrentTime(r.time);
    setIsPlaying(true);
    loadInPlayer(r.id, currentTrack.title, true);
  };

  // Controle de Play/Pause com Trava de Segurança
  const togglePlay = useEvent(() => {
    if (!accountOk) {
      setIsPlaying(false);
      if (isPlayerAvailable()) player.pause();
      return;
    }
    if (!isPlayerAvailable() || !currentTrack.id) return;

    lastCmdRef.current = Date.now();
    if (restoredRef.current && restoredRef.current.id === currentTrack.id) {
      resumeRestored();
      return;
    }

    if (isPlaying) {
      player.pause();
      setIsPlaying(false);
    } else if (needsReloadRef.current) {
      reloadAtCurrentTime(); // player oculto falhou: recarrega a faixa onde parou
    } else if (trackFinished()) {
      restartCurrent(); // fim da fila com repeat off: o player oculto está silenciado, recarrega
    } else {
      player.play();
      setIsPlaying(true);
    }
  });

  const playTrack = (track, newQueue = null) => {
    if (!accountOk) {
      setIsPlaying(false);
      return;
    }

    // Mesma faixa já carregada: o efeito de troca não roda, então retoma direto
    if (isPlayerAvailable() && track.id === currentTrack.id) {
      lastCmdRef.current = Date.now();
      if (restoredRef.current && restoredRef.current.id === track.id) {
        resumeRestored();
      } else if (needsReloadRef.current) {
        reloadAtCurrentTime();
      } else if (trackFinished()) {
        restartCurrent();
      } else {
        player.play();
      }
    }

    if (newQueue) {
      playedRef.current.clear();
      setQueue(newQueue);
      const idx = newQueue.findIndex((t) => t.id === track.id);
      setCurrentTrackIndex(idx !== -1 ? idx : 0);
    } else {
      const idx = queue.findIndex((t) => t.id === track.id);
      if (idx !== -1) {
        setCurrentTrackIndex(idx);
      } else {
        setQueue([track, ...queue]);
        setCurrentTrackIndex(0);
      }
    }
    setIsPlaying(true);
  };

  // Recarrega a faixa atual no player oculto e volta para a posição atual
  const reloadAtCurrentTime = () => {
    const t = timeRef.current;
    restartCurrent();
    pendingSeekRef.current = t > 1 ? t : null;
    setCurrentTime(t);
  };

  const restartCurrent = () => {
    needsReloadRef.current = false;
    if (restoredRef.current) restoredRef.current.time = 0;
    if (restoredRef.current && restoredRef.current.id === currentTrack.id) {
      resumeRestored();
      return;
    }
    // Recarrega a página do player: no fim da faixa o YouTube emenda outra no mesmo <video>
    // e o preload fica travado (hijacked); seek(0) na mesma página não recupera.
    pendingSeekRef.current = null;
    lastCmdRef.current = Date.now();
    setCurrentTime(0);
    setIsPlaying(true);
    loadInPlayer(currentTrack.id, currentTrack.title, true);
  };

  // Botão "Próxima" (auto = fim natural da faixa): com repeat desligado, a última faixa não volta ao início
  const nextTrack = useEvent((auto = false) => {
    if (!accountOk || queue.length === 0 || !isPlayerAvailable()) return;

    // Shuffle: sorteia entre as faixas que ainda não saíram (a atual conta como já tocada)
    let shuffleCandidates = null;
    if (isShuffle && queue.length > 1) {
      playedRef.current.add(currentTrack.id);
      shuffleCandidates = [];
      queue.forEach((t, i) => {
        if (i !== currentTrackIndex && !playedRef.current.has(t.id)) shuffleCandidates.push(i);
      });
      if (!shuffleCandidates.length && repeatMode !== "off") {
        // Todas tocaram: nova rodada, sem repetir a atual
        playedRef.current.clear();
        playedRef.current.add(currentTrack.id);
        queue.forEach((_, i) => {
          if (i !== currentTrackIndex) shuffleCandidates.push(i);
        });
      }
    }

    const reachedEnd = shuffleCandidates ? shuffleCandidates.length === 0 : currentTrackIndex >= queue.length - 1;
    if (auto === true && repeatMode === "off" && reachedEnd) {
      if (autoRadio && currentTrack.id) {
        continueWithRadio();
        return;
      }
      player.pause();
      setIsPlaying(false);
      return;
    }

    let nextIdx;
    if (shuffleCandidates?.length) {
      nextIdx = shuffleCandidates[Math.floor(Math.random() * shuffleCandidates.length)];
    } else if (isShuffle && queue.length > 1) {
      // Botão "Próxima" com tudo já tocado e repeat desligado: sorteia entre as outras
      nextIdx = Math.floor(Math.random() * (queue.length - 1));
      if (nextIdx >= currentTrackIndex) nextIdx += 1;
    } else {
      nextIdx = (currentTrackIndex + 1) % queue.length;
    }
    // Fila de uma faixa só (ou id repetido): o efeito de troca não roda, então recomeça daqui
    if (queue[nextIdx]?.id === currentTrack.id) {
      restartCurrent();
      return;
    }
    setCurrentTrackIndex(nextIdx);
    setIsPlaying(true);
  });

  // Rádio: busca o "A seguir" do YouTube Music para a faixa semente (ou a atual) e emenda o que
  // ainda não está na fila. Automático (fila acabou): a primeira faixa nova começa a tocar.
  // Manual (menu da faixa): a semente passa a tocar agora com as relacionadas logo depois dela
  const radioBusyRef = useRef(false);
  const continueWithRadio = async (seedTrack = null) => {
    if (radioBusyRef.current) return;
    const seed = seedTrack?.id || currentTrackRef.current.id;
    if (!seed) return;
    radioBusyRef.current = true;
    try {
      const { tracks } = await ytm.related(seed);
      // Rádio automático: a faixa mudou enquanto buscava (usuário escolheu outra): não mexe na fila
      if (!seedTrack && currentTrackRef.current.id !== seed) return;
      // Fila mais recente (pode ter mudado durante a busca)
      const latest = queueRef.current;
      const known = new Set(latest.map((t) => t.id));
      const fresh = (tracks || []).filter((t) => t?.id && !known.has(t.id)).slice(0, 25);
      if (!fresh.length) throw new Error("sem faixas");
      playedRef.current.clear();
      if (seedTrack) {
        // Manual: semente (entrou na fila se faltava) + relacionadas logo depois dela
        const withSeed = known.has(seed) ? latest : [...latest, seedTrack];
        const idx = withSeed.findIndex((t) => t.id === seed);
        setQueue([...withSeed.slice(0, idx + 1), ...fresh, ...withSeed.slice(idx + 1)]);
        setCurrentTrackIndex(idx);
        setIsPlaying(true);
        showToast(`Rádio a partir de "${seedTrack.title}": ${fresh.length} músicas parecidas na fila`, "info");
      } else {
        // Automático: o índice novo é o fim da fila (a faixa atual acabou de terminar)
        setQueue([...latest, ...fresh]);
        setCurrentTrackIndex(latest.length);
        setIsPlaying(true);
        showToast("Fila acabou: tocando músicas parecidas", "info");
      }
    } catch {
      if (seedTrack) {
        // Rádio manual falhou (sem rede, sem relacionadas): a reprodução atual não é interrompida
        showToast("Não foi possível criar o rádio desta faixa.", "error");
      } else if (currentTrackRef.current.id === seed) {
        player.pause();
        setIsPlaying(false);
      }
    } finally {
      radioBusyRef.current = false;
    }
  };

  const prevTrack = useEvent(() => {
    if (!accountOk || queue.length === 0 || !isPlayerAvailable()) return;

    if (timeRef.current > 4) {
      // Faixa restaurada ainda não carregada: só zera a posição guardada para o 1º Play
      if (restoredRef.current && restoredRef.current.id === currentTrack.id) {
        restoredRef.current.time = 0;
        setCurrentTime(0);
        return;
      }
      if (trackFinished()) {
        restartCurrent();
        return;
      }
      player.seek(0);
      setCurrentTime(0);
      return;
    }
    const prevIdx = (currentTrackIndex - 1 + queue.length) % queue.length;
    // Na 1ª faixa só volta para a última com repeat "all"; senão recomeça a atual
    if (queue[prevIdx]?.id === currentTrack.id || (currentTrackIndex === 0 && repeatMode !== "all")) {
      restartCurrent();
      return;
    }
    setCurrentTrackIndex(prevIdx);
    setIsPlaying(true);
  });

  // Remove uma faixa da fila mantendo o índice da faixa atual coerente
  const removeFromQueue = (indexToRemove) => {
    if (queue.length <= 1 || indexToRemove < 0 || indexToRemove >= queue.length) return;
    const nextQueue = queue.filter((_, idx) => idx !== indexToRemove);
    let nextIndex = currentTrackIndex;
    if (indexToRemove < currentTrackIndex) nextIndex -= 1;
    else if (indexToRemove === currentTrackIndex) nextIndex = Math.min(currentTrackIndex, nextQueue.length - 1);
    setQueue(nextQueue);
    setCurrentTrackIndex(nextIndex);
  };

  // Desfazer a remoção: devolve a faixa ao lugar e mantém o índice da faixa atual coerente
  // neighbors ({prevId, nextId} de quando saiu): fila trocada ou reordenada desde então não recebe a faixa
  const restoreQueueItem = (track, index, neighbors) => {
    if (!track?.id || queue.some((t) => t.id === track.id)) return;
    const at = Math.max(0, Math.min(index, queue.length));
    if (neighbors && ((queue[at - 1]?.id || "") !== neighbors.prevId || (queue[at]?.id || "") !== neighbors.nextId)) return;
    setQueue([...queue.slice(0, at), track, ...queue.slice(at)]);
    if (at <= currentTrackIndex) setCurrentTrackIndex(currentTrackIndex + 1);
  };

  // Reordena um item da fila sem interromper a faixa atual
  const moveQueueItem = (fromIndex, toIndex) => {
    if (
      fromIndex === toIndex ||
      fromIndex < 0 ||
      toIndex < 0 ||
      fromIndex >= queue.length ||
      toIndex >= queue.length
    ) {
      return;
    }
    const next = [...queue];
    const [moved] = next.splice(fromIndex, 1);
    next.splice(toIndex, 0, moved);
    let nextIdx = currentTrackIndex;
    if (fromIndex === currentTrackIndex) nextIdx = toIndex;
    else if (fromIndex < currentTrackIndex && toIndex >= currentTrackIndex) nextIdx -= 1;
    else if (fromIndex > currentTrackIndex && toIndex <= currentTrackIndex) nextIdx += 1;
    setQueue(next);
    setCurrentTrackIndex(nextIdx);
  };

  // Limpa o restante da fila mantendo só a faixa atual (devolve snapshot para Desfazer)
  const clearQueue = () => {
    if (queue.length <= 1) return null;
    const snapshot = { queue: [...queue], index: currentTrackIndex };
    const current = queue[currentTrackIndex];
    if (current?.id) {
      setQueue([current]);
      setCurrentTrackIndex(0);
    } else {
      setQueue([]);
      setCurrentTrackIndex(0);
    }
    return snapshot;
  };

  const restoreFullQueue = (snapshot) => {
    if (!snapshot?.queue?.length) return;
    const curId = currentTrackRef.current.id;
    const idx = curId ? snapshot.queue.findIndex((t) => t.id === curId) : snapshot.index;
    setQueue(snapshot.queue);
    setCurrentTrackIndex(idx >= 0 ? idx : Math.min(snapshot.index || 0, snapshot.queue.length - 1));
  };

  // Embaralha a fila a partir da faixa atual (botão da drawer): o começo, até a atual inclusive,
  // fica no lugar e o resto muda de ordem. playedRef zera: no shuffle do "Próxima" todas voltam a ser sorteadas
  const shuffleQueue = () => {
    if (queue.length <= 1) return;
    setQueue(shuffleQueueFrom(queue, currentTrackIndex));
    playedRef.current.clear();
  };

  // "Tocar a seguir" / "Adicionar à fila": devolvem "ok", "current" (já tocando) ou "exists" (já na fila).
  // Sem nada tocando, a faixa simplesmente começa. A fila nunca guarda o mesmo id duas vezes.
  const playNext = (track) => {
    if (!track?.id) return "ignored";
    if (!currentTrack.id || queue.length === 0) {
      playTrack(track);
      return "ok";
    }
    if (track.id === currentTrack.id) return "current";
    const rest = queue.filter((t) => t.id !== track.id);
    const curIdx = rest.findIndex((t) => t.id === currentTrack.id);
    const at = curIdx === -1 ? Math.min(currentTrackIndex, rest.length - 1) : curIdx;
    setQueue([...rest.slice(0, at + 1), track, ...rest.slice(at + 1)]);
    setCurrentTrackIndex(at);
    return "ok";
  };

  const addToQueue = (track) => {
    if (!track?.id) return "ignored";
    if (!currentTrack.id || queue.length === 0) {
      playTrack(track);
      return "ok";
    }
    if (track.id === currentTrack.id) return "current";
    if (queue.some((t) => t.id === track.id)) return "exists";
    setQueue([...queue, track]);
    return "ok";
  };

  const seekTo = useEvent((seconds) => {
    if (!accountOk || !isPlayerAvailable() || isAd) return; // anúncio não pode ser pulado pela barra
    // Faixa restaurada ainda não carregada no player oculto: guarda a posição para o 1º Play
    if (restoredRef.current && restoredRef.current.id === currentTrack.id) {
      restoredRef.current.time = Math.max(0, seconds);
      setCurrentTime(seconds);
      return;
    }
    // Faixa já terminou (página silenciada, talvez com outra faixa do YouTube) ou o player falhou:
    // recarrega e aplica o seek quando o vídeo informar a duração
    if ((trackFinished() || needsReloadRef.current) && !restoredRef.current) {
      restartCurrent();
      pendingSeekRef.current = seconds > 1 ? seconds : null;
      setCurrentTime(seconds);
      return;
    }
    player.seek(seconds);
    setCurrentTime(seconds);
  });

  const changeVolume = useEvent((newVol) => {
    const clamped = Math.max(0, Math.min(1, newVol));
    setVolume(clamped);
    if (clamped > 0 && isMuted) setIsMuted(false);
  });

  const toggleMute = () => setIsMuted((prev) => !prev);

  // Fim da faixa (avisado pelo player oculto)
  const handleEnded = () => {
    if (sleepTimer?.endOfTrack) {
      setSleepTimerState(null);
      setIsPlaying(false);
      showToast("Timer: reprodução pausada", "info");
      return;
    }
    if (repeatMode === "one") restartCurrent();
    else nextTrack(true);
  };

  // Timer de desligar (minutos) — pausa no horário marcado
  const setSleepTimer = (minutes) => {
    if (minutes === "track") setSleepTimerState({ endOfTrack: true });
    else if (Number.isFinite(minutes) && minutes > 0) setSleepTimerState({ endsAt: Date.now() + minutes * 60_000 });
    else setSleepTimerState(null);
  };
  useEffect(() => {
    if (!sleepTimer?.endsAt) return undefined;
    const timer = setTimeout(() => {
      setSleepTimerState(null);
      if (isPlayingRef.current) {
        if (isPlayerAvailable()) player.pause();
        lastCmdRef.current = Date.now();
        setIsPlaying(false);
      }
      showToast("Timer: reprodução pausada", "info");
    }, Math.max(0, sleepTimer.endsAt - Date.now()));
    return () => clearTimeout(timer);
    // showToast é estável
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sleepTimer]);

  // Teclas de mídia, painel de mídia do Windows, miniatura da barra de tarefas e bandeja
  const onMediaAction = useEvent((action) => {
    if (action === "toggle") togglePlay();
    else if (action === "play" && !isPlaying) togglePlay();
    else if (action === "pause" && isPlaying) togglePlay();
    else if (action === "next") nextTrack();
    else if (action === "previous") prevTrack();
  });
  useEffect(() => window.electronAPI?.desktop?.onMediaAction(onMediaAction), [onMediaAction]);

  // Estado para a miniatura/bandeja/progresso do ícone (progresso a cada 1 s, só com o player ativo)
  useEffect(() => {
    const api = window.electronAPI?.desktop;
    if (!api) return undefined;
    const send = () => {
      const t = currentTrackRef.current;
      const dur = duration || t.duration || 0;
      api.setPlayback({
        playing: isPlaying,
        hasTrack: !!t.id && accountOk,
        title: t.id ? t.title : "",
        artist: t.id ? t.artist : "",
        progress: t.id && dur > 0 ? Math.min(1, timeRef.current / dur) : -1
      });
    };
    send();
    if (!isPlaying) return undefined;
    const timer = setInterval(send, 1000);
    return () => clearInterval(timer);
  }, [isPlaying, currentTrack.id, currentTrack.title, currentTrack.artist, duration, accountOk]);
  // Faixa indisponível: pula para a próxima (até 3 seguidas); fila de 1 faixa ou muitas seguidas param com aviso
  const skipUnavailable = () => {
    if (queue.length > 1 && unavailableSkipsRef.current < 3) {
      unavailableSkipsRef.current += 1;
      showToast("Faixa indisponível no YouTube Music: pulando", "info");
      nextTrack(true);
      return;
    }
    unavailableSkipsRef.current = 0;
    showToast("Esta faixa não está disponível no YouTube Music.", "error");
  };
  useLayoutEffect(() => {
    handleEndedRef.current = handleEnded;
    skipUnavailableRef.current = skipUnavailable;
  });

  const stablePlayTrack = useEvent(playTrack);
  const stableToggleLike = useEvent(likes.toggleLike);
  const stablePlayNext = useEvent(playNext);
  const stableAddToQueue = useEvent(addToQueue);
  const trackActions = useMemo(
    () => ({
      playTrack: stablePlayTrack,
      toggleLike: stableToggleLike,
      playNext: stablePlayNext,
      addToQueue: stableAddToQueue,
      // [FEATURE:DOWNLOADS] INÍCIO — Ações estáveis de download offline para TrackMenu e cartões
      downloadTrack: downloadsState.downloadTrack,
      removeDownload: downloadsState.removeDownload,
      cancelDownload: downloadsState.cancelDownload
      // [FEATURE:DOWNLOADS] FIM
    }),
    [stablePlayTrack, stableToggleLike, stablePlayNext, stableAddToQueue, downloadsState.downloadTrack, downloadsState.removeDownload, downloadsState.cancelDownload] // [FEATURE:DOWNLOADS]
  );

  // Linhas de lista leem isto (useTrackFlags) em vez do contexto inteiro
  const { likedSet } = likes;
  const { privateSet } = privatePlaylists;
  // [FEATURE:DOWNLOADS] INÍCIO — Conjunto de faixas baixadas para o selo offline nas linhas
  const { downloadedSet } = downloadsState;
  // [FEATURE:DOWNLOADS] FIM
  useLayoutEffect(() => {
    rowState.set({ currentTrackId: currentTrack.id, isPlaying, likedSet, privateSet, downloadedSet }); // [FEATURE:DOWNLOADS]
  }, [currentTrack.id, isPlaying, likedSet, privateSet, downloadedSet]); // [FEATURE:DOWNLOADS]

  const value = useStableValue({
        queue,
        setQueue,
        removeFromQueue,
        restoreQueueItem,
        moveQueueItem,
        clearQueue,
        restoreFullQueue,
        shuffleQueue,
        currentTrack,
        currentTrackIndex,
        isPlaying,
        duration,
        volume,
        isMuted,
        repeatMode,
        setRepeatMode,
        isShuffle,
        setIsShuffle,
        autoRadio,
        setAutoRadio,
        normalizeVolume,
        setNormalizeVolume,
        playbackRate,
        setPlaybackRate,
        compressorEnabled,
        setCompressorEnabled,
        sleepTimer,
        setSleepTimer,
        togglePlay,
        playTrack: stablePlayTrack,
        nextTrack,
        prevTrack,
        continueWithRadio,
        seekTo,
        changeVolume,
        toggleMute,
        history,
        historyEnabled,
        setHistoryEnabled,
        // #14 (Fase 4): tamanho da fonte das letras (12–48 px)
        lyricsFontSize,
        setLyricsFontSize,
        clearHistory,
        restoreHistory,
        removeFromHistory,
        isAd,
        isBuffering,
        // Curtidas
        toggleLike: stableToggleLike,
        isLiked: likes.isLiked,
        likesLoading: likes.likesLoading,
        likedTrackIds: likes.likedTrackIds,
        likedSet: likes.likedSet,
        likedTracksData: likes.likedTracksData,
        setLikedTrackIds: likes.setLikedTrackIds,
        // Letras (lyrics, lyricsSynced, lyricsLoading)
        ...lyrics,
        // Telas e modais
        showLyrics,
        setShowLyrics,
        showVisualizer,
        setShowVisualizer,
        showEqualizer,
        setShowEqualizer,
        showQueue,
        setShowQueue,
        showNowPlaying,
        setShowNowPlaying,
        isMiniPlayer,
        setIsMiniPlayer,
        // Equalizador (eqPreset, eqGains, applyEqualizerPreset, setSpecificGain)
        ...equalizer,
        // Playlists privadas (ocultas no app)
        privatePlaylistIds: privatePlaylists.privatePlaylistIds,
        isPlaylistPrivate: privatePlaylists.isPlaylistPrivate,
        togglePrivatePlaylist: privatePlaylists.togglePrivatePlaylist,
        // Playlists salvas da comunidade (referências locais a playlists de outras pessoas)
        savedCommunityPlaylists: savedCommunity.savedPlaylists,
        isPlaylistSaved: savedCommunity.isPlaylistSaved,
        saveCommunityPlaylist: savedCommunity.saveCommunityPlaylist,
        removeSavedPlaylist: savedCommunity.removeSavedPlaylist,
        // Windows: fechar para a bandeja, progresso no ícone (desktopPrefs, setDesktopPref)
        ...desktop,
        // [FEATURE:DOWNLOADS] INÍCIO — estado e ações de Downloads Offline
        ...downloadsState,
        // [FEATURE:DOWNLOADS] FIM
        // Conta de usuário & sincronização (userAccount, connectAccount, disconnectAccount, syncLibrary...)
        ...account,
        clearLocalUserData
  });

  return (
    <TrackActionsContext.Provider value={trackActions}>
      <AudioPlayerContext.Provider value={value}>{children}</AudioPlayerContext.Provider>
    </TrackActionsContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useTrackActions = () => {
  const context = useContext(TrackActionsContext);
  if (!context) {
    throw new Error("useTrackActions deve ser usado dentro de AudioPlayerProvider");
  }
  return context;
};

export const useAudioPlayer = () => {
  const context = useContext(AudioPlayerContext);
  if (!context) {
    throw new Error("useAudioPlayer deve ser usado dentro de AudioPlayerProvider");
  }
  return context;
};
