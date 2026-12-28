# Aerie Web Capture

Minimal clean-room browser extension for saving web assets to a running Aerie desktop app.

## Load locally

1. Start Aerie, enable **Library tools → Local API**, and choose **Copy API pairing code**.
2. Open `chrome://extensions` in Chromium/Chrome.
3. Enable developer mode and choose **Load unpacked**.
4. Select this `browser-extension` directory.
5. Open the extension popup once and paste the desktop pairing code. Pairing creates an installation-bound extension token stored in extension storage; screenshots and batch imports happen only after explicit popup/context-menu/shortcut actions.

Use the toolbar popup to pair, drop an http(s) image/link/text URL onto the drop zone, or for one-click visible-area/page capture, or scan a page into a selectable batch-save grid with minimum width/height filters (including img elements, video posters and CSS backgrounds); right-click images, links, or pages for context-menu capture, or press Alt+Shift+E for visible-area capture. Screenshots use the browser's `captureVisibleTab` permission and are sent as PNG data to the local API only.

The manifest intentionally uses `activeTab` plus local-loopback host permissions instead of broad `<all_urls>` access. Page scanning is user-initiated; automated tests must use synthetic local fixtures only.
