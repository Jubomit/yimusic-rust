import React, { useState, useEffect, useRef, lazy, Suspense } from "react";
import { AudioPlayerProvider, useAudioPlayer } from "./context/AudioPlayerContext";
import { isAccountValid } from "./utils/account";
import { TitleBar } from "./components/TitleBar";
import { Sidebar } from "./components/Sidebar";
import { Header } from "./components/Header";
import { PlayerBar } from "./components/PlayerBar";
import "./components/NowPlaying.css"; // também traz estilos globais (.tab-transition...)
import { MiniPlayer } from "./components/MiniPlayer";
import { GoogleLoginScreen } from "./components/GoogleLoginScreen";
import { DevErrorProvider, DEV_LOG_ENABLED } from "./context/DevErrorContext";
import { PlaylistPickerProvider } from "./context/PlaylistPickerContext";
import { TrackMenuProvider } from "./context/TrackMenuContext";
import { ArtistNavProvider, useArtistOpener } from "./context/ArtistNavContext";
import { ToastProvider } from "./context/ToastContext";
import { SecurityProvider, useSecurity } from "./context/SecurityContext";
import { LockScreen } from "./components/LockScreen";
import { ThemeProvider } from "./context/ThemeContext";
import { ShortcutsModal } from "./components/ShortcutsModal";
import { viewLoaders } from "./routes";
import { 
  DevErrorToast, 
  DevErrorFloatingBadge, 
  DevErrorModal, 
  ErrorBoundary 
} from "./components/DevErrorLog";

// Vistas Principais: Início no pacote inicial; o resto (e os overlays) em chunks carregados na 1ª abertura.
// Os loaders vivem em routes.js: a Sidebar pré-carrega o mesmo chunk no hover/foco (#93)
import { HomeView } from "./components/MainViews/HomeView";
import { AsyncState } from "./components/MainViews/shared";
const named = (load, name) => lazy(() => load().then((m) => ({ default: m[name] })));
const ExploreView = named(viewLoaders.explore, "ExploreView");
const LibraryView = named(viewLoaders.library, "LibraryView");
const LikedView = named(viewLoaders.liked, "LikedView");
const SearchView = named(viewLoaders.search, "SearchView");
const HistoryView = named(viewLoaders.history, "HistoryView");
const DownloadsView = named(viewLoaders.downloads, "DownloadsView");
const SettingsView = named(viewLoaders.settings, "SettingsView");
const PlaylistDetailView = named(viewLoaders.playlist, "PlaylistDetailView");
const ArtistView = named(viewLoaders.artist, "ArtistView");
const LyricsModal = named(() => import("./components/LyricsModal"), "LyricsModal");
const EqualizerModal = named(() => import("./components/EqualizerModal"), "EqualizerModal");
const NowPlaying = named(() => import("./components/NowPlaying"), "NowPlaying");
const VisualizerOverlay = named(() => import("./components/VisualizerOverlay"), "VisualizerOverlay");
const QueueDrawer = named(() => import("./components/QueueDrawer"), "QueueDrawer");
// Modal de conta é grande e raramente aberto: fora do pacote crítico.
const AccountModal = named(() => import("./components/AccountModal"), "AccountModal");

const TEXT_INPUT_TYPES = new Set(["text", "search", "password", "email", "number", "url", "tel"]);
const isTextField = (el) =>
  el?.tagName === "TEXTAREA" ||
  el?.tagName === "SELECT" ||
  el?.isContentEditable ||
  (el?.tagName === "INPUT" && TEXT_INPUT_TYPES.has(el.type));

