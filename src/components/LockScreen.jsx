import React, { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Lock, Unlock } from "lucide-react";
import { useSecurity } from "../context/SecurityContext";
import "./LockScreen.css";

// Tela de bloqueio por PIN. Renderizada fora do #root (que fica inerte enquanto bloqueado).
export const LockScreen = () => {
  const { ready, locked, unlock } = useSecurity();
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

  // Contagem regressiva do bloqueio após muitas tentativas erradas
  useEffect(() => {
    if (waitMs <= 0) return undefined;
    const timer = setInterval(() => setWaitMs((ms) => Math.max(0, ms - 500)), 500);
    return () => clearInterval(timer);
  }, [waitMs > 0]);

  if (!ready || !locked) return null;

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
          disabled={busy || waitMs > 0}
        />
        <div className="lock-error" role="alert">
          {waitMs > 0 ? `Muitas tentativas. Aguarde ${Math.ceil(waitMs / 1000)} s.` : error}
        </div>
        <button type="submit" className="lock-btn" disabled={!pin || busy || waitMs > 0}>
          <Unlock size={16} />
          <span>{busy ? "Verificando..." : "Desbloquear"}</span>
        </button>
      </form>
    </div>,
    document.body
  );
};
