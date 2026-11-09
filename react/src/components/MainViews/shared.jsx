import React, { Fragment, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Play, Heart, Ellipsis, Loader2, WifiOff, RefreshCw, KeyRound, Music, Lock, Search, SearchX, X, ArrowUpDown, ChevronDown, Check, Shuffle, Clock, ArrowDownToLine, Download, Link2, ExternalLink, Users, Bookmark, BookmarkCheck } from "lucide-react"; // [FEATURE:DOWNLOADS]
import { useAudioPlayer, useTrackActions } from "../../context/AudioPlayerContext";
import { useTrackFlags, useSpectrumFrames, FLAG_ACTIVE, FLAG_PLAYING, FLAG_LIKED, FLAG_PRIVATE, FLAG_DOWNLOADED } from "../../context/player/live"; // [FEATURE:DOWNLOADS]
import { useTrackMenu } from "../../context/TrackMenuContext";
import { useOpenArtist } from "../../context/ArtistNavContext";
import { formatDuration } from "../../utils/time";
import { SORT_OPTIONS, filterTracks, sortTracks } from "../../utils/trackFilter";
import { shuffleList } from "../../utils/shuffle";
import { pressable } from "../../utils/a11y";
import "../../styles/skeleton.css";
import "../../styles/artist.css"; // .artist-link vale no pacote principal (PlayerBar, linhas); o resto é do perfil; .track-menu é reutilizado no menu da playlist
import "../../styles/trackmenu.css";
import { useToast } from "../../context/ToastContext";
import { copyText } from "../DevErrorLog/copyError";
// Exportar a playlist em arquivo (#38): mesmo utilitário do detalhe da playlist
import { downloadText, safeFileName, toM3U, toJSON } from "../../utils/playlistIO";
import { ytm } from "../../services/ytm";

// Atrasos das novas tentativas: muitas capas ao mesmo tempo (busca) às vezes
// falham por limite do CDN do Google; falha transitória não pode virar ícone para sempre
const COVER_RETRY_DELAYS = [1500, 4000, 8000, 15000, 30000];

// Margem do menu da playlist em relação à borda da janela (igual ao menu de faixa)
const EDGE = 8;

// Capa com fallback (ícone) quando a imagem falha ou não existe
export const CoverImage = ({ src, alt, className, loading = "lazy" }) => {
  // attempt: nº da tentativa atual (troca a key do <img> e força novo pedido);
  // waiting: falhou e aguarda nova tentativa; failed: desistiu
  const [state, setState] = useState({ src, attempt: 0, waiting: false, failed: false });
  const timerRef = useRef(null);
  const current = state.src === src ? state : { src, attempt: 0, waiting: false, failed: false };

  useEffect(() => () => clearTimeout(timerRef.current), [src]);

  const handleError = () => {
    const delay = COVER_RETRY_DELAYS[current.attempt];
    if (delay === undefined) {
      if (import.meta.env.DEV) {
        let host = "";
        try { host = new URL(src).host; } catch { /* URL inválida */ }
        console.warn(`[CoverImage] capa não carregou após ${current.attempt + 1} tentativas (${host})`);
      }
      setState({ src, attempt: current.attempt, waiting: false, failed: true });
      return;
    }
    const next = current.attempt + 1;
    setState({ src, attempt: current.attempt, waiting: true, failed: false });
    clearTimeout(timerRef.current);
    timerRef.current = setTimeout(() => setState({ src, attempt: next, waiting: false, failed: false }), delay);
  };

  if (!src || current.failed || current.waiting) {
    return (
      <div className={`cover-fallback ${className || ""}`} role="img" aria-label={alt}>
        <Music size={24} />
      </div>
    );
  }
  return (
    <img key={current.attempt} src={src} alt={alt} className={className} loading={loading} onError={handleError} />
  );
};

