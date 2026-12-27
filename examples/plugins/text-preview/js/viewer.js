function formatBytes(bytes) {
  if (!bytes) return '0 B';
  const units = ['B', 'KB', 'MB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(unit ? 1 : 0)} ${units[unit]}`;
}

eagle.onPluginCreate(async () => {
  const title = document.getElementById('title');
  const meta = document.getElementById('meta');
  const content = document.getElementById('content');
  const open = document.getElementById('open');
  try {
    const [item] = await eagle.item.getSelected();
    if (!item) {
      title.textContent = 'No asset selected';
      meta.textContent = 'Open this viewer from an asset in Aerie.';
      return;
    }
    const text = await item.text();
    title.textContent = `${item.name}.${item.ext}`;
    meta.textContent = `${item.ext.toUpperCase()} · ${formatBytes(item.size)} · ${text.split(/\r?\n/).length} lines`;
    content.textContent = text || '(empty file)';
    open.addEventListener('click', () => item.open());
  } catch (error) {
    title.textContent = 'Preview failed';
    meta.textContent = String(error && error.message ? error.message : error);
  }
});
