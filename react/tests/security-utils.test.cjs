// Testes das funções puras de segurança. Rodar: npm run test:security
const test = require("node:test");
const assert = require("node:assert/strict");
const {
  applyRotatedCookies,
  isRotatingCookieName,
  isVideoId,
  isBrowseId,
  isChannelId,
  cleanText,
  sanitizeEq,
  sanitizePreamp,
  sanitizeVolume,
  sanitizeSeek,
  redactSecrets,
  redactDeep,
  createRateLimiter,
  isPlayerHost,
  isExternalOpenAllowed,
  isLoginNavHost,
  parseCookieString,
  parseCookieHeader,
  isHttpOnlyCookieName
} = require("../electron/security-utils.cjs");
const { PROD_CSP, PROD_CSP_HEADER, DEV_CSP } = require("../electron/csp.cjs");

test("isVideoId aceita só 11 caracteres [\\w-]", () => {
  assert.equal(isVideoId("dQw4w9WgXcQ"), true);
  assert.equal(isVideoId("dQw4w9WgXc"), false);
  assert.equal(isVideoId("dQw4w9WgXcQ0"), false);
  assert.equal(isVideoId("dQw4w9Wg/cQ"), false);
  assert.equal(isVideoId(null), false);
  assert.equal(isVideoId({ toString: () => "dQw4w9WgXcQ" }), false);
});

test("isBrowseId rejeita separadores e tamanho absurdo", () => {
  assert.equal(isBrowseId("VLPLabc_123-x"), true);
  assert.equal(isBrowseId("a"), false);
  assert.equal(isBrowseId("../etc/passwd"), false);
  assert.equal(isBrowseId("x".repeat(65)), false);
});

test("cleanText corta antes da regex (string gigante não trava o main)", () => {
  const huge = "\u0001".repeat(64 * 1024 * 1024) + "fim";
  const started = Date.now();
  assert.equal(cleanText(huge), "");
  assert.equal(cleanText("  " + "b".repeat(300)).length, 200);
  assert.ok(Date.now() - started < 500, "cleanText demorou demais com 64 MB");
});

test("cleanText remove controles e limita tamanho", () => {
  assert.equal(cleanText("  oi\u0000\nmundo "), "oi  mundo");
  assert.equal(cleanText("a".repeat(500), 10).length, 10);
  assert.equal(cleanText(42), "");
});

test("sanitizeEq exige 5 números e limita a ±24 dB", () => {
  assert.deepEqual(sanitizeEq([0, 1, 2, 3, 4]), [0, 1, 2, 3, 4]);
  assert.deepEqual(sanitizeEq([99, -99, 0, 0, 0]), [24, -24, 0, 0, 0]);
  assert.equal(sanitizeEq([0, 0, 0, 0]), null);
  assert.equal(sanitizeEq([0, 0, 0, 0, NaN]), null);
  assert.equal(sanitizeEq([0, 0, 0, 0, "1"]), null);
  assert.equal(sanitizeEq("x"), null);
});

test("sanitizePreamp limita a ±12 dB e recusa não números", () => {
  assert.equal(sanitizePreamp(0), 0);
  assert.equal(sanitizePreamp(-6.5), -6.5);
  assert.equal(sanitizePreamp(20), 12);
  assert.equal(sanitizePreamp(-30), -12);
  assert.equal(sanitizePreamp(NaN), null);
  assert.equal(sanitizePreamp("3"), null);
});

test("sanitizeVolume e sanitizeSeek", () => {
  assert.equal(sanitizeVolume(0.5), 0.5);
  assert.equal(sanitizeVolume(7), 1);
  assert.equal(sanitizeVolume(-1), 0);
  assert.equal(sanitizeVolume(Infinity), null);
  assert.equal(sanitizeVolume("0.5"), null);
  assert.equal(sanitizeSeek(30), 30);
  assert.equal(sanitizeSeek(-1), null);
  assert.equal(sanitizeSeek(NaN), null);
  assert.equal(sanitizeSeek(1e9), 24 * 3600);
});

