const API = "http://127.0.0.1:41595";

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
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  const work = info.menuItemId === "aerie-image" || info.menuItemId === "aerie-link"
    ? saveImage(info, tab)
    : info.menuItemId === "aerie-screenshot"
      ? saveScreenshot(tab)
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
