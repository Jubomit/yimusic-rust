import React, { createContext, useContext, useState, useEffect, useRef } from "react";
import { EQUALIZER_PRESETS } from "../data/mockData";
import { ytm, isYtmAvailable } from "../services/ytm";
import { invalidateYtmCache } from "../hooks/useYtm";

// Faixa "vazia" exibida enquanto nada foi escolhido para tocar
const EMPTY_TRACK = {
  id: "",
  title: "Nada tocando",
  artist: "Escolha uma música",
  album: "",
  duration: 0,
  audioUrl: "",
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

export const AudioPlayerProvider = ({ children }) => {
  // Estado da faixa atual e fila
  const [queue, setQueue] = useState([]);
  const [currentTrackIndex, setCurrentTrackIndex] = useState(0);
  const [isPlaying, setIsPlaying] = useState(false);
  const [currentTime, setCurrentTime] = useState(0);
  const [duration, setDuration] = useState(0);
  const [volume, setVolume] = useState(0.8);
  const [isMuted, setIsMuted] = useState(false);
  const [repeatMode, setRepeatMode] = useState("all"); // 'off' | 'all' | 'one'
  const [isShuffle, setIsShuffle] = useState(false);

  // Modos de exibição da UI
  const [showLyrics, setShowLyrics] = useState(false);
  const [showVisualizer, setShowVisualizer] = useState(false);
  const [showEqualizer, setShowEqualizer] = useState(false);
  const [showQueue, setShowQueue] = useState(false);
  const [isMiniPlayer, setIsMiniPlayer] = useState(false);

  // Equalizador (5 bandas: 60Hz, 250Hz, 1kHz, 4kHz, 16kHz)
  const [eqPreset, setEqPreset] = useState("flat");
  const [eqGains, setEqGains] = useState([0, 0, 0, 0, 0]);

  // Curtidas & Histórico
  const [likedTrackIds, setLikedTrackIds] = useState(() => {
    try {
      const saved = localStorage.getItem("ytm_liked_tracks");
      return saved ? JSON.parse(saved) : [];
    } catch {
      return [];
    }
  });
  // Dados das faixas curtidas nesta sessão (para exibir na tela de curtidas sem recarregar)
  const [likedTracksData, setLikedTracksData] = useState({});

  const [history, setHistory] = useState([]);

  // Notificação no Discord RPC
  const [discordRpcEnabled, setDiscordRpcEnabled] = useState(true);

  // Conta do YouTube / Google vinculada (Obrigatória e Validada para acesso)
  const [userAccount, setUserAccount] = useState(() => {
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
  const [isSyncingLibrary, setIsSyncingLibrary] = useState(false);
  // Aviso de segurança exibido na tela de login (ex.: sessão revogada pelo Google)
  const [sessionNotice, setSessionNotice] = useState("");

  const connectAccount = (accountData) => {
    if (!isAccountValid(accountData)) {
      console.warn("[Segurança] Tentativa de conectar conta inválida ou adulterada.");
      return false;
    }
    setUserAccount(accountData);
    try {
      localStorage.setItem("ytm_user_account", JSON.stringify(accountData));
    } catch (e) {
      console.warn("Erro ao salvar conta:", e);
    }
    return true;
  };

  const disconnectAccount = () => {
    setIsPlaying(false);
    if (audioRef.current) {
      audioRef.current.pause();
      audioRef.current.src = "";
    }
    setUserAccount(null);
    setShowAccountModal(false);
    try {
      localStorage.removeItem("ytm_user_account");
    } catch (e) {
      console.warn("Erro ao remover conta:", e);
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
        } else if (res?.revoked) {
          setSessionNotice(res.error || "Sua sessão foi revogada. Conecte-se novamente.");
          disconnectAccount();
        }
      }
    } catch (e) {
      console.warn("Falha ao sincronizar biblioteca:", e);
    } finally {
      setIsSyncingLibrary(false);
    }
  };

  // Referências de Áudio e Web Audio API
  const audioRef = useRef(null);
  const audioContextRef = useRef(null);
  const analyserRef = useRef(null);
  const filterNodesRef = useRef([]);
  const sourceNodeRef = useRef(null);
  const animationFrameRef = useRef(null);
  const [frequencyData, setFrequencyData] = useState(new Uint8Array(32));

  const currentTrack = queue[currentTrackIndex] || EMPTY_TRACK;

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

  // Inicializar Web Audio API no primeiro clique do usuário
  const initWebAudio = () => {
    if (audioContextRef.current || !audioRef.current) return;

    try {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      const ctx = new AudioCtx();
      audioContextRef.current = ctx;

      const analyser = ctx.createAnalyser();
      analyser.fftSize = 64;
      analyserRef.current = analyser;

      // Criar 5 filtros de banda para o equalizador
      const frequencies = [60, 250, 1000, 4000, 14000];
      const filters = frequencies.map((freq, idx) => {
        const filter = ctx.createBiquadFilter();
        if (idx === 0) {
          filter.type = "lowshelf";
        } else if (idx === frequencies.length - 1) {
          filter.type = "highshelf";
        } else {
          filter.type = "peaking";
          filter.Q.value = 1.0;
        }
        filter.frequency.value = freq;
        filter.gain.value = eqGains[idx] || 0;
        return filter;
      });
      filterNodesRef.current = filters;

      // Conectar elemento de áudio aos nós
      const source = ctx.createMediaElementSource(audioRef.current);
      sourceNodeRef.current = source;

      // Encadeamento: Source -> Filter 0 -> Filter 1 ... -> Filter 4 -> Analyser -> Destination
      let lastNode = source;
      filters.forEach((f) => {
        lastNode.connect(f);
        lastNode = f;
      });
      lastNode.connect(analyser);
      analyser.connect(ctx.destination);
    } catch (err) {
      console.warn("Web Audio API inicializada em modo simplificado:", err);
    }
  };

  // Loop de atualização de frequências para visualizadores de áudio
  useEffect(() => {
    const updateSpectrum = () => {
      if (analyserRef.current && isPlaying) {
        const data = new Uint8Array(analyserRef.current.frequencyBinCount);
        analyserRef.current.getByteFrequencyData(data);
        setFrequencyData(data);
      } else if (!isPlaying) {
        // Se pausado, decai gradativamente para zero
        setFrequencyData((prev) => {
          let hasVal = false;
          const copy = new Uint8Array(prev.length);
          for (let i = 0; i < prev.length; i++) {
            copy[i] = Math.max(0, Math.floor(prev[i] * 0.85));
            if (copy[i] > 0) hasVal = true;
          }
          return hasVal ? copy : new Uint8Array(32);
        });
      }
      animationFrameRef.current = requestAnimationFrame(updateSpectrum);
    };

    animationFrameRef.current = requestAnimationFrame(updateSpectrum);
    return () => cancelAnimationFrame(animationFrameRef.current);
  }, [isPlaying]);

  // Aplicar ganhos do equalizador nos filtros de áudio
  useEffect(() => {
    if (filterNodesRef.current.length === 5) {
      filterNodesRef.current.forEach((filter, idx) => {
        if (filter && filter.gain) {
          filter.gain.value = eqGains[idx] || 0;
        }
      });
    }
  }, [eqGains]);

  // Atualizar áudio quando muda de faixa (com trava de autenticação estrita)
  useEffect(() => {
    if (!audioRef.current) return;

    if (!isAccountValid(userAccount)) {
      audioRef.current.pause();
      audioRef.current.src = "";
      setIsPlaying(false);
      return;
    }

    if (!currentTrack.audioUrl) {
      audioRef.current.pause();
      audioRef.current.removeAttribute("src");
      setIsPlaying(false);
      return;
    }

    audioRef.current.src = currentTrack.audioUrl;
    audioRef.current.load();
    setCurrentTime(0);
    setDuration(currentTrack.duration || 0);

    // Adiciona ao histórico de reprodução
    setHistory((prev) => {
      const filtered = prev.filter((item) => item.id !== currentTrack.id);
      return [currentTrack, ...filtered].slice(0, 30);
    });

    if (isPlaying) {
      audioRef.current
        .play()
        .then(() => {
          if (audioContextRef.current?.state === "suspended") {
            audioContextRef.current.resume();
          }
        })
        .catch((err) => {
          console.warn("Autoplay bloqueado pelo navegador:", err);
          setIsPlaying(false);
        });
    }
  }, [currentTrack.id, userAccount]);

  // Controle de Play/Pause com Trava de Segurança
  const togglePlay = () => {
    if (!isAccountValid(userAccount)) {
      setIsPlaying(false);
      if (audioRef.current) {
        audioRef.current.pause();
        audioRef.current.src = "";
      }
      return;
    }

    initWebAudio();
    if (!audioRef.current) return;

    if (audioContextRef.current?.state === "suspended") {
      audioContextRef.current.resume();
    }

    if (isPlaying) {
      audioRef.current.pause();
      setIsPlaying(false);
    } else {
      audioRef.current
        .play()
        .then(() => setIsPlaying(true))
        .catch((e) => {
          console.error("Erro ao tocar áudio:", e);
          setIsPlaying(false);
        });
    }
  };

  const playTrack = (track, newQueue = null) => {
    if (!isAccountValid(userAccount)) {
      setIsPlaying(false);
      return;
    }

    initWebAudio();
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

  const nextTrack = () => {
    if (!isAccountValid(userAccount) || queue.length === 0) return;

    if (repeatMode === "one" && audioRef.current) {
      audioRef.current.currentTime = 0;
      audioRef.current.play();
      return;
    }

    if (isShuffle) {
      const nextIdx = Math.floor(Math.random() * queue.length);
      setCurrentTrackIndex(nextIdx);
    } else {
      setCurrentTrackIndex((prev) => (prev + 1) % queue.length);
    }
    setIsPlaying(true);
  };

  const prevTrack = () => {
    if (!isAccountValid(userAccount) || queue.length === 0) return;

    if (currentTime > 4 && audioRef.current) {
      audioRef.current.currentTime = 0;
      setCurrentTime(0);
      return;
    }
    setCurrentTrackIndex((prev) => (prev - 1 + queue.length) % queue.length);
    setIsPlaying(true);
  };

  const seekTo = (seconds) => {
    if (!isAccountValid(userAccount)) return;

    if (audioRef.current) {
      audioRef.current.currentTime = seconds;
      setCurrentTime(seconds);
    }
  };

  const changeVolume = (newVol) => {
    const clamped = Math.max(0, Math.min(1, newVol));
    setVolume(clamped);
    if (audioRef.current) {
      audioRef.current.volume = isMuted ? 0 : clamped;
    }
    if (clamped > 0 && isMuted) {
      setIsMuted(false);
    }
  };

  const toggleMute = () => {
    setIsMuted((prev) => {
      const next = !prev;
      if (audioRef.current) {
        audioRef.current.volume = next ? 0 : volume;
      }
      return next;
    });
  };

  // Aceita a faixa inteira (preferido) ou só o id; sincroniza com a conta do YouTube Music
  const toggleLike = (trackOrId) => {
    const id = typeof trackOrId === "string" ? trackOrId : trackOrId?.id;
    if (!id) return;
    const track =
      typeof trackOrId === "object"
        ? trackOrId
        : queue.find((t) => t.id === id) || likedTracksData[id] || history.find((t) => t.id === id);
    const willLike = !likedTrackIds.includes(id);

    setLikedTrackIds((prev) => (willLike ? [...prev, id] : prev.filter((x) => x !== id)));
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

  // Eventos do elemento HTML5 de áudio
  const handleTimeUpdate = () => {
    if (audioRef.current) {
      setCurrentTime(audioRef.current.currentTime);
    }
  };

  const handleLoadedMetadata = () => {
    if (audioRef.current && audioRef.current.duration) {
      setDuration(audioRef.current.duration);
    }
  };

  const handleEnded = () => {
    if (repeatMode === "one") {
      if (audioRef.current) {
        audioRef.current.currentTime = 0;
        audioRef.current.play();
      }
    } else {
      nextTrack();
    }
  };

  return (
    <AudioPlayerContext.Provider
      value={{
        queue,
        setQueue,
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
        isMiniPlayer,
        setIsMiniPlayer,
        // Equalizador
        eqPreset,
        eqGains,
        applyEqualizerPreset,
        setSpecificGain,
        // Discord RPC
        discordRpcEnabled,
        setDiscordRpcEnabled,
        // Conta de Usuário & Sincronização
        userAccount,
        showAccountModal,
        setShowAccountModal,
        connectAccount,
        disconnectAccount,
        syncLibrary,
        reconnectWithCookies,
        isSyncingLibrary,
        sessionNotice,
        setSessionNotice
      }}
    >
      <audio
        ref={audioRef}
        crossOrigin="anonymous"
        onTimeUpdate={handleTimeUpdate}
        onLoadedMetadata={handleLoadedMetadata}
        onEnded={handleEnded}
        onError={() => {
          if (currentTrack.audioUrl) {
            console.error(`Falha ao reproduzir "${currentTrack.title}" (${currentTrack.id}).`);
            setIsPlaying(false);
          }
        }}
      />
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
