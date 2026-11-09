import React, { useMemo, useState } from "react";
import { History as HistoryIcon, Trash2, Flame } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ArtistLink, CoverImage, EmptyState } from "./shared";
import { formatPlayedAt, listeningByDay, listeningStreak, totalInRange } from "../../utils/stats";
import { formatDuration } from "../../utils/time";
import { pressable } from "../../utils/a11y";

// Gráfico de escuta (#58): barras por dia em CSS puro (altura % da maior barra),
// com toggle 7/30 dias. Os dados vêm de utils/stats.js (puro, testado).
const RANGES = [
  { days: 7, label: "7 dias" },
  { days: 30, label: "30 dias" }
];

const ListenChart = ({ items }) => {
  const [days, setDays] = useState(7);
  const series = useMemo(() => listeningByDay(items, days), [items, days]);
  const total = totalInRange(series);
  const max = Math.max(1, ...series.map((d) => d.count));

  return (
    <div className="history-chart">
      <div className="history-chart-head">
        <span className="history-chart-total">
          {total} {total === 1 ? "faixa ouvida" : "faixas ouvidas"} nos últimos {days} dias
        </span>
        <div className="history-chart-toggle" role="group" aria-label="Período do gráfico">
          {RANGES.map((r) => (
            <button
              key={r.days}
              type="button"
              className={days === r.days ? "active" : ""}
              onClick={() => setDays(r.days)}
              aria-pressed={days === r.days}
            >
              {r.label}
            </button>
          ))}
        </div>
      </div>
      <div
        className="history-chart-bars"
        role="img"
        aria-label={`Faixas ouvidas por dia nos últimos ${days} dias: total de ${total}.`}
      >
        {series.map((d, i) => (
          <div
            key={d.key}
            className="history-chart-col"
            title={`${d.label}: ${d.count} ${d.count === 1 ? "faixa" : "faixas"}`}
          >
            <div className="history-chart-track" aria-hidden="true">
              <div
                className="history-chart-bar"
                data-empty={d.count === 0 || undefined}
                style={{ height: `${Math.round((d.count / max) * 100)}%` }}
              />
            </div>
            {/* 30 dias não cabem com rótulo em todas as colunas: mostra a cada 5 e no fim */}
            {(days === 7 || i % 5 === 0 || i === series.length - 1) && (
              <span className="history-chart-label" aria-hidden="true">
                {d.label}
              </span>
            )}
          </div>
        ))}
      </div>
    </div>
  );
};

// Linha do histórico: clique toca a faixa (com o resto do histórico como fila),
// botão da direita remove só aquele registro (#56)
const HistoryRow = ({ item, index, onPlay, onRemove }) => (
  <div className="top-track-row" {...pressable(() => onPlay(item))}>
    <span className="rank-num">{index + 1}</span>
    <CoverImage src={item.cover} alt={item.title} className="track-row-thumb" />
    <div className="track-row-meta">
      <span className="track-row-title">
        <span className="track-row-title-text">{item.title}</span>
      </span>
      <ArtistLink track={item} className="track-row-artist" />
    </div>
    <span className="history-row-when">{formatPlayedAt(item.playedAt)}</span>
    <span className="track-row-plays">{formatDuration(item.duration)}</span>
    <span className="track-row-actions">
      <button
        className="track-row-like-btn"
        title="Remover do histórico"
        aria-label={`Remover ${item.title} do histórico`}
        onClick={(e) => {
          e.stopPropagation();
          onRemove(item.id);
        }}
      >
        <Trash2 size={16} />
      </button>
    </span>
  </div>
);

export const HistoryView = () => {
  const { history, clearHistory, removeFromHistory, playTrack } = useAudioPlayer();
  // Confirmação em 2 etapas do "Limpar histórico" (mesmo padrão do "Limpar tudo" dos Downloads)
  const [confirmClear, setConfirmClear] = useState(false);

  // Mais recente primeiro (itens sem playedAt, de antes do recurso, ficam no fim)
  const ordered = useMemo(() => [...history].sort((a, b) => (b.playedAt || 0) - (a.playedAt || 0)), [history]);
  // #60 Streak: dias seguidos com pelo menos 1 faixa (terminando hoje ou ontem)
  const streak = useMemo(() => listeningStreak(history), [history]);

  const handleClear = () => {
    clearHistory();
    setConfirmClear(false);
  };

  return (
    <div className="history-view animate-fade-in">
      <div className="playlist-detail-hero">
        <div className="detail-cover-box history-box">
          <HistoryIcon size={80} strokeWidth={1.8} />
        </div>
        <div className="detail-meta">
          <span className="detail-type">HISTÓRICO LOCAL DE REPRODUÇÃO</span>
          <h1 className="detail-title">Histórico</h1>
          <p className="detail-desc">
            As últimas músicas que você ouviu neste computador (até 100 faixas, salvas só aqui).
          </p>
          <div className="detail-stats">
            <span>
              Você • {history.length} {history.length === 1 ? "faixa" : "faixas"}
            </span>
            {streak > 0 && (
              <span className="history-streak" title="Dias seguidos com pelo menos 1 música ouvida">
                <Flame size={14} aria-hidden="true" />
                {streak} {streak === 1 ? "dia" : "dias"}
              </span>
            )}
          </div>

          {history.length > 0 && (
            <div className="detail-actions-row">
              <button
                type="button"
                className="hero-shuffle-btn"
                onClick={() => setConfirmClear((v) => !v)}
              >
                <Trash2 size={16} />
                <span>Limpar histórico</span>
              </button>
            </div>
          )}

          {confirmClear && history.length > 0 && (
            <div className="detail-dedupe-confirm" role="alert">
              <span>Apagar todas as {history.length} faixas do histórico deste computador?</span>
              <button type="button" className="am-btn" onClick={() => setConfirmClear(false)}>
                Cancelar
              </button>
              <button type="button" className="am-btn am-btn-danger-solid" onClick={handleClear}>
                Apagar histórico
              </button>
            </div>
          )}
        </div>
      </div>

      <div className="tracks-table-container">
        {history.length === 0 ? (
          <EmptyState
            icon={HistoryIcon}
            title="Nenhuma música no histórico ainda"
            text="Toque uma música e ela aparece aqui com o dia e a hora em que foi ouvida."
          />
        ) : (
          <>
            <ListenChart items={history} />
            <div className="top-tracks-table">
              <div className="tracks-table-header">
                <span className="th-num">#</span>
                <span className="th-cover"></span>
                <span className="th-title">TÍTULO</span>
                <span className="th-album">OUVIDA EM</span>
                <span className="th-time"></span>
                <span className="th-action"></span>
              </div>
              {ordered.map((item, idx) => (
                <HistoryRow
                  key={item.id}
                  item={item}
                  index={idx}
                  onPlay={(track) => playTrack(track, ordered)}
                  onRemove={removeFromHistory}
                />
              ))}
            </div>
          </>
        )}
      </div>
    </div>
  );
};
