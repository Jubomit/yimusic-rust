// Loaders dos chunks das views lazy (#93): o App.jsx cria os chunks React.lazy
// por aqui e a Sidebar pré-carrega o mesmo import() no hover/foco do item —
// um só lugar para os dois lados não divergirem.
export const viewLoaders = {
  explore: () => import("./components/MainViews/ExploreView"),
  library: () => import("./components/MainViews/LibraryView"),
  liked: () => import("./components/MainViews/LikedView"),
  search: () => import("./components/MainViews/SearchView"),
  history: () => import("./components/MainViews/HistoryView"),
  downloads: () => import("./components/MainViews/DownloadsView"),
  settings: () => import("./components/MainViews/SettingsView"),
  playlist: () => import("./components/MainViews/PlaylistDetailView"),
  artist: () => import("./components/MainViews/ArtistView")
};

// Hover/foco num item da Sidebar: baixa o chunk da view antes do clique
export const preloadView = (key) => {
  viewLoaders[key]?.();
};
