(() => {
  const HOSTS = ["http://tauri.localhost", "http://localhost:1420"];
  const APP = "__APP_REFERRER__";
  const ERRORS = {
    2: "link inválido",
    5: "o player do YouTube falhou",
    100: "vídeo removido ou privado",
    101: "o dono do vídeo não permite tocar fora do YouTube",
    150: "o dono do vídeo não permite tocar fora do YouTube",
    153: "o YouTube recusou a identificação do app",
  };
  const BLOCKED = [100, 101, 150];
  let host = null;
  let player = null;
  let ready = false;
  let current = null;
  let volume = 100;
  let last = "";

  const send = (message) => {
    if (host) parent.postMessage({ source: "yimusic-youtube", ...message }, host);
  };

  const report = (extra = {}) => {
    if (!current) return;
    const live = ready && player.getPlayerState ? player.getPlayerState() : -1;
    const state = {
      type: "state",
      token: current.token,
      videoId: current.id,
      playing: live === 1,
      buffering: live === 3,
      ended: live === 0,
      currentTime: (ready && player.getCurrentTime?.()) || 0,
      duration: (ready && player.getDuration?.()) || 0,
      ...extra,
    };
    const key = JSON.stringify(state);
    if (key === last) return;
    last = key;
    send(state);
  };

  const describe = async (id) => {
    try {
      const page = encodeURIComponent(`https://www.youtube.com/watch?v=${id}`);
      const reply = await fetch(`https://www.youtube.com/oembed?format=json&url=${page}`);
      if (!reply.ok) return;
      const { title, author_name: author } = await reply.json();
      if (title) send({ type: "about", videoId: id, title: String(title), author: String(author ?? "") });
    } catch {}
  };

  const start = () => {
    if (!current || !ready) return;
    const args = { videoId: current.id, startSeconds: current.at };
    if (current.autoplay) player.loadVideoById(args);
    else player.cueVideoById(args);
    player.setVolume(volume);
  };

  const create = () => {
    player = new YT.Player("player", {
      width: "100%",
      height: "100%",
      videoId: current.id,
      playerVars: {
        autoplay: current.autoplay ? 1 : 0,
        start: Math.floor(current.at),
        playsinline: 1,
        rel: 0,
        hl: "pt-BR",
        origin: location.origin,
        widget_referrer: APP,
      },
      events: {
        onReady: () => {
          const wanted = current.id;
          ready = true;
          player.setVolume(volume);
          if (player.getVideoUrl?.().includes(wanted)) {
            if (current.autoplay) player.playVideo();
          } else start();
          report();
        },
        onStateChange: () => report(),
        onError: ({ data }) =>
          report({
            playing: false,
            error: ERRORS[data] ?? "não foi possível tocar este vídeo",
            unavailable: BLOCKED.includes(data),
          }),
      },
    });
  };

  const load = () => {
    if (player) return start();
    if (window.YT?.Player) return create();
    if (document.querySelector("#api")) return;
    window.onYouTubeIframeAPIReady = create;
    const script = document.createElement("script");
    script.id = "api";
    script.src = "https://www.youtube.com/iframe_api";
    script.onerror = () => {
      script.remove();
      report({ error: "sem conexão com o YouTube" });
    };
    document.head.append(script);
  };

  addEventListener("message", ({ data, origin, source }) => {
    if (source !== parent || !HOSTS.includes(origin)) return;
    host = origin;
    switch (data?.type) {
      case "load":
        if (!/^[\w-]{11}$/.test(data.id)) return;
        current = { id: data.id, at: Number(data.at) || 0, autoplay: data.autoplay === true, token: data.token };
        last = "";
        load();
        describe(data.id);
        break;
      case "play":
        if (current) current.autoplay = true;
        if (ready) player.playVideo();
        break;
      case "pause":
        if (current) current.autoplay = false;
        if (ready) player.pauseVideo();
        break;
      case "seek":
        if (ready) player.seekTo(Number(data.value) || 0, true);
        break;
      case "volume":
        volume = Math.round(Math.min(1, Math.max(0, Number(data.value) || 0)) * 100);
        if (ready) player.setVolume(volume);
        break;
      case "hello":
        send({ type: "ready" });
        break;
    }
  });

  setInterval(report, 250);
})();
