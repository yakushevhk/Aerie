eagle.onPluginCreate(async () => {
  const title = document.getElementById('title');
  const meta = document.getElementById('meta');
  try {
    const [item] = await eagle.item.getSelected();
    if (!item) return;
    const text = await item.text();
    const lines = text ? text.split(/\r?\n/).length : 0;
    const words = (text.match(/\S+/g) || []).length;
    title.textContent = `${item.name}.${item.ext}`;
    meta.textContent = `${lines} lines · ${words} words · ${item.size} bytes`;
  } catch (error) {
    title.textContent = 'Inspector unavailable';
    meta.textContent = String(error && error.message ? error.message : error);
  }
});
