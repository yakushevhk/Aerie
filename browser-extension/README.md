# Aerie Web Capture

Minimal clean-room browser extension for saving web assets to a running Aerie desktop app.

## Load locally

1. Start Aerie so the local API is listening on `127.0.0.1:41595`.
2. Open `chrome://extensions` in Chromium/Chrome.
3. Enable developer mode and choose **Load unpacked**.
4. Select this `browser-extension` directory.

Use the toolbar popup for one-click visible-area/page capture or scan a page into a selectable batch-save grid with minimum width/height filters (including img elements, video posters and CSS backgrounds); right-click images, links, or pages for context-menu capture, or press Alt+Shift+E for visible-area capture. Screenshots use the browser's `captureVisibleTab` permission and are sent as PNG data to the local API only.
