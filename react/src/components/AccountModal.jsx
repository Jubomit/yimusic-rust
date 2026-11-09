import React, { useState, useEffect } from "react";
import { 
  X, 
  Crown, 
  RefreshCw, 
  LogOut, 
  ShieldCheck, 
  ListMusic, 
  Heart, 
  Clock, 
  ShieldAlert, 
  Trash2, 
  AlertTriangle, 
  ArrowRight 
} from "lucide-react";
import { useAudioPlayer } from "../context/AudioPlayerContext";
import { isAccountValid } from "../utils/account";
import Avatar from "./Avatar";
import "./AccountModal.css";
import { useSecurity } from "../context/SecurityContext";
import { useModalA11y } from "../hooks/useModalA11y";
import { useToast } from "../context/ToastContext";

const GoogleLogo = ({ size = 24 }) => (
  <svg width={size} height={size} viewBox="0 0 24 24">
    <path fill="#EA4335" d="M12 5c1.6 0 3 .6 4.1 1.7l3.1-3.1C17.3 1.8 14.8 1 12 1 7.5 1 3.7 3.6 1.9 7.3l3.7 2.9C6.5 7.4 9 5 12 5z"/>
    <path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.6h6.5c-.3 1.5-1.1 2.8-2.4 3.7l3.7 2.9c2.2-2 3.7-5 3.7-8.9z"/>
    <path fill="#FBBC05" d="M5.6 14.8c-.2-.7-.4-1.5-.4-2.3s.2-1.6.4-2.3L1.9 7.3C.7 9.7 0 12.3 0 15.1c0 2.8.7 5.4 1.9 7.8l3.7-2.9z"/>
    <path fill="#34A853" d="M12 23.5c3.2 0 6-1.1 8-3l-3.7-2.9c-1.1.7-2.5 1.2-4.3 1.2-3 0-5.5-2.4-6.4-5.2L1.9 16.5C3.7 20.2 7.5 23.5 12 23.5z"/>
  </svg>
);

