import React from "react";
import {
  Home,
  Compass,
  Library,
  Heart,
  History,
  DownloadCloud,
  PanelLeftClose,
  PanelLeftOpen,
  Settings
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { ytm, isYtmAvailable } from "../services/ytm";
import { useYtm } from "../hooks/useYtm";
import { pressable } from "../utils/a11y";
import { isSystemPlaylist } from "../utils/playlists";
import { preloadView } from "../routes";
import { CoverImage } from "./MainViews/shared";

export const Sidebar = ({
  activeTab,
  setActiveTab,
  selectedPlaylist,
  onSelectPlaylist,
  collapsed = false,
  onToggleCollapsed
}) => {
  // [FEATURE:DOWNLOADS] INÍCIO — Contadores de faixas baixadas e fila ativa na barra lateral
  const { likedTrackIds, likesLoading, isPlaylistPrivate, downloadedTracks, downloadQueue, downloadsLoading } = useAudioPlayer();
  const activeDownloads = (downloadQueue || []).filter((q) => q.status !== "error").length;
  // [FEATURE:DOWNLOADS] FIM
  const { data } = useYtm(isYtmAvailable() ? "library" : null, () => ytm.library());
  // Só playlists de verdade: Curtidas (LM) e Episódios (SE) já têm entrada própria e álbuns ficam na Biblioteca
  const playlists = (data?.playlists || []).filter(
    (pl) => pl.kind === "playlist" && !isSystemPlaylist(pl) && !isPlaylistPrivate(pl.id)
  );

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
          onPointerEnter={() => preloadView("explore")}
          onFocus={() => preloadView("explore")}
          title="Explorar"
        >
          <Compass size={20} className="nav-icon" />
          <span>Explorar</span>
        </button>

        <button
          className={`nav-item ${activeTab === "library" ? "active" : ""}`}
          onClick={() => setActiveTab("library")}
          onPointerEnter={() => preloadView("library")}
          onFocus={() => preloadView("library")}
          title="Biblioteca"
        >
          <Library size={20} className="nav-icon" />
          <span>Biblioteca</span>
        </button>

        <button
          className={`nav-item ${activeTab === "liked" ? "active" : ""}`}
          onClick={() => setActiveTab("liked")}
          onPointerEnter={() => preloadView("liked")}
          onFocus={() => preloadView("liked")}
          title="Músicas Curtidas"
        >
          <Heart size={20} className="nav-icon" />
          <span>Músicas Curtidas</span>
          <span className="nav-badge">{likesLoading ? "–" : likedTrackIds.length}</span>
        </button>

        <button
          className={`nav-item ${activeTab === "history" ? "active" : ""}`}
          onClick={() => setActiveTab("history")}
          onPointerEnter={() => preloadView("history")}
          onFocus={() => preloadView("history")}
          title="Histórico"
        >
          <History size={20} className="nav-icon" />
          <span>Histórico</span>
        </button>

        <button
          className={`nav-item ${activeTab === "downloads" ? "active" : ""}`}
          onClick={() => setActiveTab("downloads")}
          onPointerEnter={() => preloadView("downloads")}
          onFocus={() => preloadView("downloads")}
          title="Downloads Offline"
        >
          <DownloadCloud size={20} className="nav-icon" />
          <span>Downloads</span>
          {/* [FEATURE:DOWNLOADS] INÍCIO — Badge dinâmico de downloads offline */}
          {activeDownloads > 0 ? (
            <span className="nav-badge nav-badge-downloading" title="Downloads em andamento">
              ↓ {activeDownloads}
            </span>
          ) : downloadsLoading ? (
            <span className="nav-badge">–</span>
          ) : downloadedTracks?.length > 0 ? (
            <span className="nav-badge">{downloadedTracks.length}</span>
          ) : null}
          {/* [FEATURE:DOWNLOADS] FIM */}
        </button>

        <button
          className={`nav-item ${activeTab === "settings" ? "active" : ""}`}
          onClick={() => setActiveTab("settings")}
          onPointerEnter={() => preloadView("settings")}
          onFocus={() => preloadView("settings")}
          title="Configurações"
        >
          <Settings size={20} className="nav-icon" />
          <span>Configurações</span>
        </button>
      </nav>

      <div className="sidebar-divider"></div>

      {/* Seção de Playlists */}
      <div className="sidebar-section-header">
        <span>SUAS PLAYLISTS</span>
      </div>

      <div className="playlists-list custom-scrollbar">
        {data && playlists.length === 0 && (
          <p className="sidebar-empty-hint">Nenhuma playlist ainda</p>
        )}
        {playlists.map((pl) => (
          <div
            key={pl.id}
            className={`playlist-item ${activeTab === "playlist-detail" && selectedPlaylist?.id === pl.id ? "active" : ""}`}
            onPointerEnter={() => preloadView("playlist")}
            onFocus={() => preloadView("playlist")}
            {...pressable(() => onSelectPlaylist?.(pl))}
          >
            <div className="playlist-thumb">
              <CoverImage src={pl.cover} alt={pl.title} className="playlist-thumb-img" />
            </div>
            <div className="playlist-info">
              <span className="playlist-title">{pl.title}</span>
              <span className="playlist-count">{pl.subtitle}</span>
            </div>
          </div>
        ))}
      </div>
    </aside>
  );
};
