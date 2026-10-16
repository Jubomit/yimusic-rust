import React, { useState, useEffect, useRef } from "react";
import { AudioPlayerProvider, useAudioPlayer } from "./context/AudioPlayerContext";
import { isAccountValid } from "./utils/account";
import { TitleBar } from "./components/TitleBar";
import { Sidebar } from "./components/Sidebar";
import { Header } from "./components/Header";
import { PlayerBar } from "./components/PlayerBar";
import { LyricsModal } from "./components/LyricsModal";
import { EqualizerModal } from "./components/EqualizerModal";
import { NowPlaying } from "./components/NowPlaying";
import "./components/NowPlaying.css";
import { VisualizerOverlay } from "./components/VisualizerOverlay";
import { QueueDrawer } from "./components/QueueDrawer";
import { MiniPlayer } from "./components/MiniPlayer";
import { AccountModal } from "./components/AccountModal";
import { GoogleLoginScreen } from "./components/GoogleLoginScreen";
import { DevErrorProvider, DEV_LOG_ENABLED } from "./context/DevErrorContext";
import { UpdateProvider } from "./context/UpdateContext";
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

// Vistas Principais
import { HomeView } from "./components/MainViews/HomeView";
import { ExploreView } from "./components/MainViews/ExploreView";
import { LibraryView } from "./components/MainViews/LibraryView";
import { LikedView } from "./components/MainViews/LikedView";
import { SearchView } from "./components/MainViews/SearchView";
import { DownloadsView } from "./components/MainViews/DownloadsView";
import { SettingsView } from "./components/MainViews/SettingsView";
import { PlaylistDetailView } from "./components/MainViews/PlaylistDetailView";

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
    userAccount
  } = useAudioPlayer();
  const { locked } = useSecurity();

  const [activeTab, setActiveTab] = useState("home");
  const [selectedMood, setSelectedMood] = useState("all");
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedPlaylist, setSelectedPlaylist] = useState(null);
  const scrollRef = useRef(null);

  // Nova aba/playlist começa no topo
  useEffect(() => {
    scrollRef.current?.scrollTo(0, 0);
  }, [activeTab, selectedPlaylist?.id]);

  // Sidebar: recolhe sozinha em janelas estreitas (<900px); o botão alterna manualmente
  const [sidebarCollapsed, setSidebarCollapsed] = useState(() => window.matchMedia("(max-width: 900px)").matches);
  useEffect(() => {
    const mq = window.matchMedia("(max-width: 900px)");
    const onChange = (e) => setSidebarCollapsed(e.matches);
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Atalhos de teclado globais desktop (Bloqueados se não autenticado)
  useEffect(() => {
    const handleKeyDown = (e) => {
      // Bloqueio Total: se não estiver autenticado, nenhum comando de mídia é executado
      if (!isAccountValid(userAccount) || locked) return;

      // Ignorar só onde se digita: o slider de volume (input range) não pode engolir Espaço/M
      if (isTextField(e.target)) return;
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
      } else if (e.key.toLowerCase() === "m") {
        toggleMute();
      } else if (e.key.toLowerCase() === "l") {
        setShowLyrics(!showLyrics);
      }
    };

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [togglePlay, nextTrack, prevTrack, toggleMute, showLyrics, setShowLyrics, userAccount, locked]);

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
              {renderActiveView()}
            </div>
          </main>
        </div>
      </div>

      {/* Barra de Reprodução Inferior */}
      <PlayerBar />

      {/* Modais & Recursos Especiais */}
      <LyricsModal />
      <NowPlaying />
      <EqualizerModal />
      <VisualizerOverlay />
      <QueueDrawer />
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
          <UpdateProvider>
            <PlaylistPickerProvider>
              <MainApp />
            </PlaylistPickerProvider>
          </UpdateProvider>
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