test("redactSecrets esconde cookies, tokens e query strings", () => {
  const out = redactSecrets(
    "Cookie: SAPISID=abcDEF123/xyz; SID=g.a000abc\n" +
      "Authorization: Bearer ya29.A0AfH6SMBxxxxxxxxxxxx\n" +
      "GET https://rr1.googlevideo.com/videoplayback?sig=AAA&pot=BBB&id=1 falhou\n" +
      '{"refresh_token":"1//0gabcdefghijklmnopqrstuv","name":"ok"}'
  );
  for (const secret of ["abcDEF123", "g.a000abc", "ya29.A0AfH6SMBxxxxxxxxxxxx", "sig=AAA", "pot=BBB", "0gabcdefghijklmnopqrstuv"]) {
    assert.ok(!out.includes(secret), `vazou: ${secret}`);
  }
  assert.ok(out.includes("https://rr1.googlevideo.com/videoplayback?[REDACTED]"));
  assert.ok(out.includes('"name":"ok"'));
});

test("redactSecrets não altera mensagens comuns", () => {
  const msg = "Falha ao carregar playlist PLabc: ECONNRESET";
  assert.equal(redactSecrets(msg), msg);
});

test("redactDeep redige chaves sensíveis e strings aninhadas", () => {
  const out = redactDeep({ token: "x", nested: { note: "SAPISID=abc123456789" }, list: ["Cookie: a=b"] });
  assert.equal(out.token, "[REDACTED]");
  assert.ok(!JSON.stringify(out).includes("abc123456789"));
  assert.ok(!JSON.stringify(out).includes("a=b"));
});

test("createRateLimiter usa janela deslizante", () => {
  let t = 0;
  const allow = createRateLimiter({ max: 2, windowMs: 1000, now: () => t });
  assert.equal(allow(), true);
  assert.equal(allow(), true);
  assert.equal(allow(), false);
  t = 1001;
  assert.equal(allow(), true);
});

test("isPlayerHost aceita só hosts do player, em https", () => {
  assert.equal(isPlayerHost("https://music.youtube.com/watch?v=dQw4w9WgXcQ"), true);
  assert.equal(isPlayerHost("https://accounts.google.com/x"), true);
  assert.equal(isPlayerHost("http://music.youtube.com/"), false);
  assert.equal(isPlayerHost("https://music.youtube.com.evil.io/"), false);
  assert.equal(isPlayerHost("https://www.google.com/"), false);
  assert.equal(isPlayerHost("file:///C:/x"), false);
  assert.equal(isPlayerHost("lixo"), false);
});

test("parseCookieString descarta pares malformados", () => {
  const out = parseCookieString("A=1; B=2; C; =3; D=x y; E=v\"q; F=ok");
  assert.deepEqual(
    out.map((c) => c.name),
    ["A", "B", "F"]
  );
  assert.deepEqual(parseCookieString(undefined), []);
});

test("parseCookieHeader aceita o cabeçalho Cookie: ou a linha crua", () => {
  assert.equal(parseCookieHeader("Cookie: A=1; B=2"), "A=1; B=2");
  assert.equal(parseCookieHeader("  cookie:   A=1; B=2  "), "A=1; B=2");
  assert.equal(parseCookieHeader("A=1; B=2"), "A=1; B=2");
  assert.equal(parseCookieHeader("Cookie: A=1;\n B=2"), "A=1; B=2");
  assert.equal(parseCookieHeader("Accept: */*\nCookie: A=1; B=2\nReferer: x"), "A=1; B=2");
  assert.equal(parseCookieHeader("Accept: */*\nCookie:\nHost: x"), "");
  assert.equal(parseCookieHeader("Cookie: A=1; B=2\r"), "A=1; B=2");
  assert.equal(parseCookieHeader(undefined), "");
});

test("isHttpOnlyCookieName marca a cadeia de sessão e preserva SAPISID/APISID/PSIDTS legíveis ao JS", () => {
  // Cadeia de credenciais que o Google marca HttpOnly na origem — volta HttpOnly na partição remota
  for (const name of ["SID", "HSID", "SSID", "SIDCC", "__Secure-1PSID", "__Secure-3PSID", "__Secure-1PSIDCC", "__Secure-3PSIDCC"]) {
    assert.equal(isHttpOnlyCookieName(name), true, name);
  }
  // O JS do YouTube lê SAPISID/APISID (SAPISIDHASH) e reescreve PSIDTS via document.cookie
  for (const name of ["SAPISID", "APISID", "__Secure-1PSIDTS", "__Secure-3PSIDTS", "VISITOR_INFO1_LIVE", "YSC", "PREF", "__Host-PLATSID"]) {
    assert.equal(isHttpOnlyCookieName(name), false, name);
  }
});

