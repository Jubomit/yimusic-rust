import { useState, useEffect, useMemo } from "react";
import { ytm, isYtmAvailable } from "../../services/ytm";
import { dropYtmCache } from "../../hooks/useYtm";
import { LIKED_KEY, readStringArray, writeJson, removeKeys } from "./storage";

// Curtidas: ids persistidos + dados das faixas curtidas nesta sessão, sincronizados com a conta.
// findTrack(id) acha a faixa quando toggleLike recebe só o id.
export const useLikes = ({ findTrack, showToast }) => {
  const [likedTrackIds, setLikedTrackIds] = useState(() => readStringArray(LIKED_KEY));
  // Dados das faixas curtidas nesta sessão (para exibir na tela de curtidas sem recarregar)
  const [likedTracksData, setLikedTracksData] = useState({});

  useEffect(() => {
    writeJson(LIKED_KEY, likedTrackIds);
  }, [likedTrackIds]);

  // Aceita a faixa inteira (preferido) ou só o id; sincroniza com a conta do YouTube Music
  const toggleLike = (trackOrId) => {
    const id = typeof trackOrId === "string" ? trackOrId : trackOrId?.id;
    if (!id) return;
    const track = typeof trackOrId === "object" ? trackOrId : likedTracksData[id] || findTrack(id);
    const willLike = !likedTrackIds.includes(id);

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

  const resetLikes = () => {
    setLikedTrackIds([]);
    setLikedTracksData({});
    removeKeys(LIKED_KEY);
  };

  return { likedTrackIds, likedSet, setLikedTrackIds, likedTracksData, toggleLike, isLiked, resetLikes };
};
