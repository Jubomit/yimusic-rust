import React from "react";
import { X, Sliders, RotateCcw } from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { useModalA11y } from "../hooks/useModalA11y";
import { EQUALIZER_PRESETS } from "../data/mockData";

export const EqualizerModal = () => {
  const {
    showEqualizer,
    setShowEqualizer,
    eqPreset,
    eqGains,
    applyEqualizerPreset,
    setSpecificGain
  } = useAudioPlayer();

  const dialogRef = useModalA11y(showEqualizer, () => setShowEqualizer(false));

  if (!showEqualizer) return null;

  const bandLabels = [
    { label: "60 Hz", sub: "Sub-Grave" },
    { label: "250 Hz", sub: "Grave / Corpo" },
    { label: "1 kHz", sub: "Médios" },
    { label: "4 kHz", sub: "Clareza" },
    { label: "14 kHz", sub: "Agudos / Ar" }
  ];

  // Gerar pontos da curva de resposta de frequência para visualização SVG
  const svgWidth = 420;
  const svgHeight = 120;
  const points = eqGains.map((gain, idx) => {
    const x = (idx / (eqGains.length - 1)) * (svgWidth - 40) + 20;
    // -12dB a +12dB mapeados na altura
    const normalized = (gain + 12) / 24; // 0 a 1
    const y = svgHeight - 20 - normalized * (svgHeight - 40);
    return `${x},${y}`;
  });
  const pathD = `M 20,${svgHeight / 2} ` + points.map((p) => `L ${p}`).join(" ");

  return (
    <div className="eq-modal-backdrop animate-fade-in" onClick={(e) => e.target === e.currentTarget && setShowEqualizer(false)}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="Equalizador" className="eq-modal-card glass-panel" onClick={(e) => e.stopPropagation()}>
        {/* Cabeçalho */}
        <div className="eq-header">
          <div className="eq-title-wrap">
            <Sliders size={20} className="text-red-500 mr-2" />
            <div>
              <h3>Equalizador DSP de Alta Precisão</h3>
              <p>Processamento de sinal de áudio em tempo real (Web Audio API)</p>
            </div>
          </div>

          <button 
            className="eq-close-btn"
            onClick={() => setShowEqualizer(false)}
            title="Fechar Equalizador"
          >
            <X size={18} />
          </button>
        </div>

        {/* Curva de Resposta de Frequência SVG */}
        <div className="eq-curve-container">
          <svg className="eq-svg" viewBox={`0 0 ${svgWidth} ${svgHeight}`}>
            {/* Linha central 0dB */}
            <line 
              x1="10" 
              y1={svgHeight / 2} 
              x2={svgWidth - 10} 
              y2={svgHeight / 2} 
              stroke="rgba(255, 255, 255, 0.15)" 
              strokeDasharray="4 4" 
            />
            {/* Linha da curva de equalização */}
            <path 
              d={pathD} 
              fill="none" 
              stroke="#ff0033" 
              strokeWidth="3" 
              strokeLinecap="round" 
              strokeLinejoin="round" 
            />
            {/* Pontos nas bandas */}
            {points.map((pt, i) => {
              const [cx, cy] = pt.split(",");
              return (
                <circle 
                  key={i} 
                  cx={cx} 
                  cy={cy} 
                  r="5" 
                  fill="#ffffff" 
                  stroke="#ff0033" 
                  strokeWidth="2.5" 
                />
              );
            })}
          </svg>
          <div className="eq-db-indicator">
            <span>+12 dB</span>
            <span>0 dB</span>
            <span>-12 dB</span>
          </div>
        </div>

        {/* Sliders das 5 Bandas */}
        <div className="eq-sliders-row">
          {bandLabels.map((band, idx) => (
            <div key={idx} className="eq-band-col">
              <span className="eq-gain-val">
                {eqGains[idx] > 0 ? `+${eqGains[idx]}` : eqGains[idx]} dB
              </span>

              <div className="eq-slider-vertical-wrap">
                <input
                  type="range"
                  min="-12"
                  max="12"
                  step="1"
                  value={eqGains[idx]}
                  onChange={(e) => setSpecificGain(idx, parseFloat(e.target.value))}
                  className="eq-vertical-range"
                />
              </div>

              <span className="eq-freq-label">{band.label}</span>
              <span className="eq-sub-label">{band.sub}</span>
            </div>
          ))}
        </div>

        {/* Seleção de Presets */}
        <div className="eq-presets-section">
          <span className="presets-title">PRESETS RECOMENDADOS:</span>
          <div className="presets-grid">
            {Object.entries(EQUALIZER_PRESETS).map(([key, preset]) => (
              <button
                key={key}
                className={`preset-btn ${eqPreset === key ? "active" : ""}`}
                onClick={() => applyEqualizerPreset(key)}
              >
                {preset.name}
              </button>
            ))}
          </div>
        </div>

        {/* Rodapé / Reset */}
        <div className="eq-footer">
          <button 
            className="eq-reset-btn"
            onClick={() => applyEqualizerPreset("flat")}
          >
            <RotateCcw size={14} className="mr-1.5" />
            <span>Restaurar para Plano</span>
          </button>

          <button 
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