// Capa mosaico 2×2 (#39): as 4 primeiras capas distintas das faixas como
// fallback de playlist/álbum sem capa própria. Ocupa a mesma caixa do
// CoverImage (o grid preenche o pai); com menos de 2 capas distintas não vale
// mosaico (devolve null e o pai mantém o fallback de ícone).
export const MosaicCover = ({ tracks, alt }) => {
  const covers = [];
  for (const t of tracks || []) {
    if (t?.cover && !covers.includes(t.cover)) covers.push(t.cover);
    if (covers.length === 4) break;
  }
  if (covers.length < 2) return null;
  // Menos de 4 capas distintas: repete as que existem para fechar o grid
  const cells = [0, 1, 2, 3].map((i) => covers[i % covers.length]);
  return (
    <div className="mosaic-cover" role="img" aria-label={alt}>
      {cells.map((src, i) => (
        <CoverImage key={`${src}-${i}`} src={src} alt="" />
      ))}
    </div>
  );
};

const SkeletonGrid = ({ count = 8 }) => (
  <div className="sk-grid" aria-hidden="true">
    {Array.from({ length: count }, (_, i) => (
      <div className="sk-card" key={i}>
        <div className="sk-block sk-cover" />
        <div className="sk-block sk-line w70" />
        <div className="sk-block sk-line w45" />
      </div>
    ))}
  </div>
);

const SkeletonList = ({ count = 8 }) => (
  <div className="sk-list" aria-hidden="true">
    {Array.from({ length: count }, (_, i) => (
      <div className="sk-row" key={i}>
        <div className="sk-block sk-thumb" />
        <div className="sk-meta">
          <div className="sk-block sk-line w70" />
          <div className="sk-block sk-line w45" />
        </div>
      </div>
    ))}
  </div>
);

// Estado vazio padrão: ícone, título, texto e ação opcional ({ label, onClick })
export const EmptyState = ({ icon: Icon = Music, title, text, action }) => (
  <div className="empty-state-box">
    <Icon size={48} className="empty-icon" />
    <h3>{title}</h3>
    {text && <p>{text}</p>}
    {action && (
      <button className="storage-btn" onClick={action.onClick}>
        <span>{action.label}</span>
      </button>
    )}
  </div>
);

// Estados de carregamento / erro de qualquer consulta ao YouTube Music
export const AsyncState = ({ loading, error, onRetry, label = "Carregando do YouTube Music...", variant = "grid" }) => {
  if (loading) {
    return (
      <div role="status" aria-label={label}>
        {variant === "list" ? <SkeletonList /> : <SkeletonGrid />}
      </div>
    );
  }
  if (error?.needsCookie) return <ReconnectNotice message={error.message} />;
  if (error) {
    return (
      <div className="empty-state-box">
        <WifiOff size={40} className="empty-icon" />
        <h3>{error.message}</h3>
        {onRetry && (
          <button className="storage-btn" onClick={onRetry}>
            <RefreshCw size={15} />
            <span>Tentar novamente</span>
          </button>
        )}
      </div>
    );
  }
  return null;
};

