const API = "http://127.0.0.1:41595";
const statusNode = document.getElementById("status");

function status(text) {
  statusNode.textContent = text;
}

async function post(path, body) {
  const response = await fetch(`${API}${path}`, {
    method: "POST",
    headers: { "content-type": "application/json" },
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
      await new Promise((resolve) => setTimeout(resolve, 220));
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

async function checkApi() {
  try {
    const response = await fetch(`${API}/api/v2/app/info`);
    if (!response.ok) throw new Error("not ready");
    status("Connected to local Aerie");
  } catch {
    status("Aerie is not running on 127.0.0.1:41595");
  }
}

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
checkApi();
