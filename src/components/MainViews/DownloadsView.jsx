import React from "react";
import { DownloadCloud } from "lucide-react";

export const DownloadsView = () => (
  <div className="downloads-view animate-fade-in">
    <div className="section-header">
      <div>
        <span className="section-subtitle">ARMAZENAMENTO OFFLINE DESKTOP</span>
        <h1 className="section-title">Downloads Offline</h1>
      </div>
    </div>

    <div className="empty-state-box">
      <DownloadCloud size={48} className="empty-icon" />
      <h3>Downloads offline ainda não estão disponíveis</h3>
      <p>Esta função será adicionada em uma versão futura.</p>
    </div>
  </div>
);
