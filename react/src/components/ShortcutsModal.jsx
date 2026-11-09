import React from "react";
import { X, Keyboard } from "lucide-react";
import { useModalA11y } from "../hooks/useModalA11y";

// #71 Cheat sheet de atalhos: aberta pela tecla "?" (tratada no App.jsx, fora de campos
// de texto). O estado mora no MainApp (nada no contexto do player — só UI de shell).
// Lista estática — atualizar aqui quando o remapeamento de teclas (#70) existir.
const SHORTCUT_GROUPS = [
  {
    title: "Reprodução",
    items: [
      { keys: "Espaço", desc: "Tocar / pausar" },
      { keys: "← / →", desc: "Faixa anterior / próxima" },
      { keys: "M", desc: "Silenciar / restaurar o volume" }
    ]
  },
  {
    title: "Volume",
    items: [
      { keys: "Ctrl + ↑ / Ctrl + ↓", desc: "Aumenta / diminui 5%" },
      { keys: "Shift + setas (no slider)", desc: "Ajuste fino de 5%" }
    ]
  },
  {
    title: "Posição na faixa (slider)",
    items: [
      { keys: "← / →", desc: "Volta / avança 5 segundos" },
      { keys: "Shift + ← / →", desc: "Volta / avança 15 segundos" },
      { keys: "Home / End", desc: "Início / quase o fim da faixa" }
    ]
  },
  {
    title: "Esta janela",
    items: [
      { keys: "?", desc: "Abre esta lista de atalhos" },
      { keys: "Esc", desc: "Fecha" }
    ]
  }
];

export const ShortcutsModal = ({ onClose }) => {
  const dialogRef = useModalA11y(true, onClose);

  return (
    <div
      className="eq-modal-backdrop animate-fade-in"
      onClick={(e) => e.target === e.currentTarget && onClose?.()}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Atalhos de teclado"
        className="eq-modal-card shortcuts-modal custom-scrollbar"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="eq-header">
          <div className="eq-title-wrap">
            <Keyboard size={20} />
            <div>
              <h3>Atalhos de teclado</h3>
              <p>Valem fora dos campos de texto; os sliders usam as próprias setas</p>
            </div>
          </div>
          <button
            className="eq-close-btn"
            onClick={() => onClose?.()}
            title="Fechar"
            aria-label="Fechar lista de atalhos"
          >
            <X size={18} />
          </button>
        </div>

        <div className="shortcuts-body">
          {SHORTCUT_GROUPS.map((group) => (
            <section key={group.title} className="shortcuts-group">
              <h4>{group.title}</h4>
              <ul>
                {group.items.map((item) => (
                  <li key={item.keys}>
                    <kbd>{item.keys}</kbd>
                    <span>{item.desc}</span>
                  </li>
                ))}
              </ul>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
};
