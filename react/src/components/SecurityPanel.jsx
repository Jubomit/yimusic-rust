import React, { useState } from "react";
import { Lock, KeyRound, Eye } from "lucide-react";
import { useSecurity } from "../context/SecurityContext";
import { useToast } from "../context/ToastContext";
import "./SecurityPanel.css";

const labelFor = (min) => (min === 0 ? "Desligado" : min === 60 ? "1 hora" : `${min} min`);

// Bloqueio por PIN, bloqueio automático e privacidade (dentro do AccountModal)
export const SecurityPanel = () => {
  const sec = useSecurity();
  const { showToast } = useToast();
  const [pin, setPin] = useState("");
  const [pin2, setPin2] = useState("");
  const [current, setCurrent] = useState("");
  const [error, setError] = useState("");
  const [mode, setMode] = useState("idle"); // idle | set | change | remove | autolock-off (desligar ou afrouxar: pede o PIN)
  const [pendingMinutes, setPendingMinutes] = useState(0);

  if (!sec.available) return null;

  const reset = () => {
    setPin("");
    setPin2("");
    setCurrent("");
    setError("");
    setMode("idle");
  };

  const submitPin = async (e) => {
    e.preventDefault();
    if (mode !== "remove" && pin !== pin2) {
      setError("Os PINs não coincidem.");
      return;
    }
    const res =
      mode === "remove"
        ? await sec.removePin(current)
        : mode === "autolock-off"
          ? await sec.setAutoLock(pendingMinutes, current)
          : await sec.setPin(pin, sec.hasPin ? current : undefined);
    if (!res.success) {
      setError(res.error || "Não foi possível salvar o PIN.");
      return;
    }
    showToast(
      mode === "remove"
        ? "PIN removido"
        : mode === "autolock-off"
          ? pendingMinutes === 0
            ? "Bloqueio automático desligado"
            : "Bloqueio automático alterado"
          : "PIN salvo",
      "success"
    );
    reset();
  };

  const changeAutoLock = async (e) => {
    const minutes = Number(e.target.value);
    // Desligar ou aumentar o tempo exige o PIN atual (o main confere)
    if (sec.autoLockMinutes > 0 && (minutes === 0 || minutes > sec.autoLockMinutes)) {
      setError("");
      setCurrent("");
      setPendingMinutes(minutes);
      setMode("autolock-off");
      return;
    }
    const res = await sec.setAutoLock(minutes);
    if (!res.success) showToast(res.error || "Não foi possível alterar", "error");
  };

  const toggleLyrics = async (e) => {
    const res = await sec.setLyricsExternal(e.target.checked);
    if (!res.success) showToast(res.error || "Não foi possível alterar", "error");
  };

  return (
    <div className="sp-panel">
      <div className="sp-title">
        <Lock size={15} />
        <strong>Bloqueio e privacidade</strong>
      </div>

      <label className="sp-row">
        <span>Bloqueio automático</span>
        <select value={sec.autoLockMinutes} onChange={changeAutoLock} disabled={!sec.hasPin} aria-label="Bloqueio automático">
          {sec.autoLockOptions.map((m) => (
            <option key={m} value={m}>
              {labelFor(m)}
            </option>
          ))}
        </select>
      </label>
      {!sec.hasPin && <p className="sp-hint">Defina um PIN para ativar o bloqueio por inatividade, tela bloqueada ou suspensão.</p>}

      {mode === "idle" ? (
        <div className="sp-actions">
          {sec.hasPin ? (
            <>
              <button type="button" className="am-btn" onClick={() => sec.lock()}>
                <Lock size={14} />
                <span>Bloquear agora</span>
              </button>
              <button type="button" className="am-btn" onClick={() => setMode("change")}>
                <KeyRound size={14} />
                <span>Alterar PIN</span>
              </button>
              <button type="button" className="am-btn" onClick={() => setMode("remove")}>
                <span>Remover PIN</span>
              </button>
            </>
          ) : (
            <button type="button" className="am-btn" onClick={() => setMode("set")}>
              <KeyRound size={14} />
              <span>Definir PIN</span>
            </button>
          )}
        </div>
      ) : (
        <form className="sp-form" onSubmit={submitPin}>
          {sec.hasPin && (
            <input
              type="password"
              placeholder="PIN atual"
              value={current}
              onChange={(e) => setCurrent(e.target.value)}
              autoComplete="off"
              maxLength={sec.pinMax}
              aria-label="PIN atual"
            />
          )}
          {mode === "autolock-off" && (
            <p className="sp-hint">Digite o PIN para {pendingMinutes === 0 ? "desligar" : "aumentar o tempo d"}o bloqueio automático.</p>
          )}
          {mode !== "remove" && mode !== "autolock-off" && (
            <>
              <input
                type="password"
                placeholder={`Novo PIN (${sec.pinMin}–${sec.pinMax} caracteres)`}
                value={pin}
                onChange={(e) => setPin(e.target.value)}
                autoComplete="off"
                maxLength={sec.pinMax}
                aria-label="Novo PIN"
              />
              <input
                type="password"
                placeholder="Repita o novo PIN"
                value={pin2}
                onChange={(e) => setPin2(e.target.value)}
                autoComplete="off"
                maxLength={sec.pinMax}
                aria-label="Repita o novo PIN"
              />
            </>
          )}
          {error && <span className="sp-error" role="alert">{error}</span>}
          <div className="sp-actions">
            <button type="button" className="am-btn" onClick={reset}>Cancelar</button>
            <button type="submit" className="am-btn am-btn-danger-solid">
              {mode === "remove" ? "Remover" : mode === "autolock-off" ? "Desligar" : "Salvar PIN"}
            </button>
          </div>
        </form>
      )}

      <div className="sp-title sp-title-gap">
        <Eye size={15} />
        <strong>Privacidade</strong>
      </div>
      <label className="sp-check">
        <input type="checkbox" checked={sec.lyricsExternal} onChange={toggleLyrics} />
        <span>
          Buscar letras sincronizadas no LRCLIB. Envia o <u>título e o artista</u> da faixa a um serviço de terceiros.
        </span>
      </label>
      <p className="sp-hint">
        O YiMusic não tem telemetria nem analytics. O login principal abre seu navegador padrão e captura a sessão localmente;
        a janela sandbox antiga usava uma identificação alternativa (contra os termos do Google). O login por código é oficial,
        mas não libera biblioteca nem curtidas.
      </p>
    </div>
  );
};
