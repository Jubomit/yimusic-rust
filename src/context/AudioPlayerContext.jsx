import React, { createContext, useContext, useState, useEffect, useRef, useMemo } from "react";
import { EQUALIZER_PRESETS } from "../data/mockData";
import { ytm, isYtmAvailable } from "../services/ytm";
import { player, isPlayerAvailable } from "../services/player";
import { invalidateYtmCache, dropYtmCache } from "../hooks/useYtm";
import { useToast } from "./ToastContext";

// Faixa "vazia" exibida enquanto nada foi escolhido para tocar
const EMPTY_TRACK = {
  id: "",
  title: "Nada tocando",
  artist: "Escolha uma música",
  album: "",
  duration: 0,
  cover: "",
  color: "#ff0033",
  secondaryColor: "#7928ca",
  genre: "",
  plays: "",
  lyrics: []
};

// Validador estrito de sessão do Google para impedir adulteração de estado ou injeções
export const isAccountValid = (acc) => {
  if (!acc || typeof acc !== "object") return false;
  if (acc.isConnected !== true) return false;
  // E-mail é opcional (o Innertube nem sempre o informa), mas se vier precisa ser válido
  if (typeof acc.email !== "string") return false;
  if (acc.email && (!acc.email.includes("@") || !acc.email.includes(".") || acc.email.length < 5)) return false;
  if (typeof acc.name !== "string" || acc.name.trim().length < 2) return false;
  return true;
};

const AudioPlayerContext = createContext(null);

// Preferências do player (volume, mudo, repeat, shuffle, EQ) e última sessão (fila, faixa, tempo)
const PREFS_KEY = "ytm_player_prefs";
const SESSION_KEY = "ytm_player_session";
const MAX_SAVED_QUEUE = 100;
const TRACK_FIELDS = ["id", "title", "artist", "album", "duration", "cover", "color", "secondaryColor"];

const readJson = (key) => {
  try {
    const raw = localStorage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
};

const writeJson = (key, value) => {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* sem armazenamento: vale só nesta sessão */
  }
};

const loadPrefs = () => {
  const p = readJson(PREFS_KEY);
  const prefs = { volume: 0.8, muted: false, repeat: "all", shuffle: false, eqPreset: "flat", eqGains: [0, 0, 0, 0, 0] };
  if (!p || typeof p !== "object") return prefs;
  if (typeof p.volume === "number" && p.volume >= 0 && p.volume <= 1) prefs.volume = p.volume;
  if (typeof p.muted === "boolean") prefs.muted = p.muted;
  if (["off", "all", "one"].includes(p.repeat)) prefs.repeat = p.repeat;
  if (typeof p.shuffle === "boolean") prefs.shuffle = p.shuffle;
  if (Array.isArray(p.eqGains) && p.eqGains.length === 5 && p.eqGains.every((g) => Number.isFinite(g) && Math.abs(g) <= 24)) {
    prefs.eqGains = p.eqGains;
    prefs.eqPreset = p.eqPreset === "custom" || EQUALIZER_PRESETS[p.eqPreset] ? p.eqPreset : "custom";
  }
  return prefs;
};

const loadSession = () => {
  const s = readJson(SESSION_KEY);
  if (!s || !Array.isArray(s.queue)) return null;
  const queue = s.queue
    .filter((t) => t && typeof t.id === "string" && /^[\w-]{11}$/.test(t.id))
    .slice(0, MAX_SAVED_QUEUE)
    .map((t) => ({ ...EMPTY_TRACK, ...Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]]).filter(([, v]) => v !== undefined)) }));
  if (!queue.length) return null;
  const index = Number.isInteger(s.index) && s.index >= 0 && s.index < queue.length ? s.index : 0;
  const time = Number.isFinite(s.time) && s.time > 0 ? s.time : 0;
  return { queue, index, time };
};

