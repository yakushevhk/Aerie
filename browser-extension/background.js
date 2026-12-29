const API_PORTS = [41595, 41695, 41795];
let apiConnectionPromise;

async function storedConnection() {
  const stored = await chrome.storage.local.get(["aerieApiBase", "aerieToken"]);
  if (!stored.aerieApiBase || !stored.aerieToken) return undefined;
  try {
    const check = await fetch(`${stored.aerieApiBase}/api/v2/app/info`, {
      headers: { authorization: `Bearer ${stored.aerieToken}` },
    });
    if (check.ok) return { base: stored.aerieApiBase, token: stored.aerieToken };
    const payload = await check.json().catch(() => ({}));
    if (check.status === 403 && /disabled/i.test(payload.message || "")) {
      throw new Error("Local API is disabled in Aerie → Library tools");
    }
  } catch (error) {
    if (error && /disabled in Aerie/i.test(error.message || "")) throw error;
  }
  await chrome.storage.local.remove(["aerieApiBase", "aerieToken"]);
  return undefined;
}

async function pairAerie(pairingCode) {
  const code = String(pairingCode || "").trim().toUpperCase();
  if (code.length < 8) throw new Error("Enter the pairing code shown in the Aerie desktop app");
  const errors = [];
  for (const port of API_PORTS) {
    const base = `http://127.0.0.1:${port}`;
    try {
      const health = await fetch(`${base}/api/health`);
      if (!health.ok) continue;
      const pair = await fetch(`${base}/api/v2/auth/pair`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify({ client: "aerie-web-capture", pairingCode: code }),
      });
      const payload = await pair.json().catch(() => ({}));
      if (!pair.ok || payload.status === "error" || !payload.data?.token) {
        throw new Error(payload.message || `Pairing returned ${pair.status}`);
      }
      const connection = { base, token: payload.data.token };
      await chrome.storage.local.set({ aerieApiBase: base, aerieToken: connection.token });
      return connection;
    } catch (error) {
      errors.push(`${port}: ${error.message}`);
    }
  }
  throw new Error(`Aerie app is not reachable or pairing was refused (${errors.join("; ") || "no local API"})`);
}

async function connectAerie() {
  if (apiConnectionPromise) return apiConnectionPromise;
  apiConnectionPromise = (async () => {
    const stored = await storedConnection();
    if (stored) return stored;
    throw new Error("Pair the extension with the code from Aerie → Library tools → Copy API pairing code");
  })().catch((error) => {
    apiConnectionPromise = undefined;
    throw error;
  });
  return apiConnectionPromise;
}

async function post(path, body) {
  const connection = await connectAerie();
  const response = await fetch(`${connection.base}${path}`, {
    method: "POST",
    headers: {
      "content-type": "application/json",
      authorization: `Bearer ${connection.token}`,
    },
    body: JSON.stringify(body),
  });
  const payload = await response.json().catch(() => ({}));
  if (!response.ok || payload.status === "error") {
    throw new Error(payload.message || `Aerie returned ${response.status}`);
  }
  return payload.data;
}

async function saveImage(info, tab) {
  const src = info.srcUrl || info.linkUrl || "";
  const pageUrl = info.pageUrl || tab?.url || "";
  if (src.startsWith("data:image/")) {
    const name = `browser-capture-${Date.now()}.png`;
    return post("/api/item/addFromBase64", { base64: src, name, url: pageUrl });
  }
  return post("/api/item/addFromURL", { url: src, websiteUrl: pageUrl });
}

async function savePage(tab) {
  if (!tab?.url) throw new Error("No active page URL");
  return post("/api/item/addFromURL", { url: tab.url });
}


function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function blobToDataUrl(blob) {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  const chunk = 0x8000;
  for (let index = 0; index < bytes.length; index += chunk) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunk));
  }
  return `data:${blob.type};base64,${btoa(binary)}`;
}

