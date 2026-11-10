const test = require("node:test");
const assert = require("node:assert/strict");
const { isPremiumFromAccountMenu, isSignedOutSession } = require("../electron/account-utils.cjs");

test("isSignedOutSession: cookie sem nome e sem biblioteca = desconectada", () => {
  const base = { isCookie: true, infoOk: true, nameFound: false, playlistsCount: 0, likesCount: 0 };
  assert.equal(isSignedOutSession(base), true);
  assert.equal(isSignedOutSession({ ...base, nameFound: true }), false);
  assert.equal(isSignedOutSession({ ...base, playlistsCount: 3 }), false);
  assert.equal(isSignedOutSession({ ...base, likesCount: 1 }), false);
  assert.equal(isSignedOutSession({ ...base, infoOk: false }), false); // erro de parser/rede não prova nada
  assert.equal(isSignedOutSession({ ...base, isCookie: false }), false); // OAuth nunca tem biblioteca
});

// Menu de conta realista o bastante (>1000 chars, com compactLinkRenderer)
const pad = "x".repeat(1200);
const menu = (extra) => ({ actions: [{ multiPageMenu: { sections: [{ items: [{ compactLinkRenderer: { title: { simpleText: "Sua conta" }, pad } }, extra] }] } }] });

test("isPremiumFromAccountMenu: 'Benefícios do Premium' = assinante", () => {
  const m = menu({ compactLinkRenderer: { title: { simpleText: "Benefícios do Premium" }, navigationEndpoint: { browseEndpoint: { browseId: "FEpremium_member_hub" } } } });
  assert.equal(isPremiumFromAccountMenu(m), true);
});

test("isPremiumFromAccountMenu: menu sem o hub = não assinante", () => {
  const m = menu({ compactLinkRenderer: { title: { simpleText: "Assinar o Premium" }, navigationEndpoint: { browseEndpoint: { browseId: "FEpremium" } } } });
  assert.equal(isPremiumFromAccountMenu(m), false);
});

test("isPremiumFromAccountMenu: resposta inútil = desconhecido (não afirma free)", () => {
  assert.equal(isPremiumFromAccountMenu(undefined), undefined);
  assert.equal(isPremiumFromAccountMenu(null), undefined);
  assert.equal(isPremiumFromAccountMenu({}), undefined);
  assert.equal(isPremiumFromAccountMenu({ error: { code: 400 } }), undefined);
  const circular = {};
  circular.self = circular;
  assert.equal(isPremiumFromAccountMenu(circular), undefined);
});
