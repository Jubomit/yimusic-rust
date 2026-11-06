/**
 * ============================================================================
 * [DEV ERROR LOGGER SERVICE]
 * ============================================================================
 * Serviço de captura, armazenamento e sincronização de erros de desenvolvimento
 * em tempo real para Front-end (React/Browser) e Back-end (Electron/Node.js).
 * ============================================================================
 */

class DevLoggerService {
  constructor() {
    this.errors = [];
    this.listeners = new Set();
    // Construtor roda ao importar o módulo: localStorage que lança (bloqueado) deixava a tela branca
    try {
      this.soundEnabled = localStorage.getItem("ytm_dev_error_sound") !== "false";
    } catch {
      this.soundEnabled = true;
    }
    this.initialized = false;
    this.audioCtx = null;
    this.maxErrors = 100;

    // Recupera erros da sessão atual caso a página tenha sido recarregada
    try {
      const stored = sessionStorage.getItem("ytm_dev_errors");
      if (stored) {
        const parsed = JSON.parse(stored);
        if (Array.isArray(parsed)) this.errors = parsed.slice(-this.maxErrors);
      }
    } catch {}
  }

  init() {
    if (this.initialized || typeof window === "undefined") return;
    this.initialized = true;

    // 1. Captura de Erros Globais do Javascript no Navegador
    window.addEventListener("error", (event) => {
      // Ignorar erros irrelevantes de extensões do Chrome
      if (event.filename && event.filename.includes("chrome-extension://")) return;

      this.captureError({
        source: "FRONTEND",
        type: event.error?.name || "WindowError",
        message: event.message || "Erro não identificado no frontend",
        stack: event.error?.stack || `Em ${event.filename || "desconhecido"}:${event.lineno || 0}:${event.colno || 0}`,
        extra: {
          file: event.filename,
          line: event.lineno,
          column: event.colno,
          url: window.location.href
        }
      });
    });

    // 2. Captura de Promises rejeitadas não tratadas (Unhandled Rejection)
    window.addEventListener("unhandledrejection", (event) => {
      const reason = event.reason;
      const message = reason instanceof Error ? reason.message : String(reason || "Promise rejeitada sem tratamento");
      const stack = reason instanceof Error ? reason.stack : "";

      this.captureError({
        source: "FRONTEND",
        type: "UnhandledPromiseRejection",
        message,
        stack,
        extra: {
          url: window.location.href
        }
      });
    });

    // 3. Interceptação segura de console.error
    const originalConsoleError = console.error.bind(console);
    let isIntercepting = false;

    console.error = (...args) => {
      originalConsoleError(...args);

      if (isIntercepting) return;
      isIntercepting = true;

      try {
        const firstArg = args[0];
        let message = "";
        let stack = "";

        if (firstArg instanceof Error) {
          message = firstArg.message;
          stack = firstArg.stack || "";
        } else if (typeof firstArg === "string") {
          message = args.map((a) => (typeof a === "object" ? JSON.stringify(a) : String(a))).join(" ");
        } else {
          try {
            message = JSON.stringify(args);
          } catch {
            message = String(firstArg);
          }
        }

        // Filtra mensagens inofensivas de aviso do React DevTools ou extensões
        if (
          !message.includes("Download the React DevTools") &&
          !message.includes("[DEV ERROR LOG]") &&
          !message.includes("favicon.ico")
        ) {
          this.captureError({
            source: "FRONTEND",
            type: "ConsoleError",
            message: message.substring(0, 500),
            stack: stack || new Error().stack?.split("\n").slice(2, 6).join("\n") || ""
          });
        }
      } catch {
      } finally {
        isIntercepting = false;
      }
    };

    // 4. Integração com o Backend via Electron IPC
    if (window.electronAPI?.onDevError) {
      window.electronAPI.onDevError((backendError) => {
        this.addError({
          id: backendError.id || "back-" + Date.now(),
          source: "BACKEND",
          type: backendError.type || "BackendError",
          message: backendError.message || "Erro no processo principal Node/Electron",
          stack: backendError.stack || "",
          extra: backendError.extra || null,
          timestamp: backendError.timestamp || new Date().toISOString(),
          read: false
        });
      });
    }
  }

