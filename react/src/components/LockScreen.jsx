import React, { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Lock, Unlock, RefreshCw, AlertTriangle, Minus, X } from "lucide-react";
import { useSecurity } from "../context/SecurityContext";
import "./LockScreen.css";

// Faixa de arrasto + minimizar/fechar: a janela não tem moldura e a TitleBar fica coberta (e inerte) pela tela
// de bloqueio. Os canais window-* não dependem do bloqueio; fechar respeita "fechar para a bandeja".
const LockWindowBar = () => (
  <div className="lock-window-bar">
    <button type="button" className="lock-win-btn" title="Minimizar" aria-label="Minimizar" onClick={() => window.electronAPI?.minimize?.()}>
      <Minus size={14} />
    </button>
    <button type="button" className="lock-win-btn lock-win-close" title="Fechar" aria-label="Fechar" onClick={() => window.electronAPI?.close?.()}>
      <X size={15} />
    </button>
  </div>
);

// Tela de bloqueio por PIN. Renderizada fora do #root (que fica inerte enquanto bloqueado).
export const LockScreen = () => {
  const { ready, locked, unlock, unreadable, retryLoad, panicPurge } = useSecurity();
  const [confirmPurge, setConfirmPurge] = useState(false);
  const [pin, setPin] = useState("");
  const [error, setError] = useState("");
  const [waitMs, setWaitMs] = useState(0);
  const [busy, setBusy] = useState(false);
  const inputRef = useRef(null);

  useEffect(() => {
    if (locked) {
      setPin("");
      setError("");
      inputRef.current?.focus();
    }
  }, [locked]);

  // Depois de errar o PIN o campo estava desabilitado (busy/espera) e o foco caía no body: refoca quando libera
  useEffect(() => {
    if (locked && !unreadable && !busy && waitMs <= 0) inputRef.current?.focus();
  }, [locked, unreadable, busy, waitMs]);

  // Contagem regressiva do bloqueio após muitas tentativas erradas
  useEffect(() => {
    if (waitMs <= 0) return undefined;
    const timer = setInterval(() => setWaitMs((ms) => Math.max(0, ms - 500)), 500);
    return () => clearInterval(timer);
  }, [waitMs > 0]);

  if (!ready || !locked) return null;

  // security.enc ilegível: o app abre bloqueado (falha fechada). Sai tentando ler de novo ou com a purga.
  if (unreadable) {
    const retry = async () => {
      setBusy(true);
      const res = await retryLoad();
      setBusy(false);
      if (!res.success) setError(res.error || "Ainda não foi possível ler.");
    };
    const purge = async () => {
      setBusy(true);
      const res = await panicPurge();
      if (res?.success) {
        try {
          for (const k of Object.keys(localStorage)) if (k.startsWith("ytm_") && k !== "ytm_theme") localStorage.removeItem(k);
        } catch {
          /* sem armazenamento */
        }
        window.location.reload();
        return;
      }
      setBusy(false);
      setError(res?.error || "A purga não terminou. Feche o app e tente de novo.");
    };
    return createPortal(
      <div className="lock-screen" role="dialog" aria-modal="true" aria-label="Preferências de segurança ilegíveis">
        <div className="lock-card">
          <div className="lock-icon">
            <AlertTriangle size={26} />
          </div>
          <h2>Não foi possível verificar o PIN</h2>
          <p>
            As preferências de segurança deste computador não puderam ser lidas (proteção do Windows indisponível ou
            arquivo corrompido). Por segurança o app continua bloqueado.
          </p>
          <div className="lock-error" role="alert">{error}</div>
          {confirmPurge ? (
            <>
              <p>A purga apaga a sessão salva, o PIN e os dados locais. Você vai precisar entrar de novo.</p>
              <button type="button" className="lock-btn lock-btn-danger" onClick={purge} disabled={busy}>
                <span>{busy ? "Apagando..." : "Apagar tudo e recomeçar"}</span>
              </button>
              <button type="button" className="lock-btn lock-btn-ghost" onClick={() => setConfirmPurge(false)} disabled={busy}>
                <span>Voltar</span>
              </button>
            </>
          ) : (
            <>
              <button type="button" className="lock-btn" onClick={retry} disabled={busy}>
                <RefreshCw size={16} />
                <span>{busy ? "Tentando..." : "Tentar de novo"}</span>
              </button>
              <button type="button" className="lock-btn lock-btn-ghost" onClick={() => setConfirmPurge(true)} disabled={busy}>
                <span>Purga de pânico</span>
              </button>
            </>
          )}
        </div>
        {/* Depois do cartão no DOM: o PIN segue sendo o primeiro foco (a barra fica no topo por posição absoluta) */}
        <LockWindowBar />
      </div>,
      document.body
    );
  }

  const submit = async (e) => {
    e.preventDefault();
    if (!pin || busy || waitMs > 0) return;
    setBusy(true);
    const res = await unlock(pin);
    setBusy(false);
    setPin("");
    if (!res.success) {
      setError(res.error || "PIN incorreto.");
      if (res.retryAfterMs) setWaitMs(res.retryAfterMs);
      inputRef.current?.focus();
    }
  };

  return createPortal(
    <div className="lock-screen" role="dialog" aria-modal="true" aria-label="App bloqueado">
      <form className="lock-card" onSubmit={submit}>
        <div className="lock-icon">
          <Lock size={26} />
        </div>
        <h2>YiMusic bloqueado</h2>
        <p>Digite seu PIN para continuar.</p>
        <input
          ref={inputRef}
          type="password"
          inputMode="text"
          autoComplete="off"
          spellCheck={false}
          maxLength={32}
          value={pin}
          onChange={(e) => {
            setPin(e.target.value);
            if (error) setError("");
          }}
          aria-label="PIN"
          aria-invalid={!!error}
          aria-describedby="lock-error"
          disabled={busy || waitMs > 0}
        />
        <div className="lock-error" id="lock-error" role="alert">
          {(waitMs > 0 || error) && <AlertTriangle size={16} aria-hidden="true" />}
          <span>{waitMs > 0 ? `Muitas tentativas. Aguarde ${Math.ceil(waitMs / 1000)} s.` : error}</span>
        </div>
        <button type="submit" className="lock-btn" disabled={!pin || busy || waitMs > 0}>
          <Unlock size={16} />
          <span>{busy ? "Verificando..." : "Desbloquear"}</span>
        </button>
      </form>
      <LockWindowBar />
    </div>,
    document.body
  );
};
