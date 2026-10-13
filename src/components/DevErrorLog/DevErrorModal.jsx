import React, { useState, useMemo } from "react";
import { useDevError } from "../../context/DevErrorContext";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { 
  Bug, 
  X, 
  Trash2, 
  Copy, 
  Check, 
  Search, 
  Volume2, 
  VolumeX, 
  ExternalLink, 
  Terminal, 
  AlertTriangle, 
  ChevronDown, 
  ChevronUp, 
  Zap, 
  CheckCircle2,
  FileText,
  User
} from "lucide-react";

export const DevErrorModal = () => {
  const { 
    isModalOpen, 
    closeDevModal, 
    errors, 
    clearErrors, 
    soundEnabled, 
    toggleSound,
    triggerTestFront,
    triggerTestBack,
    openLogFile
  } = useDevError();

  const [activeTab, setActiveTab] = useState("all"); // 'all' | 'frontend' | 'backend'
  const [searchQuery, setSearchQuery] = useState("");
  const [expandedStacks, setExpandedStacks] = useState({});
  const [copiedId, setCopiedId] = useState(null);
  const [copiedAll, setCopiedAll] = useState(false);
  const [testStatus, setTestStatus] = useState(null);

  // Contagens por categoria
  const frontendCount = useMemo(() => errors.filter((e) => e.source === "FRONTEND").length, [errors]);
  const backendCount = useMemo(() => errors.filter((e) => e.source === "BACKEND").length, [errors]);

  // Lista filtrada por aba e texto de busca
  const filteredErrors = useMemo(() => {
    return errors.filter((err) => {
      if (activeTab === "frontend" && err.source !== "FRONTEND") return false;
      if (activeTab === "backend" && err.source !== "BACKEND") return false;

      if (searchQuery.trim()) {
        const query = searchQuery.toLowerCase();
        const msgMatch = err.message?.toLowerCase().includes(query);
        const typeMatch = err.type?.toLowerCase().includes(query);
        const stackMatch = err.stack?.toLowerCase().includes(query);
        return msgMatch || typeMatch || stackMatch;
      }
      return true;
    });
  }, [errors, activeTab, searchQuery]);

  const { userAccount, devAvatarOverride, setDevAvatarOverride } = useAudioPlayer();

  if (!isModalOpen) return null;

  const toggleStack = (id) => {
    setExpandedStacks((prev) => ({
      ...prev,
      [id]: !prev[id]
    }));
  };

  const handleCopySingle = (error) => {
    const formatted = `[DEV ERROR] [${error.source}] [${error.type}] - ${error.timestamp}\n` +
      `Mensagem: ${error.message}\n` +
      (error.stack ? `Stack:\n${error.stack}\n` : "") +
      (error.extra ? `Extra: ${JSON.stringify(error.extra, null, 2)}\n` : "");

    navigator.clipboard.writeText(formatted);
    setCopiedId(error.id);
    setTimeout(() => setCopiedId(null), 2000);
  };

  const handleCopyAll = () => {
    if (errors.length === 0) return;
    const report = `# DEV ERROR LOG REPORT\nGerado em: ${new Date().toLocaleString("pt-BR")}\nTotal de erros: ${errors.length}\n\n` +
      errors.map((e, idx) => 
        `### ${idx + 1}. [${e.source}] ${e.type} (${new Date(e.timestamp).toLocaleTimeString()})\n` +
        `**Mensagem:** ${e.message}\n` +
        (e.stack ? `\`\`\`text\n${e.stack}\n\`\`\`\n` : "")
      ).join("\n---\n\n");

    navigator.clipboard.writeText(report);
    setCopiedAll(true);
    setTimeout(() => setCopiedAll(false), 2000);
  };

  const handleTestFront = () => {
    setTestStatus("Disparando teste front...");
    triggerTestFront("Erro de teste disparado no Front-end (React/Browser)");
    setTimeout(() => setTestStatus(null), 2500);
  };

  const handleTestBack = async () => {
    setTestStatus("Disparando teste back...");
    await triggerTestBack("Erro de teste disparado no Back-end (Electron/Node)");
    setTimeout(() => setTestStatus(null), 2500);
  };

  // real -> sem foto -> imagem quebrada -> real
  const cycleAvatar = () => {
    setDevAvatarOverride(devAvatarOverride === null ? "" : devAvatarOverride === "" ? "https://invalid.invalid/avatar.png" : null);
  };
  const avatarLabel = devAvatarOverride === null ? "real" : devAvatarOverride === "" ? "sem foto" : "imagem quebrada";

  const isElectron = typeof window !== "undefined" && !!window.electronAPI?.isElectron;

  return (
    <div className="dev-modal-overlay" onClick={closeDevModal}>
      <div className="dev-modal-window" onClick={(e) => e.stopPropagation()}>
        {/* Top Header */}
        <div className="dev-modal-header">
          <div className="dev-modal-title-group">
            <div className="dev-modal-icon">
              <Bug size={20} />
            </div>
            <div className="dev-modal-title-wrap">
              <h2>
                Dev Error Log
                <span className="dev-modal-shortcut-tag">Ctrl + Shift + L</span>
              </h2>
              <p>Monitoramento e captura de erros do Front-end & Back-end em tempo real</p>
            </div>
          </div>

          <div className="dev-modal-header-actions">
            {/* Som On/Off */}
            <button
              className={`dev-icon-btn ${soundEnabled ? "active" : ""}`}
              onClick={toggleSound}
              title={soundEnabled ? "Alerta sonoro de erro ATIVADO (clique para silenciar)" : "Alerta sonoro DESATIVADO (clique para ativar)"}
            >
              {soundEnabled ? <Volume2 size={16} /> : <VolumeX size={16} />}
            </button>

            {/* Fechar */}
            <button className="dev-modal-close-btn" onClick={closeDevModal} title="Fechar (Esc)">
              <X size={16} />
            </button>
          </div>
        </div>

        {/* Toolbar de Filtros e Ações */}
        <div className="dev-modal-toolbar">
          <div className="dev-filter-tabs">
            <button
              className={`dev-filter-tab ${activeTab === "all" ? "active" : ""}`}
              onClick={() => setActiveTab("all")}
            >
              <span>Todos</span>
              <span className="dev-tab-count">{errors.length}</span>
            </button>
            <button
              className={`dev-filter-tab frontend ${activeTab === "frontend" ? "active" : ""}`}
              onClick={() => setActiveTab("frontend")}
            >
              <span>Front-end</span>
              <span className="dev-tab-count">{frontendCount}</span>
            </button>
            <button
              className={`dev-filter-tab backend ${activeTab === "backend" ? "active" : ""}`}
              onClick={() => setActiveTab("backend")}
            >
              <span>Back-end</span>
              <span className="dev-tab-count">{backendCount}</span>
            </button>
          </div>

          <div className="dev-action-buttons">
            <button className="dev-btn-action test-front" onClick={handleTestFront} title="Simular erro no front">
              <Zap size={13} />
              <span>Testar Front</span>
            </button>

            <button className="dev-btn-action test-back" onClick={handleTestBack} title="Simular erro no back">
              <Terminal size={13} />
              <span>Testar Back</span>
            </button>

            <button className="dev-btn-action" onClick={cycleAvatar} disabled={!userAccount} title="Alterna o avatar: real, sem foto, imagem quebrada">
              <User size={13} />
              <span>Avatar: {avatarLabel}</span>
            </button>

            <button className="dev-btn-action" onClick={handleCopyAll} disabled={errors.length === 0} title="Copiar todos os erros">
              {copiedAll ? <Check size={13} className="text-emerald-400" /> : <Copy size={13} />}
              <span>{copiedAll ? "Copiado!" : "Copiar Tudo"}</span>
            </button>

            {isElectron && (
              <button className="dev-btn-action" onClick={openLogFile} title="Abrir arquivo de log no explorador">
                <FileText size={13} />
                <span>Abrir .log</span>
              </button>
            )}

            <button className="dev-btn-action clear-btn" onClick={clearErrors} disabled={errors.length === 0} title="Limpar todos os registros">
              <Trash2 size={13} />
              <span>Limpar</span>
            </button>
          </div>
        </div>

        {/* Search Bar */}
        <div className="dev-modal-search">
          <Search size={14} className="text-slate-500" />
          <input
            type="text"
            placeholder="Pesquisar por mensagem, tipo de erro ou stack trace..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
          />
          {searchQuery && (
            <button
              onClick={() => setSearchQuery("")}
              style={{ background: "none", border: "none", color: "#94a3b8", cursor: "pointer" }}
            >
              <X size={13} />
            </button>
          )}
        </div>

        {/* Mensagem de status temporária para testes */}
        {testStatus && (
          <div style={{ padding: "6px 20px", background: "rgba(56, 189, 248, 0.1)", color: "#38bdf8", fontSize: "11px" }}>
            {testStatus}
          </div>
        )}

        {/* Error List Body */}
        <div className="dev-modal-body custom-scrollbar">
          {filteredErrors.length === 0 ? (
            <div className="dev-empty-state">
              <div className="dev-empty-icon">
                <CheckCircle2 size={30} />
              </div>
              <h3>Nenhum erro registrado</h3>
              <p>
                {searchQuery 
                  ? "Nenhum erro corresponde à sua pesquisa atual." 
                  : "Tudo limpo! Tanto o front-end quanto o back-end estão rodando sem erros não tratados."}
              </p>
              <div style={{ display: "flex", gap: "10px" }}>
                <button className="dev-btn-action test-front" onClick={handleTestFront}>
                  <Zap size={12} /> Testar Front-end
                </button>
                <button className="dev-btn-action test-back" onClick={handleTestBack}>
                  <Terminal size={12} /> Testar Back-end
                </button>
              </div>
            </div>
          ) : (
            filteredErrors.map((err) => {
              const isBackend = err.source === "BACKEND";
              const isExpanded = !!expandedStacks[err.id];
              const timeStr = new Date(err.timestamp).toLocaleTimeString("pt-BR", {
                hour: "2-digit",
                minute: "2-digit",
                second: "2-digit",
                fractionalSecondDigits: 3
              });

              return (
                <div key={err.id} className={`dev-error-card ${isBackend ? "backend" : "frontend"}`}>
                  <div className="dev-card-top">
                    <div className="dev-card-tags">
                      <span className={`dev-source-tag ${isBackend ? "backend" : "frontend"}`}>
                        {isBackend ? <Terminal size={10} /> : <AlertTriangle size={10} />}
                        {err.source}
                      </span>
                      <span style={{ fontSize: "11px", color: "#94a3b8", fontFamily: "monospace" }}>
                        {err.type}
                      </span>
                    </div>

                    <div className="dev-card-meta">
                      <span className="dev-card-time">{timeStr}</span>
                      <button
                        className="dev-toast-close"
                        onClick={() => handleCopySingle(err)}
                        title="Copiar detalhes deste erro"
                      >
                        {copiedId === err.id ? <Check size={12} className="text-emerald-400" /> : <Copy size={12} />}
                      </button>
                    </div>
                  </div>

                  <div className="dev-card-message">
                    {err.message}
                  </div>

                  {err.extra?.file && (
                    <div style={{ fontSize: "11px", color: "#64748b", fontFamily: "monospace" }}>
                      Arquivo: {err.extra.file}:{err.extra.line || 0}:{err.extra.column || 0}
                    </div>
                  )}

                  {err.stack && (
                    <>
                      <button
                        className="dev-card-stack-toggle"
                        onClick={() => toggleStack(err.id)}
                      >
                        {isExpanded ? <ChevronUp size={12} /> : <ChevronDown size={12} />}
                        <span>{isExpanded ? "Ocultar Stack Trace" : "Ver Stack Trace"}</span>
                      </button>

                      {isExpanded && (
                        <div className="dev-stack-box">
                          <button
                            className="dev-stack-copy-btn"
                            onClick={() => handleCopySingle(err)}
                          >
                            {copiedId === err.id ? <Check size={10} /> : <Copy size={10} />}
                            {copiedId === err.id ? "Copiado" : "Copiar"}
                          </button>
                          <pre>{err.stack}</pre>
                        </div>
                      )}
                    </>
                  )}
                </div>
              );
            })
          )}
        </div>

        {/* Modal Footer */}
        <div className="dev-modal-footer">
          <div className="dev-footer-status">
            <span className={`dev-status-indicator ${isElectron ? "electron" : ""}`}></span>
            <span>
              {isElectron 
                ? "Desktop Pro: Sincronização IPC Front & Back Ativa (logs salvos em /logs/dev-errors.log)" 
                : "Modo Web: Captura de Front-end ativa (simulação de back-end habilitada)"}
            </span>
          </div>

          <div>
            Total: <strong>{errors.length}</strong> {errors.length === 1 ? "erro" : "erros"}
          </div>
        </div>
      </div>
    </div>
  );
};
