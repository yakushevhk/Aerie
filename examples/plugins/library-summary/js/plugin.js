function escapeHtml(value) {
  return String(value).replace(/[&<>"]/g, character => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[character]));
}

function render(items) {
  const results = document.querySelector('#results');
  if (!items.length) {
    results.innerHTML = '<div class="empty">No matching assets</div>';
    return;
  }
  results.innerHTML = items.map(item => `
    <article class="card" title="${escapeHtml(item.name)}">
      <img data-thumbnail-id="${escapeHtml(item.id)}" alt="">
      <div>${escapeHtml(item.name)}.${escapeHtml(item.ext || '')}</div>
    </article>
  `).join('');
  items.forEach(async item => {
    const image = results.querySelector(`[data-thumbnail-id="${CSS.escape(item.id)}"]`);
    if (image) image.src = await item.thumbnailObjectURL();
  });
}

async function search(query) {
  const items = query ? await eagle.item.query({ query, limit: 60 }) : await eagle.item.get({ limit: 60 });
  render(items);
}

async function aiSearch(query) {
  if (!query) return search('');
  const result = await eagle.extraModule.aiSearch.searchByText(query, { limit: 60 });
  render(result.results.map(entry => entry.item));
}

eagle.onPluginCreate(async plugin => {
  const info = await eagle.library.info();
  const count = await eagle.item.countAll();
  document.querySelector('#library').textContent = `${plugin.manifest.name || 'Plugin'} · ${info.path}`;
  document.querySelector('#count').textContent = count;
  const input = document.querySelector('#search');
  input.addEventListener('input', () => search(input.value.trim()));
  document.querySelector('#ai').addEventListener('click', () => aiSearch(input.value.trim()));
  await search('');
});