// Sessão por código não acessa dados pessoais: oferece reconectar pela janela do Google
const ReconnectNotice = ({ message }) => {
  const { reconnectWithCookies } = useAudioPlayer();
  const [busy, setBusy] = useState(false);
  const [feedback, setFeedback] = useState("");
  const handleClick = async () => {
    setBusy(true);
    setFeedback("");
    try {
      const res = await reconnectWithCookies();
      if (!res?.success && !res?.cancelled) setFeedback(res?.error || "Não foi possível reconectar.");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="empty-state-box">
      <KeyRound size={40} className="empty-icon" />
      <h3>{message}</h3>
      {feedback && <p>{feedback}</p>}
      <button className="storage-btn" onClick={handleClick} disabled={busy}>
        {busy ? <Loader2 size={15} className="animate-spin" /> : <KeyRound size={15} />}
        <span>{busy ? "Aguardando login..." : "Reconectar pela janela do Google"}</span>
      </button>
    </div>
  );
};

// Nome(s) do artista da faixa: cada um com id do canal vira link para o perfil (o clique não toca a faixa);
// sem id (faixa salva antes do recurso, vídeo de canal sem artista) fica o texto simples
export const ArtistLink = ({ track, className }) => {
  const openArtist = useOpenArtist();
  const list = track?.artists;
  if (!list?.some((a) => a.id)) return <span className={className}>{track?.artist}</span>;
  return (
    <span className={className} title={track.artist}>
      {list.map((a, i) => (
        <Fragment key={`${a.id}|${a.name}|${i}`}>
          {i > 0 && ", "}
          {a.id ? (
            // span (não <button>): o botão é um bloco atômico e o nome sumia inteiro no corte com reticências
            <span
              role="link"
              tabIndex={0}
              className="artist-link"
              onClick={(e) => {
                e.stopPropagation();
                openArtist(a);
              }}
              onKeyDown={(e) => {
                if (e.key !== "Enter") return;
                e.preventDefault();
                e.stopPropagation();
                openArtist(a);
              }}
              onContextMenu={(e) => e.stopPropagation()}
            >
              {a.name}
            </span>
          ) : (
            a.name
          )}
        </Fragment>
      ))}
    </span>
  );
};

// Cartão "escolha rápida"
export const TrackCard = memo(function TrackCard({ track, queue }) {
  const { playTrack, toggleLike } = useTrackActions();
  const { openTrackMenu } = useTrackMenu();
  const flags = useTrackFlags(track.id);
  const active = !!(flags & FLAG_ACTIVE);
  const isPlaying = !!(flags & FLAG_PLAYING);
  const liked = !!(flags & FLAG_LIKED);
  return (
    <div
      className={`quick-pick-item ${active ? "is-active" : ""}`}
      {...pressable(() => playTrack(track, queue))}
      onContextMenu={(e) => openTrackMenu(track, e)}
    >
      <div className="qp-thumb-wrap">
        <CoverImage src={track.cover} alt={track.title} />
        <div className={`qp-play-badge ${isPlaying ? "playing" : ""}`}>
          <Play size={16} fill="currentColor" />
        </div>
      </div>
      <div className="qp-details">
        <span className="qp-title">{track.title}</span>
        <ArtistLink track={track} className="qp-artist" />
      </div>
      <button
        className={`qp-fav-btn ${liked ? "liked" : ""}`}
        onClick={(e) => {
          e.stopPropagation();
          toggleLike(track);
        }}
        title="Favoritar"
      >
        <Heart size={16} fill={liked ? "currentColor" : "none"} />
      </button>
      <button
        className="track-more-btn"
        onClick={(e) => {
          e.stopPropagation();
          openTrackMenu(track, e);
        }}
        title="Mais ações"
        aria-label={`Mais ações: ${track.title}`}
        aria-haspopup="menu"
      >
        <Ellipsis size={16} />
      </button>
    </div>
  );
});

// Linha de tabela de faixas
// Mini barras da faixa tocando, guiadas pelo espectro real (escreve no DOM, sem re-render)
const SpectrumBars = () => {
  const ref = useRef(null);
  useSpectrumFrames(true, (data) => {
    const bars = ref.current?.children;
    if (!bars) return;
    const level = (v, div) => Math.min(1, Math.max(0.2, (v || 0) / div / 100)).toFixed(3);
    bars[0].style.transform = `scaleY(${level(data[2], 2.5)})`;
    bars[1].style.transform = `scaleY(${level(data[6], 2.2)})`;
    bars[2].style.transform = `scaleY(${level(data[12], 2.8)})`;
  });
  return (
    <div className="mini-bars-playing" ref={ref}>
      <span></span>
      <span></span>
      <span></span>
    </div>
  );
};

// menuCtx (opcional, estável): playlist editável onde a linha está → menu ganha "Remover desta playlist"
// #74 Linha como item de lista para leitores de tela: o wrapper recebe role="listitem"
// com posição/total da lista; o div interno mantém o role="button" clicável.
// `total` é primitivo estável — o memo da linha não quebra ao rolar a lista virtualizada.
export const TrackRow = memo(function TrackRow({ track, queue, index, total, menuCtx }) {
  const { playTrack, toggleLike } = useTrackActions();
  const { openTrackMenu } = useTrackMenu();
  const flags = useTrackFlags(track.id);
  const active = !!(flags & FLAG_ACTIVE);
  const isPlaying = !!(flags & FLAG_PLAYING);
  const liked = !!(flags & FLAG_LIKED);
  const downloaded = !!(flags & FLAG_DOWNLOADED); // [FEATURE:DOWNLOADS]
  const copies = track.copies > 1 ? track.copies : 0;
  return (
    <div
      role="listitem"
      aria-setsize={total}
      aria-posinset={index !== undefined ? index + 1 : undefined}
    >
      <div
        className={`top-track-row ${active ? "is-active" : ""}`}
        {...pressable(() => playTrack(track, queue))}
        onContextMenu={(e) => openTrackMenu(track, e, menuCtx)}
      >
      <span className="rank-num">
        {isPlaying ? (
          <SpectrumBars />
        ) : (
          index !== undefined && index + 1
        )}
      </span>
      <CoverImage src={track.cover} alt={track.title} className="track-row-thumb" />
      <div className="track-row-meta">
        <span
        className="track-row-title"
        onMouseEnter={(e) => {
          // #27 Marquee: só quando o título transborda; o deslocamento real vai na CSS var
          const el = e.currentTarget;
          const over = el.scrollWidth - el.clientWidth;
          if (over > 4) {
            el.style.setProperty("--marquee-shift", `-${over + 12}px`);
            el.classList.add("marquee");
          }
        }}
        onMouseLeave={(e) => e.currentTarget.classList.remove("marquee")}
      >
        <span className="track-row-title-text">{track.title}</span>
          {/* [FEATURE:DOWNLOADS] INÍCIO — Selo de música salva para ouvir offline */}
          {downloaded && (
            <span className="track-downloaded-badge" title="Disponível offline" aria-label="Disponível offline">
              <ArrowDownToLine size={13} strokeWidth={2.4} />
            </span>
          )}
          {/* [FEATURE:DOWNLOADS] FIM */}
          {copies > 0 && (
            <span className="track-copies-badge" title={`Está ${copies} vezes nesta playlist`}>
              {copies}×
            </span>
          )}
        </span>
        <ArtistLink track={track} className="track-row-artist" />
      </div>
      <span className="track-row-album">{track.album}</span>
      <span className="track-row-plays">{formatDuration(track.duration)}</span>
      <span className="track-row-actions">
        <button
          className={`track-row-like-btn ${liked ? "liked" : ""}`}
          title={liked ? "Remover das curtidas" : "Curtir"}
          onClick={(e) => {
            e.stopPropagation();
            toggleLike(track);
          }}
        >
          <Heart size={16} fill={liked ? "currentColor" : "none"} />
        </button>
        <button
          className="track-more-btn"
          onClick={(e) => {
            e.stopPropagation();
            openTrackMenu(track, e, menuCtx);
          }}
          title="Mais ações"
          aria-label={`Mais ações: ${track.title}`}
          aria-haspopup="menu"
        >
          <Ellipsis size={16} />
        </button>
      </span>
      </div>
    </div>
  );
});

// Busca + ordenação acima da tabela de faixas (estado fica na view).
// A digitação fica neste componente e só publica para a view após 200ms sem digitar:
// o filtro pesado (filterTracks/sortTracks) não roda — e as linhas não re-renderizam — a cada tecla.
export const TrackToolbar = ({ query, onQuery, sort, onSort, shown, total }) => {
  const [local, setLocal] = useState(query);
  const timerRef = useRef(null);
  const apply = (value, immediate) => {
    setLocal(value);
    if (timerRef.current) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    if (immediate) {
      onQuery(value);
      return;
    }
    timerRef.current = setTimeout(() => {
      timerRef.current = null;
      onQuery(value);
    }, 200);
  };
  useEffect(() => () => {
    if (timerRef.current) clearTimeout(timerRef.current);
  }, []);
  return (
    <div className="tracks-toolbar">
      <div className="tracks-search">
        <Search size={16} aria-hidden="true" />
        <input
          type="text"
          value={local}
          onChange={(e) => apply(e.target.value)}
          onKeyDown={(e) => e.key === "Escape" && local && (e.stopPropagation(), apply("", true))}
          placeholder="Buscar nesta lista"
          aria-label="Buscar nesta lista"
          maxLength={100}
        />
        {query && (
          <button type="button" className="tracks-search-clear" onClick={() => apply("", true)} aria-label="Limpar busca">
            <X size={14} />
          </button>
        )}
      </div>
      <SortMenu sort={sort} onSort={onSort} />
      {query.trim() && (
        <span className="tracks-count">
          {shown} de {total} músicas
        </span>
      )}
    </div>
  );
};

// Lista de faixas completa: Tocar/Aleatório, busca, ordenação, cabeçalho e linhas.
// O estado de busca/ordem é local: use `key` para zerar ao trocar de lista.
export const TrackListSection = ({ tracks }) => {
  const { playTrack } = useAudioPlayer();
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState("default");
  const visible = useMemo(() => sortTracks(filterTracks(tracks, query), sort), [tracks, query, sort]);
  if (tracks.length === 0) return null;
  return (
    <>
      <div className="detail-actions-row" style={{ marginBottom: 12 }}>
        {visible.length > 0 && (
          <>
            <button className="hero-play-btn" onClick={() => playTrack(visible[0], visible)}>
              <Play size={18} fill="currentColor" />
              <span>Reproduzir Tudo</span>
            </button>
            <button
              className="hero-shuffle-btn"
              onClick={() => {
                const shuffled = shuffleList(visible);
                playTrack(shuffled[0], shuffled);
              }}
            >
              <Shuffle size={18} />
              <span>Aleatório</span>
            </button>
          </>
        )}
      </div>
      <TrackToolbar query={query} onQuery={setQuery} sort={sort} onSort={setSort} shown={visible.length} total={tracks.length} />
      {visible.length === 0 ? (
        <EmptyState icon={SearchX} title="Nenhuma música encontrada" text={`Nada em “${query.trim()}”. Tente outro título, artista ou álbum.`} />
      ) : (
        <div className="top-tracks-table">
          <div className="tracks-table-header">
            <span className="th-num">#</span>
            <span className="th-cover"></span>
            <span className="th-title">TÍTULO</span>
            <span className="th-album">ÁLBUM</span>
            <span className="th-time">
              <Clock size={15} />
            </span>
            <span className="th-action"></span>
          </div>
          <VirtualTrackList tracks={visible} queue={visible} />
        </div>
      )}
    </>
  );
};

const VIRTUALIZE_THRESHOLD = 60;
const ROW_STRIDE = 62; // 60 px da linha + 2 px de gap
const OVERSCAN = 10;

// Renderiza só a janela visível de faixas em listas grandes (> 60 itens),
// acompanhando a rolagem de .main-scroll-area sem pular altura.
export const VirtualTrackList = ({ tracks, queue, menuCtx }) => {
  const wrapRef = useRef(null);
  const shouldVirtualize = tracks.length > VIRTUALIZE_THRESHOLD;
  const [range, setRange] = useState(() => [0, Math.min(tracks.length, 32)]);

  useEffect(() => {
    if (!shouldVirtualize) return undefined;
    const el = wrapRef.current;
    const scroller = el?.closest(".main-scroll-area");
    if (!el || !scroller) return undefined;

    let rafId = 0;
    const measure = () => {
      rafId = 0;
      const wrapRect = el.getBoundingClientRect();
      const scrollerRect = scroller.getBoundingClientRect();
      const scrolledPast = Math.max(0, scrollerRect.top - wrapRect.top);
      const viewH = scroller.clientHeight || 800;
      const start = Math.max(0, Math.floor(scrolledPast / ROW_STRIDE) - OVERSCAN);
      const end = Math.min(tracks.length, Math.ceil((scrolledPast + viewH) / ROW_STRIDE) + OVERSCAN);
      setRange((prev) => (prev[0] === start && prev[1] === end ? prev : [start, end]));
    };

    const schedule = () => {
      if (!rafId) rafId = requestAnimationFrame(measure);
    };

    measure();
    scroller.addEventListener("scroll", schedule, { passive: true });
    const ro = typeof ResizeObserver !== "undefined" ? new ResizeObserver(schedule) : null;
    ro?.observe(scroller);
    return () => {
      if (rafId) cancelAnimationFrame(rafId);
      scroller.removeEventListener("scroll", schedule);
      ro?.disconnect();
    };
  }, [shouldVirtualize, tracks.length]);

  const targetQueue = queue || tracks;
  // #74 A lista inteira é anunciada como lista (com o total) para leitores de tela;
  // cada linha usa aria-posinset/aria-setsize, então a janela virtualizada não "some"
  const listLabel = `${tracks.length} ${tracks.length === 1 ? "faixa" : "faixas"}`;
  if (!shouldVirtualize) {
    return (
      <div className="tracks-list" role="list" aria-label={listLabel}>
        {tracks.map((track, idx) => (
          <TrackRow key={track.id} track={track} queue={targetQueue} index={idx} total={tracks.length} menuCtx={menuCtx} />
        ))}
      </div>
    );
  }

  const start = Math.min(range[0], Math.max(0, tracks.length - 1));
  const end = Math.max(start + 1, Math.min(tracks.length, range[1]));
  const slice = tracks.slice(start, end);

  return (
    <div
      ref={wrapRef}
      className="virtual-tracks-slice"
      role="list"
      aria-label={listLabel}
      style={{
        paddingTop: start * ROW_STRIDE,
        paddingBottom: Math.max(0, (tracks.length - end) * ROW_STRIDE)
      }}
    >
      {slice.map((track, i) => (
        <TrackRow
          key={track.id}
          track={track}
          queue={targetQueue}
          index={start + i}
          total={tracks.length}
          menuCtx={menuCtx}
        />
      ))}
    </div>
  );
};

// Menu de ordenação no tema do app (o <select> nativo fica fora do estilo)
const SortMenu = ({ sort, onSort }) => {
  const [open, setOpen] = useState(false);
  const ref = useRef(null);
  const current = SORT_OPTIONS.find((o) => o.key === sort) || SORT_OPTIONS[0];

  useEffect(() => {
    if (!open) return undefined;
    const onDown = (e) => {
      if (ref.current && !ref.current.contains(e.target)) setOpen(false);
    };
    const onKey = (e) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
      }
    };
    document.addEventListener("mousedown", onDown);
    document.addEventListener("keydown", onKey, true);
    return () => {
      document.removeEventListener("mousedown", onDown);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [open]);

  return (
    <div className="tracks-sort" ref={ref}>
      <button
        type="button"
        className={`tracks-sort-btn${open ? " open" : ""}`}
        onClick={() => setOpen((v) => !v)}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={`Ordenar músicas: ${current.label}`}
      >
        <ArrowUpDown size={14} aria-hidden="true" />
        <span>{current.label}</span>
        <ChevronDown size={14} className="tracks-sort-chevron" aria-hidden="true" />
      </button>
      {open && (
        <ul className="tracks-sort-menu" role="listbox" aria-label="Ordenar músicas">
          {SORT_OPTIONS.map((o) => (
            <li key={o.key} role="option" aria-selected={o.key === sort}>
              <button
                type="button"
                className={o.key === sort ? "active" : ""}
                onClick={() => {
                  onSort(o.key);
                  setOpen(false);
                }}
              >
                <span>{o.label}</span>
                {o.key === sort && <Check size={14} aria-hidden="true" />}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
};

// Link público de uma playlist/álbum no YouTube Music
const playlistUrl = (pl) =>
  `https://music.youtube.com/playlist?list=${encodeURIComponent(pl.kind === "album" ? pl.browseId || pl.id : pl.id)}`;

// Menu de ações de playlist/álbum (aberto pelo clique direito no PlaylistCard)
// Reutiliza o estilo .track-menu do menu de faixa
const PlaylistMenu = ({ playlist, x, y, flipY = y, onClose }) => {
  const { showToast } = useToast();
  // Salvar/remover a referência local na Biblioteca ("Playlists Salvas")
  const { isPlaylistSaved, saveCommunityPlaylist, removeSavedPlaylist } = useAudioPlayer();
  const saved = playlist.kind !== "album" && isPlaylistSaved(playlist.id);
  const ref = useRef(null);
  const [pos, setPos] = useState({ left: x, top: y });

  // Cabe na janela: vira para a esquerda/para cima se passaria da borda
  useLayoutEffect(() => {
    const box = ref.current?.getBoundingClientRect();
    if (!box) return;
    const left = Math.max(EDGE, Math.min(x, window.innerWidth - box.width - EDGE));
    const top = y + box.height > window.innerHeight - EDGE ? Math.max(EDGE, flipY - box.height) : y;
    setPos({ left, top });
  }, [x, y, flipY]);

  useEffect(() => {
    const onPointerDown = (e) => {
      if (ref.current && !ref.current.contains(e.target)) onClose();
    };
    window.addEventListener("pointerdown", onPointerDown, true);
    window.addEventListener("resize", onClose);
    window.addEventListener("blur", onClose);
    window.addEventListener("scroll", onClose, true);
    return () => {
      window.removeEventListener("pointerdown", onPointerDown, true);
      window.removeEventListener("resize", onClose);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("scroll", onClose, true);
    };
  }, [onClose]);

  const handleCopy = async () => {
    onClose();
    const ok = await copyText(playlistUrl(playlist));
    showToast(ok ? "Link copiado" : "Não foi possível copiar o link", ok ? "success" : "error");
  };
  const handleOpen = () => {
    onClose();
    const url = playlistUrl(playlist);
    if (window.electronAPI?.openExternal) window.electronAPI.openExternal(url);
    else window.open(url, "_blank", "noopener,noreferrer");
  };
  const handleSave = () => {
    onClose();
    if (saved) {
      removeSavedPlaylist(playlist.id);
      showToast("Removida das playlists salvas", "info");
    } else {
      saveCommunityPlaylist({
        id: playlist.id,
        kind: "playlist",
        browseId: playlist.browseId || "",
        title: playlist.title,
        subtitle: playlist.subtitle || "Salva da comunidade",
        cover: playlist.cover || ""
      });
      showToast("Salva na biblioteca: Playlists Salvas", "success");
    }
  };
  // Exportar a lista em arquivo (#38): busca as faixas e baixa .m3u8/.json
  const handleExport = async (format) => {
    onClose();
    try {
      const { tracks } = await ytm.playlist(playlist.id);
      if (!tracks?.length) {
        showToast("Nenhuma música para exportar", "info");
        return;
      }
      if (format === "json") {
        downloadText(safeFileName(playlist.title, "json"), JSON.stringify(toJSON(tracks, playlist.title), null, 2), "application/json");
      } else {
        downloadText(safeFileName(playlist.title, "m3u8"), toM3U(tracks, playlist.title), "audio/x-mpegurl");
      }
      showToast(`Lista exportada (${tracks.length} músicas)`, "success");
    } catch {
      showToast("Não foi possível exportar a lista", "error");
    }
  };

  return (
    <div
      ref={ref}
      className="track-menu"
      role="menu"
      aria-label={`Ações de ${playlist.title}`}
      data-no-media-keys
      style={{ left: pos.left, top: pos.top }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <button type="button" role="menuitem" onClick={handleCopy}>
        <Link2 size={16} aria-hidden="true" />
        <span>Copiar link</span>
      </button>
      <button type="button" role="menuitem" onClick={handleOpen}>
        <ExternalLink size={16} aria-hidden="true" />
        <span>Abrir no YouTube Music</span>
      </button>
      {playlist.kind !== "album" && (
        <>
          <button type="button" role="menuitem" onClick={() => handleExport("m3u8")}>
            <Download size={16} aria-hidden="true" />
            <span>Exportar .m3u8</span>
          </button>
          <button type="button" role="menuitem" onClick={() => handleExport("json")}>
            <Download size={16} aria-hidden="true" />
            <span>Exportar .json</span>
          </button>
        </>
      )}
      {playlist.kind !== "album" && (
        <button type="button" role="menuitem" onClick={handleSave}>
          {saved ? <BookmarkCheck size={16} aria-hidden="true" /> : <Bookmark size={16} aria-hidden="true" />}
          <span>{saved ? "Remover das playlists salvas" : "Salvar na biblioteca"}</span>
        </button>
      )}
    </div>
  );
};

// Cartão de playlist/álbum (a lista de faixas é carregada ao abrir)
// Playlists privadas somem daqui, a menos que `showPrivate` (Biblioteca com "Mostrar privadas")
// community: marca com o selo "salva da comunidade"; onRemove: botão ✕ para tirar da Biblioteca
// tracks (opcional): se a view já tem as faixas (ex.: detalhe), playlist sem capa
// ganha o mosaico 2×2; sem tracks (Biblioteca), vale o fallback de ícone atual
const PlaylistCardBase = ({ playlist, onOpen, showPrivate = false, community = false, onRemove, tracks, savable = true }) => {
  const flags = useTrackFlags(playlist.id);
  const [menu, setMenu] = useState(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  // Salvar na Biblioteca ("Playlists Salvas"): ícone de marcar no hover; salva fica visível
  const { isPlaylistSaved, saveCommunityPlaylist, removeSavedPlaylist } = useAudioPlayer();
  const { showToast } = useToast();
  const saved = !community && savable && playlist.kind !== "album" && isPlaylistSaved(playlist.id);
  const canSave = savable && !community && playlist.kind !== "album";
  const handleToggleSaved = () => {
    if (saved) {
      removeSavedPlaylist(playlist.id);
      showToast("Removida das playlists salvas", "info");
    } else {
      saveCommunityPlaylist({
        id: playlist.id,
        kind: "playlist",
        browseId: playlist.browseId || "",
        title: playlist.title,
        subtitle: playlist.subtitle || "Salva da comunidade",
        cover: playlist.cover || ""
      });
      showToast("Salva na biblioteca: Playlists Salvas", "success");
    }
  };
  const isPrivate = playlist.kind !== "album" && !!(flags & FLAG_PRIVATE);
  if (isPrivate && !showPrivate) return null;
  const mosaic = !playlist.cover && Array.isArray(tracks) && tracks.length > 1;
  return (
    <>
      <div
        className="playlist-card glass-panel"
        {...pressable(() => onOpen(playlist))}
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, flipY: e.clientY });
        }}
      >
        <div className="card-thumb-wrap">
          {mosaic ? (
            <MosaicCover tracks={tracks} alt={playlist.title} />
          ) : (
            <CoverImage src={playlist.cover} alt={playlist.title} />
          )}
          {isPrivate && (
            <span className="card-private-badge" title="Playlist privada">
              <Lock size={14} />
            </span>
          )}
          {canSave && (
            <button
              type="button"
              className={`card-save-btn${saved ? " saved" : ""}`}
              aria-label={saved ? `Remover ${playlist.title} das playlists salvas` : `Salvar ${playlist.title} na biblioteca`}
              title={saved ? "Remover da biblioteca" : "Salvar na biblioteca"}
              onClick={(e) => {
                e.stopPropagation();
                handleToggleSaved();
              }}
            >
              {saved ? <BookmarkCheck size={14} /> : <Bookmark size={14} />}
            </button>
          )}
          {community && (
            <span className="card-community-badge" title="Playlist salva da comunidade">
              <Users size={13} />
            </span>
          )}
          {onRemove && (
            <button
              type="button"
              className="card-remove-btn"
              aria-label={`Remover ${playlist.title} das salvas da comunidade`}
              title="Remover da biblioteca"
              onClick={(e) => {
                e.stopPropagation();
                onRemove(playlist.id);
              }}
            >
              <X size={14} />
            </button>
          )}
        </div>
        <div className="card-info">
          <h3 className="card-title">{playlist.title}</h3>
          <p className="card-subtitle">{playlist.subtitle}</p>
        </div>
      </div>
      {menu && <PlaylistMenu playlist={playlist} x={menu.x} y={menu.y} flipY={menu.flipY} onClose={closeMenu} />}
    </>
  );
};

// memo: digitar no filtro re-renderiza todos os cards; props por card são estáveis.
export const PlaylistCard = memo(PlaylistCardBase);

