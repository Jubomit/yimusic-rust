const assert = require("node:assert/strict");
const test = require("node:test");
const {
  buildCookieString,
  browserNameFor,
  captureCookies,
  hasStrongCookies,
  isChromiumExecutable,
  parseBrowserCommand
} = require("../electron/browser-login.cjs");

test("parseBrowserCommand extrai o .exe com ou sem aspas", () => {
  assert.equal(
    parseBrowserCommand('"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe" --single-argument %1'),
    "C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"
  );
  assert.equal(
    parseBrowserCommand('"C:\\Users\\junio\\AppData\\Local\\Programs\\Opera GX\\opera.exe" -noautoupdate -- "%1"'),
    "C:\\Users\\junio\\AppData\\Local\\Programs\\Opera GX\\opera.exe"
  );
  assert.equal(parseBrowserCommand("C:\\Program Files\\Opera GX\\opera.exe -- \"%1\""), "C:\\Program Files\\Opera GX\\opera.exe");
  assert.equal(parseBrowserCommand(""), "");
  assert.equal(parseBrowserCommand(undefined), "");
});

test("browserNameFor e isChromiumExecutable reconhecem os navegadores comuns", () => {
  assert.equal(browserNameFor("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"), "Google Chrome");
  assert.equal(browserNameFor("C:\\Program Files\\Chromium\\Application\\chrome.exe"), "Chromium");
  assert.equal(browserNameFor("C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe"), "Microsoft Edge");
  assert.equal(browserNameFor("C:\\Users\\junio\\AppData\\Local\\Programs\\Opera GX\\opera.exe"), "Opera GX");
  assert.equal(browserNameFor("C:\\Program Files\\Opera\\opera.exe"), "Opera");
  assert.equal(browserNameFor("C:\\Program Files\\Mozilla Firefox\\firefox.exe"), "Firefox");
  assert.equal(isChromiumExecutable("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe"), true);
  assert.equal(isChromiumExecutable("C:\\Users\\junio\\AppData\\Local\\Programs\\Opera GX\\opera.exe"), true);
  assert.equal(isChromiumExecutable("C:\\Program Files\\Mozilla Firefox\\firefox.exe"), false);
  assert.equal(isChromiumExecutable("C:\\Windows\\System32\\iexplore.exe"), false);
});

test("buildCookieString filtra domínio/path/expirados e deduplica pelo domínio mais específico", () => {
  const now = Math.floor(Date.now() / 1000);
  const cookies = [
    { name: "SAPISID", value: "generic", domain: ".youtube.com", path: "/", expires: now + 3600 },
    { name: "SAPISID", value: "specific", domain: "music.youtube.com", path: "/", expires: now + 3600 },
    { name: "SID", value: "def", domain: ".youtube.com", path: "/", expires: now + 3600 },
    { name: "OLD", value: "x", domain: ".youtube.com", path: "/", expires: now - 10 },
    { name: "GOOGLE", value: "x", domain: ".google.com", path: "/", expires: now + 3600 },
    { name: "PATHDEEP", value: "x", domain: ".youtube.com", path: "/watch", expires: now + 3600 },
    { name: "BAD NAME", value: "x", domain: ".youtube.com", path: "/", expires: now + 3600 }
  ];
  assert.equal(buildCookieString(cookies), "SAPISID=specific; SID=def");
  assert.equal(buildCookieString([]), "");
  assert.equal(buildCookieString(undefined), "");
});

test("hasStrongCookies exige SAPISID/__Secure-3PAPISID do YouTube e cookie utilizável", () => {
  const base = { value: "x", domain: ".youtube.com", path: "/", expires: -1 };
  assert.equal(hasStrongCookies([{ ...base, name: "SAPISID" }]), true);
  assert.equal(hasStrongCookies([{ ...base, name: "__Secure-3PAPISID" }]), true);
  assert.equal(hasStrongCookies([{ ...base, name: "SID" }]), false);
  assert.equal(hasStrongCookies([{ ...base, name: "SAPISID", domain: ".google.com" }]), false);
  assert.equal(hasStrongCookies([{ ...base, name: "SAPISID", expires: 1 }]), false);
  assert.equal(hasStrongCookies([]), false);
});

test("captureCookies falha de forma controlada quando o executável não existe (sem derrubar o processo)", async () => {
  const { promise } = captureCookies({
    executable: "C:\\caminho\\inexistente\\navegador-que-nao-existe.exe",
    loginUrl: "https://music.youtube.com/",
    timeoutMs: 2000
  });
  const res = await promise;
  assert.equal(res.reason, "launch-failed");
  assert.equal(typeof res.error, "string");
});

test("captureCookies respeita cancelamento imediato sem travar nem vazar erro", async () => {
  const { promise, cancel } = captureCookies({
    executable: process.execPath,
    loginUrl: "https://music.youtube.com/",
    timeoutMs: 5000
  });
  cancel();
  const res = await promise;
  assert.equal(res.cancelled, true);
});
