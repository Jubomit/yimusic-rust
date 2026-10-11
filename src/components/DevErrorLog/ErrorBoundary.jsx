import React, { Component } from "react";
import { devLogger } from "../../services/devLogger";
import { AlertTriangle, RefreshCw, Bug } from "lucide-react";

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

  handleReset = () => {
    this.setState({ hasError: false, error: null, errorInfo: null });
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

            <p className="dev-boundary-subtitle">
              Um erro ocorreu durante a execução de um componente React. O erro foi automaticamente registrado no <strong>Dev Error Log</strong>.
            </p>

            <div className="dev-boundary-stack">
              <strong>{this.state.error?.toString()}</strong>
              {this.state.error?.stack && `\n\n${this.state.error.stack}`}
            </div>

            <div className="dev-boundary-actions">
              <button className="dev-boundary-btn-primary" onClick={this.handleReload}>
                <RefreshCw size={14} />
                <span>Recarregar Aplicativo</span>
              </button>

              <button className="dev-boundary-btn-secondary" onClick={this.handleReset}>
                <span>Tentar Recuperar Tela</span>
              </button>
            </div>
          </div>
        </div>
      );
    }

    return this.props.children;
  }
}
