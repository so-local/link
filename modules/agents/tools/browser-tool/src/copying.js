// Watches what a click or a key copies, in the page's own world, since a
// copy button writes with the page's own functions: put back as they were
// by `end`, after `ms`, or where watching fails. Each copy is told as it's
// made, by function `name`: `word`, which no frame of the page knows, then
// `=` and its text, or nothing where that isn't there yet, or past `most`
// characters in all. `end` gives the text copied
// last: none is null, one with no text is empty, and one still
// on its way after `wait` is `began`. Nothing is read from the browser's
// clipboard.
(name, word, most, ms) => {
  const tell = globalThis[name];
  let room = most;
  const told = (text) => {
    if (room < 0) return;
    room -= (text?.length ?? 0) + 1;
    tell(word + (room < 0 || text === undefined ? '' : `=${text}`));
  };
  const undo = [];
  const stop = () => {
    for (const back of undo.splice(0).reverse()) back();
  };
  let last = null;
  const windows = (at) => {
    const all = [at];
    for (let n = 0; n < at.length; n++) {
      try {
        if (at[n].document) all.push(...windows(at[n]));
      } catch {
        // Another site's frame.
      }
    }
    return all;
  };
  const selected = (doc) => {
    let e = doc.activeElement;
    while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
    if (e?.type === 'password') return '';
    return typeof e?.selectionStart === 'number'
      ? e.value.slice(e.selectionStart, e.selectionEnd)
      : String(doc.getSelection() ?? '');
  };
  const swap = (type, name, make) => {
    const own = type && Object.getOwnPropertyDescriptor(type.prototype, name);
    if (typeof own?.value !== 'function') return;
    const value = make(own.value);
    Object.defineProperty(type.prototype, name, { ...own, value });
    undo.push(() => {
      if (type.prototype[name] === value) Object.defineProperty(type.prototype, name, own);
    });
  };
  const words = async (items) => {
    for (const item of items) {
      if (item.types.includes('text/plain')) return (await item.getType('text/plain')).text();
    }
    return '';
  };
  const watch = (at) => {
    delete at[name];
    const heard = (event) => {
      const any = at.getSelection()?.type === 'Range';
      last = { event, text: selected(at.document), any };
      if (last.text || any) told(last.text);
    };
    for (const type of ['copy', 'cut']) {
      at.addEventListener(type, heard, true);
      undo.push(() => at.removeEventListener(type, heard, true));
    }
    swap(at.DataTransfer, 'setData', (own) => function setData(format, data) {
      if (last?.event && this === last.event.clipboardData) {
        if (/^text(\/plain|$)/i.test(format)) {
          last.set = String(data);
          told(last.set);
        }
      }
      return Reflect.apply(own, this, arguments);
    });
    swap(at.Clipboard, 'writeText', (own) => function writeText(text) {
      last = { written: String(text) };
      told(last.written);
      return Reflect.apply(own, this, arguments);
    });
    swap(at.Clipboard, 'write', (own) => function write(items) {
      const written = words(items).catch(() => '');
      const copy = last = { written };
      told();
      written.then((text) => { if (last === copy) told(text); });
      return Reflect.apply(own, this, arguments);
    });
  };
  try {
    for (const at of windows(window)) watch(at);
  } catch (err) {
    stop();
    throw err;
  }
  setTimeout(stop, ms);
  return {
    end: async (most, wait) => {
      stop();
      if (!last) return null;
      const { event, text, any, set, written } = last;
      // Copying with nothing selected leaves what was copied before.
      if (event && set === undefined && !text && !any) return null;
      const late = new Promise((done) => { setTimeout(done, wait, null); });
      const copied = event
        ? (set ?? (event.defaultPrevented ? '' : text))
        : await Promise.race([written, late]);
      if (copied === null) return { began: true };
      return copied.length > most ? { long: true } : { text: copied };
    },
  };
}
