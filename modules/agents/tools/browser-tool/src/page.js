// Link Browser's reading of a page: its visible text, each part that
// can be clicked or typed into numbered where it stands, `[3]`. Run as
// an expression in a world of the tool's own, apart from the page's
// scripts, so nothing the page runs sees or changes it: the parts are
// kept there by number (`__linkParts`), never written on the page.
// Frames of the page's own process are read where they stand; another
// site's frame is named, `[iframe: <address>]`. Text the page hides
// from a person's eye (no opacity, no size, no color, clipped to a
// pixel, or off the page) isn't read. At most `most` characters are
// read, and `cut` says there were more. Its value is
// {title, url, text, cut}.
((most) => {
  // Property `name` of `node` as the platform has it, or what its method
  // answers when `given` these: a page's own form fields and pictures hide
  // one of their name (`<input name=childNodes>`), so nothing of the page
  // is read or asked any other way, here or in the tool's other scripts.
  const held = new Map();
  const of = (node, name, ...given) => {
    const kind = Object.getPrototypeOf(node);
    if (!held.has(kind)) held.set(kind, new Map());
    const known = held.get(kind);
    if (!known.has(name)) {
      let at = kind;
      while (at && !Object.hasOwn(at, name)) at = Object.getPrototypeOf(at);
      known.set(name, at && Object.getOwnPropertyDescriptor(at, name));
    }
    const is = known.get(name);
    if (is?.get) return is.get.call(node);
    return typeof is?.value === 'function' ? is.value.apply(node, given) : is?.value;
  };
  globalThis.__linkOf = of;
  const all = (node, which) => [...of(node, 'querySelectorAll', which)];
  const told = (node, name) => of(node, 'getAttribute', name);
  const ACTS = 'a[href],svg a,area[href],button,input:not([type=hidden]),select,textarea,summary,' +
    '[role=button],[role=link],[role=checkbox],[role=radio],[role=tab],[role=menuitem],' +
    '[role=option],[role=switch],[contenteditable=""],[contenteditable=true],[onclick]';
  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEMPLATE', 'SVG', 'HEAD']);
  const FRAMES = new Set(['IFRAME', 'FRAME']);
  const BLOCK = new Set(['P', 'DIV', 'SECTION', 'ARTICLE', 'HEADER', 'FOOTER', 'NAV', 'MAIN',
    'ASIDE', 'UL', 'OL', 'LI', 'TR', 'TABLE', 'FORM', 'FIELDSET', 'H1', 'H2', 'H3', 'H4', 'H5',
    'H6', 'PRE', 'BLOCKQUOTE', 'BR', 'HR', 'DL', 'DT', 'DD', 'LABEL', 'FIGURE', 'DETAILS']);
  globalThis.__linkActs = ACTS;
  const parts = [null];
  globalThis.__linkParts = parts;
  const out = [];
  // How much was read, and whether that's all of it.
  let read = 0;
  let cut = false;
  const say = (text) => {
    if (read + text.length > most) {
      // Never half of a character.
      text = text.slice(0, most - read).replace(/[\ud800-\udbff]$/, '');
      cut = true;
    }
    read += text.length;
    out.push(text);
  };
  const style = (e) => of(of(e, 'ownerDocument'), 'defaultView').getComputedStyle(e);
  const shown = (e) => {
    const s = style(e);
    if (s.display === 'none' || s.visibility === 'hidden' || s.visibility === 'collapse') {
      return false;
    }
    const r = of(e, 'getBoundingClientRect');
    return r.width > 0 || r.height > 0 || s.display === 'contents';
  };
  // Hidden from the eye though laid out: see-through, no font, clipped to a pixel or less on either side, or placed
  // wholly off the page's top or left, where no scroll reaches. A part
  // so hidden is still a part (a styled checkbox is often see-through
  // over its picture).
  const clear = (color) => color === 'transparent' ||
    /^rgba\(.*,\s*0(\.0*)?\)$/.test(color);
  const unseen = (e) => {
    const s = style(e);
    if (Number(s.opacity) === 0 || parseFloat(s.fontSize) === 0) return true;
    if (s.display === 'contents') return false;
    const r = of(e, 'getBoundingClientRect');
    if ((s.overflowX !== 'visible' && r.width <= 1) ||
      (s.overflowY !== 'visible' && r.height <= 1)) return true;
    const view = of(of(e, 'ownerDocument'), 'defaultView');
    return r.right + view.scrollX <= 0 || r.bottom + view.scrollY <= 0;
  };
  // A box or a dot the page hides and draws with its label instead.
  const byLabel = (e) => of(e, 'tagName') === 'INPUT' && /^(checkbox|radio)$/.test(e.type) &&
    [...e.labels].some((label) => shown(label) && !unseen(label));
  const words = (t) => (t || '').replace(/\s+/g, ' ').trim();
  // The words of part `e`'s own label, what `e` itself holds left out.
  const labelled = (e) => {
    const own = (node) => {
      if (node === e) return '';
      if (of(node, 'contains', e)) return [...of(node, 'childNodes')].map(own).join(' ');
      return of(node, 'innerText') ?? of(node, 'textContent');
    };
    const label = of(e, 'labels')?.[0];
    return label ? words(own(label)) : '';
  };
  // The words of a component that draws its own.
  const drawn = (e) => words([...(of(e, 'shadowRoot')?.children || [])]
    .filter((child) => of(child, 'tagName') !== 'STYLE')
    .map((child) => of(child, 'innerText')).join(' '));
  // The image whose map area `e` is of, and how much of it `e` is, as
  // shares of its width and height: left, top, right and bottom.
  const picture = (e) => {
    const map = of(e, 'closest', 'map');
    return map && all(map.getRootNode(), 'img[usemap]')
      .find((img) => areas(img).includes(e)) || null;
  };
  const areas = (img) => {
    const name = (img.getAttribute('usemap') || '').replace(/^#/, '');
    const map = all(img.getRootNode(), 'map').find((map) => map.name === name);
    return name && map ? [...map.querySelectorAll('area[href]')] : [];
  };
  const room = (e, img) => {
    const at = (e.getAttribute('coords') || '').split(/[\s,;]+/).map(Number);
    const kind = (e.getAttribute('shape') || 'rect').toLowerCase();
    if (kind === 'default' || at.length < 3 || at.some(Number.isNaN)) return [0, 0, 1, 1];
    const [x, y, r] = at;
    const xs = at.filter((_, i) => i % 2 === 0);
    const ys = at.filter((_, i) => i % 2 === 1);
    const box = kind.startsWith('circ') ? [x - r, y - r, x + r, y + r]
      : [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
    return box.map((side, i) => Math.min(1, Math.max(0,
      side / ((i % 2 ? img.height : img.width) || 1))));
  };
  globalThis.__linkPicture = picture;
  globalThis.__linkRoom = room;
  // What part `e` is, and the name the page gives it.
  const called = (e) => {
    const tag = of(e, 'tagName').toUpperCase();
    const named = words(told(e, 'aria-label') || told(e, 'title') || '');
    if (tag === 'INPUT') {
      const type = e.type;
      if (type === 'checkbox' || type === 'radio') {
        return [`${type}${e.checked ? ' (checked)' : ''}`, named || labelled(e)];
      }
      if (type === 'submit' || type === 'button' || type === 'reset') {
        return ['button', words(e.value) || named || type];
      }
      return [`${type} field`,
        named || words(e.placeholder) || labelled(e) || e.name || ''];
    }
    if (tag === 'TEXTAREA') {
      return ['text box', named || words(e.placeholder) || labelled(e) || e.name || ''];
    }
    if (tag === 'SELECT') return ['choice', named || labelled(e) || e.name || ''];
    if (of(e, 'isContentEditable') && tag !== 'A' && tag !== 'BUTTON') {
      return ['editable', named || words(of(e, 'innerText')).slice(0, 200)];
    }
    return [tag === 'A' || tag === 'AREA' ? 'link' : 'button',
      words(of(e, 'innerText') ?? of(e, 'textContent')) || named || words(told(e, 'alt')) || words(of(e, 'querySelector', 'img')?.alt) || drawn(e)];
  };
  globalThis.__linkCalled = called;
  // A part as a read shows it: what it is, its name, and what it holds.
  const label = (e) => {
    const tag = of(e, 'tagName').toUpperCase();
    const [kind, name] = called(e);
    if (/^(checkbox|radio)/.test(kind)) return `${kind} ${name}`.trim();
    const hint = `${kind}${name ? ` "${name}"` : ''}`;
    if (tag === 'SELECT') {
      const options = [...e.options].map((o) => (o.selected ? `*${words(o.text)}*` : words(o.text)));
      return `${hint}: ${options.slice(0, 30).join(' | ')}`;
    }
    if (tag === 'TEXTAREA') {
      return `${hint}${e.value ? ` = "${words(e.value).slice(0, 200)}"` : ''}`;
    }
    if (kind.endsWith(' field')) {
      const value = kind === 'password field' ? (e.value ? '•••' : '') : words(e.value);
      return `${hint}${value ? ` = "${value}"` : ''}`;
    }
    return `${kind} "${name}"`;
  };
  globalThis.__linkLabel = label;
  const walk = (node) => {
    if (cut) return;
    if (of(node, 'nodeType') === Node.TEXT_NODE) {
      // Text with no color is unseen; its element's other children may
      // have a color of their own.
      if (of(node, 'parentElement') && clear(style(of(node, 'parentElement')).color)) return;
      const t = words(of(node, 'textContent'));
      if (t) say(t + ' ');
      return;
    }
    if (of(node, 'nodeType') !== Node.ELEMENT_NODE) return;
    const e = node;
    const tag = of(e, 'tagName').toUpperCase();
    // Of a drawing, only the links in it.
    if (tag === 'SVG' && shown(e)) {
      for (const link of all(e, 'a')) {
        if (shown(link)) say(`[${parts.push(link) - 1}] ${label(link)} `);
      }
    }
    if (SKIP.has(tag) || !(shown(e) || byLabel(e))) return;
    if (FRAMES.has(tag)) {
      // Another site's document isn't reachable from here: named.
      let inner = null;
      try { inner = e.contentDocument; } catch (_) { inner = null; }
      if (inner && of(inner, 'body')) {
        say('\n');
        walk(of(inner, 'body'));
        say('\n');
      } else {
        say(`[iframe: ${words(told(e, 'src') || 'about:blank').slice(0, 200)}] `);
      }
      return;
    }
    if (tag === 'IMG' && of(e, 'hasAttribute', 'usemap')) {
      for (const area of areas(e)) say(`[${parts.push(area) - 1}] ${label(area)} `);
    }
    const acts = of(e, 'matches', ACTS) && !of(e, 'disabled');
    if (!acts && unseen(e)) return;
    if (acts) {
      parts.push(e);
      const n = parts.length - 1;
      // A clickable wrapper around other parts: named by its own label,
      // then walked, so the parts inside it are numbered too.
      if (of(e, 'querySelector', `${ACTS},img[usemap]`) ||
        of(e, 'shadowRoot')?.querySelectorAll(ACTS).length > 1) {
        const named = words(told(e, 'aria-label') || told(e, 'title') || '');
        say(`[${n}] ${tag === 'A' ? 'link' : 'button'}${named ? ` "${named}"` : ''}: `);
      } else {
        say(`[${n}] ${label(e)} `);
        return;
      }
    }
    const block = BLOCK.has(tag);
    if (block) say('\n');
    if (/^H[1-6]$/.test(tag)) say('#'.repeat(Number(tag[1])) + ' ');
    if (tag === 'LI') say('- ');
    for (const child of of(of(e, 'shadowRoot') || e, 'childNodes')) walk(child);
    if (block) say('\n');
  };
  if (of(document, 'body')) walk(of(document, 'body'));
  const text = out.join('').replace(/[ \t]+\n/g, '\n').replace(/\n[ \t]+/g, '\n')
    .replace(/\n{3,}/g, '\n\n').trim();
  // The title and the address are cut again where they're shown.
  const short = (text) => String(text).slice(0, most);
  return { title: short(of(document, 'title')), url: short(location.href), text, cut };
})
