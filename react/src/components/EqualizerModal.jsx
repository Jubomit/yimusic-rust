import React, { useState } from "react";
import { X, Sliders, RotateCcw, Plus, Trash2 } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { useToast } from "../context/ToastContext";
import { useModalA11y } from "../hooks/useModalA11y";
import { EQUALIZER_PRESETS } from "../data/mockData";

const BAND_LABELS = [
  { label: "60 Hz", sub: "Sub-Grave" },
  { label: "250 Hz", sub: "Grave / Corpo" },
  { label: "1 kHz", sub: "Médios" },
  { label: "4 kHz", sub: "Clareza" },
  { label: "14 kHz", sub: "Agudos / Ar" }
];

const formatDb = (val) => {
  const rounded = Math.round(val * 2) / 2;
  return `${rounded > 0 ? `+${rounded}` : rounded} dB`;
};

export const EqualizerModal = () => {
  const {
    showEqualizer,
    setShowEqualizer,
    eqPreset,
    eqGains,
    eqPreamp,
    customEqPresets,
    applyEqualizerPreset,
    setSpecificGain,
    setPreampGain,
    saveCustomPreset,
    deleteCustomPreset
  } = useAudioPlayer();
  const { showToast } = useToast();

  const [savingOpen, setSavingOpen] = useState(false);
  const [presetName, setPresetName] = useState("");

  const dialogRef = useModalA11y(showEqualizer, () => setShowEqualizer(false));

  if (!showEqualizer) return null;

  // Gerar pontos da curva de resposta de frequência para visualização SVG
  const svgWidth = 420;
  const svgHeight = 112;
  const points = eqGains.map((gain, idx) => {
    const x = (idx / (eqGains.length - 1)) * (svgWidth - 40) + 20;
    const normalized = (gain + 12) / 24;
    const y = svgHeight - 18 - normalized * (svgHeight - 36);
    return `${x},${y}`;
  });
  const pathD = points.map((p, idx) => `${idx === 0 ? "M" : "L"} ${p}`).join(" ");

  const handleSavePreset = (e) => {
    e.preventDefault();
    const saved = saveCustomPreset(presetName);
    if (!saved) return;
    setPresetName("");
    setSavingOpen(false);
    showToast(`Preset “${saved.name}” salvo`, "success");
  };

  return (
    <div
      className="eq-modal-backdrop animate-fade-in"
      onClick={(e) => e.target === e.currentTarget && setShowEqualizer(false)}
    >
      <div
        ref={dialogRef}
        role="dialog"
        aria-modal="true"
        aria-label="Equalizador"
        className="eq-modal-card glass-panel custom-scrollbar"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Cabeçalho */}
        <div className="eq-header">
          <div className="eq-title-wrap">
            <Sliders size={20} />
            <div>
              <h3>Equalizador DSP de Alta Precisão</h3>
              <p>Processamento de sinal de áudio em tempo real (Web Audio API)</p>
            </div>
          </div>

          <button
            className="eq-close-btn"
            onClick={() => setShowEqualizer(false)}
            title="Fechar Equalizador"
            aria-label="Fechar Equalizador"
          >
            <X size={18} />
          </button>
        </div>

        {/* Curva de Resposta de Frequência SVG com escala Y à esquerda */}
        <div className="eq-curve-container">
          <div className="eq-curve-row">
            <div className="eq-y-axis" aria-hidden="true">
              <span>+12 dB</span>
              <span>0 dB</span>
              <span>-12 dB</span>
            </div>
            <div className="eq-curve-plot">
              <svg className="eq-svg" viewBox={`0 0 ${svgWidth} ${svgHeight}`} aria-hidden="true">
                <line x1="12" y1="18" x2={svgWidth - 12} y2="18" stroke="var(--ov-10)" strokeDasharray="3 4" />
                <line
                  x1="12"
                  y1={svgHeight / 2}
                  x2={svgWidth - 12}
                  y2={svgHeight / 2}
                  stroke="var(--ov-25)"
                  strokeDasharray="4 4"
                />
                <line
                  x1="12"
                  y1={svgHeight - 18}
                  x2={svgWidth - 12}
                  y2={svgHeight - 18}
                  stroke="var(--ov-10)"
                  strokeDasharray="3 4"
                />
                <path
                  d={pathD}
                  fill="none"
                  stroke="#ff0033"
                  strokeWidth="3"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
                {points.map((pt, i) => {
                  const [cx, cy] = pt.split(",");
                  return (
                    <circle key={i} cx={cx} cy={cy} r="5" fill="#ffffff" stroke="#ff0033" strokeWidth="2.5" />
                  );
                })}
              </svg>
              <div className="eq-x-axis" aria-hidden="true">
                {BAND_LABELS.map((b, i) => (
                  <span key={b.label} style={{ left: `${(((i / (BAND_LABELS.length - 1)) * (svgWidth - 40) + 20) / svgWidth) * 100}%` }}>
                    {b.label}
                  </span>
                ))}
              </div>
            </div>
          </div>
        </div>

        {/* Pré-amplificador (±12 dB) */}
        <div className="eq-preamp-row">
          <div className="eq-preamp-meta">
            <span className="eq-preamp-label">Pré-amp</span>
            <span className="eq-gain-val">{formatDb(eqPreamp)}</span>
          </div>
          <input
            type="range"
            min="-12"
            max="12"
            step="0.5"
            value={eqPreamp}
            onChange={(e) => setPreampGain(parseFloat(e.target.value))}
            aria-label="Pré-amplificador"
            aria-valuetext={formatDb(eqPreamp)}
            className="eq-preamp-range"
          />
          <button
            type="button"
            className="eq-preamp-zero"
            disabled={eqPreamp === 0}
            onClick={() => setPreampGain(0)}
            title="Zerar pré-amp"
          >
            0 dB
          </button>
        </div>

        {/* Sliders das 5 Bandas */}
        <div className="eq-sliders-row">
          {BAND_LABELS.map((band, idx) => {
            const valText = formatDb(eqGains[idx]);
            return (
              <div key={band.label} className="eq-band-col">
                <span className="eq-gain-val">{valText}</span>

                <div className="eq-slider-vertical-wrap">
                  <input
                    type="range"
                    min="-12"
                    max="12"
                    step="1"
                    value={eqGains[idx]}
                    onChange={(e) => setSpecificGain(idx, parseFloat(e.target.value))}
                    aria-label={`${band.label} (${band.sub})`}
                    aria-valuetext={valText}
                    className="eq-vertical-range"
                  />
                </div>

                <span className="eq-freq-label">{band.label}</span>
                <span className="eq-sub-label">{band.sub}</span>
              </div>
            );
          })}
        </div>

        {/* Seleção de Presets + Presets Customizados */}
        <div className="eq-presets-section">
          <div className="eq-presets-header">
            <span className="presets-title">PRESETS RECOMENDADOS</span>
            <button
              type="button"
              className="eq-save-preset-toggle"
              onClick={() => setSavingOpen((v) => !v)}
              aria-expanded={savingOpen}
            >
              <Plus size={13} />
              <span>Salvar preset atual</span>
            </button>
          </div>

          {savingOpen && (
            <form className="eq-save-form" data-no-media-keys onSubmit={handleSavePreset}>
              <input
                type="text"
                value={presetName}
                onChange={(e) => setPresetName(e.target.value)}
                placeholder="Nome do preset (ex.: Fone Aberto)"
                aria-label="Nome do preset personalizado"
                maxLength={32}
                autoFocus
              />
              <button type="submit" className="preset-btn active" disabled={!presetName.trim()}>
                Salvar
              </button>
              <button
                type="button"
                className="preset-btn"
                onClick={() => {
                  setSavingOpen(false);
                  setPresetName("");
                }}
              >
                Cancelar
              </button>
            </form>
          )}

          <div className="presets-grid">
            {Object.entries(EQUALIZER_PRESETS).map(([key, preset]) => (
              <button
                key={key}
                type="button"
                className={`preset-btn ${eqPreset === key ? "active" : ""}`}
                onClick={() => applyEqualizerPreset(key)}
              >
                {preset.name}
              </button>
            ))}
          </div>

          {customEqPresets.length > 0 && (
            <div className="eq-custom-presets-block">
              <span className="presets-title">MEUS PRESETS</span>
              <div className="presets-grid">
                {customEqPresets.map((cp) => {
                  const key = `user:${cp.id}`;
                  const isActive = eqPreset === key;
                  return (
                    <div key={cp.id} className={`preset-custom-pill ${isActive ? "active" : ""}`}>
                      <button
                        type="button"
                        className="preset-custom-apply"
                        onClick={() => applyEqualizerPreset(key)}
                      >
                        {cp.name}
                      </button>
                      <button
                        type="button"
                        className="preset-custom-del"
                        aria-label={`Excluir preset ${cp.name}`}
                        title={`Excluir preset ${cp.name}`}
                        onClick={() => {
                          deleteCustomPreset(cp.id);
                          showToast(`Preset “${cp.name}” excluído`, "info");
                        }}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>

        {/* Rodapé / Reset */}
        <div className="eq-footer">
          <button
            type="button"
            className="eq-reset-btn"
            onClick={() => applyEqualizerPreset("flat")}
          >
            <RotateCcw size={14} />
            <span>Restaurar para Plano</span>
          </button>

          <button
            type="button"
            className="eq-done-btn"
            onClick={() => setShowEqualizer(false)}
          >
            Concluído
          </button>
        </div>
      </div>
    </div>
  );
};
