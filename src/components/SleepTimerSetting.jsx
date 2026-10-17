import React, { useEffect, useState } from "react";
import { useAudioPlayer } from "../context/AudioPlayerContext";

const OPTIONS = [
  { value: "off", label: "Desligado" },
  { value: "15", label: "15 minutos" },
  { value: "30", label: "30 minutos" },
  { value: "45", label: "45 minutos" },
  { value: "60", label: "1 hora" },
  { value: "90", label: "1 h 30 min" },
  { value: "track", label: "Fim da faixa atual" }
];

const minutesLeft = (t) => Math.max(1, Math.ceil((t.endsAt - Date.now()) / 60_000));

// Seletor do timer de desligar (Configurações): pausa no horário escolhido ou no fim da faixa atual.
// Sempre começa desligado; não é persistido.
export const SleepTimerSetting = () => {
  const { sleepTimer, setSleepTimer } = useAudioPlayer();
  const [, tick] = useState(0);

  // Atualiza o "restam N min" a cada 15 s enquanto o timer corre
  useEffect(() => {
    if (!sleepTimer?.endsAt) return undefined;
    const timer = setInterval(() => tick((n) => n + 1), 15_000);
    return () => clearInterval(timer);
  }, [sleepTimer]);

  // Timer por minutos em andamento não casa com nenhuma opção: mostra o que falta
  const running = sleepTimer?.endsAt ? `running` : null;
  const value = !sleepTimer ? "off" : sleepTimer.endOfTrack ? "track" : running;

  return (
    <select
      className="st-select"
      aria-label="Timer de desligar"
      value={value}
      onChange={(e) => {
        const v = e.target.value;
        setSleepTimer(v === "off" ? null : v === "track" ? "track" : Number(v));
      }}
    >
      {running && <option value="running" disabled>{`Pausa em ${minutesLeft(sleepTimer)} min`}</option>}
      {OPTIONS.map((o) => (
        <option key={o.value} value={o.value}>{o.label}</option>
      ))}
    </select>
  );
};
