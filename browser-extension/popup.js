const statusNode = document.getElementById("status");
const imagesNode = document.getElementById("images");
const summaryNode = document.getElementById("summary");
const importButton = document.getElementById("import");
const selectAllButton = document.getElementById("selectAll");
const selectNoneButton = document.getElementById("selectNone");
let scannedImages = [];
let batchCancelled = false;
let failedImages = [];

function status(text) {
  statusNode.textContent = text;
}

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
      const error = new Error("Local API is disabled in Aerie → Library tools");
      error.apiDisabled = true;
      throw error;
    }
  } catch (error) {
    if (error && error.apiDisabled) throw error;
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

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab) throw new Error("No active tab");
  return tab;
}

async function captureScreenshot() {
  const tab = await activeTab();
  const dataUrl = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
  await post("/api/item/addFromBase64", {
    base64: dataUrl,
    name: `browser-screenshot-${Date.now()}.png`,
    url: tab.url || "",
  });
  status("Screenshot saved to Aerie");
}

async function captureFullPage() {
  const tab = await activeTab();
  const [{ result: metrics }] = await chrome.scripting.executeScript({
    target: { tabId: tab.id },
    func: () => ({
      scrollHeight: Math.max(document.documentElement.scrollHeight, document.body?.scrollHeight || 0),
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      originalX: window.scrollX,
      originalY: window.scrollY,
    }),
  });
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
      await new Promise((resolve) => setTimeout(resolve, 550));
      const dataUrl = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
      captures.push({ dataUrl, y: actual?.y ?? y });
    }
  } finally {
    chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: (x, y) => window.scrollTo(x, y),
      args: [metrics.originalX, metrics.originalY],
    }).catch(() => undefined);
  }
  const images = [];
  for (const capture of captures) {
    const image = new Image();
    image.src = capture.dataUrl;
    await image.decode();
    images.push({ image, y: capture.y });
  }
  const first = images[0]?.image;
  if (!first) throw new Error("No screenshot segments captured");
  const scale = first.naturalWidth / Math.max(1, metrics.viewportWidth);
  const canvas = document.createElement("canvas");
  canvas.width = first.naturalWidth;
  canvas.height = Math.max(first.naturalHeight, Math.round(metrics.scrollHeight * scale));
  const context = canvas.getContext("2d");
  for (const { image, y } of images) {
    context.drawImage(image, 0, Math.round(y * scale));
  }
  await post("/api/item/addFromBase64", {
    base64: canvas.toDataURL("image/png"),
    name: `browser-fullpage-${Date.now()}.png`,
    url: tab.url || "",
  });
  status("Full-page screenshot saved to Aerie");
}

async function savePage() {
  const tab = await activeTab();
  if (!tab.url) throw new Error("No active page URL");
  await post("/api/item/addFromURL", { url: tab.url });
  status("Page saved to Aerie");
}

function fileName(url) {
  try {
    const name = decodeURIComponent(new URL(url).pathname.split("/").pop() || "image");
    return name || "image";
  } catch {
    return "embedded image";
  }
}

