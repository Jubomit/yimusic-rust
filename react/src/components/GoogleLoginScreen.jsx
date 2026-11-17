import React, { useState, useEffect } from "react";
import {
  Play,
  Lock,
  AlertCircle,
  Info,
  ExternalLink,
  Clipboard,
  Check,
  RefreshCw,
  KeyRound,
  ChevronDown
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { isAccountValid } from "../utils/account";
import { CookieImportForm } from "./CookieImportForm";
import { ThemeToggle } from "./ThemeToggle";
import "./GoogleLoginScreen.css";

const GoogleLogo = ({ size = 22 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
    <path fill="#EA4335" d="M12 5c1.6 0 3 .6 4.1 1.7l3.1-3.1C17.3 1.8 14.8 1 12 1 7.5 1 3.7 3.6 1.9 7.3l3.7 2.9C6.5 7.4 9 5 12 5z"/>
    <path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.6h6.5c-.3 1.5-1.1 2.8-2.4 3.7l3.7 2.9c2.2-2 3.7-5 3.7-8.9z"/>
    <path fill="#FBBC05" d="M5.6 14.8c-.2-.7-.4-1.5-.4-2.3s.2-1.6.4-2.3L1.9 7.3C.7 9.7 0 12.3 0 15.1c0 2.8.7 5.4 1.9 7.8l3.7-2.9z"/>
    <path fill="#34A853" d="M12 23.5c3.2 0 6-1.1 8-3l-3.7-2.9c-1.1.7-2.5 1.2-4.3 1.2-3 0-5.5-2.4-6.4-5.2L1.9 16.5C3.7 20.2 7.5 23.5 12 23.5z"/>
  </svg>
);

export const GoogleLoginScreen = () => {
  const { connectAccount, sessionNotice, setSessionNotice } = useAudioPlayer();

  const [isLoading, setIsLoading] = useState(false);
  const [loadingStep, setLoadingStep] = useState("");
  const [loginError, setLoginError] = useState("");

  // Fluxo Google Device Code: { userCode, verificationUrl, expiresIn }
  const [deviceAuthData, setDeviceAuthData] = useState(null);
  const [codeCopied, setCodeCopied] = useState(false);

  const [showAdvancedMode, setShowAdvancedMode] = useState(false);
  const [browserLoginActive, setBrowserLoginActive] = useState(false);

  const isElectron = typeof window !== "undefined" && !!window.electronAPI?.isElectron;
  const canImportCookie =
    typeof window !== "undefined" &&
    (typeof window.electronAPI?.importCookie === "function" ||
      typeof window.electronAPI?.devLoginWithCookie === "function");

  // Eventos do Device Code vindos do processo principal
  useEffect(() => {
    if (!isElectron || !window.electronAPI) return;

    const unDeviceCode = window.electronAPI.onDeviceCode?.((data) => {
      setDeviceAuthData(data);
      setIsLoading(false);
      setLoadingStep("");
    });

    const unDeviceSuccess = window.electronAPI.onDeviceLoginSuccess?.((account) => {
      setDeviceAuthData(null);
      setIsLoading(true);
      setLoadingStep("Autorização confirmada! Sincronizando biblioteca...");
      setTimeout(() => {
        connectAccount(account);
        setIsLoading(false);
      }, 500);
    });

    const unDeviceError = window.electronAPI.onDeviceLoginError?.((err) => {
      setDeviceAuthData(null);
      setIsLoading(false);
      setLoginError(err || "Erro na autorização do dispositivo.");
    });

    return () => {
      if (unDeviceCode) unDeviceCode();
      if (unDeviceSuccess) unDeviceSuccess();
      if (unDeviceError) unDeviceError();
    };
  }, [isElectron, connectAccount]);

  const handleCancelDeviceAuth = async () => {
    if (isElectron && window.electronAPI?.cancelDeviceLogin) {
      try {
        await window.electronAPI.cancelDeviceLogin();
      } catch {}
    }
    setDeviceAuthData(null);
    setIsLoading(false);
    setLoadingStep("");
  };

  const handleCopyCode = async () => {
    if (!deviceAuthData?.userCode) return;
    let copied = false;
    try {
      await navigator.clipboard.writeText(deviceAuthData.userCode);
      copied = true;
    } catch {
      // Sem permissão da área de transferência: tenta o caminho antigo
      try {
        const field = document.createElement("textarea");
        field.value = deviceAuthData.userCode;
        field.setAttribute("readonly", "");
        field.style.position = "fixed";
        field.style.opacity = "0";
        document.body.appendChild(field);
        field.select();
        copied = document.execCommand("copy");
        field.remove();
      } catch {
        /* sem como copiar: o código continua visível na tela */
      }
    }
    if (copied) {
      setCodeCopied(true);
      setTimeout(() => setCodeCopied(false), 2500);
    }
  };

  const handleOpenAuthUrl = () => {
    const url = deviceAuthData?.verificationUrl || "https://www.google.com/device";
    if (isElectron && window.electronAPI?.openExternal) {
      window.electronAPI.openExternal(url);
    } else {
      window.open(url, "_blank");
    }
  };

  // Login principal: abre o navegador padrão (Chromium) e captura os cookies via CDP.
  // Libera biblioteca e curtidas sem copiar/colar do DevTools.
  const handleBrowserLogin = async () => {
    setIsLoading(true);
    setLoginError("");
    setDeviceAuthData(null);
    if (sessionNotice && setSessionNotice) setSessionNotice("");

    if (!isElectron || !window.electronAPI?.loginGoogleBrowser) {
      setIsLoading(false);
      setLoginError("O login pelo navegador só está disponível no app desktop.");
      return;
    }

    setBrowserLoginActive(true);
    setLoadingStep("Aguardando login no navegador...");
    const unProgress = window.electronAPI.onBrowserLoginProgress?.(setLoadingStep);
    try {
      const result = await window.electronAPI.loginGoogleBrowser();
      if (result?.success && result?.account && isAccountValid(result.account)) {
        setLoadingStep("Sessão autenticada! Sincronizando biblioteca...");
        setTimeout(() => connectAccount(result.account), 400);
        return;
      }
      if (!result?.cancelled && result?.error) {
        setLoginError(result.error);
        // Sem navegador compatível ou falha ao abrir: mostra a importação de cookies como saída
        if (result?.reason === "no-browser" || result?.reason === "launch-failed") setShowAdvancedMode(true);
      } else if (result?.success) {
        setLoginError("O Google confirmou o login, mas o perfil recebido é inválido. Tente de novo.");
      }
    } catch (err) {
      setLoginError(err?.message || "Não foi possível comunicar com o serviço de autenticação.");
    } finally {
      unProgress?.();
      setIsLoading(false);
      setLoadingStep("");
      setBrowserLoginActive(false);
    }
  };

  const handleCancelBrowserLogin = async () => {
    if (isElectron && window.electronAPI?.cancelBrowserLogin) {
      try {
        await window.electronAPI.cancelBrowserLogin();
      } catch {}
    }
  };

  // Alternativa: código em google.com/device (busca e reprodução; sem biblioteca/curtidas da conta)
  const handleDeviceLogin = async () => {
    setIsLoading(true);
    setLoginError("");
    setDeviceAuthData(null);
    if (sessionNotice && setSessionNotice) setSessionNotice("");

    // [DESKTOP - ELECTRON]
    if (isElectron && window.electronAPI?.startDeviceLogin) {
      setLoadingStep("Iniciando conexão segura...");
      try {
        const result = await window.electronAPI.startDeviceLogin();

        if (result?.success && result?.account && isAccountValid(result.account)) {
          setLoadingStep("Sessão autenticada! Sincronizando biblioteca...");
          setTimeout(() => {
            connectAccount(result.account);
          }, 400);
        } else if (result?.cancelled) {
          setDeviceAuthData(null);
          setLoadingStep("");
        } else if (result?.error) {
          setDeviceAuthData(null);
          setLoginError(result.error);
        }
      } catch (err) {
        const errorMsg = err?.message || "Não foi possível comunicar com o serviço de autenticação.";
        console.warn("[Auth] Comunicação com Electron:", errorMsg);
        setLoginError(errorMsg);
      } finally {
        setIsLoading(false);
        setLoadingStep("");
      }
      return;
    }

    // [WEB - DESENVOLVIMENTO] simula recepção de código
    setLoadingStep("Iniciando conexão...");
    setTimeout(() => {
      setDeviceAuthData({
        userCode: "YTMU-2026",
        verificationUrl: "https://www.google.com/device",
        expiresIn: 1800
      });
      setIsLoading(false);
      setLoadingStep("");
    }, 600);
  };

  return (
    <div className="google-login-viewport">
      <ThemeToggle className="theme-toggle-corner" />
      <div className="lg-bg" aria-hidden="true">
        <div className="lg-orb lg-orb-a"></div>
        <div className="lg-orb lg-orb-b"></div>
      </div>

      <main className="lg-card animate-fade-in">
        <div className="lg-brand">
          <div className="lg-logo">
            <Play size={26} fill="currentColor" strokeWidth={0} />
          </div>
          <h1>YiMusic</h1>
          <p>Seu YouTube Music, no desktop.</p>
        </div>

        {sessionNotice && (
          <div className="lg-alert warn animate-slide-down" role="status">
            <Info size={17} />
            <span>{sessionNotice}</span>
          </div>
        )}

        {loginError && (
          <div className="lg-alert error animate-slide-down" role="alert">
            <AlertCircle size={17} />
            <span>{loginError}</span>
          </div>
        )}

        {deviceAuthData ? (
          <section className="lg-device animate-fade-in" id="device-auth-active-card">
            <p className="lg-device-text">
              Abrimos <strong>google.com/device</strong> no seu navegador. Digite este código e clique em <strong>Permitir</strong>:
            </p>

            <div className="lg-code-box">
              <span className="lg-code" id="device-auth-code">{deviceAuthData.userCode}</span>
              <button
                type="button"
                className={`lg-copy-btn ${codeCopied ? "copied" : ""}`}
                onClick={handleCopyCode}
                id="btn-copy-device-code"
              >
                {codeCopied ? <Check size={15} /> : <Clipboard size={15} />}
                <span>{codeCopied ? "Copiado" : "Copiar"}</span>
              </button>
            </div>

            <div className="lg-waiting">
              <span className="lg-dot"></span>
              Aguardando autorização...
            </div>

            <div className="lg-device-actions">
              <button type="button" className="lg-secondary-btn" onClick={handleOpenAuthUrl}>
                <ExternalLink size={15} />
                <span>Abrir navegador</span>
              </button>
              <button type="button" className="lg-ghost-btn" onClick={handleCancelDeviceAuth}>
                Cancelar
              </button>
            </div>
          </section>
        ) : (
          <button
            type="button"
            className="google-btn-official"
            onClick={handleBrowserLogin}
            disabled={isLoading}
            id="btn-google-login-native"
          >
            {isLoading ? <RefreshCw size={20} className="animate-spin" /> : <GoogleLogo />}
            <span>{isLoading ? (loadingStep || "Autenticando...") : "Entrar com o Google"}</span>
          </button>
        )}

        {browserLoginActive && (
          <>
            <p className="lg-security">
              <Info size={16} aria-hidden="true" />
              <span>Faça login na janela do navegador. O app continua sozinho quando detectar a sessão.</span>
            </p>
            <button type="button" className="lg-ghost-btn" onClick={handleCancelBrowserLogin} id="btn-cancel-browser-login">
              Cancelar login no navegador
            </button>
          </>
        )}

        {!deviceAuthData && !isLoading && isElectron && (
          <button type="button" className="lg-ghost-btn" onClick={handleDeviceLogin} id="btn-google-login-device">
            Entrar com código — só busca e reprodução
          </button>
        )}

        <p className="lg-security">
          <Lock size={16} aria-hidden="true" />
          <span>O login acontece no seu navegador. Sessão criptografada neste computador.</span>
        </p>

        {(!isElectron || canImportCookie) && !deviceAuthData && (
          <div className="lg-advanced">
            <button
              type="button"
              className={`lg-advanced-toggle ${showAdvancedMode ? "open" : ""}`}
              onClick={() => setShowAdvancedMode((v) => !v)}
              aria-expanded={showAdvancedMode}
            >
              <KeyRound size={13} />
              <span>Opções avançadas</span>
              <ChevronDown size={14} />
            </button>

            {showAdvancedMode && (
              <CookieImportForm
                isElectron={isElectron}
                canImportCookie={canImportCookie}
                isLoading={isLoading}
                loadingStep={loadingStep}
                setIsLoading={setIsLoading}
                setLoadingStep={setLoadingStep}
                setLoginError={setLoginError}
                connectAccount={connectAccount}
              />
            )}
          </div>
        )}
      </main>

      <footer className="lg-footer">YiMusic • por Junior</footer>
    </div>
  );
};
