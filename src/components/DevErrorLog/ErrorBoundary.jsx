import React, { Component } from "react";
import { devLogger } from "../../services/devLogger";
import { AlertTriangle, RefreshCw, Copy, Check } from "lucide-react";
import { copyText, formatDevError } from "./copyError";
import { DEV_LOG_ENABLED } from "../../context/DevErrorContext";

export class ErrorBoundary extends Component {
  constructor(props) {
    super(props);
    this.state = { hasError: false, error: null, errorInfo: null };
  }

  static getDerivedStateFromError(error) {
    return { hasError: true, error };
  }

  componentDidCatch(error, errorInfo) {
    this.setState({ errorInfo });

    devLogger.captureError({
      source: "FRONTEND",
      type: "ReactErrorBoundary",
      message: error?.message || "Erro fatal de renderização no componente React",
      stack: (error?.stack || "") + (errorInfo?.componentStack ? "\n\nComponent Stack:\n" + errorInfo.componentStack : ""),
      extra: {
        componentStack: errorInfo?.componentStack
      }
    });
  }

  handleReload = () => {
    this.setState({ hasError: false, error: null, errorInfo: null });
    window.location.reload();
  };

  // Erro que volta a cada render (estado local corrompido, chunk que falhou): recarregar sozinho não resolve.
  // Apaga os dados locais do app (menos tema e preferências do Windows) e recarrega; a conta continua no cofre.
  handleClearAndReload = () => {
    try {
      for (const k of Object.keys(localStorage)) {
        if (k.startsWith("ytm_") && k !== "ytm_theme" && k !== "ytm_desktop_prefs") localStorage.removeItem(k);
      }
    } catch {
      /* sem armazenamento: só recarrega */
    }
    window.location.reload();
  };

  handleReset = () => {
    this.setState({ hasError: false, error: null, errorInfo: null });
  };

  handleCopy = async () => {
    const { error, errorInfo } = this.state;
    const text = formatDevError({
      source: "FRONTEND",
      type: "ReactErrorBoundary",
      timestamp: new Date().toISOString(),
      message: error?.toString() || "Erro fatal de renderização no componente React",
      stack: (error?.stack || "") + (errorInfo?.componentStack ? "\n\nComponent Stack:" + errorInfo.componentStack : "")
    });
    if (!(await copyText(text))) return;
    this.setState({ copied: true });
    setTimeout(() => this.setState({ copied: false }), 2000);
  };

  render() {
    if (this.state.hasError) {
      return (
        <div className="dev-error-boundary-screen">
          <div className="dev-error-boundary-card">
            <div className="dev-boundary-icon">
              <AlertTriangle size={28} />
            </div>

            <h1 className="dev-boundary-title">
              Falha de Renderização (React Error Boundary)
            </h1>

            {DEV_LOG_ENABLED ? (
              <p className="dev-boundary-subtitle">
                Um erro ocorreu durante a execução de um componente React. O erro foi automaticamente registrado no <strong>Dev Error Log</strong>.
              </p>
            ) : (
              <p className="dev-boundary-subtitle">Algo deu errado ao mostrar esta tela. Recarregar o aplicativo costuma resolver.</p>
            )}

            {/* Pilha de chamadas só em dev: no app instalado vazaria caminhos e nomes internos */}
            {DEV_LOG_ENABLED && (
              <div className="dev-boundary-stack">
                <strong>{this.state.error?.toString()}</strong>
                {this.state.error?.stack && `\n\n${this.state.error.stack}`}
              </div>
            )}

            <div className="dev-boundary-actions">
              <button className="dev-boundary-btn-primary" onClick={this.handleReload}>
                <RefreshCw size={14} />
                <span>Recarregar Aplicativo</span>
              </button>

              <button className="dev-boundary-btn-secondary" onClick={this.handleReset}>
                <span>Tentar Recuperar Tela</span>
              </button>

              <button className="dev-boundary-btn-secondary dev-boundary-btn-danger" onClick={this.handleClearAndReload}>
                <span>Limpar dados locais e recarregar</span>
              </button>

              <button className="dev-boundary-btn-secondary" onClick={this.handleCopy}>
                {this.state.copied ? <Check size={14} /> : <Copy size={14} />}
                <span>{this.state.copied ? "Copiado" : "Copiar erro"}</span>
              </button>
            </div>
          </div>
        </div>
      );
    }

    return this.props.children;
  }
}
