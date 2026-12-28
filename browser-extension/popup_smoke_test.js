// Minimal runtime smoke test for popup initialization without a real browser.
// Verifies every DOM id referenced by popup.js exists in popup.html, that no
// startup listener throws, and that checkApi() reaches the pairing UI.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const dir = __dirname;
const html = fs.readFileSync(path.join(dir, "popup.html"), "utf8");
const source = fs.readFileSync(path.join(dir, "popup.js"), "utf8");
const htmlIds = new Set([...html.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]));
const usedIds = new Set(
  [...source.matchAll(/getElementById\("([^"]+)"\)/g)].map((m) => m[1]),
);
for (const id of usedIds) {
  assert.ok(htmlIds.has(id), `popup.html is missing element #${id}`);
}

function element(id) {
  const classes = new Set();
  return {
    id,
    style: {},
    textContent: "",
    value: "",
    disabled: false,
    classList: {
      add: (name) => classes.add(name),
      remove: (name) => classes.delete(name),
      contains: (name) => classes.has(name),
    },
    listeners: new Map(),
    addEventListener(type, listener) {
      this.listeners.set(type, listener);
    },
    append() {},
  };
}

const nodes = new Map([...htmlIds].map((id) => [id, element(id)]));
const storage = { aerieApiBase: "http://127.0.0.1:41595", aerieToken: "x".repeat(64) };
const chrome = {
  storage: {
    local: {
      get: async () => ({ ...storage }),
      set: async () => {},
      remove: async () => {},
    },
  },
  tabs: { query: async () => [] },
  scripting: { executeScript: async () => [{ result: {} }] },
};
const fetch = async (url) => {
  if (String(url).endsWith("/api/v2/app/info")) {
    return { ok: true, status: 200, json: async () => ({ status: "success" }) };
  }
  return { ok: false, status: 503, json: async () => ({}) };
};
const context = {
  console,
  document: {
    getElementById: (id) => nodes.get(id) || null,
    createElement: () => element("created"),
  },
  chrome,
  fetch,
  setTimeout,
  clearTimeout,
  URL,
  decodeURIComponent,
};
vm.runInNewContext(source, context, { filename: "popup.js" });
setTimeout(() => {
  assert.notEqual(
    nodes.get("status").textContent,
    "Checking local Aerie API…",
    "popup startup did not finish checkApi()",
  );
  assert.equal(nodes.get("status").textContent, "Connected to local Aerie");
  assert.equal(nodes.get("pairing").style.display, "none");
  assert.ok(nodes.get("dropzone").listeners.has("drop"));
  console.log("popup smoke test passed");
}, 20);
