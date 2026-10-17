import React from "react";
import { Palette, Plug, RefreshCw, Info, Monitor, Radio } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { useUpdate } from "../../context/UpdateContext";
import { ThemeToggle } from "../ThemeToggle";
import { SecurityPanel } from "../SecurityPanel";
import { SleepTimerSetting } from "../SleepTimerSetting";
import { updateLabel } from "../../utils/updateLabel";

const Switch = ({ checked, onChange, label }) => (
  <label className="st-switch">
    <input type="checkbox" checked={checked} onChange={(e) => onChange(e.target.checked)} aria-label={label} />
    <span className="st-switch-track" />
  </label>
);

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
  const { discordRpcEnabled, setDiscordRpcEnabled, autoRadio, setAutoRadio, desktopPrefs, setDesktopPref } = useAudioPlayer();
  const isDesktop = !!window.electronAPI?.desktop;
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
        <h2 className="st-card-title"><Radio size={16} />Reprodução</h2>
        <Row
          title="Continuar com músicas parecidas"
          desc="Quando a fila acaba (repetição desligada), toca faixas relacionadas à última em vez de parar."
        >
          <Switch checked={autoRadio} onChange={setAutoRadio} label="Continuar com músicas parecidas" />
        </Row>
        <Row title="Timer de desligar" desc="Pausa a música depois de um tempo ou no fim da faixa atual. Desligado por padrão e some ao fechar o app.">
          <SleepTimerSetting />
        </Row>
      </section>

      {isDesktop && (
        <section className="st-card glass-panel">
          <h2 className="st-card-title"><Monitor size={16} />Windows</h2>
          <Row
            title="Fechar para a bandeja"
            desc="O X esconde a janela e a música continua. Para sair, use o ícone do YiMusic perto do relógio."
          >
            <Switch checked={desktopPrefs.closeToTray} onChange={(v) => setDesktopPref("closeToTray", v)} label="Fechar para a bandeja" />
          </Row>
          <Row title="Progresso na barra de tarefas" desc="Mostra o andamento da faixa no ícone do YiMusic na barra de tarefas.">
            <Switch
              checked={desktopPrefs.taskbarProgress}
              onChange={(v) => setDesktopPref("taskbarProgress", v)}
              label="Progresso na barra de tarefas"
            />
          </Row>
        </section>
      )}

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
