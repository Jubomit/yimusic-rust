import React, { createContext, useContext, useState, useCallback, useEffect, useMemo } from "react";
import { TrackMenu } from "../components/TrackMenu";
import { useAudioPlayer } from "./AudioPlayerContext";
import { isAccountValid } from "../utils/account";
import { useSecurity } from "./SecurityContext";

const TrackMenuContext = createContext({ openTrackMenu: () => {} });

// Menu de ações de faixa: qualquer lista abre com openTrackMenu(track, evento) (clique ou clique direito)
export const TrackMenuProvider = ({ children }) => {
  const [menu, setMenu] = useState(null);
  const { userAccount } = useAudioPlayer();
  const { locked } = useSecurity();
  const sessionOk = isAccountValid(userAccount);

  // Logout, sessão revogada ou bloqueio fecham o menu (ele não pode ficar sobre o login nem a tela de PIN)
  useEffect(() => {
    if (!sessionOk || locked) setMenu(null);
  }, [sessionOk, locked]);

  // ctx opcional: { playlistId, editable } da playlist onde a faixa foi aberta
  const openTrackMenu = useCallback((track, e, ctx = null) => {
    if (!track?.id) return;
    let x = e.clientX;
    let y = e.clientY;
    let flipY = y; // onde o menu termina quando precisa abrir para cima
    if (e.type === "contextmenu") e.preventDefault();
    // Botão ⋯ ou tecla de menu: ancora no elemento (para cima, acima dele, sem cobri-lo)
    if (e.type !== "contextmenu" || (!x && !y)) {
      const box = e.currentTarget.getBoundingClientRect();
      x = box.left;
      y = box.bottom + 4;
      flipY = box.top - 4;
    }
    setMenu({ track, x, y, flipY, ctx });
  }, []);
  const close = useCallback(() => setMenu(null), []);

  const value = useMemo(() => ({ openTrackMenu }), [openTrackMenu]);

  return (
    <TrackMenuContext.Provider value={value}>
      {children}
      {menu && <TrackMenu key={menu.track.id} track={menu.track} ctx={menu.ctx} x={menu.x} y={menu.y} flipY={menu.flipY} onClose={close} />}
    </TrackMenuContext.Provider>
  );
};

// eslint-disable-next-line react-refresh/only-export-components
export const useTrackMenu = () => useContext(TrackMenuContext);
