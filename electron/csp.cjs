// Fonte única das Content-Security-Policy do renderer (usada por vite.config.js e pelo main).
// PROD: meta injetada no build + cabeçalho. Nova origem externa no renderer exige atualizar aqui.
const PROD_CSP = [
  "default-src 'self'",
  "script-src 'self'",
  "style-src 'self' 'unsafe-inline'",
  "font-src 'self' data:",
  // Capas: CDNs do Google/YouTube, arte dos mixes (music.youtube.com/image/) e capa de playlist vazia (gstatic)
  // [FEATURE:DOWNLOADS] INÍCIO — yimusic-media: serve capas salvas localmente para uso offline
  "img-src 'self' data: blob: yimusic-media: https://*.googleusercontent.com https://*.ggpht.com https://*.ytimg.com https://music.youtube.com/image/ https://www.gstatic.com/youtube/",
  // [FEATURE:DOWNLOADS] FIM
  "media-src 'self' blob:",
  "connect-src 'self'",
  "object-src 'none'",
  "frame-src 'none'",
  "base-uri 'none'",
  "form-action 'none'"
].join("; ");

// DEV: o Vite injeta scripts inline (React Refresh) e usa WebSocket; mantém só o que não atrapalha o HMR.
const DEV_CSP = [
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
  "frame-src 'none'",
  "frame-ancestors 'none'"
].join("; ");

// frame-ancestors só vale em cabeçalho HTTP (ignorado em <meta>)
const PROD_CSP_HEADER = `${PROD_CSP}; frame-ancestors 'none'`;

module.exports = { PROD_CSP, DEV_CSP, PROD_CSP_HEADER };