  // Toca um bipe suave de notificação de desenvolvedor via Web Audio API
  playAlertSound() {
    if (!this.soundEnabled || typeof window === "undefined") return;

    try {
      const AudioCtx = window.AudioContext || window.webkitAudioContext;
      if (!AudioCtx) return;

      if (!this.audioCtx) {
        this.audioCtx = new AudioCtx();
      }

      if (this.audioCtx.state === "suspended") {
        this.audioCtx.resume();
      }

      const now = this.audioCtx.currentTime;
      const osc = this.audioCtx.createOscillator();
      const gain = this.audioCtx.createGain();

      osc.type = "sine";
      // Efeito sonoro sutil de alerta técnico (dois tons rápidos)
      osc.frequency.setValueAtTime(659.25, now); // Nota E5
      osc.frequency.setValueAtTime(880, now + 0.08); // Nota A5

      gain.gain.setValueAtTime(0.08, now);
      gain.gain.exponentialRampToValueAtTime(0.001, now + 0.22);

      osc.connect(gain);
      gain.connect(this.audioCtx.destination);

      osc.start(now);
      osc.stop(now + 0.24);
    } catch {}
  }

  captureError({ source = "FRONTEND", type = "Error", message = "", stack = "", extra = null }) {
    const errorItem = {
      id: "err-" + Date.now() + "-" + Math.random().toString(36).substring(2, 8),
      source: source.toUpperCase(),
      type,
      message: String(message),
      stack: String(stack),
      extra,
      timestamp: new Date().toISOString(),
      read: false
    };

    this.addError(errorItem);

    // Se o erro se originou no frontend, envia para o backend salvar em disco e printar no terminal do Electron
    if (source.toUpperCase() === "FRONTEND" && window.electronAPI?.sendDevError) {
      try {
        window.electronAPI.sendDevError({
          type,
          message,
          stack,
          extra
        });
      } catch {}
    }
  }

  addError(errorItem) {
    // Evita duplicatas consecutivas idênticas num curto intervalo (debounce de 1s)
    const last = this.errors[0];
    if (
      last &&
      last.message === errorItem.message &&
      last.source === errorItem.source &&
      Date.now() - new Date(last.timestamp).getTime() < 1000
    ) {
      return;
    }

    this.errors.unshift(errorItem);
    if (this.errors.length > this.maxErrors) {
      this.errors = this.errors.slice(0, this.maxErrors);
    }

    this.saveToSession();
    this.playAlertSound();
    this.notify(errorItem);
  }

  saveToSession() {
    try {
      sessionStorage.setItem("ytm_dev_errors", JSON.stringify(this.errors.slice(0, 30)));
    } catch {}
  }

  markAllAsRead() {
    this.errors = this.errors.map((e) => ({ ...e, read: true }));
    this.saveToSession();
    this.notify();
  }

  clear() {
    this.errors = [];
    try {
      sessionStorage.removeItem("ytm_dev_errors");
    } catch {}
    if (window.electronAPI?.clearDevErrors) {
      window.electronAPI.clearDevErrors().catch(() => {});
    }
    this.notify();
  }

  setSoundEnabled(enabled) {
    this.soundEnabled = !!enabled;
    try {
      localStorage.setItem("ytm_dev_error_sound", this.soundEnabled ? "true" : "false");
    } catch {}
    this.notify();
  }

  getUnreadCount() {
    return this.errors.filter((e) => !e.read).length;
  }

  subscribe(listener) {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  notify(newError = null) {
    this.listeners.forEach((fn) => {
      try {
        fn(this.errors, newError);
      } catch {}
    });
  }

  // Métodos de utilidade e testes rápidos de desenvolvimento
  testFrontendError(customMessage) {
    const msg = customMessage || "Teste de Dev: Erro disparado intencionalmente no Front-end (React)";
    setTimeout(() => {
      throw new Error(msg);
    }, 0);
  }

  async testBackendError(customMessage) {
    if (window.electronAPI?.testBackendError) {
      return await window.electronAPI.testBackendError(customMessage);
    } else {
      this.captureError({
        source: "BACKEND",
        type: "SimulatedBackendError",
        message: customMessage || "Simulação: Erro no Backend (Modo Browser sem Electron)",
        stack: "Error: Simulated backend stack trace\n    at testBackendError (devLogger.js:230:15)"
      });
      return { success: true, simulated: true };
    }
  }

  async openLogFile() {
    if (window.electronAPI?.openDevLogFile) {
      return await window.electronAPI.openDevLogFile();
    }
    return { success: false, reason: "Disponível apenas no ambiente Electron Desktop" };
  }

  async getLogInfo() {
    if (window.electronAPI?.getDevLogInfo) {
      return await window.electronAPI.getDevLogInfo();
    }
    return { exists: false, inBrowser: true };
  }
}

export const devLogger = new DevLoggerService();
