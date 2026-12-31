// What a click on part `n` of the last read needs of the page. Run in the
// tool's own world, as a function of `n`, how many parts inside it to look
// at (`most`), and whether what's there must be the part itself and nothing
// to click in it (`exact`). Its value is null when the part is gone, else:
// `box(i)`,
// what of the page to look for the part at, in turn, and `room`, how much
// of that is the part's; `on(hit)`, null where a click on `hit` is the
// part's, else what's there instead, as {kind, words}; `below(i)`, what's
// between that hit and the part, in turn, and `another(node)`, what a click
// there is when a script listens to it; `blocked()`, the dialog that keeps
// clicks from the part; `over()`, whether the pointer is over the part;
// `center()`, which scrolls it to the middle; and `guard(named)`, which
// stops the press that comes next wherever it isn't the part's, or the part
// isn't named so any more, until `unguard()`, which says what came. `drawn()`
// waits until the page is drawn again, and `press(named, x, y)` clicks the
// part from inside the page, where the browser sends it no pointer, at that
// point of the window: {pressed, there}, as `unguard()` says what came.
// The browser says where each box is and what's on top there.
((n, most, exact) => {
  const FRAME = /^(I?FRAME|EMBED|OBJECT|FENCEDFRAME)$/;
  const EVENTS = 'pointer-events';
  const PRESS = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click'];
  // The longest a page takes to be drawn, in milliseconds.
  const DRAWN = 100;
  const parts = globalThis.__linkParts || [];
  const of = globalThis.__linkOf;
  const e = parts[n];
  if (!e || !of(e, 'isConnected')) return null;
  const tag = (node) => (of(node, 'nodeType') === Node.ELEMENT_NODE ? of(node, 'tagName') : '');
  // As the page is drawn: what fills a slot is in it, and a shadow root in
  // its host.
  const up = (node) => of(node, 'assignedSlot') || of(node, 'parentNode') ||
    of(node, 'host') || null;
  // The area of an image map is where its image is.
  const picture = tag(e) === 'AREA' ? globalThis.__linkPicture(e) : null;
  const scroll = (block) =>
    of(picture || e, 'scrollIntoView', { block, inline: block, behavior: 'instant' });
  // Only as far as it must, at once, whatever the page's own way to
  // scroll: a menu may close as the page moves.
  scroll('nearest');
  const labels = [...(of(e, 'labels') || [])];
  const boxes = picture ? [picture]
    : [e, ...[...of(e, 'querySelectorAll', '*')].slice(0, most), ...labels];
  const within = (node, outer) => {
    while (node && node !== outer) node = up(node);
    return Boolean(node);
  };
  const called = (node) => globalThis.__linkCalled(node)[1];
  // What `node` itself does with a click: a label's is its control's.
  const acts = (node) => {
    if (tag(node) === 'LABEL' && node.control && node.control !== e) return node.control;
    return parts.indexOf(node) > 0 ||
      (tag(node) && of(node, 'matches', globalThis.__linkActs)) ? node : null;
  };
  // A component that is one control, its button inside it named the same.
  const same = (node) => {
    const root = of(node, 'getRootNode');
    return of(root, 'host') === e && of(e, 'hasAttribute', 'role') &&
      root.querySelectorAll(globalThis.__linkActs).length === 1 && called(node) === called(e);
  };
  // Control `node`, by its number: one the read gave none, as in a closed
  // shadow root, is given one, so it can be clicked.
  // A script on a shadow root is its component's: `e`'s own is no other's.
  const another = (heard) => {
    const node = of(heard, 'nodeType') === Node.DOCUMENT_FRAGMENT_NODE ? of(heard, 'host') : heard;
    if (node === e) return null;
    if (!(parts.indexOf(node) > 0)) parts.push(node);
    return { kind: 'part', words: `[${parts.indexOf(node)}] ${globalThis.__linkLabel(node)}` };
  };
  const cover = (node) => {
    const words = (of(node, 'innerText') || of(node, 'getAttribute', 'aria-label') || '')
      .replace(/\s+/g, ' ').trim().slice(0, 80);
    return `${tag(node).toLowerCase()}${words ? ` "${words}"` : ''}`;
  };
  const other = (node) => {
    if (FRAME.test(tag(node))) {
      return { kind: 'frame', words: node.src || node.data || 'a frame with no address' };
    }
    for (let at = node; at; at = up(at)) {
      const control = acts(at);
      if (control && control !== e && !within(e, control)) return another(control);
    }
    if (within(e, node)) return { kind: 'none', words: '' };
    const element = tag(node) ? node : up(node);
    if (!element || !tag(element)) return { kind: 'none', words: '' };
    return { kind: 'cover', words: cover(element) };
  };
  // What component `host` draws its own text in, from each slot of it out:
  // the browser says only the component is there.
  const worded = (host) => {
    const around = [];
    for (const slot of of(host, 'shadowRoot')?.querySelectorAll('slot') || []) {
      if (!slot.assignedNodes().some((node) => of(node, 'nodeType') === Node.TEXT_NODE &&
        node.data.trim())) continue;
      for (let at = slot; at && at !== host; at = up(at)) around.push(at);
    }
    return around;
  };
  let below = [];
  const on = (hit) => {
    below = [];
    // What isn't an element, such as a dialog's backdrop.
    if (typeof hit !== 'object' || !('nodeType' in hit)) return { kind: 'none', words: '' };
    if (FRAME.test(tag(hit))) return other(hit);
    const path = tag(hit) && exact ? worded(hit) : [];
    // The part may be what draws the text.
    const drawn = path.indexOf(e);
    const inside = drawn < 0 ? path : path.slice(0, drawn);
    let inner = inside.map(acts).find(Boolean) || null;
    if (drawn >= 0) {
      below = inside;
      return inner ? other(inner) : null;
    }
    for (let node = hit; node; node = up(node)) {
      if (node === e) {
        if (inner && !same(inner)) return other(inner);
        // What a component's own button is in is the component's.
        below = inner ? path.slice(0, path.indexOf(inner)) : path;
        return null;
      }
      if (labels.includes(node)) {
        if (inner) return other(inner);
        // Its label's click is its own, unless the label is in something
        // else that hears it.
        for (let at = node; at; at = up(at)) {
          if (acts(at) && !within(e, at)) return other(at);
        }
        below = path;
        return null;
      }
      if (exact) inner ??= acts(node);
      path.push(node);
    }
    return other(hit);
  };
  // A dialog that takes the whole page (`showModal`) lets no click by.
  const blocked = () => {
    const open = [...of(of(e, 'ownerDocument'), 'querySelectorAll', 'dialog:modal')].pop();
    return open && !within(e, open) ? { kind: 'dialog', words: cover(open) } : null;
  };
  // By its name too: a page with no doctype takes `:hover` alone for links.
  const over = () => [e, ...labels]
    .some((node) => of(node, 'matches', `${CSS.escape(of(node, 'localName'))}:hover`));
  // The windows the part is in, its own first, and the frames that hold
  // them.
  const windows = [of(of(e, 'ownerDocument'), 'defaultView')];
  while (windows.at(-1).parent !== windows.at(-1)) windows.push(windows.at(-1).parent);
  const holders = new Set(windows.map((view) => view.frameElement).filter(Boolean));
  // Every other frame in them, which no window here is told a press of.
  const frames = (root) => [...of(root, 'querySelectorAll', '*')].flatMap((node) => {
    const drawn = of(node, 'shadowRoot');
    return [...(FRAME.test(tag(node)) && !holders.has(node) ? [node] : []),
      ...(drawn ? frames(drawn) : [])];
  });
  // The shadow roots the part is in, its own first: a window is told only
  // the host of a closed one is pressed.
  const roots = [];
  for (let root = of(e, 'getRootNode'); of(root, 'host'); root = of(of(root, 'host'), 'getRootNode')) {
    roots.push(root);
  }
  const pressed = (event) => {
    const hit = event.composedPath()[0];
    const root = roots.findLast((one) => of(one, 'host') === hit) && roots[0];
    return root?.elementFromPoint(event.clientX, event.clientY) || hit;
  };
  const drawn = () => new Promise((done) => {
    requestAnimationFrame(() => requestAnimationFrame(done));
    setTimeout(done, DRAWN);
  });
  // What's on top at a point of `view`, down through the shadow roots that
  // can be seen into and those `inner` is in.
  const top = (view, inner, { x, y }) => {
    const known = [];
    for (let root = of(inner, 'getRootNode'); of(root, 'host');
      root = of(of(root, 'host'), 'getRootNode')) known.push(root);
    let hit = of(view.document, 'elementFromPoint', x, y);
    for (let root, deeper; hit; hit = deeper) {
      root = of(hit, 'shadowRoot') || known.find((one) => of(one, 'host') === hit);
      deeper = root && of(root, 'elementFromPoint', x, y);
      if (!deeper || deeper === hit) break;
    }
    return hit;
  };
  // Where a point of the whole window is in the part's own, or null where
  // something else is over a frame on the way.
  const inside = (x, y) => {
    let at = { x, y };
    for (let i = windows.length - 1; i > 0; i -= 1) {
      const holder = windows[i - 1].frameElement;
      const over = top(windows[i], holder, at);
      if (over !== holder) return { there: over ? other(over) : { kind: 'none', words: '' } };
      const box = of(holder, 'getBoundingClientRect');
      const style = windows[i].getComputedStyle(holder);
      const [wide, high] = [box.width / of(holder, 'offsetWidth'),
        box.height / of(holder, 'offsetHeight')];
      at = {
        x: (at.x - box.x) / wide - of(holder, 'clientLeft') - parseFloat(style.paddingLeft),
        y: (at.y - box.y) / high - of(holder, 'clientTop') - parseFloat(style.paddingTop),
      };
    }
    return { at };
  };
  const press = (named, x, y) => {
    const view = windows[0];
    const around = new Set();
    for (let at = e; at; at = up(at)) around.add(at);
    let pressed = false;
    for (const kind of PRESS) {
      // The press may take the part away, or turn it off.
      if (pressed && !of(e, 'isConnected')) break;
      if (of(e, 'matches', ':disabled')) break;
      // Looked at with nothing awaited before the event.
      const { at, there: over } = inside(x, y);
      const hit = at && top(view, e, at);
      const ends = pressed && (around.has(hit) || hit === of(e, 'control'));
      const there = over || (ends ? null : hit ? on(hit) : { kind: 'none', words: '' });
      if (there) return { pressed, there };
      const [what, name] = globalThis.__linkCalled(e);
      if (!pressed && `${what} "${name}"` !== named) {
        return { pressed, there: { kind: 'changed', words: `${what} "${name}"` } };
      }
      const Kind = /^(pointer|click)/.test(kind) ? view.PointerEvent : view.MouseEvent;
      pressed = true;
      const went = of(e, 'dispatchEvent', new Kind(kind, { view, clientX: at.x, clientY: at.y,
        bubbles: true, cancelable: true, composed: true, pointerId: 1, isPrimary: true,
        pointerType: 'mouse', buttons: kind.endsWith('down') ? 1 : 0,
        detail: kind.startsWith('pointer') ? 0 : 1 }));
      if (kind === 'mousedown' && went) of(e, 'focus');
    }
    return { pressed, there: null };
  };
  let undo = [];
  let came = null;
  const guard = async (named) => {
    came = { pressed: false, there: null };
    // What the part was in as the click began: a press that ends there, as
    // where the part itself is gone, does nothing of another part's.
    const around = new Set();
    for (let at = e; at; at = up(at)) around.add(at);
    const now = came;
    const hear = (event) => {
      if (!event.isTrusted) return;
      const hit = pressed(event);
      // A label that's a part passes its click on.
      if (now.pressed && !now.there && (around.has(hit) || hit === of(e, 'control'))) return;
      if (!now.there) {
        try {
          now.there = on(hit);
          const [kind, name] = globalThis.__linkCalled(e);
          if (!now.there && !now.pressed && `${kind} "${name}"` !== named) {
            now.there = { kind: 'changed', words: `${kind} "${name}"` };
          }
        } catch (err) {
          // What can't be told isn't pressed.
          now.there = { kind: 'cover', words: String(err) };
        }
      }
      if (!now.there) {
        now.pressed = true;
        return;
      }
      event.preventDefault();
      event.stopImmediatePropagation();
    };
    for (const view of windows) {
      for (const kind of PRESS) view.addEventListener(kind, hear, true);
      undo.push(() => PRESS.forEach((kind) => view.removeEventListener(kind, hear, true)));
      // A frame the page adds meanwhile.
      const page = view.document;
      const sheets = () => [...of(page, 'adoptedStyleSheets')];
      const wear = (all) =>
        Reflect.set(Object.getPrototypeOf(page), 'adoptedStyleSheets', all, page);
      const sheet = new view.CSSStyleSheet();
      sheet.replaceSync('iframe,frame,embed,object,fencedframe{pointer-events:none!important}');
      wear([...sheets(), sheet]);
      undo.push(() => wear(sheets().filter((one) => one !== sheet)));
    }
    const set = (frame, value) => {
      const style = of(frame, 'style');
      const bare = !of(frame, 'hasAttribute', 'style');
      const was = [style.getPropertyValue(EVENTS), style.getPropertyPriority(EVENTS)];
      style.setProperty(EVENTS, value, 'important');
      undo.push(() => {
        style.setProperty(EVENTS, ...was);
        if (bare && !style.length) of(frame, 'removeAttribute', 'style');
      });
    };
    for (const frame of holders) set(frame, 'auto');
    const others = windows.flatMap((view) => frames(view.document));
    for (const frame of others) set(frame, 'none');
    // The browser is told where another site's frame is as the page is drawn.
    if (others.length) await drawn();
  };
  const unguard = () => {
    for (const back of undo.splice(0).reverse()) back();
    return came;
  };
  return {
    box: (i) => boxes[i] ?? null,
    room: picture ? globalThis.__linkRoom(e, picture) : [0, 0, 1, 1],
    on,
    below: (i) => (exact && below[i]) || null,
    another,
    blocked,
    over,
    guard,
    unguard,
    drawn,
    press,
    center: () => scroll('center'),
  };
})
