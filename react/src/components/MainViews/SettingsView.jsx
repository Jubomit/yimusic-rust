import React, { useEffect, useState } from "react";
import { Palette, Info, Monitor, Radio, Download } from "lucide-react";
import { useAudioPlayer } from "../../context/AudioPlayerContext";
import { ThemeToggle } from "../ThemeToggle";
import { SecurityPanel } from "../SecurityPanel";
import { SleepTimerSetting } from "../SleepTimerSetting";
// #67: item de inicialização do Windows (registro) e #78: notificação nativa de faixa
import { getLoginItem, setLoginItem } from "../../services/desktop";
// #53: cota de espaço dos downloads em GB (0 = ilimitado)
import { downloads } from "../../services/downloads";
import { loadQuotaGB, saveQuotaGB } from "../../context/player/storage";

const Switch = ({ checked, onChange, label, disabled = false }) => (
  <label className="st-switch">
    <input
      type="checkbox"
      checked={checked}
      onChange={(e) => onChange(e.target.checked)}
      disabled={disabled}
      aria-label={label}
    />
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

// #53: opções da cota de downloads (0 = ilimitado, igual ao padrão do motor)
const QUOTA_OPTIONS = [10, 20, 50, 100, 0];

export const SettingsView = () => {
  const {
    autoRadio,
    setAutoRadio,
    normalizeVolume,
    setNormalizeVolume,
    desktopPrefs,
    setDesktopPref,
    // #59: pausar o histórico de reprodução (flag já persistida em ytm_player_prefs)
    historyEnabled,
    setHistoryEnabled,
    // #10: compressor de áudio (DynamicsCompressorNode na janela oculta)
    compressorEnabled,
    setCompressorEnabled
  } = useAudioPlayer();
  const isDesktop = !!window.electronAPI?.desktop;
  const [version, setVersion] = useState("");
  // #67: o registro do Windows é a fonte da verdade; as prefs locais são só o espelho para o render
  const [loginSupported, setLoginSupported] = useState(true);
  // #53: cota atual (do localStorage; o main recebe no boot e a cada mudança)
  const [quotaGB, setQuotaGBState] = useState(loadQuotaGB);

  useEffect(() => {
    let alive = true;
    window.electronAPI
      ?.getAppVersion?.()
      .then((r) => alive && setVersion(typeof r?.version === "string" ? r.version : ""))
      .catch(() => {});
    // #67: espelha o estado real do registro nas prefs (o usuário pode ter desligado fora do app)
    getLoginItem().then((s) => {
      if (!alive) return;
      setLoginSupported(s.supported);
      setDesktopPref("startWithWindows", s.enabled);
      setDesktopPref("startMinimized", s.enabled && s.minimized);
    });
    return () => {
      alive = false;
    };
    // Roda uma vez: o estado do registro não acompanha o render (setDesktopPref é estável)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // #67: grava o item de login e espelha o estado real devolvido pelo main
  const handleStartWithWindows = async (enabled) => {
    const s = await setLoginItem(enabled, desktopPrefs.startMinimized);
    if (s.supported) {
      setDesktopPref("startWithWindows", s.enabled);
      setDesktopPref("startMinimized", s.enabled && s.minimized);
    }
  };

  // #67: só chamado com "Iniciar com o Windows" ligado (o main grava o argumento no registro)
  const handleStartMinimized = async (minimized) => {
    const s = await setLoginItem(true, minimized);
    if (s.supported) setDesktopPref("startMinimized", s.enabled && s.minimized);
  };

  // #53: aplica no main na hora e persiste (o boot reaplica o valor salvo)
  const handleQuotaChange = (value) => {
    const gb = Number(value);
    if (!Number.isFinite(gb) || gb < 0) return;
    setQuotaGBState(gb);
    saveQuotaGB(gb);
    downloads.setQuota(gb).catch(() => {});
  };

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
        <Row
          title="Normalizar volume"
          desc="Abaixa as faixas gravadas mais altas para todas soarem parecidas (alvo de -14 LKFS). Não aumenta as baixas."
        >
          <Switch checked={normalizeVolume} onChange={setNormalizeVolume} label="Normalizar volume" />
        </Row>
        <Row
          title="Compressor de áudio"
          desc="Achata os picos e levanta o volume das partes baixas (útil quando o álbum varia muito de volume)."
        >
          <Switch checked={compressorEnabled} onChange={setCompressorEnabled} label="Compressor de áudio" />
        </Row>
        <Row title="Timer de desligar" desc="Pausa a música depois de um tempo ou no fim da faixa atual. Desligado por padrão e some ao fechar o app.">
          <SleepTimerSetting />
        </Row>
        <Row
          title="Pausar histórico de reprodução"
          desc="Para de registrar o que você ouve no app (o histórico já salvo é mantido)."
        >
          {/* Ligado = histórico PAUSADO (historyEnabled é o inverso) */}
          <Switch checked={!historyEnabled} onChange={(paused) => setHistoryEnabled(!paused)} label="Pausar histórico de reprodução" />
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
          {loginSupported && (
            <>
              <Row
                title="Iniciar com o Windows"
                desc="Liga o YiMusic sozinho quando o Windows inicia (registro do Windows)."
              >
                <Switch
                  checked={desktopPrefs.startWithWindows}
                  onChange={handleStartWithWindows}
                  label="Iniciar com o Windows"
                />
              </Row>
              <Row
                title="Iniciar minimizado"
                desc="Ao iniciar com o Windows, abre direto minimizado na barra de tarefas."
              >
                <Switch
                  checked={desktopPrefs.startMinimized}
                  onChange={handleStartMinimized}
                  disabled={!desktopPrefs.startWithWindows}
                  label="Iniciar minimizado"
                />
              </Row>
            </>
          )}
          <Row
            title="Notificar faixas novas"
            desc="Aviso do Windows com o nome da faixa quando a janela não está em foco. Desligado por padrão."
          >
            <Switch
              checked={desktopPrefs.desktopNotifications}
              onChange={(v) => setDesktopPref("desktopNotifications", v)}
              label="Notificar faixas novas"
            />
          </Row>
        </section>
      )}

      {isDesktop && (
        <section className="st-card glass-panel">
          <h2 className="st-card-title"><Download size={16} />Downloads</h2>
          <Row
            title="Limite de espaço (GB)"
            desc="Ao passar do limite, as faixas mais antigas são removidas para caber as novas. A faixa tocando offline nunca sai."
          >
            <select
              className="st-select"
              value={quotaGB}
              onChange={(e) => handleQuotaChange(e.target.value)}
              aria-label="Limite de espaço dos downloads em GB"
            >
              {QUOTA_OPTIONS.map((gb) => (
                <option key={gb} value={gb}>{gb === 0 ? "Ilimitado" : `${gb} GB`}</option>
              ))}
            </select>
          </Row>
        </section>
      )}

      <section className="st-card glass-panel">
        <SecurityPanel />
      </section>

      <section className="st-card glass-panel">
        <h2 className="st-card-title"><Info size={16} />Sobre</h2>
        <Row
          title={version ? `YiMusic Pro v${version}` : "YiMusic Pro"}
          desc="Player desktop para YouTube Music • por Junior"
        />
      </section>
    </div>
  );
};
