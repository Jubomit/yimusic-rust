import React, { useState, useEffect, useRef, lazy, Suspense } from "react";
import { AudioPlayerProvider, useAudioPlayer } from "./context/AudioPlayerContext";
import { isAccountValid } from "./utils/account";
import { TitleBar } from "./components/TitleBar";
import { Sidebar } from "./components/Sidebar";
import { Header } from "./components/Header";
import { PlayerBar } from "./components/PlayerBar";
import "./components/NowPlaying.css"; // também traz estilos globais (.tab-transition...)
import { MiniPlayer } from "./components/MiniPlayer";
import { AccountModal } from "./components/AccountModal";
import { GoogleLoginScreen } from "./components/GoogleLoginScreen";
import { DevErrorProvider, DEV_LOG_ENABLED } from "./context/DevErrorContext";
import { PlaylistPickerProvider } from "./context/PlaylistPickerContext";
import { ToastProvider } from "./context/ToastContext";
import { SecurityProvider, useSecurity } from "./context/SecurityContext";
import { LockScreen } from "./components/LockScreen";
import { ThemeProvider } from "./context/ThemeContext";
import { 
  DevErrorToast, 
  DevErrorFloatingBadge, 
  DevErrorModal, 
  ErrorBoundary 
} from "./components/DevErrorLog";

// Vistas Principais: Início no pacote inicial; o resto (e os overlays) em chunks carregados na 1ª abertura
import { HomeView } from "./components/MainViews/HomeView";
import { AsyncState } from "./components/MainViews/shared";
const named = (load, name) => lazy(() => load().then((m) => ({ default: m[name] })));
const ExploreView = named(() => import("./components/MainViews/ExploreView"), "ExploreView");
const LibraryView = named(() => import("./components/MainViews/LibraryView"), "LibraryView");
const LikedView = named(() => import("./components/MainViews/LikedView"), "LikedView");
const SearchView = named(() => import("./components/MainViews/SearchView"), "SearchView");
const DownloadsView = named(() => import("./components/MainViews/DownloadsView"), "DownloadsView");
const SettingsView = named(() => import("./components/MainViews/SettingsView"), "SettingsView");
const PlaylistDetailView = named(() => import("./components/MainViews/PlaylistDetailView"), "PlaylistDetailView");
const LyricsModal = named(() => import("./components/LyricsModal"), "LyricsModal");
const EqualizerModal = named(() => import("./components/EqualizerModal"), "EqualizerModal");
const NowPlaying = named(() => import("./components/NowPlaying"), "NowPlaying");
const VisualizerOverlay = named(() => import("./components/VisualizerOverlay"), "VisualizerOverlay");
const QueueDrawer = named(() => import("./components/QueueDrawer"), "QueueDrawer");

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
    nextTrack, 
    prevTrack, 
    toggleMute, 
    showLyrics, 
    setShowLyrics,
    isMiniPlayer,
    showEqualizer,
    showVisualizer,
    showQueue,
    showNowPlaying,
    userAccount
  } = useAudioPlayer();
  const { locked, ready } = useSecurity();

  const [activeTab, setActiveTab] = useState("home");
  const [selectedMood, setSelectedMood] = useState("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedPlaylist, setSelectedPlaylist] = useState(null);
  const scrollRef = useRef(null);

  // Nova aba/playlist começa no topo
  useEffect(() => {
    scrollRef.current?.scrollTo(0, 0);
  }, [activeTab, selectedPlaylist?.id]);

  // Saiu da conta (logout, sessão revogada, pânico): a próxima conta não herda aba, playlist aberta nem busca
  const accountOkNav = isAccountValid(userAccount);
  useEffect(() => {
    if (accountOkNav) return;
    setActiveTab("home");
    setSelectedMood("all");
    setSearchQuery("");
    setSelectedPlaylist(null);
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
      // Ignorar só onde se digita: o slider de volume (input range) não pode engolir Espaço/M
      if (isTextField(e.target)) return;
      // Espaço marca/desmarca o checkbox ou radio focado (Configurações, Segurança)
      if (e.code === "Space" && e.target?.tagName === "INPUT" && (e.target.type === "checkbox" || e.target.type === "radio")) return;
      // "Adicionar à playlist": Espaço/Enter escolhem a playlist focada, não mexem na reprodução.
      // Nos outros modais (letras, fila, EQ...) o atalho vale e o preventDefault impede o Espaço de
      // acionar o botão focado (era sempre o "Fechar").
      if (e.target.closest?.("[data-no-media-keys]")) return;

      if (e.code === "Space") {
        e.preventDefault();
        togglePlay();
      } else if (e.key === "ArrowRight" && e.ctrlKey) {
        e.preventDefault();
        nextTrack();
      } else if (e.key === "ArrowLeft" && e.ctrlKey) {
        e.preventDefault();
        prevTrack();
      } else if (e.ctrlKey || e.altKey || e.metaKey) {
        // M/L com modificador pertencem a outros atalhos (ex.: Ctrl+Shift+L abre o Dev Error Log)
        return;
      } else if (e.key.toLowerCase() === "m") {
        toggleMute();
      } else if (e.key.toLowerCase() === "l") {
        // "Tocando agora" cobre as letras (z-index): abrir por baixo prenderia o foco num modal invisível
        if (!showNowPlaying) setShowLyrics(!showLyrics);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [togglePlay, nextTrack, prevTrack, toggleMute, showLyrics, showNowPlaying, setShowLyrics, userAccount, locked]);

  const handleSelectPlaylist = (playlist) => {
    setSelectedPlaylist(playlist);
    setActiveTab("playlist-detail");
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
    if (activeTab === "settings") {
      return <SettingsView />;
    }
    if (activeTab === "downloads") {
      return <DownloadsView />;
    }
    if (activeTab === "playlist-detail" && selectedPlaylist) {
      return <PlaylistDetailView playlist={selectedPlaylist} />;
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

  return (
    <div 
      className={`app-container ${isMiniPlayer ? "mini-mode" : ""}`}
      style={{
        "--theme-ambient": currentTrack?.color || "#ff0033",
        "--theme-secondary": currentTrack?.secondaryColor || "#ff007f"
      }}
    >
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

        <div className="main-scroll-area custom-scrollbar" ref={scrollRef}>
          <Header 
            selectedMood={selectedMood} 
            setSelectedMood={setSelectedMood} 
          />

          <main className="content-container">
            <div key={`${activeTab}:${selectedPlaylist?.id ?? ""}`} className="tab-transition">
              <Suspense fallback={<AsyncState loading variant="list" />}>{renderActiveView()}</Suspense>
            </div>
          </main>
        </div>
      </div>

      {/* Barra de Reprodução Inferior */}
      <PlayerBar />

      {/* Modais & Recursos Especiais (só montados quando abertos: o chunk carrega na 1ª vez) */}
      <Suspense fallback={null}>
        {showLyrics && <LyricsModal />}
        {showNowPlaying && !isMiniPlayer && <NowPlaying />}
        {showEqualizer && <EqualizerModal />}
        {showVisualizer && <VisualizerOverlay />}
        {showQueue && <QueueDrawer />}
      </Suspense>
      <MiniPlayer />
      <AccountModal />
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
            <MainApp />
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
