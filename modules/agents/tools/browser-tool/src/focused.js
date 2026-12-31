// Where the page's focus is, down through its frames and components: {e,
// view}, the part and its window, or null in a frame that can't be seen into.
() => {
  let view = globalThis;
  let e = view.document.activeElement;
  for (;;) {
    if (e && /^(I?FRAME|EMBED|OBJECT|FENCEDFRAME)$/.test(e.tagName)) {
      const page = e.contentDocument;
      if (!page) return null;
      view = page.defaultView;
      e = page.activeElement;
    } else if (e?.shadowRoot?.activeElement) {
      e = e.shadowRoot.activeElement;
    } else {
      return e && { e, view };
    }
  }
}