test("CSP de produção tem as diretivas essenciais", () => {
  for (const d of ["default-src 'self'", "script-src 'self'", "object-src 'none'", "base-uri 'none'", "form-action 'none'", "frame-src 'none'"]) {
    assert.ok(PROD_CSP.includes(d), `faltou ${d}`);
  }
  assert.ok(!/script-src[^;]*'unsafe-(inline|eval)'/.test(PROD_CSP));
  assert.ok(PROD_CSP_HEADER.includes("frame-ancestors 'none'"));
  assert.ok(DEV_CSP.includes("object-src 'none'"));
});

test("isExternalOpenAllowed: hostnames exatos, sem redirecionadores nem conteúdo de terceiros", () => {
  assert.equal(isExternalOpenAllowed("https://www.google.com/device"), true);
  assert.equal(isExternalOpenAllowed("https://music.youtube.com/"), true);
  assert.equal(isExternalOpenAllowed("http://www.google.com/device"), false);
  assert.equal(isExternalOpenAllowed("https://www.google.com/url?q=https://evil.io"), false);
  assert.equal(isExternalOpenAllowed("https://sites.google.com/view/x"), false);
  assert.equal(isExternalOpenAllowed("https://docs.google.com/x"), false);
  assert.equal(isExternalOpenAllowed("https://google.com.evil.io/"), false);
  assert.equal(isExternalOpenAllowed("https://user:pw@www.google.com/"), false);
  assert.equal(isExternalOpenAllowed("javascript:alert(1)"), false);
  assert.equal(isExternalOpenAllowed(null), false);
});

test("isLoginNavHost: subdomínios do login sim, conteúdo de terceiros não", () => {
  assert.equal(isLoginNavHost("https://accounts.google.com/signin"), true);
  assert.equal(isLoginNavHost("https://ssl.gstatic.com/x.js"), true);
  assert.equal(isLoginNavHost("https://music.youtube.com/"), true);
  assert.equal(isLoginNavHost("https://sites.google.com/x"), false);
  assert.equal(isLoginNavHost("https://script.google.com/x"), false);
  assert.equal(isLoginNavHost("https://google.evil.com/"), false);
  assert.equal(isLoginNavHost("http://accounts.google.com/"), false);
});

test("redactSecrets cobre cookies extras (SIDCC, NID, OSID, __Secure-1PSIDRTS) e chaves camelCase", () => {
  const out = redactSecrets("SIDCC=abc123; NID=xyz789; OSID=o1; __Secure-1PSIDRTS=r1 {\"accessToken\":\"tok\"}");
  for (const secret of ["abc123", "xyz789", "o1;", "r1 ", "tok"]) assert.equal(out.includes(secret), false, secret);
});

test("isCoverUrl aceita só CDNs de capa em https", () => {
  const { isCoverUrl } = require("../electron/security-utils.cjs");
  assert.equal(isCoverUrl("https://lh3.googleusercontent.com/abc=w544-h544"), true);
  assert.equal(isCoverUrl("https://i.ytimg.com/vi/abcdefghijk/hqdefault.jpg"), true);
  assert.equal(isCoverUrl("http://i.ytimg.com/vi/x.jpg"), false);
  assert.equal(isCoverUrl("https://evil.com/lh3.googleusercontent.com"), false);
  assert.equal(isCoverUrl("https://lh3.googleusercontent.com.evil.com/a"), false);
  assert.equal(isCoverUrl("https://user:pw@i.ytimg.com/a.jpg"), false);
  assert.equal(isCoverUrl("https://i.ytimg.com:8443/a.jpg"), false);
  assert.equal(isCoverUrl(null), false);
});