async function scanPageImages() {
  const tab = await activeTab();
  const [{ result: entries }] = await chrome.scripting.executeScript({
    target: { tabId: tab.id },
    func: () => {
      const seen = new Set();
      const results = [];
      const add = (entry) => {
        if (!entry.src || seen.has(entry.src)) return;
        seen.add(entry.src);
        results.push(entry);
      };
      for (const image of document.images) {
        add({
          src: image.currentSrc || image.src || "",
          width: image.naturalWidth || 0,
          height: image.naturalHeight || 0,
          alt: image.alt || "",
        });
      }
      for (const video of document.querySelectorAll("video[poster]")) {
        add({ src: video.poster || "", width: video.videoWidth || 0, height: video.videoHeight || 0, alt: "video poster" });
      }
      for (const element of document.querySelectorAll("*")) {
        if (results.length >= 300) break;
        const background = getComputedStyle(element).backgroundImage || "";
        const match = background.match(/url\(["']?(.*?)["']?\)/);
        if (match?.[1]) add({ src: new URL(match[1], location.href).href, width: 0, height: 0, alt: "background image" });
      }
      return results.slice(0, 300);
    },
  });
  const minWidth = Number(document.getElementById("minWidth").value || 0);
  const minHeight = Number(document.getElementById("minHeight").value || 0);
  const formatFilter = document.getElementById("formatFilter").value.toLowerCase();
  const domainFilter = document.getElementById("domainFilter").value.trim().toLowerCase();
  scannedImages = (entries || [])
    .filter((entry) => !entry.width || entry.width >= minWidth)
    .filter((entry) => !entry.height || entry.height >= minHeight)
    .filter((entry) => {
      if (!formatFilter) return true;
      const lower = entry.src.toLowerCase();
      const ext = lower.split("?")[0].split("#")[0];
      if (formatFilter === "jpg") return ext.endsWith(".jpg") || ext.endsWith(".jpeg");
      if (formatFilter === "png") return ext.endsWith(".png");
      if (formatFilter === "webp") return ext.endsWith(".webp");
      if (formatFilter === "gif") return ext.endsWith(".gif");
      if (formatFilter === "svg") return ext.endsWith(".svg");
      if (formatFilter === "avif") return ext.endsWith(".avif");
      return true;
    })
    .filter((entry) => {
      if (!domainFilter) return true;
      try {
        return new URL(entry.src, location.href).hostname.toLowerCase().includes(domainFilter);
      } catch {
        return false;
      }
    })
    .map((entry, index) => ({ ...entry, index, selected: true }));
  renderScanResults();
  status(scannedImages.length ? `Found ${scannedImages.length} matching images` : "No matching page images found");
}

function renderScanResults() {
  imagesNode.textContent = "";
  const hasResults = scannedImages.length > 0;
  imagesNode.style.display = hasResults ? "block" : "none";
  importButton.style.display = hasResults ? "block" : "none";
  selectAllButton.disabled = !hasResults;
  selectNoneButton.disabled = !hasResults;
  for (const entry of scannedImages) {
    const row = document.createElement("label");
    row.className = "item";
    const checkbox = document.createElement("input");
    checkbox.type = "checkbox";
    checkbox.checked = entry.selected;
    checkbox.addEventListener("change", () => {
      entry.selected = checkbox.checked;
      updateScanSummary();
    });
    const thumb = document.createElement("img");
    thumb.src = entry.src;
    thumb.alt = "";
    const meta = document.createElement("div");
    const name = document.createElement("div");
    name.className = "name";
    name.textContent = entry.alt || fileName(entry.src);
    const detail = document.createElement("div");
    detail.className = "meta";
    detail.textContent = `${entry.width || "?"}×${entry.height || "?"} · ${fileName(entry.src)}`;
    meta.append(name, detail);
    row.append(checkbox, thumb, meta);
    imagesNode.append(row);
  }
  updateScanSummary();
}

function updateScanSummary() {
  const selected = scannedImages.filter((entry) => entry.selected).length;
  summaryNode.textContent = scannedImages.length ? `${selected}/${scannedImages.length} selected` : "No image scan yet";
  importButton.disabled = selected === 0;
  importButton.textContent = selected ? `Import ${selected} selected` : "Import selected";
}

async function importSelectedImages(entriesToImport = undefined) {
  const tab = await activeTab();
  const selected = entriesToImport || scannedImages.filter((entry) => entry.selected);
  if (!selected.length) return;
  batchCancelled = false;
  failedImages = [];
  importButton.disabled = true;
  const cancelButton = document.getElementById("cancelImport");
  const retryButton = document.getElementById("retryImport");
  cancelButton.style.display = "block";
  retryButton.style.display = "none";
  let imported = 0;
  let failed = 0;
  for (const [index, entry] of selected.entries()) {
    if (batchCancelled) break;
    status(`Importing ${index + 1}/${selected.length}…`);
    try {
      if (entry.src.startsWith("data:image/")) {
        await post("/api/item/addFromBase64", {
          base64: entry.src,
          name: `browser-image-${Date.now()}-${index}.png`,
          url: tab.url || "",
        });
      } else {
        await post("/api/item/addFromURL", { url: entry.src, websiteUrl: tab.url || "" });
      }
      imported += 1;
    } catch (error) {
      failed += 1;
      failedImages.push(entry);
      console.warn("Aerie batch image import failed", entry.src, error);
    }
  }
  cancelButton.style.display = "none";
  if (failedImages.length) {
    retryButton.style.display = "block";
    retryButton.textContent = `Retry ${failedImages.length} failed`;
  }
  status(batchCancelled
    ? `Batch import cancelled: ${imported} imported, ${failed} failed`
    : `Batch import complete: ${imported} imported, ${failed} failed`);
  importButton.disabled = false;
}

async function saveDroppedData(dataTransfer) {
  const uri = (dataTransfer.getData("text/uri-list") || "").split(/\r?\n/).find((line) => /^https?:/i.test(line));
  const html = dataTransfer.getData("text/html") || "";
  const match = html.match(/<img[^>]+src=["']([^"']+)["']/i);
  let target = uri || (match && match[1]);
  if (!target) {
    const plain = (dataTransfer.getData("text/plain") || "").trim();
    if (/^https?:\/\//i.test(plain)) target = plain;
  }
  if (!target) throw new Error("Drop an http(s) image URL, link or text URL");
  const tab = await activeTab();
  try {
    target = new URL(target, tab.url).href;
  } catch {
    throw new Error("Dropped URL is not a valid link");
  }
  if (!/^https?:\/\//i.test(target)) throw new Error("Drop an http(s) image URL, link or text URL");
  status("Saving dropped item…");
  if (/\.(png|jpe?g|webp|gif|svg|avif)(\?|#|$)/i.test(target)) {
    await post("/api/item/addFromURL", { url: target, websiteUrl: tab.url || "" });
  } else {
    await post("/api/item/addBookmark", { url: target, name: tab.title || target });
  }
  status("Dropped item saved to Aerie");
}

async function checkApi() {
  try {
    const connection = await connectAerie();
    const response = await fetch(`${connection.base}/api/v2/app/info`, {
      headers: { authorization: `Bearer ${connection.token}` },
    });
    if (!response.ok) throw new Error("not ready");
    document.getElementById("pairing").style.display = "none";
    status("Connected to local Aerie");
  } catch (error) {
    document.getElementById("pairing").style.display = "block";
    status(
      error.message.includes("Pair the extension")
        ? error.message
        : error.message.includes("disabled")
          ? "Local API is disabled in Aerie → Library tools"
          : "Aerie is not running or pairing was refused",
    );
  }
}

document.getElementById("pair").addEventListener("click", () => {
  status("Pairing with local Aerie…");
  pairAerie(document.getElementById("pairingCode").value)
    .then(() => checkApi())
    .catch((error) => status(error.message));
});
document.getElementById("screenshot").addEventListener("click", () => {
  status("Capturing…");
  captureScreenshot().catch((error) => status(error.message));
});
document.getElementById("fullpage").addEventListener("click", () => {
  status("Capturing full page…");
  captureFullPage().catch((error) => status(error.message));
});
document.getElementById("page").addEventListener("click", () => {
  status("Saving…");
  savePage().catch((error) => status(error.message));
});
document.getElementById("scan").addEventListener("click", () => {
  status("Scanning page images…");
  scanPageImages().catch((error) => status(error.message));
});
selectAllButton.addEventListener("click", () => {
  scannedImages.forEach((entry) => entry.selected = true);
  renderScanResults();
});
selectNoneButton.addEventListener("click", () => {
  scannedImages.forEach((entry) => entry.selected = false);
  renderScanResults();
});
importButton.addEventListener("click", () => {
  importSelectedImages().catch((error) => status(error.message));
});
document.getElementById("cancelImport").addEventListener("click", () => {
  batchCancelled = true;
  status("Cancelling batch import after current image…");
});
document.getElementById("retryImport").addEventListener("click", () => {
  const retry = failedImages.slice();
  importSelectedImages(retry).catch((error) => status(error.message));
});
for (const id of ["minWidth", "minHeight", "formatFilter", "domainFilter"]) {
  document.getElementById(id).addEventListener("change", () => {
    if (scannedImages.length) scanPageImages().catch((error) => status(error.message));
  });
}
const dropzone = document.getElementById("dropzone");
if (dropzone) {
  dropzone.addEventListener("dragover", (event) => {
    event.preventDefault();
    dropzone.classList.add("dragover");
  });
  dropzone.addEventListener("dragleave", () => dropzone.classList.remove("dragover"));
  dropzone.addEventListener("drop", (event) => {
    event.preventDefault();
    dropzone.classList.remove("dragover");
    saveDroppedData(event.dataTransfer).catch((error) => status(error.message));
  });
}
checkApi();