const MainApp = () => {
  const { 
    currentTrack, 
    togglePlay,
    toggleMute,
    changeVolume,
    nextTrack,
    prevTrack,
    volume,
    showLyrics,
    isMiniPlayer,
    showEqualizer,
    showVisualizer,
    showQueue,
    showNowPlaying,
    setShowLyrics,
    setShowEqualizer,
    setShowVisualizer,
    setShowQueue,
    setShowNowPlaying,
    setIsMiniPlayer,
    userAccount
  } = useAudioPlayer();
  const { locked, ready } = useSecurity();

  const [activeTab, setActiveTab] = useState("home");
  const [selectedMood, setSelectedMood] = useState("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedPlaylist, setSelectedPlaylist] = useState(null);
  const [selectedArtist, setSelectedArtist] = useState(null); // { id, name }
  const [artistReturn, setArtistReturn] = useState(null); // onde o usuário estava antes de abrir o artista
  // #71 Cheat sheet de atalhos (tecla "?")
  const [showShortcuts, setShowShortcuts] = useState(false);
  const scrollRef = useRef(null);

  // Volume via ref: o atalho global de teclado lê o valor atual sem re-registrar
  // o listener a cada passo do slider (volume sai das deps do efeito).
  const volumeRef = useRef(volume);
  useEffect(() => {
    volumeRef.current = volume;
  }, [volume]);

  // Nova aba/playlist/artista começa no topo
  useEffect(() => {
    scrollRef.current?.scrollTo(0, 0);
  }, [activeTab, selectedPlaylist?.id, selectedArtist?.id]);

  // #93 Preload dos chunks das 3 abas mais usadas em tempo ocioso
  // (Início já vem no pacote inicial; as outras chegam no hover/foco da Sidebar)
  useEffect(() => {
    const preload = () => {
      viewLoaders.library();
      viewLoaders.search();
      viewLoaders.liked();
    };
    if (typeof window.requestIdleCallback === "function") {
      const id = window.requestIdleCallback(preload, { timeout: 2000 });
      return () => window.cancelIdleCallback?.(id);
    }
    const timer = setTimeout(preload, 2000);
    return () => clearTimeout(timer);
  }, []);

  // Saiu da conta (logout, sessão revogada, pânico): a próxima conta não herda aba, playlist aberta nem busca
  const accountOkNav = isAccountValid(userAccount);
  useEffect(() => {
    if (accountOkNav) return;
    setActiveTab("home");
    setSelectedMood("all");
    setSearchQuery("");
    setSelectedPlaylist(null);
    setSelectedArtist(null);
    setArtistReturn(null);
  }, [accountOkNav]);

  // Sidebar: recolhe sozinha em janelas estreitas (<900px); o botão alterna manualmente
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => window.matchMedia("(max-width: 900px)").matches);
  useEffect(() => {
    const mq = window.matchMedia("(max-width: 900px)");
    const onChange = (e) => setSidebarCollapsed(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Clique do mouse não deixa botões/barras focados: senão o próximo Espaço (play/pause global)
  // liga o :focus-visible e o último item clicado ganha o contorno vermelho. Tab continua focando.
  useEffect(() => {
    const keepFocusOff = (e) => {
      if (e.button !== 0) return;
      if (e.target?.closest?.('button, [role="button"], [role="slider"]')) e.preventDefault();
    };
    document.addEventListener("mousedown", keepFocusOff);
    return () => document.removeEventListener("mousedown", keepFocusOff);
  }, []);

  // Atalhos de teclado globais desktop (Bloqueados se não autenticado)
  useEffect(() => {
    const handleKeyDown = (e) => {
      // Bloqueio Total: se não estiver autenticado, nenhum comando de mídia é executado
      if (!isAccountValid(userAccount) || locked) return;

      // Tecla segurada repetiria o comando ~30x/s (pular faixas, piscar play/mudo)
      if (e.repeat) return;
      // Ignorar só onde se digita: campos de texto não disparam atalhos (Espaço, M, ?, setas)
      if (isTextField(e.target)) return;
      // Espaço marca/desmarca o checkbox ou radio focado (Configurações, Segurança)
      if (e.code === "Space" && e.target?.tagName === "INPUT" && (e.target.type === "checkbox" || e.target.type === "radio")) return;
      // "Adicionar à playlist": Espaço/Enter escolhem a playlist focada, não mexem na reprodução.
      // Nos outros modais (letras, fila, EQ...) o atalho vale e o preventDefault impede o Espaço de
      // acionar o botão focado (era sempre o "Fechar").
      if (e.target.closest?.("[data-no-media-keys]")) return;

      // Setas e modificadores: input range e sliders (role="slider") já usam as setas para si —
      // o atalho global não pode disputar o mesmo comando com o elemento focado
      const focused = document.activeElement;
      const sliderOrFieldFocused =
        focused?.tagName === "INPUT" ||
        focused?.tagName === "TEXTAREA" ||
        focused?.tagName === "SELECT" ||
        focused?.isContentEditable ||
        focused?.getAttribute?.("role") === "slider" ||
        Boolean(focused?.closest?.('[role="slider"]'));

      if (e.code === "Space") {
        e.preventDefault();
        togglePlay();
        return;
      }

      // #73 Tecla M: mute (sem modificadores, para não brigar com atalhos do sistema)
      if (e.code === "KeyM" && !e.ctrlKey && !e.altKey && !e.metaKey) {
        e.preventDefault();
        toggleMute();
        return;
      }

      // #73 Volume em passos de 5% via ref (o changeVolume já limita em 0–1).
      if (e.ctrlKey && !e.metaKey && !e.altKey && (e.code === "ArrowUp" || e.code === "ArrowDown")) {
        if (sliderOrFieldFocused) return;
        e.preventDefault();
        changeVolume(volumeRef.current + (e.code === "ArrowUp" ? 0.05 : -0.05));
        return;
      }

      // #73 Faixa anterior/próxima pelas setas: só quando nenhum slider/campo tem foco
      if ((e.code === "ArrowLeft" || e.code === "ArrowRight") && !e.ctrlKey && !e.altKey && !e.metaKey) {
        if (sliderOrFieldFocused) return;
        e.preventDefault();
        if (e.code === "ArrowLeft") prevTrack();
        else nextTrack();
        return;
      }

      // #71 "?" abre a cheat sheet de atalhos (fora de campos de texto — já garantido acima)
      if (e.key === "?" && !e.ctrlKey && !e.altKey && !e.metaKey) {
        e.preventDefault();
        setShowShortcuts(true);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [togglePlay, toggleMute, changeVolume, nextTrack, prevTrack, userAccount, locked]);

  const handleSelectPlaylist = (playlist) => {
    setSelectedPlaylist(playlist);
    setActiveTab("playlist-detail");
  };

  // Abre o perfil de um artista (clique no nome, menu ⋯). Fecha os overlays que cobririam a tela e guarda de onde veio
  // (só da 1ª vez: artista → artista volta para a tela original)
  const handleSelectArtist = (artist) => {
    if (!artist?.id) return;
    setShowLyrics(false);
    setShowEqualizer(false);
    setShowVisualizer(false);
    setShowQueue(false);
    setShowNowPlaying(false);
    setIsMiniPlayer(false);
    if (activeTab !== "artist-detail") setArtistReturn({ tab: activeTab, playlist: selectedPlaylist });
    setSelectedArtist({ id: artist.id, name: artist.name || "" });
    setActiveTab("artist-detail");
  };
  useArtistOpener(handleSelectArtist);

  const handleBackFromArtist = () => {
    const back = artistReturn;
    if (back?.tab === "playlist-detail" && back.playlist) setSelectedPlaylist(back.playlist);
    setActiveTab(back?.tab && back.tab !== "artist-detail" && (back.tab !== "playlist-detail" || back.playlist) ? back.tab : "home");
    setArtistReturn(null);
  };

  const renderActiveView = () => {
    if (activeTab === "search") {
      return <SearchView searchQuery={searchQuery} setSearchQuery={setSearchQuery} onSelectPlaylist={handleSelectPlaylist} />;
    }
    if (activeTab === "explore") {
      return <ExploreView onSelectPlaylist={handleSelectPlaylist} />;
    }
    if (activeTab === "library") {
      return (
        <LibraryView 
          onSelectPlaylist={handleSelectPlaylist} 
          setActiveTab={setActiveTab} 
        />
      );
    }
    if (activeTab === "liked") {
      return <LikedView />;
    }
    if (activeTab === "history") {
      return <HistoryView />;
    }
    if (activeTab === "settings") {
      return <SettingsView />;
    }
    if (activeTab === "downloads") {
      return <DownloadsView onBack={() => setActiveTab("home")} onExplore={() => setActiveTab("explore")} />; // [FEATURE:DOWNLOADS]
    }
    if (activeTab === "playlist-detail" && selectedPlaylist) {
      return (
        <PlaylistDetailView
          playlist={selectedPlaylist}
          onPlaylistUpdated={(updated) => setSelectedPlaylist(updated)}
          onPlaylistDeleted={() => {
            setSelectedPlaylist(null);
            setActiveTab("library");
          }}
        />
      );
    }
    if (activeTab === "artist-detail" && selectedArtist) {
      return <ArtistView artist={selectedArtist} onBack={handleBackFromArtist} onSelectPlaylist={handleSelectPlaylist} />;
    }
    return (
      <HomeView 
        selectedMood={selectedMood} 
        onSelectPlaylist={handleSelectPlaylist} 
      />
    );
  };

  // Até o main dizer se o app está bloqueado, nada da conta (avatar, fila, capa) aparece
  if (!ready) return <div className="app-container" aria-busy="true" />;

  // Barreira Obrigatória e Rigorosa de Autenticação com a Conta Google
  if (!isAccountValid(userAccount)) {
    return (
      <div 
        className="app-container login-mode"
        style={{
          "--theme-ambient": "#ff0033",
          "--theme-secondary": "#7928ca"
        }}
      >
        <div className="ambient-background">
          <div className="ambient-glow glow-1"></div>
          <div className="ambient-glow glow-2"></div>
        </div>

        {/* Barra de Título Windows 11 com controles de janela nativos */}
        <TitleBar isLogin={true} />

        {/* Tela Oficial Obrigatória de Login do Google */}
        <GoogleLoginScreen />
      </div>
    );
  }

  const isNativeMini = Boolean(isMiniPlayer && window.electronAPI?.isElectron);

  return (
    <div 
      className={`app-container ${isMiniPlayer ? "mini-mode" : ""} ${isNativeMini ? "mini-window-mode" : ""}`}
      style={{
        "--theme-ambient": currentTrack?.color || "#ff0033",
        "--theme-secondary": currentTrack?.secondaryColor || "#ff007f"
      }}
    >
      {/* #75 Skip link: primeiro focável da página, pula a Sidebar e vai direto ao conteúdo */}
      <a
        className="skip-link"
        href="#main-scroll-area"
        onClick={(e) => {
          e.preventDefault();
          const el = scrollRef.current;
          if (!el) return;
          el.focus();
          el.scrollIntoView();
        }}
      >
        Pular para o conteúdo
      </a>

      {/* Luz ambiente dinâmica global que reage à capa do álbum atual */}
      <div className="ambient-background">
        <div className="ambient-glow glow-1"></div>
        <div className="ambient-glow glow-2"></div>
      </div>

      {/* Barra de Título Windows 11 */}
      <TitleBar 
        searchQuery={searchQuery} 
        setSearchQuery={setSearchQuery} 
        activeTab={activeTab} 
        setActiveTab={setActiveTab} 
      />

      {/* Estrutura Principal Desktop */}
      <div className="app-workspace">
        <Sidebar 
          activeTab={activeTab} 
          setActiveTab={setActiveTab}
          selectedPlaylist={selectedPlaylist}
          onSelectPlaylist={handleSelectPlaylist}
          collapsed={sidebarCollapsed}
          onToggleCollapsed={() => setSidebarCollapsed((v) => !v)}
        />

        <div className="main-scroll-area custom-scrollbar" id="main-scroll-area" tabIndex={-1} ref={scrollRef}>
          <Header 
            selectedMood={selectedMood} 
            setSelectedMood={setSelectedMood} 
            showMoods={activeTab === "home"}
          />

          <main className="content-container">
            <div key={`${activeTab}:${selectedPlaylist?.id ?? ""}:${selectedArtist?.id ?? ""}`} className="tab-transition">
              <Suspense fallback={<AsyncState loading variant="list" />}>{renderActiveView()}</Suspense>
            </div>
          </main>
        </div>
      </div>

      {/* Barra de Reprodução Inferior */}
      <PlayerBar />

      {/* Modais & Recursos Especiais (só montados quando abertos: o chunk carrega na 1ª vez) */}
      <Suspense fallback={null}>
        {showLyrics && !isNativeMini && <LyricsModal />}
        {showNowPlaying && !isMiniPlayer && <NowPlaying />}
        {showEqualizer && !isNativeMini && <EqualizerModal />}
        {showVisualizer && !isNativeMini && <VisualizerOverlay />}
        {showQueue && !isNativeMini && <QueueDrawer />}
      </Suspense>
      <MiniPlayer />
      {!isNativeMini && (
        <Suspense fallback={null}>
          <AccountModal />
        </Suspense>
      )}
      {/* #71 Cheat sheet de atalhos (tecla "?") */}
      {showShortcuts && <ShortcutsModal onClose={() => setShowShortcuts(false)} />}
    </div>
  );
};

export default function App() {
  return (
    <ErrorBoundary>
      <ThemeProvider>
      <DevErrorProvider>
        <ToastProvider>
        <SecurityProvider>
        <AudioPlayerProvider>
          <PlaylistPickerProvider>
            <ArtistNavProvider>
              <TrackMenuProvider>
                <MainApp />
              </TrackMenuProvider>
            </ArtistNavProvider>
          </PlaylistPickerProvider>
          {/* Sistema de Dev Error Log (Toast, Pílula Flutuante e Painel Modal) */}
          {DEV_LOG_ENABLED && (
            <>
              <DevErrorToast />
              <DevErrorFloatingBadge />
              <DevErrorModal />
            </>
          )}
        </AudioPlayerProvider>
        <LockScreen />
        </SecurityProvider>
        </ToastProvider>
      </DevErrorProvider>
      </ThemeProvider>
    </ErrorBoundary>
  );
}
