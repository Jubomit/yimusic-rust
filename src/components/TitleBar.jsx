import React, { useEffect, useState } from "react";
import { 
  Play, 
  Minus, 
  Square, 
  X, 
  Search, 
  PictureInPicture2,
  SlidersHorizontal,
  Bug,
  AlertTriangle,
  Download
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { useDevError, DEV_LOG_ENABLED } from "../context/DevErrorContext";
import { useUpdate } from "../context/UpdateContext";
import { pressable } from "../utils/a11y";

export const TitleBar = ({ searchQuery = "", setSearchQuery = () => {}, activeTab = "home", setActiveTab = () => {}, isLogin = false }) => {
  const {
    isMiniPlayer,
    setIsMiniPlayer,
    setShowEqualizer
  } = useAudioPlayer();

  const { errors, openDevModal } = useDevError();
  const { status, installUpdate } = useUpdate();

  // Segue a janela real (duplo clique na barra, Win+↑, Aero Snap), não só o clique no botão
  const [isMaximized, setIsMaximized] = useState(false);
  useEffect(() => {
    const api = window.electronAPI;
    if (!api?.onMaximizedChange) return undefined;
    api.isMaximized?.().then((m) => setIsMaximized(m === true)).catch(() => {});
    return api.onMaximizedChange(setIsMaximized);
  }, []);

  return (
    <header className={`titlebar select-none ${isLogin ? "titlebar-login-mode" : ""}`}>
      {/* Lado Esquerdo: Logo & Marca */}
      <div className="titlebar-left">
        <div className="titlebar-logo" aria-label="Início" {...pressable(() => !isLogin && setActiveTab("home"))}>
          <div className="logo-badge">
            <Play size={14} fill="currentColor" strokeWidth={0} />
          </div>
          <span className="logo-text">YiMusic</span>
          <span className="desktop-tag">PRO</span>
        </div>

      </div>

      {/* Centro: Barra de Pesquisa Rápida Desktop */}
      <div className="titlebar-center">
        {!isLogin && (
          <div className="desktop-search-box">
            <Search size={16} className="search-icon" />
            <input
              type="text"
              placeholder="Pesquisar músicas, artistas, álbuns e podcasts no YiMusic..."
              value={searchQuery}
              onChange={(e) => {
                setSearchQuery(e.target.value);
                if (activeTab !== "search" && e.target.value.trim().length > 0) {
                  setActiveTab("search");
                }
              }}
            />
            {searchQuery && (
              <button className="search-clear-btn" onClick={() => setSearchQuery("")}>
                <X size={14} />
              </button>
            )}
          </div>
        )}
      </div>

      {/* Lado Direito: Ações Rápidas & Controles da Janela Windows */}
      <div className="titlebar-right">
        {!isLogin && (
          <>
            {/* Botão Mini-Player / PiP */}
            <button 
              className={`titlebar-tool-btn ${isMiniPlayer ? "active" : ""}`}
              title="Alternar Modo Mini-Player Flutuante"
              onClick={() => setIsMiniPlayer(!isMiniPlayer)}
            >
              <PictureInPicture2 size={16} />
            </button>

            {/* Botão Equalizador Rápido */}
            <button 
              className="titlebar-tool-btn"
              title="Abrir Equalizador de Áudio"
              onClick={() => setShowEqualizer(true)}
            >
              <SlidersHorizontal size={16} />
            </button>
          </>
        )}

        {/* Atualização pronta: reinicia e instala */}
        {!isLogin && status.state === "downloaded" && (
          <button
            className="titlebar-update-btn"
            onClick={installUpdate}
            title="Reiniciar o YiMusic para instalar a atualização"
          >
            <Download size={13} />
            <span>Atualizar para v{status.version} — Reiniciar</span>
          </button>
        )}

        {/* Botão Dev Error Log (só dev) */}
        {DEV_LOG_ENABLED && (
          <button
            className={`titlebar-dev-badge ${errors.length > 0 ? "has-errors" : ""}`}
            onClick={openDevModal}
            title={`Painel Dev Error Log (${errors.length} erros) - Atalho: Ctrl+Shift+L`}
          >
            {errors.length > 0 ? <AlertTriangle size={13} /> : <Bug size={13} />}
            <span>{errors.length > 0 ? `Dev (${errors.length})` : "Dev Log"}</span>
          </button>
        )}

        {/* Divisor */}
        <div className="window-controls-divider"></div>

        {/* Controles de Janela do Windows 11 */}
        <div className="window-controls">
          <button 
            className="win-btn win-minimize" 
            title="Minimizar"
            onClick={() => window.electronAPI?.minimize?.()}
          >
            <Minus size={14} />
          </button>
          <button 
            className="win-btn win-maximize" 
            title={isMaximized ? "Restaurar" : "Maximizar"}
            onClick={() => window.electronAPI?.maximize?.()}
          >
            <Square size={12} />
          </button>
          <button 
            className="win-btn win-close" 
            title="Fechar"
            onClick={() => window.electronAPI?.close?.()}
          >
            <X size={15} />
          </button>
        </div>
      </div>
    </header>
  );
};
