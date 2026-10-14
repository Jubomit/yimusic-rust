import React from "react";
import { Palette, Plug, RefreshCw, Info } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useUpdate } from "../../context/UpdateContext";
import { ThemeToggle } from "../ThemeToggle";
import { SecurityPanel } from "../SecurityPanel";
import { updateLabel } from "../../utils/updateLabel";

const Row = ({ title, desc, children }) => (
  <div className="st-row">
    <div className="st-row-text">
      <strong>{title}</strong>
      {desc && <span>{desc}</span>}
    </div>
    <div className="st-row-control">{children}</div>
  </div>
);

export const SettingsView = () => {
  const { discordRpcEnabled, setDiscordRpcEnabled } = useAudioPlayer();
  const { version, status, checkForUpdates } = useUpdate();
  const busy = status.state === "disabled" || status.state === "checking" || status.state === "downloading";

  return (
    <div className="settings-view animate-fade-in">
      <div className="section-header">
        <div>
          <span className="section-subtitle">PREFERÊNCIAS DO APP</span>
          <h1 className="section-title">Configurações</h1>
        </div>
      </div>

      <section className="st-card glass-panel">
        <h2 className="st-card-title"><Palette size={16} />Aparência</h2>
        <Row title="Tema" desc="Claro, escuro ou seguir o sistema.">
          <ThemeToggle />
        </Row>
      </section>

      <section className="st-card glass-panel">
        <h2 className="st-card-title"><Plug size={16} />Integrações</h2>
        <Row
          title="Discord Rich Presence"
          desc="Mostrar a faixa atual no seu perfil do Discord. Integração ainda não disponível: a preferência fica salva."
        >
          <label className="st-switch">
            <input
              type="checkbox"
              checked={discordRpcEnabled}
              onChange={(e) => setDiscordRpcEnabled(e.target.checked)}
              aria-label="Discord Rich Presence"
            />
            <span className="st-switch-track" />
          </label>
        </Row>
      </section>

      <section className="st-card glass-panel">
        <SecurityPanel />
      </section>

      <section className="st-card glass-panel">
        <h2 className="st-card-title"><RefreshCw size={16} />Atualizações</h2>
        <Row title={version ? `Versão ${version}` : "Versão"} desc={updateLabel(status)}>
          <button type="button" className="storage-btn" onClick={checkForUpdates} disabled={busy}>
            <RefreshCw size={15} />
            <span>Verificar atualizações</span>
          </button>
        </Row>
      </section>

      <section className="st-card glass-panel">
        <h2 className="st-card-title"><Info size={16} />Sobre</h2>
        <Row title="YiMusic Pro" desc="Player desktop para YouTube Music • por Junior" />
      </section>
    </div>
  );
};