test("dominantColors: azul vira matiz azul, P&B vira neutro", () => {
  const { dominantColors } = require("../electron/cover-color.cjs");
  const px = (r, g, b) => [b, g, r, 255]; // BGRA
  const blue = Buffer.from(Array.from({ length: 64 }, () => px(20, 60, 220)).flat());
  const { color } = dominantColors(blue);
  assert.match(color, /^#[0-9a-f]{6}$/);
  const [r, , b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
  assert.ok(b > r, `esperava azul, veio ${color}`);
  const gray = Buffer.from(Array.from({ length: 64 }, () => px(128, 128, 128)).flat());
  assert.equal(dominantColors(gray).color, "#a0a0a0");
});

test("redactSecrets esconde cabeçalhos despejados em JSON", () => {
  const dump = `404\nHeaders: {\n  "content-type": "text/plain",\n  "set-cookie": [\n    "_gh_sess=abc123; path=/",\n    "_octo=GH1.1; path=/"\n  ],\n  "authorization": "token xyz",\n  "x-goog-api-key": "K123"\n}`;
  const out = redactSecrets(dump);
  for (const secret of ["_gh_sess=abc123", "_octo=GH1.1", "token xyz", "K123"]) assert.ok(!out.includes(secret), secret);
  assert.ok(out.includes('"content-type": "text/plain"'));
});

test("redactSecrets cobre chaves com prefixo (session_token, csrf_token) e cabeçalhos x-youtube-*", () => {
  const out = redactSecrets(
    'session_token=ABC123 oauth_token=ABC124&csrf_token=ABC125 {"session_token":"ABC126"} ' +
      "x-youtube-identity-token: ABC127\nROLLOUT_TOKEN=ABC128; SOCS=ABC129"
  );
  assert.ok(!/ABC12\d/.test(out), out);
});

test("redactSecrets não redige chaves que só terminam igual (monkey, title)", () => {
  const msg = "monkey=banana title=hello";
  assert.equal(redactSecrets(msg), msg);
});

test("redactDeep redige chaves sensíveis com prefixo", () => {
  const out = redactDeep({ session_token: "ABC123", "x-api-key": "K1", title: "ok" });
  assert.equal(out.session_token, "[REDACTED]");
  assert.equal(out["x-api-key"], "[REDACTED]");
  assert.equal(out.title, "ok");
});

test("redactSecrets: sequências longas de - e _ não travam e o texto é truncado", () => {
  const t0 = Date.now();
  redactSecrets("-".repeat(80_000));
  redactSecrets("_".repeat(80_000) + "=x");
  assert.ok(Date.now() - t0 < 500, "redactSecrets demorou demais");
  assert.ok(redactSecrets("a".repeat(200_000)).length < 70_000);
  assert.match(redactSecrets("session_token=abc123"), /REDACTED/);
});

test("redactDeep: além da profundidade máxima não devolve o valor cru", () => {
  let o = { k: "cookie: SAPISID=segredo" };
  for (let i = 0; i < 10; i++) o = { n: o };
  assert.ok(!JSON.stringify(redactDeep(o)).includes("segredo"));
});

test("isExternalOpenAllowed: redirecionadores do YouTube bloqueados", () => {
  assert.equal(isExternalOpenAllowed("https://www.youtube.com/redirect?q=https://evil.io"), false);
  assert.equal(isExternalOpenAllowed("https://youtube.com/attribution_link?u=/x"), false);
  assert.equal(isExternalOpenAllowed("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), true);
});

test("imageSize: lê dimensões de PNG e JPEG sem decodificar", () => {
  const { imageSize } = require("../electron/cover-color.cjs");
  const png = Buffer.alloc(32);
  png.writeUInt32BE(0x89504e47, 0);
  png.writeUInt32BE(50000, 16);
  png.writeUInt32BE(40000, 20);
  assert.deepEqual(imageSize(png), { width: 50000, height: 40000 });
  // SOI + APP0(len 4) + SOF0: [FFC0][len=17][prec=8][h=480][w=640]
  const jpg = Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x01, 0xe0, 0x02, 0x80, 0x03, 0, 0, 0, 0, 0, 0]);
  assert.deepEqual(imageSize(jpg), { width: 640, height: 480 });
  assert.equal(imageSize(Buffer.from("RIFFxxxxWEBP")), null);
  const gif = Buffer.alloc(16);
  gif.write("GIF89a", 0, "latin1");
  gif.writeUInt16LE(60000, 6);
  gif.writeUInt16LE(50000, 8);
  assert.deepEqual(imageSize(gif), { width: 60000, height: 50000 });
  const webpHead = (kind) => {
    const b = Buffer.alloc(40);
    b.write("RIFF", 0, "latin1");
    b.write("WEBP", 8, "latin1");
    b.write(kind, 12, "latin1");
    return b;
  };
  const vp8x = webpHead("VP8X");
  vp8x.writeUIntLE(29999, 24, 3);
  vp8x.writeUIntLE(19999, 27, 3);
  assert.deepEqual(imageSize(vp8x), { width: 30000, height: 20000 });
  const vp8l = webpHead("VP8L");
  vp8l[20] = 0x2f;
  vp8l.writeUInt32LE(((9999 & 0x3fff) << 14) | (15999 & 0x3fff), 21);
  assert.deepEqual(imageSize(vp8l), { width: 16000, height: 10000 });
  const vp8 = webpHead("VP8 ");
  vp8.set([0x9d, 0x01, 0x2a], 23);
  vp8.writeUInt16LE(640, 26);
  vp8.writeUInt16LE(480, 28);
  assert.deepEqual(imageSize(vp8), { width: 640, height: 480 });
});

test("open-external: redirecionador com caminho codificado também é recusado", () => {
  assert.equal(isExternalOpenAllowed("https://www.youtube.com/%72edirect?q=https://evil.com"), false);
  assert.equal(isExternalOpenAllowed("https://www.google.com/%75rl?q=https://evil.com"), false);
  assert.equal(isExternalOpenAllowed("https://www.youtube.com/%E0%A4%A"), false);
  assert.equal(isExternalOpenAllowed("https://music.youtube.com/watch?v=dQw4w9WgXcQ"), true);
});

test("open-external: redirecionador com barras repetidas também é recusado", () => {
  assert.equal(isExternalOpenAllowed("https://www.google.com//url?q=https://evil.example"), false);
  assert.equal(isExternalOpenAllowed("https://www.youtube.com//redirect?q=https://evil.example"), false);
  assert.equal(isExternalOpenAllowed("https://www.youtube.com/%2F%2Fredirect?q=https://evil.example"), false);
  assert.equal(isExternalOpenAllowed("https://www.youtube.com///attribution_link?u=/x"), false);
  assert.equal(isExternalOpenAllowed("https://music.youtube.com//watch?v=dQw4w9WgXcQ"), true);
});

test("login: subdomínio de conteúdo de terceiros é recusado em qualquer posição", () => {
  assert.equal(isLoginNavHost("https://evil.script.google.com/a"), false);
  assert.equal(isLoginNavHost("https://script.google.com/a"), false);
  assert.equal(isLoginNavHost("https://accounts.google.com/signin"), true);
});

test("redactSecrets: texto patológico de 64 KB não trava o processo principal", () => {
  for (const text of ["http://".repeat(9362), "https://a".repeat(7000), "x-goog-".repeat(9000), "x-youtube-".repeat(6000)]) {
    const started = Date.now();
    redactSecrets(text);
    assert.ok(Date.now() - started < 250, `redactSecrets lento (${Date.now() - started} ms)`);
  }
  assert.equal(redactSecrets("x-goog-api-key: SECRET"), "x-goog-api-key: [REDACTED]");
});

test("isChannelId: só UC + 22 caracteres do alfabeto de id", () => {
  assert.equal(isChannelId("UCfM3zsQsOnfWNUppiycmBuw"), true);
  for (const bad of ["", "UC", "UCshort", "PLfM3zsQsOnfWNUppiycmBuw", "UCfM3zsQsOnfWNUppiycmBuwX", "UC../../etc/passwd/xxxxx", "UCfM3zsQsOnfWNUppiycmBu ", 123, null, undefined, { x: 1 }]) {
    assert.equal(isChannelId(bad), false, String(bad));
  }
});

test("classifyInnertubeError: rede, sessão revogada (401) e o resto; 403 não revoga", () => {
  const { classifyInnertubeError } = require("../electron/security-utils.cjs");
  assert.equal(classifyInnertubeError({ message: "fetch failed", cause: { code: "ENOTFOUND" } }), "offline");
  assert.equal(classifyInnertubeError({ message: "Request failed with status code 401" }), "revoked");
  assert.equal(classifyInnertubeError({ message: "You must be signed in" }), "revoked");
  assert.equal(classifyInnertubeError({ message: "Request failed with status code 403" }), "error");
  // 403 com "unauthorized" no corpo também não é revogação (rate limit/verificação de bot)
  assert.equal(classifyInnertubeError({ message: "Request failed with status code 403: Unauthorized" }), "error");
  assert.equal(classifyInnertubeError(undefined), "error");
});


// [FEATURE:DOWNLOADS] INÍCIO — Testes unitários de validação das URLs locais e metadados de Downloads Offline
test("isLocalMediaUrl aceita só yimusic-media://local/{player,audio,cover} com videoId válido", () => {
  const { isLocalMediaUrl } = require("../electron/security-utils.cjs");
  assert.equal(isLocalMediaUrl("yimusic-media://local/player?v=dQw4w9WgXcQ"), true);
  assert.equal(isLocalMediaUrl("yimusic-media://local/audio/dQw4w9WgXcQ"), true);
  assert.equal(isLocalMediaUrl("yimusic-media://local/cover/dQw4w9WgXcQ"), true);
  for (const bad of [
    "https://local/cover/dQw4w9WgXcQ",
    "yimusic-media://evil/cover/dQw4w9WgXcQ",
    "yimusic-media://local:8080/cover/dQw4w9WgXcQ",
    "yimusic-media://user:pw@local/cover/dQw4w9WgXcQ",
    "yimusic-media://local/cover/../etc",
    "yimusic-media://local/cover/curto",
    "yimusic-media://local/player?v=../../etc",
    "yimusic-media://local/other/dQw4w9WgXcQ",
    null,
    ""
  ]) {
    assert.equal(isLocalMediaUrl(bad), false, String(bad));
  }
});

test("sanitizeDownloadTrack valida videoId, capa, artistas e cores", () => {
  const { sanitizeDownloadTrack } = require("../electron/security-utils.cjs");
  assert.equal(sanitizeDownloadTrack(null), null);
  assert.equal(sanitizeDownloadTrack({ id: "../evil", title: "x" }), null);

  const ok = sanitizeDownloadTrack({
    id: "dQw4w9WgXcQ",
    title: "  Never\u0000 Gonna ",
    artist: "Rick Astley",
    artists: [
      { id: "UCuAXFkgsw1L7xaCfnd5JJOw", name: "Rick Astley" },
      { id: "../bad", name: "Ignorar ID inválido" }
    ],
    album: "Whenever You Need Somebody",
    duration: 213.4,
    cover: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg",
    color: "#112233",
    secondaryColor: "javascript:alert(1)"
  });
  assert.equal(ok.id, "dQw4w9WgXcQ");
  assert.equal(ok.title, "Never  Gonna");
  assert.equal(ok.duration, 213);
  assert.equal(ok.cover, "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg");
  assert.equal(ok.color, "#112233");
  assert.equal(ok.secondaryColor, "");
  assert.deepEqual(ok.artists, [
    { id: "UCuAXFkgsw1L7xaCfnd5JJOw", name: "Rick Astley" },
    { id: "", name: "Ignorar ID inválido" }
  ]);

  const badCover = sanitizeDownloadTrack({
    id: "dQw4w9WgXcQ",
    title: "Teste",
    cover: "https://evil.example.com/cover.jpg"
  });
  assert.equal(badCover.cover, "");
});
// [FEATURE:DOWNLOADS] FIM

test("applyRotatedCookies: grava só cookies de rotação conhecidos e informa se mudou", () => {
  const jar = "SID=aaa; __Secure-1PSIDTS=old1; __Secure-3PSIDTS=old3; SAPISID=sap";
  assert.equal(isRotatingCookieName("__Secure-1PSIDTS"), true);
  assert.equal(isRotatingCookieName("SAPISID"), false);
  // valor novo substitui o antigo, o resto da cadeia fica igual
  assert.equal(
    applyRotatedCookies(jar, [{ name: "__Secure-1PSIDTS", value: "new1" }]),
    "SID=aaa; __Secure-1PSIDTS=new1; __Secure-3PSIDTS=old3; SAPISID=sap"
  );
  // mesmo valor = nada a gravar
  assert.equal(applyRotatedCookies(jar, [{ name: "__Secure-1PSIDTS", value: "old1" }]), null);
  // nome fora da lista (tentativa de trocar SID/SAPISID) e valor malformado são ignorados
  assert.equal(applyRotatedCookies(jar, [{ name: "SID", value: "evil" }, { name: "SAPISID", value: "x" }]), null);
  assert.equal(applyRotatedCookies(jar, [{ name: "__Secure-1PSIDTS", value: "a; SID=evil" }]), null);
  assert.equal(applyRotatedCookies(jar, [{ name: "__Secure-1PSIDTS", value: "" }]), null);
  // cookie de rotação que ainda não existia na sessão entra
  assert.match(applyRotatedCookies(jar, [{ name: "SIDCC", value: "cc" }]), /; SIDCC=cc$/);
  // entradas inválidas
  assert.equal(applyRotatedCookies("", [{ name: "SIDCC", value: "cc" }]), null);
  assert.equal(applyRotatedCookies(jar, null), null);
});
