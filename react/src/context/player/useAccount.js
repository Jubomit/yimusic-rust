import { useState, useEffect, useLayoutEffect, useMemo, useRef } from "react";
import { invalidateYtmCache } from "../../hooks/useYtm";
import { useEvent } from "../../hooks/useEvent";
import { isAccountValid } from "../../utils/account";
import { SESSION_LOST_EVENT } from "../../services/ytm";
import { ACCOUNT_KEY, SESSION_KEY, removeKeys } from "./storage";

// Intervalo mínimo entre reconferências da conta com o main (foco, visibilidade e timer)
const RECHECK_MIN_MS = 10 * 60 * 1000;

const loadStoredAccount = () => {
  try {
    const saved = localStorage.getItem(ACCOUNT_KEY);
    if (saved) {
      const parsed = JSON.parse(saved);
      if (isAccountValid(parsed)) return parsed;
      localStorage.removeItem(ACCOUNT_KEY);
    }
    return null;
  } catch {
    removeKeys(ACCOUNT_KEY);
    return null;
  }
};

// Conta do YouTube / Google vinculada (obrigatória e validada para acesso).
// onDisconnect: limpa o estado de reprodução quando a conta sai.
export const useAccount = ({ onDisconnect, showToast }) => {
  const [storedAccount, setUserAccount] = useState(loadStoredAccount);
  const [showAccountModal, setShowAccountModal] = useState(false);
  // Só dev (Dev Error Log): força o avatar para testar o fallback. null = foto real, "" = sem foto, URL = imagem
  const [devAvatarOverride, setDevAvatarOverride] = useState(null);
  const userAccount = useMemo(
    () => (storedAccount && devAvatarOverride !== null ? { ...storedAccount, avatar: devAvatarOverride } : storedAccount),
    [storedAccount, devAvatarOverride]
  );
  const [isSyncingLibrary, setIsSyncingLibrary] = useState(false);
  // Aviso de segurança exibido na tela de login (ex.: sessão revogada pelo Google)
  const [sessionNotice, setSessionNoticeRaw] = useState("");
  // Evita repetir o mesmo toast a cada rechecagem de 10 min
  const sessionNoticeRef = useRef("");

  // Os efeitos de montagem chamam a versão mais recente dos callbacks
  const onDisconnectRef = useRef(onDisconnect);
  useLayoutEffect(() => {
    onDisconnectRef.current = onDisconnect;
  });

  const setSessionNotice = (msg) => {
    sessionNoticeRef.current = msg;
    setSessionNoticeRaw(msg);
    if (msg) showToast(msg, "error");
  };

  // Ações de identidade estável (useEvent): quem consome via contexto não re-renderiza por identidade nova.
  // Os efeitos de montagem capturam o wrapper estável, que sempre chama a versão mais recente.
  const connectAccount = useEvent((accountData) => {
    if (!isAccountValid(accountData)) {
      console.warn("[Segurança] Tentativa de conectar conta inválida ou adulterada.");
      return false;
    }
    // Conta sem nome (Innertube nem sempre informa): mostra um padrão em vez de espaço vazio
    const displayName = accountData.name.trim() ? accountData.name : "Usuário";
    setUserAccount(accountData.name === displayName ? accountData : { ...accountData, name: displayName });
    // Sessão confirmada: o aviso de "desconectado" não vale mais
    sessionNoticeRef.current = "";
    setSessionNoticeRaw("");
    try {
      // Persiste só o mínimo para abrir offline. A autorização real vive no processo principal
      // (cofre + canais IPC): este cache é só UX e é revalidado com o main a cada abertura.
      const { isConnected, email, avatar, isPremium } = accountData;
      localStorage.setItem(ACCOUNT_KEY, JSON.stringify({ isConnected, name: displayName, email, avatar, isPremium: typeof isPremium === "boolean" ? isPremium : undefined }));
    } catch (e) {
      console.warn("Erro ao salvar conta:", e);
    }
    return true;
  });

  const disconnectAccount = useEvent(() => {
    onDisconnectRef.current();
    setUserAccount(null);
    setShowAccountModal(false);
    // Nada da conta anterior pode aparecer para a próxima: consultas em cache, fila e letras
    invalidateYtmCache();
    removeKeys(ACCOUNT_KEY, SESSION_KEY);
  });

  // Os efeitos de montagem abaixo usam as funções do 1º render: elas só dependem de setters, refs e showToast (estáveis)

  // Monitora alterações externas no localStorage (ex: edição via DevTools ou outra aba)
  useEffect(() => {
    const handleStorageChange = (e) => {
      if (e.key !== ACCOUNT_KEY) return;
      if (!e.newValue) return disconnectAccount();
      try {
        const parsed = JSON.parse(e.newValue);
        if (isAccountValid(parsed)) setUserAccount(parsed);
        else disconnectAccount();
      } catch {
        disconnectAccount();
      }
    };
    window.addEventListener("storage", handleStorageChange);
    return () => window.removeEventListener("storage", handleStorageChange);
  }, []);

  // Verificar se há uma conta salva no cofre do Electron na inicialização
  // (no desktop, o cofre DPAPI do processo principal é a fonte da verdade)
  useEffect(() => {
    if (!window.electronAPI?.getAccount) return undefined;
    let unsubscribe = null;
    let verifyInFlight = null;
    const verify = () => {
      if (verifyInFlight) return verifyInFlight;
      verifyInFlight = window.electronAPI
        .getAccount()
        .then((res) => {
          if (res?.reason === "app-locked") {
            // App aberto bloqueado (PIN + auto-lock): o main não consulta a conta; verifica ao desbloquear
            if (!unsubscribe && window.electronAPI.security?.onLockChange) {
              unsubscribe = window.electronAPI.security.onLockChange((locked) => {
                if (locked) return;
                unsubscribe?.();
                unsubscribe = null;
                verify();
              });
            }
            return;
          }
          if (res?.isConnected && res?.account && isAccountValid(res.account)) {
            connectAccount(res.account);
          } else if (res?.reason === "revoked") {
            setSessionNotice(res.message || "Sua sessão foi revogada. Conecte-se novamente.");
            disconnectAccount();
          } else if (res?.reason === "signed-out") {
            // Heurística de visitante: NÃO desloga. O cofre fica intacto e a sessão é revalidada;
            // se o cookie realmente venceu, o usuário vê o aviso e pode entrar de novo manualmente.
            if (!sessionNoticeRef.current) setSessionNotice(res.message || "Sua conta Google foi desconectada. Entre de novo.");
          } else if (res?.reason === "vault-unreadable") {
            showToast("Não foi possível abrir a sessão salva. Tente reiniciar o app ou entre de novo.", "error");
          } else if (res?.reason === "no-session") {
            // Perfil local sem sessão no cofre = perfil fantasma
            disconnectAccount();
          }
          // "offline" / "error" / "locked" / "vault-unreadable": mantém o perfil local até a próxima verificação
        })
        .catch((e) => console.warn("Verificação de conta no Electron:", e))
        .finally(() => {
          verifyInFlight = null;
        });
      return verifyInFlight;
    };
    verify();

    // Sessão derrubada com o app aberto: o main avisa pelas consultas (ytm.js) e reconferimos ao voltar o foco
    // e de tempos em tempos. Sem conta salva (já deslogada) não há o que fazer.
    const hasAccount = () => {
      try {
        return !!localStorage.getItem(ACCOUNT_KEY);
      } catch {
        return false;
      }
    };
    const onSessionLost = () => {
      if (!hasAccount()) return;
      // Um erro isolado de ytm não derruba a conta: reconfere no main antes de qualquer decisão.
      // Só "revoked" (401 confirmado) desloga; "signed-out" mantém o perfil local e avisa.
      verify();
    };
    let lastCheck = Date.now();
    const recheck = () => {
      if (!hasAccount() || Date.now() - lastCheck < RECHECK_MIN_MS) return;
      lastCheck = Date.now();
      verify();
    };
    const onVisible = () => document.visibilityState === "visible" && recheck();
    window.addEventListener(SESSION_LOST_EVENT, onSessionLost);
    window.addEventListener("focus", recheck);
    document.addEventListener("visibilitychange", onVisible);
    const timer = setInterval(recheck, RECHECK_MIN_MS);
    return () => {
      unsubscribe?.();
      window.removeEventListener(SESSION_LOST_EVENT, onSessionLost);
      window.removeEventListener("focus", recheck);
      document.removeEventListener("visibilitychange", onVisible);
      clearInterval(timer);
    };
    // Só na montagem (ver comentário acima dos efeitos)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Abre o navegador padrão e troca a sessão salva por uma sessão por cookie
  // (necessária para biblioteca, curtidas e home personalizada do YouTube Music)
  const reconnectWithBrowser = async () => {
    if (!window.electronAPI?.loginGoogleBrowser) return { success: false, error: "Disponível apenas no app desktop." };
    const res = await window.electronAPI.loginGoogleBrowser();
    if (res?.success && res.account && isAccountValid(res.account)) {
      connectAccount(res.account);
      invalidateYtmCache();
    }
    return res;
  };

  const syncLibrary = useEvent(async () => {
    setIsSyncingLibrary(true);
    try {
      if (window.electronAPI?.syncLibrary) {
        const res = await window.electronAPI.syncLibrary();
        if (res?.success && res.account && isAccountValid(res.account)) {
          connectAccount({ ...res.account, lastSync: "Agora mesmo" });
          invalidateYtmCache(); // biblioteca e curtidas em cache ficaram velhas
          showToast("Biblioteca sincronizada", "success");
        } else if (res?.revoked) {
          // Não desloga aqui: um 401 isolado pode ser transitório. O get-account confirma e purga.
          setSessionNotice(res.error || "Sua sessão foi revogada. Conecte-se novamente.");
        } else if (res?.signedOut) {
          // Heurística de visitante: avisa, mas mantém a conta (o cofre não foi apagado)
          setSessionNotice(res.error || "Sua conta Google foi desconectada. Entre de novo.");
        } else if (res && !res.success) {
          showToast(res.error || "Falha ao sincronizar a biblioteca", "error");
        }
      }
    } catch (e) {
      console.warn("Falha ao sincronizar biblioteca:", e);
      showToast("Falha de rede ao sincronizar a biblioteca", "error");
    } finally {
      setIsSyncingLibrary(false);
    }
  });

  return {
    userAccount,
    devAvatarOverride,
    setDevAvatarOverride,
    showAccountModal,
    setShowAccountModal,
    connectAccount,
    disconnectAccount,
    syncLibrary,
    reconnectWithBrowser,
    isSyncingLibrary,
    sessionNotice,
    setSessionNotice
  };
};
