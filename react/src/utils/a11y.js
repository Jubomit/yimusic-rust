import { formatTime } from "./time.js";

// Torna um <div>/<span> clicável acessível pelo teclado: foco por Tab, Enter/Espaço acionam.
// O Espaço não chega ao atalho global de play/pause (stopPropagation): ele aciona o item focado.
export const pressable = (onActivate) => ({
  role: "button",
  tabIndex: 0,
  onClick: onActivate,
  onKeyDown: (e) => {
    if (e.target !== e.currentTarget || (e.key !== "Enter" && e.key !== " ")) return;
    e.preventDefault();
    e.stopPropagation();
    onActivate(e);
  }
});

// Teclado do slider de volume: as setas já andam 1% (step do input); com Shift, 5%
export const volumeKeys = ({ value, onChange }) => ({
  onKeyDown: (e) => {
    if (!e.shiftKey) return;
    const delta = { ArrowRight: 0.05, ArrowUp: 0.05, ArrowLeft: -0.05, ArrowDown: -0.05 }[e.key];
    if (!delta) return;
    e.preventDefault();
    e.stopPropagation();
    onChange(Math.max(0, Math.min(1, value + delta)));
  }
});

// Barra de progresso clicável que também anda pelo teclado (←/→ 5 s, Home/End)
export const seekKeys = ({ current, duration, onSeek }) => ({
  role: "slider",
  tabIndex: 0,
  "aria-label": "Posição na faixa",
  "aria-valuemin": 0,
  "aria-valuemax": Math.round(duration || 0),
  "aria-valuenow": Math.round(current || 0),
  // Leitor de tela lê "1:23 de 3:45" em vez de segundos crus
  "aria-valuetext": `${formatTime(current)} de ${formatTime(duration)}`,
  onKeyDown: (e) => {
    if (!duration) return;
    const step = e.shiftKey ? 15 : 5;
    let t = null;
    if (e.key === "ArrowRight") t = current + step;
    else if (e.key === "ArrowLeft") t = current - step;
    else if (e.key === "Home") t = 0;
    else if (e.key === "End") t = duration - 1;
    if (t === null) return;
    e.preventDefault();
    e.stopPropagation();
    onSeek(Math.max(0, Math.min(duration - 1, t)));
  }
});