export const AudioPlayerProvider = ({ children }) => {
  const [initialPrefs] = useState(loadPrefs);
  const [initialSession] = useState(loadSession);

  // Estado da faixa atual e fila (restaurados da última sessão, sempre pausados)
  const [queue, setQueue] = useState(initialSession?.queue ?? []);
  const [currentTrackIndex, setCurrentTrackIndex] = useState(initialSession?.index ?? 0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(initialSession?.time ?? 0);
  const [duration, setDuration] = useState(initialSession?.queue[initialSession.index].duration || 0);
  const [volume, setVolume] = useState(initialPrefs.volume);
  const [isMuted, setIsMuted] = useState(initialPrefs.muted);
  const [repeatMode, setRepeatMode] = useState(initialPrefs.repeat); // 'off' | 'all' | 'one'
  const [isShuffle, setIsShuffle] = useState(initialPrefs.shuffle);
  // Faixa restaurada que o player oculto ainda não carregou: carrega só no primeiro Play
  const restoredRef = useRef(initialSession ? { id: initialSession.queue[initialSession.index].id, time: initialSession.time } : null);
  // Posição a retomar assim que a faixa restaurada começar a tocar
  const pendingSeekRef = useRef(null);

  // Modos de exibição da UI
  const [showLyrics, setShowLyrics] = useState(false);
  const [showVisualizer, setShowVisualizer] = useState(false);
  const [showEqualizer, setShowEqualizer] = useState(false);
  const [showQueue, setShowQueue] = useState(false);
  const [showNowPlaying, setShowNowPlaying] = useState(false);
  const [isMiniPlayer, setIsMiniPlayer] = useState(false);

  // Equalizador (5 bandas: 60Hz, 250Hz, 1kHz, 4kHz, 16kHz)
  const [eqPreset, setEqPreset] = useState(initialPrefs.eqPreset);
  const [eqGains, setEqGains] = useState(initialPrefs.eqGains);

  // Curtidas & Histórico
  const [likedTrackIds, setLikedTrackIds] = useState(() => {
    try {
      const saved = localStorage.getItem("ytm_liked_tracks");
      const parsed = saved ? JSON.parse(saved) : [];
      // Valor adulterado (objeto, números...) derrubaria `.includes`: aceita só array de strings
      return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string") : [];
    } catch {
      return [];
    }
  });
  // Dados das faixas curtidas nesta sessão (para exibir na tela de curtidas sem recarregar)
  const [likedTracksData, setLikedTracksData] = useState({});

  const [history, setHistory] = useState([]);

  // Playlists privadas: ocultas só no app (nada muda no YouTube)
  const [privatePlaylistIds, setPrivatePlaylistIds] = useState(() => {
    try {
      const parsed = JSON.parse(localStorage.getItem("ytm_private_playlists") || "[]");
      return Array.isArray(parsed) ? parsed.filter((x) => typeof x === "string") : [];
    } catch {
      return [];
    }
  });
  const isPlaylistPrivate = (id) => !!id && privatePlaylistIds.includes(id);
  // Retorna true se a playlist ficou privada, false se voltou a ficar visível
  const togglePrivatePlaylist = (id) => {
    if (typeof id !== "string" || !id || id === "LM") return false;
    const makePrivate = !privatePlaylistIds.includes(id);
    const next = makePrivate ? [...privatePlaylistIds, id] : privatePlaylistIds.filter((x) => x !== id);
    setPrivatePlaylistIds(next);
    try {
      localStorage.setItem("ytm_private_playlists", JSON.stringify(next));
    } catch {
      /* sem armazenamento: vale só nesta sessão */
    }
    return makePrivate;
  };

  // Notificação no Discord RPC
  // Só preferência salva (sem integração ainda); desativado por padrão
  const [discordRpcEnabled, setDiscordRpcState] = useState(() => {
    try {
      return localStorage.getItem("ytm_discord_rpc") === "true";
    } catch {
      return false;
    }
  });
  const setDiscordRpcEnabled = (enabled) => {
    setDiscordRpcState(!!enabled);
    try {
      localStorage.setItem("ytm_discord_rpc", enabled ? "true" : "false");
    } catch {
      /* sem armazenamento: vale só nesta sessão */
    }
  };

  // Conta do YouTube / Google vinculada (Obrigatória e Validada para acesso)
  const [storedAccount, setUserAccount] = useState(() => {
    try {
      const saved = localStorage.getItem("ytm_user_account");
      if (saved) {
        const parsed = JSON.parse(saved);
        if (isAccountValid(parsed)) {
          return parsed;
        } else {
          localStorage.removeItem("ytm_user_account");
        }
      }
      return null;
    } catch {
      localStorage.removeItem("ytm_user_account");
      return null;
    }
  });
  const [showAccountModal, setShowAccountModal] = useState(false);
  // Só dev (Dev Error Log): força o avatar para testar o fallback. null = foto real, "" = sem foto, URL = imagem
  const [devAvatarOverride, setDevAvatarOverride] = useState(null);
  const userAccount = useMemo(
    () => (storedAccount && devAvatarOverride !== null ? { ...storedAccount, avatar: devAvatarOverride } : storedAccount),
    [storedAccount, devAvatarOverride]
  );
  const [isSyncingLibrary, setIsSyncingLibrary] = useState(false);
  // Aviso de segurança exibido na tela de login (ex.: sessão revogada pelo Google)
  const [sessionNotice, setSessionNoticeRaw] = useState("");
  const { showToast } = useToast();
  const toastRef = useRef(showToast);
  toastRef.current = showToast;
  const setSessionNotice = (msg) => {
    setSessionNoticeRaw(msg);
    if (msg) toastRef.current(msg, "error");
  };

  const connectAccount = (accountData) => {
    if (!isAccountValid(accountData)) {
      console.warn("[Segurança] Tentativa de conectar conta inválida ou adulterada.");
      return false;
    }
    setUserAccount(accountData);
    try {
      // Persiste só o mínimo para abrir offline. A autorização real vive no processo principal
      // (cofre + canais IPC): este cache é só UX e é revalidado com o main a cada abertura.
      const { isConnected, name, email, avatar, isPremium } = accountData;
      localStorage.setItem("ytm_user_account", JSON.stringify({ isConnected, name, email, avatar, isPremium: !!isPremium }));
    } catch (e) {
      console.warn("Erro ao salvar conta:", e);
    }
    return true;
  };

  const disconnectAccount = () => {
    setIsPlaying(false);
    if (isPlayerAvailable()) player.pause();
    setUserAccount(null);
    setShowAccountModal(false);
    // Nada da conta anterior pode aparecer para a próxima: consultas em cache, fila e letras
    invalidateYtmCache();
    setQueue([]);
    setCurrentTrackIndex(0);
    setCurrentTime(0);
    setDuration(0);
    restoredRef.current = null;
    pendingSeekRef.current = null;
    try {
      localStorage.removeItem("ytm_user_account");
      localStorage.removeItem(SESSION_KEY);
    } catch (e) {
      console.warn("Erro ao remover conta:", e);
    }
  };

  // Logout/pânico: esquece também os dados locais do usuário (curtidas e histórico) para não vazar para a próxima conta
  const clearLocalUserData = () => {
    setLikedTrackIds([]);
    setLikedTracksData({});
    setHistory([]);
    setDiscordRpcState(false);
    setPrivatePlaylistIds([]);
    try {
      localStorage.removeItem("ytm_private_playlists");
      localStorage.removeItem("ytm_discord_rpc");
      localStorage.removeItem("ytm_liked_tracks");
      localStorage.removeItem("ytm_user_account");
      localStorage.removeItem(SESSION_KEY);
    } catch (e) {
      console.warn("Erro ao limpar dados locais:", e);
    }
  };

  // Monitora alterações externas no localStorage (ex: edição via DevTools ou outra aba)
  useEffect(() => {
    const handleStorageChange = (e) => {
      if (e.key === "ytm_user_account") {
        if (!e.newValue) {
          disconnectAccount();
        } else {
          try {
            const parsed = JSON.parse(e.newValue);
            if (!isAccountValid(parsed)) {
              disconnectAccount();
            } else {
              setUserAccount(parsed);
            }
          } catch {
            disconnectAccount();
          }
        }
      }
    };

    window.addEventListener("storage", handleStorageChange);
    return () => window.removeEventListener("storage", handleStorageChange);
  }, []);

  // Verificar se há uma conta salva no cofre do Electron na inicialização
  // (no desktop, o cofre DPAPI do processo principal é a fonte da verdade)
  useEffect(() => {
    if (typeof window !== "undefined" && window.electronAPI?.getAccount) {
      window.electronAPI.getAccount().then((res) => {
        if (res?.isConnected && res?.account && isAccountValid(res.account)) {
          connectAccount(res.account);
        } else if (res?.reason === "revoked") {
          setSessionNotice(res.message || "Sua sessão foi revogada. Conecte-se novamente.");
          disconnectAccount();
        } else if (res?.reason === "no-session") {
          // Perfil local sem sessão no cofre = perfil fantasma
          disconnectAccount();
        }
        // "offline" / "error" / "locked": mantém o perfil local até a próxima verificação
      }).catch((e) => console.warn("Verificação de conta no Electron:", e));
    }
  }, []);

  // Abre a janela segura do Google e troca a sessão salva por uma sessão por cookie
  // (necessária para biblioteca, curtidas e home personalizada do YouTube Music)
  const reconnectWithCookies = async () => {
    if (!window.electronAPI?.loginGoogleSandbox) return { success: false, error: "Disponível apenas no app desktop." };
    const res = await window.electronAPI.loginGoogleSandbox();
    if (res?.success && res.account && isAccountValid(res.account)) {
      connectAccount(res.account);
      invalidateYtmCache();
    }
    return res;
  };

  const syncLibrary = async () => {
    setIsSyncingLibrary(true);
    try {
      if (window.electronAPI?.syncLibrary) {
        const res = await window.electronAPI.syncLibrary();
        if (res?.success && res.account && isAccountValid(res.account)) {
          connectAccount({ ...res.account, lastSync: "Agora mesmo" });
          toastRef.current("Biblioteca sincronizada", "success");
        } else if (res?.revoked) {
          setSessionNotice(res.error || "Sua sessão foi revogada. Conecte-se novamente.");
          disconnectAccount();
        } else if (res && !res.success) {
          toastRef.current(res.error || "Falha ao sincronizar a biblioteca", "error");
        }
      }
    } catch (e) {
      console.warn("Falha ao sincronizar biblioteca:", e);
      toastRef.current("Falha de rede ao sincronizar a biblioteca", "error");
    } finally {
      setIsSyncingLibrary(false);
    }
  };

  // Espectro (vem do motor de reprodução) e estados do player oculto
  const [frequencyData, setFrequencyData] = useState(new Uint8Array(32));
  const [isAd, setIsAd] = useState(false);
  const [isBuffering, setIsBuffering] = useState(false);

  const queueTrack = queue[currentTrackIndex] || EMPTY_TRACK;

  // Cores do tema vindas da capa (extraídas no main). Enquanto carrega ou se falhar, vale a cor da faixa.
  const [coverTheme, setCoverTheme] = useState({ cover: "", color: "", secondaryColor: "" });
  useEffect(() => {
    const cover = queueTrack.cover;
    if (!cover || !isYtmAvailable()) return undefined;
    let cancelled = false;
    ytm
      .coverColor(cover)
      .then((res) => {
        if (!cancelled && res?.color) setCoverTheme({ cover, color: res.color, secondaryColor: res.secondaryColor });
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [queueTrack.cover]);

  const currentTrack = useMemo(
    () =>
      coverTheme.cover && coverTheme.cover === queueTrack.cover
        ? { ...queueTrack, color: coverTheme.color, secondaryColor: coverTheme.secondaryColor }
        : queueTrack,
    [queueTrack, coverTheme]
  );

  // Valores atuais para os callbacks de eventos do player (evita closures velhas)
  const currentIdRef = useRef("");
  const isPlayingRef = useRef(false);
  const handleEndedRef = useRef(() => {});
  const lastCmdRef = useRef(0); // instante do último comando de reprodução enviado ao player
  currentIdRef.current = currentTrack.id;
  isPlayingRef.current = isPlaying;

  // Carrega a faixa no player oculto. Falha de uma faixa que já foi trocada (troca rápida) é ignorada.
  const loadInPlayer = (id, title, autoplay) => {
    player.load(id, autoplay).catch((err) => {
      if (currentIdRef.current !== id) return;
      console.error(`Falha ao reproduzir "${title}" (${id}): ${err?.message}`);
      setIsPlaying(false);
    });
  };
  // Faixa chegou ao fim (o player oculto silencia a página até recarregar)
  const trackFinished = () => duration > 0 && currentTime >= duration - 0.5;

  // Letras da faixa atual (sincronizadas via LRCLIB, ou texto simples do YouTube Music)
  const [lyricsState, setLyricsState] = useState({ id: "", lines: [], synced: false, loading: false });
  useEffect(() => {
    const track = currentTrack;
    if (!track.id || !isYtmAvailable()) {
      setLyricsState({ id: "", lines: [], synced: false, loading: false });
      return undefined;
    }
    let cancelled = false;
    setLyricsState({ id: track.id, lines: [], synced: false, loading: true });
    ytm
      .lyrics(track)
      .then((res) => {
        if (!cancelled) setLyricsState({ id: track.id, lines: res.lines || [], synced: !!res.synced, loading: false });
      })
      .catch(() => {
        if (!cancelled) setLyricsState({ id: track.id, lines: [], synced: false, loading: false });
      });
    return () => {
      cancelled = true;
    };
  }, [currentTrack.id]);

  // Salvar curtidas no LocalStorage
  useEffect(() => {
    try {
      localStorage.setItem("ytm_liked_tracks", JSON.stringify(likedTrackIds));
    } catch (e) {
      console.warn("Falha ao salvar curtidas:", e);
    }
  }, [likedTrackIds]);

  // Eventos do motor de reprodução (janela oculta do YouTube Music)
  useEffect(() => {
    if (!isPlayerAvailable()) return undefined;
    return player.onState((s) => {
      // Evento de uma faixa antiga que ainda estava terminando de ser descarregada
      if (s.videoId && s.videoId !== currentIdRef.current) return;
      setIsAd(s.ad);
      setIsBuffering(s.buffering);
      if (s.error) {
        console.error(`Falha ao reproduzir "${currentTrack.title}" (${currentTrack.id}): ${s.error}`);
        setIsPlaying(false);
        return;
      }
      if (s.ad) return; // durante o anúncio, tempo e fim não pertencem à faixa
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
      // O YouTube pausou sozinho (inatividade, etc.): sincroniza o botão. Ignora o vai-e-vem logo
      // depois de um comando nosso e o início da faixa (carregando).
      if (
        s.playing === false &&
        !s.ended &&
        !s.buffering &&
        s.currentTime > 0.5 &&
        isPlayingRef.current &&
        !restoredRef.current &&
        Date.now() - lastCmdRef.current > 2000
      ) {
        setIsPlaying(false);
      }
      if (s.ended) handleEndedRef.current();
    });
  }, []);

  // Espectro para os visualizadores
  useEffect(() => {
    if (!isPlayerAvailable()) return undefined;
    return player.onSpectrum((data) => setFrequencyData(new Uint8Array(data)));
  }, []);

  // Pausado: o espectro decai gradativamente até zero
  useEffect(() => {
    if (isPlaying) return undefined;
    const timer = setInterval(() => {
      setFrequencyData((prev) => {
        let hasVal = false;
        const copy = new Uint8Array(prev.length);
        for (let i = 0; i < prev.length; i++) {
          copy[i] = Math.floor(prev[i] * 0.85);
          if (copy[i] > 0) hasVal = true;
        }
        return hasVal ? copy : prev;
      });
    }, 50);
    return () => clearInterval(timer);
  }, [isPlaying]);

  // Equalizador e volume vivem na cadeia Web Audio da janela oculta
  useEffect(() => {
    if (isPlayerAvailable()) player.setEq(eqGains);
  }, [eqGains]);

  useEffect(() => {
    if (isPlayerAvailable()) player.setVolume(isMuted ? 0 : volume);
  }, [volume, isMuted]);

  // Renderer recarregado (Ctrl+R/HMR) com a janela oculta ainda tocando: a UI nasce pausada, então pausa o áudio também
  useEffect(() => {
    if (isPlayerAvailable()) player.pause();
  }, []);

  // Salva preferências do player
  useEffect(() => {
    writeJson(PREFS_KEY, { volume, muted: isMuted, repeat: repeatMode, shuffle: isShuffle, eqPreset, eqGains });
  }, [volume, isMuted, repeatMode, isShuffle, eqPreset, eqGains]);

  // Salva a sessão (fila, faixa e posição) para retomar na próxima abertura; só com conta válida
  const sessionRef = useRef({});
  sessionRef.current = { queue, index: currentTrackIndex, time: currentTime, valid: isAccountValid(userAccount) };
  useEffect(() => {
    const save = () => {
      const s = sessionRef.current;
      if (!s.valid || !s.queue.length) return;
      // Faixa restaurada e ainda não tocada: mantém o tempo salvo
      const time = restoredRef.current ? restoredRef.current.time : s.time;
      writeJson(SESSION_KEY, {
        queue: s.queue.slice(0, MAX_SAVED_QUEUE).map((t) => Object.fromEntries(TRACK_FIELDS.map((k) => [k, t[k]]))),
        index: Math.min(s.index, MAX_SAVED_QUEUE - 1),
        time: Math.floor(time)
      });
    };
    save();
    const timer = setInterval(save, 5000);
    window.addEventListener("beforeunload", save);
    return () => {
      clearInterval(timer);
      window.removeEventListener("beforeunload", save);
    };
  }, [queue, currentTrackIndex, userAccount]);

  // Carrega a faixa quando ela muda (com trava de autenticação estrita).
  // Depende do booleano, não do objeto da conta: sincronizar a biblioteca recria o objeto e reiniciaria a faixa.
  const accountOk = isAccountValid(userAccount);
  useEffect(() => {
    if (!isPlayerAvailable()) return;
    lastCmdRef.current = Date.now();

    if (!accountOk || !currentTrack.id) {
      player.pause();
      setIsPlaying(false);
      return;
    }

    // Faixa restaurada da sessão anterior: só carrega no primeiro Play (resumeRestored)
    if (restoredRef.current) {
      if (restoredRef.current.id === currentTrack.id) return;
      restoredRef.current = null;
    }
    pendingSeekRef.current = null;

    setCurrentTime(0);
    setDuration(currentTrack.duration || 0);

    // Adiciona ao histórico de reprodução
    setHistory((prev) => {
      const filtered = prev.filter((item) => item.id !== currentTrack.id);
      return [currentTrack, ...filtered].slice(0, 30);
    });

    loadInPlayer(currentTrack.id, currentTrack.title, isPlayingRef.current);
  }, [currentTrack.id, accountOk]);

  // Primeiro Play depois de restaurar a sessão: carrega a faixa e volta para onde parou
  const resumeRestored = () => {
    const r = restoredRef.current;
    lastCmdRef.current = Date.now();
    restoredRef.current = null;
    pendingSeekRef.current = r.time > 1 ? r.time : null;
    setCurrentTime(r.time);
    setIsPlaying(true);
    loadInPlayer(r.id, currentTrack.title, true);
  };

  // Controle de Play/Pause com Trava de Segurança
  const togglePlay = () => {
    if (!isAccountValid(userAccount)) {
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
    } else if (trackFinished()) {
      restartCurrent(); // fim da fila com repeat off: o player oculto está silenciado, recarrega
    } else {
      player.play();
      setIsPlaying(true);
    }
  };

  const playTrack = (track, newQueue = null) => {
    if (!isAccountValid(userAccount)) {
      setIsPlaying(false);
      return;
    }

    // Mesma faixa já carregada: o efeito de troca não roda, então retoma direto
    if (isPlayerAvailable() && track.id === currentTrack.id) {
      lastCmdRef.current = Date.now();
      if (restoredRef.current && restoredRef.current.id === track.id) {
        resumeRestored();
      } else if (trackFinished()) {
        restartCurrent();
      } else {
        player.play();
      }
    }

    if (newQueue) {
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

  const restartCurrent = () => {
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
  const nextTrack = (auto = false) => {
    if (!isAccountValid(userAccount) || queue.length === 0 || !isPlayerAvailable()) return;

    if (auto === true && repeatMode === "off" && !isShuffle && currentTrackIndex >= queue.length - 1) {
      player.pause();
      setIsPlaying(false);
      return;
    }

    let nextIdx;
    if (isShuffle && queue.length > 1) {
      // Sorteia entre as outras faixas (não repete a atual)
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
  };

  const prevTrack = () => {
    if (!isAccountValid(userAccount) || queue.length === 0 || !isPlayerAvailable()) return;

    if (currentTime > 4) {
      if (trackFinished()) {
        restartCurrent();
        return;
      }
      player.seek(0);
      setCurrentTime(0);
      return;
    }
    const prevIdx = (currentTrackIndex - 1 + queue.length) % queue.length;
    if (queue[prevIdx]?.id === currentTrack.id) {
      restartCurrent();
      return;
    }
    setCurrentTrackIndex(prevIdx);
    setIsPlaying(true);
  };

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

  const seekTo = (seconds) => {
    if (!isAccountValid(userAccount) || !isPlayerAvailable()) return;
    // Faixa já terminou: a página do player está silenciada (talvez com outra faixa do YouTube),
    // então recarrega e aplica o seek quando o vídeo informar a duração
    if (trackFinished() && !restoredRef.current) {
      restartCurrent();
      pendingSeekRef.current = seconds > 1 ? seconds : null;
      setCurrentTime(seconds);
      return;
    }
    player.seek(seconds);
    setCurrentTime(seconds);
  };

  const changeVolume = (newVol) => {
    const clamped = Math.max(0, Math.min(1, newVol));
    setVolume(clamped);
    if (clamped > 0 && isMuted) {
      setIsMuted(false);
    }
  };

  const toggleMute = () => setIsMuted((prev) => !prev);

  // Aceita a faixa inteira (preferido) ou só o id; sincroniza com a conta do YouTube Music
  const toggleLike = (trackOrId) => {
    const id = typeof trackOrId === "string" ? trackOrId : trackOrId?.id;
    if (!id) return;
    const track =
      typeof trackOrId === "object"
        ? trackOrId
        : queue.find((t) => t.id === id) || likedTracksData[id] || history.find((t) => t.id === id);
    const willLike = !likedTrackIds.includes(id);

    setLikedTrackIds((prev) => (willLike ? (prev.includes(id) ? prev : [...prev, id]) : prev.filter((x) => x !== id)));
    dropYtmCache("liked"); // a lista em cache não reflete mais a conta: a tela de curtidas busca de novo
    toastRef.current(willLike ? "Adicionado às curtidas" : "Removido das curtidas", "success");
    if (track) {
      setLikedTracksData((prev) => {
        const next = { ...prev };
        if (willLike) next[id] = track;
        else delete next[id];
        return next;
      });
    }

    if (isYtmAvailable()) {
      ytm.like(id, willLike).catch((e) => {
        // Login por código não permite curtir na conta: a curtida fica só neste app
        if (e?.needsCookie) return;
        console.warn("Falha ao sincronizar curtida:", e?.message);
        // Reverte a mudança local se o YouTube Music recusou
        setLikedTrackIds((prev) => (willLike ? prev.filter((x) => x !== id) : [...prev, id]));
        toastRef.current(e?.offline ? "Sem conexão: não foi possível sincronizar a curtida" : "Não foi possível sincronizar a curtida", "error");
      });
    }
  };

  const isLiked = (trackId) => likedTrackIds.includes(trackId);

  const applyEqualizerPreset = (presetKey) => {
    const preset = EQUALIZER_PRESETS[presetKey];
    if (preset) {
      setEqPreset(presetKey);
      setEqGains([...preset.gains]);
    }
  };

  const setSpecificGain = (bandIndex, gainVal) => {
    setEqPreset("custom");
    setEqGains((prev) => {
      const next = [...prev];
      next[bandIndex] = gainVal;
      return next;
    });
  };

  // Fim da faixa (avisado pelo player oculto)
  const handleEnded = () => {
    if (repeatMode === "one") {
      restartCurrent();
    } else {
      nextTrack(true);
    }
  };
  handleEndedRef.current = handleEnded;

  return (
    <AudioPlayerContext.Provider
      value={{
        queue,
        setQueue,
        removeFromQueue,
        currentTrack,
        currentTrackIndex,
        isPlaying,
        currentTime,
        duration,
        volume,
        isMuted,
        repeatMode,
        setRepeatMode,
        isShuffle,
        setIsShuffle,
        togglePlay,
        playTrack,
        nextTrack,
        prevTrack,
        seekTo,
        changeVolume,
        toggleMute,
        toggleLike,
        isLiked,
        likedTrackIds,
        likedTracksData,
        setLikedTrackIds,
        history,
        frequencyData,
        isAd,
        isBuffering,
        // Letras
        lyrics: lyricsState.lines,
        lyricsSynced: lyricsState.synced,
        lyricsLoading: lyricsState.loading,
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
        // Equalizador
        eqPreset,
        eqGains,
        applyEqualizerPreset,
        setSpecificGain,
        // Playlists privadas (ocultas no app)
        privatePlaylistIds,
        isPlaylistPrivate,
        togglePrivatePlaylist,
        // Discord RPC
        discordRpcEnabled,
        setDiscordRpcEnabled,
        // Conta de Usuário & Sincronização
        userAccount,
        devAvatarOverride,
        setDevAvatarOverride,
        showAccountModal,
        setShowAccountModal,
        connectAccount,
        disconnectAccount,
        clearLocalUserData,
        syncLibrary,
        reconnectWithCookies,
        isSyncingLibrary,
        sessionNotice,
        setSessionNotice
      }}
    >
      {children}
    </AudioPlayerContext.Provider>
  );
};

export const useAudioPlayer = () => {
  const context = useContext(AudioPlayerContext);
  if (!context) {
    throw new Error("useAudioPlayer deve ser usado dentro de AudioPlayerProvider");
  }
  return context;
};