async function saveFullPageScreenshot(tab) {
  if (!tab?.id) throw new Error("No active tab");
  const [{ result: metrics }] = await chrome.scripting.executeScript({
    target: { tabId: tab.id },
    func: () => ({
      scrollWidth: Math.max(document.documentElement.scrollWidth, document.body?.scrollWidth || 0),
      scrollHeight: Math.max(document.documentElement.scrollHeight, document.body?.scrollHeight || 0),
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      devicePixelRatio: window.devicePixelRatio || 1,
      originalX: window.scrollX,
      originalY: window.scrollY,
    }),
  });
  if (!metrics || metrics.viewportHeight <= 0 || metrics.scrollHeight <= 0) {
    throw new Error("Could not measure page");
  }
  const captures = [];
  try {
    for (let y = 0; y < metrics.scrollHeight; y += metrics.viewportHeight) {
      const [{ result: actual }] = await chrome.scripting.executeScript({
        target: { tabId: tab.id },
        func: (x, y) => {
          window.scrollTo(x, y);
          return { x: window.scrollX, y: window.scrollY };
        },
        args: [0, y],
      });
      await delay(550);
      const dataUrl = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
      captures.push({ dataUrl, y: actual?.y ?? y });
    }
  } finally {
    await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: (x, y) => window.scrollTo(x, y),
      args: [metrics.originalX, metrics.originalY],
    }).catch(() => undefined);
  }
  const bitmaps = [];
  for (const capture of captures) {
    const blob = await (await fetch(capture.dataUrl)).blob();
    bitmaps.push({ bitmap: await createImageBitmap(blob), y: capture.y });
  }
  const first = bitmaps[0]?.bitmap;
  if (!first) throw new Error("No screenshot segments captured");
  const scale = first.width / Math.max(1, metrics.viewportWidth);
  const canvas = new OffscreenCanvas(
    first.width,
    Math.max(first.height, Math.round(metrics.scrollHeight * scale)),
  );
  const context = canvas.getContext("2d");
  for (const { bitmap, y } of bitmaps) {
    context.drawImage(bitmap, 0, Math.round(y * scale));
    bitmap.close();
  }
  const blob = await canvas.convertToBlob({ type: "image/png" });
  const dataUrl = await blobToDataUrl(blob);
  const name = `browser-fullpage-${Date.now()}.png`;
  return post("/api/item/addFromBase64", { base64: dataUrl, name, url: tab?.url || "" });
}

async function saveScreenshot(tab) {
  const dataUrl = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
  const name = `browser-screenshot-${Date.now()}.png`;
  return post("/api/item/addFromBase64", { base64: dataUrl, name, url: tab?.url || "" });
}

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: "aerie-image", title: "Save image to Aerie", contexts: ["image"] });
    chrome.contextMenus.create({ id: "aerie-link", title: "Save link to Aerie", contexts: ["link"] });
    chrome.contextMenus.create({ id: "aerie-page", title: "Capture page in Aerie", contexts: ["page"] });
    chrome.contextMenus.create({ id: "aerie-screenshot", title: "Capture visible area in Aerie", contexts: ["page"] });
    chrome.contextMenus.create({ id: "aerie-fullpage", title: "Capture full page in Aerie", contexts: ["page"] });
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  const work = info.menuItemId === "aerie-image" || info.menuItemId === "aerie-link"
    ? saveImage(info, tab)
    : info.menuItemId === "aerie-screenshot"
      ? saveScreenshot(tab)
      : info.menuItemId === "aerie-fullpage"
        ? saveFullPageScreenshot(tab)
        : savePage(tab);
  work.then(() => notify("Aerie", "Capture saved")).catch((error) => {
    console.error("Aerie capture failed", error);
    notify("Aerie capture failed", error.message);
  });
});

function notify(title, message) {
  if (!chrome.notifications) return;
  chrome.notifications.create({ type: "basic", iconUrl: "icon128.png", title, message }, () => chrome.runtime.lastError);
}

chrome.commands?.onCommand.addListener((command) => {
  if (command !== "capture-visible-area") return;
  chrome.tabs.query({ active: true, currentWindow: true }, ([tab]) => {
    saveScreenshot(tab).then(
      () => notify("Aerie", "Visible area captured"),
      (error) => notify("Aerie capture failed", error.message),
    );
  });
});
