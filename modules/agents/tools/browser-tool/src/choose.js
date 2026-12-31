// Chooses in part `n` of the last read, a choice, the options `want`
// names, each by its value or its text. Run in the tool's own world, as
// a function. Its value: null when the part is gone; {one} when a choice
// of one is given several; {error} for a part that's no choice; {missing,
// options} when it lacks one asked for; else {chose}. `options` and
// `chose` are {text, more}: options' texts, each cut at `each`
// characters and `most` in all, and how many aren't there, since a page
// may hold more words than one message to the tool can.
((n, want, each, most) => {
  const e = (globalThis.__linkParts || [])[n];
  if (!e || !e.isConnected) return null;
  if (e.tagName !== 'SELECT') return { error: 'not a choice' };
  if (!e.multiple && want.length !== 1) return { one: true };
  const norm = (t) => t.replace(/\s+/g, ' ').trim().toLowerCase();
  const said = (options) => {
    let text = '';
    let told = 0;
    for (const o of options) {
      let t = o.text.trim();
      // Never half of a character.
      if (t.length > each) t = `${t.slice(0, each).replace(/[\ud800-\udbff]$/, '')}...`;
      const next = told ? `${text}, ${t}` : t;
      if (next.length > most) break;
      text = next;
      told += 1;
    }
    return { text, more: options.length - told };
  };
  const options = [...e.options];
  const found = want.map((w) => options.find((o) => o.value === w) ||
    options.find((o) => norm(o.text) === norm(w)));
  const missing = want.filter((w, i) => !found[i]);
  if (missing.length) return { missing, options: said(options) };
  for (const o of options) o.selected = found.includes(o);
  e.dispatchEvent(new Event('input', { bubbles: true }));
  e.dispatchEvent(new Event('change', { bubbles: true }));
  return { chose: said(found) };
})
