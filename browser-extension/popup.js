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
document.getElementById("page").addEventListener("click", () => {
  status("Saving…");
  savePage().catch((error) => status(error.message));
});
checkApi();
