import React, { useState } from "react";
import { CheckCircle2, ExternalLink, Clipboard, Trash2, RefreshCw, Sparkles, Lock } from "lucide-react";
import { isAccountValid } from "../context/AudioPlayerContext";

// Importação manual de sessão por cookies (modo avançado / desenvolvedor)
export const CookieImportForm = ({
  isElectron,
  hasDevCookieMethod,
  isLoading,
  loadingStep,
  setIsLoading,
  setLoadingStep,
  setLoginError,
  connectAccount
}) => {
  const [cookieInput, setCookieInput] = useState("");
  const [pasteSuccess, setPasteSuccess] = useState(false);

  const hasValidTokenFormat =
    cookieInput.includes("SAPISID") || cookieInput.includes("SID") || cookieInput.includes("__Secure-3PAPISID");

  const openYouTubeMusic = () => {
    const url = "https://music.youtube.com";
    if (isElectron && window.electronAPI?.openExternal) {
      window.electronAPI.openExternal(url);
    } else {
      window.open(url, "_blank");
    }
  };

  const handlePaste = async () => {
    try {
      const text = await navigator.clipboard.readText();
      if (text && text.trim()) {
        setCookieInput(text.trim());
        setLoginError("");
        setPasteSuccess(true);
        setTimeout(() => setPasteSuccess(false), 2000);
      }
    } catch {
      setLoginError("Não foi possível ler a área de transferência. Use Ctrl+V no campo.");
    }
  };

  const handleSubmit = async (e) => {
    if (e) e.preventDefault();

    const trimmed = cookieInput.trim();
    if (!trimmed) {
      setLoginError("Por favor, cole os cookies de autenticação do YouTube Music.");
      return;
    }

    if (!hasValidTokenFormat && trimmed.length < 20) {
      setLoginError("O cookie informado parece incompleto. Ele deve conter os tokens SAPISID ou SID.");
      return;
    }

    setIsLoading(true);
    setLoginError("");
    setLoadingStep("Validando credenciais com o cofre de segurança...");

    if (isElectron && hasDevCookieMethod) {
      try {
        const result = await window.electronAPI.devLoginWithCookie(trimmed);
        if (result?.success && result?.account && isAccountValid(result.account)) {
          setLoadingStep("Autenticado! Sincronizando...");
          setTimeout(() => connectAccount(result.account), 500);
        } else if (result?.error) {
          setLoginError(result.error);
        }
      } catch (err) {
        setLoginError("Erro na importação: " + err.message);
      } finally {
        setIsLoading(false);
        setLoadingStep("");
      }
      return;
    }

    // Modo Web (simulado)
    setTimeout(() => {
      setIsLoading(false);
      setLoadingStep("");
      connectAccount({
        isConnected: true,
        name: "Sua Conta Google",
        email: "conta.conectada@youtube.com",
        avatar: "https://images.unsplash.com/photo-1535713875002-d1d0cf377fde?w=160&auto=format&fit=crop&q=80",
        isPremium: true,
        channelId: `UC_cookie_auth_${Date.now()}`,
        syncedPlaylists: 12,
        syncedLikes: 142,
        lastSync: "Agora mesmo"
      });
    }, 900);
  };

  const fillDemo = () => {
    setCookieInput("SAPISID=demo_cookie_sapisid_token; SID=demo_cookie_sid_token; __Secure-3PAPISID=demo_3papisid_token; LOGIN_INFO=demo_session_info");
    setLoginError("");
  };

  return (
    <div className="lg-advanced-body animate-fade-in">
      <ol className="lg-cookie-steps">
        <li>
          Abra o{" "}
          <button type="button" className="lg-link-btn" onClick={openYouTubeMusic}>
            music.youtube.com <ExternalLink size={12} />
          </button>{" "}
          já logado.
        </li>
        <li>Abra o DevTools (<kbd>F12</kbd>) → aba <strong>Rede</strong> e recarregue (<kbd>F5</kbd>).</li>
        <li>Copie o cabeçalho <code>Cookie:</code> de qualquer requisição.</li>
      </ol>

      <form onSubmit={handleSubmit} className="lg-cookie-form">
        <div className="lg-cookie-toolbar">
          <label htmlFor="lg-cookie-input">Linha de cookies</label>
          <div className="lg-cookie-tools">
            {hasValidTokenFormat && (
              <span className="lg-token-ok">
                <CheckCircle2 size={13} /> Tokens detectados
              </span>
            )}
            {navigator?.clipboard && (
              <button type="button" className="lg-mini-btn" onClick={handlePaste} disabled={isLoading}>
                <Clipboard size={13} /> {pasteSuccess ? "Colado!" : "Colar"}
              </button>
            )}
            {cookieInput && (
              <button
                type="button"
                className="lg-mini-btn"
                onClick={() => { setCookieInput(""); setLoginError(""); }}
                disabled={isLoading}
              >
                <Trash2 size={13} /> Limpar
              </button>
            )}
          </div>
        </div>

        <textarea
          id="lg-cookie-input"
          rows={3}
          placeholder="SAPISID=...; __Secure-3PAPISID=...; SID=..."
          value={cookieInput}
          onChange={(e) => {
            setCookieInput(e.target.value);
            setLoginError("");
          }}
          className="lg-textarea custom-scrollbar"
          disabled={isLoading}
        />

        <button type="submit" className="lg-secondary-btn" disabled={isLoading || !cookieInput.trim()}>
          {isLoading ? (
            <>
              <RefreshCw size={15} className="animate-spin" />
              <span>{loadingStep || "Validando..."}</span>
            </>
          ) : (
            <>
              <Lock size={15} />
              <span>Importar sessão</span>
            </>
          )}
        </button>

        {!isElectron && (
          <button type="button" className="lg-link-btn lg-demo" onClick={fillDemo} disabled={isLoading}>
            <Sparkles size={13} /> Preencher cookie simulado (modo web)
          </button>
        )}
      </form>
    </div>
  );
};
