import React, { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Moon, Check } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";

const OPTIONS = [
  { value: null, label: "Desligado" },
  { value: 15, label: "15 minutos" },
  { value: 30, label: "30 minutos" },
  { value: 45, label: "45 minutos" },
  { value: 60, label: "1 hora" },
  { value: 90, label: "1 h 30 min" },
  { value: "track", label: "Fim da faixa atual" }
];

const minutesLeft = (t) => Math.max(1, Math.ceil((t.endsAt - Date.now()) / 60_000));

// Timer de desligar: pausa a reprodução no horário escolhido ou quando a faixa atual acabar
export const SleepTimerButton = () => {
  const { sleepTimer, setSleepTimer } = useAudioPlayer();
  // Posição do menu (calculada no clique, a partir do botão)
  const [pos, setPos] = useState(null);
  const open = !!pos;
  const setOpen = (next) => {
    if (!next) return setPos(null);
    const r = btnRef.current?.getBoundingClientRect();
    if (r) setPos({ right: Math.max(8, window.innerWidth - r.right), bottom: window.innerHeight - r.top + 8 });
  };
  const [, tick] = useState(0);
  const btnRef = useRef(null);
  const menuRef = useRef(null);

  // Atualiza o "restam N min" a cada 15 s enquanto o timer corre
  useEffect(() => {
    if (!sleepTimer?.endsAt) return undefined;
    const timer = setInterval(() => tick((n) => n + 1), 15_000);
    return () => clearInterval(timer);
  }, [sleepTimer]);

  useEffect(() => {
    if (!open) return undefined;
    const onDown = (e) => {
      if (!menuRef.current?.contains(e.target) && !btnRef.current?.contains(e.target)) setOpen(false);
    };
    const onKey = (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
        btnRef.current?.focus();
      }
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    menuRef.current?.querySelector("button")?.focus();
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  const active = !!sleepTimer;
  const status = !sleepTimer ? "" : sleepTimer.endOfTrack ? "fim da faixa" : `${minutesLeft(sleepTimer)} min`;
  const selected = !sleepTimer ? null : sleepTimer.endOfTrack ? "track" : undefined;

  return (
    <>
      <button
        ref={btnRef}
        className={`tool-icon-btn sleep-timer-btn ${active ? "active" : ""}`}
        title={active ? `Timer de desligar: ${status}` : "Timer de desligar"}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <Moon size={18} />
        {active && <span className="sleep-timer-badge">{sleepTimer.endOfTrack ? "fim" : minutesLeft(sleepTimer)}</span>}
      </button>
      {open &&
        createPortal(
          <div
            ref={menuRef}
            className="sleep-timer-menu glass-panel"
            role="menu"
            aria-label="Timer de desligar"
            data-no-media-keys
            style={pos}
          >
            <div className="sleep-timer-title">{active ? `Pausa em ${status}` : "Pausar a música em"}</div>
            {OPTIONS.map((o) => {
              const checked = o.value === selected;
              return (
                <button
                  key={String(o.value)}
                  role="menuitemradio"
                  aria-checked={checked}
                  className={`sleep-timer-item ${checked ? "is-checked" : ""}`}
                  onClick={() => {
                    setSleepTimer(o.value);
                    setOpen(false);
                  }}
                >
                  <span>{o.label}</span>
                  {checked && <Check size={14} />}
                </button>
              );
            })}
          </div>,
          document.body
        )}
    </>
  );
};