export const AccountModal = () => {
  const { 
    showAccountModal, 
    setShowAccountModal, 
    userAccount, 
    connectAccount,
    disconnectAccount,
    clearLocalUserData,
    syncLibrary,
    isSyncingLibrary
  } = useAudioPlayer();

  const security = useSecurity();
  const { showToast } = useToast();
  const [cookieInput, setCookieInput] = useState("");
  const [cookieError, setCookieError] = useState("");
  const [isSimulatingLogin, setIsSimulatingLogin] = useState(false);
  const [securityStatus, setSecurityStatus] = useState(null);
  const [confirmPanic, setConfirmPanic] = useState(false);
  const [isPurging, setIsPurging] = useState(false);

  const isElectron = typeof window !== "undefined" && !!window.electronAPI?.isElectron;
  const hasDevCookieMethod = typeof window !== "undefined" && typeof window.electronAPI?.devLoginWithCookie === "function";

  // A confirmação da purga de pânico não pode ficar armada para a próxima abertura do modal
  useEffect(() => {
    if (!showAccountModal) setConfirmPanic(false);
  }, [showAccountModal]);

  // Carrega status de segurança do cofre ao abrir o modal
  useEffect(() => {
    if (showAccountModal && isElectron && window.electronAPI?.getSecurityStatus) {
      window.electronAPI.getSecurityStatus()
        .then((status) => setSecurityStatus(status))
        .catch((err) => console.warn("Aviso ao obter status de segurança:", err));
    }
  }, [showAccountModal, isElectron]);

  // Login com Google via Janela Nativa Segura (Sandbox)
  const handleGoogleLogin = async () => {
    setIsSimulatingLogin(true);
    setCookieError("");

    if (isElectron && window.electronAPI?.loginGoogle) {
      try {
        const result = await window.electronAPI.loginGoogle();
        if (result?.success && result?.account && isAccountValid(result.account)) {
          connectAccount(result.account);
          setShowAccountModal(false);
        } else if (result?.cancelled) {
          // Janela fechada pelo usuário
        } else if (result?.error) {
          setCookieError(result.error);
        }
      } catch (err) {
        const errorMsg = err?.message || (typeof err === "string" ? err : "Janela de login fechada ou não foi possível comunicar com o Electron.");
        console.warn("[Auth] Comunicação com Electron no modal:", errorMsg);
        setCookieError(errorMsg);
      } finally {
        setIsSimulatingLogin(false);
      }
      return;
    }

    // Modo Web Dev
    setTimeout(() => {
      setIsSimulatingLogin(false);
      connectAccount({
        isConnected: true,
        name: "Usuário Google (Web Dev)",
        email: "usuario.google@gmail.com",
        avatar: "",
        isPremium: true,
        channelId: "UC_ytm_web_session",
        syncedPlaylists: 10,
        syncedLikes: 140,
        lastSync: "Agora mesmo"
      });
      setShowAccountModal(false);
    }, 1000);
  };

  const handleLogout = async () => {
    if (isElectron && window.electronAPI?.logout) {
      try {
        const res = await window.electronAPI.logout();
        // Cofre não removido (arquivo travado): não finge que deslogou, senão a sessão volta no próximo boot
        if (res && res.success === false) {
          showToast("Não foi possível apagar a sessão salva. Tente de novo.", "error");
          return;
        }
      } catch (e) {
        console.warn("Aviso ao deslogar no Electron:", e);
      }
    }
    clearLocalUserData();
    disconnectAccount();
    setShowAccountModal(false);
  };

  // Purga de Emergência (Panic Purge): sobrescreve o cofre com zeros e limpa todos os dados
  const handlePanicPurge = async () => {
    setIsPurging(true);
    let purgeFailed = false;
    try {
      if (isElectron && window.electronAPI?.panicPurge) {
        const res = await window.electronAPI.panicPurge();
        purgeFailed = res?.success === false;
      }
    } catch (e) {
      console.error("Erro na purga de credenciais:", e);
      purgeFailed = true;
    } finally {
      setIsPurging(false);
      setConfirmPanic(false);
      // Os dados locais são apagados de qualquer forma; só o aviso muda se o cofre resistiu
      clearLocalUserData();
      disconnectAccount();
      setShowAccountModal(false);
      security.refresh(); // o pânico também apaga o PIN e as preferências
      if (purgeFailed) showToast("A purga não conseguiu apagar o cofre. Feche o app e apague vault.enc manualmente.", "error");
    }
  };

  const handleSync = () => syncLibrary();

  // Login via Cookies (Apenas modo dev ou web)
  const handleConnectWithCookie = async (e) => {
    if (e) e.preventDefault();
    const trimmed = cookieInput.trim();
    if (!trimmed) {
      setCookieError("Por favor, cole os cookies da sua sessão do YouTube Music.");
      return;
    }

    setCookieError("");
    setIsSimulatingLogin(true);

    if (isElectron && hasDevCookieMethod) {
      try {
        const res = await window.electronAPI.devLoginWithCookie(trimmed);
        if (res?.success && res?.account) {
          connectAccount(res.account);
          setCookieInput("");
          setShowAccountModal(false);
        } else if (res?.error) {
          setCookieError(res.error);
        } else {
          setCookieError("Não foi possível validar o cookie informado.");
        }
      } catch (err) {
        setCookieError("Falha na comunicação: " + err.message);
      } finally {
        setIsSimulatingLogin(false);
      }
      return;
    }

    // Modo Web Dev
    setTimeout(() => {
      setIsSimulatingLogin(false);
      connectAccount({
        isConnected: true,
        name: "Usuário YouTube Music",
        email: "sessao.autenticada@youtube.com",
        avatar: "",
        isPremium: true,
        channelId: "UC_ytm_cookie_session",
        syncedPlaylists: 15,
        syncedLikes: 240,
        lastSync: "Agora mesmo"
      });
      setCookieInput("");
      setShowAccountModal(false);
    }, 1000);
  };

  const dialogRef = useModalA11y(showAccountModal, () => setShowAccountModal(false));

  if (!showAccountModal) return null;

  if (userAccount?.isConnected) {
    return (
      <div className="account-modal-backdrop animate-fade-in" onClick={(e) => e.target === e.currentTarget && setShowAccountModal(false)}>
        <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="Conta" className="account-modal-card glass-panel am-card" onClick={(e) => e.stopPropagation()}>
          <div className="am-head">
            <div className="am-head-title">
              <GoogleLogo size={18} />
              <span>Conta do YouTube Music</span>
            </div>
            <button className="am-close" onClick={() => setShowAccountModal(false)} title="Fechar">
              <X size={18} />
            </button>
          </div>

          <div className="am-body">
            <div className="am-profile">
              <div className="am-avatar-wrap">
                <Avatar src={userAccount.avatar} alt={userAccount.name} className="am-avatar" size={32} />
                <span className="am-dot" title="Sincronização ativa"></span>
              </div>
              <div className="am-who">
                <div className="am-name-row">
                  <h2 className="am-name">{userAccount.name}</h2>
                  {userAccount.isPremium && (
                    <span className="am-premium">
                      <Crown size={11} />
                      PREMIUM
                    </span>
                  )}
                </div>
                {userAccount.email && <span className="am-email">{userAccount.email}</span>}
              </div>
            </div>

            {/* #64: conta free — aviso discreto (sem alarmismo), só quando o plano não é Premium */}
            {userAccount.isPremium === false && (
              <p className="am-free-note">Conta sem Premium: algumas faixas podem conter anúncios.</p>
            )}

            <div className="am-stats">
              <div className="am-stat">
                <span className="am-stat-value"><ListMusic size={16} />{userAccount.syncedPlaylists}</span>
                <span className="am-stat-label">Playlists</span>
              </div>
              <div className="am-stat">
                <span className="am-stat-value"><Heart size={16} />{userAccount.syncedLikes}</span>
                <span className="am-stat-label">Curtidas</span>
              </div>
              <div className="am-stat">
                <span className="am-stat-value"><Clock size={16} />Auto</span>
                <span className="am-stat-label">Histórico</span>
              </div>
            </div>

            <div className="am-sync">
              <span className="am-sync-text">
                Última sincronização: <strong>{userAccount.lastSync}</strong>
              </span>
              <button className="am-btn" onClick={handleSync} disabled={isSyncingLibrary}>
                <RefreshCw size={14} className={isSyncingLibrary ? "animate-spin" : ""} />
                <span>{isSyncingLibrary ? "Sincronizando..." : "Sincronizar"}</span>
              </button>
            </div>

            <div className="am-security">
              <ShieldCheck size={18} />
              <div>
                <strong>Protegido por {securityStatus?.backend || "Windows DPAPI"} (AES-256)</strong>
                <span>
                  Sessão em cofre selado (<code>vault.enc</code>) ligado a esta máquina. O frontend nunca acessa os cookies.
                </span>
              </div>
            </div>

            {confirmPanic && (
              <div className="am-confirm animate-slide-down">
                <strong><AlertTriangle size={16} />Confirmar purga de emergência?</strong>
                <p>
                  Sobrescreve <code>vault.enc</code> com zeros, apaga a partição isolada do Electron e desconecta você na hora.
                </p>
                <div className="am-confirm-actions">
                  <button type="button" className="am-btn" onClick={() => setConfirmPanic(false)}>Cancelar</button>
                  <button type="button" className="am-btn am-btn-danger-solid" onClick={handlePanicPurge} disabled={isPurging}>
                    {isPurging ? "Destruindo..." : "Sim, destruir tudo"}
                  </button>
                </div>
              </div>
            )}
          </div>

          <div className="am-foot">
            <span className="am-foot-note">YiMusic Desktop • Junior</span>
            <div className="am-foot-actions">
              {!confirmPanic && (
                <button
                  type="button"
                  className="am-link danger"
                  onClick={() => setConfirmPanic(true)}
                  title="Destruição segura emergencial de credenciais locais"
                >
                  <Trash2 size={14} />
                  <span>Purga de pânico</span>
                </button>
              )}
              <button type="button" className="am-link" onClick={handleLogout}>
                <LogOut size={14} />
                <span>Desconectar</span>
              </button>
            </div>
          </div>
        </div>
      </div>
    );
  }


  return (
    <div className="account-modal-backdrop animate-fade-in" onClick={(e) => e.target === e.currentTarget && setShowAccountModal(false)}>
      <div ref={dialogRef} role="dialog" aria-modal="true" aria-label="Conta" className="account-modal-card glass-panel" onClick={(e) => e.stopPropagation()}>
        {/* Cabeçalho do Modal */}
        <div className="account-header">
          <div className="account-title-wrap">
            <div className="google-yt-icon">
              <svg width="24" height="24" viewBox="0 0 24 24">
                <path fill="#EA4335" d="M12 5c1.6 0 3 .6 4.1 1.7l3.1-3.1C17.3 1.8 14.8 1 12 1 7.5 1 3.7 3.6 1.9 7.3l3.7 2.9C6.5 7.4 9 5 12 5z"/>
                <path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.6h6.5c-.3 1.5-1.1 2.8-2.4 3.7l3.7 2.9c2.2-2 3.7-5 3.7-8.9z"/>
                <path fill="#FBBC05" d="M5.6 14.8c-.2-.7-.4-1.5-.4-2.3s.2-1.6.4-2.3L1.9 7.3C.7 9.7 0 12.3 0 15.1c0 2.8.7 5.4 1.9 7.8l3.7-2.9z"/>
                <path fill="#34A853" d="M12 23.5c3.2 0 6-1.1 8-3l-3.7-2.9c-1.1.7-2.5 1.2-4.3 1.2-3 0-5.5-2.4-6.4-5.2L1.9 16.5C3.7 20.2 7.5 23.5 12 23.5z"/>
              </svg>
            </div>
            <div>
              <h3>YiMusic • Conta YouTube Music</h3>
              <p>Gerenciamento de perfil, sincronização e segurança do cofre</p>
            </div>
          </div>

          <button 
            className="account-close-btn"
            onClick={() => setShowAccountModal(false)}
            title="Fechar"
          >
            <X size={18} />
          </button>
        </div>

        {/* CORPO: DESCONECTADO */}
        {(
          /* TELA DESCONECTADA */
          <div className="account-disconnected-view animate-fade-in">
            {/* Destaque de Segurança */}
            <div className="cookie-security-highlight">
              <div className="security-icon-badge">
                <ShieldCheck size={18} className="text-emerald-400" />
              </div>
              <div className="security-text-content">
                <strong>Autenticação Oficial com Proteção Nativa</strong>
                <span>
                  Sua senha <u>nunca</u> é digitada no aplicativo. A janela isolada em sandbox utiliza a
                  proteção de hardware DPAPI do Windows para selar a sessão em cofre.
                </span>
              </div>
            </div>

            {cookieError && (
              <div className="login-alert-box error animate-slide-down">
                <ShieldAlert size={16} className="alert-icon" />
                <div className="alert-content">
                  <span>{cookieError}</span>
                </div>
              </div>
            )}

            {/* Botão Principal: Login com Google */}
            <div className="login-action-box">
              <button
                type="button"
                className="google-btn-official"
                onClick={handleGoogleLogin}
                disabled={isSimulatingLogin}
              >
                <div className="google-icon-wrapper">
                  {isSimulatingLogin ? (
                    <RefreshCw size={20} className="animate-spin" />
                  ) : (
                    <svg width="22" height="22" viewBox="0 0 24 24">
                      <path fill="#EA4335" d="M12 5c1.6 0 3 .6 4.1 1.7l3.1-3.1C17.3 1.8 14.8 1 12 1 7.5 1 3.7 3.6 1.9 7.3l3.7 2.9C6.5 7.4 9 5 12 5z"/>
                      <path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.6h6.5c-.3 1.5-1.1 2.8-2.4 3.7l3.7 2.9c2.2-2 3.7-5 3.7-8.9z"/>
                      <path fill="#FBBC05" d="M5.6 14.8c-.2-.7-.4-1.5-.4-2.3s.2-1.6.4-2.3L1.9 7.3C.7 9.7 0 12.3 0 15.1c0 2.8.7 5.4 1.9 7.8l3.7-2.9z"/>
                      <path fill="#34A853" d="M12 23.5c3.2 0 6-1.1 8-3l-3.7-2.9c-1.1.7-2.5 1.2-4.3 1.2-3 0-5.5-2.4-6.4-5.2L1.9 16.5C3.7 20.2 7.5 23.5 12 23.5z"/>
                    </svg>
                  )}
                </div>
                <div className="google-btn-label">
                  <span>{isSimulatingLogin ? "Conectando com o Google..." : "Conectar com a Conta Google"}</span>
                </div>
                <ArrowRight size={16} className="google-btn-arrow" />
              </button>
            </div>

            {/* Seção Alternativa de Importação (Somente Dev / Web) */}
            {(!isElectron || hasDevCookieMethod) && (
              <div className="login-tab-content" style={{ borderTop: "1px solid rgba(255, 255, 255, 0.08)", paddingTop: "14px" }}>
                <form onSubmit={handleConnectWithCookie} className="cookie-login-form">
                  <div className="cookie-input-wrap">
                    <label style={{ fontSize: "12px", color: "#a1a1aa", marginBottom: "6px", display: "block" }}>
                      Ou importe manualmente cookies de sessão (Modo Desenvolvedor):
                    </label>
                    <textarea
                      rows="3"
                      placeholder="SAPISID=...; __Secure-3PAPISID=...; SID=..."
                      value={cookieInput}
                      onChange={(e) => {
                        setCookieInput(e.target.value);
                        if (cookieError) setCookieError("");
                      }}
                      disabled={isSimulatingLogin}
                    />
                  </div>

                  <button 
                    type="submit" 
                    className="cookie-submit-btn"
                    disabled={isSimulatingLogin || !cookieInput.trim()}
                    style={{ marginTop: "8px" }}
                  >
                    <span>Importar para o Cofre Seguro</span>
                  </button>
                </form>
              </div>
            )}
          </div>
        )}
      </div>
    </div>
  );
};
