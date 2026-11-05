import { useState, useEffect, useMemo, useRef } from "react";
import { ytm, isYtmAvailable } from "../../services/ytm";
import { dropYtmCache, useYtm } from "../../hooks/useYtm";
import { LIKED_KEY, readStringArray, writeJson, removeKeys } from "./storage";

// Curtidas: ids persistidos + dados das faixas curtidas nesta sessão, sincronizados com a conta.
// findTrack(id) acha a faixa quando toggleLike recebe só o id.
// enabled: conta válida e app desbloqueado -> traz as curtidas da conta já na abertura e informa likesLoading
// enquanto a 1ª consulta ainda não respondeu (evita mostrar "0" falso na Sidebar e na Biblioteca).
export const useLikes = ({ findTrack, showToast, enabled = false }) => {
  const [likedTrackIds, setLikedTrackIds] = useState(() => readStringArray(LIKED_KEY));
  const [syncedOnce, setSyncedOnce] = useState(false);
  const { data: accountLiked, loading: accountLoading } = useYtm(enabled && isYtmAvailable() ? "liked" : null, () => ytm.liked());

  // Ids descurtidos nesta sessão: uma consulta de curtidas que começou antes da descurtida chegar ao servidor
  // pode ainda trazê-los; sem isso o merge abaixo devolveria a curtida
  const unlikedRef = useRef(new Set());
  // Dados das faixas curtidas nesta sessão (para exibir na tela de curtidas sem recarregar)
  const [likedTracksData, setLikedTracksData] = useState({});
  const sessionLikedRef = useRef(likedTracksData);
  sessionLikedRef.current = likedTracksData;

  // Curtidas da conta passam a valer localmente e limpam ids antigos descurtidos fora do app
  useEffect(() => {
    if (!accountLiked || !Array.isArray(accountLiked.tracks)) return;
    setSyncedOnce(true);
    setLikedTrackIds((prev) => {
      const nextSet = new Set();
      for (const t of accountLiked.tracks) {
        if (t?.id && !unlikedRef.current.has(t.id)) nextSet.add(t.id);
      }
      for (const id of Object.keys(sessionLikedRef.current)) {
        if (!unlikedRef.current.has(id)) nextSet.add(id);
      }
      // Lista da conta truncada (teto de 1500 faixas/16 páginas ou continuação que falhou): não é a verdade completa.
      // Mantém os ids locais, senão as curtidas mais antigas sumiriam e a lista truncada seria gravada em LIKED_KEY.
      if (accountLiked.complete === false) {
        for (const id of prev) if (!unlikedRef.current.has(id)) nextSet.add(id);
      }
      const next = [...nextSet];
      return next.length === prev.length && next.every((id, i) => id === prev[i]) ? prev : next;
    });
  }, [accountLiked]);

  useEffect(() => {
    writeJson(LIKED_KEY, likedTrackIds);
  }, [likedTrackIds]);

  // Aceita a faixa inteira (preferido) ou só o id; sincroniza com a conta do YouTube Music
  const toggleLike = (trackOrId) => {
    const id = typeof trackOrId === "string" ? trackOrId : trackOrId?.id;
    if (!id) return;
    const track = typeof trackOrId === "object" ? trackOrId : likedTracksData[id] || findTrack(id);
    const willLike = !likedTrackIds.includes(id);

    if (willLike) unlikedRef.current.delete(id);
    else unlikedRef.current.add(id);
    setLikedTrackIds((prev) => (willLike ? (prev.includes(id) ? prev : [...prev, id]) : prev.filter((x) => x !== id)));
    dropYtmCache("liked"); // a lista em cache não reflete mais a conta: a tela de curtidas busca de novo
    showToast(willLike ? "Adicionado às curtidas" : "Removido das curtidas", "success");
    if (track) {
      setLikedTracksData((prev) => {
        const next = { ...prev };
        if (willLike) next[id] = track;
        else delete next[id];
        return next;
      });
    }

    if (isYtmAvailable()) {
      ytm.like(id, willLike).catch((e) => {
        // Login por código não permite curtir na conta: a curtida fica só neste app
        if (e?.needsCookie) return;
        console.warn("Falha ao sincronizar curtida:", e?.message);
        // Reverte a mudança local se o YouTube Music recusou
        if (!willLike) unlikedRef.current.delete(id);
        setLikedTrackIds((prev) => (willLike ? prev.filter((x) => x !== id) : prev.includes(id) ? prev : [...prev, id]));
        setLikedTracksData((prev) => {
          const next = { ...prev };
          if (willLike) delete next[id];
          else if (track) next[id] = track;
          return next;
        });
        showToast(e?.offline ? "Sem conexão: não foi possível sincronizar a curtida" : "Não foi possível sincronizar a curtida", "error");
      });
    }
  };

  const likedSet = useMemo(() => new Set(likedTrackIds), [likedTrackIds]);
  const isLiked = (trackId) => likedSet.has(trackId);
  const likesLoading = Boolean(enabled && isYtmAvailable() && accountLoading && !syncedOnce && likedTrackIds.length === 0);

  const resetLikes = () => {
    unlikedRef.current.clear();
    setSyncedOnce(false);
    setLikedTrackIds([]);
    setLikedTracksData({});
    removeKeys(LIKED_KEY);
  };

  return { likedTrackIds, likedSet, likesLoading, setLikedTrackIds, likedTracksData, toggleLike, isLiked, resetLikes };
};
