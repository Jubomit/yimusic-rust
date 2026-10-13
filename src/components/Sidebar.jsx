import React from "react";
import { 
  Home, 
  Compass, 
  Library, 
  Heart, 
  DownloadCloud, 
  Radio, 
  Music2, 
  Activity,
  Sparkles,
  Sliders,
  PanelLeftClose,
  PanelLeftOpen
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { useUpdate } from "../context/UpdateContext";
import { ytm, isYtmAvailable } from "../services/ytm";
import { useYtm } from "../hooks/useYtm";
import { ThemeToggle } from "./ThemeToggle";

const updateLabel = (status) => {
  switch (status.state) {
    case "checking": return "Verificando...";
    case "available": return `Baixando v${status.version}`;
    case "downloading": return `Baixando ${status.percent ?? 0}%`;
    case "downloaded": return "Pronta para instalar";
    case "not-available": return "Atualizado";
    case "error": return "Erro ao verificar";
    case "disabled": return "Atualização automática inativa";
    default: return "Verificar atualizações";
  }
};

export const Sidebar = ({ activeTab, setActiveTab, onSelectPlaylist, collapsed = false, onToggleCollapsed }) => {
  const { likedTrackIds, setShowEqualizer, isPlaying } = useAudioPlayer();
  const { version, status, checkForUpdates } = useUpdate();
  const { data } = useYtm(isYtmAvailable() ? "library" : null, () => ytm.library());
  const playlists = data?.playlists || [];

  return (
    <aside className={`sidebar ${collapsed ? "collapsed" : ""}`}>
      {onToggleCollapsed && (
        <button
          type="button"
          className="sidebar-collapse-btn"
          onClick={onToggleCollapsed}
          aria-label={collapsed ? "Expandir menu lateral" : "Recolher menu lateral"}
          title={collapsed ? "Expandir menu" : "Recolher menu"}
        >
          {collapsed ? <PanelLeftOpen size={18} /> : <PanelLeftClose size={18} />}
        </button>
      )}
      {/* Navegação Primária */}
      <nav className="nav-group">
        <button
          className={`nav-item ${activeTab === "home" ? "active" : ""}`}
          onClick={() => setActiveTab("home")}
          title="Início"
        >
          <Home size={20} className="nav-icon" />
          <span>Início</span>
        </button>

        <button
          className={`nav-item ${activeTab === "explore" ? "active" : ""}`}
          onClick={() => setActiveTab("explore")}
          title="Explorar"
        >
          <Compass size={20} className="nav-icon" />
          <span>Explorar</span>
        </button>

        <button
          className={`nav-item ${activeTab === "library" ? "active" : ""}`}
          onClick={() => setActiveTab("library")}
          title="Biblioteca"
        >
          <Library size={20} className="nav-icon" />
          <span>Biblioteca</span>
        </button>

        <button
          className={`nav-item ${activeTab === "liked" ? "active" : ""}`}
          onClick={() => setActiveTab("liked")}
          title="Músicas Curtidas"
        >
          <Heart size={20} className="nav-icon text-rose-500" />
          <span>Músicas Curtidas</span>
          <span className="nav-badge">{likedTrackIds.length}</span>
        </button>

        <button
          className={`nav-item ${activeTab === "downloads" ? "active" : ""}`}
          onClick={() => setActiveTab("downloads")}
          title="Downloads Offline"
        >
          <DownloadCloud size={20} className="nav-icon" />
          <span>Downloads Offline</span>
        </button>
      </nav>

      <div className="sidebar-divider"></div>

      {/* Seção de Playlists */}
      <div className="sidebar-section-header">
        <span>SUAS PLAYLISTS</span>
      </div>

      <div className="playlists-list custom-scrollbar">
        {playlists.map((pl) => (
          <div
            key={pl.browseId}
            className={`playlist-item ${activeTab === `pl-${pl.id}` ? "active" : ""}`}
            onClick={() => {
              setActiveTab(`pl-${pl.id}`);
              if (onSelectPlaylist) onSelectPlaylist(pl);
            }}
          >
            <div className="playlist-thumb">
              <img src={pl.cover} alt={pl.title} loading="lazy" />
            </div>
            <div className="playlist-info">
              <span className="playlist-title">{pl.title}</span>
              <span className="playlist-count">{pl.subtitle}</span>
            </div>
          </div>
        ))}
      </div>

      {/* Rodapé da Sidebar: Recursos Desktop */}
      <div className="sidebar-footer">
        <ThemeToggle className="theme-toggle-sidebar" />

        <div 
          className="audio-engine-card"
          onClick={() => setShowEqualizer(true)}
          title="Clique para abrir o Equalizador"
        >
          <div className="engine-status">
            <span className="status-indicator live"></span>
            <span className="engine-name">Hi-Res Audio Engine</span>
          </div>
          <div className="engine-desc">
            <span>24-bit / 48kHz • DSP Ativo</span>
            <Sliders size={14} className="engine-icon" />
          </div>
        </div>

        {/* Assinatura do Desenvolvedor */}
        <div className="sidebar-author-badge">
          <span>YiMusic Pro</span>
          <span className="bullet-sep">•</span>
          <span>por Junior</span>
        </div>

        {/* Versão e status de atualização */}
        {version && (
          <button
            className="sidebar-version-btn"
            onClick={checkForUpdates}
            disabled={status.state === "disabled" || status.state === "checking" || status.state === "downloading"}
            title="Verificar atualizações"
          >
            v{version} · {updateLabel(status)}
          </button>
        )}
      </div>
    </aside>
  );
};
